//! The card of signing in: how it scrolls, and when what's behind it moves. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::Carded;

/// The card never gets closer than this to the window's edge, and what's in it is seen only inside it.
const ROOM: f32 = 24.0;
/// The keyboard's outline and its gap.
const OUTLINE: f32 = 4.0;

struct Open {
    window: Carded,
    did: Rc<RefCell<Vec<String>>>,
    tall: f32,
}

impl Open {
    fn new(motion: MotionPreference, width: f32, tall: f32, lines: i32) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        i_slint_backend_testing::set_motion_preference(motion);
        let window = Carded::new().unwrap();
        window.set_lines(lines);
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let said = did.clone();
        window.on_did(move |what| said.borrow_mut().push(what.into()));
        window.show().unwrap();
        let mut open = Self { window, did, tall };
        open.send(WindowEvent::WindowActiveChanged(true));
        open.resize(width, tall);
        open
    }

    fn resize(&mut self, width: f32, tall: f32) {
        self.tall = tall;
        let size = LogicalSize::new(width, tall);
        self.window.window().set_size(size);
        self.send(WindowEvent::Resized { size });
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(100)));
    }

    fn press(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn wheel(&self, by: f32) {
        self.wheel_at(640.0, by);
    }

    fn wheel_at(&self, x: f32, by: f32) {
        self.send(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(x, 300.0),
            delta_x: 0.0,
            delta_y: by,
        });
    }

    /// The top and the bottom of a piece, in the window. Slint doesn't list one that's all out of sight.
    fn place(&self, name: &str) -> Option<(f32, f32)> {
        let piece = ElementHandle::find_by_accessible_label(&self.window, name).next()?;
        let top = piece.absolute_position().y;
        Some((top, top + piece.size().height))
    }

    /// In sight with room for the keyboard's outline around it.
    fn outlined(&self, name: &str) -> bool {
        self.place(name)
            .is_some_and(|(top, bottom)| top - OUTLINE >= ROOM && bottom + OUTLINE <= self.tall - ROOM)
    }

    fn in_sight(&self, name: &str) -> bool {
        self.place(name)
            .is_some_and(|(top, bottom)| top >= ROOM && bottom <= self.tall - ROOM)
    }

    fn mouse(&self, down: bool, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerMoved { position });
        let button = PointerEventButton::Left;
        self.send(if down {
            WindowEvent::PointerPressed { position, button }
        } else {
            WindowEvent::PointerReleased { position, button }
        });
    }
}

#[test]
fn the_wheel_brings_the_rest_of_a_tall_card_and_goes_back() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 20);
    assert!(open.in_sight("Join Now"));
    assert!(!open.in_sight("Invite code"));
    (0..20).for_each(|_| open.wheel(-120.0));
    assert!(open.in_sight("Invite code"));
    (0..20).for_each(|_| open.wheel(120.0));
    assert!(open.in_sight("Join Now"));
}

#[test]
fn the_wheel_beside_the_card_scrolls_nothing() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 20);
    let before = open.place("Join Now");
    open.wheel_at(200.0, -300.0);
    assert_eq!(open.place("Join Now"), before);
}

#[test]
fn its_bar_is_inside_the_card_and_can_be_dragged() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 20);
    let bar = (1280.0 + 306.0) / 2.0 - 7.0;
    open.mouse(true, bar, 60.0);
    open.mouse(false, bar, 640.0);
    assert!(open.in_sight("Invite code"));
    open.mouse(true, bar, 600.0);
    open.mouse(false, bar, 20.0);
    assert!(open.in_sight("Join Now"));
}

#[test]
fn tab_brings_each_piece_into_sight_and_so_does_going_back() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 20);
    for number in 1..=20 {
        open.press(Key::Tab);
        open.press(Key::Return);
        let name = format!("Button {number}");
        assert_eq!(open.did.borrow().last(), Some(&name));
        assert!(open.outlined(&name), "{name} at {:?}", open.place(&name));
    }
    for name in ["Note", "Continue as Hugo Barros", "Invite code"] {
        open.press(Key::Tab);
        assert!(open.outlined(name), "{name} at {:?}", open.place(name));
    }
    for name in ["Continue as Hugo Barros", "Note"] {
        open.press(Key::Backtab);
        assert!(open.outlined(name), "{name} at {:?}", open.place(name));
    }
    for number in (1..=20).rev() {
        open.press(Key::Backtab);
        let name = format!("Button {number}");
        assert!(open.outlined(&name), "{name} at {:?}", open.place(&name));
    }
}

#[test]
fn a_card_that_fits_is_in_the_middle_and_stays_there() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 3);
    let before = open.place("Join Now").unwrap();
    let (_, under) = open.place("Invite code").unwrap();
    // The room over the title is a little more than the room under the last piece.
    assert!((before.0 - (684.0 - under)).abs() < 12.0, "{before:?} {under}");
    open.wheel(-300.0);
    assert_eq!(open.place("Join Now"), Some(before));
}

#[test]
fn it_goes_back_to_the_middle_when_the_window_grows() {
    let mut open = Open::new(MotionPreference::Reduced, 1280.0, 400.0, 8);
    (0..20).for_each(|_| open.wheel(-120.0));
    assert!(!open.in_sight("Join Now"));
    open.resize(1280.0, 984.0);
    assert!(open.in_sight("Join Now") && open.in_sight("Invite code"));
}

#[test]
fn it_has_its_large_size_in_a_window_as_big_as_full_hd() {
    let mut open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 3);
    assert!(!open.window.get_large());
    open.resize(1920.0, 1044.0);
    assert!(open.window.get_large());
}

#[test]
fn the_dots_move_only_while_the_window_is_in_use() {
    let open = Open::new(MotionPreference::NoPreference, 1280.0, 684.0, 3);
    assert!(!open.window.get_moving());
    open.window.set_in_use(true);
    assert!(open.window.get_moving());
    open.window.set_in_use(false);
    assert!(!open.window.get_moving());
}

#[test]
fn without_animations_the_dots_never_move() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 3);
    open.window.set_in_use(true);
    assert!(!open.window.get_moving());
}

#[test]
fn xoves_name_is_at_the_top_left_in_both_sizes() {
    let mut open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 3);
    for (width, tall, left, top) in [(1280.0, 684.0, 32.0, 24.0), (1920.0, 1044.0, 48.0, 36.0)] {
        open.resize(width, tall);
        let name = ElementHandle::find_by_accessible_label(&open.window, "Xovê")
            .next()
            .unwrap();
        let place = name.absolute_position();
        assert_eq!((place.x, place.y), (left, top));
    }
}

#[test]
fn a_long_name_stays_inside_the_card() {
    let mut open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 0);
    let name = "W".repeat(32);
    open.window.set_person(name.as_str().into());
    // The card's width without its padding, in each size.
    for (width, tall, inside) in [(1280.0, 684.0, 250.0), (1920.0, 1044.0, 378.0)] {
        open.resize(width, tall);
        let button = format!("Continue as {name}");
        let button = ElementHandle::find_by_accessible_label(&open.window, &button).next();
        assert_eq!(button.unwrap().size().width, inside);
    }
}

#[test]
fn a_person_is_heard_once_with_their_tag() {
    let open = Open::new(MotionPreference::Reduced, 1920.0, 1044.0, 0);
    let heard = |name: &str| ElementHandle::find_by_accessible_label(&open.window, name).count();
    assert_eq!(["Hugo Barros", "CZ7Z-YB3S", "OR"].map(heard), [1, 1, 1]);
}
