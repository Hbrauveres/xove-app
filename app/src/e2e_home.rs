//! What a person does on the bar and on Home, from one end to the other. `design/tests/e2e.rs` has what the pieces do alone.
use crate::{
    AppWindow, Gate, GateStep, NewRoom, Pressed, RailRoom, SettingsPage, Showing, Squares, StageSays, Toasts,
    Watching,
    made_up::{self, Answer, until},
    pictures::Pictures,
    room::{self as inside, tests::now as in_a_room},
    rooms::{
        self,
        tests::{press, room, show, window},
    },
    signing,
    streams::{Feeds, Screen, Wanted},
};
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, LogicalPosition, LogicalSize, Model, ModelRc, SharedString, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::sync::watch;
use xove_core::{
    live,
    now::{Link, Now, Seat},
    rooms::{MyRoom, Role},
};

const SMALLEST: [f32; 2] = [1280.0, 720.0];
const FULL_HD: [f32; 2] = [1920.0, 1080.0];

struct Open {
    window: AppWindow,
    model: Rc<VecModel<RailRoom>>,
}

fn settle() {
    for _ in 0..16 {
        mock_elapsed_time(Duration::from_millis(50));
        slint::platform::update_timers_and_animations();
    }
}

fn many(count: usize) -> Vec<MyRoom> {
    (0..count).map(|at| room(&format!("ROOM{at:02}"))).collect()
}

fn news(rooms: Vec<MyRoom>) -> Now {
    Now {
        link: Link::Live,
        loaded: true,
        rooms,
        ..Now::default()
    }
}

impl Open {
    fn new([wide, tall]: [f32; 2]) -> Self {
        let window = window();
        window.window().set_size(LogicalSize::new(wide, tall));
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let here = Self { window, model };
        here.goes_where_pressed(&Now::default());
        here
    }

    fn goes_where_pressed(&self, now: &Now) {
        let (shown, now) = (self.window.as_weak(), now.clone());
        self.window.on_choose_room(move |code| {
            rooms::open(&shown.unwrap(), &code, &now);
        });
        let shown = self.window.as_weak();
        self.window.on_go_home(move || shown.unwrap().set_open("".into()));
    }

    fn size(&self, [wide, tall]: [f32; 2]) {
        self.window.window().set_size(LogicalSize::new(wide, tall));
        settle();
    }

    fn show(&self, now: &Now) {
        show(&self.window, &self.model, now, &Pictures::default());
        self.goes_where_pressed(now);
        settle();
    }

    fn all(&self, name: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.window, name).collect()
    }

    fn says(&self, name: &str) -> bool {
        !self.all(name).is_empty()
    }

    /// Left, top, right and bottom.
    fn sides(piece: &ElementHandle) -> [f32; 4] {
        let (at, size) = (piece.absolute_position(), piece.size());
        [at.x, at.y, at.x + size.width, at.y + size.height]
    }

    fn click(&self, [x, y]: [f32; 2], button: PointerEventButton) {
        let position = LogicalPosition::new(x, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.window.window().dispatch_event(event);
        }
    }

    fn middle(&self, name: &str) -> [f32; 2] {
        let [left, top, right, bottom] = Self::sides(self.all(name).first().expect(name));
        [(left + right) / 2.0, (top + bottom) / 2.0]
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        let window = self.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        settle();
    }
}

#[test]
fn two_quick_clicks_on_a_card_open_its_room_and_never_join_it() {
    let open = Open::new(SMALLEST);
    for size in [SMALLEST, FULL_HD] {
        open.size(size);
        let now = news(many(24));
        open.show(&now);
        let watching = Watching::get(&open.window);
        let joined = Rc::new(Cell::new(0));
        let count = joined.clone();
        watching.on_enter(move || count.set(count.get() + 1));
        let cards: Vec<_> = now
            .rooms
            .iter()
            .flat_map(|room| open.all(&format!("Open {}", room.code)))
            .map(|card| Open::sides(&card))
            .collect();
        watching.set_looks(true);
        watching.set_says(StageSays::Empty);
        rooms::open(&open.window, "ROOM00", &now);
        settle();
        let ways: Vec<_> = open.all("Join room").iter().map(Open::sides).collect();
        assert!(!ways.is_empty());
        open.window.set_open("".into());
        settle();
        let mut same = vec![];
        for way in &ways {
            let at = [(way[0] + way[2]) / 2.0, (way[1] + way[3]) / 2.0];
            let on = |card: &&[f32; 4]| {
                at[0] > card[0] && at[0] < card[2] && at[1] > card[1] && at[1] < card[3] && at[1] < size[1]
            };
            same.extend(cards.iter().find(on).map(|_| at));
        }
        for at in same {
            open.click(at, PointerEventButton::Left);
            // As far apart as two quick clicks are.
            (0..3).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
            open.click(at, PointerEventButton::Left);
            settle();
            assert_ne!(open.window.get_open(), "", "the first one opened it");
            assert_eq!(joined.get(), 0, "{size:?}: the second one, at {at:?}, joined");
            open.window.set_open("".into());
            settle();
        }
    }
}

