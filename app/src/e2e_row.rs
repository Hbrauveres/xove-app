//! The room's row with more streams than fit in it: its piles, how it moves, and what becomes of a stream that waits in one.
use crate::{
    Rows, Watching,
    e2e_stage::{at, big, click, count, down, goes, is_on, key, middle, of, ring, room, tab_to, up},
    room::tests::{Watched, now, place, settle},
    rooms::tests::press,
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, LogicalSize, Model,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::time::Duration;

const PEOPLE: [&str; 11] = [
    "BIA", "LEO", "RAFA", "NINA", "DAVI", "GIL", "ANA", "CAIO", "LIA", "THEO", "IVO",
];
const LEFT: PointerEventButton = PointerEventButton::Left;

/// The screens of the first so many. Bia is on the stage, and the others are in the row.
fn sharing(count: usize) -> String {
    let all: Vec<_> = PEOPLE[..count]
        .iter()
        .map(|who| format!("{who} screen"))
        .collect();
    all.join(",")
}

fn with(count: usize) -> Watched {
    room(&sharing(count), &PEOPLE)
}

/// So long, a frame at a time.
fn pass(millis: u64) {
    for _ in 0..millis / 10 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
}

/// Who shows whole in the row, from the left.
fn row(room: &Watched) -> Vec<String> {
    let small = Watching::get(&room.window).get_small();
    let mut all: Vec<_> = small
        .iter()
        .filter_map(|one| {
            let name = format!(
                "Watch {}'s {}",
                one.name,
                if one.camera { "camera" } else { "screen" }
            );
            let piece = ElementHandle::find_by_accessible_label(&room.window, &name).next()?;
            let shows = piece.computed_opacity() > 0.5 && piece.size().width > 1.0;
            shows.then(|| (piece.absolute_position().x, one.name.to_string()))
        })
        .collect();
    all.sort_by(|one, other| one.0.total_cmp(&other.0));
    all.into_iter().map(|(_, name)| name).collect()
}

/// What each pile says, from the left, and where it is.
fn piles(room: &Watched) -> Vec<(String, [f32; 4])> {
    let mut all: Vec<_> = ElementQuery::from_root(&room.window)
        .match_predicate(|one| {
            one.accessible_role() == Some(AccessibleRole::Button)
                && one
                    .accessible_label()
                    .is_some_and(|label| label.contains(" more stream"))
        })
        .find_all()
        .into_iter()
        .filter(|one| one.accessible_enabled() != Some(false) && one.computed_opacity() > 0.5)
        .map(|one| {
            let (at, size) = (one.absolute_position(), one.size());
            let label = one.accessible_label().unwrap_or_default().to_string();
            (label, [at.x, at.y, size.width, size.height])
        })
        .collect();
    all.sort_by(|one, other| one.1[0].total_cmp(&other.1[0]));
    all
}

fn says(room: &Watched) -> Vec<String> {
    piles(room).into_iter().map(|(label, _)| label).collect()
}

fn wheel(room: &Watched, there: [f32; 2], by: f32) {
    let position = at(there);
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: by,
    });
}

#[test]
fn up_to_five_there_is_no_pile_and_from_six_on_five_show_and_the_others_wait() {
    let room = Watched::new();
    for (live, shown, says_it) in [
        (1, 0, vec![]),
        (5, 4, vec![]),
        (6, 5, vec![]),
        (7, 5, vec!["1 more stream"]),
        (10, 5, vec!["4 more streams"]),
        (11, 5, vec!["5 more streams"]),
        (6, 5, vec![]),
    ] {
        room.show(&now(&sharing(live), &PEOPLE));
        assert_eq!(
            row(&room),
            PEOPLE[1..=shown]
                .iter()
                .map(|code| title(code))
                .collect::<Vec<_>>()
        );
        assert_eq!(says(&room), says_it, "{live} live");
    }
}

fn title(code: &str) -> String {
    code[..1].to_owned() + &code[1..].to_lowercase()
}

#[test]
fn a_press_moves_a_page_and_each_end_has_its_pile_only_when_someone_waits_there() {
    let room = with(11);
    let right = middle(piles(&room)[0].1);
    click(&room, right);
    settle();
    assert_eq!(row(&room), ["Ana", "Caio", "Lia", "Theo", "Ivo"]);
    assert_eq!(says(&room), ["5 more streams"], "only at the left");
    let left = middle(piles(&room)[0].1);
    assert!(left[0] < right[0]);
    click(&room, left);
    settle();
    assert_eq!(row(&room), ["Leo", "Rafa", "Nina", "Davi", "Gil"]);
    // With fewer than a page left, it goes as far as there is.
    room.show(&now(&sharing(9), &PEOPLE));
    click(&room, middle(piles(&room)[0].1));
    settle();
    assert_eq!(row(&room), ["Davi", "Gil", "Ana", "Caio", "Lia"]);
}

