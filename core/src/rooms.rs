//! The rooms I'm in, as the bar on the left shows them.
use crate::{
    admin::Restriction,
    api::{Api, PATIENCE, Problem, answered, read},
    crop::Crop,
    moderation::TimeOut,
    profile::FileKind,
    room::{Code, Kind, if_known, known},
    rules,
    voice::Voices,
};
use bytes::Bytes;
use jiff::Timestamp;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What I am in a room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Role {
    Owner,
    Moderator,
    /// Or a word from a newer API: whoever isn't known to be more is this.
    #[default]
    #[serde(other)]
    Member,
}

/// What can be done in a room. The API has the last word; this is only what's worth showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// And everything else of looking after it: its picture, what it's for, who can come in and who speaks.
    Invite,
    /// What's only its owner's: its name, the roles of its people, and the end of it.
    Settings,
    /// For good. The owner hands it over or deletes it.
    Leave,
}

impl Role {
    pub fn may(self, action: Action) -> bool {
        match action {
            Action::Invite => self != Self::Member,
            Action::Settings => self == Self::Owner,
            Action::Leave => self != Self::Owner,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Owner => "Owner",
            Self::Moderator => "Moderator",
            Self::Member => "Member",
        }
    }
}

/// Someone who is in a room for good, there now or not.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Member {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    #[serde(default)]
    pub role: Role,
    pub since: Timestamp,
}

/// Someone who is in a room now, as its members see it from outside.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Face {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
}

/// A screen or a camera that's live in a room, and whose it is: one of those who are in it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Share {
    pub code: Code,
    pub kind: Kind,
    /// Home may show it. Otherwise only its colours. An older API has none to show.
    #[serde(default = "yes")]
    pub preview: bool,
}

fn yes() -> bool {
    true
}

/// What changes in a room. What isn't said stays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Change {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// An empty one takes it away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asking: Option<bool>,
    /// An API that doesn't know it leaves it as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voices>,
}

/// A room I'm a member of, seen from outside it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MyRoom {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    /// What its owner says it's for, in one line.
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub role: Role,
    /// I marked it. Nobody else knows.
    #[serde(default)]
    pub favorite: bool,
    /// People can ask to join it.
    #[serde(default)]
    pub asking: bool,
    /// Who may speak in it.
    #[serde(default)]
    pub voice: Voices,
    /// How many are in it now, and whether one of them is live.
    #[serde(default)]
    pub people: u32,
    #[serde(default)]
    pub live: bool,
    /// Who they are, the first to arrive first. An older API says only how many.
    #[serde(default, deserialize_with = "known")]
    pub here: Vec<Face>,
    /// What each one shares, the oldest first.
    #[serde(default, deserialize_with = "known")]
    pub streams: Vec<Share>,
    /// It grows with anything that's seen of it from outside. It starts again with the API.
    #[serde(default)]
    pub version: u64,
    /// How many wait to be let in. Only for whoever can answer them.
    #[serde(default)]
    pub asks: u32,
    /// I'm timed out in it. Nobody else's is here.
    #[serde(default, rename = "timeOut")]
    pub time_out: Option<TimeOut>,
    /// What the whole room is kept from, by one of those who look after Xovê.
    #[serde(default, deserialize_with = "if_known")]
    pub restriction: Option<Restriction>,
    /// I'm one of them: I may restrict it, stop streams and disconnect people, whatever my role.
    #[serde(default)]
    pub admin: bool,
}

impl MyRoom {
    pub fn letters(&self) -> String {
        letters(&self.name)
    }
}

/// What stands for a room's picture when it has none: the name's first two letters. A name with none has its first emoji.
pub fn letters(name: &str) -> String {
    if !name.contains(char::is_alphanumeric) {
        return rules::first_seen(name.trim_start()).to_owned();
    }
    let mut letters = name.chars().filter(|c| c.is_alphanumeric());
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters.next()).collect()
}

