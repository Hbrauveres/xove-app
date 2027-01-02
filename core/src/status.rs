//! What the window says about each service, in plain words.
use crate::{
    now::{Access, Link, Now, Seat},
    room::Settings,
    version::Standing,
};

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
    NotInRoom,
    Connecting,
    /// The route is unknown for the first moment.
    Connected(Option<Route>),
    NotReached(String),
    /// Another Xovê of mine took this one's place.
    TakenOver,
}

pub fn link_line(link: Link) -> &'static str {
    match link {
        Link::Connecting => "Connecting",
        Link::Live => "Connected",
        Link::Cut => "Connection lost. Trying again",
        Link::TooMany => "Too many Xovês are open with this account. Trying again",
        Link::SignedOut => "Signed out",
    }
}

pub fn version_line(standing: Standing) -> String {
    match standing {
        Standing::Allowed => "Allowed".into(),
        Standing::TooOld { mine, oldest } => format!("{mine} is too old. The oldest one allowed is {oldest}"),
    }
}

pub fn me_line(now: &Now) -> String {
    let Some(me) = &now.me else {
        return "No one yet".into();
    };
    match me.access {
        Access::Member => me.name.clone(),
        Access::Pending => format!("{}, waiting to be let in", me.name),
        Access::Declined | Access::None => format!("{}, not a member", me.name),
    }
}

pub fn seat_line(now: &Now) -> String {
    let seat = match now.seat {
        Seat::Out => "Not in the room".into(),
        Seat::In => "In the room".into(),
        Seat::Waiting { place } => format!("In the queue, place {place}"),
        Seat::Offered { seconds } => format!("A seat is held for {seconds} seconds"),
        Seat::Unknown => "Unknown".into(),
    };
    match &now.seat_problem {
        None => seat,
        Some(problem) => format!("{seat}. {}", problem.why),
    }
}

/// How full the room is, then who is here, one per line. Out of date while the connection is lost.
pub fn people_line(now: &Now) -> String {
    let Some(room) = &now.room else {
        return "Unknown".into();
    };
    let mut lines = Vec::new();
    if let Some(s) = room.seats {
        let waiting = if s.waiting > 0 {
            format!(", {} waiting", s.waiting)
        } else {
            String::new()
        };
        lines.push(format!("{} of {} seats taken{waiting}", s.taken, s.total));
    }
    lines.extend(room.here.iter().map(|p| p.name.clone()));
    dated(now, lines)
}

/// Each live stream with who watches it, one per line.
pub fn streams_line(now: &Now) -> String {
    let Some(room) = &now.room else {
        return "Unknown".into();
    };
    let mut lines: Vec<_> = room
        .streams
        .iter()
        .map(|s| {
            let kind = s.kind.word();
            let watchers: Vec<_> = room
                .watching
                .iter()
                .filter(|w| (&w.sharer_code, w.kind) == (&s.code, s.kind))
                .map(|w| room.name_of(&w.code).unwrap_or(&w.code))
                .collect();
            let watched = if watchers.is_empty() {
                String::new()
            } else {
                format!(", watched by {}", watchers.join(", "))
            };
            let Settings { quality, mode } = &s.settings;
            format!("{}: {kind}, {quality}, {mode}{watched}", s.name)
        })
        .collect();
    if lines.is_empty() {
        lines.push("Nothing".into());
    }
    dated(now, lines)
}

fn dated(now: &Now, mut lines: Vec<String>) -> String {
    if now.link != Link::Live {
        lines.insert(0, "Out of date".into());
    }
    lines.join("\n")
}

pub fn video_line(video: &Video) -> String {
    match video {
        Video::NotInRoom => "Not in the room".into(),
        Video::TakenOver => "Joined from another Xovê".into(),
        Video::Connecting => "Connecting".into(),
        Video::Connected(None) => "Connected".into(),
        Video::Connected(Some(Route::Udp)) => "Connected over UDP".into(),
        Video::Connected(Some(Route::Tcp)) => "Connected over TCP".into(),
        Video::NotReached(why) if why.is_empty() => "Can't reach the video. Trying again".into(),
        Video::NotReached(why) => format!("Can't reach the video. Trying again ({why})"),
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
    use crate::event;

    fn now() -> Now {
        let whole = r#"{"me":{"code":"ANA","name":"Ana","picture":null,"status":"MEMBER"},"rooms":[],"inside":{"room":"SOFA","seat":{"status":"in"},
            "view":{"free":5,"seats":{"total":20,"taken":2,"waiting":1},
              "streams":[{"kind":"screen","code":"BIA","name":"Bia","picture":null,"since":"2026-12-26T10:00:00Z",
                "settings":{"quality":"1080p","mode":"smooth"}}],
              "watching":[{"code":"ANA","sharerCode":"BIA","kind":"screen"}],
              "here":[{"code":"ANA","name":"Ana","picture":null,"since":"2026-12-26T09:00:00Z"},
                {"code":"BIA","name":"Bia","picture":null,"since":"2026-12-26T09:01:00Z"}]}}}"#;
        Now::default().after(event::read("snapshot", whole).unwrap().unwrap())
    }

    #[test]
    fn the_room_reads_in_plain_words() {
        let now = now();
        assert_eq!(
            (me_line(&now), seat_line(&now)),
            ("Ana".into(), "In the room".into())
        );
        assert_eq!(people_line(&now), "2 of 20 seats taken, 1 waiting\nAna\nBia");
        assert_eq!(streams_line(&now), "Bia: screen, 1080p, smooth, watched by Ana");
    }

    #[test]
    fn a_lost_connection_says_the_room_is_out_of_date() {
        let cut = Now {
            link: Link::Cut,
            ..now()
        };
        assert_eq!(link_line(cut.link), "Connection lost. Trying again");
        assert!(people_line(&cut).starts_with("Out of date\n"));
        assert!(streams_line(&cut).starts_with("Out of date\n"));
    }

    #[test]
    fn someone_who_is_not_a_member_reads_as_such() {
        let mut now = now();
        now.me.as_mut().unwrap().access = Access::Pending;
        now.room = None;
        assert_eq!(me_line(&now), "Ana, waiting to be let in");
        assert_eq!(people_line(&now), "Unknown");
        assert_eq!(me_line(&Now::signed_out(true)), "No one yet");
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
            "Can't reach the video. Trying again (refused)"
        );
        assert_eq!(
            video_line(&Video::NotReached(String::new())),
            "Can't reach the video. Trying again"
        );
    }

    #[test]
    fn the_token_is_never_shown() {
        let shown = without_token("ws://localhost/rtc?access_token=ey.secret failed", "ey.secret");
        assert_eq!(shown, "ws://localhost/rtc?access_token=[token] failed");
        assert_eq!(without_token("failed", ""), "failed");
    }
}
