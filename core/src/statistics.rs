//! What someone did on Xovê: four numbers and the achievements. The API counts them and says who may see them; the names,
//! the rules and how they're written are here.
use crate::{
    api::{Api, Problem, answered, read},
    profile::written,
    room::known,
};
use jiff::{Timestamp, tz::Offset};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use std::{cmp::Reverse, time::Duration};

const PATIENCE: Duration = Duration::from_secs(10);
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statistics {
    /// While at least one other person watched.
    pub streamed_seconds: u64,
    pub watched_seconds: u64,
    pub streams: u64,
    pub messages: u64,
    /// All of them, in the API's order. One this app doesn't know is left out.
    #[serde(default, deserialize_with = "known")]
    pub achievements: Vec<Achievement>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    pub what: What,
    pub goal: u64,
    /// It can go past the goal, and fall under it again: what was earned stays earned.
    pub have: u64,
    pub earned_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum What {
    FirstStream,
    HundredHours,
    NightOwl,
    FullHouse,
    RoomBuilder,
    Chatterbox,
    Founder,
    MultiViewer,
    FrontRow,
    FaceToFace,
    Marathon,
    DoubleFeature,
    MovieNight,
    BigScreen,
    SideBySide,
    EarlyBird,
    Host,
    Regular,
    Trusted,
    Neighbour,
    GoodAnswer,
    CrowdPleaser,
    OnTheAir,
    WellWisher,
}

/// What an achievement is about: each has its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    Streaming,
    Watching,
    Rooms,
    Talking,
    Xove,
}

impl What {
    pub const ALL: [Self; 24] = [
        Self::FirstStream,
        Self::HundredHours,
        Self::NightOwl,
        Self::FullHouse,
        Self::RoomBuilder,
        Self::Chatterbox,
        Self::Founder,
        Self::MultiViewer,
        Self::FrontRow,
        Self::FaceToFace,
        Self::Marathon,
        Self::DoubleFeature,
        Self::MovieNight,
        Self::BigScreen,
        Self::SideBySide,
        Self::EarlyBird,
        Self::Host,
        Self::Regular,
        Self::Trusted,
        Self::Neighbour,
        Self::GoodAnswer,
        Self::CrowdPleaser,
        Self::OnTheAir,
        Self::WellWisher,
    ];

    /// What it's called, and what it asks for.
    pub fn says(self) -> (&'static str, &'static str) {
        match self {
            Self::FirstStream => ("First stream", "Share a screen for the first time"),
            Self::HundredHours => ("100 hours live", "Stream for 100 hours"),
            Self::NightOwl => ("Night owl", "Stream past 3 in the morning, five times"),
            Self::FullHouse => ("Full house", "Have everyone in the room watching you"),
            Self::RoomBuilder => ("Room builder", "Create a room"),
            Self::Chatterbox => ("Chatterbox", "Send 1,000 messages"),
            Self::Founder => ("Founder", "Join in Xovê's first month"),
            Self::MultiViewer => ("Multi-viewer", "Watch four streams at once for an hour"),
            Self::FrontRow => ("Front row", "Watch for 250 hours"),
            Self::FaceToFace => ("Face to face", "Share your camera for the first time"),
            Self::Marathon => ("Marathon", "Stream for six hours in a row"),
            Self::DoubleFeature => ("Double feature", "Share a screen and a camera together"),
            Self::MovieNight => ("Movie night", "Watch for three hours without a break"),
            Self::BigScreen => ("Big screen", "Watch in full screen for ten hours"),
            Self::SideBySide => ("Side by side", "Watch a stream over another program"),
            Self::EarlyBird => ("Early bird", "Arrive first in a room, ten times"),
            Self::Host => ("Host", "Have ten people join by your invites"),
            Self::Regular => ("Regular", "Visit the same room on 30 days"),
            Self::Trusted => ("Trusted", "Become a moderator"),
            Self::Neighbour => ("Neighbour", "Be in five rooms"),
            Self::GoodAnswer => ("Good answer", "Reply to 100 messages"),
            Self::CrowdPleaser => ("Crowd pleaser", "Get ten reactions on one message"),
            Self::OnTheAir => ("On the air", "Talk for ten hours"),
            Self::WellWisher => ("Well wisher", "Comment on ten profiles"),
        }
    }

