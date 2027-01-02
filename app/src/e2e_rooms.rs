use crate::{
    AppWindow, AskRow, Gate, GateStep, Hinting, InviteRow, Invites, Member, NewRoom, RailRoom, RoomPicture,
    RoomSettings, Scene, SettingsPage, Sharing, Showing, Squares, ThisComputer, Toasts, codes, gate, invites,
    made_up::{self, Answer, pause, until},
    pictures::Pictures,
    room_settings,
    rooms::{
        self,
        tests::{press, room, show, window},
    },
    signing,
};
use i_slint_backend_testing::{
    ElementHandle, ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, Global, Image, LogicalPosition, LogicalSize, Model, ModelRc, SharedString, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{
    cell::Cell,
    process::Command,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::Duration,
};
use tokio::sync::watch;
use xove_core::{
    live,
    now::{Link, Now},
    rooms::{MyRoom, Role},
};

const LOST: &str = "Your changes are lost.";
const OWNER_OF_IT: &str = "You are its owner. Only the people you invite can enter.";
const NO_ROOM: &str = "This code doesn't open a room.";

mod roles;

struct Xove {
    window: AppWindow,
    model: Rc<VecModel<RailRoom>>,
    now: watch::Sender<Now>,
}

fn mine(code: &str, role: Role) -> MyRoom {
    MyRoom { role, ..room(code) }
}

impl Xove {
    fn of(window: AppWindow, rooms: Vec<MyRoom>, width: f32, height: f32) -> Self {
        window.window().set_size(LogicalSize::new(width, height));
        codes::connect(&window);
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let (now, news) = watch::channel(Now {
            link: Link::Live,
            rooms,
            ..Now::default()
        });
        let opens = window.as_weak();
        window.on_choose_room(move |code| {
            let known = news.borrow().clone();
            rooms::open(&opens.unwrap(), &code, &known);
        });
        let goes = window.as_weak();
        window.on_go_home(move || rooms::go_home(&goes.unwrap()));
        let it = Self { window, model, now };
        it.news(|_| {});
        it
    }

    fn new(rooms: Vec<MyRoom>) -> Self {
        Self::of(window(), rooms, 1920.0, 1080.0)
    }

    fn news(&self, change: impl FnOnce(&mut Now)) {
        self.now.send_modify(change);
        let now = self.now.borrow().clone();
        show(&self.window, &self.model, &now, &Pictures::default());
        settle();
    }

    fn goes(&self, room: &str, page: SettingsPage) {
        self.window.invoke_go(room.into(), SettingsPage::None);
        self.window.invoke_go(room.into(), page);
        settle();
    }
    fn general(&self, room: &str) {
        self.goes(room, SettingsPage::General);
        let settings = RoomSettings::get(&self.window);
        settings.set_saved_name(room.into());
        settings.set_name(room.into());
        settle();
    }

    fn page(&self) -> SettingsPage {
        RoomSettings::get(&self.window).get_page()
    }

    fn there(&self, name: &str) -> bool {
        all(&self.window, name).next().is_some()
    }

    fn press(&self, name: &str) {
        press(&self.window, name);
        settle();
    }

    fn off(&self, name: &str) -> bool {
        all(&self.window, name).last().expect(name).accessible_enabled() == Some(false)
    }

    fn write(&self, name: &str, words: &str) {
        all(&self.window, name)
            .last()
            .expect(name)
            .set_accessible_value(words);
        settle();
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        for event in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            self.window.window().dispatch_event(event);
        }
        settle();
    }

    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.window.window().dispatch_event(event);
        }
        settle();
    }

    fn members(&self, people: &[(&str, Role)]) {
        let row = |(name, role): &(&str, Role)| Member {
            code: (*name).into(),
            name: (*name).into(),
            tag: "9XWT-H3NB".into(),
            initials: "A".into(),
            owner: *role == Role::Owner,
            moderator: *role == Role::Moderator,
            joined: "3 months ago".into(),
            ..Default::default()
        };
        let rows: Vec<_> = people.iter().map(row).collect();
        RoomSettings::get(&self.window).set_members(ModelRc::new(VecModel::from(rows)));
        settle();
    }

    fn toast(&self) -> String {
        Toasts::get(&self.window).get_text().into()
    }
}

fn all(window: &AppWindow, name: &str) -> std::vec::IntoIter<ElementHandle> {
    let found: Vec<_> = ElementHandle::find_by_accessible_label(window, name).collect();
    found.into_iter()
}

