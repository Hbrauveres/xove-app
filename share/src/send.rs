//! One of the two tracks: a thread that takes the newest picture at its own pace, has it encoded and sends it.
use crate::{
    capture::Capture,
    card::{Card, For, Scaler},
    encode::{self, Encoder, Frame},
    sources::Source,
};
use anyhow::{Context, Result, bail};
use livekit::{
    options::{TrackPublishOptions, VideoCodec, VideoEncoderBackend, VideoEncoding},
    track::LocalVideoTrack,
    webrtc::{
        video_frame::{EncodedFrameType, EncodedVideoCodec, EncodedVideoFrame},
        video_source::{RtcVideoSource, VideoResolution, native::NativeVideoSource},
    },
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::Common::DXGI_FORMAT_NV12},
    System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL},
};
use xove_core::sharing::{
    Budget, Choice, Copy, Ended, Health, LOW, Limits, Losses, MAIN, Making, Note, Pace, Rhythm, Sent,
};

/// How often it looks for a new picture or a frame that's done. A picture waits at most this long.
const LOOK: Duration = Duration::from_micros(500);
/// How often it asks whether anyone watches.
const ASK: Duration = Duration::from_millis(50);
/// Pictures given to an encoder that it may still be reading.
const AT_ONCE: usize = 8;
/// Below this no picture can be made out, and the connection says little for a moment when it starts.
const LEAST_BITS: u32 = 200_000;

/// What both tracks share.
pub struct Common {
    /// The card everything is on goes with it: when Windows takes that away, both are new.
    pub capture: Mutex<Arc<Capture>>,
    pub losses: Mutex<Losses>,
    pub asked: Mutex<Asked>,
    pub ended: Mutex<Option<Ended>>,
    pub notes: Mutex<Vec<Note>>,
    pub stop: AtomicBool,
    pub began: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    pub choice: Choice,
    pub limits: Limits,
    pub making: Making,
}

/// A panic elsewhere leaves nothing half done in these.
pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Common {
    /// Both tracks move together: what's wrong with one is the card's.
    pub fn give_way(&self, from: Making, to: Option<Making>, why: impl FnOnce() -> String) {
        let mut asked = lock(&self.asked);
        if asked.making != from {
            return; // the other one saw it first
        }
        let Some(to) = to else {
            lock(&self.ended).get_or_insert_with(|| Ended::Failed(why()));
            return;
        };
        let note = if from.way == to.way {
            Note::Halved
        } else {
            Note::Moved {
                from: from.way,
                to: to.way,
                why: why(),
            }
        };
        lock(&self.notes).push(note);
        asked.making = to;
    }

    /// Captures something else from now on.
    pub fn show(&self, source: Source) -> Result<()> {
        let mut card = lock(&self.capture).card().clone();
        // It may be gone already, or go meanwhile.
        for _ in 0..2 {
            if card.lost().is_some() {
                card = Arc::new(Card::open()?);
            }
            let capture = Capture::start(card.clone(), source);
            if card.lost().is_none() {
                *lock(&self.capture) = Arc::new(capture?);
                return Ok(());
            }
        }
        bail!("the graphics card is gone")
    }

    /// Windows took the card away. Opens it again, and what's captured with it: once, whoever asks first.
    fn come_back(&self, gone: &Arc<Card>, why: String) {
        let mut losses = lock(&self.losses);
        let is_back = || !Arc::ptr_eq(lock(&self.capture).card(), gone);
        if is_back() {
            return;
        }
        let failed = |why: String| {
            lock(&self.ended).get_or_insert(Ended::Failed(why));
        };
        if !losses.goes_on(self.began.elapsed()) {
            return failed(format!("the graphics card was reset again and again ({why})"));
        }
        let mut last = String::new();
        for wait in Losses::TRIES {
            let until = Instant::now() + wait;
            while Instant::now() < until {
                if self.stop.load(Ordering::Acquire) || lock(&self.ended).is_some() || is_back() {
                    return;
                }
                std::thread::sleep(ASK / 5);
            }
            let source = lock(&self.capture).source();
            let opened = Card::open().and_then(|card| Capture::start(Arc::new(card), source));
            match opened {
                Ok(new) => {
                    let mut capture = lock(&self.capture);
                    // Something else was chosen meanwhile, and has a card of its own.
                    if Arc::ptr_eq(capture.card(), gone) {
                        *capture = Arc::new(new);
                    }
                    lock(&self.notes).push(Note::Reset { why });
                    return;
                }
                Err(e) => last = format!("{e:#}"),
            }
        }
        failed(format!("the graphics card didn't come back ({why}): {last}"));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Main,
    Low,
}

impl Which {
    pub fn name(self) -> &'static str {
        match self {
            Self::Main => MAIN,
            Self::Low => LOW,
        }
    }

    fn copy(self, choice: Choice, limits: Limits) -> Copy {
        match self {
            Self::Main => choice.main(limits),
            Self::Low => choice.low(limits),
        }
    }

    /// The most it may ever be, whatever is chosen later: a track says it once.
    fn most(self, limits: Limits) -> Copy {
        self.copy(Choice::default(), limits)
    }
}

