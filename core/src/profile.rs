//! What people say of themselves, mine and the others', and the calls of the first login. Saving all of mine at once is in
//! `whole_profile.rs`.
use crate::{
    api::{Api, PATIENCE, PHOTO, Problem, answered, found, read},
    crop::{Crop, Shape},
    live::Server,
    networks::Account,
    now::{Banner, Colours},
    room::{Code, if_known, known},
    rooms::Role,
};
use bytes::Bytes;
use jiff::{Timestamp, civil::Date};
use reqwest::{
    Method, Response,
    multipart::{Form, Part},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The largest file the API takes.
pub const LARGEST_FILE: u64 = 5 * 1024 * 1024;

/// What a person says of themselves.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Profile {
    /// Only my own answers have it, after a change.
    #[serde(flatten)]
    pub banner: Banner,
    pub name: String,
    pub about: Option<String>,
    #[serde(default, deserialize_with = "known")]
    pub accounts: Vec<Account>,
    /// The address of their picture.
    pub picture: Option<String>,
    /// The day their account was made.
    #[serde(default, deserialize_with = "if_known")]
    pub joined: Option<Date>,
    /// One of Xovê's admins. An older API doesn't say it.
    #[serde(default)]
    pub admin: bool,
    /// They joined in Xovê's first month. An older API doesn't say it.
    #[serde(default)]
    pub founder: bool,
}

impl Profile {
    /// "12 October 2026".
    pub fn joined_on(&self) -> Option<String> {
        self.joined.map(written)
    }
}

/// A day as it's read: "12 October 2026".
pub(crate) fn written(day: Date) -> String {
    const MONTHS: [&str; 12] = [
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
    let month = MONTHS[usize::from(day.month().unsigned_abs()) - 1];
    format!("{} {month} {}", day.day(), day.year())
}

/// Someone's profile, as the other members see it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Person {
    #[serde(flatten)]
    pub profile: Profile,
    /// The names they had, the newest first. Not the ones they hid.
    #[serde(default, rename = "previousNames")]
    pub previous: Vec<String>,
}

/// My own, with how many new names I can still have for now.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MyOwn {
    #[serde(rename = "profile")]
    pub person: Person,
    #[serde(default, rename = "nextNameChangeAt", deserialize_with = "if_known")]
    pub next_name: Option<Timestamp>,
}

/// A room we're both in, and what they are in it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharedRoom {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    #[serde(default)]
    pub role: Role,
}

/// A picture they used before, or use now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub code: String,
    pub width: u32,
    pub height: u32,
    pub crop: Crop,
    /// The picture of now is cut from it.
    pub in_use: bool,
    /// The addresses of the whole photo, and of what was cut from it.
    pub original: String,
    pub cut: String,
}

/// The two kinds of file the API takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Png,
    Jpeg,
}

/// Everything a person says of themselves but their name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rest {
    pub about: String,
    pub accounts: Vec<Account>,
}

/// How far the first step got, so nothing is sent twice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoFar {
    /// What the API already has.
    pub saved: Rest,
    /// The name was sent and no answer came: it may be done.
    pub unsure: bool,
}

/// The two images of a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Banner,
}

impl Kind {
    pub fn shape(self) -> Shape {
        match self {
            Self::Picture => Shape::Square,
            Self::Banner => Shape::Banner,
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Picture => "/api/me/picture",
            Self::Banner => "/api/me/banner",
        }
    }
}

/// What my banner shows: the picture that's kept, or the colours.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Look {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shows: Option<Shows>,
    /// Without them, the ones that are kept stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colours: Option<Colours>,
    /// Sent alone, nothing else changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixels: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shows {
    Image,
    Colours,
}

/// What wasn't taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    Name(Problem),
    Rest(Problem),
}

#[derive(Deserialize)]
struct Mine {
    profile: Profile,
}

impl Api {
    /// Asks an admin to let me in. The message may be empty, and so may the invite: with one, I'm in its room too.
    pub async fn ask_to_join(&self, message: &str, invite: &str) -> Result<(), Problem> {
        let mut body = json!({ "message": message.trim() });
        if !invite.is_empty() {
            body["invite"] = invite.into();
        }
        let call = self.change(Method::POST, "/api/access-requests", |call| call.json(&body));
        call.await.map(drop)
    }

    pub async fn profile(&self) -> Result<Profile, Problem> {
        let call = self.request(Method::GET, "/api/me/profile")?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await.map(profile)
    }