fn settle() {
    (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
}

fn counts() -> (Rc<Cell<u32>>, impl Fn() + 'static) {
    let times = Rc::new(Cell::new(0));
    let count = times.clone();
    (times, move || count.set(count.get() + 1))
}
fn alone(name: &str, test: fn()) {
    alone_in("e2e_rooms", name, test);
}

/// In a program of its own: it starts the only loop that one can have.
pub fn alone_in(file: &str, name: &str, test: fn()) {
    const HERE: &str = "XOVE_TEST_ALONE";
    if std::env::var(HERE).is_ok() {
        i_slint_backend_testing::init_integration_test_with_system_time();
        return test();
    }
    let ended = Command::new(crate::watch::this_program().unwrap())
        .args([
            &format!("{file}::{name}"),
            "--exact",
            "--include-ignored",
            "--nocapture",
        ])
        .env(HERE, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(ended.status.success(), "{said}");
}

fn alive(rooms: Vec<MyRoom>) -> Xove {
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.show().unwrap();
    Xove::of(window, rooms, 1920.0, 1080.0)
}

fn refuses(why: &str) -> Answer {
    Answer {
        status: 409,
        body: format!(r#"{{"detail":"{why}"}}"#).into(),
    }
}

#[test]
fn enter_makes_a_room_once_however_often_its_pressed() {
    let xove = Xove::new(vec![]);
    let new = NewRoom::get(&xove.window);
    let (times, count) = counts();
    let shown = xove.window.as_weak();
    new.on_create(move || {
        NewRoom::get(&shown.unwrap()).set_busy(true);
        count();
    });
    xove.window.invoke_ask_for_room();
    settle();
    xove.key(Key::Return);
    assert_eq!(times.get(), 0, "it has no name");
    for letter in ["S", "o", "f", "a"] {
        xove.key(letter);
    }
    assert_eq!(new.get_name(), "Sofa", "the keyboard starts in the name");
    xove.key(Key::Return);
    xove.key(Key::Return);
    assert_eq!(times.get(), 1);
    assert!(xove.off("Creating") && xove.off("Cancel") && xove.off("Close"));
}

#[test]
fn a_new_rooms_dialog_is_whole_in_the_smallest_window() {
    let xove = Xove::of(window(), vec![], 1280.0, 720.0);
    let new = NewRoom::get(&xove.window);
    xove.window.invoke_ask_for_room();
    new.set_name("W".repeat(32).into());
    new.set_failed("You own 10 rooms already.".into());
    RoomPicture::get(&xove.window)
        .set_failed("This picture could not be read. Choose a PNG, a JPEG or a WebP of up to 5 MB.".into());
    settle();
    let close = all(&xove.window, "Close").last().unwrap();
    let create = all(&xove.window, "Create").last().unwrap();
    let foot = create.absolute_position().y + create.size().height;
    assert!(close.absolute_position().y > 0.0 && foot < 720.0, "{foot}");
}

#[test]
fn what_was_typed_is_kept_by_a_click_outside_and_let_go_by_escape() {
    let xove = Xove::new(vec![]);
    xove.window.invoke_ask_for_room();
    settle();
    xove.key("S");
    xove.click(60.0, 1000.0);
    assert!(xove.there(OWNER_OF_IT));
    xove.key(Key::Escape);
    assert!(!xove.there(OWNER_OF_IT));
    xove.window.invoke_ask_for_room();
    settle();
    assert_eq!(NewRoom::get(&xove.window).get_name(), "");
    xove.click(60.0, 1000.0);
    assert!(!xove.there(OWNER_OF_IT), "nothing was typed");
}

#[test]
fn a_room_i_open_from_home_stays_when_the_one_i_made_comes() {
    let xove = Xove::new(vec![room("ONE")]);
    rooms::open_once_listed(&xove.window, "NEW");
    let card = all(&xove.window, "Open ONE").find(|piece| piece.size().width > 100.0);
    card.unwrap().invoke_accessible_default_action();
    settle();
    assert_eq!(xove.window.get_open(), "ONE");
    xove.news(|now| now.rooms.push(mine("NEW", Role::Owner)));
    assert_eq!(xove.window.get_open(), "ONE");
}

#[test]
fn a_room_i_open_from_the_bar_stays_when_the_one_i_made_comes() {
    let xove = Xove::new(vec![room("ONE")]);
    rooms::open_once_listed(&xove.window, "NEW");
    xove.window.invoke_go("ONE".into(), SettingsPage::None);
    xove.news(|now| now.rooms.push(mine("NEW", Role::Owner)));
    assert_eq!(xove.window.get_open(), "ONE");
}

#[test]
fn no_dialog_about_rooms_stays_over_the_screen_to_sign_in() {
    let xove = Xove::new(vec![]);
    xove.window.invoke_ask_for_room();
    settle();
    xove.news(|now| *now = Now::signed_out(true));
    xove.window.set_showing(Showing::SignIn);
    settle();
    assert!(!xove.there(OWNER_OF_IT));
}

#[test]
fn a_code_is_looked_up_only_when_its_whole_and_once() {
    let xove = Xove::new(vec![]);
    let gate = Gate::get(&xove.window);
    let (times, count) = counts();
    let shown = xove.window.as_weak();
    gate.on_look(move || {
        Gate::get(&shown.unwrap()).set_looking(true);
        count();
    });
    xove.window.invoke_ask_for_code();
    settle();
    for letter in ["k", "7", "q", "2", "p", "x", "9"] {
        xove.key(letter);
    }
    xove.key(Key::Return);
    assert!(times.get() == 0 && xove.off("Continue"));
    xove.key("m");
    assert_eq!(gate.get_written(), "K7Q2PX9M");
    xove.key(Key::Return);
    xove.key(Key::Return);
    assert_eq!(times.get(), 1);
}

#[test]
fn what_was_wrong_with_a_code_goes_when_another_is_written() {
    let xove = Xove::new(vec![]);
    let gate = Gate::get(&xove.window);
    xove.window.invoke_ask_for_code();
    settle();
    xove.write("Room code", "K7Q2PX9M");
    gate.set_not_found(NO_ROOM.into());
    settle();
    assert!(xove.there(NO_ROOM));
    xove.key(Key::Backspace);
    assert_eq!(gate.get_written().len(), 7);
    assert!(!xove.there(NO_ROOM));
}

#[test]
fn the_card_says_where_i_stand_and_what_i_can_do() {
    let xove = Xove::new(vec![]);
    let gate = Gate::get(&xove.window);
    gate.set_name("Sofa".into());
    gate.set_by("Ana".into());
    gate.set_again("3 hours".into());
    gate.set_why("This invite has ended.".into());
    for (step, title, line, button) in [
        (
            GateStep::Mine,
            "Sofa",
            "You are a member of this room.",
            "Open room",
        ),
        (
            GateStep::Invite,
            "Sofa",
            "Ana invited you to this room.",
            "Open room",
        ),
        (
            GateStep::Door,
            "Sofa is private",
            "Access requires approval from the room's moderators.",
            "Ask to join",
        ),
        (
            GateStep::Waiting,
            "Request sent",
            "Sofa's moderators will review your request. You will be notified.",
            "",
        ),
        (
            GateStep::Later,
            "Sofa is private",
            "Your request was declined. You can ask again in 3 hours.",
            "",
        ),
        (
            GateStep::Wrong,
            "This code can't be used",
            "This invite has ended.",
            "",
        ),
    ] {
        xove.window.invoke_go_to_gate(step);
        settle();
        assert!(
            xove.there(title) && xove.there(line) && xove.there("Back to Home"),
            "{title}"
        );
        for name in ["Open room", "Ask to join"] {
            assert_eq!(xove.there(name), name == button, "{title}: {name}");
        }
    }
    xove.press("Back to Home");
    assert_eq!(gate.get_step(), GateStep::None);
}
fn at_the_card_by_keyboard() -> Xove {
    let xove = Xove::new((0..40).map(|number| room(&format!("ROOM {number}"))).collect());
    let shown = xove.window.as_weak();
    Gate::get(&xove.window).on_look(move || {
        let window = shown.unwrap();
        window.invoke_close_code();
        window.invoke_go_to_gate(GateStep::Invite);
    });
    let button = all(&xove.window, "Enter a room code").last().unwrap();
    let (at, size) = (button.absolute_position(), button.size());
    xove.click(at.x + size.width / 2.0, at.y + size.height / 2.0);
    xove.write("Room code", "K7Q2PX9M");
    xove.key(Key::Return);
    assert!(xove.there("You are invited to this room."));
    xove
}

#[test]
fn enter_over_the_card_doesnt_ask_for_the_code_again() {
    let xove = at_the_card_by_keyboard();
    xove.key(Key::Return);
    assert!(!xove.there("Room code"));
}

#[test]
fn the_card_has_the_keyboard_near() {
    let xove = at_the_card_by_keyboard();
    let enter = all(&xove.window, "Open room").last().unwrap().absolute_position();
    let on_it = || {
        let rings = ElementQuery::from_root(&xove.window)
            .match_inherits("Ring")
            .find_all();
        rings.iter().any(|ring| {
            let at = ring.absolute_position();
            (at.x - enter.x).abs() < 8.0 && (at.y - enter.y).abs() < 8.0
        })
    };
    let mut tabs = 0;
    while !on_it() && tabs < 120 {
        xove.key(Key::Tab);
        tabs += 1;
    }
    assert!(tabs <= 4, "{tabs} times Tab");
}

#[test]
fn the_card_grows_and_shrinks_little_by_little() {
    let xove = Xove::new(vec![]);
    Gate::get(&xove.window).set_name("Sofa".into());
    xove.window.invoke_go_to_gate(GateStep::Door);
    settle();
    set_motion_preference(MotionPreference::NoPreference);
    let foot = || {
        all(&xove.window, "Back to Home")
            .last()
            .unwrap()
            .absolute_position()
            .y
    };
    let before = foot();
    Gate::get(&xove.window).set_step(GateStep::Waiting);
    mock_elapsed_time(Duration::from_millis(16));
    let soon = foot();
    settle();
    let after = foot();
    assert!(
        before != after && (soon - after).abs() > 1.0,
        "{before} {soon} {after}"
    );
}

#[test]
fn nothing_of_the_rooms_panel_stays_on_the_cloth_after_it() {
    let xove = Xove::new(vec![room("ONE")]);
    xove.goes("ONE", SettingsPage::None);
    let panel = || Squares::get(&xove.window).get_people().width;
    assert!(panel() > 0.0);
    xove.window.invoke_go_to_gate(GateStep::Invite);
    settle();
    assert_eq!(panel(), 0.0);
}

#[test]
fn nothing_stays_over_the_card_a_link_brings() {
    let xove = Xove::new(vec![room("ONE")]);
    xove.goes("ONE", SettingsPage::None);
    let sharing = Sharing::get(&xove.window);
    sharing.set_can(true);
    sharing.set_asked(1);
    settle();
    assert!(xove.there("What to share"));
    xove.window.invoke_go_to_gate(GateStep::Invite);
    settle();
    assert!(!xove.there("What to share"));
}

#[test]
fn a_message_that_was_too_long_is_fine_once_its_shorter() {
    alone("a_message_that_was_too_long_is_fine_once_its_shorter", || {
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, _) = made_up::api(|_| Answer::no(404));
        let xove = alive(vec![]);
        let (core, _still) = live::start(api.clone());
        gate::connect(
            &xove.window,
            work.handle(),
            &api,
            &core,
            &signing::toasts(&xove.window),
        );
        made_up::run(async move {
            let gate = Gate::get(&xove.window);
            xove.window.invoke_go_to_gate(GateStep::Door);
            until("the field", || xove.there("Message (optional)")).await;
            let message = |words: &str| {
                let field = all(&xove.window, "Message (optional)").last().unwrap();
                field.set_accessible_value(words);
            };
            message(&"a".repeat(501));
            gate.invoke_ask();
            assert_eq!(gate.get_failed(), xove_core::rules::MESSAGE_LONG);
            message("Hi");
            pause().await;
            assert_eq!(gate.get_failed(), "");
            let _ = slint::quit_event_loop();
        });
    });
}

#[test]
fn save_and_cancel_are_there_only_with_something_to_save() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let settings = RoomSettings::get(&xove.window);
    let (times, count) = counts();
    settings.on_save(count);
    settings.on_name_wrong(|name| if name.len() < 2 { "Short".into() } else { "".into() });
    xove.general("ONE");
    assert!(!xove.there("Save") && !xove.there("Cancel"));
    xove.write("The room's name", "F");
    xove.key(Key::Return);
    assert!(xove.off("Save") && xove.there("Short") && times.get() == 0);
    xove.write("The room's name", "ONE");
    settings.on_description_wrong(|about| if about.len() > 9 { "Long".into() } else { "".into() });
    xove.write("The room's description", "Ten letters");
    xove.key(Key::Return);
    assert!(xove.off("Save") && xove.there("Long") && times.get() == 0);
    xove.write("The room's description", "Races");
    assert!(!xove.off("Save") && !xove.there("Long"));
    xove.write("The room's name", "Films");
    xove.press("Ask to join");
    settings.set_failed("Not now.".into());
    xove.press("Cancel");
    assert_eq!(
        (
            settings.get_name(),
            settings.get_description(),
            settings.get_asking()
        ),
        ("ONE".into(), "".into(), false)
    );
    assert!(!xove.there("Save") && !xove.there("Not now."));
    xove.write("The room's name", "Films");
    xove.press("Save");
    assert_eq!(times.get(), 1);
    settings.set_saving(true);
    settle();
    assert!(
        xove.off("Saving")
            && xove.off("The room's name")
            && xove.off("The room's description")
            && xove.off("Ask to join")
    );
}

#[test]
fn what_is_being_saved_isnt_said_to_be_lost() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner), room("TWO")]);
    let settings = RoomSettings::get(&xove.window);
    xove.general("ONE");
    settings.set_name("Films".into());
    settings.set_saving(true);
    settle();
    xove.window.invoke_go("TWO".into(), SettingsPage::None);
    settle();
    assert!(!xove.there(LOST));
}

