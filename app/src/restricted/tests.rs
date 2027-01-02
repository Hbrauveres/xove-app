//! What a restricted room is in the window, for its people.
use super::*;
use crate::{
    Sharing, Watching,
    pictures::Pictures,
    room::tests::{Watched, now as room_of},
    rooms::{
        row,
        tests::{press, room, window},
    },
};
use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use serde_json::json;
use slint::{ComponentHandle, Global};
use std::time::Duration;
use xove_core::{
    now::{Now, Seat},
    rooms::MyRoom,
};

const UNTIL: &str = "2027-01-08T21:13:00Z";

pub fn at() -> When {
    ("2027-01-01T21:13:00Z".parse().unwrap(), 0)
}

pub fn kept(kind: &str, until: Option<&str>, reason: Option<&str>) -> Restriction {
    serde_json::from_value(json!({ "kind": kind, "until": until, "reason": reason })).unwrap()
}

fn kept_from(kind: &str) -> RailRoom {
    shown(
        plain(),
        Some(&kept(kind, Some(UNTIL), Some("A stolen film"))),
        at(),
    )
}

fn plain() -> RailRoom {
    RailRoom {
        code: "SOFA".into(),
        name: "Sofá".into(),
        letters: "So".into(),
        ..RailRoom::default()
    }
}

fn off(window: &crate::AppWindow, name: &str) -> bool {
    let all = ElementHandle::find_by_accessible_label(window, name);
    let all: Vec<_> = all.map(|one| one.accessible_enabled() == Some(false)).collect();
    assert!(!all.is_empty(), "{name}");
    all.iter().all(|off| *off)
}

fn restricted(now: &mut Now, kind: &str) {
    now.rooms[0].restriction = Some(kept(kind, None, None));
}

#[test]
fn a_restriction_says_what_until_when_and_why() {
    let row = kept_from("people");
    assert_eq!(row.kept, RoomKept::People);
    assert_eq!(row.kept_says, "No new people until January 8 at 21:13");
    assert_eq!(row.kept_until, "Until January 8 at 21:13");
    assert_eq!((row.kept_why.as_str(), row.kept_ends), ("A stolen film", true));
    let for_good = shown(RailRoom::default(), Some(&kept("closed", None, None)), at());
    assert_eq!(for_good.kept_says, "Closed until it's lifted");
    assert_eq!(for_good.kept_until, "Until it's lifted");
    assert!(!for_good.kept_ends);
    let over = kept("closed", Some("2027-01-01T21:13:00Z"), None);
    assert_eq!(
        shown(RailRoom::default(), Some(&over), at()).kept,
        RoomKept::Nothing
    );
}

#[test]
fn a_closed_room_is_offline_for_home_and_the_rail() {
    let row_of = |room: &MyRoom| row(room, &Now::default(), &Pictures::default());
    let mut mine = MyRoom {
        live: true,
        people: 4,
        ..room("SOFA")
    };
    assert!(row_of(&mine).live);
    mine.restriction = Some(kept("sharing", None, None));
    assert_eq!(row_of(&mine).people, 4, "its people are still there");
    mine.restriction = Some(kept("closed", None, None));
    let row = row_of(&mine);
    assert_eq!((row.live, row.people, row.kept), (false, 0, RoomKept::Closed));
}

#[test]
fn the_stage_says_why_nobody_can_share_and_has_nothing_to_start_one() {
    let room = Watched::new();
    let sharing = Sharing::get(&room.window);
    sharing.set_can(true);
    let mut now = room_of("", &["BIA"]);
    room.show(&now);
    assert!(room.says("Share a screen or a camera to start"));
    restricted(&mut now, "sharing");
    room.window.set_open_room(kept_from("sharing"));
    sharing.set_no_sharing("No sharing until January 8 at 21:13".into());
    room.show(&now);
    for words in [
        "No sharing in Sofá",
        "Until January 8 at 21:13",
        "Reason: A stolen film",
    ] {
        assert!(room.says(words), "{words}");
    }
    assert!(!room.says("Only Xovê can lift it."), "that's for its owner");
    assert!(!room.says("Share a screen or a camera to start"));
    assert_eq!(sharing.get_why_not(), "No sharing until January 8 at 21:13");
    assert!(sharing.get_kept_from());
    room.window.set_may_settings(true);
    room.show(&now);
    assert!(room.says("Only Xovê can lift it."));
}

