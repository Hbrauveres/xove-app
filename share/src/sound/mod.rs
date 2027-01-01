//! The sound of what I share. Another program records it (`recorder.rs`), because Windows sometimes never answers whoever
//! asks for a sound. A thread here opens that one (`opened.rs`), says whose sound to record, hears it without ever waiting, and
//! sends what came as a track of its own beside the picture. Whose sound it is, and its pace, are rules in `core`, in `sound` and `recording`.
pub(crate) mod apps;
pub(crate) mod desk;
mod listen;
pub(crate) mod opened;
pub(crate) mod programs;
pub(crate) mod recorder;

use crate::{
    send::{Common, lock},
    sources::Source,
};
use anyhow::{Context as _, Result, bail};
use livekit::{
    options::{AudioEncoding, TrackPublishOptions},
    track::{LocalAudioTrack, TrackSource},
    webrtc::{
        audio_frame::AudioFrame,
        audio_source::{AudioSourceOptions, RtcAudioSource, native::NativeAudioSource},
    },
};
use opened::{Opened, Program};
use std::{
    borrow::Cow,
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Waker},
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use xove_core::{
    apps::Apps,
    recording::{Heard, Late, Limits, Order, Patience, Record, Word, Words},
    sharing::Note,
    sound::{Beat, PART, RATE, Target, Voice, of_window},
};

/// The track's name. Whoever gets it knows it by its kind, a shared screen's sound.
pub const SOUND: &str = "screen-sound";
/// As the web app sends it: music, and not a voice.
const BITS: u64 = 128_000;
/// How often it looks for what came.
const LOOK: Duration = Duration::from_millis(5);
/// What records gets this long to let go of the sound: a little more than it gives itself.
const GRACE: Duration = Duration::from_millis(1500);

/// What's asked of the program that records.
#[derive(Default)]
struct Wish {
    /// Grows with each change.
    number: u32,
    /// Nobody knows it yet while it's looked up whose a window is.
    record: Option<Record>,
    /// Nothing that was recorded before this one goes to anyone: it took something away.
    cut: u32,
}

impl Wish {
    fn is(&mut self, record: Record) {
        if self.record.as_ref() == Some(&record) {
            return;
        }
        self.number += 1;
        if self.record.as_ref().is_none_or(|before| before.loses(&record)) {
            self.cut = self.number;
        }
        self.record = Some(record);
    }
}

/// One program that records, from its start to its end. Letting go of it never waits: a thread sees to the end.
pub struct Recording {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Heard>>,
    wish: Arc<Mutex<Wish>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Who hears of it.
pub struct Hears<Out, LeftOut, Fails> {
    /// A hundredth of a second, a hundred times a second, from now on. It's never kept waiting.
    pub out: Out,
    /// An app that can't be recorded, and why. The others go on.
    pub left_out: LeftOut,
    /// Why nothing can be, once, when nothing records any more.
    pub fails: Fails,
}

impl Recording {
    pub fn start<Out, LeftOut, Fails>(
        what: impl FnOnce() -> Result<(Program, Record)> + Send + 'static,
        limits: Limits,
        hears: Hears<Out, LeftOut, Fails>,
    ) -> Self
    where
        Out: FnMut(Vec<i16>) + Send + 'static,
        LeftOut: FnMut(String) + Send + 'static,
        Fails: FnOnce(String) + Send + 'static,
    {
        let recording = Self {
            stop: Arc::default(),
            state: Arc::new(Mutex::new(Heard::Starts)),
            wish: Arc::default(),
        };
        let (stop, state, wish) = (
            recording.stop.clone(),
            recording.state.clone(),
            recording.wish.clone(),
        );
        let Hears {
            mut out,
            mut left_out,
            fails,
        } = hears;
        let thread = std::thread::Builder::new().name("my sound".into());
        let started = thread.spawn(move || {
            let records = what().and_then(|(program, record)| {
                {
                    // It may have been changed already.
                    let mut wish = lock(&wish);
                    if wish.record.is_none() {
                        wish.is(record);
                    }
                }
                let following = Following {
                    limits,
                    stop: &stop,
                    state: &state,
                    wish: &wish,
                };
                following.run(&program, &mut out, &mut left_out)
            });
            if let Err(e) = records
                && !stop.load(Ordering::Acquire)
            {
                *lock(&state) = Heard::Failed;
                fails(format!("{e:#}"));
            }
        });
        if started.is_err() {
            *lock(&recording.state) = Heard::Failed;
        }
        recording
    }

