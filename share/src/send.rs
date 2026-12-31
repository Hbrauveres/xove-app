//! One track: a thread that takes the newest picture at its own pace, has it encoded and sends it.
use crate::{
    camera::{Cameras, Eye},
    capture::Capture,
    card::{Card, For, Scaler},
    encode::{self, Encoder, Frame},
    sources::{Chosen, Source},
};
use anyhow::{Context, Result, bail, ensure};
use livekit::{
    options::{TrackPublishOptions, VideoCodec, VideoEncoderBackend, VideoEncoding},
    track::{LocalVideoTrack, TrackSource},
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
use xove_core::{
    camera::CAMERA,
    sharing::{
        Budget, Choice, Comeback, Copy, Ended, GivesUp, Health, LOW, Limits, MAIN, Making, Note, Pace,
        Reopens, Rhythm, Sent,
    },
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
    pub comeback: Mutex<Comeback>,
    /// Held by whoever is opening the card again. It can take seconds.
    pub opening: Mutex<()>,
    /// Something else to capture, chosen while the card is away.
    pub wanted: Mutex<Option<Chosen>>,
    /// The screen that's captured has another number now.
    pub moved: AtomicBool,
    pub asked: Mutex<Asked>,
    pub ended: Mutex<Option<Ended>>,
    pub notes: Mutex<Vec<Note>>,
    pub stop: AtomicBool,
    pub began: Instant,
    /// Where another one comes from, when it's a camera.
    pub cameras: Option<Arc<dyn Cameras>>,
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

    pub fn is_over(&self) -> bool {
        self.stop.load(Ordering::Acquire) || lock(&self.ended).is_some()
    }

    /// Whether it waited all of it. The share may end meanwhile, or `on` say no.
    fn waits(&self, time: Duration, on: impl Fn() -> bool) -> bool {
        let until = Instant::now() + time;
        loop {
            if self.is_over() || !on() {
                return false;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(ASK / 5));
        }
    }

    /// Captures something else from now on. When the card is away, it waits for it as `come_back` does.
    pub fn show(&self, source: Source) -> Result<()> {
        let chosen = Chosen::new(source);
        *lock(&self.wanted) = Some(chosen.clone());
        let shown = self.capture_now(&chosen);
        *lock(&self.wanted) = None;
        shown
    }

    fn capture_now(&self, chosen: &Chosen) -> Result<()> {
        let mut source = chosen.source;
        // Every turn but the last one, the card was lost: after some of those the share is over.
        while !self.is_over() {
            let before = lock(&self.capture).clone();
            let card = before.card();
            if let Some(why) = card.lost() {
                self.come_back(card, why);
                // Its number may be another screen's now.
                source = chosen.now().context("it isn't there any more")?;
                continue;
            }
            if before.source() == source {
                return Ok(());
            }
            let new = Capture::start(card.clone(), source);
            if card.lost().is_some() {
                continue;
            }
            let new = Arc::new(new?);
            if self.is_over() {
                break;
            }
            // The old one goes with `before`, after the lock: closing it can take a moment.
            *lock(&self.capture) = new;
            return Ok(());
        }
        bail!("it isn't shared any more")
    }

    /// Another camera, from now on. The one before closes.
    pub fn show_camera(&self, eye: &Arc<Eye>) -> Result<()> {
        while !self.is_over() {
            let card = lock(&self.capture).card().clone();
            if let Some(why) = card.lost() {
                self.come_back(&card, why);
                continue;
            }
            let new = Capture::of_camera(card.clone(), eye.clone());
            if card.lost().is_some() {
                continue;
            }
            let new = Arc::new(new?);
            let old = {
                let mut capture = lock(&self.capture);
                // Asked with the lock held, as `close_camera` waits for it: none is left on after that one.
                if self.is_over() {
                    break;
                }
                std::mem::replace(&mut *capture, new)
            };
            // Whoever still draws its last picture doesn't keep it on.
            if let Some(old) = old.eye() {
                old.close();
            }
            return Ok(());
        }
        bail!("it isn't shared any more")
    }

    /// It's over: the camera's light goes off now, and not when the threads that use its pictures have noticed.
    pub fn close_camera(&self) {
        self.stop.store(true, Ordering::Release);
        let capture = lock(&self.capture).clone();
        if let Some(eye) = capture.eye() {
            eye.close();
        }
    }

    /// Windows took the card away. Opens it again, and what's captured with it: once, whoever asks first.
    fn come_back(&self, gone: &Arc<Card>, why: String) {
        let _alone = lock(&self.opening);
        let still_gone = || Arc::ptr_eq(lock(&self.capture).card(), gone);
        let mut last = why.clone();
        while !self.is_over() && still_gone() {
            let wait = lock(&self.comeback).lost(self.began.elapsed());
            let wait = match wait {
                Ok(wait) => wait,
                Err(gives_up) => {
                    let what = match gives_up {
                        GivesUp::Often => "was reset again and again",
                        GivesUp::NotBack => "didn't come back",
                    };
                    let why = format!("the graphics card {what} ({why}): {last}");
                    lock(&self.ended).get_or_insert(Ended::Failed(why));
                    return;
                }
            };
            if !self.waits(wait, still_gone) {
                return;
            }
            match self.open_again(gone) {
                Ok(new) => {
                    // Opening takes a moment, and Stop may have been pressed in it.
                    if self.is_over() {
                        return;
                    }
                    let old = {
                        let mut capture = lock(&self.capture);
                        std::mem::replace(&mut *capture, Arc::new(new))
                    };
                    drop(old);
                    lock(&self.comeback).is_back(self.began.elapsed());
                    lock(&self.notes).push(Note::Reset { why });
                    return;
                }
                Err(e) => last = format!("{e:#}"),
            }
        }
    }

    fn open_again(&self, gone: &Card) -> Result<Capture> {
        let card = Arc::new(Card::open()?);
        ensure!(!card.software || gone.software, "only the processor draws yet");
        let before = lock(&self.capture).clone();
        if let Some(eye) = before.eye() {
            // It stayed on, and has a picture already.
            let new = Capture::of_camera(card.clone(), eye.clone())?;
            if let Some(why) = card.lost() {
                bail!("it went again ({why})");
            }
            return Ok(new);
        }
        let same = before.source_now();
        let wanted = lock(&self.wanted).as_ref().and_then(Chosen::now);
        let other = wanted.and_then(|source| Capture::start(card.clone(), source).ok());
        let new = match other {
            Some(new) => new,
            None => Capture::start(card.clone(), same.context("the screen isn't back yet")?)?,
        };
        if Some(new.source()) == same {
            // Without it, nothing goes until the window is open again.
            let _ = new.go_on_from(&before);
        }
        if let Some(why) = card.lost() {
            bail!("it went again ({why})");
        }
        Ok(new)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Main,
    Low,
    Camera,
}

impl Which {
    pub fn name(self) -> &'static str {
        match self {
            Self::Main => MAIN,
            Self::Low => LOW,
            Self::Camera => CAMERA,
        }
    }

    fn copy(self, choice: Choice, limits: Limits) -> Copy {
        match self {
            Self::Main | Self::Camera => choice.main(limits),
            Self::Low => choice.low(limits),
        }
    }

    /// The most it may ever be, whatever is chosen later: a track says it once.
    fn most(self, limits: Limits) -> Copy {
        let most = if self == Self::Camera {
            xove_core::camera::SENT
        } else {
            Choice::default()
        };
        self.copy(most, limits)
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
            source: if self.which == Which::Camera {
                TrackSource::Camera
            } else {
                TrackSource::Screenshare
            },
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
    let mut reopens = Reopens::default();
    while !common.is_over() {
        let capture = lock(&common.capture).clone();
        let card = capture.card().clone();
        // Before anything is asked of it, too: what's made on a card that's gone may do worse than say no.
        if let Some(why) = card.lost() {
            common.come_back(&card, why);
            continue;
        }
        if common.moved.swap(false, Ordering::AcqRel) {
            // One that can't be captured is asked about again in a second, and in the end it's gone.
            if let Some(now) = capture.source_now() {
                let _ = common.capture_now(&Chosen::new(now));
            }
            continue;
        }
        drop(capture);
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
            Err(e) => {
                let again = reopens.failed(&lock(&common.comeback), common.began.elapsed());
                if let Some(wait) = again {
                    common.waits(wait, || {
                        lock(&common.asked).making == asked.making && card.lost().is_none()
                    });
                } else {
                    common.give_way(asked.making, asked.making.another(), || format!("{e:#}"));
                }
            }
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
            if line.which == Which::Main {
                // Without it, only a card that goes while the window is minimised is noticed.
                let _ = lock(&common.capture).clone().remember();
            }
            if common.is_over()
                || common.moved.load(Ordering::Acquire)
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