#[test]
fn the_wheel_moves_one_and_with_someone_at_both_ends_there_are_two_piles() {
    let room = with(10);
    let there = of(&room, "Watch Nina's screen");
    wheel(&room, there, -60.0);
    settle();
    assert_eq!(row(&room), ["Rafa", "Nina", "Davi", "Gil", "Ana"]);
    assert_eq!(says(&room), ["1 more stream", "3 more streams"]);
    // Half a notch waits for the other half.
    wheel(&room, there, -30.0);
    settle();
    assert_eq!(row(&room)[0], "Rafa");
    wheel(&room, there, -30.0);
    settle();
    assert_eq!(row(&room)[0], "Nina");
    for _ in 0..5 {
        wheel(&room, there, 60.0);
    }
    settle();
    assert_eq!(row(&room)[0], "Leo", "and no further than the first");
}

#[test]
fn the_row_is_always_as_wide_and_what_shows_and_its_piles_are_never_over_another() {
    let room = with(11);
    for size in [
        [1280.0, 720.0],
        [1920.0, 1080.0],
        [1080.0, 1920.0],
        [2560.0, 1440.0],
    ] {
        room.window.window().set_size(LogicalSize::new(size[0], size[1]));
        settle();
        let mut ends = vec![];
        let there = of(&room, "Watch Nina's screen");
        for _ in 0..3 {
            let mut all: Vec<_> = piles(&room).into_iter().map(|(_, there)| there).collect();
            for who in row(&room) {
                all.push(place(&room.window, &format!("Watch {who}'s screen")));
            }
            all.sort_by(|one, other| one[0].total_cmp(&other[0]));
            for two in all.windows(2) {
                assert!(two[0][0] + two[0][2] < two[1][0], "{size:?}: {two:?}");
                assert!((two[0][3] - two[1][3]).abs() < 0.1, "all as tall: {two:?}");
            }
            let last = all[all.len() - 1];
            ends.push([all[0][0], last[0] + last[2]]);
            assert!(
                last[0] + last[2] <= place(&room.window, "One stream")[0],
                "{size:?}"
            );
            wheel(&room, there, -120.0);
            settle();
        }
        for end in &ends {
            assert!(
                (end[0] - ends[0][0]).abs() < 0.1 && (end[1] - ends[0][1]).abs() < 0.1,
                "{ends:?}"
            );
        }
        for _ in 0..6 {
            wheel(&room, there, 60.0);
        }
        settle();
    }
}

