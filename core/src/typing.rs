//! Who is writing in the room I'm in, and telling the others that I am. What is being written is never told.
use crate::{api::Problem, chat::Chat, live::Server, room::Code};
use std::time::Duration;
use tokio::{
    sync::{mpsc, watch},
    time::{Instant, sleep_until},
};

/// While I go on writing, it's said again this often.
const AGAIN: Duration = Duration::from_secs(4);
/// With nothing more written for this long, I'm not writing.
const RESTS: Duration = Duration::from_secs(5);
/// Someone who isn't said to be writing again by then isn't.
pub(crate) const LASTS: Duration = Duration::from_secs(7);

/// What happened in the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    Letters,
    /// It's empty now.
    Nothing,
    /// The message went, and that alone says I'm done.
    Sent,
}

/// What the others were told.
struct Told {
    room: Code,
    at: Instant,
    /// The last letter's.
    wrote: Instant,
}

impl Told {
    fn next(&self) -> Instant {
        let rests = self.wrote + RESTS;
        if self.wrote > self.at {
            rests.min(self.at + AGAIN)
        } else {
            rests
        }
    }
}

/// Tells the API when I begin, that I go on, and when I stop. A no is for nobody: it's only tried the next time. An API
/// that doesn't know of it is asked once in each connection: `connection` counts them.
pub(crate) async fn tell<S: Server>(
    server: S,
    chat: watch::Receiver<Chat>,
    connection: watch::Receiver<u64>,
    mut typed: mpsc::UnboundedReceiver<Typed>,
) {
    let mut told: Option<Told> = None;
    let mut unknown_in = None;
    loop {
        let next = told.as_ref().map(Told::next);
        let typed = tokio::select! {
            typed = typed.recv() => match typed {
                Some(typed) => Some(typed),
                // Ending it is the following's.
                None => std::future::pending().await,
            },
            () = sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() => None,
        };
        let now = Instant::now();
        let room = chat.borrow().room.clone();
        // Leaving a room ends it there by itself.
        told = told.filter(|told| Some(&told.room) == room.as_ref());
        let Some(room) = room else { continue };
        let on = match (typed, &mut told) {
            (Some(Typed::Sent), _) => {
                told = None;
                continue;
            }
            (Some(Typed::Letters), None) => true,
            (Some(Typed::Letters), Some(told)) => {
                told.wrote = now;
                if now < told.at + AGAIN {
                    continue;
                }
                true
            }
            (Some(Typed::Nothing), Some(_)) => false,
            (None, Some(told)) => now < told.wrote + RESTS,
            (Some(Typed::Nothing) | None, None) => continue,
        };
        told = on.then(|| Told {
            room: room.clone(),
            at: now,
            wrote: told.map_or(now, |told| told.wrote),
        });
        let this = *connection.borrow();
        if unknown_in != Some(this) && server.typing(&room, on).await == Ok(false) {
            unknown_in = Some(this);
        }
    }
}

/// Takes away who stopped without a word.
pub(crate) async fn forget(chat: watch::Sender<Chat>) {
    let mut news = chat.subscribe();
    loop {
        let next = news.borrow_and_update().typing_until();
        tokio::select! {
            _ = news.changed() => {}
            () = sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() => {
                chat.send_if_modified(|chat| chat.typing_is_over(Instant::now()));
            }
        }
    }
}

/// An answer about it: false from an API that doesn't know of it.
pub(crate) type Knows = Result<bool, Problem>;
