//! Picture in picture over the other programs: how it goes out, what each window has meanwhile, and how it comes back.
use crate::{
    Moving, OverWindow, Pip, Sharing, Squares, TileAt, Watching,
    e2e_stage::{big, click, goes, is_on, key, many, of, room, shows, tab_to},
    over::{Desk, Over},
    place::{Rect, Screen},
    room::tests::{Watched, now, place, settle, told_of},
    rooms::tests::press,
    streams::{
        card::tests::drawing,
        feed::tests::{coloured, grey},
    },
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, LogicalPosition, Model,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_core::{room::Kind, view::Which};

pub(crate) const ALL: &str = "BIA screen,BIA camera,LEO camera,RAFA screen";
pub(crate) const PEOPLE: [&str; 3] = ["BIA", "LEO", "RAFA"];
const LEFT: PointerEventButton = PointerEventButton::Left;
pub(crate) const POPS: &str = "Picture in picture";
pub(crate) const EXIT: &str = "Exit picture in picture";
pub(crate) const BACK: &str = "Back to the room";
const SAYS: &str = "Bia's screen is in picture in picture";

pub(crate) fn screen(x: i32, scale: f64) -> Screen {
    let whole = Rect {
        x,
        y: 0,
        width: 1920,
        height: 1080,
    };
    Screen {
        whole,
        free: Rect {
            height: 1032,
            ..whole
        },
        scale,
        main: x == 0,
    }
}

pub(crate) type Screens = Rc<RefCell<Vec<Screen>>>;

/// A room whose small picture can go over the other programs, on made-up screens.
pub(crate) fn ready(room: Watched) -> (Watched, Rc<Over>, Screens) {
    let screens: Screens = Rc::new(RefCell::new(vec![screen(0, 1.0)]));
    room.inside.may_go_over(Desk::Made(screens.clone()));
    settle();
    let over = room.inside.its_window().expect("I'm watching");
    room.window.set_in_room("SOFA".into());
    let weak = room.window.as_weak();
    room.window
        .on_choose_room(move |code| weak.unwrap().set_open(code));
    (room, over, screens)
}

pub(crate) fn watching() -> (Watched, Rc<Over>, Screens) {
    ready(room(ALL, &PEOPLE))
}

/// Bia's screen is out, put there by its button.
pub(crate) fn out() -> (Watched, Rc<Over>, Screens) {
    let all = watching();
    press(&all.0.window, POPS);
    settle();
    all
}

pub(crate) fn elsewhere(room: &Watched, yes: bool) {
    room.window.invoke_elsewhere(yes);
    settle();
}

pub(crate) fn in_it<'a>(over: &'a Over, what: &str) -> Option<ElementHandle> {
    let window: &'a OverWindow = &over.window;
    ElementHandle::find_by_accessible_label(window, what).next()
}

pub(crate) fn there(over: &Over, what: &str) -> [f32; 2] {
    let piece = in_it(over, what).expect(what);
    let (at, size) = (piece.absolute_position(), piece.size());
    [at.x + size.width / 2.0, at.y + size.height / 2.0]
}

pub(crate) fn points(over: &Over, [x, y]: [f32; 2]) {
    let position = LogicalPosition::new(x, y);
    over.window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
}

pub(crate) fn button(over: &Over, [x, y]: [f32; 2], down: bool) {
    let (position, button) = (LogicalPosition::new(x, y), LEFT);
    over.window.window().dispatch_event(if down {
        WindowEvent::PointerPressed { position, button }
    } else {
        WindowEvent::PointerReleased { position, button }
    });
}

pub(crate) fn clicks(over: &Over, what: &str) {
    points(over, inside(over));
    settle();
    let at = there(over, what);
    points(over, at);
    settle();
    button(over, at, true);
    button(over, at, false);
    settle();
}

/// Of what it shows, where there's nothing over it.
pub(crate) fn inside(over: &Over) -> [f32; 2] {
    let [x, y, wide, tall] = over.at();
    [x + wide * 0.4, y + tall * 0.6]
}

pub(crate) fn near(one: [f32; 4], other: [f32; 4]) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| (one - other).abs() < 1.5)
}

pub(crate) fn is_out(over: &Over) -> bool {
    over.is_shown() && over.pip().get_on()
}

pub(crate) fn is_inside(room: &Watched) -> bool {
    Pip::get(&room.window).get_on()
}

