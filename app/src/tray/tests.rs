//! The tray with the API, the icon and what goes out made up. Nothing of it is in the person's own tray.
use super::{notify::tests as notes, *};
use crate::{
    MicStand, RoomSettings, SettingsPage, TrayMenu,
    made_up::{self, Answer, Asked, until},
    rooms,
    sharing::made_up::MadeUp as Going,
};
use i_slint_backend_testing::ElementHandle;
use serde_json::{Value, json};
use slint::platform::{Key, WindowEvent};
use starts::tests::MadeUp as Startup;
use std::{
    sync::{Arc, Mutex},
    time::UNIX_EPOCH,
};
use tokio::runtime::Runtime;
use xove_core::version::Version;

pub(super) const SOFA: &str = "S0FA0000";
pub(super) const ME: &str = "MEMEMEME";

#[derive(Clone, Default)]
pub struct MadeUpIcon {
    shown: Rc<RefCell<Option<(TraySign, String)>>>,
    said: Rc<RefCell<Vec<[String; 2]>>>,
    /// Whether the last one had a picture of its own.
    pub(super) pictured: Rc<Cell<bool>>,
    pub(super) taken_back: Rc<Cell<u32>>,
    pub(super) allows: notes::MadeUp,
    heard: Rc<RefCell<Option<mpsc::UnboundedSender<Press>>>>,
    startup: Startup,
}

impl Icon for MadeUpIcon {
    fn shows(&self, sign: TraySign, tip: &str) {
        self.shown.replace(Some((sign, tip.into())));
    }

    fn says(&self, title: &str, line: &str, picture: Option<&Pixels>) {
        self.said.borrow_mut().push([title.into(), line.into()]);
        self.pictured.set(picture.is_some());
    }

    fn takes_back(&self) {
        self.taken_back.set(self.taken_back.get() + 1);
    }

    fn picture_size(&self) -> u32 {
        32
    }

    fn place(&self) -> Option<Rect> {
        None
    }

    fn takes_the_keyboard(&self) {}
}

thread_local!(pub(super) static CLOCK: Cell<SystemTime> = const { Cell::new(UNIX_EPOCH) });

impl MadeUpIcon {
    pub fn ways(&self, folder: Option<&std::path::Path>) -> Ways {
        let this = self.clone();
        Ways {
            icon: Box::new(move |sign, tip, heard| {
                this.shows(sign, tip);
                this.heard.replace(Some(heard));
                Ok(Box::new(this))
            }),
            kept: Kept::of(folder),
            chosen: Chosen::of(folder),
            allows: self.allows.allows(),
            starts: Some(starts::tests::of(&self.startup)),
            clock: || CLOCK.get(),
            see_through: true,
        }
    }

    /// All that can be done to it.
    pub fn is_pressed_in_every_way(&self) {
        let heard = self.heard.borrow();
        let heard = heard.as_ref().unwrap();
        for by_keys in [true, false] {
            heard.send(Press::Menu { at: [1, 1], by_keys }).unwrap();
        }
        heard.send(Press::Said).unwrap();
        heard.send(Press::Opens).unwrap();
    }

    fn sign(&self) -> Option<TraySign> {
        self.shown.borrow().as_ref().map(|(sign, _)| *sign)
    }

    fn tip(&self) -> String {
        self.shown.borrow().as_ref().unwrap().1.clone()
    }

    pub(super) fn is_pressed(&self, press: Press) {
        self.heard.borrow().as_ref().unwrap().send(press).unwrap();
    }

    pub(super) fn last_said(&self) -> Option<[String; 2]> {
        self.said.borrow_mut().pop()
    }
}

pub(super) struct Made {
    pub(super) window: AppWindow,
    menu: TrayMenu,
    pub(super) tray: Tray,
    pub(super) icon: MadeUpIcon,
    pub(super) core: Core,
    going: Going,
    standing: watch::Sender<Standing>,
    pub(super) asked: Arc<Mutex<Vec<Asked>>>,
    _kept: (Runtime, tempfile::TempDir),
}

pub(super) fn event(name: &str, data: &Value) -> String {
    format!("event: {name}\ndata: {data}\n\n")
}