#[test]
fn signing_out_says_what_isnt_saved_too() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.window.set_me("Hugo".into());
    xove.general("ONE");
    RoomSettings::get(&xove.window).set_name("Films".into());
    xove.press("Hugo");
    xove.press("Sign out");
    assert!(xove.there("Sign out?"));
    assert!(xove.there(LOST));
}

#[test]
fn closing_the_window_asks_only_when_something_isnt_saved() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let did = closed.clone();
    xove.window.on_close_anyway(move || did.set(true));
    xove.general("ONE");
    assert!(xove.window.invoke_may_close());
    RoomSettings::get(&xove.window).set_name("Films".into());
    settle();
    assert!(!xove.window.invoke_may_close());
    settle();
    assert!(xove.there("Close Xovê?") && xove.there(LOST));
    xove.key(Key::Escape);
    assert!(!xove.there("Close Xovê?") && !closed.get());
    assert!(!xove.window.invoke_may_close());
    settle();
    xove.press("Close");
    assert!(closed.get());
}

#[test]
fn xoves_own_settings_are_a_page_and_what_is_chosen_there_counts_at_once() {
    let xove = Xove::new(vec![mine("Sofa", Role::Owner)]);
    let mine = ThisComputer::get(&xove.window);
    // Windows says what it really has, each time the page opens.
    let (looks, looked) = counts();
    mine.on_look(looked);
    let chosen = Rc::new(std::cell::RefCell::new(Vec::new()));
    let (starts, stays) = (chosen.clone(), chosen.clone());
    mine.on_start_with_windows(move |on| starts.borrow_mut().push(("starts", on)));
    mine.on_close_to_tray(move |on| stays.borrow_mut().push(("stays", on)));
    xove.press("Settings");
    settle();
    assert_eq!((xove.page(), looks.get()), (SettingsPage::Computer, 1));
    xove.press("Start with Windows");
    xove.press("Close to tray");
    assert_eq!(*chosen.borrow(), [("starts", true), ("stays", false)]);
    let stays = all(&xove.window, "Close to tray").next().unwrap();
    assert_eq!(
        stays.accessible_description().unwrap(),
        "Closing the window exits Xovê and ends any active share."
    );
    assert!(!xove.there("Save"));
    // It's no room's, so nothing that happens to one closes it.
    xove.news(|now| now.rooms.clear());
    assert_eq!(xove.page(), SettingsPage::Computer);
    xove.press("Home");
    settle();
    assert_eq!(xove.page(), SettingsPage::None);
    // From a room with something not saved it asks, as any other way out does.
    xove.news(|now| now.rooms = vec![self::mine("Sofa", Role::Owner)]);
    xove.general("Sofa");
    RoomSettings::get(&xove.window).set_name("Couch".into());
    settle();
    xove.press("Settings");
    settle();
    assert_eq!(xove.page(), SettingsPage::General);
    assert!(xove.there(LOST));
}

#[test]
fn crash_logs_are_in_settings_only_once_there_was_a_crash() {
    let folder = tempfile::tempdir().unwrap();
    // The everyday log is always there.
    std::fs::write(folder.path().join(crate::log::XOVE), "Xovê's log, 1\r\n").unwrap();
    let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
    let xove = Xove::new(vec![mine("Sofa", Role::Owner)]);
    let begins = || {
        let opened = opened.clone();
        crate::has_crash_logs(&xove.window, Some(folder.path()), move |folder| {
            opened.borrow_mut().push(folder.to_owned());
        });
        settle();
    };
    xove.press("Settings");
    begins();
    assert!(xove.there("Close to tray") && !xove.there("Open folder"));

    let crash = crate::crash::Crash {
        error: Some("no device".into()),
        ..Default::default()
    };
    crash.write(&folder.path().join(crate::crash::FILE)).unwrap();
    begins();
    let when = crate::crash::last_was(folder.path()).unwrap();
    let says = format!("Last record: {when}. Names, messages and window titles are never included.");
    assert!(xove.there(&says), "{says}");
    let middle = |name: &str| {
        let button = all(&xove.window, name).next().unwrap();
        button.absolute_position().y + button.size().height / 2.0
    };
    assert!((middle("Copy the crash log") - middle("Open folder")).abs() < 0.5);
    xove.press("Open folder");
    assert_eq!(*opened.borrow(), [folder.path()]);
    // What it copies is there only after it was read, and then the button says so for two seconds.
    let this = ThisComputer::get(&xove.window);
    let asked = counts();
    this.on_asks_for_crash_log(asked.1);
    xove.press("Copy the crash log");
    assert_eq!(asked.0.get(), 1);
    assert!(!xove.there("Copied"));
    this.set_crash_log(crate::Copies {
        turn: 1,
        words: "the crash".into(),
    });
    settle();
    assert!(xove.there("Copied"));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(2100));
    assert!(xove.there("Copy the crash log") && !xove.there("Copied"));
}

#[test]
fn what_windows_says_is_chosen_on_a_page_of_its_own() {
    let xove = Xove::new(vec![mine("Sofa", Role::Owner), room("Racing")]);
    let page = crate::Notifications::get(&xove.window);
    let (looks, looked) = counts();
    page.on_look(looked);
    let (changes, changed) = counts();
    page.on_changed_it(changed);
    let (opens, opened) = counts();
    page.on_open_windows_settings(opened);
    let picked = Rc::new(std::cell::RefCell::new(Vec::new()));
    let picks = picked.clone();
    page.on_pick(move |room, on| picks.borrow_mut().push((room.to_string(), on)));
    page.on_picked(|_, _| true);
    xove.press("Settings");
    settle();
    xove.press("Notifications");
    settle();
    assert_eq!((xove.page(), looks.get()), (SettingsPage::Notifications, 1));
    let under = all(&xove.window, "Windows notifications").find_map(|one| one.accessible_description());
    assert_eq!(under.unwrap(), "While Xovê is out of sight.");
    let switches = |name: &str| {
        all(&xove.window, name)
            .filter(|one| one.accessible_checked() == Some(true))
            .count()
    };
    assert_eq!(switches("Racing"), 0, "only with the rooms I pick");
    page.set_live(1);
    settle();
    let racing = all(&xove.window, "Racing")
        .find(|one| one.accessible_checked() == Some(true))
        .unwrap();
    racing.invoke_accessible_default_action();
    assert_eq!(*picked.borrow(), [("Racing".to_owned(), false)]);
    xove.press("A seat for me");
    xove.press("Requests to join");
    assert_eq!(
        (changes.get(), page.get_seat(), page.get_asks()),
        (2, false, false)
    );
    // All off: the others say so, and can't be pressed.
    xove.press("Windows notifications");
    settle();
    assert!(!page.get_all() && switches("Racing") == 0);
    xove.press("A seat for me");
    assert!(!page.get_seat());
    page.set_blocked(true);
    settle();
    assert!(xove.there("Turned off in Windows."));
    xove.press("Open Windows settings");
    assert_eq!(opens.get(), 1);
    xove.press("This computer");
    settle();
    assert_eq!(xove.page(), SettingsPage::Computer);
}

#[test]
fn every_way_out_of_general_asks_about_what_isnt_saved() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner), room("TWO")]);
    let settings = RoomSettings::get(&xove.window);
    xove.general("ONE");
    settings.set_name("Films".into());
    settle();
    let ways: [(&str, &dyn Fn()); 6] = [
        ("Members", &|| xove.press("Members")),
        ("Invites", &|| xove.press("Invites")),
        ("back to the room", &|| xove.press("Back to the room")),
        ("Home", &|| xove.window.invoke_go("".into(), SettingsPage::None)),
        ("another room", &|| {
            xove.window.invoke_go("TWO".into(), SettingsPage::None)
        }),
        ("a link", &|| xove.window.invoke_go_to_gate(GateStep::Invite)),
    ];
    for (name, goes) in ways {
        goes();
        settle();
        assert!(xove.there(LOST), "{name}");
        xove.key(Key::Escape);
        assert!(!xove.there(LOST));
        assert_eq!(
            (settings.get_name(), xove.page()),
            ("Films".into(), SettingsPage::General),
            "{name}"
        );
    }
}

#[test]
fn taking_a_rooms_picture_away_asks_first_as_my_own_does() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let (times, count) = counts();
    xove.window.on_remove_room_picture(count);
    xove.general("ONE");
    let picture = Image::from_rgba8_premultiplied(xove_design::Picture::new(4, 4));
    xove.window.set_open_room(RailRoom {
        picture,
        ..xove.window.get_open_room()
    });
    settle();
    xove.press("Change the room's picture");
    xove.press("Remove the room's picture");
    settle();
    assert_eq!(times.get(), 0);
    assert!(xove.there("Remove the room's picture?"));
    xove.press("Remove");
    assert_eq!(times.get(), 1);
}

