//! Placing a photo in its circle, and the line its zoom is dragged along. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference};
use slint::{
    ComponentHandle, Image, LogicalPosition, SharedPixelBuffer, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc};
use xove_design::Placing;

struct Open {
    window: Placing,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new(with_photo: bool) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        i_slint_backend_testing::set_motion_preference(MotionPreference::Reduced);
        let window = Placing::new().unwrap();
        if with_photo {
            window.set_photo(Image::from_rgba8_premultiplied(SharedPixelBuffer::new(4, 4)));
        }
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let said = did.clone();
        window.on_did(move |what| said.borrow_mut().push(what.into()));
        window.show().unwrap();
        let open = Self { window, did };
        open.send(WindowEvent::WindowActiveChanged(true));
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
    }

    fn press(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    /// Where a part of a piece is: 0 at its left and top, 1 at its right and bottom.
    fn at(&self, name: &str, [x, y]: [f32; 2]) -> LogicalPosition {
        let piece = ElementHandle::find_by_accessible_label(&self.window, name)
            .next()
            .unwrap();
        let (place, size) = (piece.absolute_position(), piece.size());
        LogicalPosition::new(place.x + size.width * x, place.y + size.height * y)
    }

    fn drag(&self, name: &str, from: [f32; 2], to: [f32; 2]) {
        let button = PointerEventButton::Left;
        let (from, to) = (self.at(name, from), self.at(name, to));
        self.send(WindowEvent::PointerMoved { position: from });
        self.send(WindowEvent::PointerPressed {
            position: from,
            button,
        });
        self.send(WindowEvent::PointerMoved { position: to });
        self.send(WindowEvent::PointerReleased { position: to, button });
        self.send(WindowEvent::PointerExited);
    }

    fn did(&self) -> Vec<String> {
        self.did.take()
    }
}

#[test]
fn the_photo_follows_the_mouse_and_zooms_where_it_is() {
    let open = Open::new(true);
    open.drag("Your picture", [0.5, 0.5], [0.6, 0.45]);
    assert_eq!(open.did(), ["moved 100 -50"], "and a click asks for nothing");
    open.send(WindowEvent::PointerScrolled {
        position: open.at("Your picture", [0.75, 0.5]),
        delta_x: 0.0,
        delta_y: 60.0,
    });
    assert_eq!(open.did(), ["wheel 60 25 0"]);
}

#[test]
fn the_arrows_move_the_photo_and_with_shift_ten_times_as_far() {
    let open = Open::new(true);
    open.press(Key::Tab);
    open.press(Key::Tab);
    open.press(Key::RightArrow);
    open.send(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    open.press(Key::UpArrow);
    assert_eq!(open.did(), ["moved 16 0", "moved 0 -156"]);
}

#[test]
fn with_no_photo_the_circle_asks_for_one() {
    let open = Open::new(false);
    open.drag("Your picture", [0.5, 0.5], [0.5, 0.5]);
    open.press(Key::Return);
    assert_eq!(open.did(), ["wanted", "wanted"]);
    open.window.set_off(true);
    open.drag("Your picture", [0.5, 0.5], [0.5, 0.5]);
    open.press(Key::Return);
    assert!(open.did().is_empty());
}

#[test]
fn the_zoom_is_dragged_and_stepped_and_stays_between_its_ends() {
    let open = Open::new(true);
    let value = || open.window.get_value();
    // By its middle, from beside the knob: halfway is halfway.
    open.drag("Zoom", [0.9, 0.5], [0.5, 0.5]);
    assert!((value() - 2.5).abs() < 0.01, "{}", value());
    // On the knob it's taken where it is, and doesn't jump.
    open.drag("Zoom", [0.51, 0.5], [0.51, 0.5]);
    assert!((value() - 2.5).abs() < 0.01, "{}", value());
    open.drag("Zoom", [0.5, 0.5], [2.0, 0.5]);
    assert_eq!(value(), 4.0);
    // Dragging took the keyboard there too.
    open.press(Key::LeftArrow);
    assert_eq!(value(), 3.5);
    open.press(Key::Home);
    open.press(Key::DownArrow);
    assert_eq!(value(), 1.0);
    open.window.set_off(true);
    open.press(Key::End);
    open.drag("Zoom", [0.5, 0.5], [0.8, 0.5]);
    assert_eq!(value(), 1.0);
}
