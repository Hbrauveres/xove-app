//! The ways into a room: an invite for one person, or asking by the room's fixed link, which is its own code.
use crate::{
    admin::Restriction,
    api::{Api, PATIENCE, Problem, answered, read},
    room::{Code, if_known},
    rooms::MyRoom,
};
use jiff::Timestamp;
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Lasts {
    Hour,
    Day,
    Week,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum State {
    Open,
    /// It came with a request for access that no admin has decided yet.
    Waiting,
    Used,
    Ended,
    Revoked,
    /// A word from a newer API.
    #[default]
    #[serde(other)]
    Unknown,
}

/// Someone an invite names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Named {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
}

/// An invite, for whoever looks after the room.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    /// Only when I made it.
    pub code: Option<Code>,
    #[serde(default)]
    pub state: State,
    pub by: Option<Named>,
    pub made_at: Timestamp,
    pub ends_at: Timestamp,
    pub used_by: Option<Named>,
    pub used_at: Option<Timestamp>,
}

/// Someone who waits to be let in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asker {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    pub message: Option<String>,
    pub at: Timestamp,
}

/// What an invite opens.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InvitedTo {
    pub name: String,
    pub picture: Option<String>,
    /// Who made it.
    pub by: Option<String>,
    /// The room's code, only when I'm in it already.
    pub room: Option<Code>,
    /// The room takes nobody new for now. Never why: that's for its members.
    #[serde(default, deserialize_with = "if_known")]
    pub restriction: Option<Restriction>,
}

/// What a room's fixed link shows, and where what I asked stands.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Door {
    pub name: String,
    pub picture: Option<String>,
    /// The room's code, only when I'm in it already.
    pub room: Option<Code>,
    pub waiting: bool,
    /// When I can ask again, after a no.
    pub again: Option<Timestamp>,
    /// The room takes nobody new for now. Never why: that's for its members.
    #[serde(default, deserialize_with = "if_known")]
    pub restriction: Option<Restriction>,
}

/// What a code opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Invite(InvitedTo),
    Door(Door),
}

impl Opens {
    /// Nobody gets in by it now. Who is in the room already isn't kept from it.
    pub fn restricted(&self, now: Timestamp) -> Option<&Restriction> {
        // What I asked still waits, and can be answered once it takes people again.
        if matches!(self, Self::Door(door) if door.waiting) {
            return None;
        }
        let (Self::Invite(InvitedTo {
            room, restriction, ..
        })
        | Self::Door(Door {
            room, restriction, ..
        })) = self;
        let keeps = |one: &&Restriction| one.kind.keeps_people_out() && one.lasts(now);
        restriction.as_ref().filter(|_| room.is_none()).filter(keeps)
    }
}

/// A code as it's written for people.
pub fn written(code: &str) -> String {
    match code.split_at_checked(4) {
        Some((start, end)) if !end.is_empty() => format!("{start}-{end}"),
        _ => code.into(),
    }
}

const NOTHING: &str = "This code doesn't open a room.";

fn missing(answer: &Result<reqwest::Response, reqwest::Error>) -> bool {
    answer
        .as_ref()
        .is_ok_and(|answer| answer.status() == StatusCode::NOT_FOUND)
}

impl Api {
    /// A link to send: to an invite, or to a room's door.
    pub fn link(&self, door: bool, code: &str) -> String {
        let place = if door { "r" } else { "i" };
        self.site()
            .join(&format!("/{place}/{}", written(code)))
            .map(String::from)
            .unwrap_or_default()
    }

    /// Nothing says which of the two a code is: an invite first, and a room only when there's no such invite.
    pub async fn what_opens(&self, code: &str) -> Result<Opens, Problem> {
        let call = self.request(Method::GET, &format!("/api/invites/{code}"))?;
        let answer = call.timeout(PATIENCE).send().await;
        if missing(&answer) {
            return self.opens_a_room(code).await;
        }
        read(answered(answer).await?).await.map(Opens::Invite)
    }

    /// For a code that can't be an invite's, such as one from a room's link.
    pub async fn opens_a_room(&self, code: &str) -> Result<Opens, Problem> {
        let door = self.request(Method::GET, &format!("/api/doors/{code}"))?;
        let answer = door.timeout(PATIENCE).send().await;
        if missing(&answer) {
            return Err(Problem::Refused(NOTHING.into()));
        }
        read(answered(answer).await?).await.map(Opens::Door)
    }

