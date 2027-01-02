//! Sharing, as each person would try it: with the keyboard, changing their mind, and with things that go away midway.
use super::*;
use crate::{
    BigStream, Moving, RailRoom, RoomPerson, RoomStand, Showing, StageSays, TileAt, Watching,
    room::tests::held, rooms::tests::press,
};
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference};
use slint::{
    LogicalPosition, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use xove_share::Window;

pub(super) struct There {
    pub window: AppWindow,
    pub desk: Rc<Desk>,
    pub asked: mpsc::UnboundedReceiver<Ask>,
}

impl There {
    /// Alone in a room, with a list that's never this PC's.
    pub fn new() -> Self {
        i_slint_backend_testing::init_no_event_loop();
        Self::opened()
    }

    pub fn moving(motion: MotionPreference) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(motion);
        Self::opened()
    }

    pub fn opened() -> Self {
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
        watching.on_tile(|_, width, height, _, _| TileAt {
            x: 0.0,
            y: 0.0,
            width,
            height,
        });
        let (asks, asked) = mpsc::unbounded_channel();
        let desk = Rc::new(Desk::new(
            Rc::new(Gate::of_a_test()),
            watch::channel(Now::default()).1,
            asks,
            None,
            Arc::new(|| None),
        ));
        desk.listen(&window);
        let sharing = Sharing::get(&window);
        sharing.on_opened(|| {});
        sharing.set_can(true);
        window.show().unwrap();
        settle();
        Self { window, desk, asked }
    }

    pub fn lists(&self, count: isize) {
        let one = |number| Window {
            id: WindowId(number),
            title: format!("Window {number}"),
            program: String::new(),
        };
        self.desk
            .saw(&self.window, Seen::List((1..=count).map(one).collect(), vec![]));
        settle();
    }

    pub fn says(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    pub fn find(&self, name: &str) -> Option<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.window, name).next()
    }

    pub fn click(&self, name: &str) {
        let piece = self.find(name).expect(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        let button = PointerEventButton::Left;
        let window = self.window.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    pub fn key(&self, key: Key) {
        let text: SharedString = key.into();
        let window = self.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        settle();
    }

    pub fn chosen(&self) -> SharedString {
        Sharing::get(&self.window).get_chosen()
    }

    /// Whose screen is alone on the stage.
    pub fn stage(&self, whose: &str) {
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

pub(super) fn settle() {
    (0..40).for_each(|_| mock_elapsed_time(Duration::from_millis(20)));
}

#[test]
fn whoever_changes_their_mind_shares_nothing() {
    let mut there = There::new();
    for way in ["Close", "Escape"] {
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
        Ok(Ask::Share(press, _)) if press.what().source == Source::Window(WindowId(1))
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
    show(&there.window, &Stand::Starting);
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
    press(&there.window, "Change source");
    settle();
}

#[test]
fn a_change_i_cancelled_isnt_there_the_next_time() {
    let there = There::new();
    let live = Choice::default();
    show(
        &there.window,
        &Stand::Live(Source::Window(WindowId(1)), live, Sound::default()),
    );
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
    there.key(Key::Escape);
    changes(&there);
    assert_eq!(chosen(&there.window), live);
}

#[test]
fn i_can_stop_sharing_while_someone_else_is_on_the_stage() {
    let there = There::new();
    show(
        &there.window,
        &Stand::Live(Source::Window(WindowId(1)), Choice::default(), Sound::default()),
    );
    there.stage("BIA");
    assert!(!there.says("Stop sharing"));
    let mine = held(&there.window, "PeopleColumn", "Your share, menu").unwrap();
    mine.invoke_accessible_default_action();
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
        &Stand::Live(Source::Window(WindowId(1)), Choice::default(), Sound::default()),
    );
    settle();
    press(&there.window, "Your share, menu");
    settle();
    assert!(there.says("Stop sharing") && there.says("Change source"));
    show(&there.window, &Stand::Not);
    settle();
    assert!(!there.says("Change source") && there.says("Share my screen"));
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
    // Home's preview comes first.
    (0..2).for_each(|_| there.key(Key::Tab));
    assert_eq!(there.chosen(), "", "reaching it chooses nothing");
    there.key(Key::Space);
    assert_eq!(there.chosen(), "w1");
    there.key(Key::DownArrow);
    assert_eq!(there.chosen(), "w4");
}

impl There {
    pub fn size(&self, width: f32, height: f32) {
        let size = slint::LogicalSize::new(width, height);
        self.window.window().set_size(size);
        self.window.window().dispatch_event(WindowEvent::Resized { size });
    }

    /// The picker's edges: left, top, right and bottom. The stage's button has the same name, and comes first.
    fn picker(&self) -> [f32; 4] {
        let all = ElementHandle::find_by_accessible_label(&self.window, "Share my screen");
        edges(&all.last().unwrap())
    }
}

pub(super) fn edges(piece: &ElementHandle) -> [f32; 4] {
    let (at, size) = (piece.absolute_position(), piece.size());
    [at.x, at.y, at.x + size.width, at.y + size.height]
}

/// Everything in it that's always there, inside its edges and with the cards between the two choices.
fn is_whole(there: &There, width: f32, height: f32) {
    const AROUND: f32 = 24.0;
    let size = format!("{width} x {height}");
    let [left, top, right, foot] = there.picker();
    assert!(
        left >= AROUND && right <= width - AROUND,
        "{size}: {left} {right}"
    );
    assert!(top >= AROUND && foot <= height - AROUND, "{size}: {top} {foot}");
    let last = |name: &str| {
        let all = ElementHandle::find_by_accessible_label(&there.window, name);
        edges(&all.last().unwrap_or_else(|| panic!("{size}: no {name}")))
    };
    for name in [
        "Close", "Windows", "Screens", "1080p", "720p", "60 fps", "Sharp", "Share",
    ] {
        let [x, y, x_end, y_end] = last(name);
        assert!(
            x > left && y > top && x_end < right && y_end < foot,
            "{size}: {name}"
        );
    }
    let chosen = there.chosen().replace('w', "Window ");
    let [_, card, _, card_foot] = last(&chosen);
    let (from, to) = (last("Windows")[3], last("1080p")[1]);
    assert!(
        card > from && card_foot < to,
        "{size}: {chosen} at {card} {card_foot}, of {from} {to}"
    );
}

#[test]
fn the_picker_fits_a_small_window_and_only_its_cards_scroll() {
    // Less than 720 for a taskbar; a full HD screen at 200%, less its own; and one on its side at 150%.
    let there = There::new();
    for (width, height) in [(1280.0, 720.0), (1280.0, 672.0), (960.0, 492.0), (720.0, 1232.0)] {
        there.size(width, height);
        settle();
        press(&there.window, "Share my screen");
        settle();
        there.lists(20);
        there.click("Window 1");
        settle();
        is_whole(&there, width, height);
        let before = there.picker();
        there.key(Key::End);
        assert_eq!(there.chosen(), "w20");
        is_whole(&there, width, height);
        assert_eq!(there.picker(), before, "only the cards moved");
        there.key(Key::Escape);
    }
}

#[test]
fn the_open_picker_follows_a_window_that_changes_size() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(20);
    there.click("Window 1");
    settle();
    let tall = |[_, top, _, foot]: [f32; 4]| foot - top;
    let whole = tall(there.picker());
    there.size(960.0, 492.0);
    // In the same moment, and not a picture later.
    let [left, top, right, foot] = there.picker();
    assert_eq!((left + right, top + foot), (960.0, 492.0));
    settle();
    is_whole(&there, 960.0, 492.0);
    there.size(1920.0, 1080.0);
    settle();
    is_whole(&there, 1920.0, 1080.0);
    assert!(tall(there.picker()) >= whole, "it has its height back");
}

const ENDED: &str = "Your share ended";

/// The last of that name: the window behind has some of its own.
fn press_last(there: &There, name: &str) {
    let all = ElementHandle::find_by_accessible_label(&there.window, name);
    all.last().expect(name).invoke_accessible_default_action();
    settle();
}

#[test]
fn a_share_that_a_crash_ended_is_said_once_i_can_share_and_only_i_start_it_again() {
    shares_again(MotionPreference::NoPreference);
}

#[test]
fn a_share_that_a_crash_ended_is_said_the_same_where_nothing_moves() {
    shares_again(MotionPreference::Reduced);
}

fn shares_again(motion: MotionPreference) {
    let mut there = There::moving(motion);
    let sharing = Sharing::get(&there.window);
    sharing.set_can(false);
    sharing.set_ended(true);
    settle();
    assert!(!there.says(ENDED), "its button couldn't work yet");
    sharing.set_can(true);
    settle();
    assert!(there.says(ENDED) && !there.says("What to share"));
    press_last(&there, "Share my screen");
    assert!(!there.says(ENDED) && there.says("What to share"));
    assert!(there.asked.try_recv().is_err(), "nothing starts by itself");
    there.key(Key::Escape);
    sharing.set_can(false);
    settle();
    sharing.set_can(true);
    settle();
    assert!(!there.says(ENDED), "once");
}

#[test]
fn an_open_picker_closes_when_i_am_timed_out_and_nothing_can_be_shared() {
    let there = There::new();
    let sharing = Sharing::get(&there.window);
    sharing.invoke_choose();
    settle();
    there.lists(2);
    assert!(there.says("What to share"));
    sharing.set_timed_out("Timed out until 22:13".into());
    settle();
    assert!(!there.says("What to share"));
    assert!(sharing.get_off() && sharing.get_why() == "Timed out until 22:13");
    sharing.set_timed_out("".into());
    settle();
    assert!(
        !sharing.get_off() && !there.says("What to share"),
        "nothing comes back by itself"
    );
}

#[test]
fn that_my_share_ended_waits_out_a_cut_and_goes_with_an_answer() {
    let there = There::new();
    let sharing = Sharing::get(&there.window);
    let cut = || {
        sharing.set_can(false);
        settle();
        let said = there.says(ENDED);
        sharing.set_can(true);
        settle();
        said
    };
    sharing.set_ended(true);
    settle();
    assert!(there.says(ENDED));
    assert!(!cut(), "its button couldn't work");
    assert!(there.says(ENDED));
    press_last(&there, "Cancel");
    assert!(!there.says(ENDED));
    cut();
    assert!(!there.says(ENDED));

    // I was choosing already when it could be said.
    sharing.set_can(false);
    sharing.set_ended(true);
    settle();
    sharing.set_can(true);
    sharing.invoke_choose();
    settle();
    assert!(there.says("What to share") && !there.says(ENDED));
    there.key(Key::Escape);
    assert!(!there.says("What to share") && !there.says(ENDED));

    // Shared again already, from wherever.
    sharing.set_can(false);
    sharing.set_ended(true);
    show(
        &there.window,
        &Stand::Live(Source::Window(WindowId(1)), Choice::default(), Sound::default()),
    );
    sharing.set_can(true);
    show(&there.window, &Stand::Not);
    settle();
    assert!(!there.says(ENDED));
}

#[tokio::test]
async fn a_share_that_a_crash_ended_is_forgotten_outside_its_room() {
    let there = There::new();
    let is_known = || Sharing::get(&there.window).get_ended();
    let a_moment = async || {
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
    };
    let wants = |room: Option<&str>| Now {
        link: Link::Live,
        wants: room.map(Into::into),
        ..Now::default()
    };
    // Another room, out of it, and signed out.
    for away in [wants(Some("CAFE")), wants(None), Now::signed_out(false)] {
        let (tell, news) = watch::channel(wants(None));
        let says = says_it_ended(news, there.window.as_weak(), "SOFA".into());
        let steps = async {
            a_moment().await;
            assert!(is_known(), "on the way back");
            tell.send_replace(wants(Some("SOFA")));
            a_moment().await;
            assert!(is_known());
            tell.send_replace(away);
            a_moment().await;
            assert!(!is_known());
        };
        tokio::join!(says, steps);
    }
}

#[tokio::test]
async fn a_share_that_sleep_or_the_queue_ended_is_said_once_im_back_in() {
    let there = There::new();
    let sharing = Sharing::get(&there.window);
    let queue = Now {
        link: Link::Live,
        wants: Some("SOFA".into()),
        ..Now::default()
    };
    let (_news, now) = watch::channel(queue);
    let (say, said) = mpsc::unbounded_channel();
    let toasts = ToastLine::new(|_| {});
    let saying = say_all(said, toasts, now, there.window.as_weak());
    say.send(Say::Ended("SOFA".into())).unwrap();
    sharing.set_can(false);
    let _ = tokio::time::timeout(Duration::from_millis(50), saying).await;
    settle();
    assert!(!there.says(ENDED), "its button couldn't work yet");
    sharing.set_can(true);
    settle();
    assert!(there.says(ENDED));
}

/// How much of it is seen each 20 ms, from now until it's gone.
fn leaves(there: &There, name: &str) -> Vec<f32> {
    let mut seen = vec![];
    while let Some(piece) = there.find(name) {
        seen.push(piece.computed_opacity());
        assert!(seen.len() < 40, "{name} stays: {seen:?}");
        mock_elapsed_time(Duration::from_millis(20));
    }
    seen
}

fn fades(seen: &[f32]) -> bool {
    seen.iter().any(|part| (0.05..0.95).contains(part)) && seen.is_sorted_by(|one, next| one >= next)
}

#[test]
fn that_there_are_no_windows_fades_out_when_one_opens() {
    let there = There::moving(MotionPreference::NoPreference);
    press(&there.window, "Share my screen");
    settle();
    there.lists(0);
    let nothing = "No open windows";
    assert_eq!(there.find(nothing).unwrap().computed_opacity(), 1.0);
    let one = Window {
        id: WindowId(1),
        title: "Window 1".into(),
        program: String::new(),
    };
    there.desk.saw(&there.window, Seen::List(vec![one], vec![]));
    let seen = leaves(&there, nothing);
    assert!(fades(&seen), "{seen:?}");
}

impl There {
    /// What shows with the mouse at rest on it.
    fn hint(&self, name: &str) -> String {
        let piece = self.find(name).expect(name);
        let (at, size) = (piece.absolute_position(), piece.size());
        for position in [
            LogicalPosition::new(2.0, 718.0),
            LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0),
        ] {
            self.window
                .window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            settle();
        }
        let hint = crate::Hinting::get(&self.window);
        if hint.get_on() {
            hint.get_name().into()
        } else {
            String::new()
        }
    }
}

#[test]
fn sharing_that_cant_start_says_why() {
    let there = There::new();
    let sharing = Sharing::get(&there.window);
    sharing.set_can(false);
    settle();
    assert_eq!(there.hint("Share my screen"), "Waiting for the room's video");
    sharing.set_can(true);
    settle();
    press(&there.window, "Share my screen");
    settle();
    assert!(there.says("Loading"), "nothing is known yet");
    there.lists(0);
    assert!(!there.says("Loading"));
}

#[test]
fn the_picker_says_a_long_title_whole_and_what_smooth_and_sharp_are_for() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    let long = "A window with a very long name that never fits in its card, however wide";
    let one = Window {
        id: WindowId(1),
        title: long.into(),
        program: String::new(),
    };
    there.desk.saw(&there.window, Seen::List(vec![one], vec![]));
    settle();
    assert_eq!(there.hint(long), long);
    there.lists(1);
    assert_eq!(there.hint("Window 1"), "", "it's whole already");
    for word in ["Smooth", "Sharp"] {
        let about = there.find(word).unwrap().accessible_description().unwrap();
        assert!(!about.is_empty());
        assert_eq!(there.hint(word), about.as_str());
    }
}

