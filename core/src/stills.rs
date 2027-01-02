//! The small pictures of streams on Home. Whoever has Home open asks for them, and only then does whoever shares send any.
//! They're never written anywhere. The contract is xove-api's docs.
use crate::{
    again::chance,
    api::{Api, PATIENCE, Problem, answered, how_long, whole},
    now::Now,
    room::{Code, Kind},
    view::Which,
};
use bytes::Bytes;
use reqwest::{Method, StatusCode, header};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, time::Duration};
use tokio::time::Instant;

/// Its longer side.
pub const LONGEST: u32 = 640;
/// What the API takes.
pub const LARGEST: usize = 200_000;
/// Until the next try when there's none yet, and how many of those before it's asked for as any other.
const SOON: Duration = Duration::from_secs(2);
const TRIES: u32 = 5;
/// When the API says to wait, and not for how long.
const TOO_MANY: Duration = Duration::from_secs(60);

/// Between one and the next, 10 to 15 seconds: each stream's come at their own moment.
pub fn apart() -> Duration {
    Duration::from_secs_f64(10.0 + 5.0 * chance())
}

/// What the API has for whoever asks for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Still {
    New {
        jpeg: Bytes,
        tag: Option<String>,
    },
    /// The one I have is the newest.
    Same,
    NotYet,
    /// That isn't live, or it isn't a room of mine.
    Gone,
}

/// Why the API didn't take one of mine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// Nobody looks, or that isn't mine to send.
    Unwanted,
    TooLarge,
    Wait(Duration),
    /// No answer, or this one wasn't good enough: the next one may be.
    Lost,
}

/// Somebody has Home open, or nobody does any more. Each one that comes has another number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Wanted {
    pub room: Code,
    pub kind: Option<Kind>,
    /// From when it came. 0: no more.
    pub seconds: u64,
    #[serde(skip)]
    pub number: u32,
}

impl Api {
    /// The newest one of a stream. Asking is what keeps them coming.
    pub async fn still(&self, room: &str, of: &Which, tag: Option<&str>) -> Result<Still, Problem> {
        let path = format!("/api/rooms/{room}/streams/{}/still", of.kind.word());
        let mut call = self
            .request(Method::GET, &path)?
            .query(&[("of", &of.code)])
            .timeout(PATIENCE);
        if let Some(tag) = tag {
            call = call.header(header::IF_NONE_MATCH, tag);
        }
        let answer = call.send().await.map_err(|_| Problem::NotReached)?;
        match answer.status() {
            StatusCode::NOT_MODIFIED => return Ok(Still::Same),
            StatusCode::NO_CONTENT => return Ok(Still::NotYet),
            StatusCode::NOT_FOUND => return Ok(Still::Gone),
            _ => {}
        }
        let answer = answered(Ok(answer)).await?;
        let tag = answer.headers().get(header::ETAG);
        let tag = tag.and_then(|tag| tag.to_str().ok()).map(str::to_owned);
        let jpeg = whole(answer, 2 * LARGEST).await?;
        Ok(Still::New { jpeg, tag })
    }

    /// I have Home open no more.
    pub async fn no_more_stills(&self) -> Result<(), Problem> {
        self.change(Method::DELETE, "/api/stills", |call| call)
            .await
            .map(drop)
    }

    /// One of a stream of mine.
    pub async fn send_still(&self, room: &str, kind: Kind, jpeg: Vec<u8>) -> Result<(), NotTaken> {
        let path = format!("/api/rooms/{room}/streams/{}/still", kind.word());
        let call = self.send(Method::PUT, &path, |call| {
            call.header(header::CONTENT_TYPE, "image/jpeg").body(jpeg)
        });
        let Ok(Ok(answer)) = call.await else {
            return Err(NotTaken::Lost);
        };
        match answer.status() {
            status if status.is_success() => Ok(()),
            StatusCode::CONFLICT | StatusCode::NOT_FOUND => Err(NotTaken::Unwanted),
            StatusCode::PAYLOAD_TOO_LARGE => Err(NotTaken::TooLarge),
            StatusCode::TOO_MANY_REQUESTS => Err(NotTaken::Wait(how_long(&answer).unwrap_or(TOO_MANY))),
            _ => Err(NotTaken::Lost),
        }
    }

