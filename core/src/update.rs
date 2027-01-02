//! Updating Xovê, as the window shows it: a version that's too old, how far its update is, and how that ended.
//!
//! What updates it plugs in here ([`Updates`]). There is none yet, so nothing offers to update: see [`Updater::can`].
use crate::version::{Standing, Version};
use std::{fmt, sync::Arc};
use tokio::sync::watch;
use url::Url;

/// What updates Xovê.
pub trait Updates: Send + Sync + 'static {
    /// Begins, or begins again after it failed, and returns at once. `told` hears how it goes, from any thread.
    fn start(&self, told: Told);
    /// Where a browser downloads the installer, for when this fails. It works even if this copy of Xovê doesn't.
    fn page(&self) -> Url;
}

/// How an update is going.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Going {
    #[default]
    Not,
    Working(f32),
    Failed,
    Done,
}

/// One try, for whoever does it to say how it goes. Once it ended it can say nothing more. One that's dropped without
/// saying how it ended has failed: nobody waits for it forever.
#[derive(Debug)]
pub struct Told(watch::Sender<Going>);

impl Told {
    /// How much of it is done, from 0 to 1.
    pub fn progress(&self, part: f32) {
        if part.is_finite() {
            self.0.send_replace(Going::Working(part.clamp(0.0, 1.0)));
        }
    }

    pub fn failed(self) {}

    /// Everything of the new version is in its place.
    pub fn done(self) {
        self.0.send_replace(Going::Done);
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        self.0.send_if_modified(|going| {
            let ended = *going == Going::Done;
            if !ended {
                *going = Going::Failed;
            }
            !ended
        });
    }
}

/// The one way to begin an update, whatever does it.
#[derive(Clone)]
pub struct Updater {
    by: Option<Arc<dyn Updates>>,
    going: watch::Sender<Going>,
}

impl fmt::Debug for Updater {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Updater").field("can", &self.can()).finish()
    }
}

impl Updater {
    pub fn new(by: Option<Arc<dyn Updates>>) -> Self {
        Self {
            by,
            going: watch::Sender::default(),
        }
    }

    /// There's something to update it with. Without that, no button may offer it.
    pub fn can(&self) -> bool {
        self.by.is_some()
    }

    pub fn page(&self) -> Option<Url> {
        self.by.as_ref().map(|by| by.page())
    }

    /// One at a time: asked again on the way, it does nothing.
    pub fn start(&self) {
        let Some(by) = &self.by else { return };
        let begins = self.going.send_if_modified(|going| {
            let begins = matches!(going, Going::Not | Going::Failed);
            if begins {
                *going = Going::Working(0.0);
            }
            begins
        });
        if begins {
            by.start(Told(self.going.clone()));
        }
    }
}

/// What the window shows of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Update {
    /// Xovê itself.
    #[default]
    Nothing,
    TooOld {
        mine: Version,
        oldest: Version,
    },
    /// This much of it is done, from 0 to 1.
    Working(f32),
    Failed,
    /// All of it: Xovê comes next.
    Done,
}

impl Update {
    /// An update on its way goes before anything else, and a version that's too old waits for my share to end.
    fn of(standing: Standing, going: Going, sharing: bool) -> Self {
        match (going, standing) {
            (Going::Working(part), _) => Self::Working(part),
            (Going::Failed, _) => Self::Failed,
            (Going::Done, _) => Self::Done,
            (Going::Not, Standing::TooOld { mine, oldest }) if !sharing => Self::TooOld { mine, oldest },
            (Going::Not, _) => Self::Nothing,
        }
    }
}

/// What to show, and the work that keeps it current, to run beside the window. `sharing`: my screen or my camera is on.
pub fn start(
    updater: &Updater,
    standing: watch::Receiver<Standing>,
    sharing: watch::Receiver<bool>,
) -> (watch::Receiver<Update>, impl Future<Output = ()> + Send + use<>) {
    let (tell, update) = watch::channel(Update::default());
    (update, follow(updater.going.subscribe(), standing, sharing, tell))
}

