//! The sound of what I share: each program is recorded by itself, all of them are added up, and the sum goes as a track of
//! its own beside the picture. Whose it is, and how it's added up, are rules in `core`, in `sound`.
pub(crate) mod listen;
pub(crate) mod programs;

use crate::{
    send::{Common, lock},
    sources::Source,
};
use anyhow::Result;
use listen::Listener;
use livekit::{
    options::{AudioEncoding, TrackPublishOptions},
    track::{LocalAudioTrack, TrackSource},
    webrtc::{
        audio_frame::AudioFrame,
        audio_source::{AudioSourceOptions, RtcAudioSource, native::NativeAudioSource},
    },
};
use std::{
    borrow::Cow,
    collections::HashMap,
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Waker},
    time::{Duration, Instant},
};
use windows::Win32::System::{
    Com::{COINIT_MULTITHREADED, CoInitializeEx},
    Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL},
};
use xove_core::{
    sharing::Note,
    sound::{Beat, Of, PART, RATE, Sound, Voice, mix, recorded},
};

/// The track's name. Whoever gets it knows it by its kind, a shared screen's sound.
pub const SOUND: &str = "screen-sound";
/// As the web app sends it: music, and not a voice.
const BITS: u64 = 128_000;
/// How often it's looked at which programs have sound.
const LOOK: Duration = Duration::from_millis(300);
/// One that can't be recorded is tried again after this.
const AGAIN: Duration = Duration::from_secs(5);

type Voices = Mutex<HashMap<u32, (Listener, Voice)>>;

/// While this is there, the sound is recorded. It only goes while it's `let_go`.
pub struct Hearing {
    out: NativeAudioSource,
    goes: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    how: Arc<Mutex<Sound>>,
    programs: Arc<AtomicUsize>,
    look: mpsc::Sender<()>,
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.goes.store(false, Ordering::Release);
        self.stop.store(true, Ordering::Release);
        self.look_again();
    }
}

impl Hearing {
    pub fn start(common: &Arc<Common>, sound: Sound) -> Result<Self> {
        let (look, asked) = mpsc::channel();
        let hearing = Self {
            out: NativeAudioSource::new(AudioSourceOptions::default(), RATE, 2, 0),
            goes: Arc::default(),
            stop: Arc::default(),
            how: Arc::new(Mutex::new(sound)),
            programs: Arc::default(),
            look,
        };
        let voices = Arc::new(Voices::default());
        let (out, goes, stop, heard) = (
            hearing.out.clone(),
            hearing.goes.clone(),
            hearing.stop.clone(),
            voices.clone(),
        );
        std::thread::Builder::new()
            .name("my sound".into())
            .spawn(move || adds_up(&heard, &out, &goes, &stop))?;
        let (common, how, stop, programs) = (
            common.clone(),
            hearing.how.clone(),
            hearing.stop.clone(),
            hearing.programs.clone(),
        );
        std::thread::Builder::new()
            .name("whose sound".into())
            .spawn(move || follows(&common, &how, &voices, &stop, &programs, &asked))?;
        Ok(hearing)
    }

    pub fn track(&self) -> LocalAudioTrack {
        LocalAudioTrack::create_audio_track(SOUND, RtcAudioSource::Native(self.out.clone()))
    }

    pub fn is(&self, sound: Sound) {
        *lock(&self.how) = sound;
        self.look_again();
    }

    /// What's shared is another thing now.
    pub fn look_again(&self) {
        let _ = self.look.send(());
    }

    /// Whether it goes to whoever has the track. When it doesn't, not even silence does.
    pub fn let_go(&self, goes: bool) {
        self.goes.store(goes, Ordering::Release);
    }

    /// How many programs are recorded.
    pub fn programs(&self) -> usize {
        self.programs.load(Ordering::Relaxed)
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

/// A hundred times a second, by the same clock as the pictures: a part of everyone's sound.
fn adds_up(voices: &Voices, out: &NativeAudioSource, goes: &AtomicBool, stop: &AtomicBool) {
    // SAFETY: this thread, which is ours.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    with_com();
    let (began, mut beat) = (Instant::now(), Beat::default());
    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(5));
        let due = beat.due(began.elapsed());
        if due == 0 {
            continue;
        }
        let mut voices = lock(voices);
        // One that fails is opened again by the other thread, which misses it.
        voices.retain(|_, (listener, voice)| listener.read(voice).is_ok());
        for _ in 0..due {
            let part = mix(voices.values_mut().map(|(_, voice)| voice));
            if goes.load(Ordering::Acquire) {
                send(out, part);
            }
        }
    }
}

/// Every thread that has a listener says this first.
pub(crate) fn with_com() {
    // SAFETY: a thread that has it already says so, and that's as good.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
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

/// Keeps `voices` to the programs that should be heard now.
fn follows(
    common: &Common,
    how: &Mutex<Sound>,
    voices: &Voices,
    stop: &AtomicBool,
    count: &AtomicUsize,
    asked: &mpsc::Receiver<()>,
) {
    let mut said = false;
    let mut tell = |why: String| {
        if !std::mem::replace(&mut said, true) {
            lock(&common.notes).push(Note::NoSound { why });
        }
    };
    with_com();
    let mut failed: HashMap<u32, Instant> = HashMap::new();
    while !stop.load(Ordering::Acquire) && !common.stop.load(Ordering::Acquire) {
        let source = lock(&common.capture).source();
        let whose = whose(source, *lock(how)).unwrap_or_else(|e| {
            tell(format!("{e:#}"));
            Vec::new()
        });
        lock(voices).retain(|id, _| whose.contains(id));
        failed.retain(|id, at| whose.contains(id) && at.elapsed() < AGAIN);
        for id in whose {
            if failed.contains_key(&id) || lock(voices).contains_key(&id) {
                continue;
            }
            match Listener::start(id) {
                Ok(listener) => {
                    lock(voices).insert(id, (listener, Voice::default()));
                }
                Err(e) => {
                    failed.insert(id, Instant::now());
                    tell(format!("{e:#}"));
                }
            }
        }
        count.store(lock(voices).len(), Ordering::Relaxed);
        // Several asks at once are one.
        let _ = asked.recv_timeout(LOOK);
        while asked.try_recv().is_ok() {}
    }
    lock(voices).clear();
}

fn whose(source: Source, sound: Sound) -> Result<Vec<u32>> {
    let all = programs::all()?;
    let (of, playing) = match source {
        Source::Window(window) => match programs::of_window(window, &all) {
            Some(id) => (Of::Window(id), Vec::new()),
            None => return Ok(Vec::new()),
        },
        Source::Screen(_) => (Of::Screen, programs::playing()?),
    };
    Ok(recorded(
        of,
        sound.without_discord,
        programs::apart(),
        &playing,
        &all,
    ))
}