#[test]
fn the_room_i_am_changing_to_is_not_marked_as_mine_before_the_api_lets_me_in() {
    let open = Open::new(SMALLEST);
    let now = Now {
        wants: Some("ROOM01".into()),
        at: Some("ROOM00".into()),
        seat: Seat::In,
        ..news(many(2))
    };
    open.show(&now);
    let here = |code: &str| {
        let pieces = open.all(code);
        let bar = pieces.iter().find_map(|piece| piece.accessible_description());
        bar.unwrap().contains("You are here")
    };
    assert!(!here("ROOM01"), "the seat I have is still in the other one");
    assert!(open.says("Open ROOM01") && !open.says("Return to ROOM01"));
}

#[test]
fn going_back_from_full_screen_with_the_mouse_brings_the_bar_back() {
    let open = Open::new(SMALLEST);
    let work = tokio::runtime::Runtime::new().unwrap();
    let (api, _asked) = made_up::api(|_| Answer::no(404));
    let (core, _following) = live::start(api.clone());
    let (wants, _wanted) = watch::channel(Wanted::default());
    let screen = Screen::new(&Feeds::default());
    let there = inside::connect(&open.window, work.handle(), &api, &core, &screen, wants);
    let now = in_a_room("BIA screen", &["BIA"]);
    open.show(&now);
    rooms::open(&open.window, "SOFA", &now);
    settle();
    there.show(&open.window, &now, &Pictures::default());
    settle();
    open.window.on_back({
        let shown = open.window.as_weak();
        move || shown.unwrap().set_open("".into())
    });
    open.window.set_can_go_back(true);
    press(&open.window, "Full screen");
    settle();
    assert!(open.window.get_filled());
    open.window.invoke_mouse_goes(false);
    settle();
    assert_eq!(open.window.get_open(), "");
    assert!(open.says("Return to SOFA"), "Home is there");
    assert!(open.says("Add a room"), "and the bar with it");
    assert!(!open.window.get_filled());
}

#[test]
fn a_right_click_on_a_room_opens_nothing() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(3)));
    for name in ["ROOM01", "Open ROOM01"] {
        open.click(open.middle(name), PointerEventButton::Right);
        settle();
        assert_eq!(open.window.get_open(), "", "{name}");
    }
}

#[test]
fn a_press_that_is_let_go_somewhere_else_opens_nothing() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(3)));
    let [x, y] = open.middle("ROOM01");
    let button = PointerEventButton::Left;
    let window = open.window.window();
    let at = |x, y| LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at(x, y),
        button,
    });
    window.dispatch_event(WindowEvent::PointerMoved {
        position: at(x + 300.0, y + 300.0),
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at(x + 300.0, y + 300.0),
        button,
    });
    settle();
    assert_eq!(open.window.get_open(), "");
}

#[test]
fn a_room_opens_from_the_bar_and_from_home_and_the_logo_goes_back() {
    let open = Open::new(FULL_HD);
    open.show(&news(many(3)));
    for name in ["ROOM02", "Open ROOM01"] {
        open.click(open.middle(name), PointerEventButton::Left);
        settle();
        assert!(!open.window.get_open().is_empty(), "{name}");
        // Again and again, as someone impatient does.
        for _ in 0..5 {
            open.click(open.middle("Home"), PointerEventButton::Left);
        }
        settle();
        assert_eq!(open.window.get_open(), "", "{name}");
        assert!(open.says("Rooms"));
    }
}

