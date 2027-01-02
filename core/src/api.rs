//! Calls to the API.
use crate::{
    addresses::{Addresses, is_this_pc},
    chat::{self, Receipt, Words},
    cookies::Cookies,
    live::{Done, Mark, Server},
    moderation::BannedFrom,
    now::{Me, Seat},
    room::Code,
    sign_in::Door,
    view::{Playing, Which},
};
use bytes::Bytes;
use futures_util::{StreamExt, future::join_all};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, redirect};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{pin::Pin, sync::Arc, time::Duration};
use tokio::time::timeout;
use url::Url;

/// How long a call may take before the API counts as not reached.
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);

/// Signing out waits less: the app is signed out whatever the answer.
const GOODBYE: Duration = Duration::from_secs(3);
/// Of it, how long being out of my rooms has before the session ends anyway.
const OUT_FIRST: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 1000 });

/// The API takes photos of up to 5 MB, and gives smaller cuts of them.
const LARGEST_PICTURE: usize = 8 * 1024 * 1024;

/// It keeps a whole photo written again, which can be larger than the one it got.
const LARGEST_ORIGINAL: usize = 64 * 1024 * 1024;

/// A whole photo goes as fast as the person's connection takes it.
pub(crate) const PHOTO: Duration = Duration::from_secs(90);

/// Goes with each call into a room or out of it.
const MOVE: &str = "X-Xove-Move";

/// A no that brings no words of its own.
const NOT_SAID: &str = "Xovê couldn't do this. Try again.";

/// Why a call failed. It never carries an address, a session or a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No session, or it ended.
    SignedOut,
    /// Too often, or too many Xovês open for this person. How long to wait, when the API says it.
    TooMany(Option<Duration>),
    /// The API said no; its words, safe to show.
    Refused(String),
    /// I'm banned from the room this was about. Not printable either.
    Banned(Box<BannedFrom>),
    /// No answer, or one that isn't the API's.
    NotReached,
}

/// The API's events as they come, before they're read.
pub type Incoming = Pin<Box<dyn futures_util::Stream<Item = Result<Bytes, Problem>> + Send>>;

/// Where to join the video room, and the token that lets me in. Not printable, because of the token.
#[derive(Deserialize)]
pub struct VideoPass {
    pub url: String,
    pub token: String,
}

#[derive(Clone)]
pub struct Api {
    client: Client,
    /// Keeps no cookies: what it's answered never changes who is signed in.
    apart: Client,
    cookies: Arc<Cookies>,
    address: Url,
    /// How many seconds this PC's clock is ahead of UTC now.
    ahead: Option<fn() -> i64>,
}

impl Api {
    pub fn new(addresses: &Addresses) -> Result<Self, reqwest::Error> {
        let cookies = Arc::new(Cookies::default());
        let client = || {
            let client = Client::builder()
                .user_agent(concat!("xove-app/", env!("CARGO_PKG_VERSION")))
                // The API never sends a call elsewhere; whoever does isn't the API.
                .redirect(redirect::Policy::none());
            if is_this_pc(&addresses.api) {
                // A proxy would carry the session, unencrypted, off this PC.
                client.no_proxy()
            } else {
                client
            }
        };
        Ok(Self {
            client: client().cookie_provider(cookies.clone()).build()?,
            apart: client().build()?,
            cookies,
            address: addresses.api.clone(),
            ahead: None,
        })
    }

    /// From now on, going into a room says what time it is where I am: `ahead` is asked each time, as summer time
    /// begins and ends.
    pub fn knows_the_time(self, ahead: fn() -> i64) -> Self {
        let ahead = Some(ahead);
        Self { ahead, ..self }
    }

    /// In minutes. One that no place has would be a no to going in.
    fn utc_offset(&self) -> Option<i64> {
        let minutes = self.ahead?() / 60;
        (-12 * 60..=14 * 60).contains(&minutes).then_some(minutes)
    }

    /// Signs in with a session copied from a browser. Only for an API on this same PC.
    pub fn use_test_session(&self, session: &str) -> Result<(), String> {
        if !is_this_pc(&self.address) {
            return Err("XOVE_SESSION only works with an API on this PC".into());
        }
        if !self.use_session(session) {
            return Err("XOVE_SESSION must be the cookie's value alone".into());
        }
        Ok(())
    }

    /// Goes on with a session this app had before. False when it can't be one.
    pub fn use_session(&self, session: &str) -> bool {
        let clean = |c: char| c.is_ascii_graphic() && !matches!(c, '"' | ',' | ';' | '\\');
        let good = !session.is_empty() && session.chars().all(clean);
        if good {
            self.cookies.put_session(session, &self.address);
        }
        good
    }

