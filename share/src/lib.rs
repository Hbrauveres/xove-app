//! Xovê's screen and camera: capturing a window, a whole screen or a camera, encoding it and sending it to a room. A screen
//! goes as two tracks and a camera as one. The rules of how much and how often are in `core`, in `sharing`. My microphone
//! is opened here too.
pub mod camera;
mod capture;
mod card;
mod encode;
mod microphone;
mod mirror;
mod send;
mod sound;
mod sources;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

pub use capture::{Microphone, WindowsCameras};
pub use microphone::{Listed, NotOpen, microphones, options as voice_options};
pub use mirror::{Mirrored, Place};
pub use sound::{
    apps::{AppHeard, apps_heard},
    recorder::record_if_asked,
};
pub use sources::{
    CameraId, Photographer, Screen, ScreenId, Small, Source, Window, WindowId, icon, is_seen_on, screens,
    windows,
};

use anyhow::{Context, Result, anyhow, bail};
use camera::{Allowed, Cameras, Else, Eye};
use capture::Capture;
use card::Card;
use livekit::{Room, RoomEvent, track::LocalTrack};
use send::{Asked, Common, Line, Which, lock};
use sound::{Hearing, SOUND};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};
use xove_core::{
    camera::NoCamera,
    press::Press,
    recording::Heard,
    room::Kind,
    sharing::{Choice, Connection, Ended, Limits, Making, Note, Report},
    sound::Sound,
};

/// What a press on Share is for: this, with its sound or without it. A camera has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub source: Source,
    pub sound: Sound,
}

/// What a press that opens the picker is for: small pictures of what's there, which stay on this PC.
pub struct Looking;

/// My screen or my camera, while it's shared. Letting go of it stops everything.
///
/// It outlives a connection: after a new one, `publish` again. What's shared and how can change without the tracks changing,
/// so nobody who watches sees it stop.
pub struct Share {
    common: Arc<Common>,
    main: Arc<Line>,
    /// A camera is small already, and has none.
    low: Option<Arc<Line>>,
    /// While its sound is shared too.
    hearing: Mutex<Option<Hearing>>,
    counted: AtomicU64,
}

impl Share {
    /// Begins to capture. Nobody gets it before `publish`.
    pub async fn start(press: &Press<Shown>, choice: Choice, limits: Limits) -> Result<Self> {
        Self::start_as(press, choice, limits, Making::default()).await
    }

    /// The same, from a way of encoding on.
    pub async fn start_as(
        press: &Press<Shown>,
        choice: Choice,
        limits: Limits,
        making: Making,
    ) -> Result<Self> {
        let source = press.what().source;
        let capture =
            tokio::task::spawn_blocking(move || Capture::start(Arc::new(Card::open()?), source)).await??;
        let lines = [Which::Main, Which::Low];
        let asked = Asked {
            choice,
            limits,
            making,
        };
        Self::begin(capture, None, &lines, asked)
    }

    /// Turns the camera on that was pressed for. When it isn't there any more `or` says whether another one may take its
    /// place. Nobody gets it before `publish`. Letting go of the answer before it comes turns it off again.
    pub async fn film(
        press: &Press<Shown>,
        cameras: Arc<dyn Cameras>,
        or: Else,
        limits: Limits,
    ) -> Result<Self, NoCamera> {
        let wanted = Wanted::default();
        let (still, its) = (wanted.0.clone(), cameras.clone());
        let failed = |e: anyhow::Error| NoCamera::Failed(format!("{e:#}"));
        let allowed = Allowed::by(press).ok_or_else(|| failed(anyhow!("it wasn't pressed for a camera")))?;
        let opened = tokio::task::spawn_blocking(move || {
            let eye = Eye::open(allowed, its, or, || !still.load(Ordering::Acquire))?;
            let capture = Card::open().and_then(|card| Capture::of_camera(Arc::new(card), eye));
            capture.map_err(failed)
        });
        let capture = opened.await.map_err(|e| failed(e.into()))??;
        let asked = Asked {
            choice: xove_core::camera::SENT,
            limits,
            making: Making::default(),
        };
        Self::begin(capture, Some(cameras), &[Which::Camera], asked).map_err(failed)
    }