/// One track, seen from outside its thread.
pub struct Line {
    which: Which,
    source: NativeVideoSource,
    track: Mutex<Option<LocalVideoTrack>>,
    /// Whether anyone has ever had the track. The video server only says that nobody watches after someone did.
    taken: AtomicBool,
    /// What the connection takes, in bits a second; 0 until it's known. It's said once, and outlives an encoder.
    target: AtomicU32,
    /// The second being counted.
    now: Mutex<Sent>,
}

impl Line {
    /// Inside tokio, as LiveKit's library asks.
    pub fn new(which: Which, limits: Limits) -> Arc<Self> {
        let Copy { width, height, .. } = which.most(limits);
        Arc::new(Self {
            which,
            source: NativeVideoSource::new_encoded(VideoResolution { width, height }),
            track: Mutex::new(None),
            taken: AtomicBool::new(false),
            target: AtomicU32::new(0),
            now: Mutex::default(),
        })
    }

    pub fn name(&self) -> &'static str {
        self.which.name()
    }

    /// A new track for these pictures, to be sent to a room. What an older one said no longer counts.
    pub fn track(&self) -> LocalVideoTrack {
        let source = RtcVideoSource::Native(self.source.clone());
        let track = LocalVideoTrack::create_video_track(self.name(), source);
        self.taken.store(false, Ordering::Release);
        self.target.store(0, Ordering::Release);
        *lock(&self.track) = Some(track.clone());
        track
    }

    pub fn options(&self, limits: Limits) -> TrackPublishOptions {
        let most = self.which.most(limits);
        TrackPublishOptions {
            source: livekit::track::TrackSource::Screenshare,
            video_codec: VideoCodec::H264,
            video_encoder: VideoEncoderBackend::PreEncoded,
            simulcast: false,
            video_encoding: Some(VideoEncoding {
                max_bitrate: most.limit.into(),
                max_framerate: most.fps.into(),
            }),
            ..Default::default()
        }
    }

    /// Someone has it, from now on.
    pub fn taken(&self) {
        self.taken.store(true, Ordering::Release);
    }

    pub fn is_taken(&self) -> bool {
        self.taken.load(Ordering::Acquire)
    }

    pub fn no_track(&self) {
        *lock(&self.track) = None;
    }

    /// The last second, which begins again.
    pub fn report(&self) -> Sent {
        let mut now = lock(&self.now);
        let last = *now;
        *now = Sent {
            due: 0,
            sent: 0,
            bits: 0,
            slowest_ms: 0.0,
            ..last
        };
        last
    }

    /// The video server says when nobody has it on their screen.
    fn watched(&self) -> bool {
        if !self.is_taken() {
            return false;
        }
        let track = lock(&self.track).clone();
        track.is_some_and(|track| track.publishing_layers().iter().any(|layer| layer.active))
    }

    fn send(&self, frame: &Frame, copy: Copy, took: Duration) {
        self.source.capture_encoded_frame(&EncodedVideoFrame {
            codec: EncodedVideoCodec::H264,
            payload: &frame.bytes,
            timestamp_us: frame.time_us,
            frame_type: if frame.whole {
                EncodedFrameType::Key
            } else {
                EncodedFrameType::Delta
            },
            resolution: VideoResolution {
                width: copy.width,
                height: copy.height,
            },
            frame_metadata: None,
        });
        let mut now = lock(&self.now);
        now.sent += 1;
        now.bits += frame.bytes.len() as u64 * 8;
        now.slowest_ms = now.slowest_ms.max(took.as_secs_f32() * 1e3);
    }
}

