//! Xovê while its window is closed: what its icon says, what closing means, and what's worth a word.
use crate::{
    now::{Access, Now, Opening},
    room::Code,
    rooms::{MyRoom, Role},
};
use std::time::{Duration, SystemTime};

/// What the icon shows. Of several that hold at once, only the first of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sign {
    /// My screen or my camera goes out.
    Live,
    /// This version can't be used any more.
    Update,
    /// Nobody is signed in, or "Is this you?" waits.
    SignedOut,
    /// Something changed what I may do in a room.
    Notice,
    /// I have a seat in a room.
    InRoom,
    #[default]
    Out,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    pub live: bool,
    pub update: bool,
    pub signed_out: bool,
    pub notice: bool,
    pub in_room: bool,
}

impl Holds {
    pub fn sign(self) -> Sign {
        match self {
            Self { live: true, .. } => Sign::Live,
            Self { update: true, .. } => Sign::Update,
            Self { signed_out: true, .. } => Sign::SignedOut,
            Self { notice: true, .. } => Sign::Notice,
            Self { in_room: true, .. } => Sign::InRoom,
            _ => Sign::Out,
        }
    }
}

/// Nothing new arrives until the person says who they are.
pub fn is_signed_out(now: &Now) -> bool {
    matches!(now.opening(), Opening::SignedOut | Opening::WhoIsIt)
}

/// The room I'm in, as one of mine.
pub fn room_of(now: &Now) -> Option<&MyRoom> {
    let mine = now.mine()?;
    now.rooms.iter().find(|room| room.code == *mine)
}

/// What goes out of this PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sends {
    pub microphone: bool,
    pub screen: bool,
    pub camera: bool,
}

impl Sends {
    pub fn is_live(self) -> bool {
        self.screen || self.camera
    }

    pub fn any(self) -> bool {
        self.is_live() || self.microphone
    }
}

/// What the × of the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// Xovê ends, and what goes out with it.
    Exits,
    /// Xovê stays in the tray.
    Stays { leaves: bool, says: Option<Says> },
}

/// What Windows says when the window closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    /// Xovê is still running. With a room when I left one.
    Running,
    /// I'm still in the room, with my microphone on.
    StillIn,
    /// I still share. This one is said every time.
    StillSharing,
}

/// What was said already, on this PC. Each is said once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub running: bool,
    pub still_in: bool,
}

/// Only watching, I leave the room, and the seat is free at once. With something of mine going out I stay. So does my
/// place in a queue, or a seat that's held for me, go: nobody is here to take it.
pub fn closing(to_tray: bool, now: &Now, sends: Sends, said: Said) -> Closing {
    if !to_tray {
        return Closing::Exits;
    }
    let (leaves, says) = if sends.is_live() {
        (false, Some(Says::StillSharing))
    } else if sends.any() {
        (false, (!said.still_in).then_some(Says::StillIn))
    } else {
        (now.wants.is_some(), (!said.running).then_some(Says::Running))
    };
    Closing::Stays { leaves, says }
}

/// Something that changed what I may do in a room while the window was closed. What an admin or a moderator does to me
/// goes here too, once it's there: a time-out, a ban or a restriction is one more of these, with its words in `title` and
/// `line`, and the icon, the menu and the rest follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Role { room: Code, name: String, role: Role },
}

impl Notice {
    /// The room it's about, which its row opens.
    pub fn room(&self) -> &Code {
        match self {
            Self::Role { room, .. } => room,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Self::Role { name, .. } => format!("New role in {name}"),
        }
    }

    pub fn line(&self) -> String {
        match self {
            Self::Role { role, .. } => format!("You are now {}", a(*role)),
        }
    }
}

fn a(role: Role) -> &'static str {
    match role {
        Role::Owner => "the owner",
        Role::Moderator => "a moderator",
        Role::Member => "a member",
    }
}

/// Finds what's worth a notice in what the app hears. Only the last one is kept, until Xovê is opened.
#[derive(Debug, Default)]
pub struct Notices {
    /// Whose rooms they were, and my role in each.
    last: Option<(Code, Vec<(Code, Role)>)>,
    notice: Option<Notice>,
}

