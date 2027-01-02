//! What the owner and the moderators of a room can do about someone in it, and what's said of a time-out. The API has the
//! last word. What someone gives as a reason is only for its person and for those who look after the room: it's never logged.
use crate::{
    api::{Api, PATIENCE, Problem, answered, read},
    room::{Code, Kind, known},
    rooms::Role,
};
use jiff::{SignedDuration, Timestamp, civil::DateTime, tz::TimeZone};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fmt;

/// How long something lasts.
pub use jiff::SignedDuration as Lasts;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const LONGEST: i64 = 365 * DAY;

/// Somebody stays in the room, and can't write, speak or share until then.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct TimeOut {
    pub until: Timestamp,
    #[serde(default)]
    pub reason: Option<String>,
}

impl fmt::Debug for TimeOut {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "until {}", self.until)
    }
}

/// Why I can't come into a room any more.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Banned {
    #[serde(default)]
    pub reason: Option<String>,
}

impl fmt::Debug for Banned {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("banned")
    }
}

/// The same, from a way into it: also which room it is.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct BannedFrom {
    pub room: Lost,
    #[serde(flatten)]
    pub why: Banned,
}

/// A ban from before this Xovê was open, which none of mine has shown me yet.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Missed {
    pub code: Code,
    pub room: Lost,
    #[serde(flatten)]
    pub why: Banned,
}

/// A room that was mine.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Lost {
    pub name: String,
    pub picture: Option<String>,
}

impl fmt::Debug for BannedFrom {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.why.fmt(f)
    }
}

/// A stream to stop: one of them, or all of that person's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stops {
    pub code: Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
}

/// What came of several at once. Who had just left, or had just stopped, is in neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Several {
    pub done: Vec<Code>,
    pub refused: Vec<Code>,
}

/// Who did it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct By {
    pub code: Code,
    pub name: String,
}

/// Someone who is banned from a room, or timed out in it: then it says until when.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Sanction {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    /// None when they're no longer known.
    #[serde(default)]
    pub by: Option<By>,
    pub at: Timestamp,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub until: Option<Timestamp>,
}

impl fmt::Debug for Sanction {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} at {}", self.code, self.at)
    }
}

/// Both the newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sanctions {
    #[serde(default, deserialize_with = "known")]
    pub bans: Vec<Sanction>,
    #[serde(default, deserialize_with = "known")]
    pub time_outs: Vec<Sanction>,
}

impl Sanctions {
    /// Until when this person is timed out.
    pub fn until(&self, person: &str, now: Timestamp) -> Option<Timestamp> {
        let theirs = self.time_outs.iter().find(|one| one.code == person);
        theirs.and_then(|one| one.until).filter(|until| *until > now)
    }
}

impl Role {
    /// Whether I may time out, disconnect or ban someone who is this in the room (ADR-0164). Nobody acts on themselves:
    /// that's for whoever asks.
    pub fn may_act_on(self, theirs: Self) -> bool {
        match self {
            Self::Owner => theirs != Self::Owner,
            Self::Moderator => theirs == Self::Member,
            Self::Member => false,
        }
    }
}

/// How long a time-out lasts, as it's chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Minutes,
    Hours,
    Days,
}

impl Unit {
    pub const ALL: [Self; 3] = [Self::Minutes, Self::Hours, Self::Days];

    /// None for no time, or for more than the API takes: a year.
    pub fn times(self, many: u32) -> Option<SignedDuration> {
        let one = match self {
            Self::Minutes => MINUTE,
            Self::Hours => HOUR,
            Self::Days => DAY,
        };
        let seconds = one * i64::from(many);
        (MINUTE..=LONGEST)
            .contains(&seconds)
            .then(|| SignedDuration::from_secs(seconds))
    }
}

/// On the clock and the calendar of someone this far ahead of UTC.
fn theirs(at: Timestamp, ahead: i64) -> DateTime {
    let there = at.checked_add(SignedDuration::from_secs(ahead)).unwrap_or(at);
    TimeZone::UTC.to_datetime(there)
}

fn month(at: DateTime) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    NAMES[usize::from(at.month().unsigned_abs()) - 1]
}

fn days_between(one: DateTime, other: DateTime) -> i64 {
    let days = |at: DateTime| at.date().duration_since(jiff::civil::date(1970, 1, 1)).as_hours() / 24;
    days(other) - days(one)
}

