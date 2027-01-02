//! A room's settings, for each of the roles there are in it.
use super::*;
use crate::PersonAt;

const PEOPLE: [(&str, Role); 4] = [
    ("Ana", Role::Owner),
    ("Leo", Role::Moderator),
    ("Gil", Role::Moderator),
    ("Nina", Role::Member),
];

fn mine_is(role: Role) -> Xove {
    let xove = Xove::new(vec![mine("ONE", role)]);
    xove.goes("ONE", SettingsPage::None);
    xove.members(&PEOPLE);
    xove
}

fn opens(xove: &Xove, entry: &str) {
    xove.press("ONE, room menu");
    xove.press(entry);
}

#[test]
fn a_member_only_sees_who_belongs_to_it() {
    let xove = mine_is(Role::Member);
    xove.press("ONE, room menu");
    assert!(!xove.there("Room settings") && !xove.there("Invite people"));
    xove.press("Members");
    assert_eq!(xove.page(), SettingsPage::Members);
    assert!(xove.there("Ana") && xove.there("Nina's role: Member"));
    for one in [
        "General",
        "Invites",
        "Bans and time-outs",
        "Remove Nina",
        "Remove Leo",
        "Remove Ana",
    ] {
        assert!(!xove.there(one), "{one}");
    }
    assert!(xove.off("Nina's role: Member"), "it opens nothing");
}

#[test]
fn a_moderator_has_all_but_the_name_the_roles_and_its_end() {
    let xove = mine_is(Role::Moderator);
    opens(&xove, "Room settings");
    assert_eq!(xove.page(), SettingsPage::General);
    for one in [
        "Change the room's picture",
        "The room's description",
        "Ask to join",
        "Voice",
        "Members",
        "Invites",
        "Bans and time-outs",
    ] {
        assert!(xove.there(one), "{one}");
    }
    assert!(!xove.there("The room's name") && !xove.there("Delete the room"));
    xove.press("Members");
    assert!(xove.there("Remove Nina") && !xove.there("Remove Leo") && !xove.there("Remove Ana"));
    assert!(xove.off("Nina's role: Member"));
}

#[test]
fn the_owner_has_all_of_it() {
    let xove = mine_is(Role::Owner);
    opens(&xove, "Room settings");
    assert!(xove.there("The room's name") && xove.there("Delete the room"));
    xove.press("Members");
    assert!(xove.there("Remove Nina") && xove.there("Remove Leo") && !xove.there("Remove Ana"));
    assert!(!xove.off("Nina's role: Member") && xove.off("Ana's role: Owner"));
}

#[test]
fn a_role_that_changes_changes_the_page_that_is_open() {
    let xove = mine_is(Role::Owner);
    xove.goes("ONE", SettingsPage::General);
    xove.press("Delete the room");
    assert!(xove.there("Delete ONE?"));
    xove.news(|now| now.rooms[0].role = Role::Moderator);
    assert_eq!(xove.page(), SettingsPage::General, "it's still one of mine");
    assert!(!xove.there("Delete ONE?") && !xove.there("Delete the room"));
    assert!(!xove.there("The room's name"));

    for page in [
        SettingsPage::General,
        SettingsPage::Invites,
        SettingsPage::Bans,
        SettingsPage::Members,
    ] {
        xove.news(|now| now.rooms[0].role = Role::Moderator);
        xove.goes("ONE", page);
        xove.news(|now| now.rooms[0].role = Role::Member);
        assert_eq!(xove.page(), SettingsPage::Members, "from {page:?}");
        assert!(!xove.there("Invites") && !xove.there("Remove Nina"));
    }
    // And back, on the page where I am.
    xove.news(|now| now.rooms[0].role = Role::Owner);
    assert_eq!(xove.page(), SettingsPage::Members);
    assert!(xove.there("General") && xove.there("Remove Leo"));
    // Someone's role was being chosen.
    xove.press("Nina's role: Member");
    assert!(xove.there("Transfer ownership"));
    xove.news(|now| now.rooms[0].role = Role::Moderator);
    assert!(!xove.there("Transfer ownership"));
    // Out of it, there's nothing to go to.
    xove.news(|now| now.rooms.clear());
    assert_eq!(xove.page(), SettingsPage::None);
}

#[test]
fn a_right_click_on_a_row_opens_that_persons_menu() {
    let xove = mine_is(Role::Member);
    let settings = RoomSettings::get(&xove.window);
    settings.on_is_here(|code| code == "Nina");
    xove.goes("ONE", SettingsPage::Members);
    let at = PersonAt::get(&xove.window);
    for (who, is_here) in [("Nina", true), ("Leo", false)] {
        let row = all(&xove.window, who).last().unwrap();
        let (place, size) = (row.absolute_position(), row.size());
        let position = LogicalPosition::new(place.x + 200.0, place.y + size.height / 2.0);
        let button = PointerEventButton::Right;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            xove.window.window().dispatch_event(event);
        }
        settle();
        assert!(at.get_is_open() && at.get_person().name == who);
        assert!(xove.there("View profile") && !xove.there("Watch"));
        assert_eq!(xove.there(&format!("{who}'s volume")), is_here);
        xove.key(Key::Escape);
        assert!(!at.get_is_open());
    }
}
