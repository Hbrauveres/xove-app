//! Calls to the API.
use crate::{
    addresses::{Addresses, is_this_pc},
    cookies::Cookies,
    live::Server,
    now::{Me, Seat},
};
use bytes::Bytes;
use futures_util::StreamExt;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, redirect};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{pin::Pin, sync::Arc, time::Duration};
use tokio::time::timeout;
use url::Url;

/// How long a call may take before the API counts as not reached.
const PATIENCE: Duration = Duration::from_secs(10);

/// Why a call failed. It never carries an address, a session or a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No session, or it ended.
    SignedOut,
    /// This person has too many Xovês open.
    TooMany,
    /// The API said no; its words, safe to show.
    Refused(String),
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
    cookies: Arc<Cookies>,
    address: Url,
}

impl Api {
    pub fn new(addresses: &Addresses) -> Result<Self, reqwest::Error> {
        let cookies = Arc::new(Cookies::default());
        let mut client = Client::builder()
            .user_agent(concat!("xove-app/", env!("CARGO_PKG_VERSION")))
            .cookie_provider(cookies.clone())
            // The API never sends a call elsewhere; whoever does isn't the API.
            .redirect(redirect::Policy::none());
        if is_this_pc(&addresses.api) {
            // A proxy would carry the session, unencrypted, off this PC.
            client = client.no_proxy();
        }
        Ok(Self {
            client: client.build()?,
            cookies,
            address: addresses.api.clone(),
        })
    }

    /// Signs in with a session copied from a browser. Only for an API on this same PC.
    pub fn use_test_session(&self, session: &str) -> Result<(), String> {
        if !is_this_pc(&self.address) {
            return Err("XOVE_SESSION only works with an API on this PC".into());
        }
        let clean = |c: char| c.is_ascii_graphic() && !matches!(c, '"' | ',' | ';' | '\\');
        if session.is_empty() || !session.chars().all(clean) {
            return Err("XOVE_SESSION must be the cookie's value alone".into());
        }
        self.cookies.put_session(session, &self.address);
        Ok(())
    }

    /// The way into the video room. Only for someone with a seat.
    pub async fn video_pass(&self) -> Result<VideoPass, Problem> {
        read(self.post("/api/livekit/token", None).await?).await
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, Problem> {
        let url = self.address.join(path).map_err(|_| Problem::NotReached)?;
        Ok(self.client.request(method, url))
    }

    async fn post(&self, path: &str, body: Option<Value>) -> Result<Response, Problem> {
        let mut call = self.request(Method::POST, path)?;
        // The API gives this with `me`, and wants it back: another site's page couldn't read it.
        if let Some(token) = self.cookies.value("XSRF-TOKEN", &self.address) {
            call = call.header("X-XSRF-TOKEN", token);
        }
        if let Some(body) = body {
            call = call.json(&body);
        }
        answered(call.timeout(PATIENCE).send().await).await
    }
}

impl Server for Api {
    async fn me(&self) -> Result<Me, Problem> {
        let call = self.request(Method::GET, "/api/me")?.timeout(PATIENCE);
        read(answered(call.send().await).await?).await
    }

    async fn events(&self) -> Result<Incoming, Problem> {
        let call = self
            .request(Method::GET, "/api/events")?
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

    async fn enter(&self, video: Option<&str>) -> Result<Seat, Problem> {
        let body = video.map(|sid| json!({ "participantSid": sid }));
        read(self.post("/api/room/enter", body).await?).await
    }

    async fn accept(&self) -> Result<Seat, Problem> {
        read(self.post("/api/room/accept", None).await?).await
    }

    async fn turn_down(&self) -> Result<(), Problem> {
        self.post("/api/room/cancel", None).await.map(drop)
    }
}

/// The answer when it's a yes; otherwise what went wrong.
async fn answered(answer: reqwest::Result<Response>) -> Result<Response, Problem> {
    #[derive(Deserialize)]
    struct Said {
        detail: String,
    }
    let answer = answer.map_err(|_| Problem::NotReached)?;
    let status = answer.status();
    match status {
        _ if status.is_success() => Ok(answer),
        StatusCode::UNAUTHORIZED => Err(Problem::SignedOut),
        StatusCode::TOO_MANY_REQUESTS => Err(Problem::TooMany),
        _ if status.is_client_error() => Err(Problem::Refused(match answer.json::<Said>().await {
            Ok(said) => said.detail,
            Err(_) => format!("The API refused it ({})", status.as_u16()),
        })),
        _ => Err(Problem::NotReached),
    }
}

async fn read<T: DeserializeOwned>(answer: Response) -> Result<T, Problem> {
    answer.json().await.map_err(|_| Problem::NotReached)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const ANA: &str = r#"{"code":"AAAAAAAA","name":"Ana","picture":null,"status":"MEMBER"}"#;

    /// An API that gives each caller the next of `answers` (status and headers, then body), and hands back what
    /// it was asked.
    async fn api(answers: Vec<(&'static str, &'static str)>) -> (Api, tokio::task::JoinHandle<Vec<String>>) {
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
        assert_eq!(api.enter(Some("PA_1")).await, Ok(Seat::Waiting { place: 2 }));
        assert_eq!(api.accept().await, Ok(Seat::In));
        assert_eq!(api.turn_down().await, Ok(()));
        assert_eq!(api.video_pass().await.ok().unwrap().url, "ws://localhost");

        let asked = asked.await.unwrap();
        let starts = [
            "get /api/me ",
            "post /api/room/enter ",
            "post /api/room/accept ",
            "post /api/room/cancel ",
            "post /api/livekit/token ",
        ];
        for (asked, start) in asked.iter().zip(starts) {
            assert!(asked.starts_with(start), "{asked}");
        }
        assert!(asked[0].contains("cookie: xove_session=copied"));
        assert!(asked[1].contains(r#"{"participantsid":"pa_1"}"#));
        for asked in &asked[1..] {
            // The session the API renewed, and its token.
            assert!(
                asked.contains("xove_session=new") && asked.contains("x-xsrf-token: xt"),
                "{asked}"
            );
        }
    }

    #[tokio::test]
    async fn each_failure_is_told_apart() {
        let said = r#"{"title":"Conflict","detail":"No offer: it ran out"}"#;
        let (api, _) = api(vec![
            ("401 Unauthorized", ""),
            ("429 Too Many Requests", ""),
            ("409 Conflict", said),
            ("403 Forbidden", ""),
            ("503 Service Unavailable", said),
            ("200 OK", "<html>"),
        ])
        .await;
        for expected in [
            Problem::SignedOut,
            Problem::TooMany,
            Problem::Refused("No offer: it ran out".into()),
            Problem::Refused("The API refused it (403)".into()),
            Problem::NotReached,
            Problem::NotReached,
        ] {
            assert_eq!(api.accept().await, Err(expected));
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
        let (me, events) = tokio::join!(api.me(), api.events());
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
        let mut events = api.events().await.ok().unwrap();
        assert_eq!(events.next().await.unwrap().unwrap(), "event: a\ndata: 1\n\n");
        assert!(asked.await.unwrap()[0].contains("accept: text/event-stream"));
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
