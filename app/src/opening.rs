//! What the window shows: the first try to connect, the wait for the next one, signing in, or the app.
use crate::Showing;
use std::time::Duration;
use tokio::{
    sync::watch::{self, error::RecvError},
    time::{Instant, sleep, sleep_until},
};
use xove_core::{
    now::{Me, Now, Opening},
    sign_in::Step,
    update::Update,
};

/// A try is seen for at least this long. One that fails at once would make the words flicker.
const SEEN: Duration = Duration::from_millis(500);

/// Says what to show, each time it changes. The seconds are those left to the next try, and none during one.
/// `ready` is who the screens with a person's banner have been made for: until it's them, what shows stays. An update
/// goes before all of it, and what it hides is still told.
pub async fn follow(
    mut news: watch::Receiver<Now>,
    mut steps: watch::Receiver<Step>,
    mut ready: watch::Receiver<Option<Me>>,
    mut updates: watch::Receiver<Update>,
    mut show: impl FnMut(Showing, Option<u32>, Update),
) {
    let mut trying_since = None;
    let mut last = Showing::Opening;
    loop {
        let (step, update) = (*steps.borrow_and_update(), *updates.borrow_and_update());
        let (opening, me) = {
            let now = news.borrow_and_update();
            (now.opening(), now.me.clone())
        };
        let made = me.is_some() && *ready.borrow_and_update() == me;
        let (showing, again) = match (step, opening) {
            (Step::Browser, _) => (Showing::Browser, None),
            (Step::Finishing, _) => (Showing::Finishing, None),
            (_, Opening::First) => (Showing::Opening, None),
            (_, Opening::Lost { again }) => (Showing::NoConnection, again),
            (_, Opening::TooMany { again }) => (Showing::TooMany, again),
            (_, Opening::SignedOut) => (Showing::SignIn, None),
            // It's not them: back to the start, and not to the same question.
            (Step::Another, Opening::WhoIsIt | Opening::MayAsk { .. } | Opening::Asked | Opening::SetUp) => {
                (Showing::SignIn, None)
            }
            (_, Opening::WhoIsIt) if made => (Showing::IsThisYou, None),
            (_, Opening::WhoIsIt) => (last, None),
            (_, Opening::MayAsk { declined: false }) => (Showing::Ask, None),
            (_, Opening::MayAsk { declined: true }) => (Showing::Declined, None),
            (_, Opening::Asked) => (Showing::Pending, None),
            (_, Opening::SetUp) if made => (Showing::Profile, None),
            (_, Opening::SetUp) => (last, None),
            (_, Opening::Done) => (Showing::App, None),
        };
        last = showing;
        let next = match again {
            None => {
                // A try is only seen where it's waited for.
                if matches!(showing, Showing::NoConnection | Showing::TooMany) {
                    trying_since.get_or_insert_with(Instant::now);
                } else {
                    trying_since = None;
                }
                show(showing, None, update);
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
                show(showing, Some(seconds), update);
                Some(left.saturating_sub(Duration::from_secs(u64::from(seconds) - 1)))
            }
        };
        let changed = async {
            match next {
                Some(next) => tokio::select! {
                    changed = any(&mut news, &mut steps, &mut ready, &mut updates) => changed,
                    () = sleep(next.max(Duration::from_millis(1))) => Ok(()),
                },
                None => any(&mut news, &mut steps, &mut ready, &mut updates).await,
            }
        };
        if changed.await.is_err() {
            return;
        }
    }
}

async fn any(
    news: &mut watch::Receiver<Now>,
    steps: &mut watch::Receiver<Step>,
    ready: &mut watch::Receiver<Option<Me>>,
    updates: &mut watch::Receiver<Update>,
) -> Result<(), RecvError> {
    tokio::select! {
        changed = news.changed() => changed,
        changed = steps.changed() => changed,
        changed = ready.changed() => changed,
        changed = updates.changed() => changed,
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
        let (step, steps) = watch::channel(Step::None);
        let (made, ready) = watch::channel(None);
        // As long as the test.
        std::mem::forget((step, made));
        watched_all(news, steps, ready)
    }

    fn watched_all(
        news: watch::Receiver<Now>,
        steps: watch::Receiver<Step>,
        ready: watch::Receiver<Option<Me>>,
    ) -> Seen {
        let (seen, start) = (Seen::default(), Instant::now());
        let (update, updates) = watch::channel(Update::Nothing);
        std::mem::forget(update);
        let list = seen.clone();
        tokio::spawn(follow(news, steps, ready, updates, move |showing, seconds, _| {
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
        // A connection lost later leaves the app where it is.
        tell.send_replace(Now {
            loaded: true,
            ..cut(Link::Cut, Some(1))
        });
        pass(100).await;
        assert_eq!(
            *seen.lock().unwrap(),
            [(0, Showing::TooMany, Some(1)), (1, Showing::App, None)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_sign_in_from_its_start_to_the_app_and_out_again() {
        let me: Me = serde_json::from_str(
            r#"{"code":"A","name":"Ana","picture":null,"status":"MEMBER","confirm":true}"#,
        )
        .unwrap();
        let (tell, news) = watch::channel(Now::signed_out(false));
        let (step, steps) = watch::channel(Step::None);
        let (made, ready) = watch::channel(None);
        let seen = watched_all(news, steps, ready);
        pass(100).await;
        step.send_replace(Step::Browser);
        pass(100).await;
        step.send_replace(Step::Finishing);
        pass(100).await;
        // The app starts to follow, and finds who it is.
        tell.send_replace(Now::default());
        pass(100).await;
        tell.send_replace(Now {
            me: Some(me.clone()),
            ..Now::default()
        });
        step.send_replace(Step::None);
        pass(100).await;
        // Until the screen is made, the one before it stays.
        made.send_replace(Some(me.clone()));
        pass(100).await;
        for next in [Step::Another, Step::Browser, Step::Another, Step::None] {
            step.send_replace(next);
            pass(100).await;
        }
        tell.send_replace(Now {
            loaded: true,
            me: Some(me),
            ..cut(Link::Live, None)
        });
        pass(100).await;
        tell.send_replace(Now::signed_out(true));
        pass(100).await;
        use Showing::{App, Browser, Finishing, IsThisYou, SignIn};
        assert_eq!(
            *seen.lock().unwrap(),
            [
                (0, SignIn, None),
                (1, Browser, None),
                (2, Finishing, None),
                (5, IsThisYou, None),
                (6, SignIn, None),
                (7, Browser, None),
                (8, SignIn, None),
                (9, IsThisYou, None),
                (10, App, None),
                (11, SignIn, None),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn how_an_update_is_going_is_told_with_what_it_hides() {
        let (tell, news) = watch::channel(Now::default());
        let (_step, steps) = watch::channel(Step::None);
        let (_made, ready) = watch::channel(None);
        let (update, updates) = watch::channel(Update::Nothing);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let told = seen.clone();
        tokio::spawn(follow(news, steps, ready, updates, move |showing, _, update| {
            told.lock().unwrap().push((showing, update));
        }));
        pass(10).await;
        update.send_replace(Update::Done);
        pass(10).await;
        tell.send_replace(Now {
            loaded: true,
            ..cut(Link::Live, None)
        });
        pass(10).await;
        assert_eq!(
            *seen.lock().unwrap(),
            [
                (Showing::Opening, Update::Nothing),
                (Showing::Opening, Update::Done),
                (Showing::App, Update::Done),
            ]
        );
    }
}
