//! What the screen for when Xovê can't go on says and does. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time};
use slint::{
    ComponentHandle, LogicalSize, SharedString,
    platform::{Key, WindowEvent},
};
use std::{cell::Cell, rc::Rc, time::Duration};
use xove_design::Stopped;

struct Open {
    window: Stopped,
    tries: Rc<Cell<u32>>,
}

impl Open {
    fn new(motion: MotionPreference, set: impl Fn(&Stopped)) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        i_slint_backend_testing::set_motion_preference(motion);
        let window = Stopped::new().unwrap();
        set(&window);
        let tries: Rc<Cell<u32>> = Rc::default();
        let count = tries.clone();
        window.on_did(move |_| count.set(count.get() + 1));
        window.show().unwrap();
        let open = Self { window, tries };
        open.send(WindowEvent::WindowActiveChanged(true));
        let size = LogicalSize::new(1280.0, 720.0);
        open.window.window().set_size(size);
        open.send(WindowEvent::Resized { size });
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        self.settle();
    }

    fn settle(&self) {
        (0..6).for_each(|_| mock_elapsed_time(Duration::from_millis(100)));
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn says(&self, words: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, words)
            .next()
            .is_some()
    }
}

#[test]
fn it_says_what_happened_and_enter_presses_its_button_at_once() {
    let open = Open::new(MotionPreference::Reduced, |_| {});
    for words in ["Xovê", "Connection lost", "Retrying in 8 s.", "Try now"] {
        assert!(open.says(words), "{words}");
    }
    open.key(Key::Return);
    open.key(" ");
    assert_eq!(open.tries.get(), 2);
}

#[test]
fn during_a_try_its_button_waits_and_the_keyboard_stays_on_it() {
    let open = Open::new(MotionPreference::Reduced, |_| {});
    open.window.set_off(true);
    open.window.set_line("Connecting".into());
    open.settle();
    open.key(Key::Return);
    assert_eq!(open.tries.get(), 0);
    open.window.set_off(false);
    open.settle();
    open.key(Key::Return);
    assert_eq!(open.tries.get(), 1);
}

#[test]
fn with_nothing_to_say_yet_there_are_no_words() {
    let open = Open::new(MotionPreference::Reduced, |window| window.set_quiet(true));
    for words in ["Connection lost", "Retrying in 8 s.", "Try now"] {
        assert!(!open.says(words), "{words}");
    }
    open.key(Key::Return);
    assert_eq!(open.tries.get(), 0);
    // It speaks, and the keyboard is where it's needed.
    open.window.set_quiet(false);
    open.settle();
    assert!(open.says("Connection lost"));
    open.key(Key::Return);
    assert_eq!(open.tries.get(), 1);
}

#[test]
fn it_moves_only_while_in_use() {
    let open = Open::new(MotionPreference::NoPreference, |_| {});
    assert!(!open.window.get_moving());
    open.window.set_in_use(true);
    assert!(open.window.get_moving());
    open.window.set_in_use(false);
    assert!(!open.window.get_moving());
}

#[test]
fn without_animations_it_never_moves() {
    let still = Open::new(MotionPreference::Reduced, |window| window.set_in_use(true));
    assert!(!still.window.get_moving());
}