/// An encoder and what it needs.
struct Bench {
    card: Arc<Card>,
    copy: Copy,
    encoder: Box<dyn Encoder>,
    pictures: Vec<ID3D11Texture2D>,
    next: usize,
    scaler: Option<Scaler>,
    bits: u32,
}

impl Bench {
    fn open(card: &Arc<Card>, making: Making, copy: Copy) -> Result<Self> {
        let size = (copy.width, copy.height);
        Ok(Self {
            encoder: encode::open(making.way, card, copy)?,
            pictures: (0..AT_ONCE)
                .map(|_| card.texture(size, DXGI_FORMAT_NV12, For::Encoding))
                .collect::<Result<_>>()?,
            next: 0,
            scaler: None,
            bits: copy.limit,
            card: card.clone(),
            copy,
        })
    }

    /// Follows what the connection takes, but not every small step: each one costs the picture a little.
    fn limit(&mut self, target: u32) {
        let bits = target.clamp(LEAST_BITS.min(self.copy.limit), self.copy.limit);
        let back_to_all = bits == self.copy.limit && self.bits != bits;
        if back_to_all || bits.abs_diff(self.bits) > self.bits / 20 {
            self.bits = bits;
            self.encoder.limit(bits);
        }
    }

    fn send(&mut self, capture: &Capture, time_us: i64, whole: bool) -> Result<bool> {
        let onto = &self.pictures[self.next];
        {
            let picture = capture.picture();
            let picture = picture.as_ref().context("there's no picture yet")?;
            if self
                .scaler
                .as_ref()
                .is_none_or(|scaler| scaler.from != picture.size)
            {
                let into = (self.copy.width, self.copy.height);
                self.scaler = Some(Scaler::new(&self.card, picture.size, into, true)?);
            }
            if let Some(scaler) = &self.scaler {
                scaler.draw(&picture.texture, onto)?;
            }
        }
        let taken = self.encoder.send(onto, time_us, whole)?;
        if taken {
            self.next = (self.next + 1) % self.pictures.len();
        }
        Ok(taken)
    }
}

/// Runs until the share stops.
pub fn run(common: &Common, line: &Line) {
    // A busy game shouldn't keep it waiting; it uses little.
    // SAFETY: this thread, which is ours.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    while !common.stop.load(Ordering::Acquire) && lock(&common.ended).is_none() {
        let card = lock(&common.capture).card().clone();
        // Before anything is asked of it, too: what's made on a card that's gone may do worse than say no.
        if let Some(why) = card.lost() {
            common.come_back(&card, why);
            continue;
        }
        let asked = *lock(&common.asked);
        let most = line.which.copy(asked.choice, asked.limits);
        let made = asked.making.of(most, asked.limits);
        let done = Bench::open(&card, asked.making, made)
            .and_then(|mut bench| make(common, line, &mut bench, asked));
        // Whatever went wrong on it says nothing about the way it's encoded.
        if card.lost().is_some() {
            continue;
        }
        match done {
            Ok(End::Changed) => {}
            Ok(End::Slow) => {
                let to = asked.making.slower(asked.choice, asked.limits);
                common.give_way(asked.making, to, || {
                    "it couldn't keep up at 30 pictures a second".into()
                });
            }
            Err(e) => common.give_way(asked.making, asked.making.another(), || format!("{e:#}")),
        }
    }
}

