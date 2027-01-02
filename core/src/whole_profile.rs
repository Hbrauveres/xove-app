//! Saving my whole profile at once: what changed in it goes in one request, and all of it is saved or nothing is.
use crate::{
    api::{Api, PHOTO, Problem, answered, read},
    crop::Crop,
    networks::Account,
    profile::{FileKind, Kind, Look, MyOwn, Person, file_part},
};
use bytes::Bytes;
use jiff::Timestamp;
use reqwest::{
    Method, Response, StatusCode,
    multipart::{Form, Part},
};
use serde::Deserialize;
use serde_json::{Value, json};

/// What changed. What isn't here stays as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub name: Option<String>,
    /// An empty one takes it away.
    pub about: Option<String>,
    /// All of them, in their order.
    pub accounts: Option<Vec<Account>>,
    pub picture: Option<NewImage>,
    pub banner: Option<NewImage>,
    /// It counts after `banner`.
    pub look: Option<Look>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NewImage {
    File {
        bytes: Bytes,
        kind: FileKind,
        crop: Crop,
    },
    /// One I used before, or the one of now in another place.
    Used {
        code: String,
        crop: Crop,
    },
    Removed,
}

/// What a no is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Name,
    About,
    Accounts,
    Picture,
    Banner,
    BannerLook,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotSaved {
    pub problem: Problem,
    /// None when it's about all of it.
    pub field: Option<Field>,
    /// When a new name can be had again.
    pub again: Option<Timestamp>,
}

impl From<Problem> for NotSaved {
    fn from(problem: Problem) -> Self {
        Self {
            problem,
            field: None,
            again: None,
        }
    }
}

impl NewImage {
    fn said(&self) -> Value {
        match self {
            Self::File { crop, .. } => json!({ "crop": crop }),
            Self::Used { code, crop } => json!({ "original": code, "crop": crop }),
            Self::Removed => json!({ "remove": true }),
        }
    }

    /// Whether this is what was done, by the address there was and the one there is.
    fn is_done(&self, had: Option<&String>, has: Option<&String>) -> bool {
        match self {
            Self::Removed => has.is_none(),
            Self::File { .. } | Self::Used { .. } => has.is_some() && has != had,
        }
    }
}

impl Changes {
    fn said(&self) -> Value {
        let mut said = json!({});
        let images = [("picture", &self.picture), ("banner", &self.banner)];
        for (name, image) in images {
            if let Some(image) = image {
                said[name] = image.said();
            }
        }
        if let Some(name) = &self.name {
            said["name"] = json!(name);
        }
        if let Some(about) = &self.about {
            said["about"] = json!(about);
        }
        if let Some(accounts) = &self.accounts {
            said["accounts"] = json!(accounts);
        }
        if let Some(look) = &self.look {
            said["bannerLook"] = json!(look);
        }
        said
    }

    fn form(&self) -> Result<Form, Problem> {
        let said = Part::text(self.said().to_string()).mime_str("application/json");
        let mut form = Form::new().part("profile", said.map_err(|_| Problem::NotReached)?);
        for (name, image) in [("picture", &self.picture), ("banner", &self.banner)] {
            if let Some(NewImage::File { bytes, kind, .. }) = image {
                form = form.part(name, file_part(bytes.clone(), *kind)?);
            }
        }
        Ok(form)
    }

    /// Whether what the API has is this already.
    fn are_done(&self, had: &Person, has: &Person) -> bool {
        let (before, now) = (&had.profile, &has.profile);
        let image =
            |image: &Option<NewImage>, had, has| image.as_ref().is_none_or(|one| one.is_done(had, has));
        self.name.as_ref().is_none_or(|name| *name == now.name)
            && (self.about.as_ref()).is_none_or(|about| about == now.about.as_deref().unwrap_or_default())
            && self.accounts.as_ref().is_none_or(|all| *all == now.accounts)
            && image(&self.picture, before.picture.as_ref(), now.picture.as_ref())
            && image(
                &self.banner,
                before.banner.picture.as_ref(),
                now.banner.picture.as_ref(),
            )
            && self.look.as_ref().is_none_or(|look| {
                look.pixels.is_none_or(|on| on == now.banner.pixels)
                    && (look.colours.as_ref()).is_none_or(|all| Some(all) == now.banner.colours.as_ref())
            })
    }
}

