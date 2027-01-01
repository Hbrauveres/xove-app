//! The sound of what I share. Another program records it (`recorder.rs`), because Windows sometimes never answers whoever
//! asks for a sound. A thread here opens that one (`opened.rs`), hears it without ever waiting, and sends what came as a
//! track of its own beside the picture. Whose sound it is, and its pace, are rules in `core`, in `sound` and `recording`.
pub(crate) mod apps;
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
    recording::{Heard, Late, Limits, Patience, Word, Words},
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

/// One program that records, from its start to its end. Letting go of it never waits: a thread sees to the end.
pub struct Recording {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Heard>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Recording {
    /// `out` hears a hundredth of a second, a hundred times a second, from now on. `fails` hears why it can't be, once, when
    /// nothing records any more.
    pub fn start(
        what: impl FnOnce() -> Result<(Program, Target)> + Send + 'static,
        limits: Limits,
        out: impl FnMut(Vec<i16>) + Send + 'static,
        fails: impl FnOnce(String) + Send + 'static,
    ) -> Self {
        let recording = Self {
            stop: Arc::default(),
            state: Arc::new(Mutex::new(Heard::Starts)),
        };
        let (stop, state) = (recording.stop.clone(), recording.state.clone());
        let thread = std::thread::Builder::new().name("my sound".into());
        let started = thread.spawn(move || {
            let records =
                what().and_then(|(program, target)| run(&program, target, limits, out, &stop, &state));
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

    pub fn state(&self) -> Heard {
        *lock(&self.state)
    }
}

fn run(
    program: &Program,
    target: Target,
    limits: Limits,
    out: impl FnMut(Vec<i16>),
    stop: &AtomicBool,
    state: &Mutex<Heard>,
) -> Result<()> {
    // SAFETY: this thread, which is ours.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    let began = Instant::now();
    let opened = Opened::open(program, target)?;
    let heard = follow(&opened, began, limits, out, stop, state);
    let gone = opened.end(if heard.is_ok() { GRACE } else { Duration::ZERO });
    if gone {
        heard
    } else {
        heard.context("and Windows doesn't let what records end")
    }
}

/// Until it's stopped, or something is wrong.
fn follow(
    opened: &Opened,
    began: Instant,
    limits: Limits,
    mut out: impl FnMut(Vec<i16>),
    stop: &AtomicBool,
    state: &Mutex<Heard>,
) -> Result<()> {
    let (mut came, mut words, mut voice) = (Vec::new(), Words::default(), Voice::default());
    let (mut beat, mut patience) = (Beat::default(), Patience::new(limits));
    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(LOOK);
        let ended = opened.hear(&mut came);
        let now = began.elapsed();
        let Ok(said) = words.came(&came) else {
            bail!("what records says something else");
        };
        for word in said {
            patience.hears(now, &word);
            match word {
                Word::Ready => *lock(state) = Heard::Goes,
                Word::Quiet => {}
                Word::Samples(samples) => voice.came(samples),
                Word::Failed(why) => bail!(why),
            }
        }
        ended?;
        match patience.is_over(now) {
            None => {}
            Some(Late::Start) => bail!("it didn't start in time"),
            Some(Late::Answer) => bail!("it stopped answering"),
        }
        for _ in 0..beat.due(now) {
            out(voice.part());
        }
    }
    Ok(())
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

    /// The sound of this from now on. What already goes isn't touched, and what failed is tried again.
    pub fn record(&mut self, source: Source) {
        if let Some((before, recording)) = &self.now
            && has_the_same(*before, source)
            && recording.state() != Heard::Failed
        {
            return;
        }
        // The one before is told to stop first.
        self.now = None;
        let (out, goes, common) = (self.out.clone(), self.goes.clone(), self.common.clone());
        let recording = Recording::start(
            move || Ok((Program::recorder()?, target(source)?)),
            Limits::default(),
            move |part| {
                if goes.load(Ordering::Acquire) {
                    send(&out, part);
                }
            },
            move |why| lock(&common.notes).push(Note::NoSound { why }),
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

/// Every screen has the whole PC's sound.
fn has_the_same(one: Source, other: Source) -> bool {
    one == other || matches!((one, other), (Source::Screen(_), Source::Screen(_)))
}

fn target(source: Source) -> Result<Target> {
    let Source::Window(window) = source else {
        return Ok(Target::AllButXove);
    };
    let all = programs::all()?;
    let id = programs::of_window(window, &all).context("nobody knows whose window it is")?;
    let target = of_window(id, std::process::id(), programs::desktop(), &all);
    target.context("this program can't be recorded without Xovê")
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
