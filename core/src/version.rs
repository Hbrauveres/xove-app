//! Whether this version of the app is still allowed. Its site says which is the oldest one, in `/config.json`.
//!
//! Only a clear answer stops a version. Without one, whatever the reason, it's allowed.
use crate::{
    api::{Api, PATIENCE, Problem, answered, read},
    now::{Link, Now},
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::Value;
use std::fmt;
use tokio::sync::watch;

/// Compared number by number: 1.10.0 is newer than 1.9.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);

impl Version {
    /// This app's own. 0.0.0 until it has real ones.
    fn mine() -> Self {
        Self::read(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has three whole numbers")
    }

    /// Three whole numbers, as in "1.4.0", and nothing else.
    pub fn read(words: &str) -> Option<Self> {
        let number = |part: &str| {
            let whole = part.bytes().all(|one| one.is_ascii_digit());
            let plain = part == "0" || !part.starts_with('0');
            part.parse().ok().filter(|_| whole && plain)
        };
        let mut parts = words.split('.').map(number);
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// How this version stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// Also when nobody could say.
    #[default]
    Allowed,
    TooOld {
        mine: Version,
        oldest: Version,
    },
}

impl Standing {
    fn of(mine: Version, oldest: Option<Version>) -> Self {
        match oldest {
            Some(oldest) if mine < oldest => Self::TooOld { mine, oldest },
            _ => Self::Allowed,
        }
    }
}

impl Api {
    /// The oldest version still allowed. None: the site names none that can be read, and every one is.
    async fn oldest_version(&self) -> Result<Option<Version>, Problem> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Site {
            desktop_min_version: Option<Value>,
        }
        let call = self.request(Method::GET, "/config.json")?.timeout(PATIENCE);
        let site = read::<Site>(answered(call.send().await).await?).await?;
        let words = site.desktop_min_version;
        Ok(words.as_ref().and_then(Value::as_str).and_then(Version::read))
    }
}

/// How this version stands, and the work that keeps it current, to run beside the window. It asks when it starts,
/// each time the PC goes to sleep or wakes up, and when the API is there again after a cut.
pub fn start(
    api: Api,
    news: watch::Receiver<Now>,
) -> (watch::Receiver<Standing>, impl Future<Output = ()> + Send) {
    let (tell, standing) = watch::channel(Standing::default());
    let ask = move || {
        let api = api.clone();
        async move { api.oldest_version().await }
    };
    (standing, follow(Version::mine(), ask, news, tell))
}

async fn follow<A: Future<Output = Result<Option<Version>, Problem>>>(
    mine: Version,
    ask: impl Fn() -> A,
    mut news: watch::Receiver<Now>,
    tell: watch::Sender<Standing>,
) {
    let seen = |now: &Now| (now.link, now.slept);
    let (mut link, mut slept) = seen(&news.borrow_and_update());
    // Nothing was heard since the last time it asked: it asks again once the API is there.
    let mut missed = false;
    loop {
        let answer = async {
            let answer = ask().await;
            let oldest = answer.as_ref().ok().copied().flatten();
            // Each answer counts alone: without one, what an earlier one said stops nobody.
            tell.send_if_modified(|standing| {
                let before = std::mem::replace(standing, Standing::of(mine, oldest));
                *standing != before
            });
            answer.is_err()
        };
        let mut answer = std::pin::pin!(answer);
        let mut asking = true;
        loop {
            tokio::select! {
                failed = &mut answer, if asking => {
                    asking = false;
                    missed |= failed;
                }
                changed = news.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let before = (link, slept);
                    (link, slept) = seen(&news.borrow_and_update());
                    let is_new = |to| link == to && before.0 != to;
                    missed |= is_new(Link::Cut);
                    // Signing out counts the sleeps from 0 again.
                    if slept > before.1 || (missed && is_new(Link::Live)) {
                        break;
                    }
                }
            }
        }
        // What was being asked goes over a connection that's gone.
        missed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::api;
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio::time::{Instant, sleep};

    const MINE: Version = Version(1, 4, 0);
    const NEWER: Version = Version(1, 5, 0);
    const TOO_OLD: Standing = Standing::TooOld {
        mine: MINE,
        oldest: NEWER,
    };

    type Answer = Result<Option<Version>, Problem>;

    /// A site that's made up, and what the app knows of its API.
    struct Site {
        says: Arc<Mutex<Answer>>,
        /// At which second each ask came.
        asked: Arc<Mutex<Vec<u64>>>,
        now: watch::Sender<Now>,
        standing: watch::Receiver<Standing>,
    }

    impl Site {
        /// Each answer takes a second.
        fn that_says(says: Answer) -> Self {
            let says = Arc::new(Mutex::new(says));
            let asked = Arc::<Mutex<Vec<u64>>>::default();
            let (now, news) = watch::channel(Now::default());
            let (tell, standing) = watch::channel(Standing::default());
            let start = Instant::now();
            let (answer, list) = (says.clone(), asked.clone());
            let ask = move || {
                list.lock().unwrap().push(start.elapsed().as_secs());
                let answer = answer.clone();
                async move {
                    sleep(Duration::from_secs(1)).await;
                    answer.lock().unwrap().clone()
                }
            };
            tokio::spawn(follow(MINE, ask, news, tell));
            Self {
                says,
                asked,
                now,
                standing,
            }
        }

        fn says(&self, answer: Answer) {
            *self.says.lock().unwrap() = answer;
        }

        /// The news, and then ten seconds.
        async fn hears(&self, news: impl FnOnce(&mut Now)) {
            self.now.send_modify(news);
            pass(10).await;
        }

        fn asked(&self) -> Vec<u64> {
            self.asked.lock().unwrap().clone()
        }

        fn standing(&self) -> Standing {
            *self.standing.borrow()
        }
    }

    async fn pass(seconds: u64) {
        sleep(Duration::from_secs(seconds)).await;
    }

    #[test]
    fn only_an_older_one_than_the_oldest_is_too_old() {
        for (oldest, allowed) in [
            ("0.0.0", true),
            ("1.3.9", true),
            ("1.4.0", true),
            ("1.4.1", false),
            // By its numbers, not as words.
            ("1.10.0", false),
            ("0.99.99", true),
            ("2.0.0", false),
        ] {
            let standing = Standing::of(MINE, Version::read(oldest));
            assert_eq!(standing == Standing::Allowed, allowed, "{oldest}");
        }
        assert_eq!(Standing::of(MINE, None), Standing::Allowed);
        assert_eq!(
            Standing::of(MINE, Some(NEWER)),
            TOO_OLD,
            "with both versions, to say them"
        );
    }

    #[test]
    fn a_version_is_three_whole_numbers_and_reads_back_the_same() {
        for good in ["0.0.0", "1.4.0", "10.20.30"] {
            assert_eq!(Version::read(good).unwrap().to_string(), good);
        }
        for wrong in [
            "",
            "1",
            "1.4",
            "1.4.0.0",
            "1.4.",
            "1..0",
            "v1.4.0",
            "1.4.0-beta",
            "+1.4.0",
            "-1.4.0",
            " 1.4.0",
            "01.4.0",
            "1.4.99999999999999999999",
        ] {
            assert_eq!(Version::read(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn this_apps_own_version_can_be_compared() {
        assert_eq!(Version::mine().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn the_site_says_the_oldest_one_and_anything_unclear_is_none() {
        for (said, oldest) in [
            (
                r#"{"streamPlaces":6,"desktopMinVersion":"1.5.0"}"#,
                Ok(Some(NEWER)),
            ),
            (r#"{"desktopMinVersion":""}"#, Ok(None)),
            (r#"{"desktopMinVersion":null}"#, Ok(None)),
            (r#"{"desktopMinVersion":"soon"}"#, Ok(None)),
            (r#"{"desktopMinVersion":2}"#, Ok(None)),
            (r#"{"streamPlaces":6}"#, Ok(None)),
            ("<html>", Err(Problem::NotReached)),
        ] {
            let (api, asked) = api(vec![("200 OK", said)]).await;
            assert_eq!(api.oldest_version().await, oldest, "{said}");
            assert!(asked.await.unwrap()[0].starts_with("get /config.json "));
        }
        let (api, _asked) = api(vec![("502 Bad Gateway", r#"{"desktopMinVersion":"1.5.0"}"#)]).await;
        assert_eq!(api.oldest_version().await, Err(Problem::NotReached));
    }

    #[tokio::test(start_paused = true)]
    async fn it_asks_when_it_starts_signed_in_or_not() {
        let site = Site::that_says(Ok(Some(NEWER)));
        assert_eq!(site.standing(), Standing::Allowed, "until the site says");
        site.hears(|now| *now = Now::signed_out(false)).await;
        assert_eq!((site.standing(), site.asked()), (TOO_OLD, vec![0]));
    }

    #[tokio::test(start_paused = true)]
    async fn it_asks_again_when_the_pc_slept_and_not_for_other_news() {
        let site = Site::that_says(Ok(None));
        site.hears(|now| now.link = Link::Live).await;
        site.hears(|now| now.members_news += 1).await;
        assert_eq!(site.asked(), [0]);
        site.says(Ok(Some(NEWER)));
        site.hears(|now| now.slept += 1).await;
        assert_eq!((site.standing(), site.asked()), (TOO_OLD, vec![0, 20]));
        // Signed out, the sleeps are counted from 0 again.
        site.hears(|now| *now = Now::signed_out(false)).await;
        assert_eq!(site.asked(), [0, 20]);
        site.hears(|now| now.slept += 1).await;
        assert_eq!(site.asked(), [0, 20, 40]);
    }

    #[tokio::test(start_paused = true)]
    async fn asleep_while_it_asks_it_asks_again_and_only_that_answer_counts() {
        let site = Site::that_says(Ok(Some(NEWER)));
        sleep(Duration::from_millis(500)).await;
        site.now.send_modify(|now| now.slept += 1);
        sleep(Duration::from_millis(700)).await;
        assert_eq!(site.standing(), Standing::Allowed, "the first one was left");
        pass(1).await;
        assert_eq!((site.standing(), site.asked()), (TOO_OLD, vec![0, 0]));
    }

    #[tokio::test(start_paused = true)]
    async fn it_asks_once_more_when_the_api_is_there_after_a_cut() {
        let site = Site::that_says(Ok(None));
        site.hears(|now| now.link = Link::Live).await;
        site.hears(|now| now.link = Link::Cut).await;
        assert_eq!(site.asked(), [0], "not while there's no connection");
        site.says(Ok(Some(NEWER)));
        site.hears(|now| now.link = Link::Live).await;
        site.hears(|now| now.members_news += 1).await;
        assert_eq!((site.standing(), site.asked()), (TOO_OLD, vec![0, 20]));
    }

    #[tokio::test(start_paused = true)]
    async fn without_an_answer_its_allowed_and_asked_again_once_the_api_is_there() {
        let site = Site::that_says(Err(Problem::NotReached));
        pass(10).await;
        assert_eq!((site.standing(), site.asked()), (Standing::Allowed, vec![0]));
        site.says(Ok(Some(NEWER)));
        site.hears(|now| now.link = Link::Live).await;
        assert_eq!((site.standing(), site.asked()), (TOO_OLD, vec![0, 10]));
    }

    #[tokio::test(start_paused = true)]
    async fn what_an_earlier_answer_said_locks_nobody_out() {
        for unclear in [Ok(None), Err(Problem::NotReached)] {
            let site = Site::that_says(Ok(Some(NEWER)));
            pass(10).await;
            assert_eq!(site.standing(), TOO_OLD);
            site.says(unclear);
            site.hears(|now| now.slept += 1).await;
            assert_eq!(site.standing(), Standing::Allowed);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn it_ends_with_what_it_follows() {
        let (now, news) = watch::channel(Now::default());
        let (tell, _standing) = watch::channel(Standing::default());
        drop(now);
        follow(MINE, std::future::pending, news, tell).await;
    }
}
