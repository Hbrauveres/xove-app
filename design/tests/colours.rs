//! Changing a banner's colours: the dot on the banner, the locks, and the colour picker. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::Colouring;

struct Open {
    window: Colouring,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        i_slint_backend_testing::set_motion_preference(MotionPreference::Reduced);
        let window = Colouring::new().unwrap();
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let said = did.clone();
        window.on_did(move |what| said.borrow_mut().push(what.into()));
        window.show().unwrap();
        let open = Self { window, did };
        let size = LogicalSize::new(1920.0, 1080.0);
        open.window.window().set_size(size);
        open.send(WindowEvent::Resized { size });
        open.send(WindowEvent::WindowActiveChanged(true));
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        (0..4).for_each(|_| mock_elapsed_time(Duration::ZERO));
    }

    fn press(&self, key: impl Into<SharedString>) {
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

    fn middle(&self, name: &str) -> LogicalPosition {
        let piece = self.piece(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    fn drag(&self, from: LogicalPosition, by: [f32; 2]) {
        let button = PointerEventButton::Left;
        let position = LogicalPosition::new(from.x + by[0], from.y + by[1]);
        self.send(WindowEvent::PointerMoved { position: from });
        self.send(WindowEvent::PointerPressed {
            position: from,
            button,
        });
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn click(&self, name: &str) {
        self.drag(self.middle(name), [0.0; 2]);
    }

    fn place(&self) -> [f32; 2] {
        [self.window.get_at_x(), self.window.get_at_y()].map(|at| (at * 10.0).round() / 10.0)
    }

    fn did(&self) -> Vec<String> {
        self.did.take()
    }
}

const DOT: &str = "Colour 1's place";

#[test]
fn a_dot_follows_the_mouse_from_where_it_was_taken_and_stays_on_the_banner() {
    let open = Open::new();
    let middle = open.middle(DOT);
    assert_eq!((middle.x, middle.y), (320.0, 166.0));
    // Taken beside its middle: it doesn't jump. A tenth of the way across, and of the whole banner's height.
    open.drag(LogicalPosition::new(326.0, 160.0), [44.0, 14.6667]);
    assert_eq!(open.place(), [60.0, 60.0]);
    open.drag(open.middle(DOT), [900.0, 900.0]);
    let middle = open.middle(DOT);
    assert_eq!((middle.x, middle.y), (525.0, 217.0), "half a dot inside");
    // One that's saved out of this window's sight is shown at its edge, and stays where it is.
    open.window.set_at_y(0.0);
    assert_eq!(open.middle(DOT).y, 115.0);
    assert_eq!(open.place()[1], 0.0);
}

#[test]
fn the_arrows_move_a_dot_and_its_lock_comes_out_to_keep_it() {
    let open = Open::new();
    let lock = "Keep colour 1's place";
    assert!(open.all(lock).is_empty());
    open.press(Key::Tab);
    open.press(Key::RightArrow);
    assert_eq!(open.place(), [51.0, 50.0]);
    let said = open.piece(DOT).accessible_description();
    assert_eq!(said.as_deref(), Some("51% across, 50% down"));
    open.send(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    open.press(Key::UpArrow);
    open.send(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    assert_eq!(open.place(), [51.0, 40.0]);
    open.press(Key::Tab);
    open.press(" ");
    assert_eq!(open.did(), ["keep"]);

    open.window.set_keeps(true);
    open.click(lock);
    assert_eq!(open.did(), ["keep"]);
    open.drag(open.middle(DOT), [50.0, 0.0]);
    assert_eq!(open.place(), [51.0, 40.0], "kept");
}

#[test]
fn the_picker_answers_the_mouse_the_keyboard_and_what_is_typed() {
    let open = Open::new();
    open.click("Colour 1");
    let code = open.piece("Colour code");
    assert_eq!(code.accessible_value().as_deref(), Some("336699"));
    // The square: stronger to the right, darker below.
    open.drag(open.middle("Saturation"), [55.0, 35.0]);
    let now = [open.window.get_saturation(), open.window.get_brightness()];
    assert!(
        (now[0] - 0.75).abs() < 0.01 && (now[1] - 0.25).abs() < 0.01,
        "{now:?}"
    );
    open.press(Key::LeftArrow);
    assert!(open.window.get_saturation() < now[0]);
    open.click("Hue");
    assert!((open.window.get_hue() - 180.0).abs() < 1.0);
    open.press(Key::RightArrow);
    assert!((open.window.get_hue() - 181.0).abs() < 1.0);
    open.did();

    open.click("Colour code");
    open.press(Key::End);
    open.press("a");
    assert_eq!(open.did(), ["typed 336699a"]);
    // The code of a colour that changes meanwhile doesn't take the place of what's being written.
    open.window.set_code("ABCDEF".into());
    assert_eq!(
        open.piece("Colour code").accessible_value().as_deref(),
        Some("336699a")
    );
    open.click("Teal");
    assert_eq!(open.did(), ["picked"]);
    assert_eq!(
        open.piece("Colour code").accessible_value().as_deref(),
        Some("ABCDEF")
    );
    open.press(Key::Escape);
    assert!(open.all("Colour code").is_empty());
}

#[test]
fn the_keyboard_goes_through_the_picker_and_what_is_kept_stays_shut() {
    let open = Open::new();
    open.piece("Colour 1").invoke_accessible_default_action();
    open.press(Key::Tab);
    let before = open.window.get_saturation();
    open.press(Key::RightArrow);
    assert!(open.window.get_saturation() > before, "the first stop");
    open.press(Key::Tab);
    let before = open.window.get_brightness();
    open.press(Key::UpArrow);
    assert!(open.window.get_brightness() > before);
    open.press(Key::Tab);
    open.press(Key::Home);
    assert_eq!(open.window.get_hue(), 0.0);
    open.press(Key::Escape);

    open.window.set_keeps(true);
    open.click("Colour 1");
    assert!(open.all("Colour code").is_empty());
    open.click("Keep colour 1");
    open.click("Keep colour 1's strength");
    assert_eq!(open.did(), ["keep colour", "keep strength"]);
}

#[test]
fn a_tab_opens_its_part_and_closes_the_other() {
    let open = Open::new();
    assert_eq!(open.piece("Colours").accessible_item_selected(), Some(true));
    open.click("Image");
    assert_eq!(open.window.get_tab(), 1);
    assert!(open.all("Keep colour 1").is_empty());
    open.press(Key::LeftArrow);
    assert_eq!(open.window.get_tab(), 0);
    assert_eq!(open.all("Keep colour 1").len(), 1);
}

#[test]
fn a_colours_lock_says_its_name() {
    let open = Open::new();
    open.window.set_keeps(true);
    open.press(Key::Tab);
    let lock = "Keep colour 1's place";
    let position = open.middle(lock);
    open.send(WindowEvent::PointerMoved { position });
    mock_elapsed_time(Duration::from_millis(600));
    assert_eq!(open.window.get_hinted(), lock);
}
