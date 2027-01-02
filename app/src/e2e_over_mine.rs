//! My controls in the picture over the other programs: which there are at each width, where they are, and what a press does.
use crate::{
    AppWindow, Floating, MyCamera, OverWindow, Pip, Sharing, SharingStand, Voice,
    e2e_over::{ALL, PEOPLE, button, elsewhere, in_it, inside, is_out, points, ready},
    e2e_stage::room,
    over::Over,
    room::tests::{Watched, settle},
};
use i_slint_backend_testing::{ElementHandle, ElementQuery, mock_elapsed_time};
use slint::{ComponentHandle, Global, SharedString};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const BOX: &str = "OverBox";
const MIC: &str = "Unmute microphone";
const HEAR: &str = "Mute sound";
const CAMERA: &str = "Turn on camera";
const SHARE: &str = "Share my screen";
const BOTH: &str = "Share a screen or a camera";
const MORE: &str = "Options";
const LEAVE: &str = "Leave room";
const SMALL: &[&str] = &[MIC, MORE, LEAVE];
const MIDDLE: &[&str] = &[MIC, HEAR, BOTH, MORE, LEAVE];
const EVERY: &[&str] = &[MIC, HEAR, CAMERA, SHARE, MORE, LEAVE];

type Place = [f32; 4];

/// Out and this wide, as on a screen of 1920 × 1080, with the mouse on it. In Xovê everything may be pressed.
fn wide(streams: &str, wide: f32) -> (Watched, Rc<Over>) {
    let (room, over, _) = ready(room(streams, &PEOPLE));
    room.window.set_mine_may_invite(true);
    room.inside.show(
        &room.window,
        &crate::room::tests::now(streams, &PEOPLE),
        &Default::default(),
    );
    Pip::get(&room.window).set_size(wide / 1.2);
    elsewhere(&room, true);
    Sharing::get(&over.window).set_can(true);
    assert!(
        is_out(&over) && (over.at()[2] - wide).abs() < 1.5,
        "{:?}",
        over.at()
    );
    comes_near(&over);
    (room, over)
}

fn comes_near(over: &Over) {
    points(over, inside(over));
    settle();
}

fn in_box(over: &Over, name: &str) -> Option<ElementHandle> {
    let window: &OverWindow = &over.window;
    let its = ElementQuery::from_root(window).match_inherits(BOX).find_first()?;
    let found = its
        .query_descendants()
        .match_accessible_label(name)
        .find_first()?;
    (found.computed_opacity() > 0.5 && found.size().width > 1.0).then_some(found)
}

fn place_of(piece: &ElementHandle) -> Place {
    let (at, size) = (piece.absolute_position(), piece.size());
    [at.x, at.y, size.width, size.height]
}

fn its_box(over: &Over) -> Option<Place> {
    let its = ElementQuery::from_root(&over.window)
        .match_inherits(BOX)
        .find_first()?;
    (its.computed_opacity() > 0.01).then(|| place_of(&its))
}

/// Which it has, from the left.
fn buttons(over: &Over) -> Vec<&'static str> {
    let all = [MIC, HEAR, BOTH, CAMERA, SHARE, MORE, LEAVE];
    let there = all
        .iter()
        .filter_map(|name| Some((*name, place_of(&in_box(over, name)?))));
    let mut there: Vec<_> = there.collect();
    there.sort_by(|one, other| one.1[0].total_cmp(&other.1[0]));
    there.into_iter().map(|(name, _)| name).collect()
}

fn presses(over: &Over, name: &str) {
    let [x, y, wide, tall] = place_of(&in_box(over, name).expect(name));
    let at = [x + wide / 2.0, y + tall / 2.0];
    points(over, at);
    settle();
    button(over, at, true);
    button(over, at, false);
    settle();
}

fn menu(over: &Over) -> Option<Place> {
    let floating = Floating::get(&over.window);
    let place = [
        floating.get_menu_x(),
        floating.get_menu_y(),
        floating.get_menu_wide(),
        floating.get_menu_tall(),
    ];
    (floating.get_menu_open() && place[3] > 0.0).then_some(place)
}

fn rows(over: &Over) -> Vec<String> {
    let all = ElementQuery::from_root(&over.window)
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::ListItem)
        .find_all();
    all.iter()
        .filter_map(|row| Some(row.accessible_label()?.into()))
        .collect()
}

fn chooses(over: &Over, name: &str) {
    let row = in_it(over, name).expect(name);
    row.invoke_accessible_default_action();
    comes_near(over);
}

fn right(place: Place) -> f32 {
    place[0] + place[2]
}