enum End {
    /// Something else is asked for, or it's over.
    Changed,
    Slow,
}

fn make(common: &Common, line: &Line, bench: &mut Bench, asked: Asked) -> Result<End> {
    let copy = bench.copy;
    let since = |begin: Instant| begin.elapsed();
    let (mut pace, mut health, mut budget) = (Pace::default(), Health::default(), Budget::default());
    // The first one is always whole.
    let (mut watched, mut whole, mut waiting) = (false, true, false);
    let (mut last_time, mut rhythm, mut used) = (-1, Rhythm { fps: copy.fps }, 0);
    let mut target = line.target.load(Ordering::Acquire);
    if target > 0 {
        bench.limit(target);
    }
    let (mut asked_at, mut second, mut due, mut sent) = (None::<Instant>, Instant::now(), 0, 0);
    loop {
        if asked_at.is_none_or(|at| since(at) >= ASK) {
            asked_at = Some(Instant::now());
            if common.stop.load(Ordering::Acquire)
                || lock(&common.ended).is_some()
                || *lock(&common.asked) != asked
                || !Arc::ptr_eq(lock(&common.capture).card(), &bench.card)
                // Asked, because an encoder may only go quiet, and nobody may be watching.
                || bench.card.lost().is_some()
            {
                return Ok(End::Changed);
            }
            let now = line.watched();
            if now && !watched {
                // Whoever comes can't use what came before.
                (whole, second, due, sent, used) = (true, Instant::now(), 0, 0, 0);
            }
            watched = now;
            let mut seen = lock(&line.now);
            (seen.watched, seen.width, seen.height, seen.target) = (watched, copy.width, copy.height, target);
        }
        if let Some(rate) = line.source.take_rate_control_request() {
            target = u32::try_from(rate.target_bitrate_bps).unwrap_or(u32::MAX);
            line.target.store(target, Ordering::Release);
            // Nothing for a moment is the server pausing it, which is heard above.
            if target > 0 {
                bench.limit(target);
            }
        }
        whole |= line.source.take_keyframe_request();

        while let Some(frame) = bench.encoder.take()? {
            let now = common.began.elapsed().as_micros() as i64;
            let took = Duration::from_micros((now - frame.time_us).max(0) as u64);
            line.send(&frame, copy, took);
            sent += 1;
            let bits = frame.bytes.len() as u64 * 8;
            used += bits;
            budget.sent(bits);
        }
        if !watched {
            std::thread::sleep(ASK / 5);
            continue;
        }

        let capture = lock(&common.capture).clone();
        if !Arc::ptr_eq(capture.card(), &bench.card) {
            return Ok(End::Changed);
        }
        let now = common.began.elapsed();
        if budget.allows(now, bench.bits) && pace.sends(now, capture.count(), rhythm.fps) {
            waiting = true;
            due += 1;
            lock(&line.now).due += 1;
        }
        // Another window may have taken its place just now, and has nothing yet.
        if waiting && capture.count() > 0 && bench.encoder.ready()? {
            let time = (common.began.elapsed().as_micros() as i64).max(last_time + 1);
            if bench.send(&capture, time, whole)? {
                (waiting, whole, last_time) = (false, false, time);
                continue;
            }
        }
        if since(second) >= Duration::from_secs(1) {
            if health.gave_up(due, sent) {
                return Ok(End::Slow);
            }
            rhythm.second(copy, used, target);
            (second, due, sent, used) = (Instant::now(), 0, 0, 0);
        }
        std::thread::sleep(LOOK);
    }
}