/// A room where everything moves, drawn by the graphics card. None on a computer without one.
fn moving() -> Option<(Watched, Rc<Over>, Screens)> {
    let (device, queue) = drawing()?;
    let room = Watched::new();
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(&room.window).set_still(false);
    Squares::get(&room.window).set_plain(false);
    room.inside.draws_on(&device, &queue);
    room.show(&now(ALL, &PEOPLE));
    for (code, kind) in [
        ("BIA", Kind::Screen),
        ("BIA", Kind::Camera),
        ("LEO", Kind::Camera),
        ("RAFA", Kind::Screen),
    ] {
        coloured(&room.feeds, &Which::new(code, kind));
    }
    let all = ready(room);
    draws(&all.0, 1500);
    Some(all)
}

fn draws(room: &Watched, millis: u64) {
    for _ in 0..millis / 10 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
        room.inside.draws(Duration::from_millis(10));
    }
}

fn is_there(moving: &Moving) -> bool {
    moving.picture.size().width > 0
}

fn stage(room: &Watched) -> [f32; 4] {
    place(&room.window, "Bia's screen")
}

#[test]
fn its_button_at_the_top_middle_of_the_stream_puts_it_over_the_other_programs() {
    let (room, over, _) = watching();
    let [x, y, wide, tall] = stage(&room);
    goes(&room, [x + wide * 0.4, y + tall * 0.5]);
    settle();
    assert!(shows(&room, POPS));
    let its = place(&room.window, POPS);
    assert!((its[0] + its[2] / 2.0 - x - wide / 2.0).abs() < 1.0, "{its:?}");
    assert!(its[1] > y && its[1] < y + 24.0);
    assert!(!over.is_shown());
    let at = of(&room, POPS);
    click(&room, at);
    settle();
    assert!(is_out(&over) && !is_inside(&room));
    assert_eq!(over.pip().get_stream().id, "BIA screen");
    assert!(in_it(&over, "Bia, picture in picture").is_some());
}

#[test]
fn its_hint_is_under_it() {
    let (room, _, _) = watching();
    let at = of(&room, POPS);
    goes(&room, at);
    settle();
    settle();
    let hint = crate::Hinting::get(&room.window);
    assert_eq!((hint.get_on(), hint.get_name().as_str()), (true, POPS));
    assert_eq!(hint.get_at(), crate::HintAt::Below);
}

#[test]
fn meanwhile_the_stage_says_where_it_is_and_has_the_way_back() {
    let (room, over, _) = out();
    assert!(shows(&room, SAYS) && shows(&room, EXIT));
    let [_, words, ..] = place(&room.window, SAYS);
    let [_, exit, ..] = place(&room.window, EXIT);
    assert!(exit > words);
    for gone in ["Bia's screen", POPS, "Mute Bia's screen", "Swap with the stage"] {
        assert!(!room.says(gone), "{gone}");
    }
    assert!(room.says("Watch Leo's camera"), "the room's row stays");
    // The stage's own isn't downloaded, and the small one is, at its size.
    assert!(big(&room).is_empty(), "{:?}", room.seen());
    let [.., wide, _] = over.at();
    assert_eq!(room.sizes()[0].2[0], wide.round() as u32);
    click(&room, of(&room, EXIT));
    settle();
    assert!(!over.is_shown() && !over.pip().get_on() && !is_inside(&room));
    assert!(!room.says(SAYS) && !room.says(EXIT));
    assert!(room.says("Bia's screen") && room.says(POPS));
    assert_eq!(big(&room), ["BIA screen"]);
}

#[test]
fn in_the_room_the_small_ones_x_is_the_way_back_and_theres_no_other() {
    let (room, over, _) = out();
    assert!(in_it(&over, EXIT).is_some());
    assert!(in_it(&over, BACK).is_none() && in_it(&over, "Close").is_none());
    clicks(&over, EXIT);
    assert!(!is_out(&over) && room.says("Bia's screen"));
    assert_eq!(big(&room), ["BIA screen"]);
    // It can go out again.
    press(&room.window, POPS);
    settle();
    assert!(is_out(&over));
}