#[test]
fn a_room_is_deleted_only_by_its_exact_name_and_once() {
    let xove = Xove::new(vec![mine("Sofá", Role::Owner)]);
    let (times, count) = counts();
    xove.window.on_delete_room(count);
    xove.general("Sofá");
    xove.press("Delete the room");
    for wrong in ["", "Sofa", "sofá", "Sofá "] {
        xove.write("Type Sofá to confirm", wrong);
        xove.key(Key::Return);
        assert!(xove.off("Delete room") && times.get() == 0, "{wrong:?}");
    }
    xove.write("Type Sofá to confirm", "Sofá");
    let delete = all(&xove.window, "Delete room").last().unwrap();
    delete.invoke_accessible_default_action();
    delete.invoke_accessible_default_action();
    settle();
    assert_eq!(times.get(), 1);
    xove.press("Delete the room");
    assert!(xove.off("Delete room"), "nothing is left written");
}

#[test]
fn whoever_no_longer_looks_after_the_room_loses_the_page_and_its_question() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.general("ONE");
    xove.press("Delete the room");
    assert!(xove.there("Delete ONE?"));
    xove.news(|now| now.rooms[0].role = Role::Member);
    assert!(!xove.there("Delete ONE?"));
    assert_eq!(
        (xove.page(), xove.window.get_open()),
        (SettingsPage::Members, "ONE".into())
    );
}

/// From here on things move, as for most people.
fn with_motion(xove: &Xove) {
    set_motion_preference(MotionPreference::NoPreference);
    Scene::get(&xove.window).set_still(false);
}

/// As the window is drawn while it passes: only what was read before can move.
fn pass(xove: &Xove, millis: u64) {
    for _ in 0..millis / 10 {
        let _ = xove.there("Home");
        mock_elapsed_time(Duration::from_millis(10));
    }
}

fn seen(xove: &Xove, name: &str) -> f32 {
    let piece = all(&xove.window, name).next();
    piece.map_or(0.0, |piece| piece.computed_opacity())
}

fn top(xove: &Xove, name: &str) -> f32 {
    all(&xove.window, name).next().expect(name).absolute_position().y
}

/// The news, before anything has moved.
fn at_once(xove: &Xove, change: impl FnOnce(&mut Now)) {
    xove.now.send_modify(change);
    let now = xove.now.borrow().clone();
    show(&xove.window, &xove.model, &now, &Pictures::default());
}

#[test]
fn a_deleted_room_leaves_the_bar_little_by_little_and_the_next_ones_glide_up() {
    let xove = Xove::new(["ONE", "TWO", "THREE"].map(room).into());
    with_motion(&xove);
    let chosen = Rc::new(Cell::new(0));
    let count = chosen.clone();
    xove.window.on_choose_room(move |_| count.set(count.get() + 1));
    let (two, three) = (top(&xove, "TWO"), top(&xove, "THREE"));
    assert_eq!(seen(&xove, "TWO"), 1.0);
    let x = all(&xove.window, "TWO").next().unwrap().absolute_position().x;
    at_once(&xove, |now| drop(now.rooms.remove(1)));
    assert_eq!(xove.model.row_count(), 2, "it's no room of mine from now on");
    pass(&xove, 60);
    let fades = seen(&xove, "TWO");
    assert!(fades > 0.0 && fades < 1.0, "{fades}");
    assert_eq!((top(&xove, "TWO"), top(&xove, "THREE")), (two, three));
    let position = LogicalPosition::new(x + 10.0, two + 10.0);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        xove.window.window().dispatch_event(event);
    }
    all(&xove.window, "TWO")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(chosen.get(), 0, "it can't be pressed any more");
    pass(&xove, 140);
    assert!(!xove.there("TWO"));
    let glides = top(&xove, "THREE");
    assert!(glides < three && glides > two, "{two} {glides} {three}");
    settle();
    assert_eq!(top(&xove, "THREE"), two);
}

#[test]
fn a_room_that_comes_back_while_it_leaves_stays_in_the_bar() {
    let xove = Xove::new(["ONE", "TWO", "THREE"].map(room).into());
    with_motion(&xove);
    let two = top(&xove, "TWO");
    assert_eq!(seen(&xove, "TWO"), 1.0);
    let mut kept = None;
    at_once(&xove, |now| kept = Some(now.rooms.remove(1)));
    pass(&xove, 60);
    let mut last = seen(&xove, "TWO");
    assert!(last > 0.0 && last < 1.0, "{last}");
    at_once(&xove, |now| now.rooms.insert(1, kept.unwrap()));
    for _ in 0..30 {
        pass(&xove, 10);
        let now = seen(&xove, "TWO");
        assert!(now >= last && top(&xove, "TWO") == two, "{last} {now}");
        last = now;
    }
    assert_eq!(seen(&xove, "TWO"), 1.0);
}

#[test]
fn without_motion_a_deleted_room_is_gone_from_the_bar_at_once() {
    let xove = Xove::new(["ONE", "TWO", "THREE"].map(room).into());
    Scene::get(&xove.window).set_still(true);
    let two = top(&xove, "TWO");
    at_once(&xove, |now| drop(now.rooms.remove(1)));
    assert!(!xove.there("TWO"));
    assert_eq!(top(&xove, "THREE"), two);
}

#[test]
fn a_member_and_an_invite_that_are_gone_fade_out_and_the_ones_under_them_close_the_gap() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let screen = Invites::get(&xove.window);
    let invite = |id: &str| InviteRow {
        id: id.into(),
        code: id.into(),
        by: "Ana".into(),
        ..Default::default()
    };
    let invites = Rc::new(VecModel::from(vec![invite("FIRST"), invite("LAST")]));
    screen.set_known(true);
    screen.set_unused(ModelRc::from(invites.clone()));
    xove.members(&[("Leo", Role::Member), ("Rafa", Role::Member)]);
    let members = RoomSettings::get(&xove.window).get_members();
    let members = members.as_any().downcast_ref::<VecModel<Member>>().unwrap();
    for (page, goes, stays) in [
        (SettingsPage::Members, "Remove Leo", "Remove Rafa"),
        (SettingsPage::Invites, "Revoke FIRST", "Revoke LAST"),
    ] {
        xove.goes("ONE", page);
        with_motion(&xove);
        let (first, last) = (top(&xove, goes), top(&xove, stays));
        assert_eq!(seen(&xove, goes), 1.0);
        // As the app does it: still there, on its way out, and then not.
        if page == SettingsPage::Members {
            let row = members.row_data(0).unwrap();
            members.set_row_data(0, Member { leaves: true, ..row });
        } else {
            let row = invites.row_data(0).unwrap();
            invites.set_row_data(0, InviteRow { leaves: true, ..row });
        }
        pass(&xove, 60);
        let fades = seen(&xove, goes);
        assert!(fades > 0.0 && fades < 1.0 && xove.off(goes), "{goes}: {fades}");
        assert_eq!((top(&xove, goes), top(&xove, stays)), (first, last));
        pass(&xove, 90);
        assert_eq!(seen(&xove, goes), 0.0);
        if page == SettingsPage::Members {
            members.remove(0);
        } else {
            invites.remove(0);
        }
        pass(&xove, 40);
        let glides = top(&xove, stays);
        assert!(glides < last && glides > first, "{first} {glides} {last}");
        settle();
        assert_eq!(top(&xove, stays), first);
        set_motion_preference(MotionPreference::Reduced);
    }
}

#[test]
fn a_page_of_the_settings_fades_out_in_its_place_while_the_next_one_comes() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.members(&[("Ana", Role::Owner), ("Leo", Role::Member)]);
    xove.general("ONE");
    with_motion(&xove);
    let place = || {
        let button = all(&xove.window, "Delete the room").next().unwrap();
        (button.absolute_position(), button.size())
    };
    let before = place();
    let settings = RoomSettings::get(&xove.window);
    xove.window.invoke_go("ONE".into(), SettingsPage::Members);
    assert_eq!(
        settings.get_page(),
        SettingsPage::Members,
        "the choice acts at once"
    );
    pass(&xove, 60);
    let (goes, comes) = (seen(&xove, "Delete the room"), seen(&xove, "Leo"));
    assert!(goes > 0.0 && goes < 1.0 && comes > 0.0, "{goes} {comes}");
    assert!(place() == before, "it doesn't jump");
    let position = LogicalPosition::new(before.0.x + 10.0, before.0.y + 10.0);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        xove.window.window().dispatch_event(event);
    }
    settle();
    assert!(!xove.there("Delete ONE?"), "nothing in it can be pressed");
    assert!(!xove.there("Delete the room"));
    assert_eq!(seen(&xove, "Leo"), 1.0);
}

#[test]
fn an_enter_meant_for_the_page_that_leaves_saves_nothing() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.general("ONE");
    let (saved, count) = counts();
    let settings = RoomSettings::get(&xove.window);
    settings.on_save(count);
    let field = all(&xove.window, "The room's name").next().unwrap();
    let at = field.absolute_position();
    xove.click(at.x + 20.0, at.y + 15.0);
    with_motion(&xove);
    xove.window.invoke_go("ONE".into(), SettingsPage::Members);
    for text in [SharedString::from("x"), Key::Return.into()] {
        xove.window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text });
    }
    settle();
    assert_eq!((saved.get(), settings.get_name().as_str()), (0, "ONE"));
}

