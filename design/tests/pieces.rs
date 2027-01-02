//! What each piece does with the mouse, the keyboard and a screen reader. Nothing is drawn.
use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery, MotionPreference};
use slint::{
    ComponentHandle, LogicalPosition, ModelRc, SharedString, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{Bench, Scene, Sleeping, Strike, Strikes, TypingLights, typing_lights};

/// The ones that can be used, in reading order: name, and what a screen reader is told it is.
const PIECES: [(&str, AccessibleRole); 13] = [
    ("Save", AccessibleRole::Button),
    ("Mic", AccessibleRole::Button),
    ("Close", AccessibleRole::Button),
    ("Remove", AccessibleRole::Button),
    ("Word", AccessibleRole::TextInput),
    ("Seats", AccessibleRole::Spinbox),
    ("Speaker", AccessibleRole::Combobox),
    ("Tray", AccessibleRole::Button),
    ("Slow mode", AccessibleRole::TabList),
    ("Password", AccessibleRole::Checkbox),
    ("Agree", AccessibleRole::Checkbox),
    ("Remove party", AccessibleRole::Button),
    ("Add launch", AccessibleRole::Button),
];

struct Open {
    window: Bench,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        // What moves gets there at once: only the tests about moving need to see it on its way.
        i_slint_backend_testing::set_motion_preference(MotionPreference::Reduced);
        let window = Bench::new().unwrap();
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = did.clone();
        window.on_did(move |what| log.borrow_mut().push(what.into()));
        window.show().unwrap();
        window
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        Self { window, did }
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        // What watches a value hears about it a moment later.
        (0..4).for_each(|_| i_slint_backend_testing::mock_elapsed_time(Duration::ZERO));
    }

    fn piece(&self, name: &str) -> ElementHandle {
        // One only: the words inside a piece are silent. An open list has its dropdown's name.
        let mut found: Vec<_> = ElementHandle::find_by_accessible_label(&self.window, name)
            .filter(|piece| piece.accessible_role() != Some(AccessibleRole::List))
            .collect();
        assert_eq!(found.len(), 1, "pieces named {name}");
        found.remove(0)
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn write(&self, text: &str) {
        text.chars().for_each(|letter| self.key(letter));
    }

    fn middle(&self, name: &str) -> LogicalPosition {
        let piece = self.piece(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        assert!(size.width > 0.0 && size.height > 0.0, "{name} has no size");
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    fn point(&self, position: LogicalPosition) {
        self.send(WindowEvent::PointerMoved { position });
    }

    fn click_at(&self, position: LogicalPosition) {
        let button = PointerEventButton::Left;
        self.point(position);
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn click(&self, name: &str) {
        self.click_at(self.middle(name));
    }

    /// Where a row of the open Speaker list is.
    fn row(&self, name: &str) -> LogicalPosition {
        self.middle(name)
    }

    fn click_row(&self, name: &str) {
        self.click_at(self.row(name));
    }

    /// Held down until Windows repeats it, and let go.
    fn hold(&self, key: Key) {
        let text: SharedString = key.into();
        let send = |event| self.send(event);
        send(WindowEvent::KeyPressed { text: text.clone() });
        (0..3).for_each(|_| send(WindowEvent::KeyPressRepeated { text: text.clone() }));
        send(WindowEvent::KeyReleased { text });
    }

    /// The keyboard goes to it, from the top, as a person would.
    fn tab_to(&self, name: &str) {
        let turn = PIECES.iter().position(|(piece, _)| *piece == name).unwrap();
        (0..=turn).for_each(|_| self.key(Key::Tab));
    }

    /// Where the keyboard's outline is, as the middle of each one shown.
    fn outlines(&self) -> Vec<LogicalPosition> {
        let rings = ElementQuery::from_root(&self.window)
            .match_inherits("Ring")
            .find_all();
        rings
            .iter()
            .map(|ring| {
                let (at, size) = (ring.absolute_position(), ring.size());
                LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
            })
            .collect()
    }

    fn outlined(&self, name: &str) -> bool {
        let at = self.middle(name);
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        matches!(self.outlines()[..], [ring] if near(ring.x, at.x) && near(ring.y, at.y))
    }

    /// What happened since the last time it was asked.
    fn did(&self) -> Vec<String> {
        self.did.take()
    }
}

#[test]
fn a_screen_reader_is_told_what_each_one_is() {
    let open = Open::new();
    for (name, role) in PIECES {
        let piece = open.piece(name);
        assert_eq!(piece.accessible_role(), Some(role), "{name}");
        assert_eq!(piece.accessible_enabled(), Some(true), "{name}");
    }
    let state = |name: &str| {
        let piece = open.piece(name);
        (
            piece.accessible_value().map(String::from),
            piece.accessible_checked(),
        )
    };
    assert_eq!(state("Mic").1, Some(true));
    assert_eq!(state("Tray").1, Some(false));
    assert_eq!(state("Seats").0.as_deref(), Some("20"));
    assert_eq!(state("Speaker").0.as_deref(), Some("Headset"));
    assert_eq!(open.piece("Speaker").accessible_expanded(), Some(false));
    assert_eq!(open.piece("Off").accessible_item_selected(), Some(true));
    assert_eq!(open.piece("30 s").accessible_item_selected(), Some(false));
    assert_eq!(open.piece("30 s").accessible_description().as_deref(), Some("4"));
}

#[test]
fn a_screen_reader_can_use_them() {
    let open = Open::new();
    for name in [
        "Save",
        "Tray",
        "Password",
        "Agree",
        "Remove party",
        "Add launch",
        "5 s",
    ] {
        open.piece(name).invoke_accessible_default_action();
    }
    open.piece("Seats").invoke_accessible_increment_action();
    open.piece("Word").set_accessible_value("hello");
    assert_eq!(open.piece("Word").accessible_value().as_deref(), Some("hello"));
    open.piece("Seats").set_accessible_value("5");
    assert_eq!(open.piece("Seats").accessible_value().as_deref(), Some("5"));
    open.piece("Speaker").invoke_accessible_expand_action();
    assert_eq!(open.piece("Speaker").accessible_expanded(), Some(true));
    let expected = [
        "Save",
        "Tray: on",
        "Password: on",
        "Agree: on",
        "removed party",
        "added launch",
        "Slow mode: 1",
        "Seats: 21",
        "Seats: 5",
    ];
    assert_eq!(open.did(), expected);
}

#[test]
fn tab_reaches_each_one_in_reading_order_and_never_one_that_is_off() {
    let open = Open::new();
    for (name, _) in PIECES {
        open.key(Key::Tab);
        assert!(open.outlined(name), "{name}: {:?}", open.outlines());
    }
    // The next ones are all off, so it starts again.
    open.key(Key::Tab);
    assert!(open.outlined("Save"));
    open.key(Key::Backtab);
    assert!(open.outlined("Add launch"));
}

#[test]
fn the_outline_is_only_for_the_keyboard() {
    let open = Open::new();
    open.click("Save");
    assert_eq!(open.outlines().len(), 0);
    open.key(Key::Tab);
    assert!(open.outlined("Mic"));
    open.click("Remove");
    assert_eq!(open.outlines().len(), 0);
    // A click on a part of a bigger piece is a click too.
    (0..3).for_each(|_| open.key(Key::Tab));
    assert!(open.outlined("Speaker"));
    open.click("30 s");
    assert_eq!(open.outlines().len(), 0);
}

#[test]
fn the_mouse_never_brings_an_outline() {
    let open = Open::new();
    for name in [
        "Save", "Mic", "Tray", "Speaker", "Password", "Agree", "Word", "Seats",
    ] {
        open.click(name);
        assert_eq!(open.outlines().len(), 0, "{name}");
        open.key(Key::Escape);
    }
    // Writing in a field that was clicked isn't moving with the keyboard.
    open.click("Word");
    open.write("hello");
    assert_eq!(open.outlines().len(), 0);
}

#[test]
fn a_field_reached_with_the_keyboard_is_outlined_until_the_mouse_is_used() {
    let open = Open::new();
    open.tab_to("Word");
    assert!(open.outlined("Word"));
    open.write("hello");
    assert!(open.outlined("Word"));
    let position = open.middle("Save");
    open.send(WindowEvent::PointerMoved { position });
    assert_eq!(open.outlines().len(), 0);
    // The mouse is still there, but the person is back to the keyboard.
    open.key(Key::Tab);
    assert_eq!(open.outlines().len(), 1);
}

#[test]
fn a_press_at_the_very_edge_counts_while_the_button_gives() {
    let open = Open::new();
    i_slint_backend_testing::set_motion_preference(MotionPreference::NoPreference);
    let save = open.piece("Save");
    let (at, size) = (save.absolute_position(), save.size());
    let position = LogicalPosition::new(at.x + 0.5, at.y + size.height / 2.0);
    let button = PointerEventButton::Left;
    open.send(WindowEvent::PointerMoved { position });
    open.send(WindowEvent::PointerPressed { position, button });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
    open.send(WindowEvent::PointerReleased { position, button });
    assert_eq!(open.did(), ["Save"]);
}

#[test]
fn a_toggle_slides_in_one_smooth_movement() {
    let open = Open::new();
    i_slint_backend_testing::set_motion_preference(MotionPreference::NoPreference);
    let knob = || {
        let mut knobs = ElementHandle::find_by_element_id(&open.window, "ToggleShape::knob");
        // There's one more toggle, which is off.
        let row = open.piece("Tray").absolute_position().y;
        let here = |knob: &ElementHandle| (0.0..20.0).contains(&(knob.absolute_position().y - row));
        knobs.find(here).unwrap().absolute_position().x
    };
    let position = open.middle("Tray");
    let button = PointerEventButton::Left;
    let mut way = vec![knob()];
    open.send(WindowEvent::PointerMoved { position });
    for step in 0..50 {
        if step == 5 {
            open.send(WindowEvent::PointerPressed { position, button });
        } else if step == 13 {
            open.send(WindowEvent::PointerReleased { position, button });
        }
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(10));
        way.push(knob());
    }
    let whole = way.last().unwrap() - way[0];
    assert!(whole > 10.0, "{way:?}");
    // It never goes back, and never jumps.
    assert!(
        way.windows(2)
            .all(|two| (0.0..whole / 6.0).contains(&(two[1] - two[0]))),
        "{way:?}"
    );
}

#[test]
fn a_row_clicked_after_the_arrows_leaves_no_outline() {
    let open = Open::new();
    open.click("Speaker");
    open.key(Key::DownArrow);
    open.click_row("Desk");
    assert_eq!(open.did(), ["Speaker: 2"]);
    assert_eq!(open.outlines().len(), 0);
}

#[test]
fn a_click_uses_each_one() {
    let open = Open::new();
    for (name, did) in [
        ("Save", "Save"),
        ("Mic", "Mic"),
        ("Close", "Close"),
        ("Remove", "Remove"),
        ("Tray", "Tray: on"),
        ("Tray", "Tray: off"),
        ("30 s", "Slow mode: 2"),
        ("Password", "Password: on"),
        ("Agree", "Agree: on"),
        ("Remove party", "removed party"),
        ("Add launch", "added launch"),
    ] {
        open.click(name);
        assert_eq!(open.did(), [did], "{name}");
    }
}

#[test]
fn space_and_enter_use_each_one() {
    for key in [Key::Space, Key::Return] {
        for (name, did) in [
            ("Save", "Save"),
            ("Mic", "Mic"),
            ("Close", "Close"),
            ("Remove", "Remove"),
            ("Tray", "Tray: on"),
            ("Password", "Password: on"),
            ("Agree", "Agree: on"),
            ("Remove party", "removed party"),
            ("Add launch", "added launch"),
        ] {
            // A window for each, on a thread of its own, as Slint allows one per thread.
            let used = std::thread::spawn(move || {
                let open = Open::new();
                open.tab_to(name);
                open.key(key);
                open.did()
            });
            assert_eq!(used.join().unwrap(), [did], "{name}");
        }
    }
}

#[test]
fn a_key_held_down_counts_once() {
    let open = Open::new();
    open.tab_to("Tray");
    open.hold(Key::Space);
    assert_eq!(open.did(), ["Tray: on"]);
}

#[test]
fn a_key_held_down_opens_a_list_and_leaves_it_open() {
    let open = Open::new();
    open.tab_to("Speaker");
    open.hold(Key::Space);
    assert_eq!(open.piece("Speaker").accessible_expanded(), Some(true));
    assert_eq!(open.did(), [""; 0]);
}

#[test]
fn one_that_is_off_does_nothing() {
    let open = Open::new();
    for name in [
        "Save, off",
        "Mic, off",
        "Close, off",
        "Remove, off",
        "Word, off",
        "Seats, off",
        "Speaker, off",
        "Tray, off",
        "Slow mode, off",
        "Password, off",
        "Agree, off",
        "Remove party, off",
        "Add launch, off",
    ] {
        let piece = open.piece(name);
        assert_eq!(piece.accessible_enabled(), Some(false), "{name}");
        open.click(name);
        open.key(Key::Space);
        open.key(Key::DownArrow);
        open.write("7");
        piece.invoke_accessible_default_action();
        piece.invoke_accessible_increment_action();
        piece.invoke_accessible_expand_action();
        piece.set_accessible_value("7");
        assert_eq!(open.did(), [""; 0], "{name}");
    }
    let value = |name: &str| open.piece(name).accessible_value().map(String::from);
    assert_eq!(value("Word, off").as_deref(), Some(""));
    assert_eq!(value("Seats, off").as_deref(), Some("20"));
    assert_eq!(open.piece("Speaker, off").accessible_expanded(), Some(false));
}

#[test]
fn one_that_goes_off_while_in_use_stops_reacting() {
    for name in ["Save", "Word", "Seats", "Speaker", "Tray", "Slow mode"] {
        let did = std::thread::spawn(move || {
            let open = Open::new();
            open.tab_to(name);
            open.window.set_all_off(true);
            for key in [
                Key::DownArrow,
                Key::RightArrow,
                Key::End,
                Key::F4,
                Key::Space,
                Key::Return,
            ] {
                open.key(key);
            }
            assert_eq!(open.piece("Speaker").accessible_expanded(), Some(false));
            open.did()
        });
        assert_eq!(did.join().unwrap(), [""; 0], "{name}");
    }
}

#[test]
fn a_list_closes_when_its_dropdown_goes_off() {
    let open = Open::new();
    open.click("Speaker");
    open.window.set_all_off(true);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
    assert_eq!(open.piece("Speaker").accessible_expanded(), Some(false));
    let rows = ElementHandle::find_by_accessible_label(&open.window, "Desk").count();
    assert_eq!(rows, 0, "the list is still there");
}

#[test]
fn a_list_is_still_open_after_going_to_another_window_and_back() {
    let open = Open::new();
    open.click("Speaker");
    for active in [false, true] {
        open.window
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(active));
        assert_eq!(open.piece("Speaker").accessible_expanded(), Some(true));
    }
    open.key(Key::End);
    open.key(Key::Return);
    assert_eq!(open.did(), ["Speaker: 11"]);
    assert_eq!(open.piece("Speaker").accessible_expanded(), Some(false));
}

#[test]
fn a_choice_that_no_longer_exists_doesnt_hold_the_arrows() {
    let open = Open::new();
    open.tab_to("Speaker");
    open.key(Key::End);
    let left = [SharedString::from("Headset"), SharedString::from("Screen")];
    open.window
        .set_speakers(ModelRc::new(VecModel::from_slice(&left)));
    open.key(Key::UpArrow);
    assert_eq!(open.did(), ["Speaker: 11", "Speaker: 1"]);
}

#[test]
fn the_arrows_choose_and_stop_at_the_ends() {
    let open = Open::new();
    open.tab_to("Slow mode");
    open.key(Key::LeftArrow);
    assert_eq!(open.did(), [""; 0]);
    open.key(Key::RightArrow);
    open.key(Key::RightArrow);
    open.key(Key::RightArrow);
    open.key(Key::Home);
    open.key(Key::End);
    assert_eq!(
        open.did(),
        ["Slow mode: 1", "Slow mode: 2", "Slow mode: 0", "Slow mode: 2"]
    );
}

#[test]
fn a_field_takes_what_is_written() {
    let open = Open::new();
    open.click("Word");
    assert_eq!(open.outlines().len(), 0, "a click never outlines");
    open.write("ação");
    open.key(Key::Return);
    assert_eq!(open.did(), ["Word: ação"]);
    assert_eq!(open.piece("Word").accessible_value().as_deref(), Some("ação"));
}

#[test]
fn a_number_stays_between_its_ends() {
    let open = Open::new();
    let shown = || open.piece("Seats").accessible_value().map(String::from).unwrap();
    open.tab_to("Seats");
    open.key(Key::UpArrow);
    open.key(Key::UpArrow);
    assert_eq!(
        (open.did(), shown()),
        (vec!["Seats: 21".to_owned()], "21".to_owned())
    );
    // More than the most, then nothing at all, which gives back the last one.
    open.write("99");
    open.key(Key::Return);
    assert_eq!((open.did(), shown()), (vec![], "21".to_owned()));
    (0..4).for_each(|_| open.key(Key::Backspace));
    open.key(Key::Tab);
    assert_eq!((open.did(), shown()), (vec![], "21".to_owned()));
    // It's back in the box too: the next digit goes after it.
    open.key(Key::Backtab);
    open.key(Key::End);
    open.key(Key::Backspace);
    open.key(Key::Return);
    assert_eq!(
        (open.did(), shown()),
        (vec!["Seats: 2".to_owned()], "2".to_owned())
    );
}

#[test]
fn a_dropdown_opens_its_list_and_gives_the_keyboard_back() {
    let open = Open::new();
    let expanded = || open.piece("Speaker").accessible_expanded();
    open.tab_to("Speaker");
    open.key(Key::Return);
    assert_eq!(expanded(), Some(true));
    assert_eq!(
        open.piece("Desk").accessible_role(),
        Some(AccessibleRole::ListItem)
    );
    // Looking at another one and leaving changes nothing.
    open.key(Key::DownArrow);
    open.key(Key::Escape);
    assert_eq!((expanded(), open.did()), (Some(false), vec![]));

    open.key(Key::Space);
    open.key(Key::DownArrow);
    open.key(Key::DownArrow);
    open.key(Key::Return);
    assert_eq!(
        (expanded(), open.did()),
        (Some(false), vec!["Speaker: 2".to_owned()])
    );
    // Closed, the arrows change it, and Tab goes on from it.
    open.key(Key::UpArrow);
    assert_eq!(open.did(), ["Speaker: 1"]);
    open.key(Key::Tab);
    assert!(open.outlined("Tray"));
}

#[test]
fn a_dropdown_is_chosen_with_the_mouse() {
    let open = Open::new();
    open.click("Speaker");
    open.click_row("Desk");
    assert_eq!(open.did(), ["Speaker: 2"]);
    assert_eq!(open.piece("Speaker").accessible_expanded(), Some(false));
}

#[test]
fn a_long_list_follows_the_keyboard_and_stays_still_under_the_mouse() {
    let open = Open::new();
    let inside = |name: &str| {
        let list = ElementHandle::find_by_accessible_label(&open.window, "Speaker")
            .find(|piece| piece.accessible_role() == Some(AccessibleRole::List))
            .unwrap();
        let top = list.absolute_position().y;
        // One that's scrolled out of sight isn't found.
        ElementHandle::find_by_accessible_label(&open.window, name)
            .next()
            .is_some_and(|row| {
                let y = row.absolute_position().y;
                y >= top && y + row.size().height <= top + list.size().height
            })
    };
    open.tab_to("Speaker");
    open.key(Key::Return);
    assert!(inside("Headset") && !inside("Last"));
    open.key(Key::End);
    assert!(inside("Last") && !inside("Headset"));
    // Up inside what's in sight moves nothing; at the top it scrolls by one.
    open.key(Key::UpArrow);
    assert!(inside("Last"));

    let before = open.piece("6").absolute_position().y;
    open.point(open.row("6"));
    assert_eq!(open.piece("6").absolute_position().y, before);
    open.key(Key::Home);
    assert!(inside("Headset"));
}

#[test]
fn typing_moves_only_when_windows_shows_animations() {
    for (preference, moves) in [
        (MotionPreference::NoPreference, true),
        (MotionPreference::Reduced, false),
    ] {
        let moved = std::thread::spawn(move || {
            let open = Open::new();
            i_slint_backend_testing::set_motion_preference(preference);
            // The preference counts for a window opened after it's known.
            let window = Bench::new().unwrap();
            typing_lights!(&window, Strikes::new(1));
            window.global::<Scene>().set_still(!moves);
            window.show().unwrap();
            let light = || -> Vec<f32> {
                let strips = ElementQuery::from_root(&window)
                    .match_inherits("Strip")
                    .match_descendants();
                strips
                    .match_inherits("Rectangle")
                    .find_all()
                    .iter()
                    .map(ElementHandle::computed_opacity)
                    .collect()
            };
            let first = light();
            assert!(first.len() >= 6);
            let changed = (0..40).any(|_| {
                i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
                light() != first
            });
            drop(open);
            changed
        });
        assert_eq!(moved.join().unwrap(), moves, "{preference:?}");
    }
}

#[test]
fn the_sleeping_logo_breathes_calmly_and_only_when_windows_shows_animations() {
    i_slint_backend_testing::init_no_event_loop();
    for (preference, moves) in [
        (MotionPreference::NoPreference, true),
        (MotionPreference::Reduced, false),
    ] {
        i_slint_backend_testing::set_motion_preference(preference);
        let window = Sleeping::new().unwrap();
        window.show().unwrap();
        let eye = || {
            let mut eyes = ElementHandle::find_by_element_id(&window, "Sleeper::eye");
            eyes.next().unwrap().absolute_position().y
        };
        let zeds = || -> Vec<(f32, f32)> {
            let all = ElementQuery::from_root(&window).match_inherits("Zed").find_all();
            let one = |zed: &ElementHandle| {
                let (at, size) = (zed.absolute_position(), zed.size());
                (at.x + size.width / 2.0, at.y + size.height / 2.0)
            };
            all.iter().map(one).collect()
        };
        let (mut eyes, mut seen) = (vec![eye()], vec![zeds()]);
        // One breath: it ends with each z where the next one was.
        for _ in 0..90 {
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
            eyes.push(eye());
            seen.push(zeds());
        }
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1;
        let (first, last) = (&seen[0], &seen[90]);
        assert_eq!(first.len(), 4);
        // The zigzag: right, then left, each one higher.
        assert!(first[1].0 < first[2].0 && first[3].0 < first[2].0);
        assert!(first[1].1 > first[2].1 && first[2].1 > first[3].1);
        for place in 0..3 {
            let to = if moves { place + 1 } else { place };
            assert!(near(last[place], first[to]), "{place}: {first:?} {last:?}");
        }
        let smooth = seen.windows(2).all(|two| {
            (0..3).all(|z| {
                (two[0][z].0 - two[1][z].0).abs() < 1.0 && (0.0..1.0).contains(&(two[0][z].1 - two[1][z].1))
            })
        });
        assert!(smooth, "{seen:?}");
        // They never touch on the way: each is about 9 wide and as tall, with its line.
        let apart = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() > 9.0 || (a.1 - b.1).abs() > 9.0;
        assert!(
            seen.iter().all(|z| apart(z[1], z[2]) && apart(z[2], z[3])),
            "{seen:?}"
        );
        // The eye goes up and back, a little, and the way in is quicker than the way out.
        let highest = eyes.iter().copied().fold(f32::MAX, f32::min);
        assert_eq!((2.0..4.0).contains(&(eyes[0] - highest)), moves);
        assert!((eyes[90] - eyes[0]).abs() < 0.1);
        let ups = eyes.windows(2).filter(|two| two[1] < two[0]).count();
        let downs = eyes.windows(2).filter(|two| two[1] > two[0]).count();
        assert_eq!(ups * 3 < downs * 2, moves, "{ups} {downs}");
    }
}

#[test]
fn the_brighter_live_sign_is_the_same_drawing() {
    let shape = |sign: &str| -> Vec<String> {
        let drawn = sign.split('"').skip(1).step_by(2);
        drawn
            .filter(|value| value.starts_with('M'))
            .map(str::to_owned)
            .collect()
    };
    let (sign, lit) = (
        include_str!("../ui/live-sign.svg"),
        include_str!("../ui/live-sign-lit.svg"),
    );
    assert_eq!(shape(sign).len(), 2, "its frame and its letters");
    assert_eq!(shape(sign), shape(lit));
    let size = |sign: &str| {
        sign.split("viewBox=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(size(sign), size(lit));
}