    /// A person's picture or banner, from the address the API gave for it.
    pub async fn picture(&self, path: &str) -> Result<Bytes, Problem> {
        self.file(path, LARGEST_PICTURE, PATIENCE).await
    }

    /// The whole photo one was cut from.
    pub async fn original(&self, path: &str) -> Result<Bytes, Problem> {
        self.file(path, LARGEST_ORIGINAL, PHOTO).await
    }

    async fn file(&self, path: &str, largest: usize, patience: Duration) -> Result<Bytes, Problem> {
        // Never another server's: the session goes with it.
        if !path.starts_with("/api/") {
            return Err(Problem::NotReached);
        }
        let call = self.request(Method::GET, path)?.timeout(patience);
        whole(answered(call.send().await).await?, largest).await
    }

    /// The way into a room's video, for the next two minutes. Only for someone with a seat in it.
    pub async fn video_pass(&self, room: &str) -> Result<VideoPass, Problem> {
        read(self.post(&format!("/api/rooms/{room}/video"), None).await?).await
    }

    /// Tells what's on my stage in a room, so the others see it. Nothing: an empty stage. The rest of what plays is only
    /// counted, and nobody is told.
    pub async fn watching(&self, room: &str, what: Option<&Playing>) -> Result<(), Problem> {
        let one = |Which { code, kind }: &Which| json!({ "sharerCode": code, "kind": kind.word() });
        let body = what.map_or_else(
            || json!({}),
            |what| {
                let mut body = one(&what.main);
                body["also"] = what.also.iter().map(one).collect();
                body["fullScreen"] = what.full_screen.into();
                body["over"] = what.over.into();
                body
            },
        );
        let path = format!("/api/rooms/{room}/watching");
        self.change(Method::PUT, &path, |call| call.json(&body))
            .await
            .map(drop)
    }

    pub(crate) fn site(&self) -> &Url {
        &self.address
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, Problem> {
        let url = self.address.join(path).map_err(|_| Problem::NotReached)?;
        // Without it the API makes a session of nobody for each no, to remember what a page wanted.
        Ok(self
            .client
            .request(method, url)
            .header("X-Requested-With", "XMLHttpRequest"))
    }

    async fn post(&self, path: &str, body: Option<Value>) -> Result<Response, Problem> {
        self.change(Method::POST, path, |call| match &body {
            Some(body) => call.json(body),
            None => call,
        })
        .await
    }

    /// A call that changes something.
    pub(crate) async fn change(
        &self,
        method: Method,
        path: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder,
    ) -> Result<Response, Problem> {
        answered(self.send(method, path, fill).await?).await
    }

    pub(crate) async fn send(
        &self,
        method: Method,
        path: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder,
    ) -> Result<reqwest::Result<Response>, Problem> {
        let mut call = self.request(method, path)?.timeout(PATIENCE);
        // The API gives this with `me`, and wants it back: another site's page couldn't read it.
        if let Some(token) = self.cookies.value("XSRF-TOKEN", &self.address) {
            call = call.header("X-XSRF-TOKEN", token);
        }
        Ok(fill(call).send().await)
    }

    /// A call that takes me into a room or out of it, and when I moved with it.
    async fn moves(
        &self,
        room: &str,
        what: &str,
        body: Option<Value>,
        mark: &Mark,
    ) -> Result<Done<Response>, Problem> {
        let path = format!("/api/rooms/{room}/{what}");
        let marked = |call: RequestBuilder| {
            let call = call.header(MOVE, mark.to_string());
            match &body {
                Some(body) => call.json(body),
                None => call,
            }
        };
        let answer = self.send(Method::POST, &path, marked).await?;
        // An API from before this doesn't say it.
        let moved = answer.as_ref().ok().and_then(when);
        match (&answer, moved) {
            (Ok(no), Some(moved)) if no.status() == StatusCode::PRECONDITION_FAILED => {
                Ok(Done::Outdated(moved))
            }
            _ => Ok(Done::Yes(answered(answer).await?, moved)),
        }
    }
}

/// When I last moved, by the API.
fn when(answer: &Response) -> Option<u64> {
    answer.headers().get("X-Xove-Moved")?.to_str().ok()?.parse().ok()
}

impl Door for Api {
    fn address(&self, challenge: &str, another: bool) -> Url {
        let mut url = self.address.clone();
        url.set_path("/api/oauth2/authorization/google");
        url.query_pairs_mut()
            .clear()
            .append_pair("next", "app")
            .append_pair("challenge", challenge);
        if another {
            url.query_pairs_mut().append_pair("choose", "1");
        }
        url
    }

