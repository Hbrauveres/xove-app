//! Calls to the API.
use crate::{
    addresses::{Addresses, is_this_pc},
    cookies::Cookies,
};
use reqwest::{Client, StatusCode};
use std::{sync::Arc, time::Duration};
use url::Url;

/// How long a call may take before the API counts as not reached.
const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Up,
    /// It answers, but says something it needs is missing (its database, or Kafka).
    Unwell,
    NotReached,
}

#[derive(Clone)]
pub struct Api {
    client: Client,
    address: Url,
}

impl Api {
    pub fn new(addresses: &Addresses) -> Result<Self, reqwest::Error> {
        let mut client = Client::builder()
            .user_agent(concat!("xove-app/", env!("CARGO_PKG_VERSION")))
            .cookie_provider(Arc::new(Cookies::default()))
            .timeout(PATIENCE);
        if is_this_pc(&addresses.api) {
            // A proxy would carry the session, unencrypted, off this PC.
            client = client.no_proxy();
        }
        Ok(Self {
            client: client.build()?,
            address: addresses.api.clone(),
        })
    }

    pub async fn health(&self) -> Health {
        let Ok(url) = self.address.join("/api/health") else {
            return Health::NotReached;
        };
        match self.client.get(url).send().await.map(|answer| answer.status()) {
            Ok(status) if status.is_success() => Health::Up,
            Ok(StatusCode::SERVICE_UNAVAILABLE) => Health::Unwell,
            _ => Health::NotReached,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// An API that gives each caller the next of `answers`, and hands back what it was asked.
    async fn api(answers: Vec<&'static str>) -> (Api, tokio::task::JoinHandle<Vec<String>>) {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut caller, _) = door.accept().await.unwrap();
                let mut request = [0; 4096];
                let n = caller.read(&mut request).await.unwrap();
                asked.push(String::from_utf8_lossy(&request[..n]).into_owned());
                let whole = format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                caller.write_all(whole.as_bytes()).await.unwrap();
            }
            asked
        });
        let addresses = Addresses::from_settings(|n| (n == "XOVE_API_URL").then(|| address.clone())).unwrap();
        (Api::new(&addresses).unwrap(), asked)
    }

    #[tokio::test]
    async fn an_answer_says_how_the_api_is() {
        let (api, asked) = api(vec!["200 OK", "503 Service Unavailable", "404 Not Found"]).await;
        assert_eq!(api.health().await, Health::Up);
        assert_eq!(api.health().await, Health::Unwell);
        // Something else is listening at that address.
        assert_eq!(api.health().await, Health::NotReached);
        assert!(asked.await.unwrap()[0].starts_with("GET /api/health HTTP/1.1"));
    }

    #[tokio::test]
    async fn nobody_listening_is_not_reached() {
        let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        drop(door);
        let addresses = Addresses::from_settings(|n| (n == "XOVE_API_URL").then(|| address.clone())).unwrap();
        assert_eq!(Api::new(&addresses).unwrap().health().await, Health::NotReached);
    }

    #[tokio::test]
    async fn the_session_goes_back_with_the_next_call() {
        let (api, asked) = api(vec![
            "200 OK\r\nSet-Cookie: XOVE_SESSION=abc; Path=/; Secure; HttpOnly",
            "200 OK",
        ])
        .await;
        api.health().await;
        api.health().await;
        let asked = asked.await.unwrap();
        assert!(!asked[0].contains("XOVE_SESSION"));
        assert!(
            asked[1].to_lowercase().contains("cookie: xove_session=abc"),
            "{}",
            asked[1]
        );
    }
}
