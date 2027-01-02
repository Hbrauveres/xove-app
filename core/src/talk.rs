//! For how long I talked in a room, said to the API for my profile's numbers. Only seconds get here: nothing of a voice,
//! and nothing that could open a microphone. They come from who is shown as speaking, and only while my microphone is on
//! and the room gets it.
use crate::{api::Problem, live::Server, now::Now, room::Code};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};

/// While I talk, it's said this often.
const EACH: Duration = Duration::from_secs(60);
/// Going out waits this long for it, and no more.
const LAST: Duration = Duration::from_secs(1);

/// What I talked and wasn't said yet. Every copy is the same one.
#[derive(Clone, Default)]
pub struct Talk(Arc<Mutex<Talked>>);

#[derive(Default)]
struct Talked {
    room: Option<Code>,
    /// I'm talking, and it's counted up to here.
    since: Option<Instant>,
    long: Duration,
}

impl Talked {
    fn count(&mut self) {
        if let Some(since) = &mut self.since {
            let now = Instant::now();
            self.long += now - *since;
            *since = now;
        }
    }
}

impl Talk {
    fn open(&self) -> MutexGuard<'_, Talked> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// I talk in this room from now on, or I don't.
    fn goes_on(&self, room: Option<&Code>) {
        let mut talked = self.open();
        talked.count();
        talked.since = room.map(|_| Instant::now());
        if room.is_some() && talked.room.as_ref() != room {
            (talked.room, talked.long) = (room.cloned(), Duration::ZERO);
        }
    }

    /// The whole seconds not said yet, and where. What's left of one waits for the next time.
    pub(crate) fn take(&self) -> Option<(Code, u64)> {
        let mut talked = self.open();
        talked.count();
        let seconds = talked.long.as_secs();
        talked.long -= Duration::from_secs(seconds);
        talked
            .room
            .clone()
            .filter(|_| seconds > 0)
            .map(|room| (room, seconds))
    }

    fn give_back(&self, room: &Code, seconds: u64) {
        let mut talked = self.open();
        if talked.room.as_ref() == Some(room) {
            talked.long += Duration::from_secs(seconds);
        }
    }

    /// Someone else signs in: it was never theirs.
    pub(crate) fn forget(&self) {
        *self.open() = Talked::default();
    }

    /// Whether there's something to say of a room that isn't this one.
    pub(crate) fn is_of_another(&self, room: Option<&Code>) -> bool {
        let mut talked = self.open();
        talked.count();
        talked.long >= Duration::from_secs(1) && talked.room.as_ref() != room
    }
}

/// Counts while I'm among those who speak. `heard_in` is the room that gets my microphone now: none while it's off, or
/// during a cut, when who speaks isn't known either.
pub(crate) async fn count(
    talk: Talk,
    mut now: watch::Receiver<Now>,
    mut speaking: watch::Receiver<HashSet<Code>>,
    mut heard_in: watch::Receiver<Option<Code>>,
) {
    loop {
        let me = now.borrow_and_update().me.as_ref().map(|me| me.code.clone());
        let speaks = {
            let who = speaking.borrow_and_update();
            me.is_some_and(|me| who.contains(&me))
        };
        let room = heard_in.borrow_and_update().clone().filter(|_| speaks);
        talk.goes_on(room.as_ref());
        let goes_on = tokio::select! {
            changed = now.changed() => changed,
            changed = speaking.changed() => changed,
            changed = heard_in.changed() => changed,
        };
        if goes_on.is_err() {
            return talk.goes_on(None);
        }
    }
}

/// A no is for nobody, and so is an API that doesn't know of this.
pub(crate) async fn say_each_minute<S: Server>(server: S, talk: Talk) {
    loop {
        sleep(EACH).await;
        let Some((room, seconds)) = talk.take() else {
            continue;
        };
        if let Err(Problem::NotReached | Problem::TooMany(_)) = server.talked(&room, seconds).await {
            // It's said with what comes next: the API never counts more than the time there was.
            talk.give_back(&room, seconds);
        }
    }
}

/// Before I go out, while I still have my seat. It's tried once.
pub async fn say_last<S: Server>(server: &S, talk: &Talk) {
    if let Some((room, seconds)) = talk.take() {
        let _ = timeout(LAST, server.talked(&room, seconds)).await;
    }
}