    async fn trade(&self, code: &str, secret: &str) -> Result<(), Problem> {
        let body = json!({ "code": code, "secret": secret });
        self.post("/api/auth/app/session", Some(body)).await?;
        // Whoever says yes without a session isn't the API.
        self.session().map(drop).ok_or(Problem::NotReached)
    }
}

impl Server for Api {
    fn session(&self) -> Option<String> {
        self.cookies.session(&self.address)
    }

    fn forget(&self) {
        self.cookies.clear();
    }

    async fn confirm(&self) -> Result<(), Problem> {
        self.post("/api/me/confirm", None).await.map(drop)
    }

    async fn talked(&self, room: &str, seconds: u64) -> Result<(), Problem> {
        let body = json!({ "seconds": seconds });
        self.post(&format!("/api/rooms/{room}/talked"), Some(body))
            .await
            .map(drop)
    }

    fn sign_out(
        &self,
        talked: Option<(Code, u64)>,
        rooms: Vec<(Code, Mark)>,
    ) -> impl Future<Output = ()> + Send + 'static {
        let token = self.cookies.value("XSRF-TOKEN", &self.address);
        let session = self.session();
        // First, so a new sign-in can't be mixed up with this one.
        self.forget();
        let call = |path: &str| {
            let (session, token) = (session.as_ref()?, token.as_ref()?);
            let call = self
                .apart
                .post(self.address.join(path).ok()?)
                .header("Cookie", format!("XOVE_SESSION={session}; XSRF-TOKEN={token}"))
                .header("X-XSRF-TOKEN", token);
            Some(call)
        };
        let exits = rooms.iter().filter_map(|(room, mark)| {
            Some(call(&format!("/api/rooms/{room}/exit"))?.header(MOVE, mark.to_string()))
        });
        let exits: Vec<_> = exits.map(RequestBuilder::send).collect();
        let talked = talked.and_then(|(room, seconds)| {
            Some(call(&format!("/api/rooms/{room}/talked"))?.json(&json!({ "seconds": seconds })))
        });
        let ends = call("/api/auth/logout");
        async move {
            let all = async {
                // While there's still a session to be put out with.
                let _ = timeout(OUT_FIRST, async {
                    // It counts only with a seat.
                    if let Some(talked) = talked {
                        let _ = talked.send().await;
                    }
                    join_all(exits).await;
                })
                .await;
                if let Some(ends) = ends {
                    let _ = ends.send().await;
                }
            };
            let _ = timeout(GOODBYE, all).await;
        }
    }

    async fn me(&self) -> Result<Me, Problem> {
        let call = self.request(Method::GET, "/api/me")?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    async fn events(&self, run: &str) -> Result<Incoming, Problem> {
        let call = self
            .request(Method::GET, &format!("/api/events?for=app&run={run}"))?
            .header("Accept", "text/event-stream");
        // Only its start has a limit: the answer lasts as long as the app follows it.
        let answer = timeout(PATIENCE, call.send())
            .await
            .map_err(|_| Problem::NotReached)?;
        let answer = answered(answer).await?;
        Ok(Box::pin(
            answer
                .bytes_stream()
                .map(|part| part.map_err(|_| Problem::NotReached)),
        ))
    }

    async fn enter(&self, room: &str, video: Option<&str>, mark: &Mark) -> Result<Done<Seat>, Problem> {
        let mut body = serde_json::Map::new();
        if let Some(sid) = video {
            body.insert("participantSid".into(), sid.into());
        }
        if let Some(minutes) = self.utc_offset() {
            body.insert("utcOffset".into(), minutes.into());
        }
        let body = Some(body).filter(|body| !body.is_empty()).map(Value::Object);
        seat(self.moves(room, "enter", body, mark).await?).await
    }

    async fn accept(&self, room: &str, mark: &Mark) -> Result<Done<Seat>, Problem> {
        seat(self.moves(room, "accept", None, mark).await?).await
    }

    async fn exit(&self, room: &str, mark: &Mark) -> Result<Done<()>, Problem> {
        Ok(match self.moves(room, "exit", None, mark).await? {
            Done::Yes(_, moved) => Done::Yes((), moved),
            Done::Outdated(moved) => Done::Outdated(moved),
        })
    }

    async fn say(
        &self,
        room: &str,
        text: &Words,
        mark: &str,
        answers: Option<&str>,
    ) -> Result<Receipt, Problem> {
        let mut body = json!({ "text": text.as_str(), "mark": mark });
        if let Some(message) = answers {
            body["answers"] = message.into();
        }
        read(
            self.post(&format!("/api/rooms/{room}/messages"), Some(body))
                .await?,
        )
        .await
    }

    async fn react(&self, room: &str, message: &str, emoji: &str, on: bool) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/messages/{message}/reactions");
        let body = json!({ "emoji": emoji, "on": on });
        let answer = self.send(Method::PUT, &path, |call| call.json(&body)).await?;
        known(answer, chat::NO_REACTIONS).await
    }