fn apart(one: Place, other: Place) -> bool {
    right(one) <= other[0] + 0.5
        || right(other) <= one[0] + 0.5
        || one[1] + one[3] <= other[1] + 0.5
        || other[1] + other[3] <= one[1] + 0.5
}

/// Each in a thread of its own, as a test is: there's one screen for each.
fn each<T: Send + 'static>(all: impl IntoIterator<Item = T>, does: fn(T)) {
    let all: Vec<_> = all
        .into_iter()
        .map(|one| std::thread::spawn(move || does(one)))
        .collect();
    for one in all {
        one.join().unwrap();
    }
}

fn mute(over: &Over) -> Place {
    let its = in_it(over, "Mute Bia's screen").or_else(|| in_it(over, "Mute Bia"));
    place_of(&its.unwrap())
}

/// The top left corner: its right side and its foot stay where they are.
fn pulls(over: &Over, by: f32) {
    let [x, y, wide, tall] = over.at();
    let from = [x, y];
    points(over, from);
    settle();
    button(over, from, true);
    let to = [x - by, y - by * tall / wide];
    points(over, to);
    settle();
    button(over, to, false);
    comes_near(over);
}

/// What each window was asked for, in order.
#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<&'static str>>>);

impl Heard {
    fn listens<W>(&self, window: &W)
    where
        W: ComponentHandle + 'static,
        for<'a> MyCamera<'a>: Global<'a, W>,
        for<'a> Voice<'a>: Global<'a, W>,
        for<'a> Sharing<'a>: Global<'a, W>,
    {
        let says = |what: &'static str| {
            let all = self.0.clone();
            move || all.borrow_mut().push(what)
        };
        MyCamera::get(window).on_turn_on(says("camera"));
        MyCamera::get(window).on_turn_off(says("camera off"));
        let says_it = says("microphone");
        Voice::get(window).on_speak(move |_| says_it());
        Sharing::get(window).on_opened(says("picker"));
        Sharing::get(window).on_stop(says("stop"));
    }

    fn took(&self) -> Vec<&'static str> {
        self.0.take()
    }
}

#[test]
fn each_width_has_its_buttons_and_none_shrinks() {
    let all = [
        (280.0, SMALL),
        (398.0, SMALL),
        (402.0, MIDDLE),
        (432.0, MIDDLE),
        (618.0, MIDDLE),
        (622.0, EVERY),
        (700.0, EVERY),
    ];
    each(all, |(across, has)| {
        let (_room, over) = wide("BIA screen", across);
        assert_eq!(buttons(&over), has, "{across}");
        for name in has {
            let [_, _, wide, tall] = place_of(&in_box(&over, name).unwrap());
            let its = if *name == LEAVE { 38.0 } else { 34.0 };
            assert!(
                (wide - its).abs() < 0.6 && (tall - 34.0).abs() < 0.6,
                "{name} {wide} {tall}"
            );
        }
        let [x, y, wide, tall] = its_box(&over).unwrap();
        assert!((tall - 44.0).abs() < 0.6);
        let at = over.at();
        assert!(
            (x + wide / 2.0 - at[0] - at[2] / 2.0).abs() < 1.0,
            "in its middle"
        );
        assert!((at[1] + at[3] - y - tall - 10.0).abs() < 1.5, "at its foot");
    });
}

#[test]
fn a_corner_held_at_a_width_doesnt_turn_them_on_and_off() {
    let (_room, over) = wide("BIA screen", 396.0);
    assert_eq!(buttons(&over), SMALL);
    pulls(&over, 6.0);
    assert_eq!(buttons(&over), MIDDLE);
    pulls(&over, -6.0);
    assert!(over.at()[2] < 399.0);
    assert_eq!(buttons(&over), MIDDLE, "not back yet");
    pulls(&over, -10.0);
    assert_eq!(buttons(&over), SMALL);
    // It has to be as wide as at first again.
    pulls(&over, 9.0);
    assert!(over.at()[2] < 399.5, "{:?}", over.at());
    assert_eq!(buttons(&over), SMALL);
    pulls(&over, 225.0);
    assert_eq!(buttons(&over), EVERY);
    pulls(&over, -9.0);
    assert_eq!(buttons(&over), EVERY);
    pulls(&over, -10.0);
    assert_eq!(buttons(&over), MIDDLE);
}

