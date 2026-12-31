//! A room seen from outside, before going in: who is there, who shares what, and a cover of each stream.
use crate::{
    api::{Api, Problem, read},
    room::{Code, Kind, Person, known},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use reqwest::Method;
use serde::{Deserialize, Deserializer};
use serde_json::json;

/// A cover's colours, row by row, 3 bytes each: all that's ever seen of a stream from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cover(Vec<u8>);

impl Cover {
    pub const WIDE: usize = 32;
    pub const TALL: usize = 18;

    /// None when it isn't exactly as big as one is.
    pub fn new(colours: Vec<u8>) -> Option<Self> {
        (colours.len() == Self::WIDE * Self::TALL * 3).then_some(Self(colours))
    }

    /// Of a picture in its own shape, 4 bytes a point: each colour is of all the points it stands for. What the picture
    /// doesn't fill is black.
    pub fn of(points: &[u8], wide: usize, tall: usize) -> Option<Self> {
        if wide == 0 || tall == 0 || points.len() != wide * tall * 4 {
            return None;
        }
        // The biggest one of its shape that's inside.
        let across = (Self::TALL * wide).div_ceil(tall).min(Self::WIDE);
        let down = (Self::WIDE * tall).div_ceil(wide).min(Self::TALL);
        let (left, top) = ((Self::WIDE - across) / 2, (Self::TALL - down) / 2);
        let part = |at: usize, of: usize, all: usize| {
            let first = at * all / of;
            first..((at + 1) * all / of).max(first + 1)
        };
        let mut colours = vec![0; Self::WIDE * Self::TALL * 3];
        for row in 0..down {
            for column in 0..across {
                let (mut sum, mut count) = ([0; 3], 0);
                for y in part(row, down, tall) {
                    for x in part(column, across, wide) {
                        let point = &points[(y * wide + x) * 4..][..3];
                        sum.iter_mut()
                            .zip(point)
                            .for_each(|(sum, one)| *sum += usize::from(*one));
                        count += 1;
                    }
                }
                let to = ((top + row) * Self::WIDE + left + column) * 3;
                colours[to..to + 3].copy_from_slice(&sum.map(|sum| (sum / count) as u8));
            }
        }
        Self::new(colours)
    }

    pub fn colours(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Shared {
    pub kind: Kind,
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    pub since: Timestamp,
    /// None yet, or one this app can't read.
    #[serde(default, deserialize_with = "cover")]
    pub cover: Option<Cover>,
}

fn cover<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Cover>, D::Error> {
    let words = Option::<String>::deserialize(from)?;
    Ok(words
        .and_then(|words| STANDARD.decode(words).ok())
        .and_then(Cover::new))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Look {
    pub total: u32,
    pub taken: u32,
    pub waiting: u32,
    /// Who arrived first comes first.
    #[serde(default, deserialize_with = "known")]
    pub people: Vec<Person>,
    /// The oldest first.
    #[serde(default, deserialize_with = "known")]
    pub streams: Vec<Shared>,
}

impl Look {
    pub fn is_full(&self) -> bool {
        self.total > 0 && self.taken >= self.total
    }

    fn in_order(mut self) -> Self {
        self.streams
            .sort_by(|a, b| (a.since, &a.code, a.kind).cmp(&(b.since, &b.code, b.kind)));
        self.people
            .sort_by(|a, b| (a.since, &a.code).cmp(&(b.since, &b.code)));
        self
    }
}

/// "Ana", "Ana and Bia", "Ana, Bia and 3 others": never more than `most` names.
pub fn names(all: &[&str], most: usize) -> String {
    let (named, others) = if all.len() > most {
        let others = all.len() - (most - 1);
        (&all[..most - 1], Some(format!("{others} others")))
    } else {
        (all, None)
    };
    let mut parts: Vec<&str> = named.to_vec();
    parts.extend(others.as_deref());
    match parts.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_owned(),
        Some((last, before)) => format!("{} and {last}", before.join(", ")),
    }
}

impl Api {
    pub async fn look(&self, room: &str) -> Result<Look, Problem> {
        let path = format!("/api/rooms/{room}/outside");
        let call = self.change(Method::GET, &path, |call| call);
        read::<Look>(call.await?).await.map(Look::in_order)
    }

    /// Of a stream of mine, for those who look from outside.
    pub async fn cover(&self, room: &str, kind: Kind, cover: &Cover) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/streams/{}/cover", kind.word());
        let body = json!({ "cover": STANDARD.encode(cover.colours()) });
        self.change(Method::PUT, &path, |call| call.json(&body))
            .await
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::api;

    #[tokio::test]
    async fn a_room_is_read_from_outside_and_a_cover_that_isnt_one_is_left_out() {
        let good = STANDARD.encode(vec![7; 1728]);
        let stream = |code: &str, since: &str, cover: &str| {
            format!(
                r#"{{"kind":"screen","code":"{code}","name":"{code}","picture":null,"since":"2026-12-29T00:00:0{since}Z","cover":{cover}}}"#
            )
        };
        let all = [
            stream("LEO", "2", &format!(r#""{good}""#)),
            stream("BIA", "1", r#""AAAA""#),
            stream("GIL", "3", "null"),
        ]
        .join(",");
        let said = format!(r#"{{"total":3,"taken":3,"waiting":1,"people":[],"streams":[{all}]}}"#);
        let (api, asked) = api(vec![("200 OK", said.leak())]).await;
        let look = api.look("K7Q2PX9M").await.unwrap();
        let covers: Vec<_> = look
            .streams
            .iter()
            .map(|one| (one.code.as_str(), one.cover.is_some()))
            .collect();
        assert_eq!(covers, [("BIA", false), ("LEO", true), ("GIL", false)]);
        assert!(look.is_full() && look.waiting == 1);
        assert!(asked.await.unwrap()[0].starts_with("get /api/rooms/k7q2px9m/outside "));
    }

    #[tokio::test]
    async fn a_newer_kind_of_stream_is_left_out_and_the_room_still_shows() {
        let said = r#"{"total":3,"taken":1,"waiting":0,
            "people":[{"code":"BIA","name":"Bia","picture":null,"since":"2026-12-29T00:00:00Z"}],
            "streams":[{"kind":"hologram","code":"BIA","name":"Bia","picture":null,"since":"2026-12-29T00:00:00Z"}]}"#;
        let (api, _) = api(vec![("200 OK", said)]).await;
        let look = api.look("SOFA").await.unwrap();
        assert_eq!((look.people.len(), look.streams), (1, vec![]));
    }

    #[tokio::test]
    async fn my_cover_goes_to_its_stream() {
        let (api, asked) = api(vec![("204 No Content", "")]).await;
        let cover = Cover::new(vec![0; 1728]).unwrap();
        api.cover("K7Q2PX9M", Kind::Screen, &cover).await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("put /api/rooms/k7q2px9m/streams/screen/cover "));
        assert!(asked[0].contains(&format!(r#""cover":"{}""#, "a".repeat(2304))));
    }

    #[test]
    fn a_tall_picture_is_in_the_middle_of_its_cover() {
        let cover = Cover::of(&[9; 10 * 18 * 4], 10, 18).unwrap();
        let row = &cover.colours()[..32 * 3];
        assert!(row[..33].iter().all(|one| *one == 0) && row[33..63].iter().all(|one| *one == 9));
        assert!(row[63..].iter().all(|one| *one == 0));
        // A bigger one of the same shape gives the same.
        assert_eq!(Cover::of(&[9; 100 * 180 * 4], 100, 180).unwrap(), cover);
        assert!(Cover::of(&[9; 40], 10, 18).is_none() && Cover::new(vec![0; 5]).is_none());
    }

    #[test]
    fn each_colour_of_a_cover_is_of_all_its_points() {
        // Black and white, one after the other.
        let points: Vec<u8> = (0..320 * 180)
            .flat_map(|at| [if at % 2 == 0 { 0 } else { 200 }; 4])
            .collect();
        let cover = Cover::of(&points, 320, 180).unwrap();
        assert!(cover.colours().iter().all(|one| *one == 100));
    }

    #[test]
    fn a_few_are_named_and_many_are_counted() {
        let all = ["Ana", "Bia", "João", "Leo", "Rafa"];
        assert_eq!(names(&all[..0], 3), "");
        assert_eq!(names(&all[..1], 3), "Ana");
        assert_eq!(names(&all[..3], 3), "Ana, Bia and João");
        assert_eq!(names(&all, 3), "Ana, Bia and 3 others");
    }
}
