//! Small pictures of what can be shared, taken again and again while the picker is open.
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use xove_core::press::Press;
use xove_design::Picture;
use xove_share::{Looking, Photographer, Screen, Small, Source, Window, WindowId, icon, screens, windows};

/// Twice what a card is wide, for a screen of small points.
const MOST: (u32, u32) = (480, 270);
const MOST_OF_A_SCREEN: (u32, u32) = (768, 432);
/// Between two rounds: enough to tell a video from a page, and a round takes a card little.
const ROUND: Duration = Duration::from_millis(1500);

pub enum Seen {
    /// What's there now.
    List(Vec<Window>, Vec<Screen>),
    /// How one looks, and its program's icon: at least one of the two.
    Picture(Source, Option<Picture>, Option<Picture>),
}

/// It looks while this is there.
pub struct Look(#[expect(dead_code, reason = "letting go of it is what says stop")] Sender<()>);

/// On a thread of its own: each picture waits for Windows. `shared` stays in the list while it's minimised.
pub fn look(press: Press<Looking>, shared: Option<WindowId>) -> (Look, UnboundedReceiver<Seen>) {
    let (stop, stopped) = channel();
    let (tell, seen) = unbounded_channel();
    std::thread::spawn(move || go_round(&press, shared, &stopped, &tell));
    (Look(stop), seen)
}

fn go_round(
    press: &Press<Looking>,
    shared: Option<WindowId>,
    stopped: &Receiver<()>,
    tell: &UnboundedSender<Seen>,
) {
    let over = |wait: Duration| stopped.recv_timeout(wait) != Err(RecvTimeoutError::Timeout);
    // Without a card there are names, and no pictures.
    let photographer = Photographer::new(press).ok();
    loop {
        let (windows, screens) = (windows(shared), screens());
        let mut listed = Instant::now();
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
            // With many windows a round is long, and one that closed can't wait for its end to leave the list.
            if listed.elapsed() > ROUND {
                let _ = tell.send(Seen::List(xove_share::windows(shared), xove_share::screens()));
                listed = Instant::now();
            }
            // One that gives none keeps the one before.
            let picture = photographer.as_ref().and_then(|it| it.picture(source, most).ok());
            let icon = match source {
                Source::Window(window) => icon(window),
                Source::Screen(_) | Source::Camera(_) => None,
            };
            if picture.is_some() || icon.is_some() {
                let (picture, icon) = (picture.as_ref().map(made), icon.as_ref().map(made));
                let _ = tell.send(Seen::Picture(source, picture, icon));
            }
        }
        if over(ROUND) {
            return;
        }
    }
}

pub(super) fn made(small: &Small) -> Picture {
    Picture::clone_from_slice(&small.points, small.width, small.height)
}
