//! What the pieces do that the other tests don't try: rapid presses, long and empty words, and what changes while it's in use.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference};
use i_slint_core::window::WindowInner;
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, ModelRc, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{Kit, codes_of_kit};

struct Open {
    window: Kit,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new() -> Self {
        Self::moving(MotionPreference::Reduced)
    }

    fn moving(preference: MotionPreference) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(preference);
        let window = Kit::new().unwrap();
        codes_of_kit(&window);
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = did.clone();
        window.on_did(move |what| log.borrow_mut().push(what.into()));
        window.show().unwrap();
        let open = Self { window, did };
        open.send(WindowEvent::WindowActiveChanged(true));
        let size = LogicalSize::new(1280.0, 720.0);
        open.window.window().set_size(size);
        open.send(WindowEvent::Resized { size });
        open
    }

    fn settle(&self) {
        (0..6).for_each(|_| mock_elapsed_time(Duration::ZERO));
    }

    fn wait(&self, millis: u64) {
        mock_elapsed_time(Duration::from_millis(millis));
        self.settle();
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        self.settle();
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn piece(&self, name: &str) -> ElementHandle {
        ElementHandle::find_by_accessible_label(&self.window, name)
            .next()
            .unwrap_or_else(|| panic!("nothing is named {name}"))
    }

    fn there(&self, name: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, name)
            .next()
            .is_some()
    }

    /// A place in a piece: 0, 0 is its top left, and 1, 1 its bottom right.
    fn at(&self, name: &str, along: f32, down: f32) -> LogicalPosition {
        let piece = self.piece(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        LogicalPosition::new(at.x + size.width * along, at.y + size.height * down)
    }

    fn click_with(&self, button: PointerEventButton, position: LogicalPosition) {
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn click(&self, name: &str) {
        self.click_with(PointerEventButton::Left, self.at(name, 0.5, 0.5));
    }

    fn popups(&self) -> usize {
        WindowInner::from_pub(self.window.window()).active_popups().len()
    }

    fn did(&self) -> Vec<String> {
        self.did.take()
    }
}

#[test]
fn only_the_mouses_main_button_moves_a_slider() {
    let open = Open::new();
    open.click_with(PointerEventButton::Right, open.at("Volume", 0.1, 0.5));
    assert_eq!((open.window.get_level(), open.did()), (0.5, vec![]));
}

#[test]
fn a_slider_goes_where_it_is_pressed_and_follows_the_mouse_past_its_end() {
    let open = Open::new();
    let button = PointerEventButton::Left;
    let position = open.at("Volume", 0.25, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    open.send(WindowEvent::PointerPressed { position, button });
    assert!((open.window.get_level() - 0.25).abs() < 0.03);
    let position = open.at("Volume", 3.0, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    assert_eq!(open.window.get_level(), 1.0);
    open.send(WindowEvent::PointerReleased { position, button });
    let position = open.at("Volume", 0.5, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    assert_eq!(open.window.get_level(), 1.0, "let go, it stays");
}

#[test]
fn shift_moves_a_slider_ten_times_as_far() {
    let open = Open::new();
    open.click("Volume");
    open.key(Key::Home);
    open.key(Key::RightArrow);
    let step = open.window.get_level();
    assert!(step > 0.0);
    open.key(Key::Home);
    let shift = || Key::Shift.into();
    open.send(WindowEvent::KeyPressed { text: shift() });
    open.key(Key::RightArrow);
    open.send(WindowEvent::KeyReleased { text: shift() });
    assert!((open.window.get_level() - 10.0 * step).abs() < 0.001);
}

#[test]
fn a_slider_that_is_off_keeps_its_value() {
    let open = Open::new();
    open.window.set_off(true);
    open.settle();
    open.click_with(PointerEventButton::Left, open.at("Volume", 0.9, 0.5));
    open.piece("Volume").invoke_accessible_increment_action();
    assert_eq!(open.window.get_level(), 0.5);
}

#[test]
fn a_copy_button_keeps_its_width_when_it_says_copied() {
    let open = Open::new();
    let (before, link) = (
        open.piece("Copy link").size().width,
        open.piece("Link").size().width,
    );
    open.click("Copy link");
    let after = open.piece("Copied").size().width;
    assert_eq!((after, open.piece("Link").size().width), (before, link));
}

#[test]
fn a_copy_button_pressed_again_and_again_still_goes_back_to_its_words() {
    let open = Open::new();
    open.click("Copy link");
    (0..5).for_each(|_| open.click("Copied"));
    assert!(open.there("Copied"));
    (0..5).for_each(|_| open.wait(1000));
    assert!(open.there("Copy link") && !open.there("Copied"));
}

#[test]
fn a_problem_that_is_always_there_opens_its_place_little_by_little() {
    let open = Open::moving(MotionPreference::NoPreference);
    let first = open.window.get_under_kept();
    open.window.set_why("Not taken.".into());
    open.settle();
    open.wait(40);
    let on_the_way = open.window.get_under_kept();
    open.wait(2000);
    let last = open.window.get_under_kept();
    assert!(
        first < on_the_way && on_the_way < last,
        "{first} {on_the_way} {last}"
    );
}

#[test]
fn a_problem_made_only_when_there_is_one_also_opens_little_by_little() {
    let open = Open::moving(MotionPreference::NoPreference);
    let first = open.window.get_under_made();
    open.window.set_why("Not taken.".into());
    open.settle();
    open.wait(40);
    let on_the_way = open.window.get_under_made();
    open.wait(2000);
    let last = open.window.get_under_made();
    assert!(
        first < on_the_way && on_the_way < last,
        "{first} {on_the_way} {last}"
    );
}

#[test]
fn what_opens_under_a_tab_turned_on_and_off_fast_ends_closed() {
    let open = Open::moving(MotionPreference::NoPreference);
    let first = open.window.get_under_ready();
    for on in [true, false, true, false] {
        open.window.set_why(if on { "Yes".into() } else { "".into() });
        open.settle();
        open.wait(30);
    }
    open.wait(2000);
    assert_eq!(open.window.get_under_ready(), first);
}

#[test]
fn every_piece_goes_off_little_by_little() {
    let open = Open::moving(MotionPreference::NoPreference);
    let seen = || {
        [
            open.window.get_button_seen(),
            open.window.get_toggle_seen(),
            open.window.get_tag_seen(),
        ]
    };
    assert_eq!(seen(), [1.0; 3]);
    open.window.set_off(true);
    open.settle();
    open.wait(40);
    let seen = seen();
    assert!(seen.iter().all(|seen| (0.41..0.99).contains(seen)), "{seen:?}");
}

#[test]
fn tabs_answer_the_mouse_and_the_arrows_and_stop_at_the_ends() {
    let open = Open::new();
    open.click("Members");
    open.click("Members");
    assert_eq!(open.did(), ["part 1"], "the one that is on asks for nothing");
    open.key(Key::RightArrow);
    open.key(Key::RightArrow);
    open.key(Key::LeftArrow);
    assert_eq!(open.did(), ["part 2", "part 1"]);
    open.key(Key::Home);
    open.key(Key::Home);
    open.key(Key::End);
    assert_eq!(open.did(), ["part 0", "part 2"]);
    open.window.set_off(true);
    open.settle();
    open.click("General");
    assert!(open.did().is_empty());
}

#[test]
fn the_name_of_a_page_opens_its_menu_and_escape_gives_the_keyboard_back() {
    let open = Open::new();
    open.click("Sofá, room menu");
    assert_eq!((open.popups(), open.there("Remove from my rooms")), (1, true));
    open.key(Key::Escape);
    assert_eq!(open.popups(), 0);
    open.key(Key::Return);
    open.key(Key::DownArrow);
    open.key(Key::Return);
    assert_eq!((open.did(), open.popups()), (vec!["leave".to_owned()], 0));
}

#[test]
fn a_role_opens_its_menu_only_when_there_is_something_to_choose() {
    let open = Open::new();
    let role = "Rafa's role: Member";
    open.click(role);
    open.click("Moderator");
    assert_eq!((open.did(), open.popups()), (vec!["moderator".to_owned()], 0));
    open.window.set_roles(ModelRc::default());
    open.settle();
    assert_eq!(open.piece(role).accessible_enabled(), Some(false));
    open.click(role);
    assert_eq!(open.popups(), 0);
}

#[test]
fn a_role_that_goes_off_while_its_menu_is_open_changes_nothing() {
    let open = Open::new();
    open.click("Rafa's role: Member");
    assert_eq!(open.popups(), 1);
    open.window.set_off(true);
    open.settle();
    if open.popups() > 0 {
        open.click("Moderator");
    }
    assert_eq!(open.did(), Vec::<String>::new());
}

#[test]
fn a_dialog_asked_for_many_times_is_one_and_answers_once() {
    let open = Open::new();
    (0..4).for_each(|_| open.window.invoke_ask());
    open.settle();
    let button = PointerEventButton::Left;
    let position = open.at("Delete room", 0.5, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    for _ in 0..3 {
        open.send(WindowEvent::PointerPressed { position, button });
        open.send(WindowEvent::PointerReleased { position, button });
    }
    open.wait(1000);
    assert_eq!(
        (open.did(), open.there("Delete room")),
        (vec!["deleted".to_owned()], false)
    );
}

#[test]
fn a_question_too_long_for_one_line_goes_on_to_another() {
    let open = Open::new();
    let tall = |asks: &str| {
        open.window.set_asks(asks.into());
        open.window.invoke_ask();
        open.settle();
        let tall = open.piece(asks).size().height;
        open.key(Key::Escape);
        tall
    };
    let one = tall("Delete Sofá?");
    let two = tall("Transfer Noite de Jogos to Mariana Albuquerque?");
    assert!(two > one + 10.0, "{one} {two}");
}

#[test]
fn a_very_long_question_is_heard_whole_and_leaves_the_dialog_in_the_window() {
    let open = Open::new();
    let asks = format!(
        "Remove {} from {}?",
        "Maximiliana Ünal 🎧 ".repeat(2),
        "Sofá da Família ".repeat(2)
    );
    open.window.set_asks(asks.as_str().into());
    open.window.invoke_ask();
    open.settle();
    let panel = open.piece(&asks);
    let (at, size) = (panel.absolute_position(), panel.size());
    assert!(at.x >= 0.0 && at.y >= 0.0 && at.x + size.width <= 1280.0 && at.y + size.height <= 720.0);
}

/// Whether the name of an icon button shows, and where: left, top, right and bottom.
fn hint(open: &Open) -> Option<[f32; 4]> {
    let view = ElementHandle::find_by_element_type_name(&open.window, "HintView").next()?;
    let (at, size) = (view.absolute_position(), view.size());
    (view.computed_opacity() > 0.0).then_some([at.x, at.y, at.x + size.width, at.y + size.height])
}

#[test]
fn an_icon_buttons_name_shows_after_a_short_rest_of_the_mouse() {
    let open = Open::new();
    let position = open.at("Chat tools", 0.5, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    open.wait(300);
    assert!(hint(&open).is_none(), "too soon");
    open.wait(300);
    let [left, top, right, bottom] = hint(&open).expect("it rested on it");
    let button = open.at("Chat tools", 0.5, 0.0);
    assert!(left >= 0.0 && top >= 0.0 && right <= 1280.0, "{left} {right}");
    assert!(bottom <= button.y || top > button.y, "it's over its button");
    // It stays for as long as the mouse does.
    (0..12).for_each(|_| open.wait(250));
    assert!(hint(&open).is_some());
    open.send(WindowEvent::PointerMoved {
        position: LogicalPosition::new(1.0, 700.0),
    });
    open.wait(10);
    assert!(hint(&open).is_none(), "the mouse left");
}

#[test]
fn a_press_puts_an_icon_buttons_name_away_until_the_mouse_is_back() {
    let open = Open::new();
    let position = open.at("Chat tools", 0.5, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    open.wait(600);
    assert!(hint(&open).is_some());
    open.click("Chat tools");
    open.wait(2000);
    assert!(hint(&open).is_none());
}

#[test]
fn a_dialogs_icon_button_shows_its_name_over_the_dialog() {
    let open = Open::new();
    open.window.invoke_ask();
    open.settle();
    let position = open.at("Close", 0.5, 0.5);
    open.send(WindowEvent::PointerMoved { position });
    open.wait(600);
    assert!(hint(&open).is_some());
    // The dialog goes with the mouse still on it, and can't say so.
    open.key(Key::Escape);
    (0..8).for_each(|_| open.wait(250));
    assert!(hint(&open).is_none());
}

/// With the mouse at rest on it, what shows.
fn rests(open: &Open, name: &str) -> String {
    open.send(WindowEvent::PointerMoved {
        position: LogicalPosition::new(1.0, 700.0),
    });
    open.send(WindowEvent::PointerMoved {
        position: open.at(name, 0.5, 0.5),
    });
    open.wait(600);
    open.window.get_hinted().into()
}

#[test]
fn what_is_off_still_says_why_and_does_nothing() {
    let open = Open::new();
    for (name, on, off) in [
        ("Save", "", "Waiting for the room"),
        ("Steam", "", "Already added"),
    ] {
        open.window.set_off(false);
        assert_eq!(rests(&open, name), on, "{name}");
        assert_eq!(open.piece(name).accessible_description().unwrap_or_default(), "");
        open.window.set_off(true);
        assert_eq!(rests(&open, name), off, "{name}");
        assert_eq!(open.piece(name).accessible_description().unwrap(), off);
        open.did.take();
        open.click(name);
        assert!(open.did.borrow().is_empty(), "{name} did something");
    }
}

#[test]
fn a_name_is_about_20_characters_and_whole_in_a_hint_only_when_its_cut() {
    let open = Open::new();
    assert_eq!(rests(&open, "Name"), "");
    let long = "Maximiliana Aparecida dos Santos Albuquerque";
    open.window.set_person(long.into());
    open.settle();
    // On the words, and not on the empty rest of its place.
    let words = LogicalPosition::new(60.0, 450.0);
    open.send(WindowEvent::PointerMoved { position: words });
    open.wait(600);
    assert_eq!(open.window.get_hinted(), long);
    let past = LogicalPosition::new(400.0, 450.0);
    open.send(WindowEvent::PointerMoved { position: past });
    open.wait(600);
    assert_eq!(open.window.get_hinted(), "");
    open.window.set_person("Rafael Souza".into());
    open.settle();
    assert_eq!(rests(&open, "Name"), "");
    assert_eq!(rests(&open, "Name with less room"), "Rafael Souza");
}

#[test]
fn a_choice_says_what_each_of_its_words_is_for() {
    let open = Open::new();
    for (word, about) in [("Smooth", "For motion"), ("Sharp", "For text")] {
        assert_eq!(rests(&open, word), about);
        assert_eq!(open.piece(word).accessible_description().unwrap(), about);
    }
}

#[test]
fn a_plus_among_pictures_says_what_it_adds() {
    let open = Open::new();
    assert_eq!(rests(&open, "Add a new picture"), "Add a new picture");
}

#[test]
fn a_list_on_its_way_says_so_only_when_its_late() {
    let open = Open::new();
    let says = || {
        ElementHandle::find_by_accessible_label(&open.window, "Loading")
            .any(|words| words.size().height > 0.0 && words.computed_opacity() > 0.0)
    };
    open.window.set_waits(true);
    open.wait(300);
    assert!(!says(), "too soon");
    (0..4).for_each(|_| open.wait(200));
    assert!(says());
    open.window.set_waits(false);
    (0..4).for_each(|_| open.wait(200));
    assert!(!says());
    // The next time it waits again.
    open.window.set_waits(true);
    open.wait(300);
    assert!(!says());
}