#[test]
fn whoever_may_no_longer_invite_loses_the_panel_and_the_page() {
    let xove = Xove::new(vec![mine("ONE", Role::Moderator)]);
    xove.goes("ONE", SettingsPage::None);
    xove.press("Invite people");
    assert!(xove.there("Create and copy a link"));
    xove.news(|now| now.rooms[0].role = Role::Member);
    let stayed = xove.there("Create and copy a link");
    if xove.there("Manage invites") {
        xove.press("Manage invites");
    }
    assert_eq!((stayed, xove.page()), (false, SettingsPage::None));
}

#[test]
fn a_moderator_who_becomes_the_owner_stays_on_the_invites() {
    let xove = Xove::new(vec![mine("ONE", Role::Moderator)]);
    xove.goes("ONE", SettingsPage::Invites);
    xove.news(|now| now.rooms[0].role = Role::Owner);
    assert_eq!(xove.page(), SettingsPage::Invites);
}

#[test]
fn a_room_that_goes_away_with_its_menu_open_leaves_nothing_stuck() {
    let xove = Xove::new(vec![mine("ONE", Role::Moderator), room("TWO")]);
    for way in ["ONE, room menu", "Invite people"] {
        xove.goes("ONE", SettingsPage::None);
        xove.press(way);
        xove.news(|now| now.rooms.retain(|room| room.code != "ONE"));
        assert_eq!(xove.window.get_open(), "", "{way}");
        assert!(
            !xove.there("Remove from my rooms") && !xove.there("Manage invites"),
            "{way}"
        );
        xove.press("Add a room");
        xove.press("Create a room");
        assert!(xove.there(OWNER_OF_IT), "{way}");
        xove.key(Key::Escape);
        assert!(!xove.there(OWNER_OF_IT), "{way}");
        xove.news(|now| now.rooms.insert(0, mine("ONE", Role::Moderator)));
    }
}

#[test]
fn a_favorite_is_asked_for_from_the_menu_which_then_offers_the_way_back() {
    let xove = Xove::new(vec![room("ONE")]);
    let asked = Rc::new(Cell::new(None));
    let into = asked.clone();
    xove.window.on_mark_favorite(move |on| into.set(Some(on)));
    xove.goes("ONE", SettingsPage::None);
    xove.press("ONE, room menu");
    xove.press("Add to favorites");
    assert_eq!(asked.get(), Some(true));
    xove.news(|now| now.rooms[0].favorite = true);
    xove.press("ONE, room menu");
    xove.press("Remove from favorites");
    assert_eq!(asked.get(), Some(false));
}

#[test]
fn the_owners_role_opens_nothing_and_they_cant_be_removed() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.goes("ONE", SettingsPage::Members);
    xove.members(&[("Ana", Role::Owner)]);
    assert!(xove.off("Ana's role: Owner") && !xove.there("Remove"));
}

#[test]
fn a_role_that_is_already_theirs_is_asked_for_by_nobody() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let (times, count) = counts();
    RoomSettings::get(&xove.window).on_give(move |_, _| count());
    xove.goes("ONE", SettingsPage::Members);
    xove.members(&[("Ana", Role::Owner), ("Leo", Role::Member)]);
    xove.press("Leo's role: Member");
    xove.press("Member");
    assert_eq!(times.get(), 0);
    xove.press("Leo's role: Member");
    xove.press("Moderator");
    assert_eq!(times.get(), 1);
}

#[test]
fn a_member_who_goes_while_their_role_is_being_chosen_takes_only_the_menu() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.goes("ONE", SettingsPage::Members);
    let all_of_them = [
        ("Ana", Role::Owner),
        ("Leo", Role::Member),
        ("Rafa", Role::Member),
    ];
    for motion in [MotionPreference::Reduced, MotionPreference::NoPreference] {
        for goes in ["Leo", "Rafa"] {
            for closing in [false, true] {
                xove.members(&all_of_them);
                settle();
                set_motion_preference(motion);
                // By the mouse, so that the keyboard is on it too.
                let role = all(&xove.window, &format!("{goes}'s role: Member"))
                    .next()
                    .unwrap();
                let (at, size) = (role.absolute_position(), role.size());
                xove.click(at.x + size.width / 2.0, at.y + size.height / 2.0);
                assert!(xove.there("Moderator"));
                if closing {
                    let text: SharedString = Key::Escape.into();
                    let window = xove.window.window();
                    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                    window.dispatch_event(WindowEvent::KeyReleased { text });
                    mock_elapsed_time(Duration::from_millis(30));
                }
                // Their row alone goes, as when the list is read again.
                let rows = RoomSettings::get(&xove.window).get_members();
                let rows = rows.as_any().downcast_ref::<VecModel<Member>>().unwrap();
                rows.remove(all_of_them.iter().position(|(name, _)| *name == goes).unwrap());
                settle();
                assert!(!xove.there("Moderator") && !xove.there(&format!("{goes}'s role: Member")));
                assert!(xove.there("Ana's role: Owner"));
                set_motion_preference(MotionPreference::Reduced);
            }
        }
    }
}

#[test]
fn long_names_and_many_members_keep_their_buttons_in_the_smallest_window() {
    let xove = Xove::of(window(), vec![mine("ONE", Role::Owner)], 1280.0, 720.0);
    xove.goes("ONE", SettingsPage::Members);
    let names: Vec<_> = (0..20)
        .map(|number| format!("{}{number:02}", "W".repeat(30)))
        .collect();
    let people: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), Role::Moderator))
        .collect();
    xove.members(&people);
    let removes = |name: &String| all(&xove.window, &format!("Remove {name}")).next();
    let rows: Vec<_> = names
        .iter()
        .filter_map(|name| Some((name, removes(name)?)))
        .collect();
    assert!(rows.len() > 5, "those that fit");
    for (name, remove) in rows {
        let role = all(&xove.window, &format!("{name}'s role: Moderator"))
            .next()
            .unwrap();
        let ends = role.absolute_position().x + role.size().width;
        assert!(ends < remove.absolute_position().x, "{name}");
        assert!(
            remove.absolute_position().x + remove.size().width <= 1280.0,
            "{name}"
        );
    }
}

#[test]
fn a_screen_reader_hears_whom_each_button_of_a_list_is_about() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.goes("ONE", SettingsPage::Members);
    xove.members(&[("Ana", Role::Owner), ("Leo", Role::Member), ("Lia", Role::Member)]);
    assert!(xove.there("Remove Leo") && xove.there("Remove Lia"));
    assert!(!xove.there("Remove") && !xove.there("Remove Ana"));
}

#[test]
fn a_message_with_many_lines_stays_in_its_row() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.goes("ONE", SettingsPage::Invites);
    let asks = Invites::get(&xove.window);
    asks.set_known(true);
    asks.set_asks(ModelRc::new(VecModel::from(vec![AskRow {
        code: "CAIO".into(),
        name: "Caio".into(),
        initials: "C".into(),
        message: "Hi!\nIt's Caio.\nFrom the Friday group.\nRafa told me.\nThanks!\nCaio".into(),
        since: "Today".into(),
        ..Default::default()
    }])));
    settle();
    let row = all(&xove.window, "Caio").max_by(|one, other| one.size().width.total_cmp(&other.size().width));
    let row = row.unwrap();
    let words = row.query_descendants().match_inherits("Words").find_all();
    let tallest = words.iter().map(|one| one.size().height).fold(0.0, f32::max);
    assert!(tallest <= row.size().height, "{tallest} in {}", row.size().height);
}
#[test]
fn a_question_about_a_room_with_a_long_name_is_whole() {
    let name = "Sexta-feira de filmes e jogos";
    let xove = Xove::new(vec![mine(name, Role::Owner)]);
    xove.general(name);
    xove.press("Delete the room");
    let title = ElementHandle::find_by_element_id(&xove.window, "Dialog::question");
    let title = title.map(|one| one.size()).next().unwrap();
    assert!(title.width >= 337.0 || title.height > 30.0, "{title:?}");
}

#[test]
fn an_invite_by_someone_else_can_be_revoked_but_not_copied() {
    let xove = Xove::new(vec![mine("ONE", Role::Moderator)]);
    xove.goes("ONE", SettingsPage::Invites);
    let screen = Invites::get(&xove.window);
    screen.set_known(true);
    let row = |id: &str, code: &str, link: &str| InviteRow {
        id: id.into(),
        code: code.into(),
        link: link.into(),
        by: "W".repeat(32).into(),
        says: "Expires in 1 day".into(),
        ..Default::default()
    };
    let before = all(&xove.window, "Copy link").count();
    screen.set_unused(ModelRc::new(VecModel::from(vec![
        row("1", "K7Q2-PX9M", "https://xove.app/i/K7Q2-PX9M"),
        row("2", "", ""),
    ])));
    settle();
    let one = |name: &str| all(&xove.window, name).count() == 1;
    assert!(one("Revoke K7Q2-PX9M") && one(&format!("Revoke an invite by {}", "W".repeat(32))));
    assert!(one("Copy link of K7Q2-PX9M"));
    assert_eq!(all(&xove.window, "Copy link").count(), before);
}