#[test]
fn another_program_puts_it_out_by_itself_and_its_back_with_me() {
    let (room, over, _) = watching();
    elsewhere(&room, true);
    assert!(is_out(&over));
    assert!(in_it(&over, BACK).is_some() && in_it(&over, "Close").is_some());
    assert!(in_it(&over, EXIT).is_none());
    elsewhere(&room, false);
    assert!(!is_out(&over) && !is_inside(&room));
    assert_eq!(big(&room), ["BIA screen"], "right to the stage");
    // From another page it's inside again.
    room.window.set_open("".into());
    settle();
    assert!(is_inside(&room) && !is_out(&over));
    elsewhere(&room, true);
    assert!(is_out(&over) && !is_inside(&room));
    elsewhere(&room, false);
    assert!(is_inside(&room) && !is_out(&over) && !over.is_shown());
}

#[test]
fn turned_off_in_the_settings_only_its_button_puts_it_out() {
    let (room, over, _) = watching();
    let watching = Watching::get(&room.window);
    press(&room.window, "Stream settings");
    settle();
    press(&room.window, "Auto picture in picture");
    settle();
    assert!(!watching.get_pip_by_itself());
    elsewhere(&room, true);
    assert!(!is_out(&over) && !is_inside(&room));
    assert_eq!(big(&room), ["BIA screen"], "it stays on the stage");
    elsewhere(&room, false);
    press(&room.window, POPS);
    settle();
    assert!(is_out(&over));
}

#[test]
fn put_out_by_hand_it_stays_out_wherever_i_go() {
    let (room, over, _) = out();
    elsewhere(&room, true);
    assert!(is_out(&over));
    assert!(
        in_it(&over, BACK).is_some(),
        "over another program, that's what it needs"
    );
    elsewhere(&room, false);
    assert!(is_out(&over) && in_it(&over, EXIT).is_some());
    room.window.set_open("".into());
    settle();
    assert!(is_out(&over) && !is_inside(&room));
    assert!(in_it(&over, BACK).is_some() && in_it(&over, "Close").is_some());
}

#[test]
fn nothing_goes_out_when_i_watch_nothing() {
    let (room, over, _) = watching();
    room.show(&now("", &PEOPLE));
    elsewhere(&room, true);
    assert!(!over.is_shown());
    room.show(&now(ALL, &PEOPLE));
    assert!(!over.is_shown(), "what begins later doesn't bring it");
}

#[test]
fn back_to_the_room_goes_right_to_the_stage_from_any_page() {
    let (room, over, _) = watching();
    room.window.set_open("".into());
    settle();
    elsewhere(&room, true);
    clicks(&over, BACK);
    assert_eq!(room.window.get_open(), "SOFA");
    assert!(!is_out(&over) && !is_inside(&room));
    assert_eq!(big(&room), ["BIA screen"]);
}

#[test]
fn close_takes_it_away_and_the_stage_is_there_when_im_back() {
    let (room, over, _) = watching();
    elsewhere(&room, true);
    clicks(&over, "Close");
    assert!(!over.is_shown());
    room.show(&now(ALL, &PEOPLE));
    assert!(!over.is_shown(), "not again by itself");
    elsewhere(&room, false);
    assert_eq!(big(&room), ["BIA screen"]);
    elsewhere(&room, true);
    assert!(is_out(&over), "the next time, it goes out again");
}