impl Notices {
    /// `is_open`: the window shows it itself.
    pub fn hear(&mut self, now: &Now, is_open: bool) {
        let Some(me) = now.me.as_ref().filter(|me| me.access == Access::Member) else {
            if is_signed_out(now) {
                *self = Self::default();
            }
            return;
        };
        // Until the first full picture, none of them is known.
        if !now.loaded {
            return;
        }
        let roles = |rooms: &[MyRoom]| rooms.iter().map(|room| (room.code.clone(), room.role)).collect();
        let last = self.last.replace((me.code.clone(), roles(&now.rooms)));
        let last = last.filter(|(whose, _)| *whose == me.code);
        for (code, was) in last.into_iter().flat_map(|(_, roles)| roles) {
            let Some(room) = now.rooms.iter().find(|room| room.code == code) else {
                // It isn't mine any more, so there's nothing to open.
                self.notice = self.notice.take().filter(|notice| *notice.room() != code);
                continue;
            };
            if room.role != was {
                self.notice = Some(Notice::Role {
                    room: code,
                    name: room.name.clone(),
                    role: room.role,
                });
            }
        }
        if is_open {
            self.notice = None;
        }
    }

    pub fn opened(&mut self) {
        self.notice = None;
    }

    pub fn latest(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }
}

/// After this long with the window closed "Is this you?" comes first. Starting with Windows, or running in the tray, isn't
/// being here: a PC that others use would stay signed in for ever.
pub const AWAY: Duration = Duration::from_hours(3 * 24);

/// How long until it's asked, by when the window was last open. None: it never was, or that isn't known, and only the
/// API asks. A clock that was put back counts from now.
pub fn asks_in(seen: Option<SystemTime>, now: SystemTime) -> Option<Duration> {
    seen.map(|seen| AWAY.saturating_sub(now.duration_since(seen).unwrap_or_default()))
}

/// What the icon says with the mouse on it, and to a screen reader.
pub fn tip(sign: Sign, room: Option<&str>) -> String {
    let what = match sign {
        Sign::Live => "sharing",
        Sign::Update => return "Xovê, update needed".into(),
        Sign::SignedOut => return "Xovê, signed out".into(),
        Sign::Notice => return "Xovê, important notice".into(),
        Sign::InRoom => "in",
        Sign::Out => return "Xovê".into(),
    };
    match (sign, room) {
        (Sign::InRoom, Some(room)) => format!("Xovê, {what} {room}"),
        (Sign::InRoom, None) => "Xovê, in a room".into(),
        (_, Some(room)) => format!("Xovê, {what} in {room}"),
        (_, None) => format!("Xovê, {what}"),
    }
}

/// The line under the room's name in the menu: what goes out, or what I watch.
pub fn does(now: &Now, sends: Sends) -> String {
    if sends.screen && sends.camera {
        // The menu has no room for more.
        return "Sharing screen and camera".into();
    }
    if sends.is_live() {
        return format!("Sharing {}", goes_out(sends));
    }
    let me = now.me.as_ref().map(|me| &me.code);
    let watched = now.room.as_ref().and_then(|room| {
        let mine = room.watching.iter().find(|watch| Some(&watch.code) == me)?;
        room.name_of(&mine.sharer_code)
    });
    watched.map_or("Hanging around".into(), |name| format!("Watching {name}"))
}

fn goes_out(sends: Sends) -> &'static str {
    match (sends.screen, sends.camera) {
        (true, true) => "your screen and camera",
        (false, true) => "your camera",
        _ => "your screen",
    }
}

