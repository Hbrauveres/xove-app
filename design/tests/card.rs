//! The card of signing in: how it scrolls, and when what's behind it moves. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::Carded;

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
        self.send(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(640.0, 300.0),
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

    fn in_sight(&self, name: &str) -> bool {
        self.place(name)
            .is_some_and(|(top, bottom)| top >= 0.0 && bottom <= self.tall)
    }
}

#[test]
fn the_wheel_brings_the_rest_of_a_tall_card_and_goes_back() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 20);
    assert!(open.in_sight("Join Xovê"));
    assert!(!open.in_sight("Invite code"));
    (0..20).for_each(|_| open.wheel(-120.0));
    assert!(open.in_sight("Invite code"));
    (0..20).for_each(|_| open.wheel(120.0));
    assert!(open.in_sight("Join Xovê"));
}

#[test]
fn tab_brings_each_piece_into_sight_and_so_does_going_back() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 20);
    for number in 1..=20 {
        open.press(Key::Tab);
        open.press(Key::Return);
        let name = format!("Button {number}");
        assert_eq!(open.did.borrow().last(), Some(&name));
        assert!(open.in_sight(&name), "{name} at {:?}", open.place(&name));
    }
    open.press(Key::Tab);
    assert!(open.in_sight("Invite code"));
    for number in (1..=20).rev() {
        open.press(Key::Backtab);
        let name = format!("Button {number}");
        assert!(open.in_sight(&name), "{name} at {:?}", open.place(&name));
    }
}

#[test]
fn a_card_that_fits_is_in_the_middle_and_stays_there() {
    let open = Open::new(MotionPreference::Reduced, 1280.0, 684.0, 3);
    let before = open.place("Join Xovê").unwrap();
    let (_, under) = open.place("Invite code").unwrap();
    // The room over the title is a little more than the room under the last piece.
    assert!((before.0 - (684.0 - under)).abs() < 12.0, "{before:?} {under}");
    open.wheel(-300.0);
    assert_eq!(open.place("Join Xovê"), Some(before));
}

#[test]
fn it_goes_back_to_the_middle_when_the_window_grows() {
    let mut open = Open::new(MotionPreference::Reduced, 1280.0, 400.0, 8);
    (0..20).for_each(|_| open.wheel(-120.0));
    assert!(!open.in_sight("Join Xovê"));
    open.resize(1280.0, 984.0);
    assert!(open.in_sight("Join Xovê") && open.in_sight("Invite code"));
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