    fn begin(
        capture: Capture,
        cameras: Option<Arc<dyn Cameras>>,
        lines: &[Which],
        asked: Asked,
    ) -> Result<Self> {
        let lines: Vec<_> = lines
            .iter()
            .map(|which| Line::new(*which, asked.limits))
            .collect();
        let common = Arc::new(Common {
            capture: Mutex::new(Arc::new(capture)),
            comeback: Mutex::default(),
            opening: Mutex::default(),
            wanted: Mutex::default(),
            moved: AtomicBool::new(false),
            asked: Mutex::new(asked),
            ended: Mutex::new(None),
            notes: Mutex::default(),
            stop: AtomicBool::new(false),
            began: Instant::now(),
            cameras,
        });
        for line in &lines {
            let (common, line) = (common.clone(), line.clone());
            std::thread::Builder::new()
                .name("sharing".into())
                .spawn(move || send::run(&common, &line))?;
        }
        let mut lines = lines.into_iter();
        Ok(Self {
            common,
            main: lines.next().context("it has no track")?,
            low: lines.next(),
            hearing: Mutex::default(),
            counted: AtomicU64::new(0),
        })
    }

    fn lines(&self) -> impl Iterator<Item = &Arc<Line>> {
        std::iter::once(&self.main).chain(&self.low)
    }

    fn is_camera(&self) -> bool {
        self.common.cameras.is_some()
    }

    /// Sends it to this room, and what the API has to know to show it there.
    pub async fn publish(&self, room: &Room) -> Result<Connection> {
        let me = room.local_participant();
        let limits = lock(&self.common.asked).limits;
        self.hear_who_takes_it(room);
        for line in self.lines() {
            me.publish_track(LocalTrack::Video(line.track()), line.options(limits))
                .await?;
        }
        // Without it the picture goes all the same.
        if let Err(e) = self.publish_sound(room).await {
            let why = format!("not sent: {e:#}");
            lock(&self.common.notes).push(Note::NoSound { why });
        }
        self.connection(room).context("it isn't in the room")
    }

    /// Whether the sound of what's shared now goes with it, and which apps' of a screen's. What was turned off is in nothing
    /// that goes after this. It's the one thing that begins to record, and after a failure
    /// nothing else does so again. It never waits. Once it's in a room,
    /// `publish_sound` puts the sound there or takes it out.
    pub fn hear(&self, press: &Press<Shown>) {
        if self.is_camera() {
            return;
        }
        let source = self.source();
        let mut hearing = lock(&self.hearing);
        let sound = &press.what().sound;
        if sound.on {
            hearing
                .get_or_insert_with(|| Hearing::new(&self.common))
                .record(source, &sound.apps);
        } else {
            *hearing = None;
        }
    }

    /// Nothing of it is recorded any more. It's no way to record: that's `hear`'s, with a press.
    pub fn silence(&self) {
        *lock(&self.hearing) = None;
    }

    /// Someone who looks after the room turned its sound off at the video server.
    pub fn is_silenced(&self, room: &Room) -> bool {
        let sent = room.local_participant().track_publications();
        !self.is_camera() && sent.values().any(|one| one.name() == SOUND && one.is_muted())
    }

    /// Makes the room as it is here: with the sound while it's recorded, and without it when it isn't or can't be.
    pub async fn publish_sound(&self, room: &Room) -> Result<()> {
        // The sound that's in the room is my screen's.
        if self.is_camera() {
            return Ok(());
        }
        let me = room.local_participant();
        let sent = me.track_publications().into_values();
        let sent = sent.into_iter().find(|sent| sent.name() == SOUND);
        let track = lock(&self.hearing).as_ref().and_then(Hearing::track);
        match (track, sent) {
            (Some(track), None) => {
                me.publish_track(LocalTrack::Audio(track), sound::options())
                    .await?;
            }
            (None, Some(sent)) => {
                me.unpublish_track(&sent.sid()).await?;
            }
            _ => {}
        }
        if let Some(hearing) = lock(&self.hearing).as_ref() {
            hearing.let_go(true);
        }
        Ok(())
    }

    /// Until each track was taken once, or the room is over.
    fn hear_who_takes_it(&self, room: &Room) {
        let mut events = room.subscribe();
        let lines: Vec<_> = self.lines().cloned().collect();
        tokio::spawn(async move {
            // After a cut the library sends both again, and the same one can be taken twice.
            while !lines.iter().all(|line| line.is_taken()) {
                match events.recv().await {
                    Some(RoomEvent::LocalTrackSubscribed { track }) => {
                        if let Some(line) = lines.iter().find(|line| line.name() == track.name()) {
                            line.taken();
                        }
                    }
                    Some(_) => {}
                    None => return,
                }
            }
        });
    }

    /// What the API has to know now. After a cut, the library may have sent it again as another track.
    pub fn connection(&self, room: &Room) -> Option<Connection> {
        let me = room.local_participant();
        let sent = me.track_publications().into_values();
        let main = sent.into_iter().find(|sent| sent.name() == self.main.name())?;
        Some(Connection {
            participant: me.sid().to_string(),
            track: main.sid().to_string(),
        })
    }

