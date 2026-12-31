//! Who's watching: the faces in the name of the stream that's alone on the stage, and the list of their names.
use crate::{
    Watching,
    e2e_stage::{at, down, goes, key, middle, rests, ring, room, shows, up},
    room::tests::{Watched, now, place, settle},
    rooms::tests::press,
};
use i_slint_backend_testing::{
    ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    Global, Model,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::time::Duration;
use xove_core::{now::Now, room::Watch};

const PEOPLE: [&str; 12] = [
    "BIA", "LEO", "RAFA", "NINA", "DAVI", "GIL", "ANA", "CAIO", "LIA", "THEO", "IVO", "EVA",
];

/// Bia shares her screen, and Leo his camera. So many of the others watch Bia, and so do I.
fn watched(others: usize) -> Now {
    let mut now = now("BIA screen,LEO camera", &PEOPLE);
    let watch = |code: &&str| Watch {
        code: (*code).into(),
        sharer_code: "BIA".into(),
        kind: xove_core::room::Kind::Screen,
    };
    now.room.as_mut().unwrap().watching = PEOPLE[2..].iter().take(others).map(watch).collect();
    now
}

fn with(others: usize) -> Watched {
    let room = room("BIA screen,LEO camera", &PEOPLE);
    room.show(&watched(others));
    // The name shows with the mouse on the stage.
    goes(&room, [700.0, 350.0]);
    settle();
    room
}

/// What a screen reader hears of the faces.
fn says(room: &Watched) -> Option<String> {
    faces(room).map(|one| one.accessible_label().unwrap().to_string())
}

fn faces(room: &Watched) -> Option<ElementHandle> {
    let all = ElementQuery::from_root(&room.window)
        .match_predicate(|one| {
            one.accessible_label()
                .is_some_and(|label| label.contains(" watching: "))
        })
        .find_all();
    all.into_iter().next()
}

/// The middle of the first face.
fn first_face(room: &Watched) -> [f32; 2] {
    let faces = faces(room).unwrap();
    let (there, size) = (faces.absolute_position(), faces.size());
    [there.x + size.width - 5.0, there.y + size.height / 2.0]
}

/// The faces that show, from the left.
fn shown(room: &Watched) -> usize {
    let there = faces(room).unwrap();
    let inside = there.query_descendants().match_inherits("WatcherFace").find_all();
    inside.iter().filter(|one| one.computed_opacity() > 0.5).count()
}

fn listed(room: &Watched) -> Option<[f32; 4]> {
    let list = ElementQuery::from_root(&room.window)
        .match_inherits("WatchersList")
        .find_all();
    let open = list.into_iter().find(|one| one.computed_opacity() > 0.5)?;
    let (there, size) = (open.absolute_position(), open.size());
    Some([there.x, there.y, size.width, size.height])
}

#[test]
fn up_to_five_everyone_has_their_face_and_with_more_four_do() {
    let room = Watched::new();
    for (others, faces) in [(0, 1), (3, 4), (4, 5), (5, 4), (9, 4)] {
        room.show(&watched(others));
        settle();
        settle();
        goes(&room, [700.0 + others as f32, 350.0]);
        settle();
        assert_eq!(shown(&room), faces, "{others} and me");
        let says = says(&room).unwrap();
        assert!(
            says.starts_with(&format!("{} watching: Hugo", others + 1)),
            "{says}"
        );
    }
    let said = says(&room).unwrap();
    assert_eq!(
        said,
        "10 watching: Hugo, Rafa, Nina, Davi, Gil, Ana, Caio, Lia, Theo, Ivo"
    );
}

#[test]
fn the_list_comes_with_the_mouse_on_the_faces_and_stays_on_the_way_to_it_and_in_it() {
    let room = with(6);
    assert_eq!(listed(&room), None);
    let faces = first_face(&room);
    goes(&room, faces);
    settle();
    let list = listed(&room).unwrap();
    assert!(shows(&room, "Nina") && shows(&room, "Hugo"));
    assert!(list[1] > faces[1], "under them");
    // Between the two, and then on it, for as long as I read it.
    goes(&room, [faces[0], list[1] - 2.0]);
    settle();
    assert_eq!(listed(&room), Some(list));
    goes(&room, middle(list));
    rests();
    rests();
    assert_eq!(listed(&room), Some(list));
    goes(&room, [list[0] + list[2] + 60.0, list[1] + list[3] + 10.0]);
    settle();
    assert_eq!(listed(&room), None);
}

#[test]
fn the_rest_of_the_name_opens_nothing() {
    let room = with(6);
    let [x, y] = first_face(&room);
    let whole = faces(&room).unwrap().size().width;
    goes(&room, [x - whole - 10.0, y]);
    settle();
    assert_eq!(listed(&room), None);
}

#[test]
fn everyone_is_in_the_list_and_what_doesnt_fit_scrolls_in_it() {
    let room = with(10);
    goes(&room, first_face(&room));
    settle();
    let [x, y, wide, tall] = listed(&room).unwrap();
    let there = || {
        ElementHandle::find_by_accessible_label(&room.window, "Eva")
            .next()
            .is_some()
    };
    assert!(!there(), "she's further down");
    let position = at([x + wide / 2.0, y + tall / 2.0]);
    let window = slint::ComponentHandle::window(&room.window);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -400.0,
    });
    settle();
    let last = place(&room.window, "Eva");
    assert!(last[1] + last[3] <= y + tall, "{last:?}");
}

