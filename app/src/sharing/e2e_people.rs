//! Sharing, as each person would try it: with the keyboard, changing their mind, and with things that go away midway.
use super::*;
use crate::{
    BigStream, Moving, RailRoom, RoomPerson, RoomStand, Showing, StageSays, TileAt, Watching,
    rooms::tests::press,
};
use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::{
    LogicalPosition, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use xove_share::Window;

struct There {
    window: AppWindow,
    desk: Rc<Desk>,
    asked: mpsc::UnboundedReceiver<Ask>,
}

impl There {
    /// Alone in a room, with a list that's never this PC's.
    fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
        window.set_showing(Showing::App);
        window.set_open_room(RailRoom {
            code: "SOFA".into(),
            name: "Sofá".into(),
            ..Default::default()
        });
        window.set_open("SOFA".into());
        let watching = Watching::get(&window);
        watching.set_stand(RoomStand::Inside);
        watching.set_says(StageSays::Start);
        watching.set_me(RoomPerson {
            code: "ME".into(),
            ..Default::default()
        });
        watching.on_tile(|_, width, height, _, _, _, _| TileAt {
            x: 0.0,
            y: 0.0,
            width,
            height,
        });
        let (asks, asked) = mpsc::unbounded_channel();
        let desk = Rc::new(Desk {
            asks,
            file: None,
            windows: Rc::default(),
            screens: Rc::default(),
            seen: RefCell::default(),
            look: RefCell::default(),
            turn: Cell::default(),
        });
        desk.listen(&window);
        let sharing = Sharing::get(&window);
        sharing.on_opened(|| {});
        sharing.set_can(true);
        window.show().unwrap();
        settle();
        Self { window, desk, asked }
    }

    fn lists(&self, count: isize) {
        let one = |number| Window {
            id: WindowId(number),
            title: format!("Window {number}"),
            program: String::new(),
        };
        self.desk
            .saw(&self.window, Seen::List((1..=count).map(one).collect(), vec![]));
        settle();
    }

    fn says(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    fn find(&self, name: &str) -> Option<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.window, name).next()
    }

    fn click(&self, name: &str) {
        let piece = self.find(name).expect(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        let button = PointerEventButton::Left;
        let window = self.window.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    fn key(&self, key: Key) {
        let text: SharedString = key.into();
        let window = self.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        settle();
    }

    fn chosen(&self) -> SharedString {
        Sharing::get(&self.window).get_chosen()
    }

    /// Whose screen is alone on the stage.
    fn stage(&self, whose: &str) {
        let watching = Watching::get(&self.window);
        let stream = BigStream {
            id: format!("{whose} screen").into(),
            code: whose.into(),
            ..Default::default()
        };
        watching.set_any(true);
        watching.set_count(1);
        watching.set_says(StageSays::Nothing);
        watching.set_big(ModelRc::new(VecModel::from(vec![stream])));
        watching.set_big_moving(ModelRc::new(VecModel::from(vec![Moving::default()])));
        settle();
    }
}

fn settle() {
    (0..40).for_each(|_| mock_elapsed_time(Duration::from_millis(20)));
}

#[test]
fn whoever_changes_their_mind_shares_nothing() {
    let mut there = There::new();
    for way in ["Cancel", "Close", "Escape"] {
        press(&there.window, "Share my screen");
        settle();
        there.lists(3);
        there.click("Window 2");
        settle();
        if way == "Escape" {
            there.key(Key::Escape);
        } else {
            // The window has a Close of its own, before the picker's.
            let last = ElementHandle::find_by_accessible_label(&there.window, way).last();
            last.expect(way).invoke_accessible_default_action();
            settle();
        }
        assert!(!there.says("What to share"), "{way}");
        assert!(there.asked.try_recv().is_err(), "{way}");
    }
}

#[test]
fn two_quick_clicks_on_share_share_once() {
    let mut there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(2);
    there.click("Window 1");
    settle();
    there.click("Share");
    if there.says("Share") {
        there.click("Share");
    }
    settle();
    assert!(matches!(
        there.asked.try_recv(),
        Ok(Ask::Share(Source::Window(WindowId(1)), _))
    ));
    assert!(there.asked.try_recv().is_err());
}

#[test]
fn the_picker_closes_when_the_room_goes_and_asks_for_nothing() {
    let mut there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(2);
    there.click("Window 1");
    Sharing::get(&there.window).set_can(false);
    settle();
    assert!(!there.says("What to share") && there.asked.try_recv().is_err());
}

#[test]
fn a_new_window_while_i_choose_moves_nothing_and_keeps_my_choice() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(3);
    there.click("Window 2");
    let before = there.find("Window 2").unwrap().absolute_position();
    there.lists(4);
    assert_eq!(there.chosen(), "w2");
    assert_eq!(there.find("Window 2").unwrap().absolute_position(), before);
}