    pub fn about(self) -> About {
        match self {
            Self::FirstStream
            | Self::HundredHours
            | Self::NightOwl
            | Self::FullHouse
            | Self::FaceToFace
            | Self::Marathon
            | Self::DoubleFeature => About::Streaming,
            Self::MultiViewer
            | Self::FrontRow
            | Self::MovieNight
            | Self::BigScreen
            | Self::SideBySide
            | Self::EarlyBird => About::Watching,
            Self::RoomBuilder | Self::Host | Self::Regular | Self::Trusted | Self::Neighbour => About::Rooms,
            Self::Chatterbox | Self::GoodAnswer | Self::CrowdPleaser | Self::OnTheAir | Self::WellWisher => {
                About::Talking
            }
            Self::Founder => About::Xove,
        }
    }

    fn is_time(self) -> bool {
        matches!(
            self,
            Self::HundredHours
                | Self::MultiViewer
                | Self::FrontRow
                | Self::Marathon
                | Self::MovieNight
                | Self::BigScreen
                | Self::OnTheAir
        )
    }
}

impl Achievement {
    /// How far along it is, from 0 to 1. None once it's earned, and for what either happened or didn't.
    pub fn part(&self) -> Option<f32> {
        let counts = self.earned_at.is_none() && self.goal > 1 && self.have > 0;
        #[expect(clippy::cast_precision_loss, reason = "it's only drawn")]
        counts.then(|| (self.have as f32 / self.goal as f32).min(1.0))
    }

    /// "214 of 250 h", rounded down.
    pub fn progress(&self) -> String {
        let (have, goal) = (self.have.min(self.goal), self.goal);
        if !self.what.is_time() {
            return format!("{have} of {}", whole(goal));
        }
        if goal <= HOUR {
            return format!("{} of {} min", have / MINUTE, goal / MINUTE);
        }
        if have < HOUR {
            return format!("{} min of {} h", have / MINUTE, short(goal / HOUR));
        }
        format!("{} of {} h", short(have / HOUR), short(goal / HOUR))
    }

    /// The day it was earned, where the clock is so many seconds ahead of UTC: "12 October 2026".
    pub fn earned_on(&self, ahead: i64) -> Option<String> {
        let there = Offset::from_seconds(i32::try_from(ahead).ok()?).ok()?;
        Some(written(there.to_datetime(self.earned_at?).date()))
    }
}

/// The earned ones first. Otherwise they stay in their order.
pub fn earned_first(all: &mut [Achievement]) {
    all.sort_by_key(|one| one.earned_at.is_none());
}

/// The two that are nearest to being earned, the nearest first.
pub fn closest(all: &[Achievement]) -> Vec<&Achievement> {
    let mut near: Vec<_> = all.iter().filter(|one| one.part().is_some()).collect();
    near.sort_by_key(|one| Reverse(one.part().map(|part| (part * 1_000_000.0) as u32)));
    near.truncate(2);
    near
}

/// So much time as a number and its unit: hours, or minutes until there's a whole one.
pub fn time(seconds: u64) -> (u64, &'static str) {
    match seconds {
        MINUTE..HOUR => (seconds / MINUTE, "min"),
        _ => (seconds / HOUR, "h"),
    }
}

/// "1,000", as the rules write it.
fn whole(number: u64) -> String {
    match (number / 1000, number % 1000) {
        (0, _) => number.to_string(),
        (thousands, rest) => format!("{thousands},{rest:03}"),
    }
}

/// "980", "3.4 k": never more than there is.
pub fn short(number: u64) -> String {
    match (number / 1000, number % 1000 / 100) {
        (0, _) => number.to_string(),
        (thousands, 0) => format!("{thousands} k"),
        (thousands, hundreds) => format!("{thousands}.{hundreds} k"),
    }
}

