//! The pictures of rooms and people, read once each and kept for a while.
use crate::{person::decoded, photo::FACE, stills::Shown};
use slint::Image;
use std::{collections::HashMap, time::Duration};
use tokio::{
    runtime::Handle,
    sync::mpsc,
    task::{AbortHandle, spawn_blocking},
    time::sleep,
};
use xove_core::api::{Api, Problem};
use xove_design::Picture;

/// Its address, and what came of it.
pub type Read = (String, Option<Picture>);

/// How many that nobody sees any more are kept, for when they show again: at most 10 MB.
const KEPT: usize = 40;
/// Before each new try of one that failed. After the last, it waits for a new connection.
const WAITS: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(45),
    Duration::from_secs(120),
    Duration::from_secs(300),
];

#[derive(Clone, Default)]
struct One {
    /// None while it's read, or when it can't be.
    image: Option<Image>,
    /// When it showed last.
    shown: u64,
    reading: Option<AbortHandle>,
}

impl One {
    fn stop(&self) {
        if let Some(reading) = &self.reading {
            reading.abort();
        }
    }
}

/// The pictures read so far, by their address: a new picture has a new one.
#[derive(Clone, Default)]
pub struct Pictures {
    all: HashMap<String, One>,
    /// Counts the times it was said what shows.
    turn: u64,
    /// And those of streams, which are read elsewhere.
    pub stills: Shown,
}

impl Pictures {
    pub fn with(stills: Shown) -> Self {
        Self {
            stills,
            ..Self::default()
        }
    }

    pub fn get(&self, path: Option<&String>) -> Image {
        path.and_then(|path| self.all.get(path)?.image.clone())
            .unwrap_or_default()
    }

    /// Reads those that show and nobody has asked for yet, away from the window.
    pub fn read<'a, T: Send + 'static>(
        &mut self,
        shown: impl Iterator<Item = &'a String>,
        work: &Handle,
        api: &Api,
        tell: &mpsc::UnboundedSender<T>,
        says: fn(Read) -> T,
    ) {
        for path in self.missing(shown) {
            let (api, tell, address) = (api.clone(), tell.clone(), path.clone());
            let reading = work.spawn(async move {
                let bytes = until_it_comes(|| api.picture(&address)).await;
                // It takes a few milliseconds, away from what answers the network.
                let made = spawn_blocking(move || decoded(&bytes?, Some(FACE[0])));
                let _ = tell.send(says((address, made.await.ok().flatten())));
            });
            if let Some(one) = self.all.get_mut(&path) {
                one.reading = Some(reading.abort_handle());
            }
        }
    }

    fn missing<'a>(&mut self, shown: impl Iterator<Item = &'a String>) -> Vec<String> {
        self.turn += 1;
        let mut missing = Vec::new();
        // The same person may be there and live.
        for path in shown {
            let one = self.all.entry(path.clone()).or_insert_with(|| {
                missing.push(path.clone());
                One::default()
            });
            one.shown = self.turn;
        }
        self.forget();
        missing
    }

    /// Of those that don't show, only the last ones that were read stay.
    fn forget(&mut self) {
        let turn = self.turn;
        self.all.retain(|_, one| {
            let stays = one.shown == turn || one.image.is_some();
            if !stays {
                one.stop();
            }
            stays
        });
        let unseen = self.all.iter().filter(|(_, one)| one.shown != turn);
        let mut unseen: Vec<_> = unseen.map(|(path, one)| (one.shown, path.clone())).collect();
        unseen.sort_unstable();
        for (_, path) in unseen.iter().rev().skip(KEPT) {
            self.all.remove(path);
        }
    }

    /// One that was read, or couldn't be.
    pub fn came(&mut self, (path, picture): Read) {
        // A slow try that failed says nothing about the one that came after it.
        if let Some(one) = self.all.get_mut(&path).filter(|one| one.image.is_none()) {
            one.image = picture.map(Image::from_rgba8_premultiplied);
        }
    }

    /// After a lost connection, what couldn't be read is worth another try at once.
    pub fn try_again(&mut self) {
        self.all.retain(|_, one| {
            if one.image.is_none() {
                one.stop();
            }
            one.image.is_some()
        });
    }

    /// They were for whoever has signed out.
    pub fn clear(&mut self) {
        self.all.values().for_each(One::stop);
        self.all.clear();
    }
}

