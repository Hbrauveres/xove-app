//! What Windows is asked to say, with the API and the icon made up: none of it is shown to the person.
use super::*;
use crate::{
    made_up::{self, Answer, until},
    tray::{
        icon::Press,
        tests::{CLOCK, ME, Made, MadeUpIcon, SOFA, event, made_with, words},
    },
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
    time::UNIX_EPOCH,
};
use xove_core::{update::Update, version::Version};

/// Windows' own switch, and how many times its page was asked for.
#[derive(Clone, Default)]
pub struct MadeUp {
    pub off: Rc<Cell<bool>>,
    pub opened: Rc<Cell<u32>>,
}

impl MadeUp {
    pub fn allows(&self) -> Allows {
        let (off, opened) = (self.off.clone(), self.opened.clone());
        Allows {
            is_off: Box::new(move || off.get()),
            opens: Box::new(move || opened.set(opened.get() + 1)),
        }
    }
}

const LEO: &str = "LEO00000";
const NINA: &str = "NINA0000";

struct Talks {
    made: Made,
    /// What the API says next.
    says: mpsc::Sender<String>,
    /// How going into a room is answered.
    seat: Arc<Mutex<&'static str>>,
}

fn sofa(live: bool, asks: u32) -> Value {
    let person = |code: &str, name: &str| json!({ "code": code, "name": name, "picture": null });
    let streams = if live {
        vec![json!({ "code": LEO, "kind": "screen" })]
    } else {
        vec![]
    };
    json!({
        "code": SOFA, "name": "Sofá", "picture": null, "role": "OWNER", "people": 2, "live": live, "asks": asks,
        "here": [person("RAFA0000", "Rafa"), person(LEO, "Leo")], "streams": streams,
    })
}

fn snapshot(room: &Value, seat: Option<&Value>) -> String {
    let me = json!({ "code": ME, "name": "Hugo", "picture": null, "status": "MEMBER", "admin": false });
    let stream = |code: &str| {
        json!({
            "kind": "screen", "code": code, "name": code, "picture": null,
            "since": "2026-12-31T00:00:00Z", "settings": { "quality": "1080p", "mode": "smooth" },
        })
    };
    // Rafa was first, so without a choice he'd be on the stage.
    let view = json!({ "streams": [stream("RAFA0000"), stream(LEO)], "free": 4, "here": [], "watching": [] });
    let inside = seat.map(|seat| json!({ "room": SOFA, "seat": seat, "view": view }));
    event(
        "snapshot",
        &json!({ "me": me, "rooms": [room], "inside": inside }),
    )
}