impl Api {
    /// `had` is what my profile was. With no answer, what the API has now says whether it was done.
    pub async fn save_whole(&self, had: &Person, changes: &Changes) -> Result<MyOwn, NotSaved> {
        let form = changes.form()?;
        let fill = |call: reqwest::RequestBuilder| call.multipart(form).timeout(PHOTO);
        let answer = self.send(Method::PATCH, "/api/me/profile", fill).await?;
        if (answer.as_ref()).is_ok_and(|answer| answer.status() == StatusCode::METHOD_NOT_ALLOWED) {
            return self.save_in_parts(changes).await;
        }
        let saved = match refused(answer).await {
            Ok(answer) => read(answer).await.map_err(NotSaved::from),
            Err(no) => Err(no),
        };
        match saved {
            Err(no) if no.problem == Problem::NotReached => match self.my_own().await {
                Ok(mine) if changes.are_done(had, &mine.person) => Ok(mine),
                _ => Err(no),
            },
            saved => saved,
        }
    }

    /// For an API from before one save for everything. The name is the likeliest to be refused, so it goes first.
    async fn save_in_parts(&self, changes: &Changes) -> Result<MyOwn, NotSaved> {
        let about = |field: Field| {
            move |problem| NotSaved {
                problem,
                field: Some(field),
                again: None,
            }
        };
        if changes.name.is_some() || changes.about.is_some() || changes.accounts.is_some() {
            let has = self.my_own().await?.person.profile;
            let name = changes.name.as_ref().unwrap_or(&has.name);
            let line = (changes.about.as_deref()).or(has.about.as_deref());
            let accounts = changes.accounts.as_ref().unwrap_or(&has.accounts);
            let sent = self.save_profile(name, line.unwrap_or_default(), accounts).await;
            // It's only one of the three that can be refused for coming too often.
            sent.map_err(|problem| match problem {
                Problem::TooMany(_) => about(Field::Name)(problem),
                problem => problem.into(),
            })?;
        }
        for (kind, field, image) in [
            (Kind::Picture, Field::Picture, &changes.picture),
            (Kind::Banner, Field::Banner, &changes.banner),
        ] {
            let sent = match image {
                None => continue,
                Some(NewImage::File {
                    bytes,
                    kind: file,
                    crop,
                }) => self.send_image(kind, bytes.clone(), *file, *crop).await,
                Some(NewImage::Used { code, crop }) => self.cut_image(kind, code, *crop).await,
                Some(NewImage::Removed) => self.remove_image(kind).await,
            };
            sent.map_err(about(field))?;
        }
        if let Some(look) = &changes.look {
            let sent = self.save_banner_look(look).await;
            sent.map_err(about(Field::BannerLook))?;
        }
        Ok(self.my_own().await?)
    }
}

