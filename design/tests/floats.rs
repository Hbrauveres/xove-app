//! What a menu, a dialog and the toasts do with the mouse, the keyboard and a screen reader. Nothing is drawn.
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time,
};
use i_slint_core::window::{PopupWindowLocation, WindowInner};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{Floats, OpensAt, ToastLine, toasts_of_floats};

const SIZES: [(f32, f32); 2] = [(1920.0, 1080.0), (1280.0, 720.0)];
/// The dialog's title and the menu's name, to find each one.
const DIALOG: &str = "Delete Sofá?";
const MENU: &str = "More for this";

struct Open {
    window: Floats,
    toasts: ToastLine,
    did: Rc<RefCell<Vec<String>>>,
}

impl Open {
    fn new() -> Self {
        // Once for each thread, and a test can open more than one window.
        thread_local!(static READY: () = i_slint_backend_testing::init_no_event_loop());
        READY.with(|()| ());
        let window = Floats::new().unwrap();
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = did.clone();
        window.on_did(move |what| log.borrow_mut().push(what.into()));
        let toasts = toasts_of_floats(&window);
        let open = Self { window, toasts, did };
        open.window.show().unwrap();
        open.send(WindowEvent::WindowActiveChanged(true));
        open.size(1280.0, 720.0);
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        self.settle();
    }

    /// What watches a value hears about it a moment later.
    fn settle(&self) {
        (0..3).for_each(|_| mock_elapsed_time(Duration::ZERO));
    }

    fn size(&self, width: f32, height: f32) {
        self.window.window().set_size(LogicalSize::new(width, height));
        self.send(WindowEvent::Resized {
            size: LogicalSize::new(width, height),
        });
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn with(&self, held: Key, key: impl Into<SharedString>) {
        self.send(WindowEvent::KeyPressed { text: held.into() });
        self.key(key);
        self.send(WindowEvent::KeyReleased { text: held.into() });
    }

    fn write(&self, text: &str) {
        text.chars().for_each(|letter| self.key(letter));
    }

    fn all(&self, name: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.window, name).collect()
    }

    fn there(&self, name: &str) -> bool {
        !self.all(name).is_empty()
    }

    fn piece(&self, name: &str) -> ElementHandle {
        let mut found = self.all(name);
        assert_eq!(found.len(), 1, "pieces named {name}");
        found.remove(0)
    }

    fn popups(&self) -> usize {
        WindowInner::from_pub(self.window.window()).active_popups().len()
    }

    /// Where what floats on top begins. Slint gives the place of what's inside it from there.
    fn popup_at(&self) -> (f32, f32) {
        let popups = WindowInner::from_pub(self.window.window()).active_popups();
        match popups.last().map(|popup| &popup.location) {
            Some(PopupWindowLocation::ChildWindow(at)) => (at.x, at.y),
            _ => panic!("nothing is open"),
        }
    }