/// Everything in it that has a name.
fn pieces(all: impl Iterator<Item = ElementHandle>) -> Vec<String> {
    let mut all: Vec<String> = all
        .filter_map(|piece| Some(piece.accessible_label()?.to_string()))
        .filter(|name| !name.is_empty())
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

#[test]
fn its_the_same_piece_in_both_windows() {
    let crowd = "BIA screen,BIA camera,LEO camera,RAFA screen,GIL screen,NINA screen,DAVI camera";
    let (room, over, _) = ready(room(crowd, &["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"]));
    room.window.set_open("".into());
    settle();
    let TileAt { x, y, width, height } = room.window.get_pip_at();
    goes(&room, [x + width * 0.4, y + height * 0.6]);
    settle();
    let roles = [AccessibleRole::Button, AccessibleRole::Slider];
    let of_inside = roles.map(|role| {
        let all = ElementQuery::from_root(&room.window)
            .match_inherits("PictureInPicture")
            .match_descendants()
            .match_accessible_role(role);
        pieces(all.find_all().into_iter())
    });
    elsewhere(&room, true);
    points(&over, inside(&over));
    settle();
    let of_over = roles.map(|role| {
        let all = ElementQuery::from_root(&over.window)
            .match_inherits("PictureInPicture")
            .match_descendants()
            .match_accessible_role(role);
        pieces(all.find_all().into_iter())
    });
    assert_eq!(of_inside, of_over);
    let [buttons, _] = of_over;
    for one in [
        BACK,
        "Close",
        "Mute Bia's screen",
        "Swap with the camera",
        "Watch Leo",
        "2 more streams",
    ] {
        assert!(buttons.iter().any(|name| name == one), "{one}: {buttons:?}");
    }
}

#[test]
fn choosing_one_of_its_row_and_its_sound_are_the_rooms() {
    let (room, over, _) = out();
    clicks(&over, "Mute Bia's screen");
    assert!(!room.heard().contains(&("BIA Screen".to_owned(), 1.0)));
    clicks(&over, "Watch Leo");
    assert_eq!(over.pip().get_stream().id, "LEO camera");
    assert!(room.says("Leo's camera is in picture in picture"));
    // And one of the room's row shows in it too.
    press(&room.window, "Watch Rafa's screen");
    settle();
    assert_eq!(over.pip().get_stream().id, "RAFA screen");
    assert!(is_out(&over));
    press(&room.window, EXIT);
    settle();
    assert_eq!(big(&room), ["RAFA screen"]);
}

#[test]
fn when_it_ends_the_next_one_takes_its_place_and_after_the_last_its_gone() {
    let (room, over, _) = out();
    room.show(&now("LEO camera", &PEOPLE));
    assert_eq!(over.pip().get_stream().id, "LEO camera");
    room.show(&now("", &PEOPLE));
    assert!(!over.is_shown() && !room.says(EXIT));
    assert!(room.says("No one is sharing"));
}

#[test]
fn my_own_has_stop_sharing_and_only_a_whole_screen_leaves_it_out_of_whats_captured() {
    let (room, over, _) = ready(room("HUGO screen", &PEOPLE));
    let sharing = Sharing::get(&room.window);
    press(&room.window, POPS);
    settle();
    assert!(room.says("Your screen is in picture in picture"));
    assert!(in_it(&over, "Your screen, picture in picture").is_some());
    assert!(!over.is_left_out() && !sharing.get_left_out(), "I share a window");
    sharing.set_is_screen(true);
    settle();
    assert!(over.is_left_out() && sharing.get_left_out());
    // Xovê's window is on that screen, and the small one isn't in it.
    sharing.set_covered(true);
    room.inside.follow();
    settle();
    assert_eq!(over.pip().get_loading(), "You are sharing your screen");
    sharing.set_is_screen(false);
    settle();
    assert!(!over.is_left_out());
    assert!(in_it(&over, "Stop sharing").is_none(), "my controls have it");
}

#[test]
fn inside_again_its_never_left_out_of_whats_captured() {
    let (room, over, _) = out();
    Sharing::get(&room.window).set_is_screen(true);
    settle();
    assert!(over.is_left_out());
    press(&room.window, EXIT);
    settle();
    assert!(!over.is_left_out() && !Sharing::get(&room.window).get_left_out());
}

#[test]
fn the_keyboard_goes_to_the_way_back_and_from_there_to_its_button() {
    let (room, over, _) = watching();
    assert!(tab_to(&room, POPS));
    key(&room, Key::Return);
    assert!(is_out(&over));
    assert!(
        is_on(&room, EXIT),
        "{:?} {:?}",
        crate::e2e_stage::ring(&room.window),
        place(&room.window, EXIT)
    );
    key(&room, Key::Return);
    assert!(!is_out(&over));
    assert!(is_on(&room, POPS));
}

#[test]
fn from_full_screen_the_room_is_back() {
    let (room, over, _) = watching();
    Watching::get(&room.window).set_filled(true);
    settle();
    press(&room.window, POPS);
    settle();
    assert!(is_out(&over) && !Watching::get(&room.window).get_filled());
    assert!(room.says(EXIT));
}

#[test]
fn the_api_hears_that_it_plays_over_another_program() {
    let (room, over, _) = ready(many(ALL, &PEOPLE));
    for id in ["BIA screen", "LEO camera", "RAFA screen"] {
        let (code, kind) = id.split_once(' ').unwrap();
        let kind = if kind == "screen" {
            Kind::Screen
        } else {
            Kind::Camera
        };
        grey(&room.feeds, &Which::new(code, kind), [16, 9]);
    }
    room.inside.follow();
    let told = || told_of(&room).map(|what| (what.also.len(), what.full_screen, what.over));
    assert_eq!(told(), Some((2, false, false)));
    elsewhere(&room, true);
    assert!(is_out(&over));
    assert_eq!(told(), Some((0, false, true)), "only one is in it");
    elsewhere(&room, false);
    assert_eq!(told(), Some((2, false, false)));
}

#[test]
fn from_multiview_the_one_i_last_watched_goes_and_all_are_there_when_im_back() {
    let (room, over, _) = ready(many(ALL, &PEOPLE));
    let had = big(&room);
    assert!(!room.says(POPS), "it's for one stream");
    elsewhere(&room, true);
    assert_eq!(over.pip().get_stream().id, "BIA screen");
    assert!(big(&room).is_empty() && room.says(SAYS));
    elsewhere(&room, false);
    assert_eq!(big(&room), had);
}

#[test]
fn it_goes_anywhere_on_its_screen_and_its_place_is_the_same_inside() {
    let (room, over, _) = watching();
    elsewhere(&room, true);
    let first = over.at();
    // As in the drawing, but for the taskbar.
    assert!(near(first, [1466.0, 765.0, 432.0, 243.0]), "{first:?}");
    let from = inside(&over);
    points(&over, from);
    settle();
    button(&over, from, true);
    let to = [from[0] - 5000.0, from[1] - 5000.0];
    points(&over, [from[0] - 20.0, from[1]]);
    points(&over, to);
    assert!(near(over.at(), [12.0, 12.0, 432.0, 243.0]), "{:?}", over.at());
    button(&over, to, false);
    settle();
    assert!(near(over.at(), [12.0, 12.0, 432.0, 243.0]), "it stays there");
    let kept = Pip::get(&room.window);
    assert_eq!((kept.get_across(), kept.get_down()), (0.0, 0.0));
    // By a corner, with its shape.
    let corner = [12.0 + 432.0, 12.0 + 243.0];
    points(&over, corner);
    settle();
    button(&over, corner, true);
    points(&over, [corner[0] + 160.0, corner[1] + 90.0]);
    button(&over, [corner[0] + 160.0, corner[1] + 90.0], false);
    settle();
    assert!(near(over.at(), [12.0, 12.0, 592.0, 333.0]), "{:?}", over.at());
    assert!((kept.get_size() * 1.2 - 592.0).abs() < 1.5);
}

#[test]
fn dragged_to_another_screen_it_stays_under_the_mouse_and_lives_there() {
    let (room, over, screens) = watching();
    screens.borrow_mut().push(screen(1920, 1.5));
    elsewhere(&room, true);
    let from = inside(&over);
    let [x, y, wide, tall] = over.at();
    let part = [(from[0] - x) / wide, (from[1] - y) / tall];
    points(&over, from);
    settle();
    button(&over, from, true);
    points(&over, [1900.0, 500.0]);
    // It's looked at with the mouse on the other one.
    over.goes_along([2820, 540]);
    let mouse = [900.0 / 1.5, 540.0 / 1.5];
    let [x, y, wide, tall] = over.at();
    assert_eq!(over.screen().map(|screen| screen.whole.x), Some(1920));
    assert!((x + part[0] * wide - mouse[0]).abs() < 1.5, "{x} {wide}");
    assert!((y + part[1] * tall - mouse[1]).abs() < 1.5, "{y} {tall}");
    points(&over, [mouse[0] + 30.0, mouse[1]]);
    assert!((over.at()[0] - x - 30.0).abs() < 1.5);
    let last = over.at();
    button(&over, [mouse[0] + 30.0, mouse[1]], false);
    settle();
    assert!(near(over.at(), last), "{:?} {last:?}", over.at());
    assert_eq!(Pip::get(&room.window).get_screen(), "1920,0");
    // The next time it goes there again, and without that screen, to Xovê's.
    elsewhere(&room, false);
    elsewhere(&room, true);
    assert_eq!(over.screen().map(|screen| screen.whole.x), Some(1920));
    screens.borrow_mut().pop();
    over.follows_the_screens();
    settle();
    assert_eq!(over.screen().map(|screen| screen.whole.x), Some(0));
    let [x, y, wide, tall] = over.at();
    assert!(x + wide <= 1909.0 && y + tall <= 1021.0);
}

#[test]
fn the_mouse_goes_past_it_but_on_the_picture_its_corners_and_its_row() {
    let (room, over, _) = watching();
    elsewhere(&room, true);
    let [x, y, wide, tall] = over.at();
    let takes = |x: f32, y: f32| over.window.invoke_takes(x, y);
    assert!(takes(x + 10.0, y + 10.0) && takes(x - 3.0, y - 3.0) && takes(x + wide + 3.0, y + tall + 3.0));
    assert!(!takes(x - 20.0, y) && !takes(100.0, 100.0));
    assert!(!takes(x + 50.0, y - 40.0), "its row doesn't show");
    points(&over, inside(&over));
    settle();
    assert!(takes(x + 50.0, y - 40.0));
    // Held, it's followed anywhere.
    button(&over, inside(&over), true);
    points(&over, [300.0, 300.0]);
    assert!(takes(1.0, 1.0));
    button(&over, [300.0, 300.0], false);
}

#[test]
fn only_the_picture_travels_from_the_stage_and_its_controls_come_when_it_lands() {
    let Some((room, over, _)) = moving() else { return };
    let from = stage(&room);
    press(&room.window, POPS);
    assert!(near(over.at(), from), "{:?} {from:?}", over.at());
    let pip = over.pip();
    assert!(pip.get_travels() && is_there(&pip.get_moving()));
    draws(&room, 100);
    let way = over.at();
    assert!(way[2] < from[2] && way[2] > 440.0, "{way:?}");
    points(&over, [way[0] + way[2] / 2.0, way[1] + way[3] / 2.0]);
    let close = in_it(&over, EXIT).unwrap();
    assert!(close.computed_opacity() < 0.01, "not on its way");
    draws(&room, 500);
    assert!(!pip.get_travels());
    // What's under the stage stays free.
    let [x, y, wide, tall] = over.at();
    assert!(y + tall < from[1] + from[3], "{y} {tall} {from:?}");
    points(&over, [x + wide * 0.4, y + tall * 0.6]);
    draws(&room, 300);
    assert!(in_it(&over, EXIT).unwrap().computed_opacity() > 0.9);
}

#[test]
fn back_on_the_stage_the_small_one_goes_in_squares_and_the_big_one_comes_in_squares() {
    let Some((room, over, _)) = moving() else { return };
    press(&room.window, POPS);
    draws(&room, 1000);
    let (inside, pip) = (Pip::get(&room.window), over.pip());
    press(&room.window, EXIT);
    draws(&room, 150);
    assert!(over.is_shown() && !pip.get_on() && pip.get_goes());
    assert!(
        pip.get_goes_moving().squares.size().width > 0,
        "the small one goes in squares"
    );
    assert_eq!(inside.get_returns(), "BIA screen");
    assert!(
        inside.get_returns_moving().squares.size().width > 0,
        "and the big one comes"
    );
    for later in ["Bia's screen", POPS, "Mute Bia's screen"] {
        assert!(!shows(&room, later), "{later}");
    }
    draws(&room, 600);
    assert!(inside.get_returns().is_empty() && !pip.get_goes() && !over.is_shown());
    assert!(room.says("Bia's screen") && room.says(POPS));
    assert!((over.at()[2] - 432.0).abs() < 0.1, "nothing grew");
}

#[test]
fn between_the_two_windows_it_glides_from_where_it_was() {
    let Some((room, over, _)) = moving() else { return };
    room.window.set_open("".into());
    draws(&room, 1000);
    let TileAt { x, y, width, height } = room.window.get_pip_at();
    let was = [x, y, width, height];
    room.window.invoke_elsewhere(true);
    assert!(near(over.at(), was), "{:?} {was:?}", over.at());
    assert!(is_there(&over.pip().get_moving()));
    draws(&room, 600);
    assert!(is_out(&over) && !is_inside(&room) && !over.pip().get_travels());
    let was = over.at();
    room.window.invoke_elsewhere(false);
    let TileAt { x, y, width, height } = room.window.get_pip_at();
    assert!(near([x, y, width, height], was));
    draws(&room, 600);
    assert!(is_inside(&room) && !over.is_shown() && !Pip::get(&room.window).get_travels());
}

#[test]
fn it_can_be_turned_around_at_any_moment_and_nothing_stays_behind() {
    let Some((room, over, _)) = moving() else { return };
    for (yes, millis) in [
        (true, 120),
        (false, 90),
        (true, 30),
        (false, 20),
        (true, 200),
        (false, 60),
    ] {
        room.window.invoke_elsewhere(yes);
        draws(&room, millis);
    }
    draws(&room, 1500);
    let (inside, pip) = (Pip::get(&room.window), over.pip());
    assert!(!over.is_shown() && !pip.get_on() && !pip.get_goes() && !pip.get_travels());
    assert!(!inside.get_on() && !inside.get_out() && inside.get_returns().is_empty());
    assert_eq!(big(&room), ["BIA screen"]);
    room.window.set_open("".into());
    draws(&room, 100);
    for (yes, millis) in [(true, 20), (false, 20), (true, 60), (false, 30), (true, 90)] {
        room.window.invoke_elsewhere(yes);
        draws(&room, millis);
    }
    draws(&room, 1500);
    assert!(is_out(&over) && !is_inside(&room));
    assert!(is_there(&pip.get_moving()));
}

#[test]
fn one_thats_still_coming_goes_out_too() {
    let Some((room, over, _)) = moving() else { return };
    press(&room.window, "Watch Rafa's screen");
    draws(&room, 60);
    press(&room.window, POPS);
    draws(&room, 1500);
    let moving = over.pip().get_moving();
    assert!(is_there(&moving) && moving.squares.size().width == 0);
}

#[test]
fn the_rooms_small_ones_stay_as_they_are_while_it_goes_and_comes() {
    let Some((room, over, _)) = moving() else { return };
    let still = |when: &str| {
        let small = Watching::get(&room.window).get_small_moving();
        assert!(small.row_count() > 0, "{when}");
        for one in small.iter() {
            assert!(is_there(&one) && one.squares.size().width == 0, "{when}");
        }
    };
    still("before");
    press(&room.window, POPS);
    draws(&room, 60);
    still("on its way");
    draws(&room, 1000);
    assert!(is_out(&over));
    press(&room.window, EXIT);
    draws(&room, 60);
    still("on its way back");
}

#[test]
fn back_to_the_room_from_outside_the_page_before_goes_from_where_it_was() {
    let Some((room, over, _)) = moving() else { return };
    room.window.set_open("".into());
    draws(&room, 1000);
    room.window.invoke_elsewhere(true);
    draws(&room, 1000);
    let from = Rc::new(RefCell::new([0.0; 4]));
    let (told, weak) = (from.clone(), room.window.as_weak());
    room.window.on_choose_room(move |code| {
        let window = weak.unwrap();
        let TileAt { x, y, width, height } = Pip::get(&window).get_back_from();
        *told.borrow_mut() = [x, y, width, height];
        window.set_open(code);
    });
    let there = over.at();
    over.pip().invoke_back();
    assert!(near(*from.borrow(), there), "{from:?} {there:?}");
    let inside = Pip::get(&room.window);
    assert_eq!(inside.get_back_from().width, 0.0);
    draws(&room, 60);
    assert_eq!(inside.get_returns(), "BIA screen");
    draws(&room, 1000);
    assert!(!over.is_shown() && big(&room) == ["BIA screen"]);
}

#[test]
fn choosing_another_while_its_out_is_the_ripple() {
    let Some((room, over, _)) = moving() else { return };
    press(&room.window, POPS);
    draws(&room, 1000);
    press(&room.window, "Watch Leo's camera");
    draws(&room, 100);
    let pip = over.pip();
    assert_eq!(pip.get_stream().id, "LEO camera");
    assert!(pip.get_moving().squares.size().width > 0);
    draws(&room, 800);
    assert_eq!(pip.get_moving().squares.size().width, 0);
    let row = pip.get_row_moving();
    assert!(row.iter().all(|one| one.squares.size().width == 0));
}

#[test]
fn from_another_screen_it_fades_in_and_flies_across_nothing() {
    let Some((room, over, screens)) = moving() else {
        return;
    };
    screens.borrow_mut().push(screen(1920, 1.0));
    over.lives_on(Some([1920, 0]));
    room.window.invoke_elsewhere(true);
    let pip = over.pip();
    assert!(
        !pip.get_travels() && pip.get_waits(),
        "nothing shows until it's drawn"
    );
    let its = || in_it(&over, "Bia, picture in picture").map_or(0.0, |piece| piece.computed_opacity());
    assert!(its() < 0.01);
    draws(&room, 60);
    assert!(its() > 0.0 && its() < 1.0, "{}", its());
    draws(&room, 400);
    assert!(its() > 0.99 && !pip.get_fades() && !pip.get_waits());
}

#[test]
fn with_xove_closed_its_window_is_gone() {
    let (room, over, _) = out();
    room.window.invoke_closes();
    settle();
    assert!(!over.is_shown());
}
