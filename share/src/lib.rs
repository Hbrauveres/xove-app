//! Xovê's screen: capturing a window or a whole screen, encoding it and sending it to a room, as two tracks. The rules of
//! how much and how often are in `core`, in `sharing`. My microphone is opened here too.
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

pub use capture::Microphone;
pub use microphone::{Listed, NotOpen, microphones, options as voice_options};
pub use mirror::{Mirrored, Place};
pub use sound::recorder::record_if_asked;
pub use sources::{
    Photographer, Screen, ScreenId, Small, Source, Window, WindowId, icon, is_seen_on, screens, windows,
};

use anyhow::{Context, Result};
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
    press::Press,
    recording::Heard,
    sharing::{Choice, Connection, Ended, Limits, Making, Note, Report},
    sound::Sound,
};

/// What a press on Share is for: this, with its sound or without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub source: Source,
    pub sound: Sound,
}

/// What a press that opens the picker is for: small pictures of what's there, which stay on this PC.
pub struct Looking;

/// My screen, while it's shared. Letting go of it stops everything.
///
/// It outlives a connection: after a new one, `publish` again. What's shared and how can change without the tracks changing,
/// so nobody who watches sees it stop.
pub struct Share {
    common: Arc<Common>,
    main: Arc<Line>,
    low: Arc<Line>,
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
        let (main, low) = (Line::new(Which::Main, limits), Line::new(Which::Low, limits));
        let capture =
            tokio::task::spawn_blocking(move || Capture::start(Arc::new(Card::open()?), source)).await??;
        let common = Arc::new(Common {
            capture: Mutex::new(Arc::new(capture)),
            comeback: Mutex::default(),
            opening: Mutex::default(),
            wanted: Mutex::default(),
            moved: AtomicBool::new(false),
            asked: Mutex::new(Asked {
                choice,
                limits,
                making,
            }),
            ended: Mutex::new(None),
            notes: Mutex::default(),
            stop: AtomicBool::new(false),
            began: Instant::now(),
        });
        for line in [&main, &low] {
            let (common, line) = (common.clone(), line.clone());
            std::thread::Builder::new()
                .name("sharing".into())
                .spawn(move || send::run(&common, &line))?;
        }
        Ok(Self {
            common,
            main,
            low,
            hearing: Mutex::default(),
            counted: AtomicU64::new(0),
        })
    }

    /// Sends it to this room, and what the API has to know to show it there.
    pub async fn publish(&self, room: &Room) -> Result<Connection> {
        let me = room.local_participant();
        let limits = lock(&self.common.asked).limits;
        self.hear_who_takes_it(room);
        for line in [&self.main, &self.low] {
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

    /// Whether the sound of what's shared now goes with it. It's the one thing that begins to record, and after a failure
    /// nothing else does so again. It never waits. Once it's in a room,
    /// `publish_sound` puts the sound there or takes it out.
    pub fn hear(&self, press: &Press<Shown>) {
        let source = self.source();
        let mut hearing = lock(&self.hearing);
        if press.what().sound.on {
            hearing
                .get_or_insert_with(|| Hearing::new(&self.common))
                .record(source);
        } else {
            *hearing = None;
        }
    }

    /// Makes the room as it is here: with the sound while it's recorded, and without it when it isn't or can't be.
    pub async fn publish_sound(&self, room: &Room) -> Result<()> {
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

    /// Until both tracks were taken once, or the room is over.
    fn hear_who_takes_it(&self, room: &Room) {
        let mut events = room.subscribe();
        let lines = [self.main.clone(), self.low.clone()];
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
        self.main.no_track();
        self.low.no_track();
        if let Some(hearing) = lock(&self.hearing).as_ref() {
            hearing.let_go(false);
        }
    }

    /// Takes it out of this room. It can be sent again, there or to another.
    pub async fn unpublish(&self, room: &Room) {
        self.hush();
        let me = room.local_participant();
        for (sid, sent) in me.track_publications() {
            if [Which::Main.name(), Which::Low.name(), SOUND].contains(&sent.name().as_str()) {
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

    /// Another window or screen, in the same tracks. When it can't be captured, the one before stays.
    pub async fn show(&self, press: &Press<Shown>) -> Result<()> {
        let (common, source) = (self.common.clone(), press.what().source);
        tokio::task::spawn_blocking(move || common.show(source)).await?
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
        if gone {
            lock(&self.common.ended).get_or_insert(Ended::Gone);
        }
        if moved {
            self.common.moved.store(true, Ordering::Release);
        }
        let count = capture.count();
        let before = self.counted.swap(count, Ordering::Relaxed);
        Report {
            making: lock(&self.common.asked).making,
            // Another window counts from the start.
            captured: count.checked_sub(before).unwrap_or(count) as u32,
            picture: capture.picture().as_ref().map_or((0, 0), |picture| picture.size),
            main: self.main.report(),
            low: self.low.report(),
            sound: lock(&self.hearing).as_ref().map_or(Heard::Not, Hearing::state),
            notes: std::mem::take(&mut *lock(&self.common.notes)),
            ended: lock(&self.common.ended).clone(),
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.common.stop.store(true, Ordering::Release);
    }
}