impl Api {
    pub async fn create_room(&self, name: &str, asking: bool) -> Result<MyRoom, Problem> {
        let body = json!({ "name": name, "asking": asking });
        let call = self.change(Method::POST, "/api/rooms", |call| call.json(&body));
        read(call.await?).await
    }

    pub async fn change_room(&self, room: &str, change: &Change) -> Result<MyRoom, Problem> {
        let path = format!("/api/rooms/{room}");
        let call = self.change(Method::PUT, &path, |call| call.json(change));
        read(call.await?).await
    }

    pub async fn delete_room(&self, room: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}");
        self.change(Method::DELETE, &path, |call| call).await.map(drop)
    }

    pub async fn favorite(&self, room: &str, on: bool) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/favorite");
        let body = json!({ "on": on });
        let call = self.change(Method::PUT, &path, |call| call.json(&body));
        call.await.map(drop)
    }

    pub async fn room_picture(
        &self,
        room: &str,
        file: Bytes,
        kind: FileKind,
        crop: Crop,
    ) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/picture");
        self.send_photo(&path, file, kind, crop).await.map(drop)
    }

    pub async fn no_room_picture(&self, room: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/picture");
        self.change(Method::DELETE, &path, |call| call).await.map(drop)
    }

    /// Who is in a room of mine for good, the longest first.
    pub async fn members(&self, room: &str) -> Result<Vec<Member>, Problem> {
        let path = format!("/api/rooms/{room}/members");
        let call = self.request(Method::GET, &path)?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    /// Makes someone a moderator or a member. Answers who is in it now.
    pub async fn give_role(&self, room: &str, person: &str, role: Role) -> Result<Vec<Member>, Problem> {
        let path = format!("/api/rooms/{room}/members/{person}");
        let body = json!({ "role": role });
        let call = self.change(Method::PUT, &path, |call| call.json(&body));
        read(call.await?).await
    }

    pub async fn remove_member(&self, room: &str, person: &str) -> Result<Vec<Member>, Problem> {
        let path = format!("/api/rooms/{room}/members/{person}");
        let call = self.change(Method::DELETE, &path, |call| call);
        read(call.await?).await
    }

    pub async fn hand_over(&self, room: &str, person: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/owner");
        let body = json!({ "code": person });
        let call = self.change(Method::POST, &path, |call| call.json(&body));
        call.await.map(drop)
    }

    pub async fn leave_room(&self, room: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/leave");
        self.change(Method::POST, &path, |call| call).await.map(drop)
    }
}