const MINE: &str = r#"{"id":"1","code":"K7Q2PX9M","state":"OPEN","by":null,"madeAt":"2026-12-28T10:00:00Z",
    "endsAt":"2099-01-01T00:00:00Z","usedBy":null,"usedAt":null}"#;

#[test]
fn the_link_of_a_revoked_invite_isnt_offered_any_more() {
    alone("the_link_of_a_revoked_invite_isnt_offered_any_more", || {
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, changes) = made_up::api(|what| match what {
            "POST /api/rooms/ONE/invites" => Answer::ok(MINE),
            "DELETE /api/rooms/ONE/invites/1" => Answer::no(204),
            _ => Answer::ok("[]"),
        });
        let xove = alive(vec![mine("ONE", Role::Moderator)]);
        let toasts = signing::toasts(&xove.window);
        invites::tests::listen(&xove.window, work.handle(), &api, xove.now.subscribe(), &toasts);
        made_up::run(async move {
            let screen = Invites::get(&xove.window);
            xove.window.invoke_go("ONE".into(), SettingsPage::None);
            xove.window.invoke_go("ONE".into(), SettingsPage::Invites);
            screen.invoke_make(1);
            until("it's made", || !screen.get_link().is_empty()).await;
            screen.invoke_revoke("1".into());
            until("it's revoked", || screen.get_busy_with().is_empty()).await;
            pause().await;
            assert_eq!(
                changes.lock().unwrap().last().unwrap().what,
                "DELETE /api/rooms/ONE/invites/1"
            );
            assert_eq!(xove.toast(), "", "nothing went wrong");
            assert_eq!(screen.get_link(), "");
            let _ = slint::quit_event_loop();
        });
    });
}

#[test]
fn an_invite_that_fails_after_its_panel_closed_is_still_said() {
    alone(
        "an_invite_that_fails_after_its_panel_closed_is_still_said",
        || {
            static WAITS: AtomicBool = AtomicBool::new(true);
            let work = tokio::runtime::Runtime::new().unwrap();
            let (api, changes) = made_up::api(|_| {
                while WAITS.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                refuses("Not now.")
            });
            let xove = alive(vec![mine("ONE", Role::Moderator)]);
            let toasts = signing::toasts(&xove.window);
            invites::tests::listen(&xove.window, work.handle(), &api, xove.now.subscribe(), &toasts);
            made_up::run(async move {
                let window = &xove.window;
                window.invoke_go("ONE".into(), SettingsPage::None);
                room_settings::tests::press(window, "Invite people").await;
                room_settings::tests::press(window, "Create and copy a link").await;
                let text: SharedString = Key::Escape.into();
                window.window().dispatch_event(WindowEvent::KeyPressed { text });
                until("the panel closed", || !xove.there("Create and copy a link")).await;
                WAITS.store(false, SeqCst);
                until("it's asked", || !changes.lock().unwrap().is_empty()).await;
                pause().await;
                assert_eq!(xove.toast(), "Not now.");
                let _ = slint::quit_event_loop();
            });
        },
    );
}

#[test]
fn an_answer_to_an_earlier_save_changes_nothing_thats_typed_since() {
    alone(
        "an_answer_to_an_earlier_save_changes_nothing_thats_typed_since",
        || {
            static WAITS: AtomicBool = AtomicBool::new(true);
            let work = tokio::runtime::Runtime::new().unwrap();
            let (api, _changes) = made_up::api(|what| {
                while what.starts_with("PUT") && WAITS.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Answer::ok(if what.starts_with("PUT") {
                    r#"{"code":"ONE","name":"Films","picture":null,"asking":false}"#
                } else {
                    "[]"
                })
            });
            let xove = alive(vec![mine("ONE", Role::Owner)]);
            let toasts = signing::toasts(&xove.window);
            room_settings::tests::listen(&xove.window, work.handle(), &api, xove.now.subscribe(), &toasts);
            made_up::run(async move {
                let window = &xove.window;
                let settings = RoomSettings::get(window);
                for typed in ["Music", ""] {
                    WAITS.store(true, SeqCst);
                    window.invoke_go("ONE".into(), SettingsPage::None);
                    window.invoke_go("ONE".into(), SettingsPage::General);
                    let before = settings.get_saved_name();
                    assert_ne!(before, "Films");
                    settings.set_name("Films".into());
                    settings.invoke_save();
                    pause().await;
                    window.invoke_go("ONE".into(), SettingsPage::None);
                    window.invoke_go("ONE".into(), SettingsPage::General);
                    assert_eq!(settings.get_name(), before, "opened again");
                    if !typed.is_empty() {
                        settings.set_name(typed.into());
                    }
                    WAITS.store(false, SeqCst);
                    until("it's saved", || settings.get_saved_name() == "Films").await;
                    let shows = if typed.is_empty() { "Films" } else { typed };
                    assert_eq!(settings.get_name(), shows);
                    settings.set_name("Films".into());
                }
                let _ = slint::quit_event_loop();
            });
        },
    );
}

#[test]
fn news_dont_close_what_is_open_on_home() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    xove.goes("ONE", SettingsPage::None);
    xove.window.invoke_go("".into(), SettingsPage::None);
    settle();
    assert_eq!(xove.window.get_open(), "");
    xove.press("Add a room");
    assert!(xove.there("Create a room"));
    xove.news(|now| now.rooms[0].people += 1);
    assert!(xove.there("Create a room"));
}

#[test]
fn a_picture_that_fails_after_a_link_closed_its_dialog_is_still_said() {
    alone(
        "a_picture_that_fails_after_a_link_closed_its_dialog_is_still_said",
        || {
            static WAITS: AtomicBool = AtomicBool::new(true);
            let work = tokio::runtime::Runtime::new().unwrap();
            let (api, changes) = made_up::api(|_| {
                while WAITS.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                refuses("Not now.")
            });
            let xove = alive(vec![mine("ONE", Role::Owner)]);
            let (core, _still) = live::start(api.clone());
            let toasts = signing::toasts(&xove.window);
            room_settings::connect(&xove.window, work.handle(), &api, &core, &toasts);
            made_up::run(async move {
                let window = &xove.window;
                window.invoke_go("ONE".into(), SettingsPage::None);
                window.invoke_go("ONE".into(), SettingsPage::General);
                let settings = RoomSettings::get(window);
                settings.set_name(settings.get_saved_name());
                room_settings::tests::press(window, "Change the room's picture").await;
                until("its dialog", || xove.there("Everyone in the room sees it.")).await;
                window.invoke_remove_room_picture();
                window.invoke_go_to_gate(GateStep::Invite);
                until("it closed", || !xove.there("Everyone in the room sees it.")).await;
                WAITS.store(false, SeqCst);
                until("it's asked", || !changes.lock().unwrap().is_empty()).await;
                pause().await;
                assert_eq!(xove.toast(), "Not now.");
                let _ = slint::quit_event_loop();
            });
        },
    );
}

#[test]
fn revoking_an_invite_asks_first() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let screen = Invites::get(&xove.window);
    let revoked = Rc::new(std::cell::RefCell::new(Vec::new()));
    let said = revoked.clone();
    screen.on_revoke(move |id| said.borrow_mut().push(id.to_string()));
    let row = |id: &str, code: &str| InviteRow {
        id: id.into(),
        code: code.into(),
        by: "Ana".into(),
        ..Default::default()
    };
    screen.set_known(true);
    let rows = vec![row("1", "K7Q2-PX9M"), row("2", "")];
    screen.set_unused(ModelRc::new(VecModel::from(rows)));
    xove.goes("ONE", SettingsPage::Invites);
    for (button, title, id) in [
        ("Revoke K7Q2-PX9M", "Revoke K7Q2-PX9M?", "1"),
        ("Revoke an invite by Ana", "Revoke an invite by Ana?", "2"),
    ] {
        xove.press(button);
        assert!(xove.there(title) && revoked.borrow().is_empty(), "{title}");
        // The keyboard starts on what does nothing.
        xove.key(Key::Return);
        assert!(!xove.there(title) && revoked.borrow().is_empty(), "{title}");
        xove.press(button);
        xove.press("Revoke");
        assert_eq!(revoked.take(), [id]);
        assert!(!xove.there(title));
    }
}

#[test]
fn a_list_of_a_room_thats_on_its_way_isnt_an_empty_page() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let (screen, settings) = (Invites::get(&xove.window), RoomSettings::get(&xove.window));
    screen.set_known(false);
    settings.set_members(ModelRc::default());
    for page in [SettingsPage::Members, SettingsPage::Invites] {
        xove.goes("ONE", page);
        settle();
        assert!(xove.there("Loading"), "{page:?}");
    }
    screen.set_known(true);
    settle();
    assert!(!xove.there("Loading"));
    xove.members(&[("Ana", Role::Owner)]);
    xove.goes("ONE", SettingsPage::Members);
    assert!(!xove.there("Loading"));
}