impl Says {
    /// A title and a line. `room`: the one I was in until now, or `waited` for.
    pub fn words(self, room: Option<&str>, waited: bool, sends: Sends) -> [String; 2] {
        let in_tray = "Xovê is in the tray.";
        match self {
            Self::Running => [
                "Xovê is still running".into(),
                match room {
                    Some(room) if waited => format!("You left the queue for {room}. {in_tray}"),
                    Some(room) => format!("You left {room}. {in_tray}"),
                    None => in_tray.into(),
                },
            ],
            Self::StillIn => [
                format!("You are still in {}", room.unwrap_or("the room")),
                format!("Your microphone is on. {in_tray}"),
            ],
            Self::StillSharing => [
                format!("You are still sharing {}", goes_out(sends)),
                format!("In {}, with Xovê closed.", room.unwrap_or("the room")),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::Seat;
    use serde_json::json;

    fn room(code: &str, role: &str) -> MyRoom {
        serde_json::from_value(json!({ "code": code, "name": format!("Room {code}"), "picture": null, "role": role, "people": 1, "live": false })).unwrap()
    }

    fn signed_in(rooms: Vec<MyRoom>) -> Now {
        let me = json!({ "code": "ME", "name": "Hugo", "picture": null, "status": "MEMBER" });
        Now {
            me: Some(serde_json::from_value(me).unwrap()),
            link: crate::now::Link::Live,
            loaded: true,
            rooms,
            ..Now::default()
        }
    }

    fn inside() -> Now {
        Now {
            wants: Some("A".into()),
            at: Some("A".into()),
            seat: Seat::In,
            ..signed_in(vec![room("A", "MEMBER")])
        }
    }

    const MIC: Sends = Sends {
        microphone: true,
        screen: false,
        camera: false,
    };
    const ALL_SAID: Said = Said {
        running: true,
        still_in: true,
    };

    #[test]
    fn of_several_states_the_first_one_shows() {
        let mut holds = Holds {
            live: true,
            update: true,
            signed_out: true,
            notice: true,
            in_room: true,
        };
        assert_eq!(holds.sign(), Sign::Live);
        holds.live = false;
        assert_eq!(holds.sign(), Sign::Update);
        holds.update = false;
        assert_eq!(holds.sign(), Sign::SignedOut);
        holds.signed_out = false;
        assert_eq!(holds.sign(), Sign::Notice);
        holds.notice = false;
        assert_eq!(holds.sign(), Sign::InRoom);
        holds.in_room = false;
        assert_eq!(holds.sign(), Sign::Out);
    }

    #[test]
    fn closing_leaves_the_room_only_when_nothing_of_mine_goes_out() {
        let stays = |leaves, says| Closing::Stays { leaves, says };
        let close = |sends| closing(true, &inside(), sends, Said::default());
        assert_eq!(close(Sends::default()), stays(true, Some(Says::Running)));
        assert_eq!(close(MIC), stays(false, Some(Says::StillIn)));
        for (screen, camera) in [(true, false), (false, true)] {
            let sends = Sends {
                screen,
                camera,
                ..Sends::default()
            };
            assert_eq!(close(sends), stays(false, Some(Says::StillSharing)));
        }
        let nowhere = signed_in(vec![]);
        let close = closing(true, &nowhere, Sends::default(), Said::default());
        assert_eq!(close, stays(false, Some(Says::Running)));
    }

    #[test]
    fn a_place_in_a_queue_goes_too() {
        let waits = Now {
            seat: Seat::Waiting { place: 2 },
            ..inside()
        };
        let closes = closing(true, &waits, Sends::default(), ALL_SAID);
        assert_eq!(
            closes,
            Closing::Stays {
                leaves: true,
                says: None
            }
        );
    }

    #[test]
    fn its_said_once_and_every_time_while_i_share() {
        let says = |sends| closing(true, &inside(), sends, ALL_SAID);
        let stays = |leaves, says| Closing::Stays { leaves, says };
        assert_eq!(says(Sends::default()), stays(true, None));
        assert_eq!(says(MIC), stays(false, None));
        let sends = Sends { screen: true, ..MIC };
        assert_eq!(says(sends), stays(false, Some(Says::StillSharing)));
    }

    #[test]
    fn without_the_tray_closing_exits() {
        let sends = Sends { screen: true, ..MIC };
        for sends in [Sends::default(), MIC, sends] {
            assert_eq!(closing(false, &inside(), sends, Said::default()), Closing::Exits);
        }
    }

    #[test]
    fn a_new_role_is_a_notice_until_xove_is_opened() {
        let mut notices = Notices::default();
        notices.hear(&signed_in(vec![room("A", "MEMBER")]), false);
        assert_eq!(notices.latest(), None, "what was known from the start is no news");
        notices.hear(
            &signed_in(vec![room("A", "MODERATOR"), room("B", "OWNER")]),
            false,
        );
        let notice = notices.latest().unwrap();
        assert_eq!(
            (notice.title(), notice.line()),
            (
                "New role in Room A".to_owned(),
                "You are now a moderator".to_owned()
            )
        );
        // The rest of the news changes nothing.
        notices.hear(
            &signed_in(vec![room("A", "MODERATOR"), room("B", "OWNER")]),
            false,
        );
        assert!(notices.latest().is_some());
        notices.opened();
        assert_eq!(notices.latest(), None);
    }

    #[test]
    fn with_the_window_open_nothing_is_a_notice() {
        let mut notices = Notices::default();
        notices.hear(&signed_in(vec![room("A", "MEMBER")]), true);
        notices.hear(&signed_in(vec![room("A", "OWNER")]), true);
        assert_eq!(notices.latest(), None);
        notices.hear(&signed_in(vec![room("A", "OWNER")]), false);
        assert_eq!(notices.latest(), None, "nor later");
    }

    #[test]
    fn a_notice_goes_with_its_room_and_with_who_was_signed_in() {
        let mut notices = Notices::default();
        let told = |notices: &mut Notices| {
            notices.hear(&signed_in(vec![room("A", "MEMBER")]), false);
            notices.hear(&signed_in(vec![room("A", "MODERATOR")]), false);
            assert!(notices.latest().is_some());
        };
        told(&mut notices);
        notices.hear(&signed_in(vec![]), false);
        assert_eq!(notices.latest(), None);
        told(&mut notices);
        notices.hear(&Now::signed_out(true), false);
        assert_eq!(notices.latest(), None);
        // Someone else's roles are no change of mine.
        notices.hear(&signed_in(vec![room("A", "MEMBER")]), false);
        let mut other = signed_in(vec![room("A", "OWNER")]);
        other.me.as_mut().unwrap().code = "OTHER".into();
        notices.hear(&other, false);
        assert_eq!(notices.latest(), None);
    }

    #[test]
    fn is_this_you_comes_three_days_after_the_window_was_last_open() {
        let day = Duration::from_hours(24);
        let then = SystemTime::UNIX_EPOCH + 100 * day;
        assert_eq!(asks_in(Some(then), then + day), Some(2 * day));
        assert_eq!(asks_in(Some(then), then + 3 * day), Some(Duration::ZERO));
        assert_eq!(asks_in(Some(then), then + 9 * day), Some(Duration::ZERO));
        assert_eq!(asks_in(None, then), None);
        assert_eq!(asks_in(Some(then), then - day), Some(AWAY));
    }

    #[test]
    fn the_icon_and_the_menu_say_where_i_am_and_what_goes_out() {
        assert_eq!(tip(Sign::InRoom, Some("Sofá")), "Xovê, in Sofá");
        assert_eq!(tip(Sign::Live, Some("Sofá")), "Xovê, sharing in Sofá");
        assert_eq!(tip(Sign::Out, None), "Xovê");
        let screen = Sends { screen: true, ..MIC };
        let mut now = inside();
        assert_eq!(does(&now, MIC), "Hanging around");
        let leo = json!({ "code": "LEO", "name": "Leo", "picture": null, "since": "2026-12-31T00:00:00Z" });
        let watch = json!({ "code": "ME", "sharerCode": "LEO", "kind": "screen" });
        let room = json!({ "streams": [], "free": 4, "watching": [watch], "here": [leo] });
        now.room = Some(serde_json::from_value(room).unwrap());
        assert_eq!(does(&now, MIC), "Watching Leo");
        assert_eq!(does(&now, screen), "Sharing your screen");
    }

    #[test]
    fn windows_says_where_i_was_and_what_still_goes_out() {
        let screen = Sends { screen: true, ..MIC };
        assert_eq!(
            Says::Running.words(Some("Sofá"), false, MIC),
            ["Xovê is still running", "You left Sofá. Xovê is in the tray."]
        );
        assert_eq!(Says::Running.words(None, false, MIC)[1], "Xovê is in the tray.");
        assert_eq!(
            Says::Running.words(Some("Sofá"), true, MIC)[1],
            "You left the queue for Sofá. Xovê is in the tray."
        );
        assert_eq!(
            Says::StillIn.words(Some("Sofá"), false, MIC),
            [
                "You are still in Sofá",
                "Your microphone is on. Xovê is in the tray."
            ]
        );
        assert_eq!(
            Says::StillSharing.words(Some("Sofá"), false, screen),
            ["You are still sharing your screen", "In Sofá, with Xovê closed."]
        );
    }
}