    /// Nothing more goes, at once. The tracks are still there, until `unpublish`.
    pub fn hush(&self) {
        self.lines().for_each(|line| line.no_track());
        if let Some(hearing) = lock(&self.hearing).as_ref() {
            hearing.let_go(false);
        }
    }

    /// Takes it out of this room. It can be sent again, there or to another.
    pub async fn unpublish(&self, room: &Room) {
        self.hush();
        let me = room.local_participant();
        for (sid, sent) in me.track_publications() {
            let name = sent.name();
            // My screen and my camera are there each by itself.
            if self.lines().any(|line| line.name() == name) || (!self.is_camera() && name == SOUND) {
                // It's gone already when the connection is.
                let _ = me.unpublish_track(&sid).await;
            }
        }
    }

    /// From the next picture on.
    pub fn change(&self, choice: Choice) {
        let mut asked = lock(&self.common.asked);
        // Whoever asks again has perhaps closed what was in the way, or asks for less.
        asked.making.halved = false;
        asked.choice = choice;
    }

    /// Another window, screen or camera, in the same tracks. When it can't be captured, the one before stays.
    pub async fn show(&self, press: &Press<Shown>) -> Result<()> {
        let (common, source) = (self.common.clone(), press.what().source);
        let allowed = Allowed::by(press);
        let shown = tokio::task::spawn_blocking(move || match (allowed, common.cameras.clone()) {
            (Some(allowed), Some(cameras)) => {
                let eye = Eye::open(allowed, cameras, Else::No, || !common.is_over());
                common.show_camera(&eye?)
            }
            (None, None) => common.show(source),
            _ => bail!("a screen and a camera are shared each by itself"),
        });
        shown.await?
    }

    /// Turns the camera off now. There's no way to turn it on again: that's another share.
    pub fn close(&self) {
        if self.is_camera() {
            self.common.close_camera();
        }
    }

    /// What's captured. A screen's number can change by itself, when Windows resets the card.
    pub fn source(&self) -> Source {
        lock(&self.common.capture).source()
    }

    /// Gives my own window what's shared, small, where and while `wanted` asks for it. `show` hears each picture on a thread
    /// of its own, and once why there can be none.
    pub fn mirror(
        &self,
        wanted: impl Fn() -> Option<Place> + Send + 'static,
        show: impl Fn(Result<Mirrored>) + Send + 'static,
    ) -> Result<()> {
        let common = self.common.clone();
        std::thread::Builder::new()
            .name("my screen".into())
            .spawn(move || mirror::run(&common, wanted, show))?;
        Ok(())
    }

    /// What's shared now, small, in its own shape inside `most`.
    pub async fn small(&self, most: (u32, u32)) -> Result<Small> {
        let common = self.common.clone();
        tokio::task::spawn_blocking(move || {
            let capture = lock(&common.capture).clone();
            sources::small(&capture, most)
        })
        .await?
    }

    /// The name of the graphics card, for the log.
    pub fn card(&self) -> String {
        lock(&self.common.capture).card().name.clone()
    }

    /// How it went since the last time. Asked once a second.
    pub fn report(&self) -> Report {
        let capture = lock(&self.common.capture).clone();
        let settles = capture.card().lost().is_some()
            || lock(&self.common.comeback).settles(self.common.began.elapsed());
        let (gone, moved) = capture.gone(settles);
        if let Some(why) = capture.eye().and_then(|eye| eye.over()) {
            lock(&self.common.ended).get_or_insert(Ended::Camera(why));
        }
        if gone {
            lock(&self.common.ended).get_or_insert(Ended::Gone);
        }
        if moved {
            self.common.moved.store(true, Ordering::Release);
        }
        let count = capture.count();
        let before = self.counted.swap(count, Ordering::Relaxed);
        Report {
            kind: if self.is_camera() {
                Kind::Camera
            } else {
                Kind::Screen
            },
            making: lock(&self.common.asked).making,
            // Another window counts from the start.
            captured: count.checked_sub(before).unwrap_or(count) as u32,
            picture: capture.picture().as_ref().map_or((0, 0), |picture| picture.size),
            main: self.main.report(),
            low: self.low.as_ref().map(|low| low.report()).unwrap_or_default(),
            sound: lock(&self.hearing).as_ref().map_or(Heard::Not, Hearing::state),
            notes: std::mem::take(&mut *lock(&self.common.notes)),
            ended: lock(&self.common.ended).clone(),
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.common.close_camera();
    }
}

/// Says that it isn't wanted any more once it's let go of.
#[derive(Default)]
struct Wanted(Arc<AtomicBool>);

impl Drop for Wanted {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
