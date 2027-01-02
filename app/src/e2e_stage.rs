//! Watching inside a room, as people do it: what they press, drag and change their mind about.
use crate::{
    AppWindow, Pressed, Squares, Watching,
    person::tag,
    room::tests::{Watched, now, place, settle},
    rooms::tests::press,
};
use i_slint_backend_testing::{
    ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, LogicalPosition, LogicalSize, Model, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::time::Duration;

const ALL: &str = "BIA screen,LEO camera,RAFA screen";
const PEOPLE: [&str; 3] = ["BIA", "LEO", "RAFA"];
const LEFT: PointerEventButton = PointerEventButton::Left;
const RIGHT: PointerEventButton = PointerEventButton::Right;

pub(crate) fn room(streams: &str, people: &[&str]) -> Watched {
    let room = Watched::new();
    room.show(&now(streams, people));
    room
}

pub fn many(streams: &str, people: &[&str]) -> Watched {
    let room = room(streams, people);
    press(&room.window, "Multiview");
    settle();
    room
}

pub(crate) fn at([x, y]: [f32; 2]) -> LogicalPosition {
    LogicalPosition::new(x, y)
}

pub(crate) fn middle([x, y, wide, tall]: [f32; 4]) -> [f32; 2] {
    [x + wide / 2.0, y + tall / 2.0]
}

pub(crate) fn of(room: &Watched, what: &str) -> [f32; 2] {
    middle(place(&room.window, what))
}

pub(crate) fn goes(room: &Watched, to: [f32; 2]) {
    let position = at(to);
    room.window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
}

pub(crate) fn down(room: &Watched, there: [f32; 2], button: PointerEventButton) {
    let position = at(there);
    room.window
        .window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
}

pub(crate) fn up(room: &Watched, there: [f32; 2], button: PointerEventButton) {
    let position = at(there);
    room.window
        .window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

/// With the mouse, as a person does.
pub(crate) fn click(room: &Watched, there: [f32; 2]) {
    goes(room, there);
    settle();
    down(room, there, LEFT);
    up(room, there, LEFT);
}

pub(crate) fn takes(room: &Watched, from: [f32; 2], to: [f32; 2], button: PointerEventButton) {
    goes(room, from);
    settle();
    down(room, from, button);
    for step in 1..=5 {
        let part = step as f32 / 5.0;
        goes(
            room,
            [0, 1].map(|side| from[side] + (to[side] - from[side]) * part),
        );
    }
    settle();
}

pub(crate) fn key(room: &Watched, key: Key) {
    let text: SharedString = key.into();
    let window = room.window.window();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

pub(crate) fn shows(room: &Watched, what: &str) -> bool {
    let piece = ElementHandle::find_by_accessible_label(&room.window, what).next();
    piece.is_some_and(|piece| piece.computed_opacity() > 0.5)
}

/// Longer than the controls stay.
pub(crate) fn rests() {
    (0..5).for_each(|_| settle());
}

pub(crate) fn count(room: &Watched, what: &str) -> usize {
    ElementHandle::find_by_accessible_label(&room.window, what).count()
}

pub(crate) fn big(room: &Watched) -> Vec<String> {
    let seen = room.seen().into_iter().filter(|(_, big)| *big);
    seen.map(|(which, _)| which).collect()
}

/// The middle of the outline that says where the keyboard is.
pub(crate) fn ring(window: &AppWindow) -> Option<[f32; 2]> {
    let ring = ElementQuery::from_root(window)
        .match_inherits("Ring")
        .find_first()?;
    let (there, size) = (ring.absolute_position(), ring.size());
    Some(middle([there.x, there.y, size.width, size.height]))
}

/// The keyboard goes on until it's on this.
pub(crate) fn tab_to(room: &Watched, what: &str) -> bool {
    (0..60).any(|_| {
        key(room, Key::Tab);
        is_on(room, what)
    })
}

pub(crate) fn is_on(room: &Watched, what: &str) -> bool {
    let Some([x, y]) = ring(&room.window) else {
        return false;
    };
    ElementHandle::find_by_accessible_label(&room.window, what).any(|piece| {
        let (there, size) = (piece.absolute_position(), piece.size());
        let [mx, my] = middle([there.x, there.y, size.width, size.height]);
        // A line's outline is around its knob.
        let far = if what.ends_with("'s volume") || what.starts_with("Volume of ") {
            size.width / 2.0
        } else {
            3.0
        };
        (mx - x).abs() < far && (my - y).abs() < 3.0
    })
}

#[test]
fn escape_leaves_full_screen_that_was_entered_with_a_real_click() {
    let room = room(ALL, &PEOPLE);
    click(&room, of(&room, "Full screen"));
    settle();
    assert!(room.window.get_filled());
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn escape_leaves_full_screen_that_was_entered_with_the_keyboard() {
    let room = room(ALL, &PEOPLE);
    assert!(tab_to(&room, "Full screen"));
    key(&room, Key::Return);
    assert!(room.window.get_filled());
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn escape_leaves_full_screen_after_its_settings_were_opened_and_closed() {
    let room = room(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    click(&room, of(&room, "Stream settings"));
    settle();
    assert!(room.says("Auto"));
    key(&room, Key::Escape);
    assert!(room.window.get_filled() && !room.says("Auto"), "first the menu");
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn a_big_one_that_ends_while_its_dragged_leaves_nothing_behind() {
    let room = many(ALL, &PEOPLE);
    let to = of(&room, "Rafa's screen");
    takes(&room, of(&room, "Leo's camera"), to, LEFT);
    assert!(room.says("Drop here"));
    room.show(&now("BIA screen,RAFA screen", &PEOPLE));
    up(&room, to, LEFT);
    settle();
    goes(&room, of(&room, "Bia's screen"));
    settle();
    assert!(!room.says("Drop here"), "the place it would go to is still open");
}

#[test]
fn a_small_one_that_ends_while_its_dragged_leaves_nothing_behind() {
    let room = room(ALL, &PEOPLE);
    let to = of(&room, "Bia's screen");
    takes(&room, of(&room, "Watch Leo's camera"), to, LEFT);
    let says = "Watch side by side with Leo";
    assert!(room.says(says));
    room.show(&now("BIA screen,RAFA screen", &PEOPLE));
    up(&room, to, LEFT);
    settle();
    goes(&room, [to[0] + 20.0, to[1]]);
    settle();
    assert!(!room.says(says), "the stage still waits for him");
}

#[test]
fn another_one_that_ends_during_a_drag_doesnt_change_what_is_dragged() {
    let room = many(ALL, &PEOPLE);
    let foot = [700.0, 660.0];
    takes(&room, of(&room, "Rafa's screen"), foot, LEFT);
    room.show(&now("LEO camera,RAFA screen", &["LEO", "RAFA"]));
    goes(&room, [foot[0] + 1.0, foot[1]]);
    settle();
    assert!(room.says("Take Rafa back to the row"));
    up(&room, foot, LEFT);
    settle();
    assert_eq!(big(&room), ["LEO camera"]);
    assert!(room.says("Watch Rafa's screen") && !room.says("Drop here"));
}

#[test]
fn everything_glides_when_one_ends_as_another_starts() {
    let room = many("BIA screen,LEO camera", &PEOPLE);
    set_motion_preference(MotionPreference::NoPreference);
    room.inside.show(
        &room.window,
        &now("LEO camera,RAFA screen", &PEOPLE),
        &Default::default(),
    );
    assert!(Watching::get(&room.window).get_glides());
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn escape_cancels_a_big_one_thats_being_dragged() {
    let room = many(ALL, &PEOPLE);
    let foot = [700.0, 660.0];
    takes(&room, of(&room, "Leo's camera"), foot, LEFT);
    key(&room, Key::Escape);
    assert!(!room.says("Drop here"));
    up(&room, foot, LEFT);
    settle();
    assert_eq!(big(&room).len(), 3);
}

#[test]
fn escape_cancels_a_small_one_thats_being_dragged() {
    let room = room(ALL, &PEOPLE);
    let to = of(&room, "Bia's screen");
    takes(&room, of(&room, "Watch Leo's camera"), to, LEFT);
    key(&room, Key::Escape);
    up(&room, to, LEFT);
    settle();
    assert!(!Watching::get(&room.window).get_many());
}

#[test]
fn one_that_escape_put_back_isnt_taken_again_by_the_same_press() {
    let room = many(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    let (bia, leo) = (of(&room, "Bia's screen"), of(&room, "Leo's camera"));
    takes(&room, leo, bia, LEFT);
    key(&room, Key::Escape);
    assert!(room.window.get_filled(), "only the drag");
    goes(&room, [bia[0] + 40.0, bia[1]]);
    settle();
    assert_eq!(Watching::get(&room.window).get_taken(), "");
    up(&room, bia, LEFT);
    settle();
    assert_eq!((of(&room, "Bia's screen"), of(&room, "Leo's camera")), (bia, leo));
    takes(&room, leo, bia, LEFT);
    up(&room, bia, LEFT);
    settle();
    assert_eq!(of(&room, "Leo's camera"), bia, "and the next press takes it");
}

#[test]
fn a_big_one_let_go_nowhere_goes_home_from_under_the_mouse() {
    let room = many(ALL, &PEOPLE);
    for put_back in [false, true] {
        let home = place(&room.window, "Leo's camera");
        let bia = place(&room.window, "Bia's screen");
        // Between the two of them.
        let nowhere = [bia[0] - 6.0, bia[1] + 30.0];
        takes(&room, middle(home), nowhere, LEFT);
        set_motion_preference(MotionPreference::NoPreference);
        let flies = || {
            let piece = ElementHandle::find_by_element_id(&room.window, "RoomPage::flying").next()?;
            let (there, size) = (piece.absolute_position(), piece.size());
            Some([there.x, there.y, size.width, size.height])
        };
        let pass = |millis| {
            mock_elapsed_time(Duration::from_millis(millis));
            slint::platform::update_timers_and_animations();
        };
        let from = flies().expect("under the mouse");
        if put_back {
            let text: SharedString = Key::Escape.into();
            room.window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text });
        } else {
            up(&room, nowhere, LEFT);
        }
        pass(10);
        pass(50);
        let there = flies().expect("on its way");
        assert!(
            there[2] > from[2] && there[2] < home[2],
            "{from:?} {there:?} {home:?}"
        );
        settle();
        assert!(flies().is_none());
        assert_eq!(place(&room.window, "Leo's camera"), home);
        set_motion_preference(MotionPreference::Reduced);
    }
}

#[test]
fn a_click_after_two_quick_ones_counts_again() {
    let room = room(ALL, &PEOPLE);
    let there = of(&room, "Watch Leo's camera");
    click(&room, there);
    settle();
    click(&room, there);
    settle();
    assert_ne!(big(&room), ["LEO camera"]);
}

#[test]
fn the_mouse_leaving_the_window_mid_drag_changes_nothing() {
    let room = many(ALL, &PEOPLE);
    let to = of(&room, "Bia's screen");
    takes(&room, of(&room, "Leo's camera"), to, LEFT);
    room.window.window().dispatch_event(WindowEvent::PointerExited);
    settle();
    assert!(!room.says("Drop here"));
    assert_eq!(big(&room), ["BIA screen", "LEO camera", "RAFA screen"]);
}

#[test]
fn the_controls_still_leave_after_one_was_taken_out_with_its_button() {
    let room = many(ALL, &PEOPLE);
    click(&room, of(&room, "Take Leo's camera out of multiview"));
    settle();
    assert_eq!(big(&room).len(), 2);
    goes(&room, of(&room, "Bia's screen"));
    settle();
    assert!(shows(&room, "Mute Bia"));
    rests();
    assert!(!shows(&room, "Mute Bia"));
}

#[test]
fn the_controls_still_leave_after_the_stream_under_the_mouse_ended() {
    let room = many(ALL, &PEOPLE);
    goes(&room, of(&room, "Turn Leo's sound on"));
    settle();
    room.show(&now("BIA screen,RAFA screen", &["BIA", "RAFA"]));
    goes(&room, of(&room, "Bia's screen"));
    rests();
    assert!(!shows(&room, "Mute Bia"));
}

#[test]
fn the_controls_still_leave_after_escape_with_the_mouse_on_the_way_out() {
    let room = room(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    goes(&room, of(&room, "Exit full screen"));
    settle();
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
    goes(&room, of(&room, "Bia's screen"));
    settle();
    rests();
    assert!(!shows(&room, "Mute Bia"));
}

#[test]
fn the_controls_stay_while_the_mouse_rests_on_one_however_it_got_there() {
    let room = many(ALL, &PEOPLE);
    let (first, last) = ("Mute Bia", "Turn Rafa's sound on");
    for (from, to) in [(first, last), (last, first)] {
        goes(&room, of(&room, from));
        settle();
        goes(&room, of(&room, to));
        rests();
        assert!(shows(&room, to), "from {from} to {to}");
    }
}

#[test]
fn the_controls_stay_while_a_menu_opened_on_the_stage_is_open() {
    let room = room(ALL, &PEOPLE);
    let there = of(&room, "Bia's screen");
    goes(&room, there);
    settle();
    down(&room, there, RIGHT);
    up(&room, there, RIGHT);
    rests();
    assert!(room.says("Mute Bia for me") && shows(&room, "Mute Bia"));
    key(&room, Key::Escape);
    assert!(!room.says("Mute Bia for me"));
}

#[test]
fn a_menu_goes_with_the_stream_it_is_about() {
    let room = many(ALL, &PEOPLE);
    let there = of(&room, "Leo's camera");
    goes(&room, there);
    settle();
    down(&room, there, RIGHT);
    up(&room, there, RIGHT);
    settle();
    assert!(room.says("Mute Leo for me"));
    room.show(&now("BIA screen,RAFA screen", &["BIA", "RAFA"]));
    assert!(!room.says("Mute Leo for me"));
    let there = of(&room, "Bia's screen");
    goes(&room, there);
    settle();
    for _ in 0..2 {
        down(&room, there, RIGHT);
        up(&room, there, RIGHT);
        settle();
    }
    assert!(room.says("Mute Bia for me"), "and another one opens");
}

/// What the stage says it will do is what it does, wherever the small one was taken by.
fn says_what_it_does(down_it: f32) {
    let room = room(ALL, &PEOPLE);
    let [x, y, wide, tall] = place(&room.window, "Watch Leo's camera");
    let from = [x + wide / 2.0, y + tall * down_it];
    let [_, top, _, high] = place(&room.window, "Bia's screen");
    let foot = top + high;
    for past in [-60.0, -30.0, -10.0, 10.0, 30.0] {
        let to = [from[0], foot + past];
        if (to[1] - from[1]).abs() < 7.0 {
            continue;
        }
        takes(&room, from, to, LEFT);
        let says = room.says("Watch side by side with Leo");
        up(&room, to, LEFT);
        settle();
        let watching = Watching::get(&room.window);
        let does = watching.get_many();
        assert_eq!(
            says, does,
            "taken at {down_it}, let go {past} from the stage's foot"
        );
        watching.invoke_show_many(false);
        settle();
    }
}

#[test]
fn a_small_one_taken_by_its_foot_does_what_the_stage_says() {
    says_what_it_does(0.95);
}

#[test]
fn a_small_one_taken_by_its_top_does_what_the_stage_says() {
    says_what_it_does(0.3);
}

#[test]
fn a_small_one_dropped_on_the_people_isnt_put_on_the_stage() {
    let room = room(ALL, &PEOPLE);
    let to = of(&room, "Rafa, live");
    takes(&room, of(&room, "Watch Leo's camera"), to, LEFT);
    up(&room, to, LEFT);
    settle();
    assert!(!Watching::get(&room.window).get_many());
}

#[test]
fn a_big_one_dropped_low_on_the_people_isnt_taken_out() {
    let room = room(ALL, &PEOPLE);
    goes(&room, of(&room, "Watch Leo's camera"));
    settle();
    click(&room, of(&room, "Watch Leo's camera side by side with the stage"));
    settle();
    let row = of(&room, "Watch Rafa's screen");
    let low = [of(&room, "Rafa, live")[0], row[1]];
    takes(&room, of(&room, "Leo's camera"), low, LEFT);
    assert!(!room.says("Take Leo back to the row"));
    up(&room, low, LEFT);
    settle();
    assert_eq!(big(&room), ["BIA screen", "LEO camera"]);
    takes(&room, of(&room, "Leo's camera"), row, LEFT);
    up(&room, row, LEFT);
    settle();
    assert_eq!(big(&room), ["BIA screen"]);
}

#[test]
fn two_quick_clicks_on_a_small_one_watch_it() {
    let room = room(ALL, &PEOPLE);
    let there = of(&room, "Watch Leo's camera");
    goes(&room, there);
    settle();
    for _ in 0..2 {
        down(&room, there, LEFT);
        up(&room, there, LEFT);
        mock_elapsed_time(Duration::from_millis(100));
        goes(&room, there);
    }
    settle();
    assert_eq!(big(&room), ["LEO camera"]);
}

#[test]
fn two_quick_clicks_on_the_button_of_a_small_one_add_only_that_one() {
    let all = "BIA screen,LEO camera,RAFA screen,GIL screen,ANA screen,DAVI screen";
    let room = room(all, &["BIA", "LEO", "RAFA", "GIL", "ANA", "DAVI"]);
    room.window.window().set_size(LogicalSize::new(1280.0, 720.0));
    settle();
    goes(&room, of(&room, "Watch Davi's screen"));
    settle();
    let there = of(&room, "Watch Davi's screen side by side with the stage");
    goes(&room, there);
    settle();
    for _ in 0..2 {
        down(&room, there, LEFT);
        up(&room, there, LEFT);
        mock_elapsed_time(Duration::from_millis(100));
        goes(&room, there);
    }
    settle();
    assert_eq!(big(&room), ["BIA screen", "DAVI screen"]);
}

#[test]
fn two_quick_clicks_on_the_one_over_the_stage_swap_it_once() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let there = of(&room, "Bia's camera, over the stage");
    goes(&room, there);
    settle();
    for _ in 0..2 {
        down(&room, there, LEFT);
        up(&room, there, LEFT);
        mock_elapsed_time(Duration::from_millis(100));
        goes(&room, there);
    }
    settle();
    assert_eq!(big(&room), ["BIA camera"]);
}

#[test]
fn the_mouses_other_button_never_drags_a_small_one() {
    let room = room(ALL, &PEOPLE);
    let to = of(&room, "Bia's screen");
    takes(&room, of(&room, "Watch Leo's camera"), to, RIGHT);
    let drags = room.says("Watch side by side with Leo");
    up(&room, to, RIGHT);
    settle();
    assert!(!drags && !Watching::get(&room.window).get_many());
}

#[test]
fn the_mouses_other_button_never_drags_the_one_over_the_stage() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let from = of(&room, "Bia's camera, over the stage");
    let watching = Watching::get(&room.window);
    let to = [from[0] - 200.0, from[1] + 100.0];
    takes(&room, from, to, RIGHT);
    up(&room, to, RIGHT);
    settle();
    assert_eq!(
        (watching.get_corner_across(), watching.get_corner_down()),
        (1.0, 0.0)
    );
}

#[test]
fn the_mouses_other_button_never_changes_how_loud_someone_is() {
    let room = room("BIA screen", &["BIA"]);
    goes(&room, of(&room, "Bia's screen"));
    settle();
    goes(&room, of(&room, "Mute Bia"));
    settle();
    let there = of(&room, "Bia's volume");
    goes(&room, there);
    settle();
    down(&room, there, RIGHT);
    up(&room, there, RIGHT);
    settle();
    assert_eq!(room.heard()[0].1, 1.0);
}

#[test]
fn the_mouses_other_button_on_the_one_over_the_stage_opens_its_persons_menu() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let there = of(&room, "Bia's camera, over the stage");
    goes(&room, there);
    settle();
    down(&room, there, RIGHT);
    up(&room, there, RIGHT);
    settle();
    assert!(room.says("Mute Bia for me"));
}

#[test]
fn the_keyboard_isnt_lost_when_it_watches_a_small_one() {
    let room = room(ALL, &PEOPLE);
    assert!(tab_to(&room, "Watch Leo's camera"));
    key(&room, Key::Return);
    assert_eq!(big(&room), ["LEO camera"]);
    key(&room, Key::Tab);
    let [_, y] = ring(&room.window).expect("somewhere");
    let [x, ..] = place(&room.window, "Leo's camera");
    assert!(
        ring(&room.window).unwrap()[0] > x,
        "it began again from the bar: {y}"
    );
}

#[test]
fn the_keyboard_isnt_lost_when_it_opens_the_one_over_the_stage_again() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    assert!(tab_to(&room, "Minimize"));
    key(&room, Key::Return);
    assert!(is_on(&room, "Show Bia's camera"), "folded, it's on its button");
    key(&room, Key::Return);
    assert!(room.says("Bia's camera, over the stage"));
    let [x, ..] = place(&room.window, "Bia's screen");
    assert!(ring(&room.window).is_some_and(|there| there[0] > x));
}

#[test]
fn the_keyboard_isnt_lost_when_it_fills_the_screen_and_comes_back() {
    let room = room(ALL, &PEOPLE);
    assert!(tab_to(&room, "Full screen"));
    key(&room, Key::Return);
    assert!(room.window.get_filled());
    assert!(tab_to(&room, "Exit full screen"));
    key(&room, Key::Return);
    assert!(!room.window.get_filled());
    let [x, ..] = place(&room.window, "Bia's screen");
    assert!(ring(&room.window).is_some_and(|there| there[0] > x));
}

#[test]
fn the_keyboard_isnt_lost_when_it_takes_one_out() {
    let room = many(ALL, &PEOPLE);
    let out = "Take Leo's camera out of multiview";
    assert!(tab_to(&room, out));
    key(&room, Key::Return);
    assert_eq!(big(&room).len(), 2);
    key(&room, Key::Tab);
    let [x, ..] = place(&room.window, "Bia's screen");
    assert!(ring(&room.window).is_some_and(|there| there[0] > x));
}

#[test]
fn the_keyboard_goes_on_from_the_stream_that_took_the_place() {
    let room = room(ALL, &PEOPLE);
    assert!(tab_to(&room, "Watch Leo's camera"));
    key(&room, Key::Return);
    assert!(is_on(&room, "Watch Bia's screen"));
    // The last of the row goes on where it went.
    for left in ["Bia's screen", "Rafa's screen"] {
        assert!(tab_to(&room, &format!("Watch {left}")));
        let add = if big(&room).len() == 1 {
            format!("Watch {left} side by side with the stage")
        } else {
            format!("Add {left} to multiview")
        };
        assert!(tab_to(&room, &add));
        key(&room, Key::Return);
    }
    assert_eq!(big(&room).len(), 3);
    assert!(is_on(&room, "Take Rafa's screen out of multiview"));
    // Also when it ends by itself.
    room.show(&now("LEO camera,BIA screen", &PEOPLE));
    assert!(is_on(&room, "Take Bia's screen out of multiview"));
}

#[test]
fn the_keyboard_goes_on_from_my_own_share_when_it_stops() {
    let room = room("HUGO screen,BIA screen", &["BIA"]);
    if big(&room) != ["HUGO screen"] {
        press(&room.window, "Watch your screen");
        settle();
    }
    assert_eq!(big(&room), ["HUGO screen"]);
    crate::Pip::get(&room.window).set_can_go_out(true);
    assert!(tab_to(&room, "Picture in picture"));
    room.show(&now("BIA screen", &["BIA"]));
    settle();
    assert!(is_on(&room, "Mute Bia"));
}

#[test]
fn space_after_a_click_that_took_one_out_does_nothing_to_another() {
    let room = many(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    goes(&room, of(&room, "Leo's camera"));
    settle();
    click(&room, of(&room, "Take Leo's camera out of multiview"));
    settle();
    assert_eq!(big(&room), ["BIA screen", "RAFA screen"]);
    assert_eq!(ring(&room.window), None);
    key(&room, Key::Space);
    assert_eq!(big(&room), ["BIA screen", "RAFA screen"]);
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn space_after_a_click_on_a_small_one_opens_no_other() {
    space_opens_no_other_after(1);
}

#[test]
fn space_after_two_quick_clicks_on_a_small_one_opens_no_other() {
    space_opens_no_other_after(2);
}

fn space_opens_no_other_after(clicks: usize) {
    let room = room(ALL, &PEOPLE);
    let there = of(&room, "Watch Leo's camera");
    goes(&room, there);
    settle();
    for _ in 0..clicks {
        down(&room, there, LEFT);
        up(&room, there, LEFT);
        mock_elapsed_time(Duration::from_millis(100));
        goes(&room, there);
    }
    settle();
    assert_eq!(big(&room), ["LEO camera"]);
    key(&room, Key::Space);
    assert_eq!(big(&room), ["LEO camera"], "{clicks} clicks");
}

#[test]
fn escape_leaves_full_screen_after_the_keyboard_took_one_out_there() {
    let room = many(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    let out = "Take Leo's camera out of multiview";
    assert!(tab_to(&room, out));
    key(&room, Key::Return);
    assert!(is_on(&room, "Take Rafa's screen out of multiview"));
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn the_keyboard_reaches_every_control_of_the_stage_and_the_row() {
    let room = room("BIA screen,BIA camera,LEO camera", &["BIA", "LEO"]);
    let mut left = vec![
        "Mute Bia's screen",
        "Volume of Bia's screen",
        "Bia's camera, over the stage",
        "Its size",
        "Swap with the stage",
        "Minimize",
        "Watch Leo's camera",
        "Turn Leo's sound on",
        "Watch Leo's camera side by side with the stage",
        "One stream",
        "Multiview",
        "Stream settings",
        "Full screen",
    ];
    for _ in 0..60 {
        key(&room, Key::Tab);
        left.retain(|what| !is_on(&room, what));
    }
    assert!(left.is_empty(), "never on {left:?}");
}

#[test]
fn the_arrows_move_the_one_over_the_stage_and_its_grip_resizes_it() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let watching = Watching::get(&room.window);
    assert!(tab_to(&room, "Bia's camera, over the stage"));
    key(&room, Key::LeftArrow);
    key(&room, Key::DownArrow);
    assert!((watching.get_corner_across() - 0.95).abs() < 0.001);
    assert!((watching.get_corner_down() - 0.05).abs() < 0.001);
    for _ in 0..30 {
        key(&room, Key::RightArrow);
    }
    assert_eq!(watching.get_corner_across(), 1.0);
    assert!(tab_to(&room, "Its size"));
    key(&room, Key::UpArrow);
    assert!((watching.get_corner_size() - 0.29).abs() < 0.001);
}

fn row_is_clear_of_the_switch(wide: f32, tall: f32) {
    let all = "BIA screen,LEO camera,RAFA screen,GIL screen,ANA screen,DAVI screen";
    let room = room(all, &["BIA", "LEO", "RAFA", "GIL", "ANA", "DAVI"]);
    room.window.window().set_size(LogicalSize::new(wide, tall));
    settle();
    let switch = place(&room.window, "One stream")[0];
    let left = place(&room.window, "Bia's screen")[0];
    for what in ["Watch Leo's camera", "Watch Davi's screen"] {
        let [x, _, across, _] = place(&room.window, what);
        assert!(
            x >= left - 1.0 && x + across <= switch,
            "{what}: {x} to {}, and the switch is at {switch}",
            x + across
        );
    }
}

#[test]
fn five_small_ones_are_clear_of_the_switch_in_the_smallest_window() {
    row_is_clear_of_the_switch(1280.0, 720.0);
}

#[test]
fn a_row_with_less_room_is_smaller_on_the_same_line_and_asked_for_at_that_size() {
    let all = "BIA screen,LEO camera,RAFA screen,GIL screen,ANA screen,DAVI screen";
    let room = room(all, &["BIA", "LEO", "RAFA", "GIL", "ANA", "DAVI"]);
    let [_, y, wide, tall] = place(&room.window, "Watch Leo's camera");
    assert!(
        wide < 160.0 && (wide / tall - 16.0 / 9.0).abs() < 0.01,
        "{wide} {tall}"
    );
    let small = room.sizes()[1].2;
    assert!((small[0] as f32 - wide).abs() <= 1.0 && (small[1] as f32 - tall).abs() <= 1.0);
    // With fewer they are as big as ever.
    room.show(&now("BIA screen,LEO camera,RAFA screen", &PEOPLE));
    let [_, top, whole, high] = place(&room.window, "Watch Leo's camera");
    assert_eq!(whole, 160.0);
    assert!((y + tall / 2.0 - top - high / 2.0).abs() < 1.0);
}

#[test]
fn five_small_ones_are_clear_of_the_switch_in_full_hd() {
    row_is_clear_of_the_switch(1920.0, 1080.0);
}

#[test]
fn two_things_that_one_person_shares_have_controls_with_two_names() {
    let room = many("BIA screen,BIA camera", &["BIA"]);
    for (what, times) in [
        ("Mute Bia's screen", 1),
        ("Mute Bia's camera", 1),
        ("Volume of Bia's screen", 1),
        ("Volume of Bia's camera", 1),
        ("Mute Bia", 0),
        ("Turn Bia's sound on", 0),
        ("Bia's volume", 0),
    ] {
        assert_eq!(count(&room, what), times, "{what}");
    }
    room.show(&now("BIA camera", &["BIA"]));
    assert_eq!(count(&room, "Mute Bia"), 1, "with one, her name is enough");
}

#[test]
fn the_controls_come_with_the_mouse_at_the_place_of_the_picture_in_full_hd() {
    let room = room(ALL, &PEOPLE);
    room.window.window().set_size(LogicalSize::new(1920.0, 1080.0));
    settle();
    assert!(!shows(&room, "Mute Bia"));
    goes(&room, [1152.0, 432.0]);
    settle();
    assert!(shows(&room, "Mute Bia"));
}

#[test]
fn a_mouse_that_moved_in_the_moment_the_stream_came_brings_them_too() {
    let room = Watched::new();
    room.window.window().set_size(LogicalSize::new(1920.0, 1080.0));
    settle();
    room.inside
        .show(&room.window, &now(ALL, &PEOPLE), &Default::default());
    goes(&room, [1152.0, 432.0]);
    settle();
    assert!(shows(&room, "Mute Bia"));
    goes(&room, [1153.0, 432.0]);
    settle();
    assert!(shows(&room, "Mute Bia"));
}

#[test]
fn the_last_stream_goes_in_squares_too() {
    let room = room("BIA screen", &["BIA"]);
    Squares::get(&room.window).set_plain(false);
    room.inside
        .show(&room.window, &now("", &["BIA"]), &Default::default());
    let watching = Watching::get(&room.window);
    let row = watching.get_big().row_data(0).expect("it's still leaving");
    assert!(
        row.ends && watching.get_any(),
        "ends: {}, the stage shows: {}",
        row.ends,
        watching.get_any()
    );
    let says = "No one is sharing";
    assert!(!room.says(says), "the words wait for it");
    settle();
    assert!(room.says(says) && !watching.get_any() && watching.get_big().row_count() == 0);
}

#[test]
fn the_last_stream_goes_in_full_screen_before_full_screen_does() {
    let room = room("BIA screen", &["BIA"]);
    Squares::get(&room.window).set_plain(false);
    press(&room.window, "Full screen");
    settle();
    room.inside
        .show(&room.window, &now("", &["BIA"]), &Default::default());
    mock_elapsed_time(Duration::from_millis(100));
    slint::platform::update_timers_and_animations();
    assert!(Watching::get(&room.window).get_filled());
    settle();
    assert!(!room.window.get_filled() && room.says("No one is sharing"));
}

#[test]
fn one_that_starts_as_the_last_one_goes_takes_the_stage() {
    let room = room("BIA screen", &["BIA", "LEO"]);
    Squares::get(&room.window).set_plain(false);
    for streams in ["", "LEO screen"] {
        room.inside
            .show(&room.window, &now(streams, &["BIA", "LEO"]), &Default::default());
        mock_elapsed_time(Duration::from_millis(60));
    }
    settle();
    let watching = Watching::get(&room.window);
    assert!(watching.get_any() && !room.says("No one is sharing"));
    assert_eq!(
        (big(&room), watching.get_big().row_count()),
        (vec!["LEO screen".to_owned()], 1)
    );
}

#[test]
fn one_that_stops_and_starts_at_once_is_there_once() {
    let room = many(ALL, &PEOPLE);
    for _ in 0..3 {
        room.inside.show(
            &room.window,
            &now("BIA screen,RAFA screen", &PEOPLE),
            &Default::default(),
        );
        mock_elapsed_time(Duration::from_millis(60));
        room.inside
            .show(&room.window, &now(ALL, &PEOPLE), &Default::default());
        mock_elapsed_time(Duration::from_millis(60));
    }
    settle();
    let watching = Watching::get(&room.window);
    let rows: Vec<_> = watching
        .get_big()
        .iter()
        .map(|row| (row.id.to_string(), row.leaves))
        .collect();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(rows.iter().all(|(_, leaves)| !leaves));
    assert_eq!(count(&room, "Leo's camera"), 1);
}

#[test]
fn someone_impatient_who_changes_view_again_and_again_ends_where_they_pressed_last() {
    let room = room(ALL, &PEOPLE);
    Squares::get(&room.window).set_plain(false);
    let (one, all) = ("One stream", "Multiview");
    for view in [all, one, all, one, all, one] {
        press(&room.window, view);
        mock_elapsed_time(Duration::from_millis(40));
    }
    for what in [
        "Watch Leo's camera",
        "Watch Rafa's screen",
        "Watch Bia's screen",
        "Watch Rafa's screen",
    ] {
        press(&room.window, what);
        mock_elapsed_time(Duration::from_millis(40));
    }
    settle();
    assert_eq!(big(&room), ["RAFA screen"]);
    assert_eq!(Watching::get(&room.window).get_big().row_count(), 1);
}

#[test]
fn multi_view_pressed_again_changes_nothing_i_hear() {
    let room = many(ALL, &PEOPLE);
    let to = of(&room, "Bia's screen");
    takes(&room, of(&room, "Leo's camera"), to, LEFT);
    up(&room, to, LEFT);
    settle();
    let heard = room.heard();
    press(&room.window, "Multiview");
    settle();
    assert_eq!(room.heard(), heard);
}

#[test]
fn two_to_six_of_any_shape_fit_in_any_window_and_none_is_over_another() {
    let all = [
        "BIA screen",
        "LEO camera",
        "RAFA screen",
        "GIL screen",
        "ANA screen",
        "DAVI screen",
    ];
    let people = ["BIA", "LEO", "RAFA", "GIL", "ANA", "DAVI"];
    let shapes = [
        [1920, 1080],
        [720, 1280],
        [2560, 1080],
        [1000, 1000],
        [1024, 768],
        [1080, 1920],
    ];
    let room = Watched::new();
    for (wide, tall) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3440.0, 1440.0),
        (1080.0, 1920.0),
        (3840.0, 1080.0),
    ] {
        for count in 2..=all.len() {
            room.show(&now(&all[..count].join(","), &people));
            Watching::get(&room.window).invoke_show_many(true);
            room.window.window().set_size(LogicalSize::new(wide, tall));
            for (stream, size) in all[..count].iter().zip(shapes) {
                room.has_shape(stream, size);
            }
            settle();
            let tiles: Vec<_> = Watching::get(&room.window)
                .get_big()
                .iter()
                .map(|row| {
                    place(
                        &room.window,
                        &format!("{}'s {}", row.name, if row.camera { "camera" } else { "screen" }),
                    )
                })
                .collect();
            let column = place(&room.window, "Hide the names");
            for (at, [x, y, w, h]) in tiles.iter().copied().enumerate() {
                let shape = shapes[at][0] as f32 / shapes[at][1] as f32;
                assert!((w / h / shape - 1.0).abs() < 0.02, "no bars");
                assert!(x > column[0] + column[2] && y > 0.0 && x + w <= wide + 0.5 && y + h <= tall + 0.5);
                for [x2, y2, w2, h2] in &tiles[at + 1..] {
                    let apart =
                        x + w <= x2 + 0.5 || x2 + w2 <= x + 0.5 || y + h <= y2 + 0.5 || y2 + h2 <= y + 0.5;
                    assert!(apart, "{count} in {wide} by {tall}");
                }
            }
        }
    }
}

#[test]
fn what_is_downloaded_is_as_big_as_it_shows_in_each_layout() {
    let room = room("BIA screen,LEO camera,LEO screen,BIA camera", &["BIA", "LEO"]);
    let size = |what: &str| {
        let [_, _, wide, tall] = place(&room.window, what);
        [wide.round() as u32, tall.round() as u32]
    };
    let near =
        |one: [u32; 2], other: [u32; 2]| one.iter().zip(other).all(|(one, other)| one.abs_diff(other) <= 1);
    let sizes = room.sizes();
    let names: Vec<_> = sizes
        .iter()
        .map(|(which, big, _)| (which.as_str(), *big))
        .collect();
    assert_eq!(
        names,
        [("BIA screen", true), ("BIA camera", false), ("LEO screen", false)],
        "his camera is behind his screen"
    );
    assert!(near(sizes[0].2, size("Bia's screen")) && near(sizes[2].2, [160, 90]));
    press(&room.window, "Minimize");
    settle();
    assert_eq!(room.sizes().len(), 2, "folded, nobody downloads it");
    press(&room.window, "Multiview");
    settle();
    let sizes = room.sizes();
    assert!(sizes.len() == 4 && sizes.iter().all(|(_, big, _)| *big));
    assert!(near(sizes[0].2, size("Bia's screen")));
    press(&room.window, "One stream");
    settle();
    press(&room.window, "Full screen");
    settle();
    assert_eq!(room.sizes()[0].2, [1280, 720]);
}

#[test]
fn on_a_screen_with_another_scale_a_video_is_asked_for_at_its_new_size() {
    let room = room("BIA screen,LEO camera", &["BIA", "LEO"]);
    let before = room.sizes();
    let window = room.window.window();
    let size = window.size().to_logical(window.scale_factor());
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    window.set_size(size);
    window.dispatch_event(WindowEvent::Resized { size });
    settle();
    let after = room.sizes();
    for ((_, _, before), (which, _, after)) in before.iter().zip(&after) {
        for side in 0..2 {
            assert!(
                (before[side] as f32 * 1.5 - after[side] as f32).abs() < 2.0,
                "{which}: {before:?} {after:?}"
            );
        }
    }
}

#[test]
fn in_full_screen_two_side_by_side_change_places_and_none_goes_to_a_row() {
    let room = many(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    let (bia, leo) = (of(&room, "Bia's screen"), of(&room, "Leo's camera"));
    takes(&room, leo, bia, LEFT);
    assert!(!room.says("Drop here"));
    up(&room, bia, LEFT);
    settle();
    assert_eq!((of(&room, "Bia's screen"), of(&room, "Leo's camera")), (leo, bia));
    assert!(room.window.get_filled());
}

#[test]
fn full_screen_ends_when_im_not_in_the_room_any_more() {
    let room = room(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    let mut out = now("", &[]);
    (out.room, out.seat, out.wants, out.at) = (None, xove_core::now::Seat::Out, None, None);
    room.show(&out);
    assert!(!room.window.get_filled());
    assert!(!Watching::get(&room.window).get_filled());
}

#[test]
fn full_screen_goes_on_with_another_stream_when_the_one_i_watch_ends() {
    let room = room(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    room.show(&now("LEO camera,RAFA screen", &PEOPLE));
    assert!(room.window.get_filled() && big(&room) == ["LEO camera"]);
    assert_eq!(place(&room.window, "Leo's camera"), [0.0, 0.0, 1280.0, 720.0]);
}

#[test]
fn the_one_over_the_stage_is_inside_a_tall_stream_and_stays_in_when_the_window_shrinks() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let camera = "Bia's camera, over the stage";
    room.window.window().set_size(LogicalSize::new(1920.0, 1080.0));
    Watching::get(&room.window).invoke_set_corner(1.0, 1.0, 1.0);
    for (shape, corner) in [
        ([1920, 1080], [1920, 1080]),
        ([720, 1280], [1920, 1080]),
        ([1920, 1080], [720, 1280]),
        ([720, 1280], [720, 1280]),
    ] {
        room.has_shape("BIA screen", shape);
        room.has_shape("BIA camera", corner);
        for (wide, tall) in [(1920.0, 1080.0), (1280.0, 720.0)] {
            room.window.window().set_size(LogicalSize::new(wide, tall));
            settle();
            let [x, y, w, h] = place(&room.window, "Bia's screen");
            let [x2, y2, w2, h2] = place(&room.window, camera);
            assert!(
                x2 >= x && y2 >= y && x2 + w2 <= x + w && y2 + h2 <= y + h,
                "{shape:?} {corner:?} {wide}"
            );
        }
    }
}

#[test]
fn escape_puts_back_the_size_of_the_one_over_the_stage_and_only_that() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    press(&room.window, "Full screen");
    settle();
    let what = "Bia's camera, over the stage";
    let [x, y, _, h] = place(&room.window, what);
    let from = [x + 2.0, y + h - 2.0];
    goes(&room, from);
    settle();
    let before = place(&room.window, what);
    let watching = Watching::get(&room.window);
    let kept = || {
        let across = watching.get_corner_across();
        (across, watching.get_corner_down(), watching.get_corner_size())
    };
    let was = kept();
    takes(&room, from, [from[0] - 200.0, from[1] + 100.0], LEFT);
    assert!(place(&room.window, what)[2] > before[2] + 50.0);
    key(&room, Key::Escape);
    assert!(room.window.get_filled());
    // The same press doesn't pull it again.
    goes(&room, [from[0] - 250.0, from[1] + 120.0]);
    settle();
    assert!((place(&room.window, what)[2] - before[2]).abs() < 30.0);
    up(&room, [from[0] - 250.0, from[1] + 120.0], LEFT);
    settle();
    assert_eq!(kept(), was);
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn a_stream_that_ends_while_its_small_one_is_pulled_leaves_the_next_one_whole() {
    let room = room("BIA screen,BIA camera,LEO screen,LEO camera", &["BIA", "LEO"]);
    let [x, y, _, h] = place(&room.window, "Bia's camera, over the stage");
    let from = [x + 2.0, y + h - 2.0];
    takes(&room, from, [from[0] - 100.0, from[1] + 50.0], LEFT);
    room.show(&now("BIA screen,LEO screen,LEO camera", &["BIA", "LEO"]));
    up(&room, [from[0] - 100.0, from[1] + 50.0], LEFT);
    settle();
    assert!(!room.says("Bia's camera, over the stage"));
    press(&room.window, "Watch Leo's screen");
    settle();
    let [x, .., wide, _] = place(&room.window, "Leo's screen");
    let small = place(&room.window, "Leo's camera, over the stage");
    assert!(small[0] > x && small[2] < wide / 2.0);
}

#[test]
fn a_long_name_stays_inside_its_picture() {
    let long = "Maria Antônia de Souza e Conceição Albuquerque";
    let mut news = now(
        "BIA screen,LEO camera,RAFA screen,GIL screen",
        &["BIA", "LEO", "RAFA", "GIL"],
    );
    for stream in &mut news.room.as_mut().unwrap().streams {
        stream.name = format!("{} {long}", tag(&stream.code));
    }
    let room = Watched::new();
    room.show(&news);
    let watching = Watching::get(&room.window);
    let small = watching.get_small().row_data(0).unwrap().name;
    for many in [false, true] {
        watching.invoke_show_many(many);
        settle();
        let name = watching.get_big().row_data(0).unwrap().name;
        let what = format!("{name}'s screen");
        let [x, _, wide, _] = place(&room.window, &what);
        for piece in ElementQuery::from_root(&room.window)
            .match_inherits("Glass")
            .find_all()
        {
            let (there, size) = (piece.absolute_position(), piece.size());
            if there.x >= x && there.x < x + wide {
                assert!(
                    there.x + size.width <= x + wide + 0.5,
                    "many: {many}, {} wide",
                    size.width
                );
            }
        }
    }
    assert!(!small.is_empty());
}

#[test]
fn a_volume_at_nothing_is_muted_and_unmuting_brings_back_what_it_was() {
    let room = room("BIA screen", &["BIA"]);
    let watching = Watching::get(&room.window);
    let volume = |room: &Watched| {
        ElementHandle::find_by_accessible_label(&room.window, "Bia's volume")
            .next()
            .unwrap()
    };
    watching.invoke_set_volume("BIA screen".into(), 0.6);
    settle();
    watching.invoke_set_volume("BIA screen".into(), 0.0);
    settle();
    assert!(room.says("Turn Bia's sound on") && volume(&room).accessible_value().unwrap() == "0%");
    press(&room.window, "Turn Bia's sound on");
    settle();
    assert!(room.says("Mute Bia") && volume(&room).accessible_value().unwrap() == "60%");
    volume(&room).invoke_accessible_increment_action();
    settle();
    assert_eq!(volume(&room).accessible_value().unwrap(), "65%");
}

#[test]
fn the_quality_is_chosen_in_the_settings_and_goes_with_every_stream() {
    let room = many(ALL, &PEOPLE);
    press(&room.window, "Stream settings");
    settle();
    press(&room.window, "720p");
    settle();
    let watching = Watching::get(&room.window);
    assert_eq!(watching.get_quality(), "720");
    press(
        &room.window,
        "Watch Leo's camera"
            .replace("Watch ", "Take ")
            .as_str()
            .replace("camera", "camera out of multiview")
            .as_str(),
    );
    settle();
    room.show(&now("", &PEOPLE));
    room.show(&now(ALL, &PEOPLE));
    assert_eq!(watching.get_quality(), "720", "kept while the room is quiet");
}

#[test]
fn a_press_with_the_keyboard_ripples_from_what_it_was_on() {
    let room = room(ALL, &PEOPLE);
    let [x, y] = of(&room, "Watch Leo's camera");
    press(&room.window, "Watch Leo's camera");
    let from = Pressed::get(&room.window);
    assert!((from.get_x() - x).abs() < 1.0 && (from.get_y() - y).abs() < 1.0);
}

#[test]
fn with_animations_on_the_controls_and_the_places_end_right() {
    let room = room(ALL, &PEOPLE);
    set_motion_preference(MotionPreference::NoPreference);
    let watching = Watching::get(&room.window);
    let before = place(&room.window, "Watch Leo's camera");
    press(&room.window, "Multiview");
    for _ in 0..10 {
        mock_elapsed_time(Duration::from_millis(16));
        slint::platform::update_timers_and_animations();
    }
    assert!(watching.get_glides());
    let half = place(&room.window, "Leo's camera");
    // News that comes meanwhile moves nothing.
    room.inside.follow();
    slint::platform::update_timers_and_animations();
    let same = place(&room.window, "Leo's camera");
    assert!(
        (same[0] - half[0]).abs() < 1.0 && (same[1] - half[1]).abs() < 1.0,
        "{half:?} {same:?}"
    );
    settle();
    let whole = place(&room.window, "Leo's camera");
    assert!(
        half[2] > before[2] && half[2] < whole[2],
        "{before:?} {half:?} {whole:?}"
    );
    assert!(!watching.get_glides());
    press(&room.window, "One stream");
    rests();
    assert_eq!(place(&room.window, "Watch Leo's camera"), before);
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn the_controls_leave_after_escape_with_the_mouse_on_the_picture() {
    let room = room(ALL, &PEOPLE);
    press(&room.window, "Full screen");
    settle();
    goes(&room, of(&room, "Bia's screen"));
    settle();
    key(&room, Key::Escape);
    goes(&room, of(&room, "Bia's screen"));
    settle();
    rests();
    assert!(!room.window.get_filled() && !shows(&room, "Mute Bia"));
}

#[test]
fn escape_leaves_full_screen_after_a_click_on_a_small_one_and_two_on_the_stage() {
    let room = room(ALL, &PEOPLE);
    click(&room, of(&room, "Watch Leo's camera"));
    settle();
    let there = of(&room, "Leo's camera");
    goes(&room, there);
    settle();
    for _ in 0..2 {
        down(&room, there, LEFT);
        up(&room, there, LEFT);
    }
    settle();
    assert!(room.window.get_filled());
    key(&room, Key::Escape);
    assert!(!room.window.get_filled());
}

#[test]
fn side_by_side_with_my_own_first_someone_else_is_heard() {
    let room = many("HUGO screen,BIA screen", &["BIA"]);
    assert!(
        room.heard()
            .iter()
            .any(|(sound, loud)| sound.starts_with("BIA") && *loud > 0.0)
    );
}

#[test]
fn the_line_on_a_small_one_changes_how_loud_it_is_and_never_drags_it() {
    let room = room(ALL, &PEOPLE);
    goes(&room, of(&room, "Watch Leo's camera"));
    settle();
    goes(&room, of(&room, "Turn Leo's sound on"));
    settle();
    let there = of(&room, "Leo's volume");
    takes(&room, there, [there[0] + 200.0, 300.0], LEFT);
    up(&room, [there[0] + 200.0, 300.0], LEFT);
    settle();
    assert!(!Watching::get(&room.window).get_many());
    assert!(room.heard().contains(&("LEO Voice".to_owned(), 1.0)));
}

#[test]
fn the_button_on_a_small_one_adds_it_and_doesnt_count_as_a_click_on_it() {
    let room = room(ALL, &PEOPLE);
    goes(&room, of(&room, "Watch Leo's camera"));
    settle();
    click(&room, of(&room, "Watch Leo's camera side by side with the stage"));
    settle();
    assert_eq!(big(&room), ["BIA screen", "LEO camera"]);
}

#[test]
fn two_quick_clicks_beside_a_tall_stream_fill_the_screen_too() {
    let room = room("BIA screen", &["BIA"]);
    room.has_shape("BIA screen", [720, 1280]);
    let [x, y] = of(&room, "Bia's screen");
    let there = [x - 300.0, y];
    goes(&room, there);
    settle();
    for _ in 0..2 {
        down(&room, there, LEFT);
        up(&room, there, LEFT);
    }
    settle();
    assert!(room.window.get_filled());
}

#[test]
fn the_row_and_the_switch_in_every_size() {
    let all = [
        "BIA screen",
        "LEO camera",
        "RAFA screen",
        "GIL screen",
        "ANA screen",
        "DAVI screen",
    ];
    let room = Watched::new();
    let mut crossed = vec![];
    for (wide, tall) in [
        (1080.0, 1920.0),
        (1280.0, 720.0),
        (1366.0, 768.0),
        (1440.0, 900.0),
        (1600.0, 900.0),
        (1920.0, 1080.0),
    ] {
        room.window.window().set_size(LogicalSize::new(wide, tall));
        for count in 2..=all.len() {
            room.show(&now(
                &all[..count].join(","),
                &["BIA", "LEO", "RAFA", "GIL", "ANA", "DAVI"],
            ));
            let switch = place(&room.window, "One stream")[0];
            let row = Watching::get(&room.window).get_small();
            let last = row.row_data(row.row_count() - 1).unwrap();
            let [x, _, across, _] = place(
                &room.window,
                &format!(
                    "Watch {}'s {}",
                    last.name,
                    if last.camera { "camera" } else { "screen" }
                ),
            );
            if x + across > switch {
                crossed.push(format!(
                    "{wide}: {} small, {:.0} px",
                    count - 1,
                    x + across - switch
                ));
            }
        }
    }
    assert!(crossed.is_empty(), "{crossed:?}");
}

fn the_next_after_the_sound_is_the_volume(motion: MotionPreference) -> bool {
    let room = room("BIA screen,LEO camera", &["BIA", "LEO"]);
    set_motion_preference(motion);
    assert!(tab_to(&room, "Turn Leo's sound on"));
    key(&room, Key::Tab);
    is_on(&room, "Leo's volume")
}

#[test]
fn the_keyboard_reaches_the_volume_of_a_small_one_with_animations_off() {
    assert!(the_next_after_the_sound_is_the_volume(MotionPreference::Reduced));
}

#[test]
fn the_keyboard_reaches_the_volume_of_a_small_one_with_animations_on() {
    assert!(the_next_after_the_sound_is_the_volume(
        MotionPreference::NoPreference
    ));
}

/// With Ctrl held, as Windows sends it.
fn with_ctrl(room: &Watched, key: Key) {
    let window = room.window.window();
    let ctrl: SharedString = Key::Control.into();
    let text: SharedString = key.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    window.dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    settle();
}

#[test]
fn ctrl_and_an_arrow_change_the_places_of_two_streams() {
    let room = many(ALL, &PEOPLE);
    let across = |who: &str| place(&room.window, who)[..2].to_vec();
    let (bia, leo) = (across("Bia's screen"), across("Leo's camera"));
    assert!(tab_to(&room, "Take Bia's screen out of multiview"));
    with_ctrl(&room, Key::LeftArrow);
    assert_eq!(across("Bia's screen"), bia, "it's the first already");
    with_ctrl(&room, Key::RightArrow);
    assert_eq!((across("Leo's camera"), across("Bia's screen")), (bia, leo));
    assert!(
        is_on(&room, "Take Bia's screen out of multiview"),
        "it goes along"
    );
    with_ctrl(&room, Key::LeftArrow);
    assert_eq!(across("Bia's screen"), place(&room.window, "Bia's screen")[..2]);
}

#[test]
fn the_pointer_hides_only_in_full_screen_and_with_the_controls() {
    let room = room(ALL, &PEOPLE);
    let watching = Watching::get(&room.window);
    let hides = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let said = hides.clone();
    watching.on_hide_pointer(move |hides| said.borrow_mut().push(hides));
    let there = of(&room, "Bia's screen");
    goes(&room, there);
    rests();
    assert!(hides.borrow().is_empty(), "not in the window");
    watching.set_filled(true);
    settle();
    goes(&room, [there[0] + 9.0, there[1]]);
    rests();
    assert_eq!(hides.take().last(), Some(&true));
    goes(&room, [there[0] + 40.0, there[1]]);
    settle();
    assert_eq!(hides.take(), [false]);
    rests();
    assert_eq!(hides.take(), [true]);
    watching.set_filled(false);
    settle();
    assert_eq!(hides.take(), [false], "it's back with the window");
}

#[test]
fn the_one_over_the_stage_never_covers_its_controls() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let watching = Watching::get(&room.window);
    for (across, down) in [(0.0, 0.0), (0.0, 1.0), (0.0, 0.5), (1.0, 0.0), (0.03, 0.97)] {
        watching.invoke_set_corner(across, down, 0.3);
        goes(&room, of(&room, "Bia's screen"));
        settle();
        let over = place(&room.window, "Bia's camera, over the stage");
        let sound = place(&room.window, "Mute Bia's screen");
        let apart = sound[0] >= over[0] + over[2]
            || sound[0] + sound[2] <= over[0]
            || sound[1] >= over[1] + over[3]
            || sound[1] + sound[3] <= over[1];
        assert!(apart, "{across} {down}: {sound:?} under {over:?}");
    }
}

#[test]
fn the_pointer_is_there_while_its_on_the_small_one_and_moves() {
    let room = room("BIA screen,BIA camera", &["BIA"]);
    let watching = Watching::get(&room.window);
    let hidden = std::rc::Rc::new(std::cell::Cell::new(false));
    let said = hidden.clone();
    watching.on_hide_pointer(move |hides| said.set(hides));
    watching.set_filled(true);
    settle();
    let there = of(&room, "Bia's camera, over the stage");
    goes(&room, there);
    rests();
    assert!(hidden.get());
    goes(&room, [there[0] + 5.0, there[1]]);
    settle();
    assert!(!hidden.get(), "it moved");
    goes(&room, of(&room, "Minimize"));
    rests();
    assert!(!hidden.get(), "it's on a button");
    let there = of(&room, "Bia's camera, over the stage");
    goes(&room, there);
    down(&room, there, LEFT);
    goes(&room, [there[0] - 60.0, there[1] + 30.0]);
    rests();
    assert!(!hidden.get(), "it's being taken somewhere");
    up(&room, [there[0] - 60.0, there[1] + 30.0], LEFT);
}

#[test]
fn ctrl_and_an_arrow_work_from_how_loud_it_is_too() {
    let room = many(ALL, &PEOPLE);
    let across = |who: &str| place(&room.window, who)[..2].to_vec();
    let bia = across("Bia's screen");
    assert!(tab_to(&room, "Bia's volume"));
    with_ctrl(&room, Key::RightArrow);
    assert_eq!(across("Leo's camera"), bia);
}

#[test]
fn my_camera_is_there_as_any_other_with_no_sound_and_no_share_buttons() {
    let room = room("HUGO camera", &["BIA"]);
    if big(&room) != ["HUGO camera"] {
        click(&room, of(&room, "Your camera"));
        settle();
    }
    assert_eq!(big(&room), ["HUGO camera"]);
    goes(&room, of(&room, "Your camera"));
    settle();
    assert!(room.says("Your camera") && room.says("Your camera is on"));
    for not in [
        "Mute Hugo",
        "Turn Hugo's sound on",
        "Stop sharing",
        "Hugo's camera",
        "Loading Hugo's camera",
    ] {
        assert!(!room.says(not), "{not}");
    }
    // My screen beside it: each is said by its own name.
    room.show(&now("HUGO camera,HUGO screen", &["BIA"]));
    settle();
    assert!(room.says("Your camera") || room.says("Show your camera"));
    assert!(!room.says("Hugo's camera") && !room.says("Hugo's screen"));
}