/// Asks again after each failure, waiting longer each time. None when it's not worth another try.
async fn until_it_comes<T, Asking: Future<Output = Result<T, Problem>>>(
    ask: impl Fn() -> Asking,
) -> Option<T> {
    let mut waits = WAITS.into_iter();
    loop {
        let least = match ask().await {
            Ok(it) => return Some(it),
            Err(Problem::SignedOut) => return None,
            Err(Problem::TooMany(wait)) => wait.unwrap_or_default(),
            Err(_) => Duration::ZERO,
        };
        sleep(waits.next()?.max(least)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_asked_for_once_and_again_after_a_lost_connection() {
        let mut pictures = Pictures::default();
        let [one, two] = ["/a?v=1", "/a?v=2"].map(String::from);
        assert_eq!(pictures.missing([&one, &one].into_iter()), ["/a?v=1"]);
        assert!(pictures.missing([&one].into_iter()).is_empty(), "it's on its way");
        pictures.came((one.clone(), None));
        pictures.try_again();
        assert_eq!(pictures.missing([&one].into_iter()), ["/a?v=1"]);
        pictures.came((one.clone(), Some(Picture::new(2, 2))));
        pictures.came((one.clone(), None));
        assert_eq!(
            pictures.get(Some(&one)).size().width,
            2,
            "the slow try that failed is late"
        );
        assert_eq!(pictures.missing([&two].into_iter()), ["/a?v=2"]);
    }

    #[test]
    fn one_that_was_read_is_there_when_its_shown_again() {
        let mut pictures = Pictures::default();
        let [one, two] = ["/a?v=1", "/b?v=1"].map(String::from);
        pictures.missing([&one].into_iter());
        pictures.came((one.clone(), Some(Picture::new(2, 2))));
        pictures.missing([&two].into_iter());
        assert!(
            pictures.missing([&one].into_iter()).is_empty(),
            "it isn't read again"
        );
        assert_eq!(pictures.get(Some(&one)).size().width, 2);
    }

    #[test]
    fn only_so_many_that_dont_show_are_kept_the_last_ones_first() {
        let mut pictures = Pictures::default();
        let all: Vec<_> = (0..KEPT + 3).map(|at| format!("/{at}")).collect();
        for path in &all {
            pictures.missing([path].into_iter());
            pictures.came((path.clone(), Some(Picture::new(2, 2))));
        }
        // The last one shows, and isn't one of them.
        assert_eq!(pictures.all.len(), KEPT + 1);
        assert_eq!(pictures.missing(all[..3].iter()), all[..2]);
        // However many show at once, all of them are there.
        assert!(pictures.missing(all[2..].iter()).is_empty());
        assert_eq!(pictures.all.len(), all[2..].len());
        pictures.clear();
        assert_eq!(pictures.missing([&all[0]].into_iter()), all[..1]);
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_failed_is_asked_for_again_with_longer_waits_and_not_for_ever() {
        use std::cell::RefCell;
        let tried = async |answers: Vec<Result<u32, Problem>>| {
            let (began, answers) = (tokio::time::Instant::now(), RefCell::new(answers.into_iter()));
            let asked = RefCell::new(Vec::new());
            let came = until_it_comes(|| {
                asked.borrow_mut().push(began.elapsed().as_secs());
                let answer = answers.borrow_mut().next().unwrap_or(Err(Problem::NotReached));
                async { answer }
            });
            (came.await, asked.into_inner())
        };
        let no = || Err(Problem::NotReached);
        assert_eq!(tried(vec![no(), no(), Ok(7)]).await, (Some(7), vec![0, 5, 20]));
        assert_eq!(tried(vec![]).await, (None, vec![0, 5, 20, 65, 185, 485]));
        let minute = Err(Problem::TooMany(Some(Duration::from_secs(60))));
        assert_eq!(tried(vec![minute, Ok(7)]).await, (Some(7), vec![0, 60]));
        assert_eq!(tried(vec![Err(Problem::SignedOut)]).await, (None, vec![0]));
    }
}