#[test]
fn trying_again_waits_for_its_answer() {
    alone("trying_again_waits_for_its_answer", || {
        static WAITS: AtomicBool = AtomicBool::new(false);
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, _changes) = made_up::api(|_| {
            while WAITS.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Answer::no(500)
        });
        let xove = alive(vec![mine("ONE", Role::Owner)]);
        let toasts = signing::toasts(&xove.window);
        invites::tests::listen(&xove.window, work.handle(), &api, xove.now.subscribe(), &toasts);
        room_settings::tests::listen(&xove.window, work.handle(), &api, xove.now.subscribe(), &toasts);
        made_up::run(async move {
            for page in [SettingsPage::Members, SettingsPage::Invites] {
                xove.window.invoke_go("ONE".into(), SettingsPage::None);
                xove.window.invoke_go("ONE".into(), page);
                until("it wasn't read", || xove.there("Try again")).await;
                WAITS.store(true, SeqCst);
                room_settings::tests::press(&xove.window, "Try again").await;
                until("it says so", || xove.there("Trying again")).await;
                assert!(xove.off("Trying again"), "{page:?}");
                WAITS.store(false, SeqCst);
                until("it can be asked again", || {
                    xove.there("Try again") && !xove.off("Try again")
                })
                .await;
            }
            let _ = slint::quit_event_loop();
        });
    });
}

#[test]
fn a_screen_reader_hears_what_whoever_asks_wrote_and_what_each_row_says() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let screen = Invites::get(&xove.window);
    let ask = |name: &str, message: &str| AskRow {
        code: name.into(),
        name: name.into(),
        tag: "9XWT-H3NB".into(),
        message: message.into(),
        since: "Yesterday".into(),
        ..Default::default()
    };
    screen.set_known(true);
    let asks = vec![ask("Caio", "Rafa's friend"), ask("Gil", "")];
    screen.set_asks(ModelRc::new(VecModel::from(asks)));
    let about = |name: &str| {
        all(&xove.window, name)
            .filter_map(|one| one.accessible_description())
            .find(|says| !says.is_empty())
    };
    xove.goes("ONE", SettingsPage::Invites);
    assert_eq!(about("Caio").unwrap(), "Rafa's friend. Yesterday");
    assert_eq!(about("Gil").unwrap(), "9XWT-H3NB. Yesterday");
    xove.members(&[("Ana", Role::Owner)]);
    xove.goes("ONE", SettingsPage::Members);
    assert!(about("Ana").unwrap().contains("Owner"));
}

#[test]
fn a_long_name_on_the_pages_of_a_room_is_cut_and_says_itself_whole() {
    let xove = Xove::new(vec![mine("ONE", Role::Owner)]);
    let long = "Maximiliana Aparecida dos Santos";
    xove.members(&[(long, Role::Owner)]);
    xove.goes("ONE", SettingsPage::Members);
    // In its row, and not the rest of the names.
    let row = all(&xove.window, long).next().unwrap().absolute_position().y;
    let names: Vec<_> = ElementHandle::find_by_element_type_name(&xove.window, "LongName").collect();
    let name = names
        .iter()
        .find(|name| (0.0..80.0).contains(&(name.absolute_position().y - row)))
        .unwrap_or_else(|| {
            let places: Vec<_> = names
                .iter()
                .map(|one| (one.absolute_position(), one.size()))
                .collect();
            panic!("row at {row}, names at {places:?}")
        });
    let (at, size) = (name.absolute_position(), name.size());
    let position = LogicalPosition::new(at.x + 20.0, at.y + size.height / 2.0);
    xove.window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    settle();
    settle();
    let hint = Hinting::get(&xove.window);
    assert!(hint.get_on());
    assert_eq!(hint.get_name(), long);
}

const LONG_ASK: &str = "Hi! I'm Caio, Rafa's friend from the Friday group. We played together last month and Rafa told me you all watch the races here on Sundays. I can bring my own screen too, I have the onboard cameras of the whole season. If it's only for people you already know, no problem at all, just tell Rafa and I'll wait for the next one. Thank you!";
const OPENS: &str = "Message from Caio";

fn asker(name: &str, message: &str) -> AskRow {
    AskRow {
        code: name.to_uppercase().into(),
        name: name.into(),
        tag: "9XWT-H3NB".into(),
        initials: "C".into(),
        message: message.split_whitespace().collect::<Vec<_>>().join(" ").into(),
        whole: message.into(),
        since: "5 minutes ago".into(),
        ..Default::default()
    }
}

/// The Invites page with these requests, in a window this big, and the list they're in.
fn asked_by(size: (f32, f32), asks: Vec<AskRow>) -> (Xove, Rc<VecModel<AskRow>>) {
    let window = window();
    let xove = Xove::of(window, vec![mine("ONE", Role::Owner)], size.0, size.1);
    Scene::get(&xove.window).set_still(false);
    let screen = Invites::get(&xove.window);
    screen.set_known(true);
    let asks = Rc::new(VecModel::from(asks));
    screen.set_asks(ModelRc::from(asks.clone()));
    xove.goes("ONE", SettingsPage::Invites);
    settle();
    (xove, asks)
}

/// Where the piece with this name is: its top, its height and its width.
fn place_of(xove: &Xove, name: &str) -> (f32, f32, f32) {
    let it = all(&xove.window, name)
        .max_by(|one, other| one.size().width.total_cmp(&other.size().width))
        .expect(name);
    (it.absolute_position().y, it.size().height, it.size().width)
}

/// The whole message of the first that's open.
fn seen_whole(xove: &Xove) -> Option<ElementHandle> {
    ElementHandle::find_by_element_id(&xove.window, "Asked::whole").next()
}

fn written(xove: &Xove) -> ElementHandle {
    seen_whole(xove).unwrap()
}

fn is_open(xove: &Xove) -> bool {
    all(&xove.window, OPENS)
        .next()
        .expect(OPENS)
        .accessible_expanded()
        == Some(true)
}

/// A click in the middle of the piece with this name, as a mouse does it.
fn click_on(xove: &Xove, name: &str) {
    let it = all(&xove.window, name).next().expect(name);
    let (at, size) = (it.absolute_position(), it.size());
    xove.click(at.x + size.width / 2.0, at.y + size.height.min(14.0) / 2.0);
}

#[test]
fn a_long_request_opens_in_its_row_and_closes() {
    let (xove, _) = asked_by((1920.0, 1080.0), vec![asker("Caio", LONG_ASK), asker("Lia", "")]);
    let answers = Rc::new(Cell::new(0));
    let count = answers.clone();
    Invites::get(&xove.window).on_answer(move |_, _| count.set(count.get() + 1));
    let places = || ["Caio", "Lia", "Decline Caio", "Let in Caio"].map(|name| place_of(&xove, name));
    let before = places();
    assert!(!is_open(&xove));
    click_on(&xove, OPENS);
    let open = places();
    assert!(is_open(&xove));
    // As tall as all of it, with the next one under it.
    let text = written(&xove);
    let ends = text.absolute_position().y + text.size().height;
    assert!(text.size().height > 80.0, "{:?}", text.size());
    assert!(ends + 10.0 < open[0].0 + open[0].1, "{ends} in {:?}", open[0]);
    assert!((open[1].0 - open[0].0 - open[0].1).abs() < 0.5, "{open:?}");
    // Its buttons stay where they are, and nothing pressed them.
    assert_eq!(before[2..], open[2..]);
    assert_eq!(answers.get(), 0);
    // Under its first line it isn't pressed, and on it it closes.
    let at = text.absolute_position();
    xove.click(at.x + 40.0, at.y + text.size().height - 6.0);
    assert!(is_open(&xove));
    click_on(&xove, OPENS);
    assert!(!is_open(&xove));
    assert_eq!(places(), before);
}

#[test]
fn only_a_request_thats_cut_opens() {
    let asks = vec![
        asker("Caio", "Rafa's friend,\nfrom the Friday group"),
        asker("Lia", ""),
    ];
    let (xove, asks) = asked_by((1920.0, 1080.0), asks);
    assert!(!xove.there(OPENS) && !xove.there("Message from Lia"));
    asks.set_row_data(0, asker("Caio", LONG_ASK));
    settle();
    assert!(xove.there(OPENS));
}

#[test]
fn a_long_request_opens_and_closes_with_the_keyboard() {
    let (xove, _) = asked_by((1920.0, 1080.0), vec![asker("Caio", LONG_ASK)]);
    let tall = place_of(&xove, "Caio").1;
    let on_it = || {
        let line = ElementHandle::find_by_element_type_name(&xove.window, "Written")
            .next()
            .unwrap();
        line.query_descendants()
            .match_type_name("Ring")
            .find_first()
            .is_some()
    };
    let tabs = (0..60).position(|_| {
        xove.key(Key::Tab);
        on_it()
    });
    assert!(tabs.is_some());
    xove.key(Key::Space);
    assert!(is_open(&xove));
    assert!(place_of(&xove, "Caio").1 > tall + 50.0);
    // Escape closes it, from its buttons too.
    xove.key(Key::Escape);
    assert!(!is_open(&xove));
    xove.key(Key::Return);
    assert!(is_open(&xove));
    xove.key(Key::Tab);
    xove.key(Key::Escape);
    assert!(!is_open(&xove));
    assert_eq!(xove.page(), SettingsPage::Invites);
    // The keyboard is still on Decline.
    let answers = Rc::new(Cell::new(None));
    let said = answers.clone();
    Invites::get(&xove.window).on_answer(move |_, in_it| said.set(Some(in_it)));
    xove.key(Key::Return);
    assert_eq!(answers.get(), Some(false));
}