async fn follow(
    mut going: watch::Receiver<Going>,
    mut standing: watch::Receiver<Standing>,
    mut sharing: watch::Receiver<bool>,
    tell: watch::Sender<Update>,
) {
    loop {
        let now = Update::of(
            *standing.borrow_and_update(),
            *going.borrow_and_update(),
            *sharing.borrow_and_update(),
        );
        tell.send_if_modified(|update| std::mem::replace(update, now) != now);
        let changed = tokio::select! {
            changed = going.changed() => changed,
            changed = standing.changed() => changed,
            changed = sharing.changed() => changed,
        };
        if changed.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Mutex, time::Duration};
    use tokio::time::sleep;

    /// One that's made up: the test says how each try goes.
    #[derive(Default)]
    struct MadeUp(Mutex<Vec<Told>>);

    impl Updates for MadeUp {
        fn start(&self, told: Told) {
            self.0.lock().unwrap().push(told);
        }

        fn page(&self) -> Url {
            "https://example.com/download".parse().unwrap()
        }
    }

    impl MadeUp {
        fn tries(&self) -> usize {
            self.0.lock().unwrap().len()
        }

        fn last(&self) -> Told {
            self.0.lock().unwrap().pop().expect("a try")
        }
    }

    fn too_old() -> Standing {
        let version = |words| Version::read(words).unwrap();
        Standing::TooOld {
            mine: version("0.1.0"),
            oldest: version("0.3.0"),
        }
    }

    struct There {
        by: Arc<MadeUp>,
        updater: Updater,
        standing: watch::Sender<Standing>,
        sharing: watch::Sender<bool>,
        update: watch::Receiver<Update>,
    }

    impl There {
        fn new() -> Self {
            let by = Arc::<MadeUp>::default();
            let updater = Updater::new(Some(by.clone()));
            let (standing, stands) = watch::channel(Standing::Allowed);
            let (sharing, shares) = watch::channel(false);
            let (update, work) = start(&updater, stands, shares);
            tokio::spawn(work);
            Self {
                by,
                updater,
                standing,
                sharing,
                update,
            }
        }

        async fn shows(&self) -> Update {
            sleep(Duration::from_millis(1)).await;
            *self.update.borrow()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_version_thats_too_old_says_so_with_both_versions() {
        let there = There::new();
        assert_eq!(there.shows().await, Update::Nothing);
        there.standing.send_replace(too_old());
        let Update::TooOld { mine, oldest } = there.shows().await else {
            panic!("it's too old");
        };
        assert_eq!([mine, oldest].map(|one| one.to_string()), ["0.1.0", "0.3.0"]);
        there.standing.send_replace(Standing::Allowed);
        assert_eq!(there.shows().await, Update::Nothing);
    }

    #[tokio::test(start_paused = true)]
    async fn during_a_share_it_waits_for_the_share_to_end() {
        let there = There::new();
        there.sharing.send_replace(true);
        there.standing.send_replace(too_old());
        assert_eq!(there.shows().await, Update::Nothing);
        there.sharing.send_replace(false);
        assert!(matches!(there.shows().await, Update::TooOld { .. }));
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_goes_from_nothing_to_done() {
        let there = There::new();
        there.standing.send_replace(too_old());
        there.updater.start();
        assert_eq!(there.shows().await, Update::Working(0.0));
        there.updater.start();
        assert_eq!(there.by.tries(), 1, "one at a time");
        let told = there.by.last();
        for (said, shown) in [(0.25, 0.25), (7.0, 1.0), (f32::NAN, 1.0)] {
            told.progress(said);
            assert_eq!(there.shows().await, Update::Working(shown));
        }
        told.done();
        assert_eq!(there.shows().await, Update::Done);
        there.updater.start();
        assert_eq!(there.by.tries(), 0, "it's over");
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_failed_can_be_tried_again() {
        let there = There::new();
        there.updater.start();
        there.by.last().failed();
        assert_eq!(there.shows().await, Update::Failed);
        there.updater.start();
        assert_eq!(there.shows().await, Update::Working(0.0));
        // Whatever did it is gone, and said nothing.
        drop(there.by.last());
        assert_eq!(there.shows().await, Update::Failed);
    }

    #[tokio::test(start_paused = true)]
    async fn with_nothing_to_update_it_with_nothing_begins() {
        let updater = Updater::new(None);
        let (_standing, stands) = watch::channel(too_old());
        let (_sharing, shares) = watch::channel(false);
        let (update, work) = start(&updater, stands, shares);
        tokio::spawn(work);
        updater.start();
        sleep(Duration::from_millis(1)).await;
        assert!(!updater.can() && updater.page().is_none());
        assert!(matches!(*update.borrow(), Update::TooOld { .. }));
    }
}
