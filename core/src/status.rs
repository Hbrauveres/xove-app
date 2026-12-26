//! What the window says about each service, in plain words.
use crate::api::Health;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Udp,
    Tcp,
}

impl Route {
    /// From the name WebRTC gives a connection's protocol.
    pub fn from_protocol(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "udp" => Some(Self::Udp),
            "tcp" => Some(Self::Tcp),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Video {
    NoToken,
    Connecting,
    /// The route is unknown for the first moment.
    Connected(Option<Route>),
    NotReached(String),
}

pub fn api_line(health: Option<Health>) -> &'static str {
    match health {
        None => "Connecting",
        Some(Health::Up) => "Reached",
        Some(Health::Unwell) => "Reached, but it reports a problem",
        Some(Health::NotReached) => "Not reached. Trying again",
    }
}

pub fn video_line(video: &Video) -> String {
    match video {
        Video::NoToken => "Not tried: no test token".into(),
        Video::Connecting => "Connecting".into(),
        Video::Connected(None) => "Connected".into(),
        Video::Connected(Some(Route::Udp)) => "Connected over UDP".into(),
        Video::Connected(Some(Route::Tcp)) => "Connected over TCP".into(),
        Video::NotReached(why) if why.is_empty() => "Not reached. Trying again".into(),
        Video::NotReached(why) => format!("Not reached. Trying again ({why})"),
    }
}

/// `text` without the token: LiveKit's errors can carry the whole address, token included.
pub fn without_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.into()
    } else {
        text.replace(token, "[token]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_api_says_it_tries_again() {
        assert_eq!(api_line(Some(Health::Up)), "Reached");
        assert_eq!(api_line(Some(Health::NotReached)), "Not reached. Trying again");
    }

    #[test]
    fn a_video_connection_says_its_route() {
        let line = |name| video_line(&Video::Connected(Route::from_protocol(name)));
        assert_eq!(line("udp"), "Connected over UDP");
        assert_eq!(line("TCP"), "Connected over TCP");
        assert_eq!(line("other"), "Connected");
    }

    #[test]
    fn a_lost_video_server_says_why_when_it_is_known() {
        assert_eq!(
            video_line(&Video::NotReached("refused".into())),
            "Not reached. Trying again (refused)"
        );
        assert_eq!(
            video_line(&Video::NotReached(String::new())),
            "Not reached. Trying again"
        );
    }

    #[test]
    fn the_token_is_never_shown() {
        let shown = without_token("ws://localhost/rtc?access_token=ey.secret failed", "ey.secret");
        assert_eq!(shown, "ws://localhost/rtc?access_token=[token] failed");
        assert_eq!(without_token("failed", ""), "failed");
    }
}
