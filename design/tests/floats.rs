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
        // What moves gets there at once: only the tests about moving need to see it on its way.
        Self::moving(MotionPreference::Reduced)
    }

    fn moving(preference: MotionPreference) -> Self {
        // Once for each thread, and a test can open more than one window.
        thread_local!(static READY: () = i_slint_backend_testing::init_no_event_loop());
        READY.with(|()| ());
        // It counts for a window opened after it's known.
        i_slint_backend_testing::set_motion_preference(preference);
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
        (0..6).for_each(|_| mock_elapsed_time(Duration::ZERO));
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

    /// Where the panel of what's open begins, and its size.
    fn panel(&self, name: &str) -> (f32, f32, f32, f32) {
        let popups = WindowInner::from_pub(self.window.window()).active_popups();
        // Slint gives the place of what's inside from where the popup begins: the window's corner.
        let corner = popups.last().map(|popup| match &popup.location {
            PopupWindowLocation::ChildWindow(at) => (at.x, at.y),
            PopupWindowLocation::TopLevel(_) => panic!("a window of its own"),
        });
        assert_eq!(corner, Some((0.0, 0.0)));
        let panel = self.piece(name);
        let (at, size) = (panel.absolute_position(), panel.size());
        (at.x, at.y, size.width, size.height)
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

    fn click_at(&self, position: LogicalPosition, button: PointerEventButton) {
        self.point(position);
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn click(&self, name: &str) {
        self.click_at(self.middle(name), PointerEventButton::Left);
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
                let (left, top, wide, tall) = open.panel(MENU);
                let case =
                    format!("{width} × {height}, {opens_at:?} {x}, {y}: {left}, {top}, {wide} × {tall}");
                assert!(tall > 200.0, "{case}");
                assert!(
                    left >= 0.0 && top >= 0.0 && left + wide <= width && top + tall <= height,
                    "{case}"
                );
                // And it doesn't cover what opened it.
                let apart = left >= x + 100.0 || left + wide <= x || top >= y + 40.0 || top + tall <= y;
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
    let (x, y, ..) = open.panel("Here");
    assert_eq!((x, y), (700.0, 300.0));
    open.click("Do it here");
    assert_eq!((open.did(), open.popups()), (vec!["here".to_owned()], 0));

    open.click_at(LogicalPosition::new(1275.0, 715.0), right);
    let (x, y, wide, tall) = open.panel("Here");
    assert_eq!((x + wide, y + tall), (1272.0, 712.0), "never on the edge");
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
    open.click("Not now");
    assert_eq!((open.popups(), open.did()), (1, vec![]), "it's off");
    // A toggle changes, and the menu stays.
    assert_eq!(open.piece("Stage glow").accessible_checked(), Some(true));
    open.click("Stage glow");
    assert_eq!((open.popups(), open.did()), (1, vec!["glow".to_owned()]));
    assert_eq!(open.piece("Stage glow").accessible_checked(), Some(false));
    open.click("Copy text");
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
        ("Stage glow", "Colours around it", true),
        ("Delete", "", true),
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
    open.click("Select all");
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
    open.click("Paste");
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
        open.click(name);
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
    open.click("Delete room");
    open.click_at(outside, PointerEventButton::Left);
    assert_eq!(
        (open.popups(), open.did(), open.typed(field)),
        (1, vec![], "Sof".to_owned())
    );
    open.click(field);
    open.write("á");
    // Enter in the field doesn't delete either.
    open.key(Key::Return);
    assert_eq!((open.popups(), open.did()), (1, vec![]));
    open.click("Delete room");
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
fn an_open_dialog_follows_the_window_in_the_same_moment() {
    let open = Open::new();
    open.window.invoke_open_dialog();
    open.settle();
    for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0), (900.0, 500.0)] {
        let size = LogicalSize::new(width, height);
        open.window.window().set_size(size);
        open.window.window().dispatch_event(WindowEvent::Resized { size });
        // Before any time goes by: a picture later it would already lag behind the window's edge.
        let (x, y, wide, tall) = open.panel(DIALOG);
        let middle = (x + wide / 2.0, y + tall / 2.0);
        assert_eq!(middle, (width / 2.0, height / 2.0), "{width}");
        open.settle();
        // What was outside before is the dialog's outside now.
        open.click_at(
            LogicalPosition::new(width - 5.0, height - 5.0),
            PointerEventButton::Left,
        );
        assert_eq!((open.popups(), open.did()), (0, vec!["cancelled".to_owned()]));
        open.window.invoke_open_dialog();
        open.settle();
    }
}

#[test]
fn a_dialog_keeps_its_distance_from_a_narrow_windows_edges() {
    let open = Open::new();
    open.size(400.0, 720.0);
    open.window.invoke_open_dialog();
    open.settle();
    let (x, _, wide, _) = open.panel(DIALOG);
    assert_eq!((x, wide), (24.0, 352.0));
}

#[test]
fn a_screen_reader_is_told_what_a_dialog_asks() {
    let open = Open::new();
    open.window.invoke_open_dialog();
    let dialog = open.piece(DIALOG);
    assert_eq!(dialog.accessible_role(), Some(AccessibleRole::Groupbox));
    // On its own, so it's said when the dialog opens.
    let effect = "Its chat, events, roles and invites are deleted for everyone. This can't be undone.";
    assert_eq!(open.piece(effect).accessible_role(), Some(AccessibleRole::Text));
    // The room's square is beside its name: it isn't one more thing to hear.
    let square = ElementQuery::from_root(&open.window)
        .match_inherits("Initials")
        .find_first()
        .unwrap();
    assert_eq!(square.accessible_role(), Some(AccessibleRole::None));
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
    // A note is as quick as good news.
    open.toasts.note("Rafa joined the room");
    open.settle();
    open.wait(2.9);
    assert_eq!(open.toast().as_deref(), Some("Rafa joined the room"));
    open.wait(0.2);
    assert_eq!(open.toast(), None);
    // A warning takes as long to read as bad news.
    open.toasts.warning("Your mic is off");
    open.wait(5.9);
    assert_eq!(open.toast().as_deref(), Some("Your mic is off"));
    open.wait(0.2);
    assert_eq!(open.toast(), None);
}

/// Each toast of the pile, from the back to the front: where its top is, how wide it is, and how much it shows.
fn pile(open: &Open) -> Vec<(f32, f32, f32)> {
    let cards = ElementQuery::from_root(&open.window)
        .match_inherits("Card")
        .find_all();
    let all = cards.iter().map(|card| {
        (
            card.absolute_position().y,
            card.size().width,
            card.computed_opacity(),
        )
    });
    all.collect()
}

#[test]
fn the_ones_waiting_show_behind_the_toast_and_at_most_two() {
    let open = Open::new();
    let front = 720.0 - 28.0 - 52.0;
    let places = [(front - 20.0, 224.0), (front - 10.0, 252.0), (front, 280.0)];
    for (text, shown) in [("one", 1), ("two", 2), ("three", 3), ("four", 3)] {
        open.toasts.good(text);
        open.settle();
        let seen: Vec<_> = pile(&open)
            .into_iter()
            .filter(|(.., opacity)| *opacity > 0.0)
            .map(|(top, width, _)| (top, width))
            .collect();
        assert_eq!(seen, places[3 - shown..], "{text}");
    }
    // The one that leaves is taken away once it's gone.
    open.click("Dismiss");
    open.wait(0.4);
    assert_eq!(pile(&open).len(), 3);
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

/// The values something goes through in the next half second.
fn on_its_way<T: PartialEq>(open: &Open, value: impl Fn(&Open) -> T) -> Vec<T> {
    let mut seen = vec![value(open)];
    for _ in 0..50 {
        open.wait(0.01);
        let now = value(open);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    seen
}

/// How much the panel on top shows, or nothing when none is open.
fn shown(open: &Open) -> Option<f32> {
    let panels = ElementQuery::from_root(&open.window)
        .match_inherits("Panel")
        .find_all();
    panels.last().map(ElementHandle::computed_opacity)
}

fn only_goes(up: bool, values: &[f32]) -> bool {
    values.len() > 4 && values.windows(2).all(|two| (two[0] < two[1]) == up)
}

#[test]
fn a_menu_and_a_dialog_arrive_and_leave() {
    let open = Open::moving(MotionPreference::NoPreference);
    open.click("More");
    let arriving: Vec<f32> = on_its_way(&open, shown).into_iter().flatten().collect();
    assert!(
        only_goes(true, &arriving) && arriving.last() == Some(&1.0),
        "{arriving:?}"
    );
    // What was chosen happens at once, while the menu leaves; then the dialog arrives.
    open.click("Copy text");
    assert_eq!(open.did(), ["copy"]);
    let leaving = on_its_way(&open, shown);
    assert_eq!(leaving.last(), Some(&None));
    let leaving: Vec<f32> = leaving.into_iter().flatten().collect();
    assert!(only_goes(false, &leaving), "{leaving:?}");

    open.window.invoke_open_dialog();
    let arriving: Vec<f32> = on_its_way(&open, shown).into_iter().flatten().collect();
    assert!(
        only_goes(true, &arriving) && arriving.last() == Some(&1.0),
        "{arriving:?}"
    );
    // Twice on the way out counts once.
    open.key(Key::Escape);
    open.key(Key::Return);
    open.wait(0.3);
    assert_eq!((open.did(), open.popups()), (vec!["cancelled".to_owned()], 0));
}

#[test]
fn the_highlight_goes_from_one_row_to_the_next() {
    let open = Open::moving(MotionPreference::NoPreference);
    let mark = |open: &Open| {
        let marks = ElementQuery::from_root(&open.window)
            .match_inherits("Mark")
            .find_all();
        let mark = marks.last().unwrap();
        (
            mark.absolute_position().x,
            mark.absolute_position().y,
            mark.size(),
        )
    };
    let row = |name: &str| {
        let row = open.piece(name);
        (row.absolute_position().x, row.absolute_position().y, row.size())
    };
    open.menu_with_the_keyboard();
    open.wait(0.5);
    // The first time, it's there from the beginning.
    assert_eq!(mark(&open), row("Copy text"));
    open.key(Key::DownArrow);
    let way = on_its_way(&open, mark);
    assert!(way.len() > 4, "{way:?}");
    assert_eq!(way.last(), Some(&row("Auto")));
}

#[test]
fn the_next_toast_comes_to_the_front() {
    let open = Open::moving(MotionPreference::NoPreference);
    open.toasts.good("Saved");
    let alone = on_its_way(&open, |open| pile(open)[0]);
    let first: Vec<f32> = alone.iter().map(|(.., opacity)| *opacity).collect();
    assert!(only_goes(true, &first), "it arrives: {first:?}");
    open.toasts.good("Link copied");
    open.wait(0.5);
    open.click("Dismiss");
    // From the back: the next one, then the one that leaves.
    let tops: Vec<f32> = on_its_way(&open, |open| pile(open)[0].0);
    assert!(only_goes(true, &tops), "it comes forward: {tops:?}");
    assert_eq!((pile(&open).len(), pile(&open)[0]), (1, *alone.last().unwrap()));
}

#[test]
fn the_close_of_a_toast_leaves_with_it() {
    let open = Open::moving(MotionPreference::NoPreference);
    open.toasts.good("Saved");
    // It arrives.
    on_its_way(&open, pile);
    let tops = |kind: &str| -> Vec<f32> {
        let found = ElementQuery::from_root(&open.window)
            .match_inherits(kind)
            .find_all();
        found.iter().map(|one| one.absolute_position().y).collect()
    };
    let (card, close) = (tops("Card"), tops("DismissShape"));
    let inside = close[0] - card[0];
    open.click("Dismiss");
    let mut sunk = 0.0;
    for _ in 0..20 {
        open.wait(0.01);
        let (panel_now, cross_now) = (tops("Card"), tops("DismissShape"));
        assert_eq!((panel_now.len(), cross_now.len()), (1, 1));
        assert!((cross_now[0] - panel_now[0] - inside).abs() < 0.01);
        sunk = panel_now[0] - card[0];
    }
    assert!(sunk > 10.0, "{sunk}");
}

#[test]
fn a_toast_already_there_doesnt_arrive_again_over_a_dialog() {
    let open = Open::moving(MotionPreference::NoPreference);
    open.toasts.good("Saved");
    let before = on_its_way(&open, pile).pop().unwrap();
    open.window.invoke_open_dialog();
    open.settle();
    assert_eq!(pile(&open), before);
}

#[test]
fn nothing_moves_when_windows_shows_no_animations() {
    let open = Open::new();
    open.click("More");
    assert_eq!(on_its_way(&open, shown), [Some(1.0)]);
    open.key(Key::Escape);
    assert_eq!(on_its_way(&open, shown), [None]);
    open.window.invoke_open_dialog();
    open.settle();
    assert_eq!(on_its_way(&open, shown), [Some(1.0)]);
    open.toasts.good("Saved");
    open.settle();
    assert_eq!(on_its_way(&open, pile).len(), 1);
}

#[test]
fn a_menu_whose_piece_goes_away_doesnt_keep_the_next_ones_from_opening() {
    for next in ["More", "dialog"] {
        let open = Open::new();
        open.window.set_with_row(true);
        open.settle();
        open.click("Row");
        assert_eq!(open.popups(), 1);
        open.window.set_with_row(false);
        open.settle();
        assert_eq!(open.popups(), 0);
        if next == "dialog" {
            open.window.invoke_open_dialog();
        } else {
            open.click(next);
        }
        open.settle();
        open.wait(0.3);
        open.settle();
        assert_eq!(open.popups(), 1, "{next}");
    }
}

#[test]
fn a_field_that_appears_behind_a_dialog_doesnt_take_the_keyboard() {
    let open = Open::new();
    open.window.invoke_open_dialog();
    open.settle();
    open.window.set_late(true);
    open.settle();
    open.write("hello");
    assert_eq!(open.typed("Late"), "");
    open.key(Key::Return);
    assert_eq!(open.did(), ["cancelled"]);
}

#[test]
fn what_opens_and_closes_in_the_same_moment_leaves_nothing_behind() {
    for preference in [MotionPreference::NoPreference, MotionPreference::Reduced] {
        let open = Open::moving(preference);
        open.window.invoke_open_and_close();
        open.wait(0.5);
        open.click("Before");
        assert_eq!((open.popups(), open.did()), (0, vec!["before".to_owned()]));
    }
}

#[test]
fn a_click_outside_leaves_no_outline_even_after_the_arrows() {
    let open = Open::new();
    let outlines = || {
        let rings = ElementQuery::from_root(&open.window)
            .match_inherits("Ring")
            .find_all();
        rings.len()
    };
    open.click("More");
    open.key(Key::DownArrow);
    open.click_at(LogicalPosition::new(5.0, 700.0), PointerEventButton::Left);
    assert_eq!((open.popups(), outlines()), (0, 0));
    // A key that does nothing there isn't moving with the keyboard.
    open.click("More");
    open.key(Key::Shift);
    open.key(Key::Escape);
    assert_eq!((open.popups(), outlines()), (0, 0));
    open.window.invoke_open_dialog();
    open.settle();
    open.key(Key::Tab);
    assert_eq!(outlines(), 1);
    open.click_at(LogicalPosition::new(5.0, 700.0), PointerEventButton::Left);
    assert_eq!((open.popups(), outlines()), (0, 0));
}

#[test]
fn a_second_dialog_waits_for_the_first() {
    let open = Open::new();
    open.window.invoke_open_asking();
    open.settle();
    open.write("So");
    open.window.invoke_open_dialog();
    open.window.invoke_open_asking();
    open.settle();
    assert_eq!(open.popups(), 1);
    // What was typed in the first is still safe from a click outside.
    open.click_at(LogicalPosition::new(5.0, 700.0), PointerEventButton::Left);
    assert_eq!(open.typed("Type Sofá to confirm"), "So");
    open.key(Key::Escape);
    open.settle();
    assert!(open.there("Delete Sofá?") && open.popups() == 1);
}

#[test]
fn of_many_menus_asked_for_at_once_only_the_last_opens() {
    for preference in [MotionPreference::NoPreference, MotionPreference::Reduced] {
        let open = Open::moving(preference);
        open.window.invoke_open_three();
        open.settle();
        open.wait(0.3);
        open.wait(0.3);
        assert!(open.there("Here") && open.popups() == 1);
        open.key(Key::Escape);
        open.wait(0.2);
        open.wait(0.4);
        assert_eq!(open.popups(), 0);
    }
}

#[test]
fn toasts_dismissed_one_right_after_the_other_stay_the_same_ones() {
    let open = Open::new();
    for text in ["one", "two", "three"] {
        open.toasts.good(text);
    }
    open.settle();
    open.click("Dismiss");
    open.click("Dismiss");
    assert_eq!(pile(&open).len(), 3);
    open.wait(0.4);
    assert_eq!(pile(&open).len(), 1);
}

#[test]
fn the_same_message_again_has_its_whole_time() {
    let open = Open::new();
    open.toasts.bad("No connection");
    // The view of the toasts starts the time when it appears.
    open.settle();
    open.wait(5.0);
    open.toasts.bad("No connection");
    open.wait(5.0);
    assert_eq!(open.toast().as_deref(), Some("No connection"));
    open.wait(1.1);
    assert_eq!(open.toast(), None);
}

#[test]
fn a_field_that_goes_off_closes_its_menu() {
    let open = Open::new();
    open.right_click("Word");
    assert_eq!(open.popups(), 1);
    open.window.set_field_off(true);
    open.settle();
    assert_eq!(open.popups(), 0);
}

#[test]
fn what_is_dictated_in_a_dialog_is_as_safe_as_what_is_typed() {
    let open = Open::new();
    open.window.invoke_open_asking();
    open.settle();
    open.piece("Type Sofá to confirm").set_accessible_value("So");
    open.click_at(LogicalPosition::new(5.0, 700.0), PointerEventButton::Left);
    assert_eq!(open.popups(), 1);
}