    /// What someone says of themselves.
    pub async fn person(&self, code: &str) -> Result<Person, Problem> {
        let path = format!("/api/people/{code}");
        let call = self.request(Method::GET, &path)?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    /// The same, or None when nobody has this code any more.
    pub async fn find_person(&self, code: &str) -> Result<Option<Person>, Problem> {
        let call = self.request(Method::GET, &format!("/api/people/{code}"))?;
        match found(call.timeout(PATIENCE).send().await).await? {
            Some(answer) => read(answer).await.map(Some),
            None => Ok(None),
        }
    }

    /// Mine, with the names I had.
    pub async fn my_own(&self) -> Result<MyOwn, Problem> {
        let call = self.request(Method::GET, "/api/me/profile")?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    /// The rooms we're both in. None from an API that doesn't know this yet, or for a code nobody has.
    pub async fn shared_rooms(&self, code: &str) -> Result<Option<Vec<SharedRoom>>, Problem> {
        let call = self.request(Method::GET, &format!("/api/people/{code}/rooms"))?;
        match found(call.timeout(PATIENCE).send().await).await? {
            Some(answer) => read(answer).await.map(Some),
            None => Ok(None),
        }
    }

    /// Takes one of my previous names away, for good.
    pub async fn hide_name(&self, name: &str) -> Result<MyOwn, Problem> {
        let body = json!({ "name": name });
        let path = "/api/me/previous-names/hide";
        let call = self.change(Method::POST, path, |call| call.json(&body));
        read(call.await?).await
    }

    /// Saves my name, my About and my accounts. Another name than the one it has counts as a rename.
    pub async fn save_profile(&self, name: &str, about: &str, accounts: &[Account]) -> Result<(), Problem> {
        let body = json!({ "name": name, "about": about, "accounts": accounts });
        let call = self.change(Method::PUT, "/api/me/profile", |call| call.json(&body));
        call.await.map(drop)
    }

    /// Ends the first step: saves the rest first, because the name closes it. `was` is the name I have. Gives the one I
    /// have now.
    pub async fn finish_set_up(
        &self,
        was: &str,
        name: &str,
        rest: &Rest,
        so_far: &mut SoFar,
    ) -> Result<String, NotTaken> {
        let mut done = None;
        if so_far.unsure {
            // The rest goes with the name I have: with an old one, it would be a rename.
            let me = self.me().await.map_err(NotTaken::Name)?;
            done = (!me.set_up).then_some(me.name);
            so_far.unsure = false;
        }
        if *rest != so_far.saved {
            let was = done.as_deref().unwrap_or(was);
            let sent = self.save_profile(was, &rest.about, &rest.accounts).await;
            sent.map_err(NotTaken::Rest)?;
            so_far.saved = rest.clone();
        }
        if let Some(name) = done {
            return Ok(name);
        }
        let refused = match self.set_up(name).await {
            Ok(()) => return Ok(name.into()),
            Err(problem) => problem,
        };
        // It may have been done somewhere else, or here and the answer got lost.
        match self.me().await {
            Ok(me) if !me.set_up => Ok(me.name),
            Ok(_) => Err(NotTaken::Name(refused)),
            Err(_) => {
                so_far.unsure = refused == Problem::NotReached;
                Err(NotTaken::Name(refused))
            }
        }
    }

    /// My first name in Xovê. It's free, and it ends the step: it never comes back.
    pub async fn set_up(&self, name: &str) -> Result<(), Problem> {
        let body = json!({ "name": name });
        let call = self.change(Method::POST, "/api/me/set-up", |call| call.json(&body));
        call.await.map(drop)
    }

    /// The last ones I used, the newest first.
    pub async fn recent(&self, of: Kind) -> Result<Vec<Recent>, Problem> {
        let path = format!("{}/recent", of.path());
        let call = self.request(Method::GET, &path)?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    /// The whole photo goes up, and the API cuts it. A new banner shows at once.
    pub async fn send_image(
        &self,
        of: Kind,
        file: Bytes,
        kind: FileKind,
        crop: Crop,
    ) -> Result<Profile, Problem> {
        let answer = self.send_photo(of.path(), file, kind, crop).await?;
        read(answer).await.map(profile)
    }

    /// A photo and the part to cut from it.
    pub(crate) async fn send_photo(
        &self,
        path: &str,
        file: Bytes,
        kind: FileKind,
        crop: Crop,
    ) -> Result<Response, Problem> {
        let part = file_part(file, kind)?;
        let sides = [("x", crop.x), ("y", crop.y), ("w", crop.w), ("h", crop.h)];
        let form = sides
            .into_iter()
            .fold(Form::new().part("file", part), |form, (name, side)| {
                form.text(name, side.to_string())
            });
        self.change(Method::PUT, path, |call| call.multipart(form).timeout(PHOTO))
            .await
    }

    /// Cuts it from one I sent before.
    pub async fn cut_image(&self, of: Kind, code: &str, crop: Crop) -> Result<Profile, Problem> {
        let body = json!({ "original": code, "x": crop.x, "y": crop.y, "w": crop.w, "h": crop.h });
        let path = format!("{}/crop", of.path());
        let call = self.change(Method::PUT, &path, |call| call.json(&body));
        read(call.await?).await.map(profile)
    }

    pub async fn remove_image(&self, of: Kind) -> Result<Profile, Problem> {
        let call = self.change(Method::DELETE, of.path(), |call| call);
        read(call.await?).await.map(profile)
    }

    pub async fn save_banner_look(&self, look: &Look) -> Result<Profile, Problem> {
        let call = self.change(Method::PUT, "/api/me/banner-look", |call| call.json(look));
        read(call.await?).await.map(profile)
    }
}

pub(crate) fn file_part(file: Bytes, kind: FileKind) -> Result<Part, Problem> {
    let (name, mime) = match kind {
        FileKind::Png => ("picture.png", "image/png"),
        FileKind::Jpeg => ("picture.jpg", "image/jpeg"),
    };
    // Never the file's own name: it can say more than the person means to.
    let part = Part::stream(file).file_name(name).mime_str(mime);
    part.map_err(|_| Problem::NotReached)
}

fn profile(mine: Mine) -> Profile {
    mine.profile
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::tests::api,
        networks::Network,
        now::{ColoursKind, Dot},
    };

    const MINE: &str = r#"{"profile":{"code":"AAAAAAAA","name":"Ana","previousNames":[],"about":null,
        "accounts":[{"network":"GITHUB","handle":"ana","url":null}],"picture":"/api/people/AAAAAAAA/picture?v=2"},
        "nameChangesLeft":3,"nextNameChangeAt":null}"#;

