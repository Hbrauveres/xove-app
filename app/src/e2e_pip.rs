//! Picture in picture inside the window: what I was watching goes along to the other pages, small, and comes back.
use crate::{
    Moving, Pip, RoomSettings, SettingsPage, Sharing, Squares, TileAt, Watching,
    e2e_stage::{click, down, goes, is_on, key, many, of, room, shows, tab_to, takes, up},
    room::{
        pip,
        tests::{Watched, now, place, settle},
    },
    rooms::tests::press,
    streams::{
        card::tests::drawing,
        feed::tests::{coloured, unknown},
    },
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, LogicalSize, Model, ModelRc, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_core::{
    now::{Link, Seat},
    room::Kind,
    view::Which,
};

const ALL: &str = "BIA screen,BIA camera,LEO camera,RAFA screen";
const PEOPLE: [&str; 3] = ["BIA", "LEO", "RAFA"];
const LEFT: PointerEventButton = PointerEventButton::Left;
const BIA: &str = "BIA screen";
const ALONE: &str = "BIA screen,BIA camera";
const CROWD: &str = "BIA screen,LEO camera,RAFA screen,GIL screen,NINA screen,DAVI camera";
const MANY: [&str; 6] = ["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
/// Its controls, but for the camera's.
const CONTROLS: [&str; 3] = ["Back to the room", "Close", "Mute Bia's screen"];

fn home(room: &Watched) {
    to(room, "");
}

fn to(room: &Watched, page: &str) {
    room.window.set_open(page.into());
    settle();
}

/// Home, with Bia's screen small over it.
fn away() -> Watched {
    let room = room(ALL, &PEOPLE);
    home(&room);
    assert_eq!(pip::of(&room.window), BIA);
    room
}

fn at(room: &Watched) -> [f32; 4] {
    let TileAt { x, y, width, height } = room.window.get_pip_at();
    [x, y, width, height]
}

fn near(one: [f32; 4], other: [f32; 4]) -> bool {
    one.iter()
        .zip(other)
        .all(|(one, other)| (one - other).abs() < 1.0)
}

/// Of what it shows, where there's nothing over it.
fn inside(room: &Watched) -> [f32; 2] {
    let [x, y, wide, tall] = at(room);
    [x + wide * 0.4, y + tall * 0.6]
}

fn passes(millis: u64) {
    for _ in 0..millis / 10 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
}

fn picture(room: &Watched, code: &str, kind: Kind) {
    coloured(&room.feeds, &Which::new(code, kind));
}

/// A room where everything moves, drawn by the graphics card. None on a computer without one.
fn moving(streams: &str) -> Option<Watched> {
    let (device, queue) = drawing()?;
    let room = Watched::new();
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(&room.window).set_still(false);
    Squares::get(&room.window).set_plain(false);
    room.inside.draws_on(&device, &queue);
    room.show(&now(streams, &PEOPLE));
    for stream in streams.split(',') {
        let (code, kind) = stream.split_once(' ').unwrap();
        picture(
            &room,
            code,
            if kind == "screen" {
                Kind::Screen
            } else {
                Kind::Camera
            },
        );
    }
    draws(&room, 1500);
    Some(room)
}

fn tile(TileAt { x, y, width, height }: TileAt) -> [f32; 4] {
    [x, y, width, height]
}

/// So long goes by, with its frames.
fn draws(room: &Watched, millis: u64) {
    for _ in 0..millis / 10 {
        passes(10);
        room.inside.draws(Duration::from_millis(10));
    }
}

fn is_there(moving: &Moving) -> bool {
    moving.picture.size().width > 0
}

#[test]
fn what_i_was_watching_goes_along_and_only_that_is_downloaded() {
    let room = room(ALL, &PEOPLE);
    assert_eq!(pip::of(&room.window), "", "I'm in the room");
    home(&room);
    assert!(room.says("Bia, picture in picture"));
    let seen = room.sizes();
    let its: Vec<_> = seen
        .iter()
        .map(|(which, big, _)| (which.as_str(), *big))
        .collect();
    assert_eq!(its, [(BIA, false), ("BIA camera", false)]);
    // At its size, and not the stage's.
    let [.., wide, tall] = at(&room);
    assert_eq!(seen[0].2, [wide, tall].map(|side| side.round() as u32));
    assert_eq!(seen[1].2[0], (wide * 0.27).round() as u32);
    // Hers goes on being heard.
    assert!(room.heard().iter().any(|(sound, _)| sound == "BIA Screen"));
    to(&room, "SOFA");
    assert_eq!(pip::of(&room.window), "");
    assert_eq!(room.seen()[0], (BIA.to_owned(), true));
}

#[test]
fn on_a_screen_with_very_small_points_a_wide_one_comes_as_sharp_as_the_stages() {
    let room = away();
    Pip::get(&room.window).set_size(800.0);
    settle();
    assert!(!room.sizes()[0].1);
    let window = room.window.window();
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    window.set_size(LogicalSize::new(1920.0, 1080.0));
    room.inside.follow();
    settle();
    let (_, big, [wide, _]) = room.sizes()[0].clone();
    assert!(big && wide > 1280, "{wide}");
}

#[test]
fn it_comes_only_when_i_was_watching() {
    let empty = room("", &PEOPLE);
    home(&empty);
    empty.show(&now(ALL, &PEOPLE));
    assert_eq!(pip::of(&empty.window), "", "they began while I was away");
    assert!(empty.seen().is_empty());
}

#[test]
fn one_that_cant_be_shown_isnt_taken_along() {
    let broken = room(BIA, &PEOPLE);
    unknown(&broken.feeds, &Which::new("BIA", Kind::Screen));
    passes(1500);
    home(&broken);
    assert_eq!(pip::of(&broken.window), "", "there was nothing to watch");
}

#[test]
fn it_goes_along_to_the_rooms_settings_and_to_another_rooms_page() {
    let room = room(ALL, &PEOPLE);
    RoomSettings::get(&room.window).set_page(SettingsPage::General);
    settle();
    assert_eq!(pip::of(&room.window), BIA);
    RoomSettings::get(&room.window).set_page(SettingsPage::None);
    settle();
    assert_eq!(pip::of(&room.window), "");
    let mut known = now(ALL, &PEOPLE);
    known.rooms.push(crate::rooms::tests::room("GAMES"));
    room.show(&known);
    to(&room, "GAMES");
    assert_eq!(pip::of(&room.window), BIA);
    assert_eq!(room.seen()[0].0, BIA);
}

#[test]
fn of_several_the_last_one_i_watched_alone_goes_along_and_they_are_all_there_when_i_come_back() {
    let room = many(ALL, &PEOPLE);
    let had = crate::e2e_stage::big(&room);
    assert!(had.len() > 1);
    home(&room);
    assert_eq!(pip::of(&room.window), BIA);
    to(&room, "SOFA");
    assert_eq!(crate::e2e_stage::big(&room), had);
}

#[test]
fn a_click_on_it_does_nothing_and_a_drag_moves_it() {
    let room = away();
    let (was, there) = (at(&room), inside(&room));
    let left = Rc::new(RefCell::new(0));
    let count = left.clone();
    room.window.on_choose_room(move |_| *count.borrow_mut() += 1);
    room.window.set_in_room("SOFA".into());
    click(&room, there);
    click(&room, there);
    settle();
    assert_eq!((pip::of(&room.window).as_str(), at(&room)), (BIA, was));
    assert_eq!(*left.borrow(), 0, "nobody leaves by accident");
    let to = [there[0] - 300.0, there[1] - 200.0];
    takes(&room, there, to, LEFT);
    let held = at(&room);
    up(&room, to, LEFT);
    settle();
    assert!(
        near(held, [was[0] - 300.0, was[1] - 200.0, was[2], was[3]]),
        "{held:?} {was:?}"
    );
    assert!(near(at(&room), held), "it stays where it was let go");
}

#[test]
fn its_never_past_the_windows_edges_nor_over_its_bar() {
    let room = away();
    for (to, x, y) in [
        ([-900.0, -900.0], 10.0, 10.0 + room.window.get_bar_height()),
        ([3000.0, 3000.0], -10.0, -10.0),
    ] {
        let from = inside(&room);
        takes(&room, from, to, LEFT);
        up(&room, to, LEFT);
        settle();
        let [left, top, wide, tall] = at(&room);
        let expected = if x > 0.0 {
            [x, y]
        } else {
            [1280.0 + x - wide, 720.0 + y - tall]
        };
        assert!(
            near([left, top, 0.0, 0.0], [expected[0], expected[1], 0.0, 0.0]),
            "{left} {top}"
        );
    }
    // The window shrinks, and it's still inside.
    room.window.window().set_size(LogicalSize::new(900.0, 560.0));
    settle();
    let [x, y, wide, tall] = at(&room);
    assert!(
        near([x + wide, y + tall, 0.0, 0.0], [890.0, 550.0, 0.0, 0.0]),
        "{x} {y} {wide} {tall}"
    );
}

#[test]
fn escape_puts_it_back_while_its_dragged_or_pulled() {
    let room = away();
    let (was, there) = (at(&room), inside(&room));
    let to = [there[0] - 200.0, there[1] - 100.0];
    takes(&room, there, to, LEFT);
    assert!(!near(at(&room), was));
    key(&room, Key::Escape);
    assert!(near(at(&room), was));
    up(&room, to, LEFT);
    settle();
    assert!(near(at(&room), was));
    let corner = [was[0], was[1]];
    let to = [was[0] - 100.0, was[1] - 60.0];
    takes(&room, corner, to, LEFT);
    assert!(at(&room)[2] > was[2] + 50.0);
    key(&room, Key::Escape);
    assert!(near(at(&room), was));
    up(&room, to, LEFT);
    settle();
    assert!(near(at(&room), was));
}

#[test]
fn a_corner_changes_its_size_and_it_keeps_its_shape() {
    let room = away();
    let was = at(&room);
    let asked = room.sizes()[0].2;
    let (corner, to) = ([was[0], was[1]], [was[0] - 160.0, was[1] - 90.0]);
    takes(&room, corner, to, LEFT);
    let held = at(&room);
    assert!(
        near(
            held,
            [was[0] - 160.0, was[1] - 90.0, was[2] + 160.0, was[3] + 90.0]
        ),
        "{held:?} {was:?}"
    );
    assert_eq!(room.sizes()[0].2, asked, "its video waits until it's let go");
    up(&room, to, LEFT);
    settle();
    assert!(near(at(&room), held));
    assert_eq!(room.sizes()[0].2[0], held[2].round() as u32);
    // As small as it gets.
    takes(&room, to, [1270.0, 710.0], LEFT);
    let small = at(&room);
    up(&room, [1270.0, 710.0], LEFT);
    assert!((small[2] - 280.0 / 1.2).abs() < 1.0, "{small:?}");
    assert!((small[2] / small[3] - 16.0 / 9.0).abs() < 0.01);
}

#[test]
fn its_place_and_size_are_kept_for_the_next_time() {
    let room = away();
    let there = inside(&room);
    let to = [there[0] - 300.0, there[1] - 200.0];
    takes(&room, there, to, LEFT);
    up(&room, to, LEFT);
    settle();
    let kept = Rc::new(RefCell::new(0));
    let count = kept.clone();
    Watching::get(&room.window).on_kept(move || *count.borrow_mut() += 1);
    let was = at(&room);
    self::to(&room, "SOFA");
    home(&room);
    assert!(near(at(&room), was));
    // With another drag it's written.
    let from = inside(&room);
    takes(&room, from, [from[0] + 20.0, from[1]], LEFT);
    up(&room, [from[0] + 20.0, from[1]], LEFT);
    settle();
    assert_eq!(*kept.borrow(), 1);
}

#[test]
fn its_controls_show_with_the_mouse_on_it() {
    let room = away();
    goes(&room, [300.0, 300.0]);
    settle();
    for control in CONTROLS {
        assert!(!shows(&room, control), "{control}");
    }
    goes(&room, inside(&room));
    settle();
    for control in CONTROLS {
        assert!(shows(&room, control), "{control}");
    }
    // On each of them they stay.
    for control in CONTROLS {
        goes(&room, of(&room, control));
        settle();
        assert!(shows(&room, "Close"), "{control}");
    }
    goes(&room, [300.0, 300.0]);
    settle();
    assert!(!shows(&room, "Close"));
}

#[test]
fn back_to_the_room_opens_its_page() {
    let room = away();
    room.window.set_in_room("SOFA".into());
    let opened = Rc::new(RefCell::new(String::new()));
    let told = opened.clone();
    room.window
        .on_choose_room(move |code| *told.borrow_mut() = code.into());
    click(&room, of(&room, "Back to the room"));
    assert_eq!(*opened.borrow(), "SOFA");
}

#[test]
fn close_takes_it_away_and_i_stay_in_the_room() {
    let room = away();
    click(&room, of(&room, "Close"));
    settle();
    assert_eq!(pip::of(&room.window), "");
    assert!(room.seen().is_empty(), "nothing of it is downloaded");
    assert_eq!(room.heard().len(), 2, "and she's still heard");
    room.show(&now("BIA screen,RAFA screen", &PEOPLE));
    assert_eq!(pip::of(&room.window), "", "it doesn't come again by itself");
    to(&room, "SOFA");
    home(&room);
    assert_eq!(pip::of(&room.window), BIA);
}

#[test]
fn its_sound_is_the_stages() {
    let room = away();
    click(&room, of(&room, "Mute Bia's screen"));
    settle();
    assert!(
        !room
            .heard()
            .iter()
            .any(|(sound, loud)| sound == "BIA Screen" && *loud > 0.0)
    );
    assert!(room.says("Turn on the sound of Bia's screen"));
    to(&room, "SOFA");
    assert!(
        room.says("Turn on the sound of Bia's screen"),
        "the same on the stage"
    );
    home(&room);
    click(&room, of(&room, "Turn on the sound of Bia's screen"));
    settle();
    assert!(room.heard().contains(&("BIA Screen".to_owned(), 1.0)));
}

#[test]
fn the_camera_over_it_changes_places_with_the_screen() {
    let room = away();
    press(&room.window, "Swap with the camera");
    settle();
    assert_eq!(pip::of(&room.window), "BIA camera");
    let seen: Vec<_> = room.seen().into_iter().map(|(which, _)| which).collect();
    assert_eq!(seen, ["BIA camera", BIA]);
    assert!(room.says("Swap with the screen"));
    to(&room, "SOFA");
    assert_eq!(room.seen()[0], ("BIA camera".to_owned(), true), "as it was left");
    // Alone, there's nothing to swap.
    home(&room);
    room.show(&now("BIA camera", &PEOPLE));
    assert_eq!(pip::of(&room.window), "BIA camera");
    assert!(!room.says("Swap with the screen"));
}

#[test]
fn my_own_comes_along_with_stop_sharing_in_place_of_its_sound() {
    let room = room("HUGO screen", &PEOPLE);
    home(&room);
    assert_eq!(pip::of(&room.window), "HUGO screen");
    assert!(room.says("Your screen, picture in picture"));
    assert!(!room.says("Mute Hugo"));
    let stopped = Rc::new(RefCell::new(0));
    let count = stopped.clone();
    Sharing::get(&room.window).on_stop(move || *count.borrow_mut() += 1);
    click(&room, of(&room, "Stop sharing"));
    settle();
    assert_eq!(*stopped.borrow(), 1);
    assert_eq!(pip::of(&room.window), "");
}

#[test]
fn my_camera_comes_along_with_no_sound_and_nothing_to_stop() {
    let room = room("HUGO camera", &PEOPLE);
    home(&room);
    assert_eq!(pip::of(&room.window), "HUGO camera");
    assert!(room.says("Your camera, picture in picture") && room.says("Your camera is on"));
    assert!(!room.says("Mute Hugo") && !room.says("Stop sharing"));
}

#[test]
fn when_it_ends_the_next_one_takes_its_place_and_after_the_last_its_gone() {
    let room = away();
    room.show(&now("LEO camera,RAFA screen", &PEOPLE));
    assert_eq!(pip::of(&room.window), "LEO camera");
    // He leaves the room, and his goes with him.
    room.show(&now("RAFA screen", &["BIA", "RAFA"]));
    assert_eq!(pip::of(&room.window), "RAFA screen");
    room.show(&now("", &["BIA", "RAFA"]));
    assert_eq!(pip::of(&room.window), "");
    assert!(room.seen().is_empty());
    room.show(&now(ALL, &PEOPLE));
    assert_eq!(pip::of(&room.window), "", "what begins later doesn't bring it");
}

#[test]
fn it_goes_when_im_not_in_the_room_any_more() {
    // Each in a thread of its own, as each window is.
    let gone = |change: fn(&mut xove_core::now::Now)| {
        let goes = move || {
            let room = away();
            let mut known = now(ALL, &PEOPLE);
            change(&mut known);
            room.show(&known);
            assert_eq!(pip::of(&room.window), "");
            assert!(room.seen().is_empty());
        };
        std::thread::spawn(goes).join().unwrap();
    };
    // I'm taken out, or leave.
    gone(|known| (known.wants, known.at, known.seat, known.room) = (None, None, Seat::Out, None));
    // The room is closed for good.
    gone(|known| {
        known.rooms.clear();
        (known.wants, known.at, known.seat, known.room) = (None, None, Seat::Out, None);
    });
    // I sign out.
    gone(|known| {
        *known = xove_core::now::Now {
            link: Link::SignedOut,
            ..Default::default()
        }
    });
}

#[test]
fn it_says_that_the_connection_is_lost_and_keeps_its_place() {
    let room = away();
    crate::room::say_video(
        &room.window,
        Some("SOFA"),
        &xove_core::status::Video::NotReached("x".into()),
    );
    room.inside.follow();
    settle();
    let trouble = Pip::get(&room.window).get_trouble();
    assert!(!trouble.is_empty() && shows(&room, &trouble));
    let mut known = now(ALL, &PEOPLE);
    known.link = Link::Cut;
    room.show(&known);
    assert_eq!(pip::of(&room.window), BIA, "it comes back by itself");
}

#[test]
fn one_of_another_shape_covers_as_much_and_stays_inside() {
    let room = away();
    let [.., wide, tall] = at(&room);
    room.has_shape(BIA, [720, 1280]);
    settle();
    let [x, y, thin, high] = at(&room);
    assert!((thin / high - 9.0 / 16.0).abs() < 0.01);
    assert!((thin * high - wide * tall).abs() < wide);
    assert!(x + thin <= 1270.5 && y + high <= 710.5, "{x} {y} {thin} {high}");
}

#[test]
fn the_keyboard_reaches_it_moves_it_and_goes_back() {
    let room = away();
    let was = at(&room);
    let says = "Bia, picture in picture";
    assert!(tab_to(&room, says));
    assert!(shows(&room, "Close"), "with the keyboard on it they show too");
    key(&room, Key::LeftArrow);
    key(&room, Key::UpArrow);
    assert!(
        near(at(&room), [was[0] - 20.0, was[1] - 20.0, was[2], was[3]]),
        "{:?}",
        at(&room)
    );
    let window = room.window.window();
    for bigger in ["+", "-", "-"] {
        let before = at(&room)[2];
        window.dispatch_event(WindowEvent::KeyPressed { text: bigger.into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: bigger.into() });
        settle();
        let now = at(&room)[2];
        assert!(
            if bigger == "+" {
                now > before + 5.0
            } else {
                now < before - 5.0
            },
            "{bigger} {before} {now}"
        );
    }
    for control in ["Back to the room", "Close"] {
        assert!(tab_to(&room, control), "{control}");
    }
    room.window.set_in_room("SOFA".into());
    let opened = Rc::new(RefCell::new(0));
    let count = opened.clone();
    room.window.on_choose_room(move |_| *count.borrow_mut() += 1);
    assert!(tab_to(&room, says));
    key(&room, Key::Return);
    assert_eq!(*opened.borrow(), 1);
}

#[test]
fn closed_with_the_keyboard_on_it_the_next_tab_goes_on_from_the_page() {
    let room = away();
    assert!(tab_to(&room, "Close"));
    key(&room, Key::Return);
    settle();
    assert_eq!(pip::of(&room.window), "");
    assert!(!is_on(&room, "Close"));
    key(&room, Key::Tab);
    assert!(
        crate::e2e_stage::ring(&room.window).is_some(),
        "nobody has the keyboard"
    );
}

#[test]
fn a_screen_reader_hears_what_it_is_and_changes_its_size() {
    let room = away();
    let find = |label: &str| {
        ElementHandle::find_by_accessible_label(&room.window, label)
            .next()
            .expect(label)
    };
    assert_eq!(
        find("Bia, picture in picture").accessible_role(),
        Some(AccessibleRole::Groupbox)
    );
    let size = find("Its size");
    let was = at(&room)[2];
    size.invoke_accessible_increment_action();
    settle();
    assert!(at(&room)[2] > was + 5.0);
    size.invoke_accessible_decrement_action();
    settle();
    assert!((at(&room)[2] - was).abs() < 1.0);
    for control in CONTROLS {
        assert_eq!(
            find(control).accessible_role(),
            Some(AccessibleRole::Button),
            "{control}"
        );
    }
}

#[test]
fn in_the_taskbar_nothing_of_it_is_downloaded() {
    let room = away();
    room.window.window().set_minimized(true);
    room.inside.follow();
    settle();
    assert!(room.seen().is_empty());
    room.window.window().set_minimized(false);
    room.inside.follow();
    settle();
    assert_eq!(room.seen()[0].0, BIA);
}

#[test]
fn without_animations_it_changes_at_once() {
    let room = room(ALL, &PEOPLE);
    room.window.set_open("".into());
    slint::platform::update_timers_and_animations();
    let pip = Pip::get(&room.window);
    assert!(pip.get_on() && !pip.get_travels());
    let first = at(&room);
    settle();
    assert!(near(at(&room), first));
    room.window.set_open("SOFA".into());
    slint::platform::update_timers_and_animations();
    assert!(!pip.get_on() && !pip.get_goes() && pip.get_returns().is_empty());
}

#[test]
fn it_travels_from_the_stage_alone_and_the_rest_comes_when_it_lands() {
    let Some(room) = moving(ALL) else { return };
    let stage = place(&room.window, "Bia's screen");
    let big = room.sizes()[0].clone();
    goes(&room, middle(place(&room.window, "Bia's screen")));
    room.window.set_open("".into());
    passes(10);
    let pip = Pip::get(&room.window);
    assert!(
        pip.get_travels() && is_there(&pip.get_moving()),
        "its picture never leaves"
    );
    assert!(
        near(at(&room), stage) || at(&room)[2] > stage[2] * 0.8,
        "{:?} {stage:?}",
        at(&room)
    );
    assert_eq!(room.sizes()[0], big, "and it's as sharp on the way");
    let mut last = at(&room)[2];
    for _ in 0..15 {
        passes(20);
        let now = at(&room)[2];
        assert!(now <= last + 0.1, "it only gets smaller");
        assert!(!pip.get_travels() || !shows(&room, "Close"));
        last = now;
    }
    passes(100);
    assert!(!pip.get_travels());
    let [.., wide, tall] = at(&room);
    settle();
    assert_eq!(room.sizes()[0].2, [wide, tall].map(|side| side.round() as u32));
    assert!(!room.sizes()[0].1);
}

fn middle([x, y, wide, tall]: [f32; 4]) -> [f32; 2] {
    [x + wide / 2.0, y + tall / 2.0]
}

#[test]
fn it_comes_back_in_squares_and_the_rest_of_the_stage_when_its_whole() {
    let Some(room) = moving(ALL) else { return };
    home(&room);
    draws(&room, 1000);
    let pip = Pip::get(&room.window);
    room.window.set_open("SOFA".into());
    // Before its first squares it's still there, whole: never a frame without it.
    passes(1);
    room.inside.follow();
    assert!(!pip.get_on() && pip.get_goes());
    let small = ElementQuery::from_root(&room.window)
        .match_inherits("Video")
        .find_all();
    let [x, y, wide, _] = tile(pip.get_goes_at());
    let there = |piece: &ElementHandle| {
        let (place, size) = (piece.absolute_position(), piece.size());
        (place.x - x).abs() < 1.0 && (place.y - y).abs() < 1.0 && (size.width - wide).abs() < 1.0
    };
    let small_one = small
        .into_iter()
        .find(there)
        .expect("the one that goes, in its place");
    let picture = small_one
        .query_descendants()
        .match_inherits("FadesIn")
        .match_descendants()
        .match_inherits("Image")
        .find_first()
        .unwrap();
    assert_eq!(picture.computed_opacity(), 1.0);
    // Its first squares come as a frame is drawn, before there's anything to draw them: it's whole until then.
    let first = pip.get_goes_moving();
    pip.set_goes_moving(Moving {
        squares: first.picture.clone(),
        ..first.clone()
    });
    assert_eq!(picture.computed_opacity(), 1.0);
    // Looking for something makes what's missing, as the next frame does.
    assert!(!shows(&room, "Swap with the stage"));
    passes(1);
    assert_eq!(picture.computed_opacity(), 0.0);
    pip.set_goes_moving(first);
    draws(&room, 100);
    assert!(!pip.get_on());
    assert!(
        pip.get_goes() && is_there(&pip.get_goes_moving()),
        "the small one goes from where it was"
    );
    assert_eq!(pip.get_returns(), BIA);
    assert!(is_there(&pip.get_returns_moving()), "and the stage's comes");
    let swap = "Swap with the stage";
    assert!(!shows(&room, swap));
    draws(&room, 500);
    assert!(!pip.get_goes() && pip.get_returns().is_empty());
    goes(&room, of(&room, swap));
    draws(&room, 500);
    assert!(shows(&room, swap));
}

/// With what Home has: a room, and what happened.
fn furnished(room: &Watched) {
    use crate::{HomePart, HomePlan, HomeSpot};
    let window = &room.window;
    crate::rooms::drawn::activity(window);
    let rooms = vec![crate::RailRoom {
        code: "SOFA".into(),
        ..Default::default()
    }];
    window.set_home_plan(xove_design::home_plan!(rooms, 1));
    window.set_rooms(ModelRc::new(VecModel::from(rooms)));
    settle();
    assert!(room.says("Activity") && room.says("Create a room"));
}

#[test]
fn nothing_of_the_page_before_is_there_once_the_room_is_back() {
    let room = away();
    furnished(&room);
    self::to(&room, "SOFA");
    assert!(!room.says("Activity") && !room.says("Create a room"));
    assert!(!Squares::get(&room.window).get_waves());
}

/// Nor behind the way back itself, where there's only the copy that the wave takes away.
#[test]
fn the_page_before_is_only_a_copy_while_the_stream_comes_back() {
    let Some(room) = moving(ALL) else { return };
    home(&room);
    draws(&room, 1000);
    furnished(&room);
    room.window.set_open("SOFA".into());
    draws(&room, 40);
    assert!(!Pip::get(&room.window).get_returns().is_empty());
    assert!(!room.says("Activity") && !room.says("Create a room"));
}

#[test]
fn a_change_of_mind_on_the_way_leaves_nothing_behind() {
    let Some(room) = moving(ALL) else { return };
    let pip = Pip::get(&room.window);
    // Back before it lands, away before it's whole, and so on.
    for (page, millis) in [
        ("", 120),
        ("SOFA", 90),
        ("", 150),
        ("SOFA", 60),
        ("", 30),
        ("SOFA", 210),
    ] {
        room.window.set_open(page.into());
        draws(&room, millis);
        assert_eq!(pip.get_on(), page.is_empty(), "{page} {millis}");
    }
    draws(&room, 1500);
    assert!(!pip.get_on() && !pip.get_goes() && !pip.get_travels() && pip.get_returns().is_empty());
    assert_eq!(room.seen()[0], (BIA.to_owned(), true));
    room.window.set_open("".into());
    draws(&room, 1500);
    assert!(pip.get_on() && !pip.get_goes() && !pip.get_travels() && is_there(&pip.get_moving()));
    // It ends on its way.
    room.window.set_open("SOFA".into());
    draws(&room, 100);
    room.window.set_open("".into());
    draws(&room, 100);
    room.show(&now("", &PEOPLE));
    draws(&room, 1500);
    assert!(!pip.get_on() && !pip.get_goes() && !pip.get_travels());
}

#[test]
fn another_one_takes_its_place_in_the_ripple_and_the_last_one_goes_in_squares() {
    let Some(room) = moving(ALL) else { return };
    home(&room);
    draws(&room, 1000);
    let pip = Pip::get(&room.window);
    press(&room.window, "Swap with the camera");
    draws(&room, 100);
    assert!(pip.get_moving().squares.size().width > 0 && is_there(&pip.get_corner_moving()));
    draws(&room, 600);
    assert_eq!(pip.get_moving().squares.size().width, 0, "it's whole");
    room.inside
        .show(&room.window, &now("", &PEOPLE), &Default::default());
    draws(&room, 50);
    assert!(!pip.get_on() && pip.get_goes() && is_there(&pip.get_goes_moving()));
    draws(&room, 1500);
    assert!(!pip.get_goes());
}

#[test]
fn a_press_that_ends_out_of_it_is_no_drag_left_behind() {
    let room = away();
    let there = inside(&room);
    goes(&room, there);
    down(&room, there, LEFT);
    goes(&room, [there[0] - 60.0, there[1] - 60.0]);
    room.show(&now("", &PEOPLE));
    assert_eq!(pip::of(&room.window), "");
    up(&room, there, LEFT);
    settle();
    assert_eq!(pip::of(&room.window), "");
}

#[test]
fn the_copy_of_a_page_has_neither_the_small_picture_nor_the_stage_it_leaves() {
    let room = room(ALL, &PEOPLE);
    let pip = Pip::get(&room.window);
    pip.set_copies(true);
    assert!(
        !room.says("Bia's screen") && !room.says("Watch Leo's camera"),
        "they go at once"
    );
    assert!(room.says("Leo, live"), "the rest of the page goes in the wave");
    pip.set_copies(false);
    assert!(room.says("Bia's screen"));
    home(&room);
    let shows = || room.says("Bia, picture in picture");
    assert!(shows());
    pip.set_copies(true);
    assert!(!shows());
    pip.set_copies(false);
    // With nothing to take along, the whole page is in it.
    self::to(&room, "SOFA");
    room.show(&now("", &PEOPLE));
    pip.set_copies(true);
    assert!(room.says("No one is sharing"));
}

/// The names in its row that show, from left to right.
fn row(room: &Watched) -> Vec<String> {
    let mut all: Vec<_> = MANY
        .iter()
        .map(|code| code[..1].to_owned() + &code[1..].to_lowercase())
        .filter_map(|name| {
            let label = format!("Watch {name}");
            let piece = ElementHandle::find_by_accessible_label(&room.window, &label).next()?;
            (piece.computed_opacity() > 0.5).then(|| (piece.absolute_position().x, name))
        })
        .collect();
    all.sort_by(|one, other| one.0.total_cmp(&other.0));
    all.into_iter().map(|(_, name)| name).collect()
}

fn crowd() -> Watched {
    let room = room(CROWD, &MANY);
    home(&room);
    goes(&room, inside(&room));
    settle();
    room
}

#[test]
fn everybody_else_is_in_a_row_above_it_while_the_mouse_is_on_it() {
    let room = crowd();
    assert_eq!(row(&room), ["Leo", "Rafa", "Gil"], "as many as fit");
    assert!(shows(&room, "2 more streams"));
    let [left, top, wide, _] = at(&room);
    let [x, y, _, tall] = place(&room.window, "Watch Leo");
    assert!((x - left).abs() < 1.0 && y + tall < top && top - y - tall < 8.0);
    let [x, .., last, _] = place(&room.window, "2 more streams");
    assert!((x + last - left - wide).abs() < 1.0, "as wide as the picture");
    // On the row, and on its way to it, it stays.
    goes(&room, [left + 40.0, top - 3.0]);
    settle();
    assert_eq!(row(&room).len(), 3);
    goes(&room, of(&room, "Watch Rafa"));
    settle();
    assert_eq!(row(&room).len(), 3);
    assert!(shows(&room, "Close"));
    goes(&room, [300.0, 300.0]);
    settle();
    assert!(row(&room).is_empty());
}

#[test]
fn its_row_is_under_it_with_no_room_above() {
    let room = crowd();
    let from = inside(&room);
    takes(&room, from, [from[0], 0.0], LEFT);
    assert!(row(&room).is_empty(), "not while it's dragged");
    up(&room, [from[0], 0.0], LEFT);
    settle();
    let [_, top, _, tall] = at(&room);
    goes(&room, inside(&room));
    settle();
    let [_, y, ..] = place(&room.window, "Watch Leo");
    assert!(y > top + tall && y < top + tall + 8.0);
}

#[test]
fn a_wider_one_has_more_in_its_row_and_the_smallest_has_two() {
    let room = crowd();
    let pip = Pip::get(&room.window);
    for (size, many) in [(233.0, 2), (360.0, 3), (500.0, 4), (600.0, 5), (800.0, 5)] {
        pip.set_size(size);
        settle();
        goes(&room, inside(&room));
        settle();
        // With nobody left over there's no pile.
        assert_eq!(row(&room).len(), many, "{size}");
        assert_eq!(
            shows(&room, &format!("{} more streams", 5 - many)),
            many < 4,
            "{size}"
        );
    }
}

#[test]
fn choosing_one_keeps_the_row_where_it_is_and_the_two_change_places() {
    let room = crowd();
    click(&room, of(&room, "2 more streams"));
    settle();
    assert_eq!(row(&room), ["Gil", "Nina", "Davi"]);
    click(&room, of(&room, "Watch Nina"));
    settle();
    assert_eq!(pip::of(&room.window), "NINA screen");
    assert_eq!(row(&room), ["Gil", "Bia", "Davi"]);
    click(&room, of(&room, "2 more streams"));
    settle();
    assert_eq!(row(&room), ["Leo", "Rafa", "Gil"]);
    to(&room, "SOFA");
    assert_eq!(
        room.seen()[0],
        ("NINA screen".to_owned(), true),
        "it's the stage's now"
    );
}

#[test]
fn the_one_it_showed_comes_to_the_row_in_the_ripple() {
    let Some(room) = moving("BIA screen,LEO screen") else {
        return;
    };
    home(&room);
    draws(&room, 1000);
    goes(&room, inside(&room));
    draws(&room, 1000);
    let pip = Pip::get(&room.window);
    let squares = || pip.get_row_moving().row_data(0).unwrap().squares.size().width;
    assert_eq!((pip.get_row().row_count(), squares()), (1, 0));
    pip.invoke_watch("LEO screen".into());
    draws(&room, 120);
    assert_eq!(pip.get_row().row_data(0).unwrap().id, BIA);
    assert!(squares() > 0, "she's coming to his place");
    draws(&room, 1000);
    assert_eq!(squares(), 0);
}

#[test]
fn the_row_downloads_only_while_its_looked_at_and_a_moment_more() {
    let room = room(CROWD, &MANY);
    home(&room);
    assert_eq!(room.seen(), [(BIA.to_owned(), false)]);
    goes(&room, inside(&room));
    settle();
    assert_eq!(room.seen().len(), 6);
    let [.., wide, _] = place(&room.window, "Watch Leo");
    assert!(
        room.sizes()[1].2[0].abs_diff(wide as u32) < 12,
        "{:?} {wide}",
        room.sizes()
    );
    goes(&room, [300.0, 300.0]);
    passes(2000);
    assert_eq!(room.seen().len(), 6, "the mouse often comes back");
    passes(1500);
    assert_eq!(room.seen().len(), 1);
}

#[test]
fn the_keyboard_goes_along_the_row_and_into_its_pile() {
    let room = room(CROWD, &MANY);
    home(&room);
    assert!(tab_to(&room, "Close"));
    assert!(tab_to(&room, "Watch Rafa"));
    assert_eq!(row(&room).len(), 3);
    key(&room, Key::Return);
    assert_eq!(pip::of(&room.window), "RAFA screen");
    assert!(is_on(&room, "Watch Bia"), "it's on who took the place");
    assert!(tab_to(&room, "2 more streams"));
    key(&room, Key::Return);
    assert_eq!(row(&room), ["Gil", "Nina", "Davi"]);
    assert!(
        crate::e2e_stage::ring(&room.window).is_some(),
        "the pile is gone, and somebody has it"
    );
}

#[test]
fn a_tall_one_has_its_controls_and_its_row_too() {
    let room = room(CROWD, &MANY);
    home(&room);
    room.has_shape(BIA, [720, 1280]);
    goes(&room, inside(&room));
    settle();
    assert!(shows(&room, "Close") && shows(&room, "Back to the room"));
    assert_eq!(row(&room).len(), 2);
}

#[test]
fn someone_who_comes_or_goes_changes_the_row() {
    let room = crowd();
    room.show(&now("BIA screen,LEO camera,GIL screen", &MANY));
    settle();
    assert_eq!(row(&room), ["Leo", "Gil"]);
    room.show(&now("BIA screen,LEO camera,GIL screen,NINA screen", &MANY));
    settle();
    assert_eq!(row(&room), ["Leo", "Gil", "Nina"]);
    room.show(&now(ALONE, &MANY));
    settle();
    assert!(row(&room).is_empty() && !room.says("Streams"));
}

/// How far its row begins and ends from the small picture's sides.
fn sides(room: &Watched) -> [f32; 2] {
    let shown = |label: &str| {
        let piece = ElementHandle::find_by_accessible_label(&room.window, label).next()?;
        (piece.computed_opacity() > 0.5).then(|| place(&room.window, label))
    };
    let labels = row(room).into_iter().map(|name| format!("Watch {name}"));
    let piles = (1..4).map(|many| format!("{many} more stream{}", if many == 1 { "" } else { "s" }));
    let all: Vec<_> = labels.chain(piles).filter_map(|label| shown(&label)).collect();
    let [left, _, wide, _] = at(room);
    let first = all.iter().map(|one| one[0]).fold(f32::MAX, f32::min);
    let last = all.iter().map(|one| one[0] + one[2]).fold(f32::MIN, f32::max);
    [first - left, left + wide - last]
}

fn so_many(many: usize) -> String {
    CROWD.split(',').take(many + 1).collect::<Vec<_>>().join(",")
}

#[test]
fn a_row_that_doesnt_fill_it_is_on_its_middle() {
    let room = room(&so_many(1), &MANY);
    home(&room);
    let pip = Pip::get(&room.window);
    for down in [1.0, 0.0] {
        pip.set_down(down);
        for size in [233.0, 360.0, 800.0] {
            pip.set_size(size);
            settle();
            for many in 1..=3 {
                room.show(&now(&so_many(many), &MANY));
                goes(&room, [1.0, 300.0]);
                goes(&room, inside(&room));
                settle();
                let [left, right] = sides(&room);
                assert!((left - right).abs() < 1.0, "{size} {many}: {left} {right}");
                assert_eq!(left > 1.0, many < pip_fits(size), "{size} {many}: {left}");
                // From the picture to the first one through the empty part beside it, and it's still there.
                let [x, y, wide, _] = at(&room);
                let [_, there, _, tall] = place(&room.window, "Watch Leo");
                for across in [x + wide / 2.0, x + 2.0] {
                    goes(
                        &room,
                        [
                            across,
                            if down > 0.5 {
                                y + 3.0
                            } else {
                                y + at(&room)[3] - 3.0
                            },
                        ],
                    );
                    settle();
                    goes(&room, [across, there + tall / 2.0]);
                    settle();
                    assert_eq!(row(&room).len(), many.min(pip_fits(size)), "{size} {many}");
                }
            }
        }
    }
}

/// How many of a row fit in one this wide.
fn pip_fits(size: f32) -> usize {
    ((size / 120.0).round() as usize).clamp(2, 5)
}

#[test]
fn the_row_goes_to_its_new_middle_with_those_that_make_room() {
    let room = room(&so_many(3), &MANY);
    home(&room);
    Pip::get(&room.window).set_size(800.0);
    settle();
    goes(&room, inside(&room));
    settle();
    set_motion_preference(MotionPreference::NoPreference);
    let left = |name: &str| place(&room.window, &format!("Watch {name}"))[0];
    let before = [left("Leo"), left("Gil")];
    let fewer = now("BIA screen,LEO camera,GIL screen", &MANY);
    room.inside.show(&room.window, &fewer, &Default::default());
    let mut on_the_way = Vec::new();
    for _ in 0..40 {
        passes(10);
        on_the_way.push([left("Leo"), left("Gil")]);
    }
    let after = *on_the_way.last().unwrap();
    let step = before[1] - before[0];
    assert!(
        (after[0] - before[0] - step / 4.0).abs() < 1.0,
        "{before:?} {after:?}"
    );
    let along = |now: [f32; 2]| [0, 1].map(|one| (now[one] - before[one]) / (after[one] - before[one]));
    let ways: Vec<_> = on_the_way.into_iter().map(along).collect();
    assert!(ways[0].iter().all(|way| *way < 0.3), "{:?}", ways[0]);
    assert!(
        ways.iter().all(|[one, other]| (one - other).abs() < 0.03),
        "{ways:?}"
    );
    assert!(
        ways.windows(2).all(|two| two[0][0] <= two[1][0] + 0.001),
        "{ways:?}"
    );
    // One more: it's never over another one on its way in.
    let more = now("BIA screen,LEO camera,GIL screen,NINA screen", &MANY);
    room.inside.show(&room.window, &more, &Default::default());
    for _ in 0..40 {
        passes(10);
        let [gil, nina] = ["Watch Gil", "Watch Nina"].map(|name| place(&room.window, name));
        assert!(gil[0] + gil[2] < nina[0], "{gil:?} {nina:?}");
    }
    let [one, other] = sides(&room);
    assert!((one - other).abs() < 1.0);
    // While it changes its size they're on its middle, and nothing goes on after it.
    for size in [780.0, 700.0, 610.0] {
        Pip::get(&room.window).set_size(size);
        mock_elapsed_time(Duration::ZERO);
        let [one, other] = sides(&room);
        assert!((one - other).abs() < 1.0, "{size}: {one} {other}");
    }
}