fn snapshot(inside: bool) -> String {
    let me = json!({ "code": ME, "name": "Hugo", "picture": null, "status": "MEMBER", "admin": false });
    let room = json!({ "code": SOFA, "name": "Sofá", "picture": null, "role": "MEMBER", "people": 2, "live": false, "voice": "everyone" });
    let here = |code: &str, name: &str| json!({ "code": code, "name": name, "picture": null, "since": "2026-12-31T00:00:00Z" });
    let stream = json!({
        "room": SOFA, "kind": "screen", "code": "LEO00000", "name": "Leo", "picture": null, "mine": false,
        "since": "2026-12-31T00:00:00Z", "settings": { "quality": "1080p", "mode": "smooth" },
    });
    let view = json!({
        "streams": [stream], "free": 4, "here": [here(ME, "Hugo"), here("LEO00000", "Leo")],
        "watching": [{ "code": ME, "sharerCode": "LEO00000", "kind": "screen" }],
    });
    let inside = inside.then(|| json!({ "room": SOFA, "seat": { "status": "in" }, "view": view }));
    event(
        "snapshot",
        &json!({ "me": me, "rooms": [room], "inside": inside }),
    )
}

/// In Sofá, watching Leo, or only signed in. `then` comes right after.
fn made(inside: bool, then: &str) -> Made {
    let said = snapshot(inside) + then + made_up::STAYS;
    made_with(
        move |what| match what {
            _ if what.starts_with("GET /api/events") => Answer::ok(said.clone()),
            _ if what.ends_with("/enter") => Answer::ok(r#"{"status":"in"}"#),
            _ if what.starts_with("GET") => Answer::no(404),
            _ => Answer::no(204),
        },
        None,
    )
}

/// With an API that answers all but who I am, and says these events when there are some.
pub(super) fn made_with(
    answer: impl Fn(&str) -> Answer + Send + Sync + 'static,
    events: Option<std::sync::mpsc::Receiver<String>>,
) -> Made {
    let answer = move |what: &str| match what {
        "GET /api/me" => Answer::ok(format!(r#"{{"code":"{ME}","name":"Hugo","status":"MEMBER"}}"#)),
        _ => answer(what),
    };
    let (api, asked) = match events {
        Some(events) => made_up::api_that_says(answer, events),
        None => made_up::api(answer),
    };
    let work = Runtime::new().unwrap();
    let (core, following) = xove_core::live::start(api.clone());
    work.spawn(following);
    let window = AppWindow::new().unwrap();
    let feeds = crate::streams::Feeds::default();
    let screen = crate::streams::Screen::new(&feeds);
    let wants = watch::channel(Default::default()).0;
    let videos = crate::room::connect(&window, work.handle(), &api, &core, &screen, wants);
    rooms::connect(&window, work.handle(), &api, &core, &videos, Default::default());
    let going = Going::new(&window, work.handle());
    let folder = tempfile::tempdir().unwrap();
    let icon = MadeUpIcon::default();
    let (standing, stands) = watch::channel(Standing::default());
    let tray = connect(
        &window,
        Reaches {
            work: work.handle(),
            api: &api,
            core: &core,
            inside: &videos,
        },
        &going.controls,
        stands,
        icon.ways(Some(folder.path())),
    )
    .unwrap();
    window.set_showing(Showing::App);
    window.show().unwrap();
    Made {
        window,
        menu: tray.menu(),
        tray,
        icon,
        core,
        going,
        standing,
        asked,
        _kept: (work, folder),
    }
}

const MIC: Sends = Sends {
    microphone: true,
    screen: false,
    camera: false,
};
const SCREEN: Sends = Sends {
    microphone: false,
    screen: true,
    camera: false,
};

impl Made {
    async fn is_in(&self) {
        let now = self.core.now();
        until("it's loaded", || now.borrow().loaded).await;
        self.core.enter(SOFA.into());
        until("I'm in the room", || now.borrow().seated_in().is_some()).await;
        until("the window knows it", || self.window.get_seated()).await;
    }

    async fn sends(&self, sends: Sends) {
        self.going.sends(sends);
        until("it's known what goes out", || self.tray.0.sends.get() == sends).await;
    }

    async fn is_out(&self) {
        let now = self.core.now();
        until("I'm out of the room", || now.borrow().wants.is_none()).await;
    }

    /// Opened from the icon, as far as a test goes: there's no real window to show.
    fn opens_the_menu(&self, by_keys: bool) {
        self.tray.fills();
        self.menu.show().unwrap();
        self.menu.invoke_opens(by_keys);
    }

    /// What can be pressed in it, in order.
    fn rows(&self) -> Vec<String> {
        let rows = ElementHandle::find_by_element_type_name(&self.menu, "MenuRow");
        rows.filter_map(|row| row.accessible_label())
            .map(Into::into)
            .collect()
    }

    fn presses(&self, name: &str) {
        let mut found = ElementHandle::find_by_accessible_label(&self.menu, name);
        let row = found.next().unwrap_or_else(|| panic!("no {name}"));
        row.invoke_accessible_default_action();
    }

    fn strikes(&self, key: Key) {
        let text: slint::SharedString = key.into();
        let menu = self.menu.window();
        menu.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        menu.dispatch_event(WindowEvent::KeyReleased { text });
    }
}

pub(super) fn words(title: &str, line: &str) -> Option<[String; 2]> {
    Some([title.into(), line.into()])
}

/// Run by `made_up`, with the window alive, as every one below.
pub fn closing_the_window_leaves_or_stays_and_windows_says_it() {
    let made = made(true, "");
    made_up::run(async move {
        made.is_in().await;
        let Made { window, icon, .. } = &made;
        let opens = || {
            window::come_forward(window);
            assert!(!window.get_put_away() && Chat::get(window).get_seen());
            window.invoke_is_used();
        };
        // While I share I stay, and it's said every time.
        for _ in 0..2 {
            made.sends(SCREEN).await;
            assert!(window.invoke_stays() && window.get_put_away());
            assert!(!Chat::get(window).get_seen(), "nothing moves in its chat");
            let says = words("You are still sharing your screen", "In Sofá, with Xovê closed.");
            assert_eq!(icon.last_said(), says);
            opens();
        }
        // With my microphone I stay too, and that's said once.
        made.sends(MIC).await;
        assert!(window.invoke_stays());
        let says = words(
            "You are still in Sofá",
            "Your microphone is on. Xovê is in the tray.",
        );
        assert_eq!(icon.last_said(), says);
        opens();
        assert!(window.invoke_stays());
        assert_eq!(icon.last_said(), None);
        // Muted from the menu, I can unmute it: I'm still there.
        made.sends(Sends::default()).await;
        made_up::pause().await;
        assert!(made.core.now().borrow().wants.is_some());
        opens();
        // Only watching, the seat is free at once.
        assert!(window.invoke_stays());
        made.is_out().await;
        let says = words("Xovê is still running", "You left Sofá. Xovê is in the tray.");
        assert_eq!(icon.last_said(), says);
        opens();
        assert!(window.invoke_stays());
        assert_eq!(icon.last_said(), None, "said once");
        opens();

        // My last share ends with the window closed: nobody is here any more.
        made.is_in().await;
        made.sends(SCREEN).await;
        assert!(window.invoke_stays());
        icon.last_said();
        window.invoke_share_lost_its_window();
        let says = words("Your share ended", "The window you shared was closed.");
        assert_eq!(icon.last_said(), says);
        made.sends(Sends::default()).await;
        made.is_out().await;
        opens();
        window.invoke_share_lost_its_window();
        assert_eq!(icon.last_said(), None, "the window says it itself");

        // Turned off, the × ends Xovê.
        ThisComputer::get(window).invoke_close_to_tray(false);
        assert!(!window.invoke_stays() && !window.get_put_away());
        ThisComputer::get(window).invoke_close_to_tray(true);
        made.tray.goes();
        assert!(!window.invoke_stays(), "nor does it stay without an icon");
    });
}

pub fn the_menu_has_what_can_be_done_now_and_does_it() {
    let mut made = made(true, "");
    made_up::run(async move {
        made.is_in().await;
        made.opens_the_menu(false);
        let room = |rest: &[&str]| {
            let all = ["Open Xovê", "Unmute microphone", "Mute sound"]
                .iter()
                .chain(rest);
            all.map(|name| (*name).to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(made.rows(), room(&["Leave room", "Settings", "Exit Xovê"]));
        let about = |menu: &TrayMenu| [menu.get_name(), menu.get_line()].map(String::from);
        assert_eq!(about(&made.menu), ["Sofá", "Watching Leo"]);

        // The sound and the microphone leave it open. The second is a press for the room that's shown.
        made.presses("Mute sound");
        assert!(made.menu.get_on() && Voice::get(&made.window).get_silent());
        made.presses("Unmute sound");
        assert!(!Voice::get(&made.window).get_silent());
        assert!(made.going.asked().is_empty());
        let voice = Voice::get(&made.menu);
        made.presses("Unmute microphone");
        assert!(
            made.going.asked().is_empty(),
            "not before there's a video to speak in"
        );
        voice.set_why_not("".into());
        made.presses("Unmute microphone");
        assert_eq!(made.going.asked(), ["microphone on"]);
        made.sends(Sends { camera: true, ..MIC }).await;
        until("its own button says so", || voice.get_mic() == MicStand::On).await;
        assert_eq!(made.menu.get_line(), "Sharing your camera");
        assert!(made.rows().contains(&"Turn off camera".into()));
        assert!(!made.rows().contains(&"Stop sharing".into()));
        made.presses("Mute microphone");
        assert_eq!(made.going.asked(), ["microphone off"]);

        // By the keyboard: from the first row up to the last one and back, past the lines.
        made.sends(Sends {
            camera: true,
            ..SCREEN
        })
        .await;
        made.opens_the_menu(true);
        made.strikes(Key::UpArrow);
        assert_eq!(made.menu.get_at(), 8);
        for _ in 0..4 {
            made.strikes(Key::DownArrow);
        }
        assert_eq!(
            made.menu.get_at(),
            5,
            "past the microphone, which waits for the video"
        );
        made.strikes(Key::Return);
        assert_eq!(made.going.asked(), ["camera off"]);
        assert!(!made.menu.get_on());
        made.strikes(Key::Return);
        assert!(made.going.asked().is_empty(), "nothing once it's closed");
        made.opens_the_menu(false);
        made.presses("Stop sharing");
        assert_eq!(made.going.asked(), ["stop"]);
        made.opens_the_menu(true);
        made.strikes(Key::Escape);
        assert!(!made.menu.get_on());

        made.sends(Sends::default()).await;
        made.opens_the_menu(false);
        made.presses("Settings");
        let settings = RoomSettings::get(&made.window);
        assert_eq!(settings.get_page(), SettingsPage::Computer);
        made.opens_the_menu(false);
        made.presses("Leave room");
        made.is_out().await;
        until("the icon knows it", || made.icon.sign() == Some(TraySign::Out)).await;
        made.opens_the_menu(false);
        assert_eq!(made.rows(), ["Open Xovê", "Settings", "Exit Xovê"]);

        // What Windows really has shows, whatever was asked.
        let mine = ThisComputer::get(&made.window);
        assert!(!mine.get_starts());
        mine.invoke_start_with_windows(true);
        assert!(mine.get_starts());
        made.icon.startup.off.borrow_mut().push("Xove xove.app".into());
        mine.invoke_look();
        assert!(!mine.get_starts());
    });
}

pub fn exit_ends_xove_and_asks_first_about_what_isnt_saved() {
    let made = made(true, "");
    let (ends, ended) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (one, window) = (ends.clone(), made.window.as_weak());
    // As `window.rs` does it, without the real one.
    let stayed = ended.clone();
    made.window.on_close_anyway(move || {
        let stays = window.unwrap().invoke_stays();
        let count = if stays { &stayed } else { &one };
        count.set(count.get() + 1);
    });
    made_up::run(async move {
        made.is_in().await;
        made.sends(SCREEN).await;
        made.opens_the_menu(false);
        made.presses("Exit Xovê");
        assert_eq!((ends.get(), ended.get()), (1, 0), "also while I share");
        // Changes to a room that aren't saved.
        made.window.invoke_go(SOFA.into(), SettingsPage::General);
        let settings = RoomSettings::get(&made.window);
        settings.on_name_wrong(|_| "".into());
        settings.set_name("Another".into());
        assert!(settings.get_changed_it());
        made.opens_the_menu(false);
        made.presses("Exit Xovê");
        assert_eq!((ends.get(), ended.get()), (1, 0), "it's asked");
        made.window.invoke_close_anyway();
        assert_eq!((ends.get(), ended.get()), (2, 0), "and then it's still an exit");
        // Asked, and not done: the × after that is only that.
        made.opens_the_menu(false);
        made.presses("Exit Xovê");
        made.window.invoke_close_pressed();
        made.window.invoke_close_anyway();
        assert_eq!((ends.get(), ended.get()), (2, 1));
    });
}

pub fn the_icon_follows_what_happens() {
    let moderator = json!({ "code": SOFA, "name": "Sofá", "picture": null, "role": "MODERATOR", "people": 2, "live": false, "voice": "everyone" });
    let made = made(false, "");
    made_up::run(async move {
        let Made { icon, window, .. } = &made;
        let now = made.core.now();
        until("it's loaded", || now.borrow().loaded).await;
        until("out of rooms", || icon.sign() == Some(TraySign::Out)).await;
        assert_eq!(icon.tip(), "Xovê");
        made.core.enter(SOFA.into());
        until("in a room", || icon.sign() == Some(TraySign::InRoom)).await;
        assert_eq!(icon.tip(), "Xovê, in Sofá");
        made.sends(SCREEN).await;
        assert_eq!(icon.sign(), Some(TraySign::Live));
        assert!(window.get_says_live(), "and its button in the taskbar");
        let [mine, oldest] = ["1.0.0", "1.1.0"].map(|version| Version::read(version).unwrap());
        made.standing.send_replace(Standing::TooOld { mine, oldest });
        made_up::pause().await;
        assert_eq!(icon.sign(), Some(TraySign::Live), "that comes first");
        made.sends(Sends::default()).await;
        assert_eq!(
            (icon.sign(), window.get_says_live()),
            (Some(TraySign::Update), false)
        );
        made.opens_the_menu(false);
        assert_eq!(made.rows(), ["Update Xovê", "Exit Xovê"]);
        made.standing.send_replace(Standing::Allowed);
        until("it's in a room again", || icon.sign() == Some(TraySign::InRoom)).await;

        // A new role, heard with the window closed.
        let mut heard = now.borrow().clone();
        made.core.go_out(SOFA.into());
        made.is_out().await;
        heard.wants = None;
        made.tray.0.notices.borrow_mut().hear(&heard, false);
        heard.rooms = vec![serde_json::from_value(moderator).unwrap()];
        made.tray.0.notices.borrow_mut().hear(&heard, false);
        made.tray.shows();
        assert_eq!(icon.sign(), Some(TraySign::Notice));
        made.opens_the_menu(false);
        assert_eq!(made.menu.get_name(), "New role in Sofá");
        assert_eq!(made.menu.get_line(), "You are now a moderator");
        made.menu
            .window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        window.invoke_is_used();
        assert_eq!(icon.sign(), Some(TraySign::Out), "it goes once Xovê is opened");
        made.core.sign_out();
        until("signed out", || icon.sign() == Some(TraySign::SignedOut)).await;
        made.opens_the_menu(false);
        assert_eq!(made.rows(), ["Sign in", "Exit Xovê"]);
    });
}

pub fn days_without_the_window_ask_who_it_is() {
    let made = made(false, "");
    let days = |days: u64| UNIX_EPOCH + Duration::from_hours(24 * (20_000 + days));
    CLOCK.set(days(0));
    made_up::run(async move {
        let Made {
            icon, window, tray, ..
        } = &made;
        let now = made.core.now();
        until("it's loaded", || now.borrow().loaded).await;
        // Open all along, it's never asked.
        window.invoke_is_used();
        CLOCK.set(days(5));
        tray.look();
        assert!(window.invoke_stays());
        CLOCK.set(days(7));
        tray.look();
        made_up::pause().await;
        assert_eq!(icon.sign(), Some(TraySign::Out));
        CLOCK.set(days(8));
        tray.look();
        until("it's asked", || icon.sign() == Some(TraySign::SignedOut)).await;
        made.core.its_me();
        until("they said it", || icon.sign() == Some(TraySign::Out)).await;
        let confirmed = made.asked.lock().unwrap();
        assert!(confirmed.iter().any(|asked| asked.what.contains("/confirm")));
    });
}