#[test]
fn home_comes_back_where_it_was_scrolled_to() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(40)));
    let position = LogicalPosition::new(500.0, 400.0);
    let scroll = WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -400.0,
    };
    open.window.window().dispatch_event(scroll);
    settle();
    let place = || open.middle("Open ROOM30");
    let before = place();
    press(&open.window, "ROOM05");
    settle();
    press(&open.window, "Home");
    settle();
    assert_eq!(place(), before);
    assert!(
        before[1] > 0.0 && before[1] < 720.0,
        "it was scrolled: {before:?}"
    );
}

#[test]
fn the_mouses_side_buttons_close_a_menu_and_go_but_never_behind_a_dialog() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(2)));
    let went = Rc::new(Cell::new(0));
    let count = went.clone();
    open.window.on_back(move || count.set(count.get() + 1));
    open.window.set_can_go_back(true);
    press(&open.window, "Add a room");
    settle();
    // Home has a card with the same words.
    let menu = || {
        ElementHandle::find_by_accessible_label(&open.window, "Create a room")
            .any(|one| one.accessible_role() == Some(AccessibleRole::ListItem))
    };
    assert!(menu());
    open.window.invoke_mouse_goes(false);
    settle();
    assert!(!menu() && went.get() == 1);
    for forward in [false, true] {
        open.window.invoke_ask_for_room();
        settle();
        open.window.invoke_mouse_goes(forward);
        settle();
        assert_eq!(went.get(), 1);
    }
    // Nowhere ahead: nothing happens.
    open.key(Key::Escape);
    open.window.invoke_mouse_goes(true);
    assert_eq!(went.get(), 1);
}

#[test]
fn a_press_right_after_a_step_back_counts() {
    let open = Open::new(SMALLEST);
    let now = news(many(2));
    open.show(&now);
    let shown = open.window.as_weak();
    open.window.on_show_room(move |code| {
        rooms::open(&shown.unwrap(), &code, &now);
    });
    let back = open.window.as_weak();
    open.window.on_back(move || {
        back.unwrap()
            .invoke_go_along("ROOM00".into(), SettingsPage::None, -1);
    });
    let watching = Watching::get(&open.window);
    let joined = Rc::new(Cell::new(0));
    let count = joined.clone();
    watching.on_enter(move || count.set(count.get() + 1));
    watching.set_looks(true);
    watching.set_says(StageSays::Empty);
    open.window.invoke_go("ROOM00".into(), SettingsPage::None);
    settle();
    let at = open.middle("Join room");
    open.window.invoke_go("".into(), SettingsPage::None);
    settle();
    open.window.set_can_go_back(true);
    // The mouse is right where it'll be, and its side button is no first click of two.
    let from = Pressed::get(&open.window);
    from.set_x(at[0]);
    from.set_y(at[1]);
    open.window.invoke_mouse_goes(false);
    (0..3).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
    assert_eq!(open.window.get_open(), "ROOM00");
    open.click(at, PointerEventButton::Left);
    settle();
    assert_eq!(joined.get(), 1);
}

#[test]
fn a_lost_connection_is_said_on_home_with_room_for_it_and_the_rooms_stay() {
    let open = Open::new(SMALLEST);
    for size in [SMALLEST, FULL_HD] {
        open.size(size);
        let mut now = news(many(3));
        open.show(&now);
        for (link, line) in [
            (Link::Cut, "Connection lost. Trying again"),
            (Link::Connecting, "Connecting"),
            (
                Link::TooMany,
                "Too many Xovês are open with this account. Trying again",
            ),
        ] {
            now.link = link;
            open.show(&now);
            let said = open.all(line);
            let [left, _, right, _] = Open::sides(said.first().expect(line));
            let title = Open::sides(&open.all("Rooms")[0]);
            let button = Open::sides(&open.all("Create a room")[0]);
            assert!(title[2] <= left && right <= button[0], "{size:?} {line}");
            assert!(open.says("Open ROOM01"));
        }
        now.link = Link::Live;
        open.show(&now);
        assert!(!open.says("Connection lost. Trying again") && open.says("Open ROOM01"));
    }
}