impl Api {
    /// None when there's nothing to show me, which the API doesn't explain. An older one doesn't know the question.
    pub async fn statistics(&self, code: &str) -> Result<Option<Statistics>, Problem> {
        let call = self.request(Method::GET, &format!("/api/people/{code}/statistics"))?;
        let answer = call.timeout(PATIENCE).send().await;
        let nothing = [StatusCode::NO_CONTENT, StatusCode::NOT_FOUND];
        if (answer.as_ref()).is_ok_and(|answer| nothing.contains(&answer.status())) {
            return Ok(None);
        }
        read(answered(answer).await?).await.map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(what: What, have: u64, goal: u64) -> Achievement {
        Achievement {
            what,
            goal,
            have,
            earned_at: None,
        }
    }

    #[test]
    fn numbers_are_short_and_never_more_than_there_is() {
        for (number, says) in [
            (0, "0"),
            (999, "999"),
            (1000, "1 k"),
            (3499, "3.4 k"),
            (12_999, "12.9 k"),
        ] {
            assert_eq!(short(number), says);
        }
        for (seconds, is) in [
            (0, (0, "h")),
            (59, (0, "h")),
            (60, (1, "min")),
            (3599, (59, "min")),
            (461_000, (128, "h")),
        ] {
            assert_eq!(time(seconds), is, "{seconds}");
        }
    }

    #[test]
    fn progress_is_in_what_each_counts() {
        let says = |what, have, goal| one(what, have, goal).progress();
        assert_eq!(says(What::FrontRow, 771_300, 900_000), "214 of 250 h");
        assert_eq!(says(What::MultiViewer, 2579, 3600), "42 of 60 min");
        assert_eq!(says(What::Marathon, 2400, 21_600), "40 min of 6 h");
        assert_eq!(says(What::Chatterbox, 870, 1000), "870 of 1,000");
        assert_eq!(says(What::Regular, 22, 30), "22 of 30");
    }

    #[test]
    fn only_what_counts_up_and_has_begun_is_on_its_way() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let earned = Achievement {
            earned_at: Some(now),
            ..one(What::NightOwl, 2, 5)
        };
        assert_eq!(earned.part(), None, "earned stays earned");
        assert_eq!(one(What::RoomBuilder, 0, 1).part(), None);
        assert_eq!(one(What::Host, 0, 10).part(), None);
        assert_eq!(one(What::Host, 4, 10).part(), Some(0.4));
        let mut all = vec![
            one(What::Host, 4, 10),
            one(What::Regular, 29, 30),
            one(What::Trusted, 0, 1),
            earned.clone(),
            one(What::GoodAnswer, 40, 100),
        ];
        let near: Vec<_> = closest(&all).iter().map(|one| one.what).collect();
        assert_eq!(near, [What::Regular, What::Host], "of two as far, the first");
        earned_first(&mut all);
        let order: Vec<_> = all.iter().map(|one| one.what).collect();
        let then = [
            What::NightOwl,
            What::Host,
            What::Regular,
            What::Trusted,
            What::GoodAnswer,
        ];
        assert_eq!(order, then);
        let day = all[0].earned_on(0).unwrap();
        assert_eq!(day, "15 January 2027");
        assert_eq!(all[0].earned_on(-10 * 3600).unwrap(), "14 January 2027");
    }

    #[test]
    fn one_from_a_newer_api_is_left_out() {
        let said = r#"{"streamedSeconds":1,"watchedSeconds":2,"streams":3,"messages":4,"more":5,"achievements":[
            {"what":"MOON_WALK","goal":1,"have":0},{"what":"HUNDRED_HOURS","goal":360000,"have":1,"earnedAt":"2027-01-12T21:04:00Z"}]}"#;
        let read: Statistics = serde_json::from_str(said).unwrap();
        assert_eq!(read.achievements.len(), 1);
        assert_eq!(read.achievements[0].what, What::HundredHours);
        assert!(read.achievements[0].earned_at.is_some());
    }

    #[tokio::test]
    async fn nothing_to_show_is_no_failure() {
        let said = r#"{"streamedSeconds":461000,"watchedSeconds":771300,"streams":96,"messages":3400,"achievements":[]}"#;
        let (api, asked) = crate::api::tests::api(vec![
            ("200 OK", said),
            ("204 No Content", ""),
            ("404 Not Found", ""),
            ("500 Internal Server Error", ""),
        ])
        .await;
        let leo = api.statistics("LEO").await.unwrap().unwrap();
        assert_eq!((leo.streamed_seconds, leo.messages), (461_000, 3400));
        assert_eq!(api.statistics("LEO").await, Ok(None));
        assert_eq!(api.statistics("LEO").await, Ok(None), "an older API");
        assert!(api.statistics("LEO").await.is_err());
        assert!(asked.await.unwrap()[0].starts_with("get /api/people/leo/statistics "));
    }

    #[test]
    fn each_has_its_own_words() {
        let all: std::collections::HashSet<_> = What::ALL.iter().map(|one| one.says()).collect();
        assert_eq!(all.len(), 24);
    }
}