    /// Whether Home shows this stream of mine, or only its colours.
    pub async fn show_preview(&self, room: &str, kind: Kind, on: bool) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/streams/{}/preview", kind.word());
        let body = json!({ "on": on });
        self.change(Method::PUT, &path, |call| call.json(&body))
            .await
            .map(drop)
    }
}

/// A stream on a card of Home.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct One {
    pub room: Code,
    pub of: Which,
}

/// One to ask for. Its number tells its answer from one that isn't waited for any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub one: One,
    pub tag: Option<String>,
    number: u32,
}

#[derive(Debug, Default)]
struct Kept {
    /// Of the one I have.
    tag: Option<String>,
    /// How often in a row there was none yet.
    tries: u32,
    /// The number of what was asked and has no answer yet.
    asked: Option<u32>,
    /// None: at once.
    next: Option<Instant>,
    /// The API doesn't have it. It may after the next connection.
    gone: bool,
}

/// When each stream on Home is asked for. Nothing is while Home doesn't show.
#[derive(Debug, Default)]
pub struct Stills {
    all: HashMap<One, Kept>,
    shows: bool,
    connected: bool,
    number: u32,
}

impl Stills {
    /// Whether Home is open and on screen. True when it was, and is no more: the API is told.
    pub fn home(&mut self, shows: bool) -> bool {
        let closed = self.shows && !shows;
        self.shows = shows;
        if closed {
            self.all.clear();
        }
        closed
    }

    pub fn link(&mut self, connected: bool) {
        if connected && !self.connected {
            for kept in self.all.values_mut() {
                // What was asked on the last connection may take long to fail.
                (kept.asked, kept.next, kept.tries, kept.gone) = (None, None, 0, false);
            }
        }
        self.connected = connected;
    }

    /// The ones Home shows, without those that are only to be seen as colours.
    pub fn are(&mut self, live: impl IntoIterator<Item = One>) {
        let mut before = std::mem::take(&mut self.all);
        if self.shows {
            let live = live.into_iter();
            self.all = live
                .map(|one| {
                    let kept = before.remove(&one).unwrap_or_default();
                    (one, kept)
                })
                .collect();
        }
    }

    pub fn has(&self, one: &One) -> bool {
        self.all.contains_key(one)
    }

    /// What's to be asked now, each given once, and how long until there's more.
    pub fn turn(&mut self, now: Instant) -> (Vec<Ask>, Option<Duration>) {
        if !self.shows || !self.connected {
            return (Vec::new(), None);
        }
        let (mut asks, mut wait) = (Vec::new(), None::<Duration>);
        for (one, kept) in &mut self.all {
            if kept.asked.is_some() || kept.gone {
                continue;
            }
            let left = kept.next.map(|next| next.duration_since(now)).unwrap_or_default();
            if !left.is_zero() {
                wait = Some(wait.map_or(left, |wait| wait.min(left)));
                continue;
            }
            self.number += 1;
            kept.asked = Some(self.number);
            asks.push(Ask {
                one: one.clone(),
                tag: kept.tag.clone(),
                number: self.number,
            });
        }
        (asks, wait)
    }

    /// Whether this answer is still waited for. `apart`: how long until the next one.
    pub fn came(
        &mut self,
        ask: &Ask,
        answer: &Result<Still, Problem>,
        now: Instant,
        apart: Duration,
    ) -> bool {
        let Some(kept) = self.all.get_mut(&ask.one) else {
            return false;
        };
        if kept.asked != Some(ask.number) {
            return false;
        }
        kept.asked = None;
        let mut wait = apart;
        match answer {
            Ok(Still::New { tag, .. }) => (kept.tag, kept.tries) = (tag.clone(), 0),
            Ok(Still::Same) => kept.tries = 0,
            Ok(Still::NotYet) => {
                kept.tag = None;
                if kept.tries < TRIES {
                    kept.tries += 1;
                    wait = SOON;
                }
            }
            Ok(Still::Gone) => (kept.tag, kept.gone) = (None, true),
            Err(Problem::TooMany(least)) => wait = apart.max(least.unwrap_or(TOO_MANY)),
            Err(_) => {}
        }
        kept.next = Some(now + wait);
        true
    }
}