    fn middle(&self, name: &str) -> LogicalPosition {
        let piece = self.piece(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        assert!(size.width > 0.0 && size.height > 0.0, "{name} has no size");
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    /// The middle of something inside what's open.
    fn inside(&self, name: &str) -> LogicalPosition {
        let ((x, y), middle) = (self.popup_at(), self.middle(name));
        LogicalPosition::new(x + middle.x, y + middle.y)
    }

    fn point(&self, position: LogicalPosition) {
        self.send(WindowEvent::PointerMoved { position });
    }

    fn click_at(&self, position: LogicalPosition, button: PointerEventButton) {
        self.point(position);
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn click(&self, name: &str) {
        self.click_at(self.middle(name), PointerEventButton::Left);
    }

    fn click_inside(&self, name: &str) {
        self.click_at(self.inside(name), PointerEventButton::Left);
    }

    fn right_click(&self, name: &str) {
        self.click_at(self.middle(name), PointerEventButton::Right);
    }

    /// The menu's button has the keyboard, and the menu is open.
    fn menu_with_the_keyboard(&self) {
        // The field, Before, and More.
        (0..3).for_each(|_| self.key(Key::Tab));
        self.key(Key::Return);
        assert!(self.there(MENU));
    }

    /// Whether the button that opens the menu has the keyboard back: Enter opens it again.
    fn keyboard_is_on_the_opener(&self) -> bool {
        assert_eq!(self.popups(), 0);
        self.key(Key::Return);
        let opened = self.there(MENU);
        self.key(Key::Escape);
        opened
    }

    fn did(&self) -> Vec<String> {
        self.did.take()
    }

    fn typed(&self, name: &str) -> String {
        self.piece(name).accessible_value().unwrap_or_default().into()
    }

    fn wait(&self, seconds: f32) {
        mock_elapsed_time(Duration::from_secs_f32(seconds));
        self.settle();
    }

    /// The words of the toast on screen, with how many wait, as a screen reader hears them.
    fn toast(&self) -> Option<String> {
        ElementQuery::from_root(&self.window)
            .match_inherits("ToastView")
            .match_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .find_all()
            .first()
            .and_then(ElementHandle::accessible_label)
            .map(String::from)
    }
}

#[test]
fn a_menu_is_all_in_the_window_wherever_it_opens() {
    for (width, height) in SIZES {
        for opens_at in [OpensAt::Below, OpensAt::Beside] {
            let (right, bottom) = (width - 100.0, height - 40.0);
            for (x, y) in [
                (0.0, 0.0),
                (right, 0.0),
                (0.0, bottom),
                (right, bottom),
                (right / 2.0, bottom / 2.0),
            ] {
                let open = Open::new();
                open.size(width, height);
                open.window.set_opens_at(opens_at);
                open.window.set_button_x(x);
                open.window.set_button_y(y);
                let opener = open.piece("More");
                assert_eq!(
                    (opener.absolute_position().x, opener.absolute_position().y),
                    (x, y)
                );
                open.click("More");
                let size = open.piece(MENU).size();
                let (left, top) = open.popup_at();
                let case = format!("{width} × {height}, {opens_at:?} {x}, {y}: {left}, {top}, {size:?}");
                assert!(size.height > 200.0, "{case}");
                assert!(
                    left >= 0.0 && top >= 0.0 && left + size.width <= width && top + size.height <= height,
                    "{case}"
                );
                // And it doesn't cover what opened it.
                let apart =
                    left >= x + 100.0 || left + size.width <= x || top >= y + 40.0 || top + size.height <= y;
                assert!(apart, "{case}");
            }
        }
    }
}

#[test]
fn a_menu_opens_at_the_pointer_and_stays_in() {
    let open = Open::new();
    let right = PointerEventButton::Right;
    open.click_at(LogicalPosition::new(700.0, 300.0), right);
    assert_eq!(open.popup_at(), (700.0, 300.0));
    open.click_inside("Do it here");
    assert_eq!((open.did(), open.popups()), (vec!["here".to_owned()], 0));

    open.click_at(LogicalPosition::new(1275.0, 715.0), right);
    let (size, (x, y)) = (open.piece("Here").size(), open.popup_at());
    assert_eq!((x + size.width, y + size.height), (1280.0, 720.0));
}

#[test]
fn the_keys_move_in_a_menu_and_skip_what_is_off() {
    let open = Open::new();
    open.menu_with_the_keyboard();
    // It starts on Copy; Not now is off, so the next one is Auto.
    open.key(Key::DownArrow);
    open.key(Key::Return);
    assert_eq!((open.did(), open.popups()), (vec!["auto".to_owned()], 0));
    // The keyboard is back on the button, so Enter opens it again. End, up two, and down one.
    open.key(Key::Return);
    open.key(Key::End);
    open.key(Key::UpArrow);
    open.key(Key::UpArrow);
    open.key(Key::UpArrow);
    open.key(Key::Return);
    assert_eq!(open.did(), ["copy"]);
    // The ends stop, and Home goes to the first that can be used.
    open.key(Key::Return);
    open.key(Key::End);
    open.key(Key::DownArrow);
    open.key(Key::Home);
    open.key(Key::UpArrow);
    open.key(Key::Space);
    assert_eq!(open.did(), ["copy"]);
}

#[test]
fn a_menu_closes_without_choosing_and_gives_the_keyboard_back() {
    for key in [Key::Escape, Key::Tab, Key::Backtab] {
        let open = Open::new();
        open.menu_with_the_keyboard();
        open.key(key);
        assert_eq!((open.popups(), open.did()), (0, vec![]));
        assert!(open.keyboard_is_on_the_opener());
    }
    let open = Open::new();
    open.click("More");
    open.click_at(LogicalPosition::new(5.0, 700.0), PointerEventButton::Left);
    assert_eq!((open.popups(), open.did()), (0, vec![]));
    assert!(open.keyboard_is_on_the_opener());
}

#[test]
fn a_menu_opened_with_the_mouse_has_no_row_marked_and_enter_does_nothing() {
    let open = Open::new();
    open.click("More");
    open.key(Key::Return);
    assert_eq!((open.popups(), open.did()), (1, vec![]));
    open.key(Key::DownArrow);
    open.key(Key::Return);
    assert_eq!(open.did(), ["copy"]);
}

#[test]
fn the_mouse_uses_a_menu() {
    let open = Open::new();
    open.click("More");
    open.click_inside("Not now");
    assert_eq!((open.popups(), open.did()), (1, vec![]), "it's off");
    // A toggle changes, and the menu stays.
    assert_eq!(open.piece("Stage glow").accessible_checked(), Some(true));
    open.click_inside("Stage glow");
    assert_eq!((open.popups(), open.did()), (1, vec!["glow".to_owned()]));
    assert_eq!(open.piece("Stage glow").accessible_checked(), Some(false));
    open.click_inside("Copy text");
    assert_eq!((open.popups(), open.did()), (0, vec!["copy".to_owned()]));
}

#[test]
fn a_screen_reader_is_told_what_a_menu_holds() {
    let open = Open::new();
    open.click("More");
    assert_eq!(open.piece(MENU).accessible_role(), Some(AccessibleRole::List));
    for (name, says, enabled) in [
        ("Copy text", "", true),
        ("Not now", "", false),
        ("Auto", "1080p now", true),
        ("Stage glow", "colours around it", true),
        ("Delete…", "", true),
    ] {
        let row = open.piece(name);
        assert_eq!(row.accessible_role(), Some(AccessibleRole::ListItem), "{name}");
        assert_eq!(row.accessible_description().unwrap_or_default(), says, "{name}");
        assert_eq!(row.accessible_enabled(), Some(enabled), "{name}");
    }
    assert_eq!(open.piece("Auto").accessible_item_selected(), Some(true));
    assert_eq!(open.piece("Rafa").accessible_description().unwrap(), "R7FA-0NX3");
    assert_eq!(
        open.piece("Quality").accessible_role(),
        Some(AccessibleRole::Text)
    );
    open.piece("Copy text").invoke_accessible_default_action();
    assert_eq!(open.did(), ["copy"]);
}

#[test]
fn a_field_has_its_own_menu() {
    let open = Open::new();
    open.click("Word");
    // Nothing written: only Paste makes sense.
    open.right_click("Word");
    let can = |name: &str| open.piece(name).accessible_enabled() == Some(true);
    assert_eq!(
        ["Cut", "Copy", "Paste", "Select all"].map(can),
        [false, false, true, false]
    );
    open.key(Key::Escape);

    open.write("sofá");
    open.right_click("Word");
    assert_eq!(
        ["Cut", "Copy", "Paste", "Select all"].map(can),
        [false, false, true, true]
    );
    open.click_inside("Select all");
    // The text stays selected while the menu is open, and the keyboard is back in the field.
    open.with(Key::Shift, Key::F10);
    assert_eq!(
        ["Cut", "Copy", "Paste", "Select all"].map(can),
        [true, true, true, true]
    );
    open.key(Key::Return);
    assert_eq!(open.typed("Word"), "");
    open.key(Key::Menu);
    // Cut and Copy are off now, so it starts on Paste.
    open.key(Key::Return);
    assert_eq!(open.typed("Word"), "sofá");
    open.right_click("Word");
    open.click_inside("Paste");
    open.write("!");
    assert_eq!(open.typed("Word"), "sofásofá!");
}

#[test]
fn enter_never_does_what_cant_be_undone() {
    let open = Open::new();
    open.menu_with_the_keyboard();
    open.key(Key::End);
    open.key(Key::Return);
    assert!(open.there(DIALOG));
    assert_eq!(open.did(), ["delete"]);
    open.key(Key::Return);
    assert_eq!((open.popups(), open.did()), (0, vec!["cancelled".to_owned()]));
    assert!(open.keyboard_is_on_the_opener());

    // One that can be undone starts on its action.
    open.window.set_can_be_undone(true);
    open.window.invoke_open_dialog();
    open.settle();
    open.key(Key::Return);
    assert_eq!((open.popups(), open.did()), (0, vec!["deleted".to_owned()]));
}

#[test]
fn tab_never_leaves_a_dialog() {
    let open = Open::new();
    // Cancel, the action, the ×, and round again; the other way too.
    for (turns, back, does) in [
        (1, false, "deleted"),
        (2, false, "cancelled"),
        (3, false, "cancelled"),
        (4, false, "deleted"),
        (1, true, "cancelled"),
        (2, true, "deleted"),
    ] {
        open.window.invoke_open_dialog();
        (0..turns).for_each(|_| open.key(if back { Key::Backtab } else { Key::Tab }));
        open.key(Key::Return);
        assert_eq!(
            (open.popups(), open.did()),
            (0, vec![does.to_owned()]),
            "{turns} {back}"
        );
    }
}

#[test]
fn nothing_behind_a_dialog_reacts() {
    let open = Open::new();
    open.click("Word");
    let before = open.middle("Before");
    open.window.invoke_open_dialog();
    open.write("a");
    assert_eq!(open.typed("Word"), "");
    open.click_at(before, PointerEventButton::Left);
    // The click only closes the dialog, as Cancel does.
    assert_eq!((open.popups(), open.did()), (0, vec!["cancelled".to_owned()]));
    // And the keyboard is back in the field.
    open.write("b");
    assert_eq!(open.typed("Word"), "b");
}

#[test]
fn a_dialog_is_left_without_doing_anything() {
    let open = Open::new();
    for name in ["Cancel", "Close"] {
        open.window.invoke_open_dialog();
        open.click_inside(name);
        assert_eq!(
            (open.popups(), open.did()),
            (0, vec!["cancelled".to_owned()]),
            "{name}"
        );
    }
    open.window.invoke_open_dialog();
    open.key(Key::Escape);
    assert_eq!((open.popups(), open.did()), (0, vec!["cancelled".to_owned()]));
    // A click on the dialog itself isn't outside it.
    open.window.invoke_open_dialog();
    open.click_at(LogicalPosition::new(640.0, 300.0), PointerEventButton::Left);
    assert_eq!((open.popups(), open.did()), (1, vec![]));
}

#[test]
fn a_dialog_that_asks_for_something_waits_for_it() {
    let open = Open::new();
    let outside = LogicalPosition::new(5.0, 5.0);
    let field = "Type Sofá to confirm";
    open.window.invoke_open_asking();
    // Nothing typed yet: a click outside leaves it.
    open.click_at(outside, PointerEventButton::Left);
    assert_eq!((open.popups(), open.did()), (0, vec!["cancelled".to_owned()]));

    // The field starts with the keyboard, and the action is off until the name is right.
    open.window.invoke_open_asking();
    open.write("Sof");
    assert_eq!(open.piece("Delete room").accessible_enabled(), Some(false));
    open.click_inside("Delete room");
    open.click_at(outside, PointerEventButton::Left);
    assert_eq!(
        (open.popups(), open.did(), open.typed(field)),
        (1, vec![], "Sof".to_owned())
    );
    open.click_inside(field);
    open.write("á");
    // Enter in the field doesn't delete either.
    open.key(Key::Return);
    assert_eq!((open.popups(), open.did()), (1, vec![]));
    open.click_inside("Delete room");
    assert_eq!((open.popups(), open.did()), (0, vec!["deleted".to_owned()]));
}

#[test]
fn a_dialog_waits_for_the_open_menu_and_keeps_the_keyboard() {
    let open = Open::new();
    open.click("More");
    open.window.invoke_open_dialog();
    open.settle();
    assert_eq!(
        (open.popups(), open.there(MENU), open.there(DIALOG)),
        (1, false, true)
    );
    open.key(Key::Return);
    assert_eq!((open.popups(), open.did()), (0, vec!["cancelled".to_owned()]));
}

#[test]
fn a_screen_reader_is_told_what_a_dialog_asks() {
    let open = Open::new();
    open.window.invoke_open_dialog();
    let dialog = open.piece(DIALOG);
    assert_eq!(dialog.accessible_role(), Some(AccessibleRole::Groupbox));
    assert!(
        dialog
            .accessible_description()
            .unwrap()
            .contains("cannot be undone")
    );
}

#[test]
fn toasts_wait_their_turn() {
    let open = Open::new();
    open.toasts.good("Saved");
    open.toasts.good("Link copied");
    open.toasts.bad("No connection");
    // The same thing twice in a row is said once.
    open.toasts.bad("No connection");
    open.settle();
    assert_eq!(open.toast().as_deref(), Some("Saved, 2 more waiting"));
    open.wait(2.9);
    assert_eq!(open.toast().as_deref(), Some("Saved, 2 more waiting"));
    open.wait(0.2);
    assert_eq!(open.toast().as_deref(), Some("Link copied, 1 more waiting"));
    open.click("Dismiss");
    assert_eq!(open.toast().as_deref(), Some("No connection"));
    // It stays for as long as the mouse is on it; bad news then has its six seconds.
    open.point(open.middle("No connection"));
    open.wait(20.0);
    assert_eq!(open.toast().as_deref(), Some("No connection"));
    open.point(LogicalPosition::new(5.0, 5.0));
    open.wait(5.9);
    assert_eq!(open.toast().as_deref(), Some("No connection"));
    open.wait(0.2);
    assert_eq!(open.toast(), None);
}

#[test]
fn a_toast_stays_while_the_keyboard_is_on_it() {
    let open = Open::new();
    open.toasts.good("Saved");
    open.settle();
    // The × is the last thing Tab reaches, so it's the first one backwards.
    open.key(Key::Backtab);
    open.wait(20.0);
    assert_eq!(open.toast().as_deref(), Some("Saved"));
    open.key(Key::Return);
    assert_eq!(open.toast(), None);
    // The next one isn't held by the one that left.
    open.toasts.good("Link copied");
    open.wait(3.1);
    assert_eq!(open.toast(), None);
}

#[test]
fn a_toast_never_takes_the_keyboard() {
    let open = Open::new();
    open.click("Word");
    open.write("so");
    open.toasts.good("Saved");
    open.settle();
    open.write("f");
    open.click("Dismiss");
    assert_eq!(open.toast(), None);
    open.write("á");
    assert_eq!(open.typed("Word"), "sofá");
}

#[test]
fn a_toast_shows_over_a_dialog_once() {
    let open = Open::new();
    open.toasts.good("Saved");
    open.settle();
    // Under the mouse when the dialog opens over it.
    open.point(open.middle("Dismiss"));
    open.window.invoke_open_dialog();
    open.settle();
    assert_eq!(open.all("Saved").len(), 1);
    // It isn't held for ever by the mouse that was on the one before.
    open.point(LogicalPosition::new(5.0, 5.0));
    open.wait(3.1);
    assert_eq!((open.toast(), open.popups()), (None, 1));
}

#[test]
fn what_floats_fades_only_when_windows_shows_animations() {
    for (preference, fades) in [
        (MotionPreference::NoPreference, true),
        (MotionPreference::Reduced, false),
    ] {
        let seen = std::thread::spawn(move || {
            Open::new();
            i_slint_backend_testing::set_motion_preference(preference);
            // The preference counts for a window opened after it's known.
            let open = Open::new();
            let shown = |name: &str| {
                let found = ElementQuery::from_root(&open.window)
                    .match_inherits(name)
                    .find_all();
                found.first().map(ElementHandle::computed_opacity).unwrap()
            };
            open.click("More");
            let menu = shown("Panel");
            open.wait(0.2);
            let menu_after = shown("Panel");
            open.key(Key::Escape);
            open.window.invoke_open_dialog();
            let dialog = shown("FadesIn");
            open.wait(0.2);
            (menu, menu_after, dialog, shown("FadesIn"))
        });
        let (menu, menu_after, dialog, dialog_after) = seen.join().unwrap();
        assert_eq!((menu_after, dialog_after), (1.0, 1.0));
        assert_eq!((menu < 1.0, dialog < 1.0), (fades, fades), "{preference:?}");
    }
}
