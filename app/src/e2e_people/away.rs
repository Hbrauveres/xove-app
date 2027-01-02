//! Who belongs to the room and isn't in it, as the last part of the people's list.
use super::*;
use i_slint_backend_testing::{MotionPreference, set_motion_preference};

/// Hugo is me.
const BELONG: [(&str, &str); 6] = [
    ("Hugo", "MEMBER"),
    ("Bia", "MEMBER"),
    ("Nina", "MEMBER"),
    ("Ana", "MEMBER"),
    ("Leo", "MODERATOR"),
    ("Zoe", "OWNER"),
];

/// These are in the room now.
fn are_in(now: &mut Now, streams: &str, people: &[&str]) {
    now.room = room::tests::now(streams, people).room;
}

impl There {
    /// Everyone who belongs to it is read again.
    fn belong(&self, now: &mut Now, all: &[(&'static str, &'static str)]) {
        let before = self.away();
        *self.members.lock().unwrap() = all.to_vec();
        now.members_news += 1;
        self.show(now);
        let changed = (0..300).any(|_| {
            (self.hear.borrow_mut())();
            self.show(now);
            std::thread::sleep(Duration::from_millis(5));
            self.away() != before
        });
        assert!(changed, "the members were read");
    }

    fn away(&self) -> Vec<String> {
        self.watching()
            .get_away()
            .iter()
            .map(|one| one.name.into())
            .collect()
    }
}

#[test]
fn who_belongs_to_the_room_and_isnt_in_it_is_the_last_part_of_the_list() {
    let room = There::new();
    let mut now = now("BIA screen", &["BIA"]);
    room.show(&now);
    assert!(!room.says("Not here"), "nothing is said before it's known");
    room.belong(&mut now, &BELONG);
    assert_eq!(room.away(), ["Zoe", "Leo", "Ana", "Nina"]);
    assert!(room.says("Not here") && room.says("Nina"));
    let role = find(&room.window, "Leo").unwrap().accessible_description();
    assert_eq!(role.unwrap(), "Moderator");

    // Whoever comes in goes up, and whoever leaves goes down.
    are_in(&mut now, "BIA screen", &["BIA", "LEO"]);
    room.show(&now);
    assert_eq!(room.away(), ["Zoe", "Ana", "Nina"]);
    are_in(&mut now, "", &["LEO"]);
    room.show(&now);
    assert_eq!(room.away(), ["Zoe", "Ana", "Bia", "Nina"]);

    // From outside too, without me.
    let mut now = out();
    room.look(&mut now, "", &["BIA"], [20, 0]);
    room.belong(&mut now, &BELONG[..5]);
    assert_eq!(room.away(), ["Leo", "Ana", "Nina"]);
    room.belong(&mut now, &BELONG[..2]);
    assert!(room.away().is_empty() && !room.says("Not here"));
}

#[test]
fn the_title_folds_who_isnt_here_and_the_folded_column_never_has_them() {
    let room = There::new();
    let mut now = now("", &["BIA"]);
    room.belong(&mut now, &BELONG);
    press(&room.window, "Not here");
    settle();
    assert!(!room.says("Nina") && room.says("Not here"));
    assert!(room.watching().get_away_folded());
    press(&room.window, "Not here");
    settle();
    assert!(room.says("Nina"));
    room.watching().invoke_set_folded(true);
    settle();
    assert!(room.says("Bia") && !room.says("Nina") && !room.says("Not here"));
}

#[test]
fn the_menu_of_who_isnt_here_has_nothing_to_hear() {
    let room = There::new();
    let mut now = now("", &["BIA"]);
    room.belong(&mut now, &BELONG);
    click(&room.window, "Nina", PointerEventButton::Right);
    assert!(room.says("View profile") && !room.says("Nina's volume") && !room.says("Mute Nina for me"));
    // They come in while it's open.
    are_in(&mut now, "", &["BIA", "NINA"]);
    room.show(&now);
    assert!(room.says("Nina's volume") && room.says("View profile"));
    are_in(&mut now, "", &["BIA"]);
    room.show(&now);
    assert!(room.says("View profile") && !room.says("Nina's volume"));
    // Out of the room for good.
    room.belong(&mut now, &BELONG[..2]);
    assert!(!room.says("View profile"));
}

#[test]
fn people_glide_from_one_part_of_the_list_to_another() {
    let room = There::new();
    let mut now = now("", &["BIA"]);
    room.belong(&mut now, &BELONG);
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(&room.window).set_still(false);
    let at = |name: &str| place(&room.window, name)[1];
    let (was, title) = (at("Nina"), at("Not here"));
    are_in(&mut now, "", &["BIA", "NINA"]);
    room.inside.show(&room.window, &now, &Pictures::default());
    mock_elapsed_time(Duration::from_millis(1));
    slint::platform::update_timers_and_animations();
    assert!(
        (at("Nina") - was).abs() < 20.0,
        "it began at {} and not {was}",
        at("Nina")
    );
    assert!((at("Not here") - title).abs() < 20.0);
    crate::e2e_stage::rests();
    let (now_at, title_at) = (at("Nina"), at("Not here"));
    assert!(
        now_at < was && now_at < title_at && title_at > title,
        "{now_at} {title_at} from {was} {title}"
    );
    let rests = at("Nina");
    settle();
    assert_eq!(at("Nina"), rests);
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn in_a_closed_room_everyone_isnt_here() {
    let room = There::new();
    let mut now = now("BIA screen", &["BIA", "LEO"]);
    room.belong(&mut now, &BELONG);
    now.rooms[0].restriction = Some(crate::restricted::tests::kept("closed", None, None));
    (now.room, now.seat, now.wants, now.at) = (None, Seat::Out, None, None);
    room.show(&now);
    assert_eq!(room.away(), ["Zoe", "Leo", "Ana", "Bia", "Nina"]);
    assert!(room.says("Not here") && !room.says("In this room") && !room.says("Invite people"));
    let gap = place(&room.window, "Zoe")[1] - place(&room.window, "Not here")[1];
    assert!(gap > 0.0 && gap < 60.0, "the title is the list's first: {gap}");
    press(&room.window, "Not here");
    settle();
    assert!(!room.says("Zoe"));
}
