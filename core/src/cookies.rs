//! The API's cookies. The session's is `Secure`: it never crosses a network unencrypted. As browsers do, this PC's
//! own addresses are let through over plain http, where nothing crosses a network.
use crate::addresses::is_this_pc;
use cookie_store::{CookieStore, RawCookie};
use reqwest::header::HeaderValue;
use std::sync::Mutex;
use url::Url;

/// The session's cookie. Its value is who I am: never printed, logged or shown.
const SESSION: &str = "XOVE_SESSION";

#[derive(Default)]
pub struct Cookies(Mutex<CookieStore>);

/// The same address as https when it's this PC, so its `Secure` cookies count as safe there.
fn as_trusted(url: &Url) -> Url {
    let mut url = url.clone();
    if url.scheme() == "http" && is_this_pc(&url) {
        // Only ever compared with, never connected to.
        let _ = url.set_scheme("https");
    }
    url
}

impl reqwest::cookie::CookieStore for Cookies {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let url = as_trusted(url);
        let given = headers
            .filter_map(|h| RawCookie::parse(h.to_str().ok()?.to_owned()).ok())
            .filter(|c| url.scheme() == "https" || c.secure() != Some(true));
        self.0.lock().unwrap().store_response_cookies(given, &url);
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let store = self.0.lock().unwrap();
        let line: Vec<_> = store
            .get_request_values(&as_trusted(url))
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        (!line.is_empty())
            .then(|| HeaderValue::from_str(&line.join("; ")).ok())
            .flatten()
    }
}

impl Cookies {
    /// One cookie's value, as it would be sent to `url`.
    pub fn value(&self, name: &str, url: &Url) -> Option<String> {
        let store = self.0.lock().unwrap();
        store
            .get_request_values(&as_trusted(url))
            .find_map(|(n, value)| (n == name).then(|| value.to_owned()))
    }

    /// The session, as it would be sent to `url`.
    pub fn session(&self, url: &Url) -> Option<String> {
        self.value(SESSION, url)
    }

    /// Forgets everything: the session and the token that goes with it.
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }

    /// Keeps a session as if `url` had just given it.
    pub fn put_session(&self, value: &str, url: &Url) {
        let cookie = RawCookie::build((SESSION, value.to_owned()))
            .path("/")
            .secure(true)
            .http_only(true)
            .build();
        let mut store = self.0.lock().unwrap();
        store.store_response_cookies(std::iter::once(cookie), &as_trusted(url));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::cookie::CookieStore as _;

    const GIVEN: &str = "XOVE_SESSION=abc; Path=/; Max-Age=2592000; Secure; HttpOnly; SameSite=Lax";

    fn given(cookie: &'static str, from: &str) -> Cookies {
        let cookies = Cookies::default();
        cookies.set_cookies(
            &mut [HeaderValue::from_static(cookie)].iter(),
            &Url::parse(from).unwrap(),
        );
        cookies
    }

    fn sent(cookies: &Cookies, to: &str) -> Option<String> {
        cookies
            .cookies(&Url::parse(to).unwrap())
            .map(|v| v.to_str().unwrap().to_owned())
    }

    #[test]
    fn the_session_is_kept_and_sent_back_on_this_pc() {
        for at in [
            "http://localhost:8080/api/me",
            "http://127.0.0.1:8080/api/me",
            "http://[::1]:8080/api/me",
        ] {
            assert_eq!(
                sent(&given(GIVEN, at), at).as_deref(),
                Some("XOVE_SESSION=abc"),
                "{at}"
            );
        }
    }

    #[test]
    fn the_session_is_refused_from_any_other_http_address() {
        for (from, safe) in [
            ("http://xove.example/api/me", "https://xove.example/api/me"),
            ("http://192.168.0.4/api/me", "https://192.168.0.4/api/me"),
        ] {
            let cookies = given(GIVEN, from);
            assert_eq!(
                (sent(&cookies, from), sent(&cookies, safe)),
                (None, None),
                "{from}"
            );
        }
    }

    #[test]
    fn a_session_from_https_never_goes_out_over_http() {
        let cookies = given(GIVEN, "https://xove.example/api/me");
        assert_eq!(
            sent(&cookies, "https://xove.example/api/me").as_deref(),
            Some("XOVE_SESSION=abc")
        );
        assert_eq!(sent(&cookies, "http://xove.example/api/me"), None);
    }

    #[test]
    fn a_session_stays_with_its_own_address() {
        assert_eq!(
            sent(&given(GIVEN, "http://localhost:8080/"), "https://xove.example/"),
            None
        );
    }
}