/// After "until": "22:13", "tomorrow at 22:13" or "January 8 at 21:13". `ahead` is how many seconds this person's clock is
/// ahead of UTC.
pub fn until(then: Timestamp, now: Timestamp, ahead: i64) -> String {
    let (there, here) = (theirs(then, ahead), theirs(now, ahead));
    let clock = format!("{:02}:{:02}", there.hour(), there.minute());
    match days_between(here, there) {
        ..=0 => clock,
        1 => format!("tomorrow at {clock}"),
        _ => format!("{} {} at {clock}", month(there), there.day()),
    }
}

/// By itself, in a column: "Today at 23:10".
pub fn until_when(then: Timestamp, now: Timestamp, ahead: i64) -> String {
    let words = until(then, now, ahead);
    match words.strip_prefix("tomorrow") {
        Some(rest) => format!("Tomorrow{rest}"),
        None if words.len() == "22:13".len() => format!("Today at {words}"),
        None => words,
    }
}

/// The day something happened: "Today", "Yesterday" or "December 10". Of another year, also which.
pub fn since_when(then: Timestamp, now: Timestamp, ahead: i64) -> String {
    let (there, here) = (theirs(then, ahead), theirs(now, ahead));
    match days_between(there, here) {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        // December is still near in January.
        2..=180 => format!("{} {}", month(there), there.day()),
        _ => format!("{} {}, {}", month(there), there.day(), there.year()),
    }
}

/// What's left of it, in one unit and as near as it gets: "5 hours". It's never none.
pub fn left(then: Timestamp, now: Timestamp) -> String {
    let near = |many: i64, one: i64| (many + one / 2) / one;
    let seconds = then.as_second() - now.as_second();
    let minutes = near(seconds, MINUTE).max(1);
    let (many, what) = match minutes {
        ..=59 => (minutes, "minute"),
        60..=1439 => (near(minutes, 60), "hour"),
        _ => (near(minutes, 1440), "day"),
    };
    // 23 hours and a half are nearer to a day.
    let (many, what) = if (many, what) == (24, "hour") {
        (1, "day")
    } else {
        (many, what)
    };
    format!("{many} {what}{}", if many == 1 { "" } else { "s" })
}

impl Api {
    /// Who is banned from a room I look after, and who is timed out in it.
    pub async fn sanctions(&self, room: &str) -> Result<Sanctions, Problem> {
        let path = format!("/api/rooms/{room}/bans");
        let call = self.request(Method::GET, &path)?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    /// Out of the room now. They may come back.
    pub async fn disconnect(&self, room: &str, person: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/members/{person}/disconnect");
        self.change(Method::POST, &path, |call| call).await.map(drop)
    }

    /// It replaces one that's there already.
    pub async fn time_out(
        &self,
        room: &str,
        person: &str,
        until: Timestamp,
        reason: Option<&str>,
    ) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/members/{person}/time-out");
        let body = json!({ "until": until, "reason": reason });
        let call = self.change(Method::PUT, &path, |call| call.json(&body));
        call.await.map(drop)
    }

    pub async fn end_time_out(&self, room: &str, person: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/members/{person}/time-out");
        self.change(Method::DELETE, &path, |call| call).await.map(drop)
    }