    /// From now on. Once this is back, nothing goes of what shouldn't any more.
    pub fn change(&self, record: Record) {
        lock(&self.wish).is(record);
    }

    pub fn state(&self) -> Heard {
        *lock(&self.state)
    }
}

/// The thread that follows what records.
struct Following<'a> {
    limits: Limits,
    stop: &'a AtomicBool,
    state: &'a Mutex<Heard>,
    wish: &'a Mutex<Wish>,
}

impl Following<'_> {
    fn run(
        &self,
        program: &Program,
        out: &mut impl FnMut(Vec<i16>),
        left_out: &mut impl FnMut(String),
    ) -> Result<()> {
        // SAFETY: this thread, which is ours.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
        let began = Instant::now();
        let mut opened = Opened::open(program)?;
        let heard = self.follow(&mut opened, began, out, left_out);
        let gone = opened.end(if heard.is_ok() { GRACE } else { Duration::ZERO });
        if gone {
            heard
        } else {
            heard.context("and Windows doesn't let what records end")
        }
    }

    /// Until it's stopped, or something is wrong.
    fn follow(
        &self,
        opened: &mut Opened,
        began: Instant,
        out: &mut impl FnMut(Vec<i16>),
        left_out: &mut impl FnMut(String),
    ) -> Result<()> {
        let (mut came, mut words, mut voice) = (Vec::new(), Words::default(), Voice::default());
        let (mut beat, mut patience) = (Beat::default(), Patience::new(self.limits));
        // The last order it was given, and the last one that it follows.
        let (mut told, mut took) = (0, 0);
        while !self.stop.load(Ordering::Acquire) {
            std::thread::sleep(LOOK);
            // Of many quick changes only the last one is told.
            let can_tell = opened.is_told();
            if let Ok(true) = can_tell {
                let wish = lock(self.wish);
                if let Some(record) = wish.record.clone().filter(|_| wish.number != told) {
                    told = wish.number;
                    let order = Order { number: told, record };
                    opened.tell(&order.bytes().context("too many apps were chosen")?);
                }
            }
            let ended = opened.hear(&mut came);
            let now = began.elapsed();
            let Ok(said) = words.came(&came) else {
                bail!("what records says something else");
            };
            for word in said {
                if let Word::Took(number) = word {
                    if number > told {
                        bail!("what records says something else");
                    }
                    took = number;
                }
                // One that goes on without doing what it's told is as one that doesn't answer.
                if took == told || matches!(word, Word::Took(_)) {
                    patience.hears(now, &word);
                }
                match word {
                    Word::Ready => *lock(self.state) = Heard::Goes,
                    Word::Samples(samples) if took >= lock(self.wish).cut => voice.came(samples),
                    Word::Quiet | Word::Took(_) | Word::Samples(_) => {}
                    Word::LeftOut(why) => left_out(why),
                    Word::Failed(why) => bail!(why),
                }
            }
            // What it said before it ended says more.
            ended?;
            can_tell?;
            match patience.is_over(now) {
                None => {}
                Some(Late::Start) => bail!("it didn't start in time"),
                Some(Late::Answer) => bail!("it stopped answering"),
            }
            for _ in 0..beat.due(now) {
                // Held until it's gone, so that `change` comes before it or after it.
                let wish = lock(self.wish);
                if took < wish.cut {
                    voice = Voice::default();
                }
                out(voice.part());
            }
        }
        Ok(())
    }
}

/// The sound of a share, and its track. The track stays the same one while what's recorded changes.
pub struct Hearing {
    common: Arc<Common>,
    out: NativeAudioSource,
    goes: Arc<AtomicBool>,
    now: Option<(Source, Recording)>,
}