    pub async fn door(&self, room: &str) -> Result<Door, Problem> {
        self.reads(&format!("/api/doors/{room}")).await
    }

    /// I'm a member of its room from now on.
    pub async fn use_invite(&self, code: &str) -> Result<MyRoom, Problem> {
        let path = format!("/api/invites/{code}/use");
        read(self.change(Method::POST, &path, |call| call).await?).await
    }

    pub async fn ask_at(&self, room: &str, message: &str) -> Result<Door, Problem> {
        let path = format!("/api/doors/{room}/ask");
        let body = json!({ "message": message.trim() });
        read(self.change(Method::POST, &path, |call| call.json(&body)).await?).await
    }

    // For whoever looks after the room.

    /// The newest first.
    pub async fn invites(&self, room: &str) -> Result<Vec<Invite>, Problem> {
        self.reads(&format!("/api/rooms/{room}/invites")).await
    }

    pub async fn invite(&self, room: &str, lasts: Lasts) -> Result<Invite, Problem> {
        let path = format!("/api/rooms/{room}/invites");
        let body = json!({ "lasts": lasts });
        read(self.change(Method::POST, &path, |call| call.json(&body)).await?).await
    }

    pub async fn revoke(&self, room: &str, invite: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/invites/{invite}");
        self.change(Method::DELETE, &path, |call| call).await.map(drop)
    }

    /// The first to ask first.
    pub async fn askers(&self, room: &str) -> Result<Vec<Asker>, Problem> {
        self.reads(&format!("/api/rooms/{room}/asks")).await
    }

    /// Lets them in or declines. Answers who still waits.
    pub async fn answer(&self, room: &str, person: &str, let_in: bool) -> Result<Vec<Asker>, Problem> {
        let how = if let_in { "let-in" } else { "turn-away" };
        let path = format!("/api/rooms/{room}/asks/{person}/{how}");
        read(self.change(Method::POST, &path, |call| call).await?).await
    }

