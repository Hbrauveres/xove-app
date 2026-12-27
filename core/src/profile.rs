//! The calls of the first login: asking to join, and my own profile.
use crate::{
    api::{Api, PATIENCE, Problem, answered, read},
    crop::Crop,
    live::Server,
    networks::Account,
};
use bytes::Bytes;
use reqwest::{
    Method,
    multipart::{Form, Part},
};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

/// The largest file the API takes.
pub const LARGEST_FILE: u64 = 5 * 1024 * 1024;

/// A photo goes up as fast as the person's connection sends it.
const PHOTO: Duration = Duration::from_secs(90);

/// What a person says of themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Profile {
    pub name: String,
    pub about: Option<String>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    /// The address of their picture.
    pub picture: Option<String>,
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
    /// Asks an admin to let me in. The message may be empty.
    pub async fn ask_to_join(&self, message: &str) -> Result<(), Problem> {
        let body = json!({ "message": message.trim() });
        let call = self.change(Method::POST, "/api/access-requests", |call| call.json(&body));
        call.await.map(drop)
    }

    pub async fn profile(&self) -> Result<Profile, Problem> {
        let call = self.request(Method::GET, "/api/me/profile")?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await.map(profile)
    }

    /// Saves my name, my About and my accounts. Another name than the one it has counts as a rename.
    pub async fn save_profile(&self, name: &str, about: &str, accounts: &[Account]) -> Result<(), Problem> {
        let body = json!({ "name": name, "about": about, "accounts": accounts });
        let call = self.change(Method::PUT, "/api/me/profile", |call| call.json(&body));
        call.await.map(drop)
    }

    /// Ends the first step: saves the rest first, because the name closes it. `was` is the name I have, and `saved` the
    /// rest the API already has: that isn't sent again. Gives the name I have now.
    pub async fn finish_set_up(
        &self,
        was: &str,
        name: &str,
        rest: &Rest,
        saved: &mut Rest,
    ) -> Result<String, NotTaken> {
        if rest != saved {
            // With the name as it was, so it isn't a rename.
            let sent = self.save_profile(was, &rest.about, &rest.accounts).await;
            sent.map_err(NotTaken::Rest)?;
            *saved = rest.clone();
        }
        let refused = match self.set_up(name).await {
            Ok(()) => return Ok(name.into()),
            Err(problem) => problem,
        };
        // It may have been done somewhere else, or here and the answer got lost.
        match self.me().await {
            Ok(me) if !me.set_up => Ok(me.name),
            _ => Err(NotTaken::Name(refused)),
        }
    }

    /// My first name in Xovê. It's free, and it ends the step: it never comes back.
    pub async fn set_up(&self, name: &str) -> Result<(), Problem> {
        let body = json!({ "name": name });
        let call = self.change(Method::POST, "/api/me/set-up", |call| call.json(&body));
        call.await.map(drop)
    }

    /// The last pictures I used, the newest first.
    pub async fn recent_pictures(&self) -> Result<Vec<Recent>, Problem> {
        let call = self
            .request(Method::GET, "/api/me/picture/recent")?
            .timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    /// The whole photo goes up, and the API cuts it.
    pub async fn send_picture(&self, file: Bytes, kind: FileKind, crop: Crop) -> Result<Profile, Problem> {
        let (name, mime) = match kind {
            FileKind::Png => ("picture.png", "image/png"),
            FileKind::Jpeg => ("picture.jpg", "image/jpeg"),
        };
        // Never the file's own name: it can say more than the person means to.
        let part = Part::stream(file).file_name(name).mime_str(mime);
        let part = part.map_err(|_| Problem::NotReached)?;
        let sides = [("x", crop.x), ("y", crop.y), ("w", crop.w), ("h", crop.h)];
        let form = sides
            .into_iter()
            .fold(Form::new().part("file", part), |form, (name, side)| {
                form.text(name, side.to_string())
            });
        let call = self.change(Method::PUT, "/api/me/picture", |call| {
            call.multipart(form).timeout(PHOTO)
        });
        read(call.await?).await.map(profile)
    }

    /// Cuts my picture from one I sent before.
    pub async fn cut_picture(&self, code: &str, crop: Crop) -> Result<Profile, Problem> {
        let body = json!({ "original": code, "x": crop.x, "y": crop.y, "w": crop.w, "h": crop.h });
        let call = self.change(Method::PUT, "/api/me/picture/crop", |call| call.json(&body));
        read(call.await?).await.map(profile)
    }

    pub async fn remove_picture(&self) -> Result<Profile, Problem> {
        let call = self.change(Method::DELETE, "/api/me/picture", |call| call);
        read(call.await?).await.map(profile)
    }
}

fn profile(mine: Mine) -> Profile {
    mine.profile
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::tests::api, networks::Network};

    const MINE: &str = r#"{"profile":{"code":"AAAAAAAA","name":"Ana","previousNames":[],"about":null,
        "accounts":[{"network":"GITHUB","handle":"ana","url":null}],"picture":"/api/people/AAAAAAAA/picture?v=2"},
        "nameChangesLeft":3,"nextNameChangeAt":null}"#;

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
        ])
        .await;
        let crop = Crop {
            x: 5,
            y: 6,
            w: 70,
            h: 70,
        };
        api.ask_to_join("  hi there ").await.unwrap();
        let mine = api.profile().await.unwrap();
        assert_eq!((mine.about, mine.accounts[0].network), (None, Network::GitHub));
        api.save_profile("ana", "hey", &mine.accounts).await.unwrap();
        api.set_up("ana lu").await.unwrap();
        let recent = api.recent_pictures().await.unwrap();
        assert_eq!((recent[0].in_use, recent[0].crop.w), (true, 300));
        let sent = api
            .send_picture("photo".into(), FileKind::Jpeg, crop)
            .await
            .unwrap();
        assert_eq!(sent.picture.as_deref(), Some("/api/people/AAAAAAAA/picture?v=2"));
        api.cut_picture("P1", crop).await.unwrap();
        api.remove_picture().await.unwrap();

        let asked = asked.await.unwrap();
        for (asked, parts) in asked.iter().zip([
            &["post /api/access-requests ", r#"{"message":"hi there"}"#][..],
            &["get /api/me/profile "],
            &[
                "put /api/me/profile ",
                r#""about":"hey""#,
                r#"{"handle":"ana","network":"github","url":null}"#,
            ],
            &["post /api/me/set-up ", r#"{"name":"ana lu"}"#],
            &["get /api/me/picture/recent "],
            &["put /api/me/picture ", "multipart/form-data"],
            &["put /api/me/picture/crop ", r#""original":"p1""#, r#""w":70"#],
            &["delete /api/me/picture "],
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
        let mut saved = Rest::default();
        let no = |words: &str| Problem::Refused(words.into());
        let first = api.finish_set_up("ana", "ana l", &rest, &mut saved).await;
        assert_eq!(
            (first, saved.about.as_str()),
            (Err(NotTaken::Rest(no("No."))), "")
        );
        let second = api.finish_set_up("ana", "ana l", &rest, &mut saved).await;
        assert_eq!(second, Err(NotTaken::Name(no("Not that name."))));
        // Set up somewhere else meanwhile: it goes on, with the name from there.
        let third = api.finish_set_up("ana", "ana l", &rest, &mut saved).await;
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
            api.send_picture("text".into(), FileKind::Png, crop).await,
            Err(no("Only PNG and JPEG images work."))
        );
        assert_eq!(api.set_up("ana").await, Err(no("Already set up")));
    }
}