#[test]
fn a_room_with_no_new_people_says_it_over_them_and_invites_nobody() {
    let room = Watched::new();
    let mut now = room_of("BIA screen", &["BIA"]);
    room.show(&now);
    assert!(!off(&room.window, "Invite people"));
    restricted(&mut now, "people");
    room.window.set_open_room(kept_from("people"));
    room.show(&now);
    assert!(room.says("No new people. Until January 8 at 21:13. Reason: A stolen film"));
    assert!(room.says("Bia's screen"), "what goes on there goes on");
    assert!(off(&room.window, "Invite people"));
}

#[test]
fn a_closed_room_has_nobody_and_no_way_in() {
    let room = Watched::new();
    let mut now = room_of("BIA screen", &["BIA"]);
    (now.seat, now.at, now.wants, now.room) = (Seat::Out, None, None, None);
    room.look(&mut now, "BIA screen", &["BIA"], [20, 0]);
    assert!(room.says("Join room"));
    restricted(&mut now, "closed");
    room.window.set_open_room(kept_from("closed"));
    room.show(&now);
    for words in [
        "Sofá is closed",
        "Until January 8 at 21:13",
        "Reason: A stolen film",
    ] {
        assert!(room.says(words), "{words}");
    }
    for words in [
        "Join room",
        "Bia, live",
        "In This Room",
        "Snooping",
        "Invite people",
    ] {
        assert!(!room.says(words), "{words}");
    }
    let watching = Watching::get(&room.window);
    assert_eq!(watching.get_stand(), crate::RoomStand::Closed);
    // Lifted, it's as any other.
    now.rooms[0].restriction = None;
    room.window.set_open_room(plain());
    room.look(&mut now, "", &[], [20, 0]);
    assert!(room.says("Join room"));
}

#[test]
fn the_rooms_menu_invites_nobody_and_restricts_only_for_who_looks_after_xove() {
    let there = window();
    there.set_open("SOFA".into());
    there.set_may_invite(true);
    let opens = |room: RailRoom| {
        there.set_open_room(room);
        press(&there, "Sofá, room menu");
        mock_elapsed_time(Duration::from_millis(400));
        let has = |name: &str| {
            ElementHandle::find_by_accessible_label(&there, name)
                .next()
                .is_some()
        };
        let all = [
            "Restrict room",
            "Change the restriction",
            "Lift the restriction",
            "No new people",
        ]
        .map(has);
        press(&there, "Sofá, room menu");
        mock_elapsed_time(Duration::from_millis(400));
        all
    };
    let admin = |room: RailRoom| RailRoom { admin: true, ..room };
    assert_eq!(opens(plain()), [false; 4]);
    assert_eq!(opens(admin(plain())), [true, false, false, false]);
    assert_eq!(opens(admin(kept_from("people")))[..3], [false, true, true]);
}

#[test]
fn nobody_is_invited_or_let_in_while_a_room_takes_nobody_new() {
    let there = window();
    there.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
    let settle = || (0..6).for_each(|_| mock_elapsed_time(Duration::from_millis(200)));
    let has = |name: &str| {
        ElementHandle::find_by_accessible_label(&there, name)
            .next()
            .is_some()
    };
    let open = |kind: &str| {
        there.set_open_room(if kind.is_empty() { plain() } else { kept_from(kind) });
        settle();
    };
    there.set_open("SOFA".into());
    there.set_may_invite(true);
    open("");
    press(&there, "Sofá, room menu");
    settle();
    press(&there, "Invite people");
    settle();
    assert!(has("Create and copy a link"));
    open("people");
    assert!(!has("Create and copy a link"), "what was open about one goes");
    crate::invites::tests::sample(&there, false, None);
    crate::Invites::get(&there).set_known(true);
    crate::RoomSettings::get(&there).set_page(crate::SettingsPage::Invites);
    settle();
    assert!(off(&there, "Create invite"));
    open("sharing");
    assert!(!off(&there, "Create invite"), "people still join");
}
