//! The room's bar, wherever it goes: what it has, where it is, and that nothing is ever under it.
use super::*;
use crate::{
    Floating, MyCamera, RoomSettings, SettingsPage, Sharing, Toasts,
    e2e_stage::rests,
    rooms::tests::{show, window as plain},
};
use i_slint_backend_testing::{MotionPreference, set_motion_preference};
use slint::platform::Key;
use xove_core::rooms::Role;

const SIZES: [[f32; 2]; 2] = [[1280.0, 720.0], [1920.0, 1080.0]];
const ALL: [&str; 6] = [
    "BIA screen",
    "LEO camera",
    "RAFA screen",
    "GIL screen",
    "NINA screen",
    "DAVI camera",
];
const PEOPLE: [&str; 6] = ["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
const BAR: &str = "RoomBar";
/// How much of LIVE's picture is its light, over the sign and under it: `live-sign-light` of `live-sign-height`.
const LIGHT: f32 = 7.5 / 30.83;

fn size(room: &Watched, [wide, tall]: [f32; 2]) -> f32 {
    room.window.window().set_size(slint::LogicalSize::new(wide, tall));
    settle();
    crate::App::get(&room.window).get_part()
}

/// The whole bar, from its first piece to the way out.
fn bar(window: &AppWindow) -> [f32; 4] {
    let bar = ElementQuery::from_root(window).match_inherits(BAR).find_all();
    assert_eq!(bar.len(), 1, "there's one");
    let (at, size) = (bar[0].absolute_position(), bar[0].size());
    [at.x, at.y, size.width, size.height]
}

fn has(room: &Watched, name: &str) -> bool {
    held(&room.window, BAR, name)
        .is_some_and(|piece| piece.computed_opacity() > 0.5 && piece.size().width > 0.0)
}

fn there(room: &Watched) -> bool {
    held(&room.window, BAR, "Leave room").is_some_and(|piece| piece.computed_opacity() > 0.5)
}

fn middle([x, y, wide, tall]: [f32; 4]) -> [f32; 2] {
    [x + wide / 2.0, y + tall / 2.0]
}

fn foot([_, y, _, tall]: [f32; 4]) -> f32 {
    y + tall
}

fn apart(one: [f32; 4], other: [f32; 4]) -> bool {
    one[0] + one[2] <= other[0] + 0.5
        || other[0] + other[2] <= one[0] + 0.5
        || foot(one) <= other[1] + 0.5
        || foot(other) <= one[1] + 0.5
}

fn points(room: &Watched, [x, y]: [f32; 2]) {
    let position = slint::LogicalPosition::new(x, y);
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
}

/// A real press, wherever the bar's one is.
fn clicks(room: &Watched, name: &str) {
    let [x, y] = middle(among(&room.window, BAR, name));
    let (position, button) = (slint::LogicalPosition::new(x, y), PointerEventButton::Left);
    let window = room.window.window();
    points(room, [x, y]);
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn passes(millis: u64) {
    for _ in 0..millis / 10 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
}

/// Everything that starts something, counted.
fn starts(room: &Watched) -> Rc<Cell<u32>> {
    let times = Rc::new(Cell::new(0));
    let camera = MyCamera::get(&room.window);
    let (one, two, three, four) = (times.clone(), times.clone(), times.clone(), times.clone());
    camera.on_turn_on(move || one.set(one.get() + 1));
    camera.on_start_with(move |_| two.set(two.get() + 1));
    Sharing::get(&room.window).on_opened(move || three.set(three.get() + 1));
    Voice::get(&room.window).on_speak(move |_| four.set(four.get() + 1));
    times
}

/// In a room that can share, in this window.
fn there_in(streams: &str) -> Watched {
    let room = Watched::new();
    Sharing::get(&room.window).set_can(true);
    room.show(&now(streams, &PEOPLE));
    room
}

/// The window knows of the rooms too, as it does when it's opened: with so many others.
fn everywhere(room: &Watched, streams: &str, name: &str, others: usize) -> Now {
    let mut now = now(streams, &PEOPLE);
    now.rooms[0].name = name.into();
    now.rooms[0].role = Role::Owner;
    now.rooms
        .extend((0..others).map(|at| crate::rooms::tests::room(&format!("ROOM{at:02}"))));
    news(room, &now);
    now
}

fn news(room: &Watched, now: &Now) {
    let model = Rc::new(VecModel::default());
    room.window.set_rooms(ModelRc::from(model.clone()));
    show(&room.window, &model, now, &Pictures::default());
    let opens = || {
        let (window, now) = (room.window.as_weak(), now.clone());
        move |code: SharedString| {
            crate::rooms::open(&window.unwrap(), &code, &now);
        }
    };
    room.window.on_choose_room(opens());
    room.window.on_show_room(opens());
    room.show(now);
}

fn home(room: &Watched) {
    crate::rooms::go_home(&room.window);
    settle();
}

#[test]
fn over_the_one_thats_alone_it_hides_with_the_mouse_at_rest_and_never_while_its_in_use() {
    let room = there_in("BIA screen,LEO camera");
    for wide in SIZES {
        let part = size(&room, wide);
        away(&room.window);
        rests();
        assert!(!there(&room), "at rest");
        let stream = place(&room.window, "Bia's screen");
        points(&room, [stream[0] + stream[2] * 0.4, stream[1] + stream[3] * 0.4]);
        settle();
        assert!(there(&room), "the mouse moved");
        let at = bar(&room.window);
        assert!((middle(at)[0] - middle(stream)[0]).abs() < 1.0);
        assert!(
            (foot(stream) - foot(at) - 20.0 * part).abs() < 1.0,
            "{at:?} in {stream:?}"
        );
        rests();
        assert!(!there(&room));
        for name in ["Leave room", "Mute sound", "Share my screen", "Options"] {
            points(&room, middle(among(&room.window, BAR, name)));
            rests();
            rests();
            assert!(there(&room), "the mouse is on {name}");
        }
        clicks(&room, "Options");
        settle();
        assert!(room.says("Stream settings"));
        away(&room.window);
        rests();
        assert!(there(&room), "a menu of it is open");
        let floating = Floating::get(&room.window);
        floating.set_close_menu(floating.get_close_menu() + 1);
        settle();
        rests();
        assert!(!there(&room), "and closed");
    }
}

#[test]
fn full_screen_has_it_over_the_stream_in_both_views() {
    let room = there_in("BIA screen,LEO camera");
    let watching = Watching::get(&room.window);
    for many in [false, true] {
        watching.invoke_show_many(many);
        watching.set_filled(true);
        settle();
        points(&room, [500.0, 300.0]);
        settle();
        assert!(there(&room), "many: {many}");
        let at = bar(&room.window);
        assert!(
            (foot(at) - 700.0).abs() < 1.0 && (middle(at)[0] - 640.0).abs() < 1.0,
            "{at:?}"
        );
        away(&room.window);
        rests();
        assert!(!there(&room), "many: {many}");
        watching.set_filled(false);
        settle();
    }
}

#[test]
fn in_full_screen_the_sound_of_one_of_many_opens_clear_of_it() {
    let room = there_in("");
    let watching = Watching::get(&room.window);
    for wide in SIZES {
        for count in 2..=ALL.len() {
            watching.set_filled(false);
            room.show(&now(&ALL[..count].join(","), &PEOPLE));
            watching.invoke_show_many(true);
            watching.set_filled(true);
            size(&room, wide);
            for one in &ALL[..count] {
                let (who, _) = one.split_once(' ').unwrap();
                let who = name(who);
                points(&room, [wide[0] * 0.5, wide[1] * 0.3]);
                settle();
                let sound = [format!("Mute {who}"), format!("Turn {who}'s sound on")];
                let sound = sound
                    .iter()
                    .find_map(|name| held(&room.window, "Stage", name))
                    .unwrap();
                let (at, across) = (sound.absolute_position(), sound.size());
                points(&room, middle([at.x, at.y, across.width, across.height]));
                settle();
                let line = place(&room.window, &format!("{who}'s volume"));
                assert!(line[2] > 40.0, "it's open");
                assert!(
                    apart(line, bar(&room.window)),
                    "{who} of {count} in {wide:?}: {line:?}"
                );
            }
        }
    }
}

#[test]
fn nothing_is_under_it_nor_cut_with_any_number_of_streams_folded_or_not() {
    let room = there_in("");
    let watching = Watching::get(&room.window);
    for wide in SIZES {
        let part = size(&room, wide);
        for folded in [false, true] {
            watching.invoke_set_folded(folded);
            for count in 0..=ALL.len() {
                for many in [false, true] {
                    // One on the stage, or two and the rest under them.
                    room.show(&now("", &PEOPLE));
                    room.show(&now(&ALL[..count].join(","), &PEOPLE));
                    if count > 0 {
                        watching.invoke_show_many(false);
                        watching.invoke_pick("BIA screen".into());
                    }
                    if many && count > 1 {
                        watching.invoke_add("LEO camera".into());
                    }
                    rests();
                    let what = format!("{count} in {wide:?}, folded: {folded}, many: {many}");
                    let line = wide[1] - 25.0 * part;
                    let at = bar(&room.window);
                    let column = among(&room.window, "RoomPage", "People in Sofá");
                    assert!(
                        at[0] >= column[0] + column[2] && at[0] + at[2] <= wide[0],
                        "{what}"
                    );
                    let alone = count > 0 && !(many && count > 1);
                    if !alone {
                        assert!(there(&room), "always in sight: {what}");
                        assert!((foot(at) - line).abs() < 1.0, "{at:?} on {line}: {what}");
                    }
                    if count == 0 {
                        assert!(!has(&room, "Turn on camera") && !has(&room, "Share my screen"));
                        let says = ElementHandle::find_by_accessible_label(&room.window, "Share my screen");
                        assert!(says.count() > 0, "in the middle");
                        continue;
                    }
                    let cog = among(&room.window, "ViewSwitch", "Stream settings");
                    let full = among(&room.window, "ViewSwitch", "Full screen");
                    assert!((foot(cog) - line).abs() < 1.0, "{what}");
                    assert!(full[0] + full[2] <= wide[0], "{what}");
                    let switch = [cog[0], cog[1], full[0] + full[2] - cog[0], cog[3]];
                    assert!(apart(at, switch), "{at:?} {switch:?} {what}");
                    let smalls = ALL[1..count].iter().map(|one| {
                        let (who, kind) = one.split_once(' ').unwrap();
                        format!("Watch {}'s {kind}", name(who))
                    });
                    for small in smalls {
                        let Some(found) =
                            ElementHandle::find_by_accessible_label(&room.window, &small).next()
                        else {
                            continue;
                        };
                        let (there, size) = (found.absolute_position(), found.size());
                        let small = [there.x, there.y, size.width, size.height];
                        assert!(
                            apart(at, small) && apart(switch, small),
                            "{small:?} {at:?} {what}"
                        );
                    }
                    if !alone {
                        assert!((at[3] - 41.67 * part).abs() < 1.0, "50 at 1920: {what}");
                        for one in &ALL[..2] {
                            let (who, kind) = one.split_once(' ').unwrap();
                            let big = place(&room.window, &format!("{}'s {kind}", name(who)));
                            assert!(foot(big) <= at[1] - 11.0 * part, "{big:?} {at:?} {what}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn with_two_under_many_it_begins_and_ends_with_them() {
    let room = there_in(&ALL[..4].join(","));
    Watching::get(&room.window).invoke_add("LEO camera".into());
    for wide in SIZES {
        let part = size(&room, wide);
        let [first, last] =
            ["Watch Rafa's screen", "Watch Gil's screen"].map(|name| place(&room.window, name));
        let at = bar(&room.window);
        assert!((at[0] - first[0]).abs() < 1.0, "{at:?} {first:?}");
        assert!((at[0] + at[2] - last[0] - last[2]).abs() < 1.0, "{at:?} {last:?}");
        assert!((at[1] - foot(first) - 12.0 * part).abs() < 1.0, "14 at 1920");
    }
}

#[test]
fn its_controls_are_the_columns_with_the_same_state_and_do_the_same() {
    let room = there_in("BIA screen,LEO camera");
    let times = starts(&room);
    let voice = Voice::get(&room.window);
    let both = |name: &str| {
        [BAR, "PeopleColumn"].map(|piece| {
            let found = held(&room.window, piece, name).unwrap_or_else(|| panic!("{name} in {piece}"));
            found.accessible_enabled()
        })
    };
    points(&room, [700.0, 300.0]);
    settle();
    voice.set_why_not("This room has no voice".into());
    assert_eq!(both("Unmute microphone"), [Some(false); 2]);
    voice.set_why_not("".into());
    voice.set_mic(crate::MicStand::On);
    settle();
    assert_eq!(both("Mute microphone"), [Some(true); 2]);
    voice.set_mic(crate::MicStand::Off);
    Sharing::get(&room.window).set_can(false);
    settle();
    for name in ["Turn on camera", "Share my screen"] {
        assert_eq!(both(name), [Some(false); 2]);
    }
    Sharing::get(&room.window).set_can(true);
    settle();
    for (count, name) in ["Unmute microphone", "Turn on camera", "Share my screen"]
        .iter()
        .enumerate()
    {
        clicks(&room, name);
        settle();
        assert_eq!(times.get(), count as u32 + 1, "{name}");
    }
    MyCamera::get(&room.window).set_stand(crate::SharingStand::Live);
    settle();
    both("Turn off camera");
}

#[test]
fn an_arrow_opens_a_list_and_starts_nothing() {
    let room = there_in("BIA screen,LEO camera");
    let times = starts(&room);
    let row = |name: &str, on| crate::Entry {
        kind: crate::EntryKind::Option,
        id: name.into(),
        text: name.into(),
        on,
        ..Default::default()
    };
    let rows =
        |names: [&str; 2]| ModelRc::new(VecModel::from(vec![row(names[0], true), row(names[1], false)]));
    let voice = Voice::get(&room.window);
    voice.set_microphones(rows(["Desk microphone", "Headset"]));
    let weak = room.window.as_weak();
    voice.on_list_microphones(move || {
        let window = weak.unwrap();
        let voice = Voice::get(&window);
        voice.set_listed(voice.get_listed() + 1);
    });
    let camera = MyCamera::get(&room.window);
    camera.set_cameras(rows(["Desk camera", "Door camera"]));
    let weak = room.window.as_weak();
    camera.on_look(move || {
        let window = weak.unwrap();
        let camera = MyCamera::get(&window);
        camera.set_listed(camera.get_listed() + 1);
    });
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (one, two) = (chosen.clone(), chosen.clone());
    voice.on_use_microphone(move |id| one.borrow_mut().push(id.to_string()));
    camera.on_choose_camera(move |id| two.borrow_mut().push(id.to_string()));
    points(&room, [700.0, 300.0]);
    settle();
    for (arrow, other) in [
        ("Choose the microphone", "Headset"),
        ("Choose the camera", "Door camera"),
    ] {
        clicks(&room, arrow);
        settle();
        let found: Vec<_> = ElementHandle::find_by_accessible_label(&room.window, other).collect();
        assert_eq!(found.len(), 1, "one list, for {arrow}");
        let row = place(&room.window, other);
        assert!(foot(row) < bar(&room.window)[1], "over the bar");
        press(&room.window, other);
        settle();
    }
    // Whether Home shows small pictures of it is no camera.
    let sharing = crate::Sharing::get(&room.window);
    camera.set_cameras(ModelRc::new(VecModel::from(vec![sharing.get_of_preview()])));
    let turned = Rc::new(Cell::new(0));
    let count = turned.clone();
    sharing.on_turn_preview(move || count.set(count.get() + 1));
    clicks(&room, "Choose the camera");
    settle();
    press(&room.window, "Home preview");
    assert_eq!(turned.get(), 1);
    assert_eq!(*chosen.borrow(), ["Headset", "Door camera"]);
    assert_eq!(times.get(), 0, "nothing was turned on");
}

#[test]
fn the_other_options_are_only_what_that_person_can_open() {
    let room = there_in("BIA screen");
    let entries = ["Stream settings", "Invite people", "Room settings"];
    let options = || {
        points(&room, [700.0, 300.0]);
        settle();
        clicks(&room, "Options");
        settle();
        let shown = entries.map(|name| {
            ElementQuery::from_root(&room.window)
                .match_inherits(BAR)
                .match_descendants()
                .match_accessible_role(AccessibleRole::Button)
                .match_accessible_label(name)
                .find_first()
                .is_some()
                || ElementHandle::find_by_accessible_label(&room.window, name)
                    .any(|one| one.accessible_role() != Some(AccessibleRole::Button))
        });
        let floating = Floating::get(&room.window);
        floating.set_close_menu(floating.get_close_menu() + 1);
        settle();
        shown
    };
    room.window.set_may_invite(false);
    room.window.set_may_settings(false);
    assert_eq!(options(), [true, false, false]);
    room.window.set_may_invite(true);
    room.window.set_may_settings(true);
    assert_eq!(options(), [true; 3]);
    // With nobody live there's nothing to choose about the streams, and for some nothing at all.
    room.show(&now("", &PEOPLE));
    assert!(has(&room, "Options"));
    room.window.set_may_invite(false);
    room.window.set_may_settings(false);
    settle();
    assert!(!has(&room, "Options"));
}

/// A room where everything moves.
fn moving(streams: &str) -> Watched {
    let room = there_in(streams);
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(&room.window).set_still(false);
    rests();
    room
}

fn flying(room: &Watched) -> Vec<[f32; 4]> {
    let two = ElementQuery::from_root(&room.window)
        .match_inherits("Flies")
        .find_all();
    two.iter()
        .map(|one| {
            let (at, size) = (one.absolute_position(), one.size());
            [at.x, at.y, size.width, size.height]
        })
        .collect()
}

#[test]
fn my_camera_and_my_share_glide_to_it_when_someone_shares_and_back_when_nobody_does() {
    let room = moving("");
    let times = starts(&room);
    let [camera, share] =
        ["Turn on camera", "Share my screen"].map(|name| among(&room.window, "StageWords", name));
    room.show_now(&now("BIA screen,LEO camera", &PEOPLE));
    passes(30);
    let start = flying(&room);
    assert_eq!(start.len(), 2);
    assert!(
        (start[0][1] - camera[1]).abs() < 60.0 && (start[1][1] - share[1]).abs() < 60.0,
        "{start:?}"
    );
    passes(200);
    let half = flying(&room);
    assert!(half[0][1] > start[0][1] + 30.0 && there(&room), "{half:?}");
    // What's on its way isn't a button, and what's there takes no press for a moment.
    for wait in [200, 150, 200] {
        clicks(&room, "Turn on camera");
        clicks(&room, "Share my screen");
        assert_eq!(times.get(), 0);
        passes(wait);
    }
    assert!(flying(&room).is_empty() && has(&room, "Turn on camera"));
    clicks(&room, "Turn on camera");
    assert_eq!(times.get(), 0, "it has just come");
    passes(600);
    clicks(&room, "Turn on camera");
    assert_eq!(times.get(), 1);

    rests();
    let bar = among(&room.window, BAR, "Turn on camera");
    room.show_now(&now("", &PEOPLE));
    passes(30);
    let back = flying(&room);
    assert_eq!(back.len(), 2);
    assert!((back[0][1] - bar[1]).abs() < 60.0, "{back:?} from {bar:?}");
    passes(900);
    assert!(flying(&room).is_empty() && !has(&room, "Turn on camera"));
    assert!(
        held(&room.window, "StageWords", "Turn on camera")
            .unwrap()
            .computed_opacity()
            > 0.9
    );
    assert_eq!(times.get(), 1, "going there and back starts nothing");
}

#[test]
fn without_animations_nothing_glides_and_the_moment_with_no_press_is_still_there() {
    let room = there_in("");
    crate::Scene::get(&room.window).set_still(true);
    rests();
    let times = starts(&room);
    room.show_now(&now("BIA screen,LEO camera", &PEOPLE));
    passes(50);
    assert!(flying(&room).is_empty());
    clicks(&room, "Turn on camera");
    assert_eq!(times.get(), 0);
    passes(600);
    clicks(&room, "Turn on camera");
    assert_eq!(times.get(), 1);
}

#[test]
fn going_into_a_room_where_someone_shares_glides_nothing() {
    let room = moving("");
    let mut other = now("BIA screen", &PEOPLE);
    other.rooms[0].code = "FRI".into();
    (other.wants, other.at) = (Some("FRI".into()), Some("FRI".into()));
    room.window.set_open_room(crate::RailRoom {
        code: "FRI".into(),
        name: "Friday".into(),
        ..Default::default()
    });
    room.window.set_open("FRI".into());
    room.show_now(&other);
    for _ in 0..10 {
        passes(50);
        assert!(flying(&room).is_empty());
    }
}

#[test]
fn folded_i_am_among_the_others_and_one_button_has_my_screen_and_my_camera() {
    let room = there_in("BIA screen,LEO camera");
    let times = starts(&room);
    let watching = Watching::get(&room.window);
    watching.invoke_set_folded(true);
    settle();
    let within = |name: &str| among(&room.window, "PeopleColumn", name);
    assert!(within("Hugo, your menu")[1] > within("Davi")[1]);
    assert!(foot(within("Hugo, your menu")) < within("Unmute microphone")[1]);
    let share = "Share a screen or a camera";
    let opens = |name: &str| {
        let button = held(&room.window, "PeopleColumn", share).unwrap();
        button.invoke_accessible_default_action();
        settle();
        let found: Vec<_> = ElementHandle::find_by_accessible_label(&room.window, name)
            .filter(|one| one.accessible_role() != Some(AccessibleRole::Button))
            .collect();
        assert_eq!(found.len(), 1, "{name}");
        let (at, size) = (found[0].absolute_position(), found[0].size());
        assert!(
            at.x > within(share)[0] && at.y + size.height <= 720.0,
            "beside it"
        );
        found[0].invoke_accessible_default_action();
        settle();
    };
    opens("Share my screen");
    assert_eq!(times.get(), 1);
    press(&room.window, "Close");
    settle();
    opens("Turn on camera");
    assert_eq!(times.get(), 2);
    let stopped = Rc::new(Cell::new(0));
    let (one, two) = (stopped.clone(), stopped.clone());
    Sharing::get(&room.window).on_stop(move || one.set(one.get() + 1));
    MyCamera::get(&room.window).on_turn_off(move || two.set(two.get() + 1));
    Sharing::get(&room.window).set_stand(crate::SharingStand::Live);
    MyCamera::get(&room.window).set_stand(crate::SharingStand::Live);
    settle();
    opens("Stop sharing");
    opens("Turn off camera");
    assert_eq!((stopped.get(), times.get()), (2, 2));
    opens("Change source");
    assert_eq!(times.get(), 3);
    watching.invoke_set_folded(false);
    settle();
    let me = within("Hugo, your menu");
    assert!(
        me[1] > 600.0 && held(&room.window, "PeopleColumn", share).is_none(),
        "unfolded it's as it was"
    );
}

#[test]
fn folded_the_people_are_as_wide_as_the_rail_and_nothing_in_it_is_cut() {
    let room = there_in("BIA screen,LEO camera");
    everywhere(&room, "BIA screen,LEO camera", "Sofá", 3);
    Watching::get(&room.window).invoke_set_folded(true);
    for wide in SIZES {
        size(&room, wide);
        settle();
        let of = |name: &str| {
            ElementQuery::from_root(&room.window)
                .match_inherits(name)
                .find_first()
                .unwrap()
        };
        let (rail, column) = (of("Rail"), of("PeopleColumn"));
        assert!((rail.size().width - column.size().width).abs() < 0.5);
        let (left, right) = (
            column.absolute_position().x,
            column.absolute_position().x + column.size().width,
        );
        let signs = column.query_descendants().match_inherits("LiveSign").find_all();
        assert_eq!(signs.len(), 2);
        let places = signs
            .iter()
            .map(|one| (one.absolute_position().x, one.size().width));
        let buttons = [
            "Show the names",
            "Davi",
            "Hugo, your menu",
            "Unmute microphone",
            "Leave room",
        ]
        .map(|name| {
            let at = among(&room.window, "PeopleColumn", name);
            (at[0], at[2])
        });
        for (x, width) in places.chain(buttons) {
            assert!(
                x >= left + 2.0 && x + width <= right - 2.0,
                "{x} {width} in {left} {right}"
            );
            assert!(
                (x + width / 2.0 - (left + right) / 2.0).abs() < 1.0,
                "in its middle"
            );
        }
        // The room's square is the bar's.
        let square = among(&room.window, "PeopleColumn", "Show the names");
        let spot = rail
            .query_descendants()
            .match_inherits("RoomSpot")
            .find_first()
            .unwrap();
        assert!((square[2] - spot.size().width).abs() < 0.5 && square[2] == square[3]);
        // LIVE is over the foot of each face, clear of its letters, and hangs a little under it.
        let part = crate::App::get(&room.window).get_part();
        let faces = column
            .query_descendants()
            .match_inherits("SpeakingInitials")
            .find_all();
        for (sign, face) in signs.iter().zip(&faces) {
            let letters = face
                .query_descendants()
                .match_inherits("Words")
                .find_first()
                .unwrap();
            let ends = |piece: &ElementHandle| {
                let top = piece.absolute_position().y;
                [top, top + piece.size().height]
            };
            // Its picture has room for its light, which isn't the sign.
            let light = sign.size().height * LIGHT;
            let [top, foot] = [ends(sign)[0] + light, ends(sign)[1] - light];
            assert!(top >= ends(&letters)[1], "{top} on {:?}", ends(&letters));
            let hangs = (foot - ends(face)[1]) / part;
            assert!((2.0..6.0).contains(&hangs), "{hangs}");
        }
    }
}

#[test]
fn folded_my_controls_are_level_with_what_is_at_the_foot_of_the_rail() {
    let room = there_in("");
    let crowd: Vec<String> = (0..19).map(|at| format!("P{at:02}")).collect();
    let crowd: Vec<&str> = crowd.iter().map(String::as_str).collect();
    room.show(&now("P00 screen,P01 camera", &crowd));
    room.window.set_me("Hugo".into());
    Watching::get(&room.window).invoke_set_folded(true);
    for admin in [false, true] {
        room.window.set_admin(admin);
        for wide in SIZES {
            size(&room, wide);
            settle();
            let mut rail = vec!["Hugo", "Settings", "Buy me a coffee", "Notifications"];
            if admin {
                rail.insert(2, "Administration");
            }
            let mine = [
                "Leave room",
                "Share a screen or a camera",
                "Mute sound",
                "Unmute microphone",
            ];
            for (one, other) in mine.iter().zip(rail) {
                let [mine, its] = [
                    among(&room.window, "PeopleColumn", one),
                    among(&room.window, "Rail", other),
                ];
                assert!(
                    (middle(mine)[1] - middle(its)[1]).abs() < 0.5,
                    "{one} {mine:?} and {other} {its:?} in {wide:?}, admin: {admin}"
                );
            }
            // With everyone there, only the people scroll.
            let column = among(&room.window, "RoomPage", "People in Sofá");
            let exit = among(&room.window, "PeopleColumn", "Leave room");
            assert!(foot(exit) < foot(column) && foot(column) <= wide[1]);
            let list = ElementQuery::from_root(&room.window)
                .match_inherits("PeopleColumn")
                .match_descendants()
                .match_inherits("Scrolls")
                .find_first()
                .unwrap();
            let ends = list.absolute_position().y + list.size().height;
            assert!(list.size().height > 100.0);
            assert!(ends <= among(&room.window, "PeopleColumn", "Unmute microphone")[1]);
        }
    }
}

#[test]
fn it_follows_me_to_home_with_the_rooms_name_which_goes_back() {
    let room = there_in("");
    everywhere(&room, "", "Sofá", 3);
    assert!(!room.says("Back to Sofá"), "not in the room itself");
    home(&room);
    // Nobody shares, and there's no middle of a stage here.
    for name in [
        "Back to Sofá",
        "Unmute microphone",
        "Turn on camera",
        "Share my screen",
        "Options",
    ] {
        assert!(has(&room, name), "{name}");
    }
    rests();
    assert!(there(&room), "always in sight");
    let name = among(&room.window, BAR, "Back to Sofá");
    assert!(name[0] < among(&room.window, BAR, "Unmute microphone")[0]);
    let gone = Rc::new(Cell::new(0));
    let count = gone.clone();
    room.window.on_exit_mine(move || count.set(count.get() + 1));
    clicks(&room, "Leave room");
    assert_eq!(gone.get(), 1);
    clicks(&room, "Back to Sofá");
    settle();
    assert_eq!(room.window.get_open(), "SOFA");
    assert!(!room.says("Back to Sofá"));
}

#[test]
fn it_isnt_there_when_im_in_no_room() {
    let room = there_in("");
    let mut now = everywhere(&room, "", "Sofá", 3);
    home(&room);
    assert!(there(&room));
    (now.room, now.seat, now.wants, now.at) = (None, Seat::Out, None, None);
    news(&room, &now);
    assert!(!there(&room));
    assert_eq!(Floating::get(&room.window).get_foot(), 0.0);
}

#[test]
fn what_it_opens_from_another_page_is_of_the_room_im_in() {
    let room = there_in("");
    let mut now = everywhere(&room, "", "Sofá", 3);
    let option = |name: &str| {
        clicks(&room, "Options");
        settle();
        press(&room.window, name);
        settle();
        settle();
    };
    home(&room);
    option("Room settings");
    assert_eq!(room.window.get_open(), "SOFA");
    assert_eq!(RoomSettings::get(&room.window).get_page(), SettingsPage::General);
    assert!(there(&room) && has(&room, "Back to Sofá"));
    home(&room);
    option("Invite people");
    assert_eq!(room.window.get_open(), "SOFA");
    assert_eq!(RoomSettings::get(&room.window).get_page(), SettingsPage::None);
    assert!(
        room.says("Invite people to Sofá")
            || held(&room.window, "InvitePanel", "Create an invite").is_some()
            || Floating::get(&room.window).get_menu_open()
    );
    // A member who may do neither has nothing to open there.
    now.rooms[0].role = Role::Member;
    news(&room, &now);
    home(&room);
    assert!(has(&room, "Back to Sofá") && !has(&room, "Options"));
}

#[test]
fn it_is_on_another_rooms_page_too_and_only_once() {
    let room = there_in("BIA screen");
    let now = everywhere(&room, "BIA screen", "Sofá", 3);
    crate::rooms::open(&room.window, "ROOM01", &now);
    news(&room, &now);
    assert_eq!(room.window.get_open(), "ROOM01");
    for wide in SIZES {
        size(&room, wide);
        let at = bar(&room.window);
        assert!(there(&room) && has(&room, "Back to Sofá"));
        assert!(foot(at) <= wide[1] && at[0] + at[2] <= wide[0]);
        let column = ElementQuery::from_root(&room.window)
            .match_inherits("PeopleColumn")
            .find_first()
            .unwrap();
        assert!(at[0] >= column.absolute_position().x + column.size().width);
    }
}

/// Where the small picture's foot is until I move it.
fn small_rests(room: &Watched, size: [f32; 2]) -> f32 {
    let area = xove_core::pip::Area {
        size,
        top: room.window.get_bar_height(),
        part: crate::App::get(&room.window).get_part(),
        bar: [0.0; 4],
        row: 0.0,
    };
    let [_, y, _, tall] = area.rest(xove_core::pip::Kept::FIRST, 16.0 / 9.0);
    y + tall
}

fn on_page(room: &Watched, page: &str, now: &Now) {
    match page {
        "Home" => home(room),
        "settings" => {
            RoomSettings::get(&room.window).set_page(SettingsPage::General);
            room.window.set_open("SOFA".into());
        }
        _ => {
            crate::rooms::open(&room.window, "ROOM01", now);
            news(room, now);
        }
    }
    settle();
}

#[test]
fn away_from_the_room_its_one_box_level_with_the_small_picture() {
    let room = there_in("BIA screen");
    let now = everywhere(&room, "BIA screen", "Sofá", 3);
    for page in ["Home", "settings", "another room"] {
        RoomSettings::get(&room.window).set_page(SettingsPage::None);
        on_page(&room, page, &now);
        for wide in SIZES {
            let part = size(&room, wide);
            let at = bar(&room.window);
            let what = format!("{page} in {wide:?}: {at:?}");
            assert!((at[3] - 55.0 * part).abs() < 0.5, "66 at 1920, {what}");
            assert!((foot(at) - small_rests(&room, wide)).abs() < 1.0, "{what}");
            if page == "Home" {
                let small = room.window.get_pip_at();
                assert!((foot(at) - small.y - small.height).abs() < 1.0, "{what}");
            }
            // The room's own shape is as far from the box above, under and before it.
            let name = among(&room.window, BAR, "Back to Sofá");
            let away = [name[0] - at[0], name[1] - at[1], foot(at) - foot(name)];
            assert!(
                away.iter().all(|one| (one - 5.0 * part).abs() < 0.5),
                "{away:?}, {what}"
            );
            let row = [
                "Unmute microphone",
                "Choose the microphone",
                "Mute sound",
                "Turn on camera",
                "Choose the camera",
                "Share my screen",
                "Options",
                "Leave room",
            ]
            .map(|name| among(&room.window, BAR, name));
            let mut before = name;
            for one in row {
                assert!((middle(one)[1] - middle(at)[1]).abs() < 0.5, "{what}");
                assert!((one[3] - 36.67 * part).abs() < 0.5, "44 at 1920, {what}");
                assert!(one[0] >= before[0] + before[2] - 2.0 * part, "{what}");
                before = one;
            }
            let ends = at[0] + at[2] - before[0] - before[2];
            assert!((ends - 10.0 * part).abs() < 0.5, "{ends}, {what}");
        }
    }
}

#[test]
fn the_box_says_who_is_in_the_room_as_home_does() {
    let room = there_in("");
    let mut now = everywhere(&room, "", "Sofá", 3);
    for (people, says) in [
        (1, "Only you"),
        (2, "You and 1 other"),
        (6, "You and 5 others"),
        (20, "You and 19 others"),
    ] {
        now.rooms[0].people = people;
        news(&room, &now);
        home(&room);
        let button = held(&room.window, BAR, "Back to Sofá").unwrap();
        assert_eq!(button.accessible_description().unwrap(), says);
        let words = button.query_descendants().match_inherits("Words").find_all();
        let who = words.last().unwrap();
        assert!(who.computed_opacity() > 0.5 && who.size().width > 0.0);
        let ends = who.absolute_position().x + who.size().width;
        assert!(ends <= button.absolute_position().x + button.size().width - 5.0);
    }
}

#[test]
fn with_little_room_the_name_gives_up_its_own_first() {
    let room = there_in("");
    let name = "Friday games and movies with everyone";
    let now = everywhere(&room, "", name, 3);
    on_page(&room, "settings", &now);
    let mut widths = Vec::new();
    for wide in [1280.0, 960.0, 860.0, 800.0, 760.0] {
        size(&room, [wide, 720.0]);
        let at = bar(&room.window);
        let button = among(&room.window, BAR, &format!("Back to {name}"));
        assert!(button[2] >= 44.0 - 0.5, "its picture stays: {button:?}");
        let exit = among(&room.window, BAR, "Leave room");
        assert!(
            exit[0] + exit[2] <= at[0] + at[2] && at[0] + at[2] <= wide,
            "{at:?} in {wide}"
        );
        widths.push(button[2]);
    }
    assert!(widths.is_sorted_by(|one, other| one >= other), "{widths:?}");
    assert!((widths[4] - 44.0).abs() < 0.5, "only its picture: {widths:?}");
}

#[test]
fn a_menu_of_the_box_is_clear_of_it() {
    let room = there_in("");
    everywhere(&room, "", "Sofá", 3);
    home(&room);
    for wide in SIZES {
        let part = size(&room, wide);
        clicks(&room, "Options");
        settle();
        let panel = ElementQuery::from_root(&room.window)
            .match_inherits("Panel")
            .find_first()
            .unwrap();
        let ends = panel.absolute_position().y + panel.size().height;
        let gap = (bar(&room.window)[1] - ends) / part;
        assert!((gap - 12.0).abs() < 1.0, "{gap}");
        let floating = Floating::get(&room.window);
        floating.set_close_menu(floating.get_close_menu() + 1);
        settle();
    }
}

/// Where the rooms of Home end. Activity has a list of its own, at the right.
fn list_ends(room: &Watched) -> f32 {
    let lists = ElementQuery::from_root(&room.window)
        .match_inherits("Home")
        .match_descendants()
        .match_inherits("Scrolls")
        .find_all();
    let left = |one: &ElementHandle| one.absolute_position().x;
    let list = lists
        .iter()
        .min_by(|one, other| left(one).total_cmp(&left(other)))
        .unwrap();
    list.absolute_position().y + list.size().height
}

#[test]
fn on_home_every_room_is_seen_whole_over_it_and_its_clear_of_activity() {
    let room = there_in("");
    for (name, others) in [("Sofá", 30), ("Friday games and movies with everyone I know", 30)] {
        everywhere(&room, "", name, others);
        home(&room);
        for wide in SIZES {
            let part = size(&room, wide);
            let at = bar(&room.window);
            let activity = place(&room.window, "Activity");
            assert!(
                at[0] >= 76.0 * part && at[0] + at[2] <= activity[0],
                "{at:?} {activity:?}"
            );
            assert!(foot(activity) > at[1], "Activity is as tall as ever");
            assert!((foot(at) - small_rests(&room, wide)).abs() < 1.0, "{at:?}");
            let ends = list_ends(&room);
            assert!(
                (at[1] - ends - 12.0 * part).abs() < 1.0,
                "{ends} and {at:?}: 14 at 1920"
            );
            let position = slint::LogicalPosition::new(400.0, 400.0);
            let scroll = |delta_y| {
                let window = room.window.window();
                window.dispatch_event(WindowEvent::PointerScrolled {
                    position,
                    delta_x: 0.0,
                    delta_y,
                });
                settle();
            };
            scroll(-9000.0);
            let shown = |at| {
                ElementHandle::find_by_accessible_label(&room.window, &format!("Open ROOM{at:02}")).next()
            };
            let last = (0..others).filter_map(shown).map(|one| {
                let (there, size) = (one.absolute_position(), one.size());
                [there.x, there.y, size.width, size.height]
            });
            let last = last.fold(0.0_f32, |far, one| far.max(foot(one)));
            assert!(
                last <= ends + 0.5 && last > ends - 60.0 * part,
                "{last} in {ends}"
            );
            scroll(9000.0);
        }
        press(&room.window, &format!("Back to {name}"));
        settle();
    }
}

#[test]
fn the_end_of_homes_rooms_glides_when_the_bar_goes() {
    let room = moving("");
    let mut now = everywhere(&room, "", "Sofá", 13);
    home(&room);
    rests();
    let ends = || list_ends(&room);
    let before = ends();
    (now.room, now.seat, now.wants, now.at) = (None, Seat::Out, None, None);
    let model = Rc::new(VecModel::default());
    room.window.set_rooms(ModelRc::from(model.clone()));
    show(&room.window, &model, &now, &Pictures::default());
    passes(60);
    let half = ends();
    rests();
    assert!(before < half && half < ends(), "{before} {half} {}", ends());
}

fn toast(room: &Watched) {
    let card = crate::ToastCard {
        id: 1,
        text: "Nina is live".into(),
        ..Default::default()
    };
    Toasts::get(&room.window).set_cards(ModelRc::new(VecModel::from(vec![card])));
    settle();
}

fn toast_at(room: &Watched) -> [f32; 4] {
    let view = ElementQuery::from_root(&room.window)
        .match_inherits("ToastView")
        .find_first()
        .unwrap();
    let card = view
        .query_descendants()
        .match_inherits("Card")
        .find_first()
        .unwrap();
    let (at, size) = (card.absolute_position(), card.size());
    [at.x, at.y, size.width, size.height]
}

#[test]
fn a_line_that_comes_stands_over_it_wherever_it_is() {
    let room = there_in("");
    everywhere(&room, "", "Sofá", 3);
    toast(&room);
    let watching = Watching::get(&room.window);
    for wide in SIZES {
        let part = size(&room, wide);
        let over = |what: &str| {
            let (line, at) = (toast_at(&room), bar(&room.window));
            assert!(
                (at[1] - foot(line) - 12.0 * part).abs() < 1.0,
                "{what}: {line:?} over {at:?}"
            );
            let middle = |one: [f32; 4]| one[0] + one[2] / 2.0;
            assert!(
                (middle(line) - middle(at)).abs() < 1.0,
                "{what}: {line:?} in the middle of {at:?}"
            );
        };
        room.window.set_open("SOFA".into());
        settle();
        over("an empty room");
        home(&room);
        over("Home");
        RoomSettings::get(&room.window).set_page(SettingsPage::General);
        room.window.set_open("SOFA".into());
        settle();
        over("settings");
        RoomSettings::get(&room.window).set_page(SettingsPage::None);
        room.show(&now(&ALL[..4].join(","), &PEOPLE));
        watching.invoke_add("LEO camera".into());
        settle();
        over("many");
        watching.set_filled(true);
        settle();
        over("full screen");
        // It hides with the mouse at rest, and the line stays where it is.
        let shown = toast_at(&room);
        away(&room.window);
        rests();
        assert_eq!(toast_at(&room), shown);
        watching.set_filled(false);
        watching.invoke_show_many(false);
        points(&room, [700.0, 300.0]);
        settle();
        assert!(
            apart(toast_at(&room), bar(&room.window)),
            "over the one that's alone"
        );
        room.show(&now("", &PEOPLE));
    }
}

#[test]
fn with_no_bar_a_line_is_where_it_always_was() {
    let window = plain();
    window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
    assert_eq!(Floating::get(&window).get_foot(), 0.0);
}

#[test]
fn the_small_picture_never_rests_on_it() {
    let room = there_in(&ALL[..4].join(","));
    everywhere(
        &room,
        &ALL[..4].join(","),
        "Friday games and movies with everyone",
        13,
    );
    home(&room);
    let small = |window: &AppWindow| {
        let at = window.get_pip_at();
        [at.x, at.y, at.width, at.height]
    };
    let pip = crate::Pip::get(&room.window);
    assert!(small(&room.window)[2] > 100.0);
    for wide in SIZES {
        size(&room, wide);
        assert!(
            apart(small(&room.window), bar(&room.window)),
            "where it first goes"
        );
        // Kept from before.
        for across in [0.0, 0.2, 0.4, 0.6, 0.8, 1.0] {
            for down in [0.0, 0.5, 0.9, 1.0] {
                for size in [180.0, 360.0, 520.0] {
                    pip.set_across(across);
                    pip.set_down(down);
                    pip.set_size(size);
                    settle();
                    let (at, bar) = (small(&room.window), bar(&room.window));
                    assert!(apart(at, bar), "{at:?} {bar:?} from {across} {down}");
                    let rows = ElementQuery::from_root(&room.window)
                        .match_inherits("PictureInPicture")
                        .match_descendants()
                        .match_inherits("Small")
                        .find_all();
                    for one in rows {
                        let (there, size) = (one.absolute_position(), one.size());
                        let one = [there.x, there.y, size.width, size.height];
                        assert!(apart(one, bar), "its row: {one:?} {bar:?} with it at {at:?}");
                    }
                }
            }
        }
    }
    // Held it goes over the bar, and let go there it goes the shortest way out.
    size(&room, SIZES[1]);
    pip.set_size(360.0);
    pip.set_across(0.5);
    pip.set_down(0.4);
    settle();
    let from = small(&room.window);
    let grab = [from[0] + from[2] * 0.4, from[1] + from[3] * 0.6];
    let to = [bar(&room.window)[0] + 200.0, grab[1] + 500.0];
    let at = |[x, y]: [f32; 2]| slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let window = room.window.window();
    points(&room, grab);
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at(grab),
        button,
    });
    for part in [0.2, 0.5, 0.8, 1.0] {
        points(
            &room,
            [
                grab[0] + (to[0] - grab[0]) * part,
                grab[1] + (to[1] - grab[1]) * part,
            ],
        );
        settle();
    }
    let held = small(&room.window);
    assert!(!apart(held, bar(&room.window)), "it passes over it: {held:?}");
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button,
    });
    settle();
    let landed = small(&room.window);
    assert!(apart(landed, bar(&room.window)), "{landed:?}");
    assert!(
        (landed[0] - held[0]).abs() < 1.0 || (landed[1] - held[1]).abs() < 1.0,
        "one way"
    );
    size(&room, SIZES[0]);
    assert!(
        apart(small(&room.window), bar(&room.window)),
        "in a smaller window"
    );
}

#[test]
fn nothing_of_a_rooms_settings_ends_under_it() {
    let room = there_in("");
    everywhere(&room, "", "Friday games and movies with everyone", 3);
    let settings = RoomSettings::get(&room.window);
    settings.set_page(SettingsPage::General);
    settings.set_saved_name("Sofá".into());
    settings.set_name("Sofá da sala".into());
    settle();
    for wide in SIZES {
        size(&room, wide);
        let at = bar(&room.window);
        assert!(there(&room) && at[0] + at[2] <= wide[0]);
        for name in ["Save", "Cancel", "Delete the room"] {
            assert!(apart(place(&room.window, name), at), "{name}");
        }
        for page in [
            SettingsPage::General,
            SettingsPage::Members,
            SettingsPage::Invites,
        ] {
            settings.set_page(page);
            settle();
            let lists = ElementQuery::from_root(&room.window)
                .match_inherits("RoomSettingsPage")
                .match_descendants()
                .match_inherits("Scrolls")
                .find_all();
            assert!(!lists.is_empty());
            for list in lists {
                let (there, size) = (list.absolute_position(), list.size());
                let area = [there.x, there.y, size.width, size.height];
                assert!(apart(area, at), "{page:?}: {area:?} {at:?}");
            }
        }
        settings.set_page(SettingsPage::General);
        settle();
    }
}

#[test]
fn a_long_name_goes_by_once_and_again_under_the_mouse_and_a_short_one_never() {
    let room = moving("");
    let name = "Friday games and movies with everyone";
    let along = |room: &Watched| {
        let words = ElementQuery::from_root(&room.window)
            .match_inherits("PassingName")
            .match_descendants()
            .match_inherits("Words")
            .find_first()
            .unwrap();
        words.absolute_position().x
    };
    everywhere(&room, "", name, 3);
    home(&room);
    let button = among(&room.window, BAR, &format!("Back to {name}"));
    assert!(button[2] <= 186.0, "{button:?}: 150 for the name at 1920");
    let start = along(&room);
    let far = |room: &Watched| {
        let mut far = 0.0_f32;
        for _ in 0..140 {
            passes(100);
            far = far.max(start - along(room));
        }
        far
    };
    assert!(far(&room) > 50.0, "to its end");
    assert_eq!(along(&room), start, "and back");
    assert_eq!(far(&room), 0.0, "once");
    points(&room, middle(button));
    assert!(far(&room) > 50.0, "under the mouse");
    assert_eq!(along(&room), start);
    // With no animations it's still, and its hint has all of it.
    away(&room.window);
    crate::Scene::get(&room.window).set_still(true);
    points(&room, middle(button));
    assert_eq!(far(&room), 0.0);
    assert_eq!(
        crate::Hinting::get(&room.window).get_name(),
        format!("Back to {name}")
    );
    crate::Scene::get(&room.window).set_still(false);
    away(&room.window);
    everywhere(&room, "", "Sofá", 3);
    let start = along(&room);
    passes(4000);
    assert_eq!(along(&room), start);
}

#[test]
fn the_keyboard_reaches_every_piece_of_it() {
    let room = there_in("");
    everywhere(&room, "", "Sofá", 0);
    home(&room);
    let mut reached = 0;
    for _ in 0..60 {
        let text = SharedString::from(Key::Tab);
        let window = room.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        settle();
        if let Some([x, y]) = crate::e2e_stage::ring(&room.window) {
            let at = bar(&room.window);
            if x > at[0] && x < at[0] + at[2] && y > at[1] && y < foot(at) {
                reached += 1;
            }
        }
    }
    assert!(reached >= 8, "{reached}");
}

#[test]
fn a_line_that_would_reach_the_cog_goes_over_it() {
    let room = there_in("");
    everywhere(&room, "", "Sofá", 3);
    room.window.set_open("SOFA".into());
    room.show(&now(&ALL[..1].join(","), &PEOPLE));
    let watching = Watching::get(&room.window);
    crate::Chat::get(&room.window).set_of("SOFA".into());
    let says = |text: &str| {
        let card = crate::ToastCard {
            id: 1,
            text: text.into(),
            ..Default::default()
        };
        Toasts::get(&room.window).set_cards(ModelRc::new(VecModel::from(vec![card])));
        settle();
        toast_at(&room)
    };
    let longest = format!(
        "{}'s microphone is off for everyone",
        "Wilhelmina ".repeat(3).trim()
    );
    for wide in SIZES {
        let part = size(&room, wide);
        for open in [false, true] {
            crate::Chat::get(&room.window).set_open(open);
            watching.set_filled(false);
            rests();
            let cog = among(&room.window, "ViewSwitch", "Stream settings")[0];
            assert_eq!(cog < wide[0] * 0.75, open, "the chat takes its place: {cog}");
            let short = says("Saved");
            for text in [
                "Gil's microphone is off for everyone",
                &longest,
                &"Long ".repeat(60),
            ] {
                let at = says(text);
                let cog = among(&room.window, "ViewSwitch", "Stream settings");
                let what = format!("{at:?} and {cog:?}: {text} in {wide:?}, chat: {open}");
                let aside = at[0] + at[2] + 11.0 * part <= cog[0];
                assert!(aside || foot(at) + 11.0 * part <= cog[1], "{what}");
                assert!(at[0] >= 0.0 && at[0] + at[2] <= wide[0], "{what}");
            }
            assert_eq!(says("Saved"), short, "back down");
            watching.set_filled(true);
            rests();
            let at = says(&"Long ".repeat(60));
            let cog = among(&room.window, "Stage", "Stream settings");
            assert!(
                foot(at) + 11.0 * part <= cog[1],
                "{at:?} and {cog:?} in full screen"
            );
        }
    }
}

#[test]
fn a_line_glides_over_the_cog_and_never_jumps() {
    let room = there_in("");
    room.show(&now(&ALL[..1].join(","), &PEOPLE));
    size(&room, SIZES[0]);
    let cards = |text: &str| {
        let card = crate::ToastCard {
            id: 1,
            text: text.into(),
            ..Default::default()
        };
        Toasts::get(&room.window).set_cards(ModelRc::new(VecModel::from(vec![card])));
    };
    cards("Saved");
    rests();
    let low = toast_at(&room)[1];
    set_motion_preference(MotionPreference::NoPreference);
    cards(&"Long ".repeat(60));
    let mut last = low;
    for _ in 0..40 {
        mock_elapsed_time(Duration::from_millis(16));
        slint::platform::update_timers_and_animations();
        let at = toast_at(&room)[1];
        assert!(at <= last + 0.1 && last - at < 30.0, "{last} to {at}");
        last = at;
    }
    assert!(last < low - 20.0, "{low} to {last}");
}