    async fn several(&self, path: &str, body: &serde_json::Value) -> Result<Several, Problem> {
        #[derive(Deserialize)]
        struct One {
            code: Code,
        }
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            stopped: Vec<One>,
            #[serde(default)]
            disconnected: Vec<Code>,
            #[serde(default)]
            refused: Vec<Code>,
        }
        let Answer {
            stopped,
            disconnected,
            refused,
        } = read(self.change(Method::POST, path, |call| call.json(body)).await?).await?;
        let stopped = stopped.into_iter().map(|one| one.code);
        Ok(Several {
            done: stopped.chain(disconnected).collect(),
            refused,
        })
    }

    /// For everyone. Its person may turn it on again.
    pub async fn microphone_off(&self, room: &str, person: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/members/{person}/microphone/off");
        self.change(Method::POST, &path, |call| call).await.map(drop)
    }

    /// The sound of their screen, in the same way.
    pub async fn mute_stream(&self, room: &str, person: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/members/{person}/streams/screen/mute");
        self.change(Method::POST, &path, |call| call).await.map(drop)
    }

    /// Each is checked alone: those I may not stop are refused, and the rest stops. `done` has one code for each stream.
    pub async fn stop_streams(&self, room: &str, streams: &[Stops]) -> Result<Several, Problem> {
        let path = format!("/api/rooms/{room}/streams/stop");
        self.several(&path, &json!({ "streams": streams })).await
    }

    pub async fn disconnect_all(&self, room: &str, people: &[Code]) -> Result<Several, Problem> {
        let path = format!("/api/rooms/{room}/disconnect");
        self.several(&path, &json!({ "codes": people })).await
    }

    /// `messages`: what they wrote that the chat still has goes too.
    pub async fn ban(
        &self,
        room: &str,
        person: &str,
        reason: Option<&str>,
        messages: bool,
    ) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/bans/{person}");
        let body = json!({ "reason": reason, "messages": messages });
        let call = self.change(Method::PUT, &path, |call| call.json(&body));
        call.await.map(drop)
    }

    /// I was told that I'm banned from this room: none of my Xovês has to say it again.
    pub async fn ban_was_shown(&self, room: &str) -> Result<(), Problem> {
        let path = format!("/api/me/bans/{room}/shown");
        self.change(Method::PUT, &path, |call| call).await.map(drop)
    }

    pub async fn unban(&self, room: &str, person: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/bans/{person}");
        self.change(Method::DELETE, &path, |call| call).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::api;

    fn at(when: &str) -> Timestamp {
        when.parse().unwrap()
    }

    #[test]
    fn the_owner_acts_on_anyone_and_a_moderator_on_members() {
        use Role::{Member, Moderator, Owner};
        for (mine, may) in [
            (Owner, [false, true, true]),
            (Moderator, [false, false, true]),
            (Member, [false, false, false]),
        ] {
            let on = [Owner, Moderator, Member].map(|theirs| mine.may_act_on(theirs));
            assert_eq!(on, may, "{mine:?}");
        }
    }

    #[test]
    fn whats_left_is_said_in_one_unit() {
        let now = at("2027-01-02T12:00:00Z");
        for (then, words) in [
            ("2027-01-02T11:00:00Z", "1 minute"),
            ("2027-01-02T12:00:20Z", "1 minute"),
            ("2027-01-02T12:05:00Z", "5 minutes"),
            ("2027-01-02T12:59:10Z", "59 minutes"),
            ("2027-01-02T13:00:00Z", "1 hour"),
            ("2027-01-02T13:29:00Z", "1 hour"),
            ("2027-01-02T17:10:00Z", "5 hours"),
            ("2027-01-03T11:40:00Z", "1 day"),
            ("2027-01-03T12:00:00Z", "1 day"),
            ("2027-01-09T12:00:00Z", "7 days"),
        ] {
            assert_eq!(left(at(then), now), words, "{then}");
        }
    }

    #[test]
    fn until_when_is_by_the_persons_own_clock_and_calendar() {
        const SAO_PAULO: i64 = -3 * HOUR;
        let now = at("2027-01-02T00:13:00Z");
        for (then, ahead, words, alone) in [
            ("2027-01-02T01:13:00Z", SAO_PAULO, "22:13", "Today at 22:13"),
            (
                "2027-01-02T05:13:00Z",
                SAO_PAULO,
                "tomorrow at 02:13",
                "Tomorrow at 02:13",
            ),
            ("2027-01-02T05:13:00Z", 0, "05:13", "Today at 05:13"),
            (
                "2027-01-09T00:13:00Z",
                SAO_PAULO,
                "January 8 at 21:13",
                "January 8 at 21:13",
            ),
        ] {
            assert_eq!(until(at(then), now, ahead), words);
            assert_eq!(until_when(at(then), now, ahead), alone);
        }
        for (then, words) in [
            ("2027-01-01T04:00:00Z", "Today"),
            ("2027-01-01T02:00:00Z", "Yesterday"),
            ("2026-12-10T12:00:00Z", "December 10"),
            ("2026-01-10T12:00:00Z", "January 10, 2026"),
        ] {
            assert_eq!(since_when(at(then), now, SAO_PAULO), words, "{then}");
        }
    }

    #[test]
    fn a_time_out_lasts_from_a_minute_to_a_year() {
        for (unit, many, hours) in [(Unit::Hours, 3, Some(3)), (Unit::Days, 365, Some(365 * 24))] {
            assert_eq!(unit.times(many).map(|lasts| lasts.as_hours()), hours);
        }
        assert_eq!(Unit::Minutes.times(1).map(|lasts| lasts.as_secs()), Some(60));
        for (unit, many) in [(Unit::Minutes, 0), (Unit::Days, 366), (Unit::Days, u32::MAX)] {
            assert_eq!(unit.times(many), None, "{many} {unit:?}");
        }
    }

    #[test]
    fn a_reason_isnt_written_where_things_are_written_down() {
        let (until, reason) = (at("2027-01-02T12:00:00Z"), Some("Spoilers".to_owned()));
        let all = format!(
            "{:?} {:?}",
            TimeOut {
                until,
                reason: reason.clone()
            },
            Banned { reason }
        );
        assert!(!all.contains("Spoilers"), "{all}");
    }

    #[tokio::test]
    async fn each_call_says_what_the_api_expects() {
        const BANS: &str = r#"{"bans":[{"code":"LIA","name":"Lia","picture":null,"by":{"code":"ANA","name":"Ana"},
            "at":"2027-01-01T10:00:00Z","reason":"Ads"}],"timeOuts":[{"code":"BIA","name":"Bia","picture":null,"by":null,
            "at":"2027-01-01T10:00:00Z","reason":null,"until":"2027-01-01T12:00:00Z"}]}"#;
        let done = "204 No Content";
        let (api, asked) = api(vec![
            ("200 OK", BANS),
            (done, ""),
            (done, ""),
            (done, ""),
            (done, ""),
            (done, ""),
        ])
        .await;
        let sanctions = api.sanctions("SOFA").await.unwrap();
        assert_eq!(sanctions.bans[0].by.as_ref().unwrap().name, "Ana");
        let until = at("2027-01-01T12:00:00Z");
        assert_eq!(sanctions.until("BIA", at("2027-01-01T11:59:59Z")), Some(until));
        assert_eq!(sanctions.until("BIA", until), None, "it's over");
        assert_eq!(sanctions.until("LIA", at("2027-01-01T11:00:00Z")), None);
        api.disconnect("SOFA", "BIA").await.unwrap();
        api.time_out("SOFA", "BIA", until, Some("Loud")).await.unwrap();
        api.end_time_out("SOFA", "BIA").await.unwrap();
        api.ban("SOFA", "BIA", None, true).await.unwrap();
        api.unban("SOFA", "BIA").await.unwrap();
        let asked = asked.await.unwrap();
        let expected = [
            ["get /api/rooms/sofa/bans ", ""],
            ["post /api/rooms/sofa/members/bia/disconnect ", ""],
            [
                "put /api/rooms/sofa/members/bia/time-out ",
                r#"{"reason":"loud","until":"2027-01-01t12:00:00z"}"#,
            ],
            ["delete /api/rooms/sofa/members/bia/time-out ", ""],
            [
                "put /api/rooms/sofa/bans/bia ",
                r#"{"messages":true,"reason":null}"#,
            ],
            ["delete /api/rooms/sofa/bans/bia ", ""],
        ];
        assert_eq!(asked.len(), expected.len());
        for (asked, [call, body]) in asked.iter().zip(expected) {
            assert!(
                asked.starts_with(call) && asked.contains(body),
                "{call}{body} in {asked}"
            );
        }
    }

    #[tokio::test]
    async fn of_several_it_says_who_was_done_and_who_wasnt() {
        let (api, asked) = api(vec![
            ("204 No Content", ""),
            ("204 No Content", ""),
            (
                "200 OK",
                r#"{"stopped":[{"code":"BIA","kind":"screen"},{"code":"BIA","kind":"camera"}],"refused":["LEO"]}"#,
            ),
            ("200 OK", r#"{"disconnected":["BIA"],"refused":[]}"#),
        ])
        .await;
        api.microphone_off("SOFA", "BIA").await.unwrap();
        api.mute_stream("SOFA", "BIA").await.unwrap();
        let stops = [
            Stops {
                code: "BIA".into(),
                kind: None,
            },
            Stops {
                code: "LEO".into(),
                kind: Some(Kind::Camera),
            },
        ];
        let several = api.stop_streams("SOFA", &stops).await.unwrap();
        assert_eq!(several.done, ["BIA", "BIA"]);
        assert_eq!(several.refused, ["LEO"]);
        let several = api.disconnect_all("SOFA", &["BIA".into(), "GIL".into()]).await;
        assert_eq!(several.unwrap().done, ["BIA"]);
        let asked = asked.await.unwrap();
        for (asked, [call, body]) in asked.iter().zip([
            ["post /api/rooms/sofa/members/bia/microphone/off ", ""],
            ["post /api/rooms/sofa/members/bia/streams/screen/mute ", ""],
            [
                "post /api/rooms/sofa/streams/stop ",
                r#"{"streams":[{"code":"bia"},{"code":"leo","kind":"camera"}]}"#,
            ],
            ["post /api/rooms/sofa/disconnect ", r#"{"codes":["bia","gil"]}"#],
        ]) {
            assert!(
                asked.starts_with(call) && asked.contains(body),
                "{call}{body} in {asked}"
            );
        }
    }
}