#[test]
fn the_line_about_a_lost_connection_fades_in() {
    let open = Open::new(SMALLEST);
    let mut now = news(many(3));
    open.show(&now);
    set_motion_preference(MotionPreference::NoPreference);
    now.link = Link::Cut;
    show(&open.window, &open.model, &now, &Pictures::default());
    mock_elapsed_time(Duration::from_millis(1));
    let line = open.all("Connection lost. Trying again").remove(0);
    assert!(line.computed_opacity() < 0.5, "{}", line.computed_opacity());
}

#[test]
fn a_room_that_goes_away_closes_what_was_open_about_it() {
    let open = Open::new(SMALLEST);
    let mut now = news(many(2));
    open.show(&now);
    press(&open.window, "ROOM01");
    settle();
    press(&open.window, "ROOM01, room menu");
    settle();
    press(&open.window, "Remove from my rooms");
    settle();
    assert!(open.says("Remove ROOM01 from my rooms?"));
    now.rooms.pop();
    open.show(&now);
    assert_eq!(open.window.get_open(), "");
    assert!(!open.says("Remove ROOM01 from my rooms?"));
    // And the keyboard and the mouse work.
    press(&open.window, "ROOM00");
    settle();
    assert_eq!(open.window.get_open(), "ROOM00");
}

#[test]
fn a_favorite_goes_up_and_the_open_page_stays() {
    let open = Open::new(SMALLEST);
    let mut now = news(many(5));
    now.rooms[1].role = Role::Owner;
    open.show(&now);
    press(&open.window, "ROOM04");
    settle();
    now.rooms[4].favorite = true;
    open.show(&now);
    let order: Vec<String> = open.model.iter().map(|room| room.code.into()).collect();
    assert_eq!(order, ["ROOM04", "ROOM01", "ROOM00", "ROOM02", "ROOM03"]);
    assert_eq!(open.window.get_open(), "ROOM04");
    let said = open.all("ROOM04")[0].accessible_description().unwrap();
    assert!(said.starts_with("Favorite."), "{said}");
}

#[test]
fn a_room_that_moves_up_glides_there() {
    let open = Open::new(SMALLEST);
    let mut now = news(many(5));
    open.show(&now);
    let top = |name: &str| open.middle(name)[1];
    let before = [top("ROOM04"), top("ROOM00")];
    set_motion_preference(MotionPreference::NoPreference);
    now.rooms[4].favorite = true;
    show(&open.window, &open.model, &now, &Pictures::default());
    mock_elapsed_time(Duration::from_millis(1));
    let at_once = [top("ROOM04"), top("ROOM00")];
    for (was, is) in before.iter().zip(at_once) {
        assert!((was - is).abs() < 10.0, "{before:?} {at_once:?}");
    }
}

#[test]
fn from_a_card_of_a_code_home_is_one_press_away() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(2)));
    open.window.invoke_go_to_gate(GateStep::Door);
    settle();
    assert_eq!(Gate::get(&open.window).get_step(), GateStep::Door);
    assert!(!open.says("Rooms"));
    press(&open.window, "Home");
    settle();
    assert_eq!(Gate::get(&open.window).get_step(), GateStep::None);
    assert!(open.says("Rooms"));
}

#[test]
fn a_new_room_that_i_go_away_from_does_not_pull_me_back() {
    let open = Open::new(SMALLEST);
    let mut now = news(many(2));
    open.show(&now);
    rooms::open_once_listed(&open.window, "ROOM02");
    press(&open.window, "ROOM01");
    settle();
    now.rooms.push(room("ROOM02"));
    open.show(&now);
    assert_eq!(open.window.get_open(), "ROOM01");
    assert_eq!(NewRoom::get(&open.window).get_made(), "");
}

#[test]
fn with_no_rooms_there_is_the_plus_and_the_two_buttons() {
    let open = Open::new(SMALLEST);
    open.show(&news(vec![]));
    for name in ["No Rooms", "Create a room", "Enter a room code", "Add a room"] {
        assert!(open.says(name), "{name}");
    }
    press(&open.window, "Enter a room code");
    settle();
    assert!(open.says("Room code"));
    open.key(Key::Escape);
    assert!(!open.says("Room code"));
    press(&open.window, "Create a room");
    settle();
    assert!(open.says("You are its owner. Only the people you invite can enter."));
}