fn talks() -> Talks {
    let (says, next) = mpsc::channel::<String>();
    let seat = Arc::new(Mutex::new(r#"{"status":"in"}"#));
    let enters = seat.clone();
    let asker = format!(
        r#"[{{"code":"{NINA}","name":"Nina","picture":null,"message":"It’s Nina,\nfrom the gym.","at":"2027-01-01T10:00:00Z"}}]"#
    );
    let made = made_with(
        move |what| match what {
            _ if what.starts_with("GET /api/events") => Answer::ok(""),
            _ if what.ends_with("/enter") || what.ends_with("/accept") => Answer::ok(*enters.lock().unwrap()),
            _ if what.ends_with("/asks") => Answer::ok(asker.clone()),
            _ if what.contains("/asks/") => Answer::ok("[]"),
            _ if what.starts_with("GET") => Answer::no(404),
            _ => Answer::no(204),
        },
        Some(next),
    );
    Talks { made, says, seat }
}

impl Talks {
    /// The API says this, and it's known here.
    async fn hears(&self, what: &str, said: String, is_so: impl Fn(&Now) -> bool) {
        self.says.send(said).unwrap();
        let now = self.made.core.now();
        until(what, || {
            self.made.core.try_now();
            is_so(&now.borrow())
        })
        .await;
    }

    async fn says_something(&self) -> Option<[String; 2]> {
        let said = Rc::new(RefCell::new(None));
        until("it's said", || {
            if let Some(words) = self.made.icon.last_said() {
                said.replace(Some(words));
            }
            said.borrow().is_some()
        })
        .await;
        said.take()
    }

    async fn leo_is_live(&self, live: bool) {
        let is_so = move |now: &Now| {
            now.rooms
                .first()
                .is_some_and(|room| room.streams.is_empty() != live)
        };
        self.hears("Leo", snapshot(&sofa(live, 0), None), is_so).await;
        let window = &self.made.window;
        until("the window has the room", || window.get_rooms().row_count() == 1).await;
    }

    fn was_asked(&self, what: &str) -> bool {
        let asked = self.made.asked.lock().unwrap();
        asked.iter().any(|asked| asked.what.ends_with(what))
    }

    fn goes_away(&self) {
        window::come_forward(&self.made.window);
        rooms::go_home(&self.made.window);
        assert!(self.made.window.invoke_stays());
        // That Xovê is still running, the first time.
        self.made.icon.last_said();
    }
}

fn minutes(minutes: u64) {
    CLOCK.set(UNIX_EPOCH + Duration::from_mins(1_000_000 + minutes));
}

/// Run by `made_up`, with the window alive, as every one below.
pub fn what_happens_out_of_sight_is_said_and_a_press_goes_there() {
    let talks = talks();
    minutes(0);
    made_up::run(async move {
        let Made {
            window, icon, core, ..
        } = &talks.made;
        let MadeUpIcon {
            pictured, taken_back, ..
        } = icon;
        talks.leo_is_live(false).await;
        talks.goes_away();
        talks.leo_is_live(true).await;
        let leo = words("Leo is live", "Sharing a screen in Sofá");
        assert_eq!(talks.says_something().await, leo);
        assert!(pictured.get(), "his letters");

        // It's over before it's pressed: then it goes, and a press only opens Xovê.
        talks.leo_is_live(false).await;
        until("it's taken back", || taken_back.get() == 1).await;
        icon.is_pressed(Press::Said);
        until("Xovê is open", || !window.get_put_away()).await;
        made_up::pause().await;
        assert!(window.get_open().is_empty() && core.now().borrow().wants.is_none());

        // Again within 10 minutes it's nothing new, and after them it is.
        talks.goes_away();
        minutes(5);
        talks.leo_is_live(true).await;
        made_up::pause().await;
        assert_eq!(icon.last_said(), None);
        talks.leo_is_live(false).await;
        minutes(30);
        talks.leo_is_live(true).await;
        assert_eq!(talks.says_something().await, leo);

        // A press goes into the room, as Join room does, with Leo on the stage.
        icon.is_pressed(Press::Said);
        until("the room's page", || window.get_open() == SOFA).await;
        assert!(!window.get_put_away());
        until("it's asked for", || talks.was_asked("/enter")).await;
        let inside = snapshot(&sofa(true, 0), Some(&json!({ "status": "in" })));
        talks
            .hears("I'm in", inside, |now| {
                now.room.is_some() && now.seated_in().is_some()
            })
            .await;
        let big = crate::Watching::get(window).get_big();
        until("Leo is on the stage", || {
            big.iter().any(|one| one.id == format!("{LEO} screen"))
        })
        .await;
    });
}

/// A version that's too old, its update and a crash: a press on what Windows said only brings that screen.
pub fn no_press_gets_past_a_screen_that_stops_xove() {
    let talks = talks();
    minutes(0);
    made_up::run(async move {
        let Made {
            window, icon, core, ..
        } = &talks.made;
        let [mine, oldest] = ["0.1.0", "0.3.0"].map(|words| Version::read(words).unwrap());
        let screens = [
            (Showing::TooOld, Some(Update::TooOld { mine, oldest })),
            (Showing::Updating, Some(Update::Working(0.5))),
            (Showing::UpdateFailed, Some(Update::Failed)),
            (Showing::Crashed, None),
        ];
        talks.leo_is_live(false).await;
        for (after, (screen, update)) in (1..).zip(screens) {
            crate::update::show(window, Showing::App, Update::Nothing);
            talks.goes_away();
            minutes(after * 30);
            talks.leo_is_live(true).await;
            let leo = words("Leo is live", "Sharing a screen in Sofá");
            assert_eq!(talks.says_something().await, leo);
            // It was said before that screen came.
            match update {
                Some(update) => crate::update::show(window, Showing::App, update),
                None => window.set_showing(screen),
            }
            icon.is_pressed(Press::Said);
            until("Xovê is open", || !window.get_put_away()).await;
            made_up::pause().await;
            assert!(window.get_showing() == screen, "{screen:?}");
            assert!(window.get_open().is_empty() && core.now().borrow().wants.is_none());
            // A seat and a request go to the same place.
            for does in [Does::Join { room: SOFA.into() }, Does::Asks { room: SOFA.into() }] {
                talks.made.tray.does(does);
            }
            made_up::pause().await;
            assert!(window.get_open().is_empty(), "{screen:?}");
            assert!(!talks.was_asked("/enter") && !talks.was_asked("/accept"));
            talks.leo_is_live(false).await;
        }
    });
}

pub fn a_seat_and_a_request_are_answered_without_xove() {
    let talks = talks();
    minutes(0);
    made_up::run(async move {
        let Made {
            window,
            icon,
            core,
            tray,
            ..
        } = &talks.made;
        talks.leo_is_live(false).await;
        talks.goes_away();
        let seat = words("A seat is available in Sofá", "Held for you for 60 seconds");
        *talks.seat.lock().unwrap() = r#"{"status":"offered","seconds":60}"#;
        core.enter(SOFA.into());
        assert_eq!(talks.says_something().await, seat);
        tray.does(Does::Decline { room: SOFA.into() });
        until("it's given up", || talks.was_asked("/exit")).await;
        assert!(window.get_put_away(), "Xovê stays closed");
        until("it's taken back", || icon.taken_back.get() == 1).await;

        core.enter(SOFA.into());
        assert_eq!(talks.says_something().await, seat);
        *talks.seat.lock().unwrap() = r#"{"status":"in"}"#;
        icon.is_pressed(Press::Said);
        until("it's mine", || core.now().borrow().seated_in().is_some()).await;
        assert!(talks.was_asked("/accept") && window.get_open() == SOFA);
        core.go_out(SOFA.into());
        until("I'm out", || core.now().borrow().wants.is_none()).await;

        talks.goes_away();
        let asker = json!({ "code": NINA, "name": "Nina", "picture": null });
        let asked = json!({ "code": SOFA, "name": "Sofá", "asker": asker });
        let says = snapshot(&sofa(false, 1), None) + &event("room.asked", &asked);
        talks
            .hears("someone waits", says, |now| !now.told.is_empty())
            .await;
        let nina = words("Nina asks to join Sofá", "“It’s Nina, from the gym.”");
        assert_eq!(talks.says_something().await, nina);
        tray.does(Does::LetIn {
            room: SOFA.into(),
            who: NINA.into(),
        });
        until("she's let in", || {
            talks.was_asked(&format!("/asks/{NINA}/let-in"))
        })
        .await;
        assert!(window.get_put_away());
        icon.is_pressed(Press::Said);
        let page = crate::RoomSettings::get(window);
        until("the room's requests", || page.get_page() == SettingsPage::Invites).await;
        assert!(!window.get_put_away() && window.get_open() == SOFA);

        talks.goes_away();
        let answered = json!({ "code": SOFA, "name": "Sofá", "in": true });
        let says = snapshot(&sofa(false, 0), None) + &event("room.answered", &answered);
        talks.hears("I was let in", says, |now| now.told.len() == 2).await;
        let let_in = words("You can join Sofá", "Your request was accepted");
        assert_eq!(talks.says_something().await, let_in);
        icon.is_pressed(Press::Said);
        until("the room's page", || window.get_open() == SOFA).await;
        assert!(core.now().borrow().wants.is_none(), "from outside");
    });
}

pub fn nothing_is_said_in_sight_or_of_what_is_off() {
    let talks = talks();
    minutes(0);
    made_up::run(async move {
        let Made { window, icon, .. } = &talks.made;
        let page = Notifications::get(window);
        talks.leo_is_live(false).await;
        talks.leo_is_live(true).await;
        made_up::pause().await;
        assert_eq!(icon.last_said(), None, "the window shows it");
        talks.goes_away();
        made_up::pause().await;
        assert_eq!(icon.last_said(), None, "nor later");

        // Each time around he's live again, long after.
        let mut at = 0;
        let mut again = async || {
            talks.leo_is_live(false).await;
            at += 30;
            minutes(at);
            talks.leo_is_live(true).await;
            made_up::pause().await;
            made_up::pause().await;
            icon.last_said().is_some()
        };
        page.invoke_look();
        page.set_live(1);
        page.invoke_changed_it();
        assert!(again().await, "every room is picked at first");
        page.invoke_pick(SOFA.into(), false);
        assert!(!again().await);
        page.invoke_look();
        assert!(!page.invoke_picked(SOFA.into(), page.get_picks()));
        page.set_live(2);
        page.invoke_changed_it();
        assert!(!again().await);
        page.set_live(0);
        page.invoke_changed_it();
        assert!(again().await);
        page.set_all(false);
        page.invoke_changed_it();
        assert!(!again().await);

        // Off in Windows: it's seen when the page opens, and when the person is back.
        assert!(!page.get_blocked());
        icon.allows.off.set(true);
        page.invoke_look();
        assert!(page.get_blocked());
        page.invoke_open_windows_settings();
        assert_eq!(icon.allows.opened.get(), 1);
        icon.allows.off.set(false);
        window.invoke_is_used();
        assert!(!page.get_blocked());
    });
}

#[test]
fn whats_chosen_is_there_the_next_time() {
    let folder = tempfile::tempdir().unwrap();
    let chosen = || Chosen::of(Some(folder.path()));
    assert_eq!(*chosen().now.borrow(), Choices::default());
    chosen().change(|now| (now.live, now.seat) = (Live::Picked, false));
    let now = chosen().now.take();
    assert_eq!((now.live, now.seat, now.asks), (Live::Picked, false, true));
    fs::write(folder.path().join("notifications.json"), "broken").unwrap();
    assert_eq!(*chosen().now.borrow(), Choices::default());
}
