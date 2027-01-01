//! What happened in my rooms: who was live, and who joined. Read a page at a time, the newest first. The contract is
//! xove-api's docs.
use crate::{
    api::{Api, PATIENCE, Problem, answered, read},
    room::{Code, known},
};
use jiff::Timestamp;
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use std::{collections::HashSet, time::Duration};
use tokio::time::Instant;

/// However much changes, the newest page is asked for once in this long.
const APART: Duration = Duration::from_secs(2);
/// Until what got no answer is asked for again: longer each time, and then as the last one.
const WAITS: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(45),
    Duration::from_secs(120),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Live,
    Joined,
}

/// Someone was live in a room of mine, from `from` until `at`, or joined it at `at`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    pub room: Code,
    pub code: Code,
    /// The person's, as it is now.
    pub name: String,
    pub picture: Option<String>,
    pub what: What,
    pub from: Option<Timestamp>,
    pub at: Timestamp,
}

impl Entry {
    /// It's the same one while this is. Live again soon after, its `at` moves.
    pub fn id(&self) -> String {
        let Self { room, code, .. } = self;
        let when = match self.what {
            What::Live => self.from.unwrap_or(self.at),
            What::Joined => self.at,
        };
        format!("{room} {code} {:?} {when}", self.what)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Page {
    /// Those this app can read: another kind, from a newer API, is left out.
    #[serde(deserialize_with = "known")]
    pub entries: Vec<Entry>,
    /// What asks for the one after it. None on the last one.
    #[serde(default)]
    pub next: Option<String>,
}

impl Api {
    /// None from an API that doesn't have this.
    pub async fn earlier(&self, before: Option<&str>) -> Result<Option<Page>, Problem> {
        let call = self.request(Method::GET, "/api/earlier")?.timeout(PATIENCE);
        let call = match before {
            Some(before) => call.query(&[("before", before)]),
            None => call,
        };
        let answer = call.send().await;
        if answer
            .as_ref()
            .is_ok_and(|answer| answer.status() == StatusCode::NOT_FOUND)
        {
            return Ok(None);
        }
        read(answered(answer).await?).await.map(Some)
    }
}

/// A page to ask for. Its number tells its answer from one that isn't waited for any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    number: u32,
    /// None: the newest one.
    pub before: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Turn {
    Ask(Ask),
    /// Look again after this long.
    Wait(Duration),
    Nothing,
}

/// What was read, and what to ask for next. One page at a time, and only while Home shows.
#[derive(Debug, Default)]
pub struct Earlier {
    /// The newest first. After the first `fresh` come those from before, which stay until their page is read again.
    all: Vec<Entry>,
    fresh: usize,
    /// What asks for the page after the fresh ones.
    next: Option<String>,
    /// The newest page is to be asked for.
    stale: bool,
    asked: Option<Ask>,
    number: u32,
    /// When the newest page was asked for last.
    newest_at: Option<Instant>,
    /// Nothing is asked before this, after a failure.
    again_at: Option<Instant>,
    failures: usize,
    shows: bool,
    connected: bool,
    /// The API doesn't have this. It may after the next connection.
    missing: bool,
    answered: bool,
    /// By the app's count of what may have changed this.
    news: u32,
    near_end: bool,
}

impl Earlier {
    /// Whether Home shows.
    pub fn home(&mut self, shows: bool) {
        if shows && !self.shows {
            self.stale = true;
            self.again_at = None;
        }
        self.shows = shows;
    }

    pub fn link(&mut self, connected: bool) {
        if connected && !self.connected {
            // What was asked on the last connection may take long to fail.
            (self.asked, self.again_at, self.failures) = (None, None, 0);
            (self.missing, self.stale) = (false, true);
        }
        self.connected = connected;
    }

    pub fn news(&mut self, news: u32) {
        self.stale |= self.news != news;
        self.news = news;
    }

    /// Little is left under what's in sight.
    pub fn near_end(&mut self, near: bool) {
        self.near_end = near;
    }

    /// It was for whoever has signed out.
    pub fn clear(&mut self) {
        *self = Self {
            number: self.number,
            shows: self.shows,
            news: self.news,
            near_end: self.near_end,
            newest_at: self.newest_at,
            ..Self::default()
        };
    }

    /// It's known what there is, or that there's no way to know.
    pub fn answered(&self) -> bool {
        self.answered || self.missing
    }

    /// What's to be done now. An `Ask` is given once.
    pub fn turn(&mut self, now: Instant) -> Turn {
        if !self.shows || !self.connected || self.missing || self.asked.is_some() {
            return Turn::Nothing;
        }
        let older = self.next.as_ref();
        let older = older.filter(|_| self.near_end || self.fresh < self.all.len());
        let before = if self.stale { None } else { older.cloned() };
        if !self.stale && before.is_none() {
            return Turn::Nothing;
        }
        let apart = self.newest_at.filter(|_| self.stale).map(|last| last + APART);
        let wait = self.again_at.max(apart).map(|then| then.duration_since(now));
        if let Some(wait) = wait.filter(|wait| !wait.is_zero()) {
            return Turn::Wait(wait);
        }
        if before.is_none() {
            self.stale = false;
            self.newest_at = Some(now);
        }
        self.number += 1;
        let ask = Ask {
            number: self.number,
            before,
        };
        self.asked = Some(ask.clone());
        Turn::Ask(ask)
    }

    pub fn came(&mut self, ask: &Ask, answer: Result<Option<Page>, Problem>, now: Instant) {
        if self.asked.as_ref() != Some(ask) {
            return;
        }
        self.asked = None;
        match answer {
            Ok(Some(page)) => {
                (self.again_at, self.failures, self.answered) = (None, 0, true);
                self.take(page, ask.before.is_none());
            }
            Ok(None) => {
                (self.all, self.fresh, self.next) = (Vec::new(), 0, None);
                self.missing = true;
            }
            // What was read stays.
            Err(problem) => {
                let least = match &problem {
                    Problem::TooMany(wait) => wait.unwrap_or_default(),
                    _ => Duration::ZERO,
                };
                // A page that's refused is asked for from the top.
                self.stale |= ask.before.is_none() || matches!(problem, Problem::Refused(_));
                let wait = WAITS[self.failures.min(WAITS.len() - 1)].max(least);
                self.failures += 1;
                self.again_at = Some(now + wait);
            }
        }
    }

    fn take(&mut self, page: Page, newest: bool) {
        if newest {
            self.fresh = 0;
        }
        let before = self.all.split_off(self.fresh);
        let mut known: HashSet<_> = self.all.iter().map(Entry::id).collect();
        let last = page.entries.last().map(|entry| entry.at);
        // One that moved up meanwhile may come twice.
        let new = page.entries.into_iter().filter(|entry| known.insert(entry.id()));
        self.all.extend(new);
        self.fresh = self.all.len();
        if page.next.is_some() {
            // Older than this page: nobody has said anything of them yet.
            let older = before
                .into_iter()
                .filter(|entry| last.is_none_or(|last| entry.at <= last) && !known.contains(&entry.id()));
            self.all.extend(older);
        }
        self.next = page.next;
    }

    /// What there is to show, each with its room's name. `rooms` are mine: their codes and names. One of a room that isn't known, or isn't mine any more, is
    /// left out.
    pub fn shown<'a>(&'a self, rooms: &'a [(Code, String)]) -> impl Iterator<Item = (&'a Entry, &'a str)> {
        self.all.iter().filter_map(|entry| {
            let (_, name) = rooms.iter().find(|(code, _)| *code == entry.room)?;
            Some((entry, name.as_str()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::api;

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(1_798_800_000 + minute * 60).unwrap()
    }

    fn joined(code: &str, minute: i64) -> Entry {
        Entry {
            room: "SOFA".into(),
            code: code.into(),
            name: code.into(),
            picture: None,
            what: What::Joined,
            from: None,
            at: at(minute),
        }
    }

    fn live(code: &str, from: i64, until: i64) -> Entry {
        Entry {
            what: What::Live,
            from: Some(at(from)),
            ..joined(code, until)
        }
    }

    fn page(entries: &[Entry], next: Option<&str>) -> Result<Option<Page>, Problem> {
        Ok(Some(Page {
            entries: entries.to_vec(),
            next: next.map(Into::into),
        }))
    }

    fn room(code: &str) -> (Code, String) {
        (code.into(), format!("The {code}"))
    }

    /// Home, connected, with a clock that only the test moves.
    struct Home {
        list: Earlier,
        now: Instant,
    }

    impl Home {
        fn open() -> Self {
            let mut list = Earlier::default();
            list.link(true);
            list.home(true);
            let now = Instant::now();
            Self { list, now }
        }

        fn later(&mut self, seconds: u64) -> &mut Self {
            self.now += Duration::from_secs(seconds);
            self
        }

        #[track_caller]
        fn asks(&mut self, before: Option<&str>) -> Ask {
            match self.list.turn(self.now) {
                Turn::Ask(ask) => {
                    assert_eq!(ask.before.as_deref(), before);
                    ask
                }
                other => panic!("it doesn't ask: {other:?}"),
            }
        }

        fn waits(&mut self) -> Option<u64> {
            match self.list.turn(self.now) {
                Turn::Wait(wait) => Some(wait.as_secs()),
                Turn::Nothing => None,
                Turn::Ask(ask) => panic!("it asks: {ask:?}"),
            }
        }

        fn is_told(&mut self, ask: &Ask, answer: Result<Option<Page>, Problem>) {
            self.list.came(ask, answer, self.now);
        }

        #[track_caller]
        fn reads(&mut self, before: Option<&str>, answer: Result<Option<Page>, Problem>) {
            let ask = self.asks(before);
            self.is_told(&ask, answer);
        }

        fn codes(&self) -> Vec<String> {
            self.list.all.iter().map(|entry| entry.code.clone()).collect()
        }
    }

    #[tokio::test]
    async fn a_page_is_read_without_what_this_app_doesnt_know() {
        const PAGE: &str = r#"{"entries":[
            {"room":"SOFA","code":"NINA","name":"Nina","picture":"/p?v=3","what":"live","from":"2027-01-01T19:10:00Z","at":"2027-01-01T20:02:00Z"},
            {"room":"SOFA","code":"RUI","name":"Rui","picture":null,"what":"danced","from":null,"at":"2027-01-01T10:00:00Z"},
            {"room":"SOFA","code":"DAVI","name":"Davi","picture":null,"what":"joined","from":null,"at":"2026-12-31T21:00:00Z"}],
            "next":"1767_SOFA_DAVI_joined"}"#;
        let (api, asked) = api(vec![
            ("200 OK", PAGE),
            ("200 OK", r#"{"entries":[],"next":null}"#),
            ("404 Not Found", ""),
            ("500 Internal Server Error", ""),
        ])
        .await;
        let first = api.earlier(None).await.unwrap().unwrap();
        let what: Vec<_> = first.entries.iter().map(|one| (&*one.code, one.what)).collect();
        assert_eq!(what, [("NINA", What::Live), ("DAVI", What::Joined)]);
        assert_eq!(
            first.entries[0].from,
            Some("2027-01-01T19:10:00Z".parse().unwrap())
        );
        let last = api.earlier(first.next.as_deref()).await.unwrap().unwrap();
        assert_eq!((last.entries.len(), last.next), (0, None));
        assert_eq!(api.earlier(None).await, Ok(None));
        assert_eq!(api.earlier(None).await, Err(Problem::NotReached));
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("get /api/earlier "), "{}", asked[0]);
        let second = "get /api/earlier?before=1767_sofa_davi_joined ";
        assert!(asked[1].starts_with(second), "{}", asked[1]);
    }

    #[test]
    fn the_newest_page_is_asked_for_each_time_home_opens() {
        let mut home = Home::open();
        home.reads(None, page(&[], None));
        assert_eq!(home.later(60).waits(), None);
        home.list.home(false);
        assert_eq!(home.waits(), None);
        home.list.home(true);
        home.reads(None, page(&[], None));
        home.list.home(true);
        assert_eq!(home.later(60).waits(), None, "it was open already");
    }

    #[test]
    fn nothing_is_asked_while_home_is_closed_or_the_connection_is_lost() {
        let mut home = Home::open();
        home.list.home(false);
        home.list.news(1);
        assert_eq!(home.waits(), None);
        home.list.home(true);
        home.list.link(false);
        assert_eq!(home.waits(), None);
        home.list.link(true);
        home.asks(None);
    }

    #[test]
    fn many_changes_together_are_one_more_question() {
        let mut home = Home::open();
        let first = home.asks(None);
        for news in 1..20 {
            home.list.news(news);
            assert_eq!(home.waits(), None, "one at a time");
        }
        home.is_told(&first, page(&[], None));
        assert_eq!(home.waits(), Some(2));
        home.list.news(20);
        home.later(2).reads(None, page(&[], None));
        assert_eq!(home.later(60).waits(), None);
        home.list.news(20);
        assert_eq!(home.waits(), None, "nothing new");
        home.list.news(21);
        home.asks(None);
    }

    #[test]
    fn older_pages_come_only_near_the_end_of_whats_there() {
        let mut home = Home::open();
        home.reads(None, page(&[joined("A", 9)], Some("one")));
        assert_eq!(home.waits(), None);
        home.list.near_end(true);
        let second = home.asks(Some("one"));
        assert_eq!(home.waits(), None, "it's on its way");
        home.is_told(&second, page(&[joined("A", 9), joined("B", 8)], Some("two")));
        assert_eq!(home.codes(), ["A", "B"], "nothing is there twice");
        home.reads(Some("two"), page(&[joined("C", 7)], None));
        assert_eq!((home.codes().len(), home.waits()), (3, None), "that was all");
    }

    #[test]
    fn what_was_read_further_down_stays_until_its_page_is_read_again() {
        let mut home = Home::open();
        home.list.near_end(true);
        home.reads(None, page(&[joined("A", 9), joined("B", 8)], Some("one")));
        home.reads(Some("one"), page(&[joined("C", 7), joined("D", 6)], Some("two")));
        home.reads(Some("two"), page(&[joined("E", 5)], None));
        home.list.near_end(false);
        // B and C left, and N joined.
        home.list.news(1);
        home.later(9);
        home.reads(None, page(&[joined("N", 10), joined("A", 9)], Some("new one")));
        assert_eq!(home.codes(), ["N", "A", "B", "C", "D", "E"]);
        home.reads(
            Some("new one"),
            page(&[joined("D", 6), joined("E", 5)], Some("new two")),
        );
        assert_eq!(home.codes(), ["N", "A", "D", "E"]);
        assert_eq!(home.waits(), None, "no further than it was");
    }

    #[test]
    fn whoever_is_live_again_soon_after_moves_up_as_the_same_one() {
        let mut home = Home::open();
        home.list.near_end(true);
        home.reads(None, page(&[joined("A", 9)], Some("one")));
        home.reads(Some("one"), page(&[live("B", 1, 5), joined("C", 4)], None));
        let before = home.list.all[1].id();
        home.list.news(1);
        home.later(9);
        home.reads(None, page(&[live("B", 1, 12), joined("A", 9)], Some("one")));
        assert_eq!(home.codes(), ["B", "A", "C"]);
        assert_eq!(home.list.all[0].id(), before);
        assert_ne!(live("B", 2, 5).id(), before);
        assert_ne!(joined("B", 1).id(), before);
    }

    #[test]
    fn an_api_without_it_is_not_asked_again_until_the_next_connection() {
        let mut home = Home::open();
        home.reads(None, Ok(None));
        assert!(home.list.answered() && home.codes().is_empty());
        home.list.news(1);
        home.list.home(false);
        home.list.home(true);
        assert_eq!(home.later(600).waits(), None);
        home.list.link(false);
        home.list.link(true);
        home.asks(None);
    }

    #[test]
    fn no_answer_keeps_whats_there_and_is_asked_again_later_and_later() {
        let mut home = Home::open();
        home.reads(None, page(&[joined("A", 9)], None));
        home.list.news(1);
        home.later(2);
        for wait in [5, 15, 45, 120, 120] {
            home.reads(None, Err(Problem::NotReached));
            assert_eq!(home.codes(), ["A"]);
            assert_eq!(home.waits(), Some(wait));
            home.later(wait);
        }
        let minutes = Some(Duration::from_secs(600));
        home.reads(None, Err(Problem::TooMany(minutes)));
        assert_eq!(home.waits(), Some(600), "as long as the API says");
        home.later(600).reads(None, page(&[], None));
        assert_eq!(home.codes(), [""; 0]);
        home.list.news(2);
        home.later(2).reads(None, Err(Problem::NotReached));
        assert_eq!(home.waits(), Some(5), "it starts again");
    }

    #[test]
    fn an_older_page_that_fails_is_asked_for_again_and_one_thats_refused_from_the_top() {
        let mut home = Home::open();
        home.list.near_end(true);
        home.reads(None, page(&[joined("A", 9)], Some("one")));
        home.reads(Some("one"), Err(Problem::NotReached));
        assert_eq!(home.waits(), Some(5));
        home.later(5)
            .reads(Some("one"), Err(Problem::Refused("No.".into())));
        assert_eq!(home.waits(), Some(15));
        home.later(15).asks(None);
    }

    #[test]
    fn nothing_of_whoever_signed_out_stays_or_comes_late() {
        let mut home = Home::open();
        home.reads(None, page(&[joined("A", 9)], None));
        home.list.news(1);
        let late = home.later(9).asks(None);
        home.list.link(false);
        home.list.clear();
        assert!(home.codes().is_empty() && !home.list.answered());
        home.is_told(&late, page(&[joined("A", 9)], None));
        assert!(home.codes().is_empty());
        home.list.link(true);
        let mine = home.later(9).asks(None);
        home.is_told(&late, page(&[joined("A", 9)], None));
        home.is_told(&mine, page(&[joined("B", 9)], None));
        assert_eq!(home.codes(), ["B"]);
    }

    #[test]
    fn a_room_that_isnt_known_yet_shows_once_it_is() {
        let mut home = Home::open();
        let other = Entry {
            room: "GAMES".into(),
            ..joined("B", 8)
        };
        home.reads(None, page(&[joined("A", 9), other], None));
        let shown = |rooms: &[(Code, String)]| -> Vec<String> {
            let shown = home.list.shown(rooms);
            shown.map(|(one, room)| format!("{} {room}", one.code)).collect()
        };
        assert_eq!(shown(&[room("SOFA")]), ["A The SOFA"]);
        assert_eq!(
            shown(&[room("SOFA"), room("GAMES")]),
            ["A The SOFA", "B The GAMES"]
        );
        assert!(shown(&[]).is_empty());
    }
}