/// When one of a stream of mine is to be sent: only for as long as the API says that someone looks.
#[derive(Clone, Debug)]
pub struct Sends {
    /// The last news of it that was read.
    number: u32,
    until: Option<Instant>,
    next: Option<Instant>,
    /// The longest side the API takes.
    pub longest: u32,
}

impl Default for Sends {
    fn default() -> Self {
        Self {
            number: 0,
            until: None,
            next: None,
            longest: LONGEST,
        }
    }
}

impl Sends {
    /// Reads what the API asked for. `room`: where this stream is live now, by the API. What comes while it's in none is
    /// for nobody, also later.
    pub fn hears(&mut self, news: &Now, kind: Kind, room: Option<&Code>, now: Instant) {
        let wanted = news.still_wanted.get(&kind).cloned().unwrap_or_default();
        if self.number == wanted.number {
            return;
        }
        self.number = wanted.number;
        if room != Some(&wanted.room) {
            return;
        }
        if wanted.seconds == 0 {
            self.stop();
            return;
        }
        // Said again before it's over, the next one stays at its moment.
        if self.until.is_none_or(|until| until <= now) {
            self.next = None;
        }
        self.until = Some(now + Duration::from_secs(wanted.seconds));
    }

    /// Nothing that was asked until now counts.
    pub fn from_now(news: &Now, kind: Kind) -> Self {
        Self {
            number: news.still_wanted.get(&kind).map_or(0, |wanted| wanted.number),
            ..Self::default()
        }
    }

    pub fn stop(&mut self) {
        self.until = None;
    }