#[test]
fn the_name_of_the_open_room_is_heard_once_in_the_title_bar() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(2)));
    press(&open.window, "ROOM01");
    settle();
    let in_the_bar = |piece: &&ElementHandle| piece.absolute_position().y < 36.0;
    assert_eq!(open.all("ROOM01").iter().filter(in_the_bar).count(), 1);
}

/// It starts the only loop a program can have, so whoever uses it runs alone.
fn asked_at(
    answer: impl Fn(&str) -> Answer + Send + Sync + 'static,
    then: impl AsyncFnOnce(Asked) + 'static,
) {
    let work = tokio::runtime::Runtime::new().unwrap();
    let (api, asked) = made_up::api(answer);
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.show().unwrap();
    window.window().set_size(LogicalSize::new(1280.0, 720.0));
    let model = Rc::new(VecModel::default());
    window.set_rooms(ModelRc::from(model.clone()));
    let mine = MyRoom {
        role: Role::Owner,
        asks: 1,
        ..room("SOFA0000")
    };
    let now = news(vec![mine]);
    show(&window, &model, &now, &Pictures::default());
    let (tell, news) = watch::channel(now);
    let toasts = signing::toasts(&window);
    crate::asks::listen(&window, work.handle(), &api, news, &toasts);
    made_up::run(async move {
        let news = tell.clone();
        then(Asked { window, asked, news }).await;
        drop((tell, model, work));
        let _ = slint::quit_event_loop();
    });
}

struct Asked {
    window: AppWindow,
    asked: Arc<std::sync::Mutex<Vec<made_up::Asked>>>,
    news: watch::Sender<Now>,
}

const LEO: &str =
    r#"[{"code":"LEO","name":"Leo","picture":null,"message":null,"at":"2026-12-28T10:00:00Z"}]"#;

fn there(window: &AppWindow, name: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, name)
        .next()
        .is_some()
}

#[test]
fn who_asks_cannot_be_read_and_home_does_not_say_there_is_nothing() {
    crate::e2e_rooms::alone_in(
        "e2e_home",
        "who_asks_cannot_be_read_and_home_does_not_say_there_is_nothing",
        || {
            static WORKS: AtomicBool = AtomicBool::new(false);
            asked_at(
                |_| {
                    if WORKS.load(SeqCst) {
                        Answer::ok(LEO)
                    } else {
                        Answer::no(500)
                    }
                },
                async |home| {
                    let says = "Couldn't load who is asking to join. Trying again";
                    until("it's said", || there(&home.window, says)).await;
                    assert!(!there(&home.window, "Nothing new"), "someone waits at SOFA0000");
                    // It asks again by itself.
                    WORKS.store(true, SeqCst);
                    let again = std::time::Instant::now();
                    while !there(&home.window, "Let in Leo") {
                        assert!(again.elapsed() < Duration::from_secs(9));
                        made_up::pause().await;
                    }
                    assert!(!there(&home.window, says));
                },
            );
        },
    );
}

#[test]
fn those_who_were_read_show_and_that_others_werent_is_said() {
    let open = Open::new(FULL_HD);
    open.show(&news(many(2)));
    let ask = crate::HomeAsk {
        name: "Leo".into(),
        ..Default::default()
    };
    open.window.set_home_asks(ModelRc::new(VecModel::from(vec![ask])));
    let says = "Couldn't load who is asking to join. Trying again";
    settle();
    assert!(open.says("Let in Leo") && !open.says(says));
    open.window.set_home_asks_failed(true);
    settle();
    assert!(open.says("Let in Leo") && open.says(says));
}

#[test]
fn an_answer_on_its_way_is_seen_and_takes_no_second_one() {
    crate::e2e_rooms::alone_in(
        "e2e_home",
        "an_answer_on_its_way_is_seen_and_takes_no_second_one",
        || {
            asked_at(
                |what| {
                    if what.starts_with("POST") {
                        std::thread::sleep(Duration::from_millis(1500));
                        return Answer::ok("[]");
                    }
                    Answer::ok(LEO)
                },
                async |home| {
                    until("Leo", || there(&home.window, "Let in Leo")).await;
                    press(&home.window, "Let in Leo");
                    made_up::pause().await;
                    assert!(home.asked.lock().unwrap().is_empty(), "the API hasn't answered");
                    let decline = ElementHandle::find_by_accessible_label(&home.window, "Decline Leo").next();
                    let off = decline.is_none_or(|button| button.accessible_enabled() == Some(false));
                    assert!(
                        off,
                        "Decline looks as if it could still be pressed, and does nothing"
                    );
                },
            );
        },
    );
}

