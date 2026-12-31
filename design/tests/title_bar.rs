//! What the top of the window does with the mouse and the keyboard, and what Escape does in full screen. Nothing is drawn.
//! Which part Windows drags is the app's, and tried on a real PC.
use i_slint_backend_testing::{AccessibleRole, ElementHandle, MotionPreference, mock_elapsed_time};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::Topped;

struct Open {
    window: Topped,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        i_slint_backend_testing::set_motion_preference(MotionPreference::Reduced);
        let window = Topped::new().unwrap();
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

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        (0..6).for_each(|_| mock_elapsed_time(Duration::ZERO));
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn all(&self, name: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.window, name).collect()
    }

    fn piece(&self, name: &str) -> ElementHandle {
        let mut found = self.all(name);
        assert_eq!(found.len(), 1, "pieces named {name}");
        found.remove(0)
    }

    fn click(&self, name: &str) {
        let (at, size) = {
            let piece = self.piece(name);
            (piece.absolute_position(), piece.size())
        };
        let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        let button = PointerEventButton::Left;
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn did(&self) -> Vec<String> {
        self.did.take()
    }
}

#[test]
fn its_buttons_answer_the_mouse_the_keyboard_and_a_screen_reader() {
    let open = Open::new();
    for (name, does) in [
        ("Minimize window", "minimize"),
        ("Maximize window", "maximize"),
        ("Close window", "close"),
    ] {
        let button = open.piece(name);
        assert_eq!(button.accessible_role(), Some(AccessibleRole::Button));
        open.click(name);
        button.invoke_accessible_default_action();
        assert_eq!(open.did(), [does; 2], "{name}");
    }
    // Tab gets to them after what's in the window.
    open.send(WindowEvent::WindowActiveChanged(true));
    open.window.invoke_ask();
    open.key(Key::Escape);
    for _ in 0..8 {
        open.key(Key::Tab);
        open.key(" ");
        open.key(Key::Escape);
    }
    let did = open.did();
    let order: Vec<_> = did.iter().map(String::as_str).collect();
    assert!(
        order
            .windows(3)
            .any(|three| three == ["minimize", "maximize", "close"]),
        "{order:?}"
    );
}

#[test]
fn they_are_at_the_right_edge_as_big_as_windows_own() {
    let open = Open::new();
    for (name, x) in [
        ("Minimize window", 1142.0),
        ("Maximize window", 1188.0),
        ("Close window", 1234.0),
    ] {
        let button = open.piece(name);
        let (at, size) = (button.absolute_position(), button.size());
        assert_eq!(
            (at.x, at.y, size.width, size.height),
            (x, 0.0, 46.0, 36.0),
            "{name}"
        );
    }
    open.window.set_large(true);
    assert!(open.all("Maximize window").is_empty());
    open.click("Restore window");
    assert_eq!(open.did(), ["maximize"]);
}

#[test]
fn where_the_person_is_stays_in_the_middle_however_long() {
    let open = Open::new();
    open.window.set_tile("So".into());
    for name in ["Sofá", &"A very long name ".repeat(20)] {
        open.window.set_where(name.into());
        // The name is heard once: the tile beside it is only seen.
        let mut pieces = open.all(name);
        assert_eq!(pieces.len(), 1);
        pieces.extend(ElementHandle::find_by_element_type_name(&open.window, "Initials"));
        assert_eq!(pieces.len(), 2);
        let left = pieces
            .iter()
            .map(|p| p.absolute_position().x)
            .fold(f32::MAX, f32::min);
        let right = pieces
            .iter()
            .map(|p| p.absolute_position().x + p.size().width)
            .fold(0.0, f32::max);
        assert!((left + right - 1280.0).abs() < 2.0, "{left} to {right}");
        assert!(right - left <= 1280.0 * 0.4 + 1.0, "{left} to {right}");
    }
    open.window.set_where("".into());
    assert!(open.all("Sofá").is_empty());
}

#[test]
fn escape_leaves_full_screen_also_while_writing() {
    let open = Open::new();
    open.key(Key::Escape);
    assert!(!open.window.get_filled());
    for writing in [false, true] {
        if writing {
            open.click("Word");
        }
        open.window.set_filled(true);
        open.key(Key::Escape);
        assert!(!open.window.get_filled(), "writing: {writing}");
    }
}

#[test]
fn escape_closes_what_is_open_first() {
    let open = Open::new();
    open.window.set_filled(true);
    open.window.invoke_ask();
    open.key(Key::Escape);
    assert!(open.all("Delete room").is_empty(), "the dialog is closed");
    assert!(open.window.get_filled());

    open.click("More");
    assert_eq!(open.all("Copy text").len(), 1);
    open.key(Key::Escape);
    assert!(open.all("Copy text").is_empty(), "the menu is closed");
    assert!(open.window.get_filled());

    open.key(Key::Escape);
    assert!(!open.window.get_filled());
}

#[test]
fn its_cog_opens_what_can_be_set_and_isnt_there_without_any() {
    let open = Open::new();
    assert!(open.all("Settings").is_empty());
    open.window.set_has_settings(true);
    let cog = open.piece("Settings");
    assert_eq!(
        (cog.absolute_position().x, cog.accessible_expanded()),
        (1096.0, Some(false))
    );
    open.click("Settings");
    assert_eq!(cog.accessible_expanded(), Some(true));
    // It hangs from the cog, and ends where the cog does.
    let menu = open
        .all("Settings")
        .into_iter()
        .find(|piece| piece.size().width > 100.0)
        .unwrap();
    assert_eq!(menu.absolute_position().x + menu.size().width, 1096.0 + 46.0);
    assert_eq!(menu.absolute_position().y, 36.0 + 8.0);
    // It stays open, so what it does can be seen.
    for on in [true, false] {
        open.click("Waves");
        assert_eq!(open.did(), ["waves"]);
        assert_eq!(open.window.get_waves(), on);
        assert_eq!(open.piece("Waves").accessible_checked(), Some(on));
    }
    open.key(Key::Escape);
    assert_eq!(cog.accessible_expanded(), Some(false));
}

#[test]
fn its_arrows_are_at_the_left_and_only_answer_when_theres_somewhere_to_go() {
    let open = Open::new();
    assert!(open.all("Back").is_empty(), "the first screens have none");
    open.window.set_arrows(true);
    open.window.set_can_go_back(true);
    open.send(WindowEvent::PointerExited);
    let [back, forward] = ["Back", "Forward"].map(|name| open.piece(name).absolute_position().x);
    assert_eq!([back, forward], [10.0, 38.0], "each half of the bar on the left");
    open.click("Back");
    open.click("Forward");
    assert_eq!(open.did(), ["back"]);
    assert_eq!(open.piece("Forward").accessible_enabled(), Some(false));
}

#[test]
fn its_buttons_with_only_a_picture_say_their_names() {
    let open = Open::new();
    open.window.set_arrows(true);
    open.window.set_can_go_back(true);
    open.window.set_has_settings(true);
    // Forward is off, and still says what it is.
    for name in ["Back", "Forward", "Settings"] {
        let (at, size) = (open.piece(name).absolute_position(), open.piece(name).size());
        let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        open.send(WindowEvent::PointerMoved { position });
        mock_elapsed_time(Duration::from_millis(600));
        assert_eq!(open.window.get_hinted(), name);
    }
}