    async fn typing(&self, room: &str, on: bool) -> Result<bool, Problem> {
        let path = format!("/api/rooms/{room}/typing");
        let body = json!({ "on": on });
        let answer = self.send(Method::PUT, &path, |call| call.json(&body)).await?;
        if answer.as_ref().is_ok_and(|answer| is_unknown(answer.status())) {
            return Ok(false);
        }
        answered(answer).await.map(|_| true)
    }

    async fn delete_message(&self, room: &str, message: &str) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/messages/{message}");
        let answer = self.send(Method::DELETE, &path, |call| call).await?;
        known(answer, chat::NO_DELETING).await
    }
}

/// The answer about a message. One from before it could be asked says it has no such address, in words for nobody.
async fn known(answer: reqwest::Result<Response>, no: &str) -> Result<(), Problem> {
    if answer.as_ref().is_ok_and(|answer| is_unknown(answer.status())) {
        return Err(Problem::Refused(no.into()));
    }
    answered(answer).await.map(drop)
}

fn is_unknown(status: StatusCode) -> bool {
    [StatusCode::NOT_FOUND, StatusCode::METHOD_NOT_ALLOWED].contains(&status)
}

async fn seat(done: Done<Response>) -> Result<Done<Seat>, Problem> {
    Ok(match done {
        Done::Yes(answer, moved) => Done::Yes(read(answer).await?, moved),
        Done::Outdated(moved) => Done::Outdated(moved),
    })
}

pub const BANNED: &str = "You're banned from this room.";

/// The answer when it's a yes; otherwise what went wrong.
pub(crate) async fn answered(answer: reqwest::Result<Response>) -> Result<Response, Problem> {
    #[derive(Deserialize)]
    struct Said {
        detail: String,
        #[serde(default)]
        banned: Option<Box<BannedFrom>>,
    }
    let answer = answer.map_err(|_| Problem::NotReached)?;
    let status = answer.status();
    match status {
        _ if status.is_success() => Ok(answer),
        StatusCode::UNAUTHORIZED => Err(Problem::SignedOut),
        StatusCode::TOO_MANY_REQUESTS => Err(Problem::TooMany(how_long(&answer))),
        _ if status.is_client_error() => Err(match answer.json::<Said>().await {
            Ok(Said {
                banned: Some(from), ..
            }) => Problem::Banned(from),
            Ok(said) => Problem::Refused(said.detail),
            Err(_) => Problem::Refused(NOT_SAID.into()),
        }),
        _ => Err(Problem::NotReached),
    }
}

/// The same, or None when there's no such thing.
pub(crate) async fn found(answer: reqwest::Result<Response>) -> Result<Option<Response>, Problem> {
    if answer.as_ref().is_ok_and(|answer| is_unknown(answer.status())) {
        return Ok(None);
    }
    answered(answer).await.map(Some)
}

/// What came, when it's no more than `largest`.
pub(crate) async fn whole(mut answer: Response, largest: usize) -> Result<Bytes, Problem> {
    let mut whole = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(|_| Problem::NotReached)? {
        if whole.len() + part.len() > largest {
            return Err(Problem::NotReached);
        }
        whole.extend_from_slice(&part);
    }
    Ok(whole.into())
}

/// `Retry-After`, in seconds: the API never says it as a date.
pub(crate) fn how_long(answer: &Response) -> Option<Duration> {
    let said = answer.headers().get("Retry-After")?.to_str().ok()?;
    said.trim().parse().ok().map(Duration::from_secs)
}