#[test]
fn without_a_window_open_it_says_so_and_nothing_can_be_shared() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(0);
    assert_eq!(there.find("Share").unwrap().accessible_enabled(), Some(false));
    press(&there.window, "Screens");
    settle();
    assert_eq!(there.find("Share").unwrap().accessible_enabled(), Some(false));
}

#[test]
fn while_it_starts_nothing_asks_for_it_again() {
    let there = There::new();
    show(&there.window, Stand::Starting);
    settle();
    for name in ["Starting", "Share my screen"] {
        assert_eq!(
            there.find(name).unwrap().accessible_enabled(),
            Some(false),
            "{name}"
        );
    }
}

/// The picker, for what's shared already.
fn changes(there: &There) {
    press(&there.window, "Your share, menu");
    settle();
    press(&there.window, "Change what you share…");
    settle();
}

#[test]
fn a_change_i_cancelled_isnt_there_the_next_time() {
    let there = There::new();
    let live = Choice::default();
    show(&there.window, Stand::Live(Source::Window(WindowId(1)), live));
    settle();
    changes(&there);
    there.lists(2);
    let other = if live.quality == Quality::Half {
        "1080p"
    } else {
        "720p"
    };
    press(&there.window, other);
    settle();
    press(&there.window, "Cancel");
    settle();
    changes(&there);
    assert_eq!(chosen(&there.window), live);
}

#[test]
fn i_can_stop_sharing_while_someone_else_is_on_the_stage() {
    let there = There::new();
    show(
        &there.window,
        Stand::Live(Source::Window(WindowId(1)), Choice::default()),
    );
    there.stage("BIA");
    assert!(!there.says("Stop sharing"));
    press(&there.window, "Your share, menu");
    settle();
    let stopped = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = stopped.clone();
    Sharing::get(&there.window).on_stop(move || count.set(count.get() + 1));
    press(&there.window, "Stop sharing");
    settle();
    assert_eq!(stopped.get(), 1);
    assert!(!there.says("Stop sharing"), "the menu is gone");
}

#[test]
fn my_shares_menu_goes_when_it_ends_by_itself() {
    let there = There::new();
    show(
        &there.window,
        Stand::Live(Source::Window(WindowId(1)), Choice::default()),
    );
    settle();
    press(&there.window, "Your share, menu");
    settle();
    assert!(there.says("Stop sharing") && there.says("Change what you share…"));
    show(&there.window, Stand::Not);
    settle();
    assert!(!there.says("Change what you share…") && there.says("Share my screen"));
}

#[test]
fn the_arrows_go_from_one_window_to_the_next() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(6);
    there.click("Window 1");
    settle();
    there.key(Key::RightArrow);
    assert_eq!(there.chosen(), "w2");
}

