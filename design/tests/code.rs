//! The boxes of a code: writing, pasting, deleting and selecting, with the mouse and the keyboard. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time};
use slint::{
    ComponentHandle, LogicalPosition, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{Coded, codes_of_coded};

struct Open {
    window: Coded,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        i_slint_backend_testing::set_motion_preference(MotionPreference::Reduced);
        let window = Coded::new().unwrap();
        codes_of_coded(&window);
        window.set_large(true);
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let said = did.clone();
        window.on_did(move |what| said.borrow_mut().push(what.into()));
        window.show().unwrap();
        let open = Self { window, did };
        open.send(WindowEvent::WindowActiveChanged(true));
        open
    }

    /// The field, with this in it and the caret at its end.
    fn with(code: &str) -> Self {
        let open = Self::new();
        open.click_box(0);
        open.write(code);
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        (0..4).for_each(|_| mock_elapsed_time(Duration::ZERO));
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn held(&self, held: Key, key: impl Into<SharedString>) {
        self.send(WindowEvent::KeyPressed { text: held.into() });
        self.key(key);
        self.send(WindowEvent::KeyReleased { text: held.into() });
    }

    fn write(&self, text: &str) {
        text.chars().for_each(|letter| self.key(letter));
    }

    fn piece(&self, name: &str) -> ElementHandle {
        ElementHandle::find_by_accessible_label(&self.window, name)
            .next()
            .unwrap()
    }

    /// The middle of a box: 40 wide with 6 between them, and 22 between the halves.
    fn at(&self, index: usize) -> LogicalPosition {
        let boxes = self.piece("Invite code").absolute_position();
        let hyphen = if index >= 4 { 16.0 } else { 0.0 };
        LogicalPosition::new(boxes.x + 20.0 + 46.0 * index as f32 + hyphen, boxes.y + 20.0)
    }

    fn down(&self, position: LogicalPosition) {
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
    }

    fn up(&self, position: LogicalPosition) {
        self.send(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    }

    fn click_box(&self, index: usize) {
        self.down(self.at(index));
        self.up(self.at(index));
    }

    fn drag(&self, from: usize, to: usize) {
        self.down(self.at(from));
        self.send(WindowEvent::PointerMoved {
            position: self.at(to),
        });
        self.up(self.at(to));
    }

    /// Copies this from the field beside it, and comes back.
    fn copy(&self, text: &str) {
        let note = self.piece("Note");
        let (at, size) = (note.absolute_position(), note.size());
        let middle = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        self.down(middle);
        self.up(middle);
        self.write(text);
        self.held(Key::Control, "a");
        self.held(Key::Control, "c");
        self.held(Key::Shift, Key::Tab);
    }

    fn code(&self) -> String {
        self.window.get_code().into()
    }
}

#[test]
fn it_is_written_in_capitals_and_heard_with_its_hyphen() {
    let open = Open::with("k7qm-2xpa");
    assert_eq!(open.code(), "K7QM2XPA");
    let heard = open.piece("Invite code").accessible_value();
    assert_eq!(heard.as_deref(), Some("K7QM-2XPA"));
    open.key(Key::Return);
    assert_eq!(*open.did.borrow(), ["K7QM2XPA"]);
    // Nothing more fits, and nothing is pushed out.
    open.write("ZZ");
    assert_eq!(open.code(), "K7QM2XPA");
}

#[test]
fn a_paste_fills_it_whole_whatever_was_there() {
    let open = Open::with("abc");
    open.copy("Code: k7qm-2xpa.");
    open.held(Key::Control, "v");
    assert_eq!(open.code(), "K7QM2XPA");
    // Again, over a full one, with the caret in the middle.
    open.click_box(2);
    open.held(Key::Control, "v");
    assert_eq!(open.code(), "K7QM2XPA");
    // The caret is after it.
    open.key(Key::Backspace);
    assert_eq!(open.code(), "K7QM2XP");
}

/// What a screen reader hears: also the empty boxes between others.
fn heard(open: &Open) -> String {
    open.piece("Invite code").accessible_value().unwrap().into()
}

#[test]
fn a_box_is_changed_alone_and_the_others_keep_their_letters() {
    let open = Open::with("abcdefgh");
    open.click_box(2);
    open.write("x");
    assert_eq!(open.code(), "ABXDEFGH");
    // The next box is the one that's written in now.
    open.key(Key::Backspace);
    assert_eq!(heard(&open), "ABX -EFGH");
    assert_eq!(open.code(), "ABXEFGH");
    open.write("y");
    assert_eq!(open.code(), "ABXYEFGH");
}

#[test]
fn deleting_goes_back_a_box_at_a_time() {
    let open = Open::with("abcdefgh");
    open.key(Key::Backspace);
    open.key(Key::Backspace);
    assert_eq!(open.code(), "ABCDEF");
    open.click_box(3);
    // Its own letter, then the ones before.
    open.key(Key::Backspace);
    assert_eq!(heard(&open), "ABC -EF");
    open.key(Key::Backspace);
    assert_eq!(heard(&open), "AB  -EF");
    open.key(Key::Home);
    open.key(Key::Delete);
    assert_eq!(heard(&open), " B  -EF");
    open.held(Key::Control, "a");
    open.key(Key::Backspace);
    assert_eq!(open.code(), "");
    open.write("x");
    assert_eq!(open.code(), "X");
}

#[test]
fn the_arrows_go_from_box_to_box() {
    let open = Open::with("abcdefgh");
    open.key(Key::Home);
    open.key(Key::RightArrow);
    open.write("x");
    open.key(Key::LeftArrow);
    open.key(Key::LeftArrow);
    open.write("y");
    assert_eq!(open.code(), "YXCDEFGH");
}

#[test]
fn a_drag_selects_every_box_it_touches_both_ways() {
    let open = Open::with("abcdefgh");
    for (from, to) in [(2, 5), (5, 2)] {
        open.held(Key::Control, "a");
        open.write("abcdefgh");
        open.drag(from, to);
        open.write("x");
        assert_eq!(heard(&open), "ABX -  GH", "{from} to {to}");
        open.write("yzw");
        assert_eq!(open.code(), "ABXYZWGH");
    }
}

#[test]
fn a_click_past_the_end_goes_to_the_end() {
    let open = Open::with("abc");
    open.click_box(7);
    open.write("d");
    assert_eq!(open.code(), "ABCD");
}

#[test]
fn the_window_can_fill_it_and_empty_it() {
    let open = Open::with("abc");
    open.window.set_code("k7qm-2xpa".into());
    open.key(Key::End);
    assert_eq!(
        (open.code().as_str(), heard(&open).as_str()),
        ("K7QM2XPA", "K7QM-2XPA")
    );
    open.window.set_code("".into());
    open.key(Key::End);
    open.write("z");
    assert_eq!(open.code(), "Z");
}

#[test]
fn two_clicks_select_it_all() {
    let open = Open::with("abcdefgh");
    open.click_box(3);
    open.click_box(3);
    open.write("x");
    assert_eq!(open.code(), "X");
}

#[test]
fn a_screen_reader_can_fill_it() {
    let open = Open::new();
    open.piece("Invite code").set_accessible_value("k7qm-2xpa");
    assert_eq!(open.code(), "K7QM2XPA");
}

#[test]
fn the_caret_blinks_and_is_always_seen_arriving() {
    let open = Open::with("abc");
    let after = |time: u64| {
        mock_elapsed_time(Duration::from_millis(time));
        open.window.get_caret_shown()
    };
    assert!(after(0));
    assert!(!after(540));
    assert!(after(540));
    assert!(!after(540));
    // It goes to another box while it's off.
    open.key(Key::LeftArrow);
    assert!(after(0));
    assert!(after(400));
    // What's selected has no caret.
    open.held(Key::Control, "a");
    assert!(!after(0));
}