/// The answer when it's a yes; otherwise what was refused, and where.
async fn refused(answer: reqwest::Result<Response>) -> Result<Response, NotSaved> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Said {
        detail: Option<String>,
        #[serde(default, deserialize_with = "crate::room::if_known")]
        field: Option<Field>,
        #[serde(default, deserialize_with = "crate::room::if_known")]
        retry_at: Option<Timestamp>,
    }
    let answer = answer.map_err(|_| Problem::NotReached)?;
    let status = answer.status();
    if !status.is_client_error() || status == StatusCode::UNAUTHORIZED {
        return Ok(answered(Ok(answer)).await?);
    }
    let said = answer.json::<Said>().await;
    let (detail, field, again) = said.map_or((None, None, None), |said| {
        (said.detail, said.field, said.retry_at)
    });
    Err(NotSaved {
        problem: if status == StatusCode::TOO_MANY_REQUESTS {
            Problem::TooMany(None)
        } else {
            Problem::Refused(detail.unwrap_or_default())
        },
        field,
        again,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::tests::api, networks::Network, profile::Shows};

    const ANA: &str = r#"{"profile":{"code":"AAAAAAAA","name":"Ana Lu","previousNames":["Ana"],"about":"Films","accounts":[],
        "picture":"/api/people/AAAAAAAA/picture?v=3","banner":null,"joined":"2026-10-12","admin":true},
        "nameChangesLeft":2,"nextNameChangeAt":null}"#;
    const CROP: Crop = Crop {
        x: 5,
        y: 6,
        w: 70,
        h: 70,
    };

    fn ana() -> Person {
        let mut ana = Person::default();
        ana.profile.name = "Ana".into();
        ana.profile.picture = Some("/api/people/AAAAAAAA/picture?v=2".into());
        ana
    }

    fn with_a_photo() -> Changes {
        Changes {
            name: Some("Ana Lu".into()),
            picture: Some(NewImage::File {
                bytes: "photo".into(),
                kind: FileKind::Jpeg,
                crop: CROP,
            }),
            ..Changes::default()
        }
    }

    #[tokio::test]
    async fn only_what_changed_goes_and_in_one_request() {
        let (api, asked) = api(vec![("200 OK", ANA), ("200 OK", ANA)]).await;
        let mine = api.save_whole(&ana(), &with_a_photo()).await.unwrap();
        assert_eq!(mine.person.previous, ["Ana"]);
        assert!(mine.person.profile.admin);
        let rest = Changes {
            about: Some(String::new()),
            accounts: Some(vec![Account {
                network: Network::Steam,
                handle: "ana".into(),
                url: None,
            }]),
            picture: Some(NewImage::Removed),
            banner: Some(NewImage::Used {
                code: "P1".into(),
                crop: CROP,
            }),
            look: Some(Look {
                shows: Some(Shows::Image),
                colours: None,
                pixels: Some(true),
            }),
            ..Changes::default()
        };
        api.save_whole(&ana(), &rest).await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("patch /api/me/profile "), "{}", asked[0]);
        for part in [
            "name=\"profile\"\r\ncontent-type: application/json",
            r#"{"name":"ana lu","picture":{"crop":{"h":70,"w":70,"x":5,"y":6}}}"#,
            "name=\"picture\"; filename=\"picture.jpg\"\r\ncontent-type: image/jpeg",
        ] {
            assert!(asked[0].contains(part), "{part} in {}", asked[0]);
        }
        for part in [
            r#""about":"""#,
            r#""accounts":[{"handle":"ana","network":"steam","url":null}]"#,
            r#""picture":{"remove":true}"#,
            r#""banner":{"crop":{"h":70,"w":70,"x":5,"y":6},"original":"p1"}"#,
            r#""bannerlook":{"pixels":true,"shows":"image"}"#,
        ] {
            assert!(asked[1].contains(part), "{part} in {}", asked[1]);
        }
        assert!(!asked[1].contains("filename"));
    }

    #[tokio::test]
    async fn a_no_says_what_its_about_and_when_to_try_again() {
        let (api, _) = api(vec![
            (
                "429 Too Many Requests",
                r#"{"detail":"Too often.","field":"name","retryAt":"2027-01-02T21:40:00Z"}"#,
            ),
            (
                "400 Bad Request",
                r#"{"detail":"Outside the photo.","field":"picture"}"#,
            ),
            ("413 Content Too Large", ""),
            ("401 Unauthorized", ""),
        ])
        .await;
        let change = Changes::default();
        let mut said = Vec::new();
        for _ in 0..4 {
            let no = api.save_whole(&ana(), &change).await.unwrap_err();
            said.push((no.field, no.again.map(|at| at.to_string()), no.problem));
        }
        assert_eq!(
            said,
            [
                (
                    Some(Field::Name),
                    Some("2027-01-02T21:40:00Z".into()),
                    Problem::TooMany(None)
                ),
                (
                    Some(Field::Picture),
                    None,
                    Problem::Refused("Outside the photo.".into())
                ),
                (None, None, Problem::Refused(String::new())),
                (None, None, Problem::SignedOut),
            ]
        );
    }

    #[tokio::test]
    async fn with_no_answer_it_looks_whether_it_was_saved() {
        let lost = ("502 Bad Gateway", "");
        let (api, _) = api(vec![lost, ("200 OK", ANA), lost, ("200 OK", ANA)]).await;
        assert!(api.save_whole(&ana(), &with_a_photo()).await.is_ok());
        // The name is there, and its picture is still the one from before.
        let mut had = ana();
        had.profile.picture = Some("/api/people/AAAAAAAA/picture?v=3".into());
        let no = api.save_whole(&had, &with_a_photo()).await.unwrap_err();
        assert_eq!(no, Problem::NotReached.into());
    }

    #[tokio::test]
    async fn an_older_api_gets_it_in_parts() {
        let (api, asked) = api(vec![
            ("405 Method Not Allowed", ""),
            ("200 OK", ANA),
            ("200 OK", ANA),
            ("200 OK", ANA),
            ("200 OK", ANA),
        ])
        .await;
        api.save_whole(&ana(), &with_a_photo()).await.unwrap();
        let asked = asked.await.unwrap();
        let first = |line: &String| line.split(" http/").next().unwrap().to_owned();
        assert_eq!(
            asked.iter().map(first).collect::<Vec<_>>(),
            [
                "patch /api/me/profile",
                "get /api/me/profile",
                "put /api/me/profile",
                "put /api/me/picture",
                "get /api/me/profile",
            ]
        );
        // What didn't change goes as it was.
        assert!(asked[2].contains(r#""about":"films""#), "{}", asked[2]);
    }
}