    /// Someone still looks.
    pub fn is_wanted(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| until > now)
    }

    pub fn is_due(&self, now: Instant) -> bool {
        self.is_wanted(now) && self.next.is_none_or(|next| next <= now)
    }

    /// One goes now. The one after it comes `apart` from here.
    pub fn goes(&mut self, now: Instant, apart: Duration) {
        self.next = Some(now + apart);
    }

    pub fn came(&mut self, answer: &Result<(), NotTaken>, now: Instant) {
        match answer {
            Ok(()) | Err(NotTaken::Lost) => {}
            Err(NotTaken::Unwanted) => self.stop(),
            Err(NotTaken::TooLarge) => (self.longest, self.next) = ((self.longest / 2).max(160), None),
            Err(NotTaken::Wait(wait)) => self.next = self.next.max(Some(now + *wait)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::tests::api, event::read};

    const APART: Duration = Duration::from_secs(12);

    fn one(code: &str) -> One {
        One {
            room: "SOFA".into(),
            of: Which::new(code, Kind::Screen),
        }
    }

    fn new(tag: &str) -> Result<Still, Problem> {
        Ok(Still::New {
            jpeg: Bytes::from_static(b"jpeg"),
            tag: Some(tag.into()),
        })
    }

    /// Home is open, with these on it.
    fn home(codes: &[&str]) -> Stills {
        let mut stills = Stills::default();
        stills.link(true);
        stills.home(true);
        stills.are(codes.iter().map(|code| one(code)));
        stills
    }

    #[tokio::test]
    async fn what_the_api_has_is_told_apart() {
        let (api, asked) = api(vec![
            ("200 OK\r\nETag: \"7\"", "a picture"),
            ("304 Not Modified", ""),
            ("204 No Content", ""),
            ("404 Not Found", ""),
            (
                "429 Too Many Requests\r\nRetry-After: 20",
                r#"{"detail":"Wait."}"#,
            ),
            ("204 No Content", ""),
        ])
        .await;
        let of = Which::new("BIA", Kind::Camera);
        let first = api.still("SOFA", &of, None).await.unwrap();
        let jpeg = Bytes::from_static(b"a picture");
        let tag = Some("\"7\"".to_owned());
        assert_eq!(first, Still::New { jpeg, tag });
        assert_eq!(api.still("SOFA", &of, Some("\"7\"")).await, Ok(Still::Same));
        assert_eq!(api.still("SOFA", &of, None).await, Ok(Still::NotYet));
        assert_eq!(api.still("SOFA", &of, None).await, Ok(Still::Gone));
        let wait = Some(Duration::from_secs(20));
        assert_eq!(api.still("SOFA", &of, None).await, Err(Problem::TooMany(wait)));
        api.no_more_stills().await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("get /api/rooms/sofa/streams/camera/still?of=bia "));
        assert!(!asked[0].contains("if-none-match") && asked[1].contains("if-none-match: \"7\""));
        assert!(asked[5].starts_with("delete /api/stills "));
    }

    #[tokio::test]
    async fn one_of_mine_goes_as_the_picture_itself() {
        let (api, asked) = api(vec![
            ("204 No Content", ""),
            ("409 Conflict", r#"{"detail":"No.","reason":"unwanted"}"#),
            ("413 Content Too Large", ""),
            ("429 Too Many Requests\r\nRetry-After: 7", ""),
            ("404 Not Found", ""),
            ("422 Unprocessable Content", ""),
            ("204 No Content", ""),
        ])
        .await;
        let send = || api.send_still("SOFA", Kind::Screen, b"jpeg!".to_vec());
        assert_eq!(send().await, Ok(()));
        for no in [
            NotTaken::Unwanted,
            NotTaken::TooLarge,
            NotTaken::Wait(Duration::from_secs(7)),
            NotTaken::Unwanted,
            NotTaken::Lost,
        ] {
            assert_eq!(send().await, Err(no));
        }
        api.show_preview("SOFA", Kind::Screen, false).await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("put /api/rooms/sofa/streams/screen/still "));
        assert!(asked[0].contains("content-type: image/jpeg") && asked[0].ends_with("\r\n\r\njpeg!"));
        assert!(asked[6].starts_with("put /api/rooms/sofa/streams/screen/preview "));
        assert!(asked[6].ends_with(r#"{"on":false}"#));
    }

    #[test]
    fn nothing_is_asked_while_home_doesnt_show() {
        let now = Instant::now();
        let mut stills = Stills::default();
        stills.link(true);
        stills.are([one("BIA")]);
        assert_eq!(stills.turn(now), (vec![], None));
        assert!(!stills.home(true), "there's nothing to take back");
        stills.are([one("BIA")]);
        let (asks, _) = stills.turn(now);
        assert_eq!(asks.len(), 1);
        assert!(stills.home(false), "the API is told");
        assert!(!stills.home(false), "once");
        assert!(!stills.came(&asks[0], &new("1"), now, APART), "it's late");
        assert_eq!(stills.turn(now), (vec![], None));
        assert!(!stills.has(&one("BIA")), "what was there is forgotten");
    }

    #[test]
    fn each_is_asked_again_at_its_own_moment_with_what_i_have() {
        let now = Instant::now();
        let mut stills = home(&["BIA", "DAVI"]);
        let (asks, _) = stills.turn(now);
        assert_eq!(asks.len(), 2);
        assert_eq!(stills.turn(now), (vec![], None), "both are on their way");
        let of = |code: &str| asks.iter().find(|ask| ask.one == one(code)).unwrap();
        assert!(stills.came(of("BIA"), &new("1"), now, Duration::from_secs(10)));
        assert!(stills.came(of("DAVI"), &Ok(Still::Same), now, Duration::from_secs(14)));
        assert_eq!(stills.turn(now), (vec![], Some(Duration::from_secs(10))));
        let (asks, wait) = stills.turn(now + Duration::from_secs(10));
        assert_eq!(asks.len(), 1);
        assert_eq!((&asks[0].one, asks[0].tag.as_deref()), (&one("BIA"), Some("1")));
        assert_eq!(wait, Some(Duration::from_secs(4)));
        for _ in 0..50 {
            assert!((10.0..15.0).contains(&apart().as_secs_f64()));
        }
    }

    #[test]
    fn none_yet_is_asked_soon_five_times_and_then_as_any_other() {
        let mut now = Instant::now();
        let mut stills = home(&["BIA"]);
        for wait in [SOON, SOON, SOON, SOON, SOON, APART, APART] {
            let (asks, _) = stills.turn(now);
            stills.came(&asks[0], &Ok(Still::NotYet), now, APART);
            assert_eq!(stills.turn(now).1, Some(wait));
            now += wait;
        }
    }

    #[test]
    fn what_isnt_there_is_asked_no_more_until_the_next_connection() {
        let now = Instant::now();
        let mut stills = home(&["BIA"]);
        let (asks, _) = stills.turn(now);
        stills.came(&asks[0], &Ok(Still::Gone), now, APART);
        assert_eq!(stills.turn(now + 2 * APART), (vec![], None));
        stills.link(false);
        stills.link(true);
        assert_eq!(stills.turn(now).0.len(), 1);
        // Turned off by whoever shares it, or ended.
        stills.are([]);
        stills.link(false);
        stills.link(true);
        assert_eq!(stills.turn(now), (vec![], None));
    }

    #[test]
    fn a_no_waits_as_long_as_it_says() {
        let now = Instant::now();
        let mut stills = home(&["BIA"]);
        let (asks, _) = stills.turn(now);
        let wait = Duration::from_secs(40);
        stills.came(&asks[0], &Err(Problem::TooMany(Some(wait))), now, APART);
        assert_eq!(stills.turn(now).1, Some(wait));
    }

    /// The API asks for one.
    fn asks(now: Now, room: &str, kind: &str, seconds: u32) -> Now {
        let data = format!(r#"{{"room":"{room}","kind":"{kind}","seconds":{seconds}}}"#);
        now.after(read("still.wanted", &data).unwrap().unwrap())
    }

    #[test]
    fn one_goes_only_when_its_asked_for_and_for_as_long() {
        let (start, room) = (Instant::now(), "SOFA".to_owned());
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut sends = Sends::default();
        let hears = |sends: &mut Sends, now: &Now, at| sends.hears(now, Kind::Screen, Some(&room), at);
        let now = Now::default();
        hears(&mut sends, &now, start);
        assert!(!sends.is_due(start), "nobody looks");

        let now = asks(now, "SOFA", "screen", 30);
        hears(&mut sends, &now, start);
        assert!(sends.is_due(start), "the first one right away");
        sends.goes(start, APART);
        assert!(!sends.is_due(after(11)) && sends.is_due(after(12)));
        // The same news again isn't another one.
        hears(&mut sends, &now, after(20));
        assert!(!sends.is_due(after(30)));

        // Said again in time, it goes on, and the next one doesn't hurry.
        let now = asks(now, "SOFA", "screen", 30);
        hears(&mut sends, &now, after(10));
        assert!(!sends.is_due(after(11)) && sends.is_due(after(39)));

        let now = asks(now, "SOFA", "screen", 0);
        hears(&mut sends, &now, after(20));
        assert!(!sends.is_due(after(21)));
    }

    #[test]
    fn whats_asked_of_another_stream_or_of_none_is_never_sent() {
        let (at, room) = (Instant::now(), "SOFA".to_owned());
        let now = asks(Now::default(), "GAMES", "screen", 30);
        let now = asks(now, "SOFA", "camera", 30);
        let mut sends = Sends::default();
        sends.hears(&now, Kind::Screen, Some(&room), at);
        assert!(!sends.is_due(at));
        // It was asked before there was anything: what starts later isn't what they asked for.
        let now = asks(now, "SOFA", "screen", 30);
        sends.hears(&now, Kind::Screen, None, at);
        sends.hears(&now, Kind::Screen, Some(&room), at);
        assert!(!sends.is_due(at));
        let mut sends = Sends::from_now(&now, Kind::Screen);
        sends.hears(&now, Kind::Screen, Some(&room), at);
        assert!(!sends.is_due(at));
    }

    #[test]
    fn what_the_api_says_of_one_is_heeded() {
        let (at, room) = (Instant::now(), "SOFA".to_owned());
        let wanted = |sends: &mut Sends, number| {
            let mut now = asks(Now::default(), "SOFA", "screen", 30);
            now.still_wanted.get_mut(&Kind::Screen).unwrap().number = number;
            sends.hears(&now, Kind::Screen, Some(&room), at);
            sends.goes(at, APART);
        };
        let mut sends = Sends::default();
        wanted(&mut sends, 1);
        sends.came(&Err(NotTaken::TooLarge), at);
        assert!(
            sends.is_due(at) && sends.longest == LONGEST / 2,
            "a smaller one at once"
        );
        sends.goes(at, APART);
        sends.came(&Err(NotTaken::Wait(Duration::from_secs(20))), at);
        assert!(!sends.is_due(at + APART) && sends.is_due(at + Duration::from_secs(20)));
        sends.came(&Err(NotTaken::Unwanted), at);
        assert!(!sends.is_due(at + Duration::from_secs(20)));
        wanted(&mut sends, 2);
        assert!(sends.is_due(at + APART), "someone looks again");
    }
}