#[test]
fn what_smooth_and_sharp_are_for_hides_nothing_of_the_dialog() {
    let there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(1);
    for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        there
            .window
            .window()
            .set_size(slint::LogicalSize::new(width, height));
        settle();
        for word in ["Smooth", "Sharp"] {
            assert_ne!(there.hint(word), "");
            let hint = ElementHandle::find_by_element_type_name(&there.window, "HintView")
                .find(|view| view.computed_opacity() > 0.0)
                .unwrap();
            let (at, size) = (hint.absolute_position(), hint.size());
            // Their label is over them.
            for name in ["Smooth", "Sharp", "Share"] {
                let piece = there.find(name).unwrap();
                let (its, side) = (piece.absolute_position(), piece.size());
                let beside = at.x + size.width <= its.x || at.x >= its.x + side.width;
                let under = at.y >= its.y + side.height;
                let foot = name == "Share";
                let over = at.y + size.height <= its.y;
                assert!(under || (foot && (beside || over)), "{word}'s is over {name}");
            }
        }
    }
}

#[test]
fn the_action_is_level_with_the_settings_and_wakes_up_with_a_choice() {
    let there = There::new();
    let sharing = Sharing::get(&there.window);
    let last = |name: &str| ElementHandle::find_by_accessible_label(&there.window, name).last();
    for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0), (720.0, 1232.0)] {
        there.size(width, height);
        settle();
        for (live, action) in [(false, "Share"), (true, "Change")] {
            for qualities in [&["1080p", "720p"][..], &["720p"]] {
                sharing.set_qualities(ModelRc::new(VecModel::from_iter(
                    qualities.iter().map(|one| SharedString::from(*one)),
                )));
                show(
                    &there.window,
                    &if live {
                        Stand::Live(Source::Window(WindowId(1)), Choice::default(), Sound::default())
                    } else {
                        Stand::Not
                    },
                );
                // As opening it does, which this window of the tests leaves out.
                sharing.set_chosen(if live { "w1" } else { "" }.into());
                sharing.invoke_choose();
                settle();
                there.lists(2);
                let said = format!("{width} x {height}, {action}, {qualities:?}");
                assert!(last("Cancel").is_none(), "{said}");
                let button = last(action).unwrap();
                assert_eq!(button.accessible_enabled(), Some(live), "{said}");
                assert_eq!(
                    button.accessible_description().unwrap() == "Choose what to share",
                    !live
                );
                let [x, top, end, foot] = edges(&button);
                // The Choice around it is a little more than its option.
                let [_, option_top, option_end, option_foot] = edges(&last("Sharp").unwrap());
                assert!(
                    (top + foot - option_top - option_foot).abs() < 1.0,
                    "{said}: level"
                );
                assert!(top <= option_top && option_top - top < 6.0, "{said}: as tall");
                assert!(x > option_end, "{said}: after them");
                let title = if live {
                    "Change what you share"
                } else {
                    "Share my screen"
                };
                let [.., edge, under] = edges(&last(title).unwrap());
                assert!(end < edge && foot < under, "{said}: inside");
                there.click("Window 2");
                settle();
                assert_eq!(last(action).unwrap().accessible_enabled(), Some(true));
                there.key(Key::Escape);
                assert!(!there.says("What to share"));
            }
        }
    }
}

#[test]
fn the_keyboard_starts_on_what_to_share_and_ends_on_the_action() {
    let mut there = There::new();
    press(&there.window, "Share my screen");
    settle();
    there.lists(2);
    // Enter with nothing chosen shares nothing, and the picker stays.
    there.key(Key::Return);
    assert!(there.says("What to share") && there.asked.try_recv().is_err());
    there.key(Key::RightArrow);
    assert_eq!(Sharing::get(&there.window).get_part(), 1);
    there.key(Key::LeftArrow);
    // Home's preview, and then the cards.
    (0..2).for_each(|_| there.key(Key::Tab));
    there.key(Key::RightArrow);
    assert_ne!(there.chosen(), "");
    // Quality, frame rate, mode, and the action.
    (0..4).for_each(|_| there.key(Key::Tab));
    assert!(there.asked.try_recv().is_err());
    there.key(Key::Return);
    assert!(!there.says("What to share") && there.asked.try_recv().is_ok());
}