impl Hearing {
    /// It records nothing yet.
    pub fn new(common: &Arc<Common>) -> Self {
        // WebRTC has one set of these for everything that's sent, the last one it's told. They're my voice's: what's pushed
        // here never goes through them.
        let options = AudioSourceOptions {
            echo_cancellation: true,
            noise_suppression: true,
            auto_gain_control: true,
        };
        Self {
            common: common.clone(),
            out: NativeAudioSource::new(options, RATE, 2, 0),
            goes: Arc::default(),
            now: None,
        }
    }

    /// The sound of this from now on, and of a screen only what goes of `apps`. What already goes isn't touched, and what
    /// failed is tried again.
    pub fn record(&mut self, source: Source, apps: &Apps) {
        if let Some((before, recording)) = &self.now
            && has_the_same(*before, source)
            && recording.state() != Heard::Failed
        {
            if let Some(record) = changed(source, apps) {
                recording.change(record);
            }
            return;
        }
        // The one before is told to stop first.
        self.now = None;
        let (out, goes, common) = (self.out.clone(), self.goes.clone(), self.common.clone());
        let (notes, apps) = (common.clone(), apps.clone());
        let recording = Recording::start(
            move || Ok((Program::recorder()?, whose(source, apps)?)),
            Limits::default(),
            Hears {
                out: move |part| {
                    if goes.load(Ordering::Acquire) {
                        send(&out, part);
                    }
                },
                left_out: move |why| lock(&notes.notes).push(Note::LeftOut { why }),
                fails: move |why| lock(&common.notes).push(Note::NoSound { why }),
            },
        );
        self.now = Some((source, recording));
    }

    /// None when there's nothing to send in it.
    pub fn track(&self) -> Option<LocalAudioTrack> {
        let goes = !matches!(self.state(), Heard::Not | Heard::Failed);
        let source = RtcAudioSource::Native(self.out.clone());
        goes.then(|| LocalAudioTrack::create_audio_track(SOUND, source))
    }

    /// Whether it goes to whoever has the track. When it doesn't, not even silence does.
    pub fn let_go(&self, goes: bool) {
        self.goes.store(goes, Ordering::Release);
    }

    pub fn state(&self) -> Heard {
        self.now
            .as_ref()
            .map_or(Heard::Not, |(_, recording)| recording.state())
    }
}

/// A screen's sound is the PC's, whichever screen it is.
fn has_the_same(one: Source, other: Source) -> bool {
    one == other || matches!((one, other), (Source::Screen(_), Source::Screen(_)))
}

/// What another choice of apps changes of a recording. A window has only its own, whatever is chosen for a screen.
pub(crate) fn changed(source: Source, apps: &Apps) -> Option<Record> {
    matches!(source, Source::Screen(_)).then(|| Record::Screen(apps.clone()))
}

fn whose(source: Source, apps: Apps) -> Result<Record> {
    let Source::Window(window) = source else {
        return Ok(Record::Screen(apps));
    };
    let all = programs::all()?;
    let id = programs::of_window(window, &all).context("nobody knows whose window it is")?;
    match of_window(id, std::process::id(), programs::desktop(), &all) {
        Some(Target::Program(id)) => Ok(Record::Window(id)),
        _ => bail!("this program can't be recorded without Xovê"),
    }
}

/// Stereo, with nothing left out when it's quiet.
pub fn options() -> TrackPublishOptions {
    TrackPublishOptions {
        source: TrackSource::ScreenshareAudio,
        audio_encoding: Some(AudioEncoding { max_bitrate: BITS }),
        dtx: false,
        // Sending each part twice is for voices: it would take the room of a whole second one.
        red: false,
        ..Default::default()
    }
}

pub(crate) fn send(out: &NativeAudioSource, part: Vec<i16>) {
    let frame = AudioFrame {
        data: Cow::Owned(part),
        sample_rate: RATE,
        num_channels: 2,
        samples_per_channel: PART as u32,
    };
    // Without a queue of its own it's done when it's first asked.
    let _ = pin!(out.capture_frame(&frame)).poll(&mut Context::from_waker(Waker::noop()));
}
