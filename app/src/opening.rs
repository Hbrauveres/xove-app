//! What the window shows until the app has something to show: the first try to connect, and the wait for the next one.
use crate::Showing;
use std::time::Duration;
use tokio::{
    sync::watch,
    time::{Instant, sleep, sleep_until},
};
use xove_core::now::{Now, Opening};

/// A try is seen for at least this long. One that fails at once would make the words flicker.
const SEEN: Duration = Duration::from_millis(500);

/// Says what to show, each time it changes, until the app takes over. The seconds are those left to the next try, and
/// none during one.
pub async fn follow(mut news: watch::Receiver<Now>, mut show: impl FnMut(Showing, Option<u32>)) {
    let mut trying_since = None;
    loop {
        let (showing, again) = match news.borrow_and_update().opening() {
            Opening::First => (Showing::Opening, None),
            Opening::Lost { again } => (Showing::NoConnection, again),
            Opening::TooMany { again } => (Showing::TooMany, again),
            Opening::Done => return show(Showing::App, None),
        };
        let next = match again {
            None => {
                if showing != Showing::Opening {
                    trying_since.get_or_insert_with(Instant::now);
                }
                show(showing, None);
                None
            }
            Some(again) => {
                if let Some(since) = trying_since.take() {
                    sleep_until(since + SEEN).await;
                    // Something else may have happened meanwhile.
                    continue;
                }
                let left = again.saturating_duration_since(Instant::now());
                let seconds = left.as_millis().div_ceil(1000).max(1) as u32;
                show(showing, Some(seconds));
                Some(left.saturating_sub(Duration::from_secs(u64::from(seconds) - 1)))
            }
        };
        let changed = async {
            match next {
                Some(next) => tokio::select! {
                    changed = news.changed() => changed,
                    () = sleep(next.max(Duration::from_millis(1))) => Ok(()),
                },
                None => news.changed().await,
            }
        };
        if changed.await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use xove_core::now::Link;

    type Seen = Arc<Mutex<Vec<(u128, Showing, Option<u32>)>>>;

    /// What was shown and when, in tenths of a second.
    fn watched(news: watch::Receiver<Now>) -> Seen {
        let (seen, start) = (Seen::default(), Instant::now());
        let list = seen.clone();
        tokio::spawn(follow(news, move |showing, seconds| {
            let at = (start.elapsed().as_millis() + 50) / 100;
            let mut list = list.lock().unwrap();
            if list.last().is_none_or(|(_, a, b)| (*a, *b) != (showing, seconds)) {
                list.push((at, showing, seconds));
            }
        }));
        seen
    }

    fn cut(link: Link, wait: Option<u64>) -> Now {
        Now {
            link,
            again: wait.map(|seconds| Instant::now() + Duration::from_secs(seconds)),
            ..Now::default()
        }
    }

    async fn pass(millis: u64) {
        sleep(Duration::from_millis(millis)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn it_counts_down_and_a_quick_try_is_still_seen() {
        let (tell, news) = watch::channel(Now::default());
        let seen = watched(news);
        pass(200).await;
        tell.send_replace(cut(Link::Cut, Some(3)));
        pass(3000).await;
        tell.send_replace(cut(Link::Cut, None));
        // It fails at once: the words wait, and the countdown is still right.
        pass(10).await;
        tell.send_replace(cut(Link::Cut, Some(4)));
        pass(2100).await;
        use Showing::{NoConnection, Opening};
        assert_eq!(
            *seen.lock().unwrap(),
            [
                (0, Opening, None),
                (2, NoConnection, Some(3)),
                (12, NoConnection, Some(2)),
                (22, NoConnection, Some(1)),
                (32, NoConnection, None),
                (37, NoConnection, Some(4)),
                (42, NoConnection, Some(3)),
                (52, NoConnection, Some(2)),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn too_many_open_is_a_screen_of_its_own_and_the_app_ends_it() {
        let (tell, news) = watch::channel(cut(Link::TooMany, Some(1)));
        let seen = watched(news);
        pass(100).await;
        tell.send_replace(Now {
            loaded: true,
            ..cut(Link::Live, None)
        });
        pass(100).await;
        // Whatever happens later, it isn't told.
        assert!(tell.send(cut(Link::Cut, Some(1))).is_err());
        assert_eq!(
            *seen.lock().unwrap(),
            [(0, Showing::TooMany, Some(1)), (1, Showing::App, None)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn signed_out_has_something_to_show() {
        let (_tell, news) = watch::channel(Now::signed_out());
        let seen = watched(news);
        pass(10).await;
        assert_eq!(*seen.lock().unwrap(), [(0, Showing::App, None)]);
    }
}