    #[tokio::test]
    async fn an_account_on_a_newer_network_is_left_out_of_the_profile() {
        let mine = r#"{"profile":{"name":"Ana","about":null,"picture":null,"accounts":[
            {"network":"ORKUT","handle":"ana","url":null},{"network":"GITHUB","handle":"ana","url":null}]}}"#;
        let (api, _) = api(vec![("200 OK", mine)]).await;
        let accounts = api.profile().await.unwrap().accounts;
        assert_eq!(
            accounts.iter().map(|one| one.network).collect::<Vec<_>>(),
            [Network::GitHub]
        );
    }

    #[tokio::test]
    async fn someone_elses_profile_is_read_whole_with_the_names_they_had() {
        let leo = r##"{"code":"LE0X9T4M","name":"Leo","previousNames":["Captain Leo","leo_77"],"about":"Racing.",
            "accounts":[{"network":"ORKUT","handle":"leo","url":null},{"network":"STEAM","handle":"leo","url":"https://steam.example.test/leo"}],
            "picture":null,"banner":null,"bannerColours":{"type":"spots","colours":[{"colour":"#102030","x":1,"y":2,"strength":30}]},
            "bannerShows":"colours","bannerPixels":true,"joined":"2026-09-01"}"##;
        let (api, asked) = api(vec![("200 OK", leo), ("404 Not Found", "")]).await;
        let person = api.person("LE0X9T4M").await.unwrap();
        assert_eq!(person.previous, ["Captain Leo", "leo_77"]);
        assert_eq!(
            (person.profile.name.as_str(), person.profile.accounts.len()),
            ("Leo", 1)
        );
        assert!(person.profile.banner.pixels && person.profile.banner.colours.is_some());
        assert!(api.person("GONE").await.is_err());
        assert!(asked.await.unwrap()[0].starts_with("get /api/people/le0x9t4m "));
    }

    #[tokio::test]
    async fn a_page_reads_the_day_they_joined_and_the_rooms_we_share() {
        let rooms = r#"[{"code":"SOFA","name":"Sofá","picture":null,"role":"OWNER"},{"code":"GAMES","name":"Games",
            "picture":"/api/rooms/GAMES/picture?v=2","role":"SOMETHING NEW"}]"#;
        let (api, asked) = api(vec![
            (
                "200 OK",
                r#"{"name":"Leo","about":null,"picture":null,"joined":"2026-10-02","admin":true,"founder":true}"#,
            ),
            (
                "200 OK",
                r#"{"name":"Leo","about":null,"picture":null,"joined":"soon"}"#,
            ),
            ("404 Not Found", ""),
            ("200 OK", rooms),
            ("404 Not Found", ""),
            ("200 OK", MINE),
        ])
        .await;
        let leo = api.find_person("LEO").await.unwrap().unwrap().profile;
        assert_eq!(
            (leo.joined_on().as_deref(), leo.admin, leo.founder),
            (Some("2 October 2026"), true, true)
        );
        let leo = api.find_person("LEO").await.unwrap().unwrap().profile;
        assert_eq!((leo.joined_on(), leo.admin, leo.founder), (None, false, false));
        assert_eq!(api.find_person("LEO").await, Ok(None));
        let shared = api.shared_rooms("LEO").await.unwrap().unwrap();
        assert_eq!(
            shared.iter().map(|room| room.role).collect::<Vec<_>>(),
            [Role::Owner, Role::Member]
        );
        assert_eq!(api.shared_rooms("LEO").await, Ok(None));
        api.hide_name("Ana B").await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[3].starts_with("get /api/people/leo/rooms "));
        assert!(
            asked[5].starts_with("post /api/me/previous-names/hide ")
                && asked[5].contains(r#"{"name":"ana b"}"#)
        );
    }

    #[tokio::test]
    async fn each_call_says_what_the_api_expects() {
        let recent = r#"[{"code":"P1","width":800,"height":600,"crop":{"x":1,"y":2,"w":300,"h":300},"inUse":true,
            "original":"/api/me/picture/originals/P1","cut":"/api/me/picture/originals/P1/cut?v=1"}]"#;
        let (api, asked) = api(vec![
            ("201 Created", ""),
            ("200 OK", MINE),
            ("200 OK", MINE),
            ("204 No Content", ""),
            ("200 OK", recent),
            ("200 OK", MINE),
            ("200 OK", MINE),
            ("200 OK", MINE),
            ("200 OK", MINE),
        ])
        .await;
        let crop = Crop {
            x: 5,
            y: 6,
            w: 70,
            h: 70,
        };
        api.ask_to_join("  hi there ", "K7Q2PX9M").await.unwrap();
        let mine = api.profile().await.unwrap();
        assert_eq!((mine.about, mine.accounts[0].network), (None, Network::GitHub));
        api.save_profile("ana", "hey", &mine.accounts).await.unwrap();
        api.set_up("ana lu").await.unwrap();
        let recent = api.recent(Kind::Picture).await.unwrap();
        assert_eq!((recent[0].in_use, recent[0].crop.w), (true, 300));
        let sent = api
            .send_image(Kind::Picture, "photo".into(), FileKind::Jpeg, crop)
            .await
            .unwrap();
        assert_eq!(sent.picture.as_deref(), Some("/api/people/AAAAAAAA/picture?v=2"));
        api.cut_image(Kind::Banner, "P1", crop).await.unwrap();
        api.remove_image(Kind::Banner).await.unwrap();
        let look = Look {
            shows: Some(Shows::Image),
            colours: Some(Colours {
                kind: ColoursKind::Spots,
                colours: vec![Dot {
                    colour: "#102030".into(),
                    x: 10.5,
                    y: 20.0,
                    strength: 30.0,
                }],
            }),
            pixels: Some(true),
        };
        api.save_banner_look(&look).await.unwrap();

        let asked = asked.await.unwrap();
        for (asked, parts) in asked.iter().zip([
            &["post /api/access-requests ", r#"{"invite":"k7q2px9m","message":"hi there"}"#][..],
            &["get /api/me/profile "],
            &[
                "put /api/me/profile ",
                r#""about":"hey""#,
                r#"{"handle":"ana","network":"github","url":null}"#,
            ],
            &["post /api/me/set-up ", r#"{"name":"ana lu"}"#],
            &["get /api/me/picture/recent "],
            &["put /api/me/picture ", "multipart/form-data"],
            &["put /api/me/banner/crop ", r#""original":"p1""#, r#""w":70"#],
            &["delete /api/me/banner "],
            &[
                "put /api/me/banner-look ",
                r##"{"shows":"image","colours":{"type":"spots","colours":[{"colour":"#102030","x":10.5,"y":20.0,"strength":30}]},"pixels":true}"##,
            ],
        ]) {
            for part in parts {
                assert!(asked.contains(part), "{part} in {asked}");
            }
        }
    }

    #[tokio::test]
    async fn the_name_is_last_and_whats_saved_isnt_sent_again() {
        let me = |set_up| {
            format!(
                r#"{{"code":"AAAAAAAA","name":"Ana Lu","picture":null,"status":"MEMBER","setUp":{set_up}}}"#
            )
        };
        let (still, done) = (me(true), me(false));
        let (api, asked) = api(vec![
            ("422 Unprocessable Entity", r#"{"detail":"No."}"#),
            ("200 OK", MINE),
            ("422 Unprocessable Entity", r#"{"detail":"Not that name."}"#),
            ("200 OK", still.leak()),
            ("409 Conflict", ""),
            ("200 OK", done.leak()),
        ])
        .await;
        let rest = Rest {
            about: "hey".into(),
            accounts: Vec::new(),
        };
        let mut so_far = SoFar::default();
        let no = |words: &str| Problem::Refused(words.into());
        let first = api.finish_set_up("ana", "ana l", &rest, &mut so_far).await;
        assert_eq!(
            (first, so_far.saved.about.as_str()),
            (Err(NotTaken::Rest(no("No."))), "")
        );
        let second = api.finish_set_up("ana", "ana l", &rest, &mut so_far).await;
        assert_eq!(second, Err(NotTaken::Name(no("Not that name."))));
        // Set up somewhere else meanwhile: it goes on, with the name from there.
        let third = api.finish_set_up("ana", "ana l", &rest, &mut so_far).await;
        assert_eq!(third.as_deref(), Ok("Ana Lu"));
        let asked: Vec<_> = asked.await.unwrap();
        let paths: Vec<_> = asked
            .iter()
            .map(|asked| asked.split(' ').take(2).collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(
            paths,
            [
                "put /api/me/profile",
                "put /api/me/profile",
                "post /api/me/set-up",
                "get /api/me",
                "post /api/me/set-up",
                "get /api/me"
            ]
        );
        assert!(asked[1].contains(r#""name":"ana""#) && asked[2].contains(r#""name":"ana l""#));
    }

    #[tokio::test]
    async fn a_name_that_may_have_been_taken_is_asked_about_before_anything_else_is_sent() {
        let done = r#"{"code":"AAAAAAAA","name":"Ana Lu","picture":null,"status":"MEMBER","setUp":false}"#;
        let lost = ("502 Bad Gateway", "");
        let (api, asked) = api(vec![lost, lost, ("200 OK", done), ("200 OK", MINE)]).await;
        let mut so_far = SoFar::default();
        let nothing = Rest::default();
        let first = api.finish_set_up("ana", "ana lu", &nothing, &mut so_far).await;
        assert!(matches!(first, Err(NotTaken::Name(_))) && so_far.unsure);
        let rest = Rest {
            about: "hey".into(),
            accounts: Vec::new(),
        };
        let second = api.finish_set_up("ana", "ana lu", &rest, &mut so_far).await;
        assert_eq!(second.as_deref(), Ok("Ana Lu"));
        let asked = asked.await.unwrap();
        assert!(asked[2].starts_with("get /api/me "));
        assert!(asked[3].contains(r#""name":"ana lu""#), "never the old one");
        assert_eq!(so_far.saved, rest);
    }

    #[tokio::test]
    async fn a_no_comes_with_the_apis_words() {
        let (api, _asked) = api(vec![
            (
                "415 Unsupported Media Type",
                r#"{"detail":"Only PNG and JPEG images work."}"#,
            ),
            ("409 Conflict", r#"{"detail":"Already set up"}"#),
        ])
        .await;
        let crop = Crop {
            x: 0,
            y: 0,
            w: 64,
            h: 64,
        };
        let no = |words: &str| Problem::Refused(words.into());
        assert_eq!(
            api.send_image(Kind::Banner, "text".into(), FileKind::Png, crop)
                .await,
            Err(no("Only PNG and JPEG images work."))
        );
        assert_eq!(api.set_up("ana").await, Err(no("Already set up")));
    }
}
