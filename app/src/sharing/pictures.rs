//! Small pictures of what can be shared, taken again and again while the picker is open.
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use xove_design::Picture;
use xove_share::{Photographer, Screen, Small, Source, Window, icon, screens, windows};

/// Twice what a card is wide, for a screen of small points.
const MOST: (u32, u32) = (480, 270);
const MOST_OF_A_SCREEN: (u32, u32) = (768, 432);
/// Between two rounds: enough to tell a video from a page, and a round takes a card little.
const ROUND: Duration = Duration::from_millis(1500);

pub enum Seen {
    /// What's there now.
    List(Vec<Window>, Vec<Screen>),
    /// How one looks, and its program's icon.
    Picture(Source, Picture, Option<Picture>),
}

/// It looks while this is there.
pub struct Look(#[expect(dead_code, reason = "letting go of it is what says stop")] Sender<()>);

/// On a thread of its own: each picture waits for Windows.
pub fn look() -> (Look, UnboundedReceiver<Seen>) {
    let (stop, stopped) = channel();
    let (tell, seen) = unbounded_channel();
    std::thread::spawn(move || go_round(&stopped, &tell));
    (Look(stop), seen)
}

fn go_round(stopped: &Receiver<()>, tell: &UnboundedSender<Seen>) {
    let over = |wait: Duration| stopped.recv_timeout(wait) != Err(RecvTimeoutError::Timeout);
    // Without a card there are names, and no pictures.
    let photographer = Photographer::new().ok();
    loop {
        let (windows, screens) = (windows(), screens());
        let all = windows.iter().map(|one| (Source::Window(one.id), MOST));
        let all = all.chain(
            screens
                .iter()
                .map(|one| (Source::Screen(one.id), MOST_OF_A_SCREEN)),
        );
        let all: Vec<_> = all.collect();
        if tell.send(Seen::List(windows, screens)).is_err() {
            return;
        }
        for (source, most) in all {
            if over(Duration::ZERO) {
                return;
            }
            // One that gives none keeps the one before.
            let picture = photographer.as_ref().and_then(|it| it.picture(source, most).ok());
            let icon = match source {
                Source::Window(window) => icon(window),
                Source::Screen(_) => None,
            };
            if let Some(picture) = picture {
                let _ = tell.send(Seen::Picture(source, made(&picture), icon.as_ref().map(made)));
            }
        }
        if over(ROUND) {
            return;
        }
    }
}

fn made(small: &Small) -> Picture {
    Picture::clone_from_slice(&small.points, small.width, small.height)
}