#[test]
fn a_screen_reader_hears_a_long_request_once() {
    let (xove, _) = asked_by((1920.0, 1080.0), vec![asker("Caio", LONG_ASK)]);
    for open in [false, true] {
        assert_eq!(is_open(&xove), open);
        let says = |one: &ElementHandle| {
            let words = [
                one.accessible_label(),
                one.accessible_description(),
                one.accessible_value(),
            ];
            words
                .iter()
                .flatten()
                .any(|words| words.contains("the onboard cameras"))
        };
        let everything = ElementQuery::from_root(&xove.window).find_all();
        // One element may be found once for each piece it's made of, always in the same place.
        let mut places: Vec<_> = everything
            .iter()
            .filter(|one| says(one))
            .map(|one| format!("{:?} {:?}", one.absolute_position(), one.accessible_description()))
            .collect();
        places.dedup();
        assert_eq!(places.len(), 1, "{places:?}");
        xove.press(OPENS);
    }
}

#[test]
fn a_row_opens_little_by_little_and_its_words_never_stretch() {
    let (xove, _) = asked_by((1920.0, 1080.0), vec![asker("Caio", LONG_ASK), asker("Lia", "")]);
    set_motion_preference(MotionPreference::NoPreference);
    let mut words = None;
    for opens in [true, false] {
        let from = place_of(&xove, "Caio").1;
        press(&xove.window, OPENS);
        let mut seen = vec![from];
        for _ in 0..30 {
            mock_elapsed_time(Duration::from_millis(10));
            let (top, tall, _) = place_of(&xove, "Caio");
            if let Some(text) = seen_whole(&xove) {
                assert_eq!(text.size(), *words.get_or_insert(text.size()));
            }
            let next = place_of(&xove, "Lia").0;
            assert!((next - top - tall).abs() < 0.5, "{next} under {top} + {tall}");
            seen.push(tall);
        }
        let steps: Vec<f32> = seen
            .windows(2)
            .map(|two| if opens { two[1] - two[0] } else { two[0] - two[1] })
            .collect();
        assert!(steps.iter().all(|step| (-0.1..40.0).contains(step)), "{seen:?}");
        assert!(steps.iter().filter(|step| **step > 0.1).count() > 8, "{seen:?}");
    }
    assert!(words.is_some());
}

#[test]
fn a_request_thats_gone_while_its_open_closes_and_the_keyboard_waits_on_the_list() {
    let asks = vec![asker("Caio", LONG_ASK), asker("Lia", LONG_ASK)];
    let (xove, asks) = asked_by((1920.0, 1080.0), asks);
    set_motion_preference(MotionPreference::NoPreference);
    let top = place_of(&xove, "Let in Caio").0;
    // The keyboard is on it since the click.
    click_on(&xove, OPENS);
    assert!(is_open(&xove));
    let gone = AskRow {
        leaves: true,
        ..asks.row_data(0).unwrap()
    };
    asks.set_row_data(0, gone);
    let mut last = place_of(&xove, "Let in Lia").0;
    let mut goes_up = |xove: &Xove| {
        let now = place_of(xove, "Let in Lia").0;
        assert!((-0.5..45.0).contains(&(last - now)), "from {last} to {now}");
        last = now;
    };
    for _ in 0..15 {
        mock_elapsed_time(Duration::from_millis(10));
        goes_up(&xove);
    }
    asks.remove(0);
    for _ in 0..30 {
        mock_elapsed_time(Duration::from_millis(10));
        goes_up(&xove);
    }
    assert!((place_of(&xove, "Let in Lia").0 - top).abs() < 0.5);
    // The next one isn't open, and one Tab away.
    let next = "Message from Lia";
    let open = || all(&xove.window, next).next().unwrap().accessible_expanded();
    assert_eq!(open(), Some(false));
    xove.key(Key::Return);
    assert_eq!(open(), Some(false));
    xove.key(Key::Tab);
    xove.key(Key::Return);
    assert_eq!(open(), Some(true));
}

#[test]
fn an_opened_request_is_all_in_sight_and_only_its_page_scrolls() {
    let names = ["Ana", "Caio", "Eva"];
    let asks = || names.iter().map(|name| asker(name, LONG_ASK)).collect::<Vec<_>>();
    let (xove, list) = asked_by((1280.0, 720.0), asks());
    let menu = place_of(&xove, "Members");
    let scroll = |delta_y: f32| {
        let position = LogicalPosition::new(700.0, 400.0);
        let turned = WindowEvent::PointerScrolled {
            position,
            delta_x: 0.0,
            delta_y,
        };
        xove.window.window().dispatch_event(turned);
        mock_elapsed_time(Duration::from_millis(200));
    };
    for motion in [MotionPreference::Reduced, MotionPreference::NoPreference] {
        set_motion_preference(motion);
        list.set_vec(asks());
        settle();
        scroll(9000.0);
        for name in names {
            let opens = format!("Message from {name}");
            // Only its first line is over the page's foot.
            for _ in 0..60 {
                if all(&xove.window, &opens).next().is_some() {
                    break;
                }
                scroll(-50.0);
            }
            press(&xove.window, &opens);
            let mut last = place_of(&xove, name).0;
            for _ in 0..14 {
                mock_elapsed_time(Duration::from_millis(20));
                let now = place_of(&xove, name).0;
                let jumps = motion == MotionPreference::NoPreference && (last - now).abs() > 60.0;
                assert!(!jumps, "{name} from {last} to {now}");
                last = now;
            }
            let (top, tall, _) = place_of(&xove, name);
            assert!(top >= 60.0 && top + tall <= 720.0, "{name}: {top} and {tall}");
        }
        assert_eq!(place_of(&xove, "Members"), menu);
        // Closed at the end of the page, it doesn't leave the page past its end.
        scroll(-9000.0);
        press(&xove.window, "Message from Eva");
        settle();
        let (top, tall, _) = place_of(&xove, "No one has used an invite yet.");
        assert!((640.0..720.0).contains(&(top + tall)), "{top} and {tall}");
    }
}

#[test]
fn a_long_word_and_many_lines_stay_in_their_place_and_wrap_again() {
    let word = "a".repeat(500);
    let lines = "Hi!\n\nIt's Caio, from the Friday group.\n".repeat(8);
    let (xove, asks) = asked_by((1920.0, 1080.0), vec![asker("Lia", "")]);
    for message in [word.as_str(), lines.trim()] {
        xove.window.window().set_size(LogicalSize::new(1920.0, 1080.0));
        asks.remove(0);
        asks.push(asker("Caio", message));
        settle();
        xove.press(OPENS);
        let fits = || {
            let (top, tall, _) = place_of(&xove, "Caio");
            let text = written(&xove);
            let (at, size) = (text.absolute_position(), text.size());
            assert!(at.y + size.height <= top + tall, "{at:?} {size:?} in {tall}");
            let decline = all(&xove.window, "Decline Caio").next().unwrap();
            assert!(at.x + size.width < decline.absolute_position().x);
            size
        };
        let wide = fits();
        xove.window.window().set_size(LogicalSize::new(1280.0, 720.0));
        settle();
        assert!(is_open(&xove));
        let narrow = fits();
        assert!(narrow.width < wide.width);
        if message == word {
            assert!(wide.height > 60.0 && narrow.height > 60.0, "{wide:?} {narrow:?}");
        } else {
            // Each line that was written is one.
            assert!(wide.height > 23.0 * 18.0, "{wide:?}");
        }
    }
}

#[test]
fn a_request_that_fits_again_closes_and_the_keyboard_stays_in_its_row() {
    let words = "I'm Caio, Rafa's friend from the Friday group. We played together last month, I think.";
    let (xove, _) = asked_by((1080.0, 720.0), vec![asker("Caio", words)]);
    let low = place_of(&xove, "Caio").1;
    click_on(&xove, OPENS);
    assert!(is_open(&xove) && place_of(&xove, "Caio").1 > low);
    let size = |width, height| {
        xove.window.window().set_size(LogicalSize::new(width, height));
        settle();
    };
    size(1280.0, 720.0);
    assert!(!xove.there(OPENS));
    assert_eq!(place_of(&xove, "Caio").1, low);
    // One Tab from what was written is its first answer.
    let answers = Rc::new(Cell::new(None));
    let said = answers.clone();
    Invites::get(&xove.window).on_answer(move |_, in_it| said.set(Some(in_it)));
    xove.key(Key::Tab);
    xove.key(Key::Return);
    assert_eq!(answers.get(), Some(false));
    // It doesn't open by itself when it's cut again.
    size(1080.0, 720.0);
    assert!(!is_open(&xove));
}