    async fn reads<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, Problem> {
        let call = self.request(Method::GET, path)?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::api;

    #[tokio::test]
    async fn each_call_says_what_the_api_expects() {
        const ROOM: &str = r#"{"code":"SOFA","name":"Sofa","picture":null,"role":"MEMBER"}"#;
        const INVITE: &str = r#"{"id":"1-2","code":null,"state":"OPEN","by":{"code":"ANA","name":"Ana","picture":null},
            "madeAt":"2026-12-01T10:00:00Z","endsAt":"2026-12-02T10:00:00Z","usedBy":null,"usedAt":null}"#;
        const DOOR: &str = r#"{"name":"Sofa","picture":null,"room":null,"waiting":true,"again":null}"#;
        let (ok, done) = ("200 OK", "204 No Content");
        let (api, asked) = api(vec![
            (ok, ROOM),
            (ok, DOOR),
            ("201 Created", INVITE),
            (done, ""),
            (ok, "[]"),
            (ok, "[]"),
            (ok, "[]"),
            (ok, "[]"),
        ])
        .await;
        api.use_invite("K7Q2PX9M").await.unwrap();
        assert!(api.ask_at("SOFA", " hi ").await.unwrap().waiting);
        assert_eq!(api.invite("SOFA", Lasts::Week).await.unwrap().state, State::Open);
        api.revoke("SOFA", "1-2").await.unwrap();
        api.invites("SOFA").await.unwrap();
        api.askers("SOFA").await.unwrap();
        api.answer("SOFA", "ANA", true).await.unwrap();
        api.answer("SOFA", "ANA", false).await.unwrap();
        // They're compared in small letters.
        let asked = asked.await.unwrap();
        let expected = [
            ["post /api/invites/k7q2px9m/use ", ""],
            ["post /api/doors/sofa/ask ", r#"{"message":"hi"}"#],
            ["post /api/rooms/sofa/invites ", r#"{"lasts":"week"}"#],
            ["delete /api/rooms/sofa/invites/1-2 ", ""],
            ["get /api/rooms/sofa/invites ", ""],
            ["get /api/rooms/sofa/asks ", ""],
            ["post /api/rooms/sofa/asks/ana/let-in ", ""],
            ["post /api/rooms/sofa/asks/ana/turn-away ", ""],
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
    async fn a_code_is_an_invite_and_only_if_there_is_none_a_room() {
        const NO: &str = r#"{"detail":"Not there."}"#;
        let (api, asked) = api(vec![
            (
                "200 OK",
                r#"{"name":"Sofa","picture":null,"by":"Ana","endsAt":"2026-12-02T10:00:00Z","room":null}"#,
            ),
            ("404 Not Found", NO),
            (
                "200 OK",
                r#"{"name":"Sofa","picture":null,"room":"SOFA","waiting":false,"again":null}"#,
            ),
            ("410 Gone", r#"{"detail":"This invite has ended."}"#),
            ("404 Not Found", NO),
            ("404 Not Found", NO),
        ])
        .await;
        assert!(
            matches!(api.what_opens("A").await, Ok(Opens::Invite(to)) if to.by.as_deref() == Some("Ana"))
        );
        assert!(matches!(api.what_opens("B").await, Ok(Opens::Door(door)) if door.room.is_some()));
        let refused = |why: &str| Err(Problem::Refused(why.into()));
        assert_eq!(api.what_opens("C").await, refused("This invite has ended."));
        assert_eq!(api.what_opens("D").await, refused(NOTHING));
        assert_eq!(
            asked.await.unwrap().len(),
            6,
            "an ended invite isn't looked for as a room"
        );
    }

    #[test]
    fn a_way_into_a_room_that_takes_nobody_says_it_to_who_isnt_in_it() {
        let now = "2027-01-02T12:00:00Z".parse().unwrap();
        let restricted = |change: serde_json::Value| {
            let mut door = json!({ "name": "Sofa", "picture": null, "room": null, "waiting": false, "again": null,
                "restriction": { "kind": "people", "until": "2027-01-08T21:13:00Z" } });
            for (key, value) in change.as_object().unwrap() {
                door[key] = value.clone();
            }
            let invite = Opens::Invite(serde_json::from_value(door.clone()).unwrap());
            let door = Opens::Door(serde_json::from_value(door).unwrap());
            [invite, door].map(|opens| opens.restricted(now).is_some())
        };
        assert_eq!(restricted(json!({})), [true; 2]);
        assert_eq!(
            restricted(json!({ "restriction": { "kind": "closed", "until": null } })),
            [true; 2]
        );
        let sharing = json!({ "restriction": { "kind": "sharing", "until": null } });
        assert_eq!(restricted(sharing), [false; 2], "people still join");
        let over = json!({ "restriction": { "kind": "closed", "until": "2027-01-02T12:00:00Z" } });
        assert_eq!(restricted(over), [false; 2]);
        assert_eq!(restricted(json!({ "room": "SOFA" })), [false; 2], "I'm in it");
        assert_eq!(
            restricted(json!({ "waiting": true })),
            [true, false],
            "what I asked waits"
        );
        assert_eq!(restricted(json!({ "restriction": null })), [false; 2]);
    }

    #[test]
    fn a_link_is_made_where_the_api_is() {
        let settings = |name: &str| (name == "XOVE_API_URL").then(|| "https://stage.example".into());
        let addresses = crate::addresses::Addresses::from_settings(settings).unwrap();
        let api = Api::new(&addresses).unwrap();
        assert_eq!(api.link(false, "K7Q2PX9M"), "https://stage.example/i/K7Q2-PX9M");
        assert_eq!(api.link(true, "K7Q2PX9M"), "https://stage.example/r/K7Q2-PX9M");
    }

    #[test]
    fn a_word_from_a_newer_api_is_no_error() {
        assert_eq!(serde_json::from_str::<State>("\"LOST\"").unwrap(), State::Unknown);
    }

    #[tokio::test]
    async fn whoever_is_banned_hears_which_room_it_is_and_why() {
        const BANNED: &str = r#"{"detail":"You're banned from this room.",
            "banned":{"room":{"name":"Sofa","picture":"/p"},"reason":"Ads"}}"#;
        let (api, _) = api(vec![
            ("403 Forbidden", BANNED),
            ("403 Forbidden", r#"{"detail":"No."}"#),
        ])
        .await;
        let Err(Problem::Banned(from)) = api.what_opens("K7Q2PX9M").await else {
            panic!("it opened");
        };
        assert_eq!(
            (from.room.name.as_str(), from.why.reason.as_deref()),
            ("Sofa", Some("Ads"))
        );
        assert!(!format!("{from:?}").contains("Ads"), "never in a log");
        let other = api.what_opens("K7Q2PX9M").await;
        assert_eq!(other, Err(Problem::Refused("No.".into())));
    }
}