pub(crate) async fn read<T: DeserializeOwned>(answer: Response) -> Result<T, Problem> {
    answer.json().await.map_err(|_| Problem::NotReached)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::room::Kind;
    use reqwest::cookie::CookieStore as _;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn the_apis_sign_of_life_reaches_whoever_listens_for_silence() {
        let (api, _asked) = api(vec![("200 OK", ":\n\n")]).await;
        let mut events = api.events("this-run").await.unwrap();
        assert_eq!(events.next().await.unwrap().unwrap(), ":\n\n");
    }

    const ANA: &str = r#"{"code":"AAAAAAAA","name":"Ana","picture":null,"status":"MEMBER"}"#;

    /// An API that gives each caller the next of `answers` (status and headers, then body), and hands back what
    /// it was asked.
    pub(crate) async fn api(
        answers: Vec<(&'static str, &'static str)>,
    ) -> (Api, tokio::task::JoinHandle<Vec<String>>) {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let mut asked = Vec::new();
            for (head, body) in answers {
                let (mut caller, _) = door.accept().await.unwrap();
                let mut request = [0; 4096];
                let n = caller.read(&mut request).await.unwrap();
                asked.push(String::from_utf8_lossy(&request[..n]).to_lowercase());
                let size = body.len();
                let whole =
                    format!("HTTP/1.1 {head}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}");
                caller.write_all(whole.as_bytes()).await.unwrap();
            }
            asked
        });
        (at(&address), asked)
    }

    fn at(address: &str) -> Api {
        let addresses =
            Addresses::from_settings(|n| (n == "XOVE_API_URL").then(|| address.to_owned())).unwrap();
        Api::new(&addresses).unwrap()
    }

    #[tokio::test]
    async fn the_session_and_the_token_go_back_with_what_is_asked() {
        let (api, asked) = api(vec![
            (
                "200 OK\r\nSet-Cookie: XSRF-TOKEN=xt; Path=/\r\nSet-Cookie: XOVE_SESSION=new; Path=/; Secure; HttpOnly",
                ANA,
            ),
            ("200 OK", r#"{"status":"waiting","place":2}"#),
            ("200 OK", r#"{"status":"in"}"#),
            ("204 No Content", ""),
            ("200 OK", r#"{"url":"ws://localhost","room":"xove","identity":"AAAAAAAA","token":"t"}"#),
        ])
        .await;
        api.use_test_session("copied").unwrap();
        assert_eq!(api.me().await.unwrap().name, "Ana");
        let mark = Mark::of("this-app", 7, 1000);
        // An API from before the marks says nothing of them.
        let waits = Seat::Waiting { place: 2 };
        assert_eq!(
            api.enter("SOFA", Some("PA_1"), &mark).await,
            Ok(Done::Yes(waits, None))
        );
        assert_eq!(api.accept("SOFA", &mark).await, Ok(Done::Yes(Seat::In, None)));
        assert_eq!(api.exit("SOFA", &mark).await, Ok(Done::Yes((), None)));
        assert_eq!(api.video_pass("SOFA").await.ok().unwrap().url, "ws://localhost");

        let asked = asked.await.unwrap();
        let starts = [
            "get /api/me ",
            "post /api/rooms/sofa/enter ",
            "post /api/rooms/sofa/accept ",
            "post /api/rooms/sofa/exit ",
            "post /api/rooms/sofa/video ",
        ];
        for (asked, start) in asked.iter().zip(starts) {
            assert!(asked.starts_with(start), "{asked}");
        }
        assert!(asked[0].contains("cookie: xove_session=copied"));
        assert!(asked[1].contains(r#"{"participantsid":"pa_1"}"#));
        for asked in &asked[1..4] {
            assert!(asked.contains("x-xove-move: this-app 7 1000\r\n"), "{asked}");
        }
        for asked in &asked[1..] {
            // The session the API renewed, and its token.
            assert!(
                asked.contains("xove_session=new") && asked.contains("x-xsrf-token: xt"),
                "{asked}"
            );
        }
    }

    #[tokio::test]
    async fn the_api_says_when_i_moved_and_that_i_chose_something_newer() {
        let said = r#"{"title":"Precondition Failed","detail":"You chose something else since."}"#;
        let (api, _) = api(vec![
            ("200 OK\r\nX-Xove-Moved: 1001", r#"{"status":"in"}"#),
            ("204 No Content\r\nX-Xove-Moved: 1002", ""),
            ("412 Precondition Failed\r\nX-Xove-Moved: 1003", said),
            ("412 Precondition Failed\r\nX-Xove-Moved: 1003", said),
            // Not from the API.
            ("412 Precondition Failed", said),
        ])
        .await;
        let mark = Mark::of("this-app", 1, 0);
        assert_eq!(
            api.enter("SOFA", None, &mark).await,
            Ok(Done::Yes(Seat::In, Some(1001)))
        );
        assert_eq!(api.exit("SOFA", &mark).await, Ok(Done::Yes((), Some(1002))));
        assert_eq!(api.exit("SOFA", &mark).await, Ok(Done::Outdated(1003)));
        assert_eq!(api.accept("SOFA", &mark).await, Ok(Done::Outdated(1003)));
        assert!(api.exit("SOFA", &mark).await.is_err());
    }

    #[tokio::test]
    async fn the_others_are_told_what_is_on_my_stage() {
        let (api, asked) = api(vec![("204 No Content", ""), ("204 No Content", "")]).await;
        let bia = Playing {
            main: Which::new("BIA", Kind::Camera),
            also: vec![Which::new("LEO", Kind::Screen)],
            full_screen: true,
            over: false,
        };
        assert_eq!(api.watching("SOFA", Some(&bia)).await, Ok(()));
        assert_eq!(api.watching("SOFA", None).await, Ok(()));
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("put /api/rooms/sofa/watching "));
        let body = asked[0].split("\r\n\r\n").nth(1).unwrap();
        let body: Value = serde_json::from_str(body).unwrap();
        // The test's server writes everything small.
        let all = json!({
            "sharercode": "bia", "kind": "camera",
            "also": [{ "sharercode": "leo", "kind": "screen" }], "fullscreen": true, "over": false
        });
        assert_eq!(body, all);
        assert!(asked[1].ends_with("{}"));
    }

    #[tokio::test]
    async fn going_in_says_what_time_it_is_here_and_a_wrong_clock_doesnt_keep_me_out() {
        let yes = ("200 OK", r#"{"status":"in"}"#);
        let (api, asked) = api(vec![yes, yes, yes]).await;
        let mark = Mark::of("this-app", 1, 0);
        let api = api.knows_the_time(|| -3 * 3600);
        api.enter("SOFA", None, &mark).await.unwrap();
        api.enter("SOFA", Some("PA_1"), &mark).await.unwrap();
        let api = api.knows_the_time(|| 15 * 3600);
        api.enter("SOFA", None, &mark).await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[0].ends_with(r#"{"utcoffset":-180}"#), "{}", asked[0]);
        assert!(asked[1].ends_with(r#"{"participantsid":"pa_1","utcoffset":-180}"#));
        assert!(asked[2].ends_with("\r\n\r\n"), "the API would say no to it");
    }

    #[tokio::test]
    async fn an_api_that_doesnt_know_how_long_i_talked_only_says_no() {
        let (api, asked) = api(vec![("204 No Content", ""), ("404 Not Found", "{}")]).await;
        assert_eq!(api.talked("SOFA", 41).await, Ok(()));
        assert!(matches!(api.talked("SOFA", 1).await, Err(Problem::Refused(_))));
        let asked = asked.await.unwrap();
        assert!(
            asked[0].starts_with("post /api/rooms/sofa/talked ") && asked[0].ends_with(r#"{"seconds":41}"#)
        );
    }

    #[tokio::test]
    async fn an_answer_a_reaction_and_a_delete_say_which_message() {
        let yes = ("204 No Content", "");
        let (api, asked) = api(vec![
            ("200 OK", r#"{"message":"M2","at":"2027-01-01T10:00:00Z"}"#),
            yes,
            yes,
            ("404 Not Found", r#"{"detail":"No static resource."}"#),
            (
                "405 Method Not Allowed",
                r#"{"detail":"Method 'DELETE' is not supported."}"#,
            ),
            ("403 Forbidden", r#"{"detail":"Only who looks after the room."}"#),
        ])
        .await;
        api.say("SOFA", &Words::new("yes".into()), "a-mark", Some("M1"))
            .await
            .unwrap();
        assert_eq!(api.react("SOFA", "M1", "🔥", true).await, Ok(()));
        assert_eq!(api.delete_message("SOFA", "M1").await, Ok(()));
        let no = |why: &str| Err(Problem::Refused(why.into()));
        // An older API's own words are for nobody.
        assert_eq!(api.react("SOFA", "M1", "🔥", false).await, no(chat::NO_REACTIONS));
        assert_eq!(api.delete_message("SOFA", "M1").await, no(chat::NO_DELETING));
        assert_eq!(
            api.delete_message("SOFA", "M1").await,
            no("Only who looks after the room.")
        );
        let asked = asked.await.unwrap();
        assert!(asked[0].contains(r#""answers":"m1""#) || asked[0].contains(r#""answers":"M1""#));
        assert!(asked[1].starts_with("put /api/rooms/sofa/messages/m1/reactions "));
        assert!(asked[1].contains(r#""emoji":"🔥""#) && asked[1].contains(r#""on":true"#));
        assert!(asked[2].starts_with("delete /api/rooms/sofa/messages/m1 "));
    }

    #[tokio::test]
    async fn a_message_goes_with_its_mark_and_gets_its_code() {
        let (api, asked) = api(vec![
            ("200 OK", r#"{"message":"7QK2M4XP","at":"2027-01-01T10:00:00Z"}"#),
            (
                "429 Too Many Requests\r\nRetry-After: 4",
                r#"{"detail":"Too many messages.","retryAt":"2027-01-01T10:00:04Z"}"#,
            ),
        ])
        .await;
        let text = Words::new("oi\n<b>".into());
        let receipt = api.say("SOFA", &text, "my-own-mark", None).await.unwrap();
        assert_eq!(receipt.message, "7QK2M4XP");
        let wait = Some(Duration::from_secs(4));
        let too_many = Err(Problem::TooMany(wait));
        assert_eq!(api.say("SOFA", &text, "my-own-mark", None).await, too_many);
        for asked in asked.await.unwrap() {
            assert!(asked.starts_with("post /api/rooms/sofa/messages "));
            assert!(asked.contains(r#""text":"oi\n<b>""#) && asked.contains(r#""mark":"my-own-mark""#));
        }
    }

    #[tokio::test]
    async fn a_sign_in_is_opened_traded_confirmed_and_signed_out() {
        let (api, asked) = api(vec![
            (
                "204 No Content\r\nSet-Cookie: XOVE_SESSION=mine; Path=/; Secure; HttpOnly",
                "",
            ),
            ("200 OK\r\nSet-Cookie: XSRF-TOKEN=xt; Path=/", ANA),
            ("204 No Content", ""),
            ("204 No Content", ""),
            ("204 No Content", ""),
            (
                "204 No Content\r\nSet-Cookie: XOVE_SESSION=stray; Path=/; Secure",
                "",
            ),
        ])
        .await;
        let url = api.address("finger_print", false);
        assert_eq!(url.path(), "/api/oauth2/authorization/google");
        assert_eq!(url.query(), Some("next=app&challenge=finger_print"));
        assert!(api.address("x", true).as_str().ends_with("&choose=1"));

        assert_eq!(api.trade("the-code", "the-secret").await, Ok(()));
        assert_eq!(api.session().as_deref(), Some("mine"));
        api.me().await.unwrap();
        assert_eq!(api.confirm().await, Ok(()));
        let mark = Mark::of("this-app", 8, 1000);
        api.sign_out(Some(("SOFA".into(), 41)), vec![("SOFA".into(), mark)])
            .await;
        assert_eq!(api.session(), None, "whatever the answer brings");

        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("post /api/auth/app/session "));
        assert!(asked[0].contains(r#"{"code":"the-code","secret":"the-secret"}"#));
        assert!(asked[3].ends_with(r#"{"seconds":41}"#));
        assert!(asked[4].contains("x-xove-move: this-app 8 1000\r\n"));
        for (asked, start) in asked[2..].iter().zip([
            "post /api/me/confirm ",
            "post /api/rooms/sofa/talked ",
            "post /api/rooms/sofa/exit ",
            "post /api/auth/logout ",
        ]) {
            assert!(asked.starts_with(start), "{asked}");
            assert!(
                asked.contains("xove_session=mine") && asked.contains("x-xsrf-token: xt"),
                "{asked}"
            );
        }
    }

    #[tokio::test]
    async fn signing_out_ends_the_session_even_when_a_room_never_answers() {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = at(&format!("http://{}", door.local_addr().unwrap()));
        api.use_test_session("mine").unwrap();
        api.cookies.set_cookies(
            &mut [&"XSRF-TOKEN=xt; Path=/".parse().unwrap()].into_iter(),
            &api.address,
        );
        let leaving = tokio::spawn(api.sign_out(None, vec![("SOFA".into(), Mark::of("this-app", 8, 1000))]));
        let mut asked = Vec::new();
        let mut kept = Vec::new();
        while asked.len() < 2 {
            let (mut caller, _) = door.accept().await.unwrap();
            let mut request = [0; 4096];
            let n = caller.read(&mut request).await.unwrap();
            let said = String::from_utf8_lossy(&request[..n]).to_lowercase();
            asked.push(said.split(" http").next().unwrap().to_owned());
            if asked.len() == 2 {
                let yes = b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";
                caller.write_all(yes).await.unwrap();
            }
            kept.push(caller);
        }
        assert_eq!(asked, ["post /api/rooms/sofa/exit", "post /api/auth/logout"]);
        leaving.await.unwrap();
    }

    #[tokio::test]
    async fn a_trade_without_a_session_is_not_one() {
        let (api, _) = api(vec![("204 No Content", "")]).await;
        assert_eq!(api.trade("code", "secret").await, Err(Problem::NotReached));
    }

    #[tokio::test]
    async fn a_picture_comes_only_from_the_api() {
        let (api, _) = api(vec![("200 OK\r\nContent-Type: image/png", "bytes")]).await;
        assert_eq!(
            &api.picture("/api/people/A/picture?v=1").await.unwrap()[..],
            b"bytes"
        );
        for elsewhere in [
            "https://xove.example/api/a.png",
            "//xove.example/api/a.png",
            "",
            "a.png",
        ] {
            assert_eq!(
                api.picture(elsewhere).await,
                Err(Problem::NotReached),
                "{elsewhere}"
            );
        }
    }

    #[tokio::test]
    async fn each_failure_is_told_apart() {
        let said = r#"{"title":"Conflict","detail":"No offer: it ran out"}"#;
        let (api, _) = api(vec![
            ("401 Unauthorized", ""),
            ("429 Too Many Requests", ""),
            ("429 Too Many Requests\r\nRetry-After: 300", said),
            (
                "429 Too Many Requests\r\nRetry-After: Wed, 30 Dec 2026 10:00:00 GMT",
                "",
            ),
            ("409 Conflict", said),
            ("403 Forbidden", ""),
            ("503 Service Unavailable", said),
            ("200 OK", "<html>"),
        ])
        .await;
        for expected in [
            Problem::SignedOut,
            Problem::TooMany(None),
            Problem::TooMany(Some(Duration::from_secs(300))),
            Problem::TooMany(None),
            Problem::Refused("No offer: it ran out".into()),
            Problem::Refused(NOT_SAID.into()),
            Problem::NotReached,
            Problem::NotReached,
        ] {
            assert_eq!(
                api.accept("SOFA", &Mark::of("this-app", 1, 0)).await,
                Err(expected)
            );
        }
    }

    #[tokio::test]
    async fn it_is_never_sent_to_another_address() {
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let to = elsewhere.local_addr().unwrap();
        let head = format!("307 Temporary Redirect\r\nLocation: http://{to}/");
        let (api, _) = api(vec![(head.leak(), "")]).await;
        assert_eq!(api.me().await, Err(Problem::NotReached));
        let called = timeout(Duration::from_millis(50), elsewhere.accept()).await;
        assert!(called.is_err(), "the other address was called");
    }

    /// The settings of the system are the whole program's, so another test runs in a program of its own.
    #[test]
    fn a_proxy_never_carries_the_session_of_an_api_on_this_pc() {
        let nobody = "http://127.0.0.1:9";
        // Only this test starting itself again: no protection depends on the path.
        // nosemgrep: rust.lang.security.current-exe.current-exe
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "api::tests::the_session_and_the_token_go_back_with_what_is_asked",
            ])
            .envs([
                ("HTTP_PROXY", nobody),
                ("http_proxy", nobody),
                ("ALL_PROXY", nobody),
            ])
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && said.contains("1 passed"), "{said}");
    }

    #[tokio::test]
    async fn nobody_listening_is_not_reached() {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        drop(door);
        let api = at(&address);
        let (me, events) = tokio::join!(api.me(), api.events("this-run"));
        assert_eq!(
            (me, events.err()),
            (Err(Problem::NotReached), Some(Problem::NotReached))
        );
    }

    #[tokio::test]
    async fn events_come_as_they_are_sent() {
        let (api, asked) = api(vec![(
            "200 OK\r\nContent-Type: text/event-stream",
            "event: a\ndata: 1\n\n",
        )])
        .await;
        let mut events = api.events("this-run").await.ok().unwrap();
        assert_eq!(events.next().await.unwrap().unwrap(), "event: a\ndata: 1\n\n");
        let asked = asked.await.unwrap();
        assert!(asked[0].starts_with("get /api/events?for=app&run=this-run "));
        assert!(asked[0].contains("accept: text/event-stream"));
    }

    #[test]
    fn a_test_session_stays_on_this_pc_and_is_never_repeated() {
        for address in [
            "https://xove.example",
            "http://192.168.0.4:8080",
            "https://localhost.example",
        ] {
            let why = at(address).use_test_session("my-secret").unwrap_err();
            assert_eq!(why, "XOVE_SESSION only works with an API on this PC");
        }
        for wrong in ["", "XOVE_SESSION=a;b", "my secret", "my-secret\r\nX: y", "sëcret"] {
            let why = at("http://localhost:8080").use_test_session(wrong).unwrap_err();
            assert_eq!(why, "XOVE_SESSION must be the cookie's value alone");
        }
    }
}