#[test]
fn while_the_box_changes_nothing_of_it_is_over_the_next() {
    let (_room, over) = wide("BIA screen", 612.0);
    let [x, y, ..] = over.at();
    let from = [x, y];
    points(&over, from);
    settle();
    button(&over, from, true);
    i_slint_backend_testing::set_motion_preference(i_slint_backend_testing::MotionPreference::NoPreference);
    points(&over, [from[0] - 16.0, from[1] - 9.0]);
    let mut widths = vec![];
    for _ in 0..60 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
        let its = its_box(&over).unwrap();
        widths.push(its[2]);
        let ends = [MIC, MORE, LEAVE].map(|name| place_of(&in_box(&over, name).unwrap()));
        assert!(apart(ends[0], ends[1]) && apart(ends[1], ends[2]));
        assert!(
            ends.iter()
                .all(|one| one[0] >= its[0] && right(*one) <= right(its) + 0.5)
        );
    }
    assert!(widths.is_sorted(), "it only grows: {widths:?}");
    assert!(widths.last() > widths.first());
}

#[test]
fn the_menu_has_exactly_what_the_box_has_no_room_for() {
    const ASIDE: [&str; 3] = ["Microphone", "Camera", "Invite people"];
    let all = [(280.0, &[HEAR, SHARE, CAMERA][..]), (432.0, &[]), (700.0, &[])];
    each(all, |(across, first)| {
        let (_room, over) = wide("BIA screen", across);
        presses(&over, MORE);
        assert_eq!(rows(&over), [first, &ASIDE].concat(), "{across}");
        // I may not invite in every room.
        over.window.set_may_invite(false);
        settle();
        assert_eq!(rows(&over), [first, &ASIDE[..2]].concat(), "never empty");
        // While I share it has the way to stop too.
        if across < 400.0 {
            Sharing::get(&over.window).set_stand(SharingStand::Live);
            settle();
            assert_eq!(
                rows(&over)[1..4],
                ["Change source", "Home preview", "Stop sharing"]
            );
        }
    });
}

#[test]
fn whats_open_is_outside_the_picture_whole_and_wherever_theres_room() {
    let all = [(280.0, MORE), (432.0, MORE), (432.0, BOTH), (700.0, MORE)];
    let all = all.into_iter().flat_map(|one| [(one, false), (one, true)]);
    each(all, |((across, name), at_the_top)| {
        let (_room, over) = wide("BIA screen", across);
        if at_the_top {
            let from = inside(&over);
            button(&over, from, true);
            points(&over, [from[0] - 20.0, from[1]]);
            points(&over, [from[0] - 600.0, from[1] - 5000.0]);
            button(&over, [from[0] - 600.0, from[1] - 5000.0], false);
            comes_near(&over);
        }
        presses(&over, name);
        let [x, y, wide, tall] = menu(&over).expect(name);
        assert!(x >= 0.0 && x + wide <= 1920.0 && y >= 0.0 && y + tall <= 1032.0);
        let its = place_of(&in_box(&over, name).unwrap());
        if y > its[1] {
            assert!((y - its[1] - its[3] - 12.0).abs() < 1.0, "under its button");
            assert!(its[1] - 12.0 - tall < 0.0, "only without room over it");
        } else {
            assert!((its[1] - y - tall - 12.0).abs() < 1.0, "over its button");
        }
    });
}

#[test]
fn its_clear_of_the_camera_and_of_the_sound() {
    let widths = [280.0, 340.0, 402.0, 432.0, 500.0, 622.0, 700.0, 900.0];
    let all = widths
        .into_iter()
        .flat_map(|across| [("BIA screen", across), (ALL, across)]);
    each(all, |(streams, across)| {
        let (_room, over) = wide(streams, across);
        let sound = mute(&over);
        let its = its_box(&over).unwrap();
        assert!(apart(its, sound), "{streams} {across}: {its:?} {:?}", sound);
        if streams == ALL {
            let camera = place_of(&in_it(&over, "Swap with the camera").unwrap());
            assert!(apart(its, camera), "{across}: {its:?} {camera:?}");
            assert!(
                camera[0] - right(its) > 7.5 || camera[1] - its[1] - its[3] > 7.5,
                "{across}"
            );
        }
        let at = over.at();
        assert!(
            its[0] >= at[0] && right(its) <= right(at) && its[1] >= at[1],
            "in the picture"
        );
    });
}