/// The keyboard is on "Let in" of the first of two, and Enter is pressed again once that one is gone.
fn enter_again_after(mine: bool) {
    static GONE: AtomicBool = AtomicBool::new(false);
    asked_at(
        |what| {
            GONE.fetch_or(what.starts_with("POST"), SeqCst);
            let bia = LEO
                .replace("LEO", "BIA")
                .replace("Leo", "Bia")
                .replace("T10", "T11");
            Answer::ok(if GONE.load(SeqCst) {
                bia
            } else {
                format!("{},{}", LEO.trim_end_matches(']'), bia.trim_start_matches('['))
            })
        },
        async move |home| {
            let (window, asked) = (&home.window, &home.asked);
            let key = |key: Key| {
                for event in [
                    WindowEvent::KeyPressed { text: key.into() },
                    WindowEvent::KeyReleased { text: key.into() },
                ] {
                    window.window().dispatch_event(event);
                }
            };
            let sent = || asked.lock().unwrap().len();
            until("both", || {
                there(window, "Leo asks to join SOFA0000") && there(window, "Bia asks to join SOFA0000")
            })
            .await;
            window
                .window()
                .dispatch_event(WindowEvent::WindowActiveChanged(true));
            let enters = ElementHandle::find_by_accessible_label(window, "Enter a room code").next();
            let (at, size) = enters
                .map(|piece| (piece.absolute_position(), piece.size()))
                .unwrap();
            let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
            let button = PointerEventButton::Left;
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                window.window().dispatch_event(event);
            }
            until("its dialog", || there(window, "Room code")).await;
            key(Key::Escape);
            until("it closed", || !there(window, "Room code")).await;
            made_up::pause().await;
            key(Key::Tab);
            if mine {
                key(Key::Return);
                until("my answer", || sent() == 1).await;
            } else {
                GONE.store(true, SeqCst);
                home.news.send_modify(|now| now.members_news += 1);
            }
            until("Leo is gone", || !there(window, "Leo asks to join SOFA0000")).await;
            made_up::pause().await;
            key(Key::Return);
            made_up::pause().await;
            assert_eq!(sent(), if mine { 2 } else { 0 });
            if mine {
                let asked = asked.lock().unwrap();
                assert!(asked[1].what.contains("BIA") && asked[0].body == asked[1].body);
            }
        },
    );
}

#[test]
fn after_my_answer_enter_gives_the_next_one_the_same() {
    crate::e2e_rooms::alone_in(
        "e2e_home",
        "after_my_answer_enter_gives_the_next_one_the_same",
        || enter_again_after(true),
    );
}

#[test]
fn after_someone_elses_answer_enter_lets_nobody_in() {
    crate::e2e_rooms::alone_in(
        "e2e_home",
        "after_someone_elses_answer_enter_lets_nobody_in",
        || enter_again_after(false),
    );
}

#[test]
fn nothing_on_home_moves_or_waves_when_windows_shows_no_animations() {
    let open = Open::new(SMALLEST);
    open.show(&news(many(3)));
    let squares = Squares::get(&open.window);
    rooms::open(&open.window, "ROOM01", &news(many(3)));
    assert!(!squares.get_waves() && squares.get_goes().code.is_empty());
    assert_eq!(Toasts::get(&open.window).get_text(), "");
}

#[test]
fn nothing_of_a_rooms_people_stays_behind_home() {
    let open = Open::new(FULL_HD);
    open.show(&news(many(2)));
    let behind = || Squares::get(&open.window).get_people().width;
    assert_eq!(behind(), 0.0);
    for _ in 0..2 {
        press(&open.window, "ROOM01");
        settle();
        assert!(behind() > 100.0, "the column has little of the cloth behind it");
        open.window.invoke_go_home();
        settle();
        assert_eq!(behind(), 0.0);
    }
    // The room's settings have no such column either.
    open.window.invoke_go("ROOM01".into(), SettingsPage::Invites);
    settle();
    assert_eq!(behind(), 0.0);
}