#[test]
fn the_keyboard_opens_it_goes_down_it_and_escape_closes_only_it() {
    let room = with(10);
    let on_faces = |room: &Watched| {
        let faces = faces(room).unwrap();
        let (there, size) = (faces.absolute_position(), faces.size());
        ring(&room.window).is_some_and(|[x, y]| {
            x > there.x && x < there.x + size.width && (y - there.y - size.height / 2.0).abs() < 3.0
        })
    };
    assert!((0..60).any(|_| {
        key(&room, Key::Tab);
        faces(&room).is_some() && on_faces(&room)
    }));
    let [_, y, _, tall] = listed(&room).unwrap();
    for _ in 0..12 {
        key(&room, Key::DownArrow);
    }
    let last = place(&room.window, "Eva");
    assert!(last[1] + last[3] <= y + tall, "{last:?}");
    key(&room, Key::UpArrow);
    let up = place(&room.window, "Eva");
    assert!(up[1] > last[1]);
    key(&room, Key::Escape);
    assert_eq!(listed(&room), None);
    assert!(on_faces(&room), "the keyboard stays");
    key(&room, Key::Tab);
    assert!(!on_faces(&room));
    key(&room, Key::Backtab);
    assert!(listed(&room).is_some() == on_faces(&room));
}

#[test]
fn side_by_side_there_are_no_faces() {
    let room = with(6);
    press(&room.window, "Multiview");
    settle();
    settle();
    assert_eq!(says(&room), None);
}

#[test]
fn from_outside_nobody_is_told_who_watches() {
    let mut now = now("", &[]);
    (now.room, now.seat, now.at, now.wants) = (None, xove_core::now::Seat::Out, None, None);
    let room = Watched::new();
    room.look(&mut now, "BIA screen", &PEOPLE, [20, 0]);
    assert_eq!(says(&room), None);
}

#[test]
fn a_double_click_on_the_faces_is_the_stages() {
    let room = with(3);
    let there = first_face(&room);
    goes(&room, there);
    for _ in 0..2 {
        down(&room, there, PointerEventButton::Left);
        up(&room, there, PointerEventButton::Left);
    }
    settle();
    assert!(Watching::get(&room.window).get_filled());
}

#[test]
fn the_list_goes_with_the_stream_it_is_of() {
    let room = with(6);
    goes(&room, first_face(&room));
    settle();
    assert!(listed(&room).is_some());
    Watching::get(&room.window).invoke_pick("LEO camera".into());
    settle();
    settle();
    assert_eq!(listed(&room), None);
    // Back to her, with the mouse away, it doesn't come by itself.
    goes(&room, [900.0, 400.0]);
    Watching::get(&room.window).invoke_pick("BIA screen".into());
    settle();
    settle();
    assert_eq!(listed(&room), None);
}

#[test]
fn a_new_face_comes_little_by_little_and_the_others_stay() {
    let room = with(1);
    set_motion_preference(MotionPreference::NoPreference);
    let list = Watching::get(&room.window)
        .get_big()
        .row_data(0)
        .unwrap()
        .watchers;
    let before = faces(&room).unwrap().size().width;
    room.inside
        .show(&room.window, &watched(2), &crate::pictures::Pictures::default());
    for _ in 0..6 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
    let part = faces(&room).unwrap().size().width;
    settle();
    let after = faces(&room).unwrap().size().width;
    assert!(part > before && part < after, "{before} {part} {after}");
    assert_eq!(list.row_count(), 3, "it's the same list");
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn nobody_watching_my_own_leaves_the_keyboard_somewhere() {
    let room = Watched::new();
    let mut now = now("HUGO screen", &PEOPLE);
    now.room.as_mut().unwrap().watching = vec![Watch {
        code: "LEO".into(),
        sharer_code: "HUGO".into(),
        kind: xove_core::room::Kind::Screen,
    }];
    room.show(&now);
    settle();
    assert_eq!(says(&room).as_deref(), Some("1 watching: Leo"), "and not me");
    assert!((0..60).any(|_| {
        key(&room, Key::Tab);
        listed(&room).is_some()
    }));
    now.room.as_mut().unwrap().watching.clear();
    room.show(&now);
    settle();
    settle();
    assert_eq!((says(&room), listed(&room)), (None, None));
    key(&room, Key::Tab);
    assert!(ring(&room.window).is_some(), "it goes on from the stage");
}