#[test]
fn the_sounds_slider_and_the_box_are_never_over_each_other() {
    let all = [
        ("BIA screen", 280.0),
        ("BIA screen", 432.0),
        (ALL, 432.0),
        (ALL, 700.0),
    ];
    each(all, |(streams, across)| {
        let (_room, over) = wide(streams, across);
        let button = mute(&over);
        let sound = || {
            let all = ElementQuery::from_root(&over.window)
                .match_inherits("Sound")
                .find_all();
            all.iter()
                .map(place_of)
                .find(|one| one[0] <= button[0] + 1.0 && right(*one) >= right(button) - 1.0)
        };
        i_slint_backend_testing::set_motion_preference(
            i_slint_backend_testing::MotionPreference::NoPreference,
        );
        points(&over, [button[0] + 8.0, button[1] + button[3] / 2.0]);
        let mut opened = 0.0_f32;
        for _ in 0..80 {
            mock_elapsed_time(Duration::from_millis(10));
            slint::platform::update_timers_and_animations();
            let sound = sound().unwrap();
            opened = opened.max(sound[2]);
            if let Some(its) = its_box(&over) {
                assert!(apart(its, sound), "{streams} {across}: {its:?} {sound:?}");
            }
        }
        assert!(opened > button[2] + 20.0, "its slider came: {opened}");
        comes_near(&over);
        assert!(its_box(&over).is_some(), "and it's back");
    });
}

#[test]
fn the_mouse_goes_past_all_but_the_box_what_it_opens_and_its_hint() {
    let (_room, over) = wide("BIA screen", 280.0);
    let takes = |[x, y]: [f32; 2]| over.window.invoke_takes(x, y);
    let [x, y, wide, tall] = its_box(&over).unwrap();
    assert!(takes([x + 1.0, y + 1.0]) && takes([x + wide - 1.0, y + tall - 1.0]));
    presses(&over, MORE);
    let [x, y, wide, tall] = menu(&over).unwrap();
    assert!(y < over.at()[1] - 60.0, "it's over the picture's row too");
    for (across, down) in [(1.0, 1.0), (wide - 1.0, 1.0), (wide / 2.0, tall / 2.0)] {
        assert!(takes([x + across, y + down]), "{across} {down}");
    }
    for out in [
        [x - 2.0, y + 1.0],
        [x + wide / 2.0, y - 2.0],
        [40.0, 40.0],
        [1900.0, 20.0],
    ] {
        assert!(!takes(out), "{out:?}");
    }
    chooses(&over, HEAR);
    assert!(menu(&over).is_none());
    assert!(!takes([x + 1.0, y + 1.0]), "nothing stays where it was");
    // At rest nothing of it takes anything.
    over.window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerExited);
    settle();
    assert!(its_box(&over).is_none());
}

#[test]
fn a_menu_goes_soon_after_the_mouse_left_it() {
    let (_room, over) = wide("BIA screen", 432.0);
    presses(&over, MORE);
    for _ in 0..20 {
        over.menu_waits(false);
    }
    over.menu_waits(true);
    for _ in 0..20 {
        over.menu_waits(false);
    }
    settle();
    assert!(menu(&over).is_some(), "it was on it again");
    for _ in 0..10 {
        over.menu_waits(false);
    }
    settle();
    assert!(menu(&over).is_none());
    // And it opens again.
    comes_near(&over);
    presses(&over, MORE);
    assert!(menu(&over).is_some());
}

#[test]
fn a_press_on_a_button_never_moves_the_picture_and_a_drag_never_starts_there() {
    let (_room, over) = wide("BIA screen", 432.0);
    let heard = Heard::default();
    heard.listens(&over.window);
    let before = over.at();
    let its = its_box(&over).unwrap();
    let mic = place_of(&in_box(&over, MIC).unwrap());
    let line = [its[0] + 2.0, its[1] + 2.0];
    for from in [[mic[0] + 17.0, mic[1] + 17.0], line] {
        points(&over, from);
        settle();
        button(&over, from, true);
        points(&over, [from[0] - 90.0, from[1] - 90.0]);
        settle();
        assert_eq!(over.at(), before);
        button(&over, [from[0] - 90.0, from[1] - 90.0], false);
        settle();
    }
    assert_eq!(over.at(), before);
    comes_near(&over);
    heard.took();
    presses(&over, MIC);
    assert_eq!(heard.took(), ["microphone"]);
    assert_eq!(over.at(), before);
}

/// The same button in Xovê's own window.
fn presses_in_xove(window: &AppWindow, name: &str) {
    let its = ElementQuery::from_root(window)
        .match_inherits("RoomBar")
        .find_first()
        .unwrap();
    let found = its.query_descendants().match_accessible_label(name).find_first();
    found.expect(name).invoke_accessible_default_action();
    settle();
}