/// Favorites first, then the ones I own, then the rest. Inside each, the order I came into them.
pub fn in_order(rooms: &[MyRoom]) -> Vec<&MyRoom> {
    let mut rooms: Vec<_> = rooms.iter().collect();
    rooms.sort_by_key(|room| match (room.favorite, room.role) {
        (true, _) => 0,
        (false, Role::Owner) => 1,
        (false, _) => 2,
    });
    rooms
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tests::api;

    fn room(name: &str, role: &str, favorite: bool) -> MyRoom {
        let data = serde_json::json!({ "code": name, "name": name, "picture": null, "role": role, "favorite": favorite });
        serde_json::from_value(data).unwrap()
    }

    #[test]
    fn favorites_come_first_then_mine_then_the_rest() {
        let rooms = [
            room("Estudos", "MEMBER", false),
            room("Sofá", "OWNER", false),
            room("Games night", "MODERATOR", true),
            room("Work", "SOMETHING NEW", false),
            room("Filmes", "OWNER", true),
        ];
        let names: Vec<_> = in_order(&rooms).iter().map(|room| room.name.as_str()).collect();
        assert_eq!(names, ["Games night", "Filmes", "Sofá", "Estudos", "Work"]);
    }

    #[test]
    fn each_role_is_shown_what_it_may_do() {
        use Action::{Invite, Leave, Settings};
        let may = |role: Role| [Invite, Settings, Leave].map(|action| role.may(action));
        assert_eq!(may(Role::Owner), [true, true, false]);
        assert_eq!(may(Role::Moderator), [true, false, true]);
        assert_eq!(may(Role::Member), [false, false, true]);
    }

    #[tokio::test]
    async fn each_call_says_what_the_api_expects() {
        const SOFA: &str = r#"{"code":"SOFA","name":"Sofa","picture":null,"role":"OWNER","favorite":false,"asking":true,
            "people":0,"live":false}"#;
        const PEOPLE: &str = r#"[{"code":"ANA","name":"Ana","picture":null,"role":"MODERATOR","since":"2026-12-01T10:00:00Z"}]"#;
        let (ok, done) = ("200 OK", "204 No Content");
        let (api, asked) = api(vec![
            ("201 Created", SOFA),
            (ok, SOFA),
            (ok, SOFA),
            (ok, SOFA),
            (ok, SOFA),
            (ok, PEOPLE),
            (ok, PEOPLE),
            (ok, PEOPLE),
            (ok, SOFA),
            (done, ""),
            (done, ""),
        ])
        .await;
        let crop = Crop {
            x: 1,
            y: 2,
            w: 70,
            h: 70,
        };
        assert_eq!(api.create_room("Sofa", true).await.unwrap().role, Role::Owner);
        let change = Change {
            description: Some("Races".into()),
            asking: Some(false),
            voice: Some(Voices::Everyone),
            ..Change::default()
        };
        api.change_room("SOFA", &change).await.unwrap();
        api.favorite("SOFA", true).await.unwrap();
        api.room_picture("SOFA", "photo".into(), FileKind::Png, crop)
            .await
            .unwrap();
        api.no_room_picture("SOFA").await.unwrap();
        assert_eq!(api.members("SOFA").await.unwrap()[0].role, Role::Moderator);
        api.give_role("SOFA", "ANA", Role::Moderator).await.unwrap();
        api.remove_member("SOFA", "ANA").await.unwrap();
        api.hand_over("SOFA", "ANA").await.unwrap();
        api.leave_room("SOFA").await.unwrap();
        api.delete_room("SOFA").await.unwrap();
        // They're compared in small letters.
        let asked = asked.await.unwrap();
        let expected = [
            ["post /api/rooms ", r#"{"asking":true,"name":"sofa"}"#],
            [
                "put /api/rooms/sofa ",
                r#"{"description":"races","asking":false,"voice":"everyone"}"#,
            ],
            ["put /api/rooms/sofa/favorite ", r#"{"on":true}"#],
            ["put /api/rooms/sofa/picture ", "multipart/form-data"],
            ["delete /api/rooms/sofa/picture ", ""],
            ["get /api/rooms/sofa/members ", ""],
            ["put /api/rooms/sofa/members/ana ", r#"{"role":"moderator"}"#],
            ["delete /api/rooms/sofa/members/ana ", ""],
            ["post /api/rooms/sofa/owner ", r#"{"code":"ana"}"#],
            ["post /api/rooms/sofa/leave ", ""],
            ["delete /api/rooms/sofa ", ""],
        ];
        assert_eq!(asked.len(), expected.len());
        for (asked, [call, body]) in asked.iter().zip(expected) {
            assert!(
                asked.starts_with(call) && asked.contains(body),
                "{call}{body} in {asked}"
            );
        }
    }

    #[test]
    fn two_letters_stand_for_a_room_without_a_picture() {
        for (name, letters) in [
            ("Sofá", "So"),
            ("élan", "Él"),
            ("🎮 games", "Ga"),
            ("X", "X"),
            ("1º de maio", "1º"),
            // With no letter, its first emoji, whole.
            ("🎮", "🎮"),
            (" 🇧🇷🎮", "🇧🇷"),
            ("", ""),
        ] {
            assert_eq!(room(name, "MEMBER", false).letters(), letters, "{name}");
        }
    }
}