#[test]
fn it_slides_and_the_others_widen_into_the_room_of_a_pile_that_goes() {
    let room = with(10);
    set_motion_preference(MotionPreference::NoPreference);
    // Between two piles.
    wheel(&room, of(&room, "Watch Nina's screen"), -60.0);
    pass(600);
    let before = place(&room.window, "Watch Rafa's screen");
    let left = piles(&room)[0].1;
    wheel(&room, of(&room, "Watch Nina's screen"), 60.0);
    pass(60);
    let part = place(&room.window, "Watch Rafa's screen");
    pass(500);
    let after = place(&room.window, "Watch Rafa's screen");
    assert!(
        part[0] > before[0] && part[0] < after[0],
        "{before:?} {part:?} {after:?}"
    );
    assert!(
        part[2] > before[2] && part[2] < after[2],
        "{before:?} {part:?} {after:?}"
    );
    let first = place(&room.window, "Watch Leo's screen");
    assert!((first[0] - left[0]).abs() < 0.1, "it has the pile's place");
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn without_windows_animations_it_is_there_at_once() {
    let room = with(10);
    click(&room, middle(piles(&room)[0].1));
    mock_elapsed_time(Duration::from_millis(1));
    slint::platform::update_timers_and_animations();
    let last = place(&room.window, "Watch Theo's screen");
    settle();
    assert_eq!(place(&room.window, "Watch Theo's screen"), last);
}

#[test]
fn choosing_one_leaves_the_row_where_it_is() {
    let room = with(10);
    wheel(&room, of(&room, "Watch Nina's screen"), -120.0);
    settle();
    assert_eq!(row(&room), ["Nina", "Davi", "Gil", "Ana", "Caio"]);
    let before = piles(&room);
    click(&room, of(&room, "Watch Gil's screen"));
    settle();
    assert_eq!(big(&room), ["GIL screen"]);
    assert_eq!(piles(&room), before, "as many wait at each end");
    assert_eq!(row(&room), ["Rafa", "Nina", "Davi", "Ana", "Caio"]);
}

#[test]
fn with_fewer_streams_it_goes_back_only_as_far_as_it_has_to_and_stays_there() {
    let room = with(10);
    click(&room, middle(piles(&room)[0].1));
    settle();
    assert_eq!(row(&room), ["Gil", "Ana", "Caio", "Lia", "Theo"]);
    room.show(&now(&sharing(8), &PEOPLE));
    assert_eq!(row(&room), ["Nina", "Davi", "Gil", "Ana", "Caio"]);
    room.show(&now(&sharing(10), &PEOPLE));
    assert_eq!(row(&room), ["Nina", "Davi", "Gil", "Ana", "Caio"]);
    assert_eq!(says(&room), ["2 more streams", "2 more streams"]);
}

#[test]
fn a_big_one_whose_place_is_in_a_pile_brings_its_place_into_sight_and_the_row_goes_back() {
    let room = with(11);
    // Bia with Ana and Theo, whose place in the row is the last but one. Two stay there, so the row has as much room.
    Watching::get(&room.window).invoke_add("ANA screen".into());
    Watching::get(&room.window).invoke_add("THEO screen".into());
    settle();
    let before = row(&room);
    assert_eq!(before[0], "Leo");
    let from = of(&room, "Theo's screen");
    goes(&room, from);
    down(&room, from, LEFT);
    for part in [0.3, 0.6, 1.0] {
        goes(&room, [from[0], from[1] + (650.0 - from[1]) * part]);
    }
    settle();
    let [x, _, wide, _] = place(&room.window, "Drop here");
    let piles_there = piles(&room);
    assert!(wide > 100.0, "it opens whole");
    assert!(
        piles_there
            .iter()
            .all(|(_, pile)| x >= pile[0] + pile[2] || x + wide <= pile[0])
    );
    key(&room, Key::Escape);
    settle();
    up(&room, [from[0], 650.0], LEFT);
    settle();
    assert_eq!(row(&room), before, "put back, the row is where it was");
    // Let go in it, that's where the row stays.
    goes(&room, from);
    down(&room, from, LEFT);
    for part in [0.3, 0.6, 1.0] {
        goes(&room, [from[0], from[1] + (650.0 - from[1]) * part]);
    }
    settle();
    let opened = place(&room.window, "Drop here");
    up(&room, [from[0], 650.0], LEFT);
    settle();
    assert!(row(&room).contains(&"Theo".to_owned()), "{:?}", row(&room));
    let landed = place(&room.window, "Watch Theo's screen");
    assert!((landed[0] - opened[0]).abs() < 1.0, "{landed:?} {opened:?}");
}

#[test]
fn a_small_one_is_dragged_out_of_a_row_with_piles_and_nothing_else_comes_into_sight() {
    let room = with(10);
    let from = of(&room, "Watch Nina's screen");
    let before = row(&room);
    goes(&room, from);
    down(&room, from, LEFT);
    goes(&room, [from[0], from[1] - 40.0]);
    goes(&room, [700.0, 300.0]);
    settle();
    assert_eq!(row(&room), before);
    assert_eq!(Watching::get(&room.window).get_dragged(), "NINA screen");
    up(&room, [700.0, 300.0], LEFT);
    settle();
    assert_eq!(big(&room), ["BIA screen", "NINA screen"]);
    assert_eq!(Watching::get(&room.window).get_dragged(), "");
}

#[test]
fn one_that_ends_while_its_dragged_leaves_the_row_whole() {
    let room = with(10);
    let from = of(&room, "Watch Nina's screen");
    goes(&room, from);
    down(&room, from, LEFT);
    goes(&room, [700.0, 300.0]);
    let without = sharing(10).replace("NINA screen,", "");
    room.show(&now(&without, &PEOPLE));
    assert_eq!(Watching::get(&room.window).get_dragged(), "");
    up(&room, [700.0, 300.0], LEFT);
    settle();
    assert_eq!(row(&room), ["Leo", "Rafa", "Davi", "Gil", "Ana"]);
}

#[test]
fn one_that_waits_in_a_pile_grows_to_the_stage_from_that_pile() {
    let room = with(10);
    let pile = piles(&room)[0].1;
    let stage = place(&room.window, "Bia's screen");
    press(&room.window, "Multiview");
    settle();
    let theo = Watching::get(&room.window)
        .get_big()
        .iter()
        .find(|row| row.id == "THEO screen")
        .unwrap();
    assert!(theo.grows);
    let from = theo.grows_from;
    assert!((from.x + stage[0] - pile[0]).abs() < 1.0, "{from:?} {pile:?}");
    // Its picture, without what comes out from behind it.
    let part = from.width / pile[2];
    assert!(part > 0.78 && part < 0.8, "{from:?} {pile:?}");
    assert!((from.height - pile[3]).abs() < 1.0, "{from:?} {pile:?}");
}

#[test]
fn the_keyboard_goes_from_pile_to_pile_through_what_shows_and_never_to_what_doesnt() {
    let room = with(10);
    wheel(&room, of(&room, "Watch Nina's screen"), -60.0);
    settle();
    assert!(tab_to(&room, "1 more stream"));
    let mut seen = vec![];
    for _ in 0..60 {
        key(&room, Key::Tab);
        if is_on(&room, "3 more streams") {
            break;
        }
        for who in PEOPLE {
            if is_on(&room, &format!("Watch {}'s screen", title(who))) {
                seen.push(title(who));
            }
        }
    }
    assert_eq!(seen, ["Rafa", "Nina", "Davi", "Gil", "Ana"]);
    // A press goes on, and with no pile left there the keyboard is on the last one that shows.
    key(&room, Key::Return);
    assert_eq!(says(&room), ["4 more streams"]);
    assert!(is_on(&room, "Watch Theo's screen"), "{:?}", ring(&room.window));
}

#[test]
fn the_keyboard_goes_into_the_pile_with_the_stream_it_was_on() {
    let room = with(10);
    // The wheel turns under a mouse that's still.
    let there = of(&room, "Watch Nina's screen");
    goes(&room, there);
    assert!(tab_to(&room, "Watch Leo's screen"));
    room.window.window().dispatch_event(WindowEvent::PointerScrolled {
        position: at(there),
        delta_x: 0.0,
        delta_y: -60.0,
    });
    settle();
    assert!(is_on(&room, "1 more stream"), "{:?}", ring(&room.window));
    key(&room, Key::Space);
    assert_eq!(row(&room)[0], "Leo", "a press brings it back");
    assert!(
        is_on(&room, "Watch Leo's screen"),
        "and the keyboard is on it again"
    );
}

#[test]
fn a_pile_says_how_many_wait_when_the_mouse_rests_on_it() {
    let room = with(10);
    goes(&room, middle(piles(&room)[0].1));
    settle();
    settle();
    let hint = crate::Hinting::get(&room.window);
    assert!(hint.get_on());
    assert_eq!(hint.get_name(), "4 more streams");
}

#[test]
fn a_pile_knows_when_the_multiview_button_takes_some_of_it() {
    let room = with(10);
    let laid = |room: &Watched| {
        let watching = Watching::get(&room.window);
        Rows::get(&room.window)
            .invoke_lay(crate::RowAsk {
                count: 9,
                most: 5,
                one: 160.0,
                wide: 840.0,
                goes: watching.get_small_goes(),
                shows: -1,
                ..Default::default()
            })
            .after_goes
    };
    assert!(laid(&room), "it takes them all");
    goes(&room, of(&room, "Multiview"));
    settle();
    settle();
    assert!(Watching::get(&room.window).get_next_shows());
    let watching = Watching::get(&room.window);
    watching.invoke_add("LEO screen".into());
    settle();
    watching.invoke_show_many(false);
    settle();
    assert!(!laid(&room), "mine is only Bia and Leo");
}

#[test]
fn two_streams_of_one_person_are_one_place_in_the_row_and_one_of_a_pile() {
    let two = sharing(10) + ",THEO camera,LEO camera";
    let room = room(&two, &PEOPLE);
    assert_eq!(says(&room), ["4 more streams"]);
    let leo = place(&room.window, "Watch Leo's screen");
    let rafa = place(&room.window, "Watch Rafa's screen");
    assert!(
        leo[2] > rafa[2] && leo[3] > rafa[3],
        "his camera comes out from behind it"
    );
    assert!((leo[1] + leo[3] - rafa[1] - rafa[3]).abs() < 0.1, "on one line");
}

#[test]
fn every_picture_is_asked_for_as_big_as_it_gets_and_moving_the_row_asks_for_nothing_new() {
    let room = with(10);
    let before = room.sizes();
    assert_eq!(before.len(), 10, "those that wait are there when they come");
    let wide = place(&room.window, "Watch Leo's screen")[2];
    assert!((before[1].2[0] as f32 - wide).abs() <= 1.0);
    wheel(&room, of(&room, "Watch Nina's screen"), -60.0);
    settle();
    assert_eq!(room.sizes(), before);
}

#[test]
fn from_outside_the_row_moves_and_nobody_in_it_can_be_watched() {
    let room = Watched::new();
    let mut now = now("", &[]);
    (now.room, now.seat, now.at, now.wants) = (None, xove_core::now::Seat::Out, None, None);
    room.look(&mut now, &sharing(10), &PEOPLE, [20, 0]);
    assert_eq!(says(&room), ["4 more streams"]);
    assert_eq!(count(&room, "Watch Leo's screen"), 0);
    click(&room, middle(piles(&room)[0].1));
    settle();
    assert_eq!(says(&room), ["4 more streams"]);
    assert_eq!(count(&room, "Theo's screen, covered"), 1);
}