#[test]
fn a_press_does_what_the_same_button_does_in_xove_and_only_a_press_does() {
    each([(700.0, false), (280.0, true)], |(across, by_menu)| {
        let (room, over) = wide("BIA screen", across);
        Sharing::get(&room.window).set_can(true);
        let (mine, its) = (Heard::default(), Heard::default());
        mine.listens(&room.window);
        its.listens(&over.window);
        // Coming, going, opening and changing its width start nothing.
        presses(&over, MORE);
        // The press that closes the menu is only that.
        pulls(&over, 0.0);
        let by = if by_menu { 130.0 } else { -100.0 };
        let before = buttons(&over);
        pulls(&over, by);
        assert_ne!(buttons(&over), before);
        pulls(&over, -by);
        assert_eq!(buttons(&over), before);
        elsewhere(&room, false);
        elsewhere(&room, true);
        comes_near(&over);
        assert_eq!(its.took(), [""; 0]);
        for name in [MIC, CAMERA, SHARE] {
            if by_menu && name != MIC {
                presses(&over, MORE);
                chooses(&over, name);
            } else {
                presses(&over, name);
            }
            presses_in_xove(&room.window, name);
            let (its, mine) = (its.took(), mine.took());
            assert_eq!(its.len(), 1, "{name}");
            assert_eq!(its, mine, "{name}");
        }
        // What's on is turned off by the same one.
        MyCamera::get(&over.window).set_stand(SharingStand::Live);
        settle();
        if by_menu {
            presses(&over, MORE);
            chooses(&over, "Turn off camera");
        } else {
            presses(&over, "Turn off camera");
        }
        assert_eq!(its.took(), ["camera off"]);
    });
}

#[test]
fn what_i_hear_is_the_same_in_both_whichever_was_pressed() {
    let (room, over) = wide("BIA screen", 432.0);
    let both = || {
        (
            Voice::get(&room.window).get_silent(),
            Voice::get(&over.window).get_silent(),
        )
    };
    assert_eq!(both(), (false, false));
    presses(&over, HEAR);
    assert_eq!(both(), (true, true));
    assert!(in_box(&over, "Unmute sound").is_some());
    presses_in_xove(&room.window, "Unmute sound");
    assert_eq!(both(), (false, false));
    assert!(in_box(&over, HEAR).is_some());
}

/// Whether Xovê was brought to the front: from then on its page is the room's, and the picture isn't out.
fn is_in_front(room: &Watched, over: &Over) -> bool {
    room.window.get_open() == "SOFA" && !is_out(over)
}

#[test]
fn only_what_needs_xove_brings_it_to_the_front() {
    let (room, over) = wide("BIA screen", 700.0);
    elsewhere(&room, false);
    room.window.set_open("".into());
    settle();
    elsewhere(&room, true);
    Heard::default().listens(&over.window);
    comes_near(&over);
    for name in [MIC, HEAR, CAMERA] {
        presses(&over, name);
        assert!(is_out(&over) && room.window.get_open() == "", "{name}");
    }
    presses(&over, MORE);
    chooses(&over, "Invite people");
    assert!(is_in_front(&room, &over));
    assert!(room.window.get_at_mine());
}

#[test]
fn xoves_picker_opens_for_a_press_in_the_other_window_without_being_one() {
    let room = room("BIA screen", &PEOPLE);
    let heard = Heard::default();
    heard.listens(&room.window);
    let sharing = Sharing::get(&room.window);
    sharing.set_can(true);
    settle();
    assert!(in_dialog(&room.window).is_none());
    sharing.set_brought(1);
    settle();
    assert!(in_dialog(&room.window).is_some());
    assert_eq!(heard.took(), [""; 0], "it looks at nothing by itself");
}

fn in_dialog(window: &AppWindow) -> Option<ElementHandle> {
    let mut all = ElementHandle::find_by_accessible_label(window, "What to share");
    all.next()
}

#[test]
fn exit_leaves_the_room_and_the_picture_goes_with_it() {
    let (room, over) = wide("BIA screen", 280.0);
    let left = Rc::new(Cell::new(0));
    let count = left.clone();
    room.window.on_exit_mine(move || count.set(count.get() + 1));
    presses(&over, LEAVE);
    assert_eq!(left.get(), 1);
    // As the news say then.
    let out = xove_core::now::Now {
        wants: None,
        at: None,
        ..crate::room::tests::now("", &[])
    };
    room.show(&out);
    assert!(!is_out(&over) && !over.is_shown());
}

#[test]
fn inside_xove_the_picture_has_no_box() {
    let (room, _, _) = ready(room("BIA screen", &PEOPLE));
    room.window.set_open(SharedString::default());
    settle();
    assert!(Pip::get(&room.window).get_on());
    let its = ElementQuery::from_root(&room.window)
        .match_inherits(BOX)
        .find_first();
    assert!(its.is_none());
}