#[test]
fn the_arrows_reach_every_window_and_tab_leaves_them() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(50);
    there.click("Window 1");
    settle();
    let goes = |key: Key, to: &str| {
        there.key(key);
        assert_eq!(there.chosen(), to);
    };
    goes(Key::LeftArrow, "w1");
    goes(Key::UpArrow, "w1");
    goes(Key::DownArrow, "w4");
    goes(Key::RightArrow, "w5");
    goes(Key::UpArrow, "w2");
    goes(Key::End, "w50");
    goes(Key::RightArrow, "w50");
    // Three in a row, and only two in the last one.
    goes(Key::UpArrow, "w47");
    goes(Key::RightArrow, "w48");
    goes(Key::DownArrow, "w50");
    let (last, share) = (there.find("Window 50").unwrap(), there.find("Share").unwrap());
    let foot = last.absolute_position().y + last.size().height;
    assert!(foot < share.absolute_position().y, "it came into sight");
    // One goes, further up: the arrows go on from where they are.
    let without = |gone: isize| {
        let mut all: Vec<_> = (1..=50).filter(|at| *at != gone).collect();
        all.sort_unstable();
        all
    };
    let one = |number| Window {
        id: WindowId(number),
        title: format!("Window {number}"),
        program: String::new(),
    };
    let all = without(3).into_iter().map(one).collect();
    there.desk.saw(&there.window, Seen::List(all, vec![]));
    settle();
    goes(Key::LeftArrow, "w49");
    goes(Key::Home, "w1");

    // What comes after the list is the quality.
    there.key(Key::Tab);
    there.key(Key::RightArrow);
    assert_eq!(there.chosen(), "w1");
    assert_eq!(Sharing::get(&there.window).get_quality(), 1);
    // And back, to what's chosen and nothing else.
    there.key(Key::Backtab);
    there.key(Key::RightArrow);
    assert_eq!(there.chosen(), "w2");
}

#[test]
fn a_window_that_closes_gives_the_keyboard_to_the_one_now_at_its_place() {
    let there = There::new();
    let left = |numbers: &[isize]| {
        let one = |number: &isize| Window {
            id: WindowId(*number),
            title: format!("Window {number}"),
            program: String::new(),
        };
        let all = numbers.iter().map(one).collect();
        there.desk.saw(&there.window, Seen::List(all, vec![]));
        settle();
    };
    press(&there.window, "Share my screen");
    settle();
    there.lists(6);
    there.click("Window 3");
    settle();
    // One before it, and it at once.
    left(&[2, 4, 5, 6]);
    assert_eq!(there.chosen(), "", "nothing is chosen for me");
    there.key(Key::Space);
    assert_eq!(there.chosen(), "w5", "the third one now");
    // The last one goes, and another comes in the same moment.
    there.key(Key::End);
    left(&[2, 4, 5, 7]);
    assert_eq!(there.chosen(), "");
    there.key(Key::LeftArrow);
    assert_eq!(there.chosen(), "w5");
    // None is left: the keyboard is at Windows and Screens.
    left(&[]);
    there.key(Key::RightArrow);
    assert_eq!(Sharing::get(&there.window).get_part(), 1);
    there.key(Key::LeftArrow);
    // One that closes without having the keyboard takes it from nobody.
    left(&[2, 4]);
    left(&[4]);
    there.key(Key::RightArrow);
    assert_eq!(Sharing::get(&there.window).get_part(), 1);
    there.key(Key::LeftArrow);
    there.click("Window 4");
    left(&[2]);
    there.key(Key::Escape);
    assert!(!there.says("What to share"), "Escape still closes it");
}

#[test]
fn the_keyboard_reaches_the_first_window_when_none_is_chosen() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(6);
    press(&there.window, "Windows");
    let choices = there.find("Windows").unwrap();
    let (at, size) = (choices.absolute_position(), choices.size());
    let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
    let button = PointerEventButton::Left;
    there
        .window
        .window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    there
        .window
        .window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    there.key(Key::Tab);
    assert_eq!(there.chosen(), "", "reaching it chooses nothing");
    there.key(Key::Space);
    assert_eq!(there.chosen(), "w1");
    there.key(Key::DownArrow);
    assert_eq!(there.chosen(), "w4");
}
