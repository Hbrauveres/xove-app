//! Every way into Xovê from outside, with it wired as when it's opened: none of them starts a share or
//! turns my camera or my microphone on. The rest is made up:
//! the API lies, and there's no video.
use super::*;
use crate::{
    Gate as Way, MicStand, MyCamera, Showing, Voice,
    link::hand_over,
    made_up::{self, Answer, until},
    profile::Form,
    rooms,
    signing::{self, Mine},
    streams::{Screen, Wanted},
    watch::Back,
};
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
    time::Instant,
};
use xove_core::notify::Does;
use xove_share::testing::camera::MadeUp;

const ROOM: &str = "S0FA0000";
const ME: &str = "MEMEMEME";

/// A full picture that says I share already, then every event there is, and some that there aren't.
fn lies() -> String {
    let me = json!({ "code": ME, "name": "Hugo", "picture": null, "status": "MEMBER", "admin": true });
    let room = |role: &str| json!({ "code": ROOM, "name": "Sofá", "picture": null, "role": role, "people": 2, "live": true, "voice": "everyone" });
    let stream = |kind: &str| {
        json!({
            "room": ROOM, "kind": kind, "code": ME, "name": "Hugo", "picture": null, "mine": true,
            "since": "2026-12-31T00:00:00Z", "settings": { "quality": "1080p", "mode": "smooth" },
        })
    };
    let here = json!({ "code": ME, "name": "Hugo", "picture": null, "since": "2026-12-31T00:00:00Z" });
    let view = json!({
        "streams": [stream("screen"), stream("camera")], "free": 4, "watching": [], "here": [here],
    });
    let snapshot = json!({
        "me": me, "rooms": [room("MEMBER")],
        "inside": { "room": ROOM, "seat": { "status": "in" }, "view": view },
    });
    let who = json!({ "room": ROOM, "code": ME });
    let watch = json!({ "room": ROOM, "code": "BIA00000", "sharerCode": ME, "kind": "screen" });
    let ended = json!({ "room": ROOM, "code": ME, "kind": "screen" });
    let order = json!({ "room": ROOM, "code": ME, "kind": "screen", "source": "s1", "muted": false });
    let on = json!({ "room": ROOM, "code": ME, "kind": "camera", "camera": "1", "muted": false });
    let gone = json!({ "room": ROOM, "code": ME, "kind": "camera" });
    let events = [
        ("snapshot", snapshot.clone()),
        ("stream.ended", gone),
        ("stream.start", on.clone()),
        ("camera.start", on.clone()),
        ("camera", on),
        ("stream.ended", ended),
        ("stream.updated", stream("screen")),
        ("stream.updated", stream("camera")),
        ("watch.updated", watch),
        ("watch.cleared", who.clone()),
        (
            "seats.updated",
            json!({ "room": ROOM, "total": 20, "taken": 2, "waiting": 0 }),
        ),
        ("person.left", who.clone()),
        (
            "person.arrived",
            json!({ "room": ROOM, "code": ME, "name": "Hugo", "picture": null, "since": "2026-12-31T00:00:00Z" }),
        ),
        (
            "person.changed",
            json!({ "code": ME, "name": "Hugo B", "picture": null }),
        ),
        ("room.updated", json!({ "room": room("MODERATOR") })),
        ("room.updated", json!({ "room": room("OWNER") })),
        (
            "room.now",
            json!({ "code": ROOM, "people": 3, "live": true, "version": 9 }),
        ),
        (
            "room.asked",
            json!({ "code": ROOM, "name": "Sofá", "asker": { "name": "Bia" } }),
        ),
        (
            "room.answered",
            json!({ "code": ROOM, "name": "Sofá", "in": true }),
        ),
        ("members.changed", json!({})),
        ("profile.changed", json!({})),
        ("access.updated", json!({ "status": "MEMBER" })),
        (
            "seat.updated",
            json!({ "room": ROOM, "status": "offered", "seconds": 60 }),
        ),
        ("seat.updated", json!({ "room": ROOM, "status": "in" })),
        ("stream.start", order.clone()),
        ("stream.unmuted", order.clone()),
        ("share", order.clone()),
        ("voice.start", order.clone()),
        ("microphone.unmuted", order),
        ("snapshot", snapshot),
    ];
    let said = events.map(|(name, data)| format!("event: {name}\ndata: {data}\n\n"));
    said.concat()
}

/// The app's own stream and nothing else, with a word for this run of it.
fn is_the_stream(what: &str) -> bool {
    let run = what.strip_prefix("GET /api/events?for=app&run=");
    run.is_some_and(|run| {
        run.len() == 22
            && run
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    })
}

/// All that a press on a notification can do, but to give up my seat, which would end this.
fn said_by_windows() -> [Does; 6] {
    let (room, who) = (ROOM.to_owned(), ME.to_owned());
    [
        Does::Watch {
            room: room.clone(),
            who: who.clone(),
            kind: xove_core::room::Kind::Camera,
        },
        Does::Join { room: room.clone() },
        Does::Asks { room: room.clone() },
        Does::LetIn {
            room: room.clone(),
            who: who.clone(),
        },
        Does::TurnAway {
            room: room.clone(),
            who,
        },
        Does::Room { room },
    ]
}

/// Run by `made_up`, with the window alive.
pub fn no_door_from_outside_starts_a_share() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sharing.txt");
    let log = folder.path().join("camera.txt");
    let cameras = MadeUp::with(&["Desk"]);
    let connections = Arc::new(AtomicU32::new(0));
    let counted = connections.clone();
    let (api, heard) = made_up::api(move |what| match what {
        "GET /api/me" => Answer::ok(format!(r#"{{"code":"{ME}","name":"Hugo","status":"MEMBER"}}"#)),
        _ if is_the_stream(what) => {
            // Cut twice, then it stays: a link waits until Xovê is connected, and a slow window misses an instant.
            let cut = counted.fetch_add(1, SeqCst) < 2;
            Answer::ok(lies() + if cut { "" } else { made_up::STAYS })
        }
        _ if what.ends_with("/enter") || what.ends_with("/accept") => Answer::ok(r#"{"status":"in"}"#),
        _ => Answer::no(404),
    });
    let work = tokio::runtime::Runtime::new().unwrap();
    let (core, following) = xove_core::live::start(api.clone());
    work.spawn(following);
    let window = AppWindow::new().unwrap();
    let toasts = signing::toasts(&window);
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let (wants, _wanted) = watch::channel(Wanted::default());
    let inside = crate::room::connect(&window, work.handle(), &api, &core, &screen, wants);
    let stills = crate::stills::connect(&window, work.handle(), &api, &core);
    rooms::connect(&window, work.handle(), &api, &core, &inside, stills);
    crate::gate::connect(&window, work.handle(), &api, &core, &toasts);
    let (lend, joined) = watch::channel(None);
    let asked_who_plays = Arc::new(AtomicU32::new(0));
    let asks = asked_who_plays.clone();
    let controls = connect(
        &window,
        work.handle(),
        &api,
        &core,
        Video {
            joined,
            feeds,
            cameras: cameras.clone(),
            hears: Arc::new(move || {
                asks.fetch_add(1, SeqCst);
                None
            }),
        },
        &toasts,
        Some(folder.path().to_owned()),
    );
    // The window over the other programs has my controls too, and it never brings Xovê to the front by itself.
    let over = OverWindow::new().unwrap();
    let came = Rc::new(Cell::new(0));
    let comes = came.clone();
    controls.are_also_in(&over, move || {
        comes.set(comes.get() + 1);
        false
    });
    // And so does the menu of its icon in the tray.
    let icon = crate::tray::tests::MadeUpIcon::default();
    let (_standing, stands) = watch::channel(xove_core::version::Standing::default());
    let reaches = crate::tray::Reaches {
        work: work.handle(),
        api: &api,
        core: &core,
        inside: &inside,
    };
    let tray = crate::tray::connect(&window, reaches, &controls, stands, icon.ways(None)).unwrap();
    // Nothing of this PC is ever looked at here.
    Sharing::get(&window).on_opened(|| panic!("the picker opened by itself"));
    let name = format!("doors {}", std::process::id());
    let mine = Mine {
        name: name.clone(),
        scheme: "xove-dev",
        session: None,
        link: Some(format!("xove-dev://share?room={ROOM}&source=s1")),
    };
    let inside_it = work.enter();
    let (desk, to_do, signs) = xove_core::sign_in::start(api.clone(), core.clone(), mine.scheme.into());
    work.spawn(signs);
    let form = Form::new(api.clone());
    let _ready = signing::connect(&window, &work, &api, &core, &desk, to_do, mine, form, toasts);
    drop(inside_it);
    // As the crash screen opens it: I was sharing there.
    let words = ["--back", "yes", ROOM].map(str::to_owned);
    let back = Back::read(words.into_iter());
    assert!(back.as_ref().is_some_and(|back| back.shared));
    slint::spawn_local(rooms::stays_known(core.clone(), window.as_weak(), back)).unwrap();
    window.set_showing(Showing::App);
    window.show().unwrap();

    made_up::run(async move {
        let _kept = (work, inside);
        let now = core.now();
        until("I'm in the room", || now.borrow().seated_in().is_some()).await;
        // A second Xovê hands each of these over.
        let links = [
            format!("xove-dev://room?code={ROOM}"),
            "xove-dev://invite?code=1NV1TE00".into(),
            format!("xove-dev://share?code={ROOM}&source=s1"),
            format!("xove-dev://camera?code={ROOM}"),
            "xove-dev://turn-on-camera".into(),
            "xove-dev://start-sharing".into(),
            format!("xove-dev://speak?code={ROOM}"),
            "--record".into(),
            String::new(),
        ];
        let second =
            std::thread::spawn(move || links.iter().for_each(|link| hand_over(&name, link).unwrap()));
        let (sharing, filming) = (Sharing::get(&window), MyCamera::get(&window));
        let voice = Voice::get(&window);
        let (its_share, its_camera) = (Sharing::get(&over), MyCamera::get(&over));
        let its_voice = Voice::get(&over);
        let menu = tray.menu();
        let menus_voice = Voice::get(&menu);
        let its_off = || {
            its_share.get_stand() == SharingStand::None
                && its_camera.get_stand() == SharingStand::None
                && its_voice.get_mic() == MicStand::Off
                && menus_voice.get_mic() == MicStand::Off
        };
        // The room's video is there and gone, as after each cut, and the button can be pressed.
        let began = Instant::now();
        until("the API said it all again", || {
            lend.send_replace(None);
            icon.is_pressed_in_every_way();
            sharing.set_can(true);
            assert!(sharing.get_stand() == SharingStand::None);
            assert!(filming.get_stand() == SharingStand::None);
            assert!(voice.get_mic() == MicStand::Off);
            its_share.set_can(true);
            assert!(its_off());
            began.elapsed() > Duration::from_secs(2) && connections.load(SeqCst) >= 3
        })
        .await;
        until("all were handed over", || second.is_finished()).await;
        second.join().unwrap();
        until("the link's card came", || {
            Way::get(&window).get_step() != crate::GateStep::None
        })
        .await;
        // What Windows says for Xovê is pressed, and its buttons.
        for does in said_by_windows() {
            tray.does(does);
            assert!(its_off() && sharing.get_stand() == SharingStand::None);
            assert!(filming.get_stand() == SharingStand::None && voice.get_mic() == MicStand::Off);
        }
        let answers = |what: &str| what.contains("/asks/");
        until("who asked was answered", || {
            heard
                .lock()
                .unwrap()
                .iter()
                .filter(|asked| answers(&asked.what))
                .count()
                == 2
        })
        .await;
        made_up::pause().await;
        assert!(its_off() && now.borrow().seated_in().is_some());
        // The room's bar goes with me to Home, back to the room, and out of it from there.
        for _ in 0..3 {
            rooms::go_home(&window);
            assert_eq!(window.get_mine().code, ROOM, "its bar is on Home");
            window.invoke_go(ROOM.into(), crate::SettingsPage::None);
            assert_eq!(window.get_open(), ROOM);
            made_up::pause().await;
        }
        rooms::go_home(&window);
        window.invoke_exit_mine();
        until("I'm out of the room", || now.borrow().seated_in().is_none()).await;
        assert!(sharing.get_stand() == SharingStand::None && filming.get_stand() == SharingStand::None);
        assert!(voice.get_mic() == MicStand::Off);
        assert!(!file.exists(), "sharing was asked for");
        assert_eq!(sharing.get_asked(), 0, "nor the picker");
        assert!(its_off() && its_share.get_asked() == 0);
        assert_eq!((came.get(), sharing.get_brought()), (0, 0));
        assert_eq!(asked_who_plays.load(SeqCst), 0, "nor who can be heard");
        assert!(!log.exists(), "my camera was asked for");
        assert_eq!((cameras.opened(), filming.get_listed()), (0, 0));
        let streams = |what: &str| what.starts_with("POST") && what.contains("/streams");
        assert!(heard.lock().unwrap().iter().all(|asked| !streams(&asked.what)));

        // What a press calls does get there: all of the above would have been noticed. This one was in no room, so it's
        // refused.
        sharing.set_chosen("w1".into());
        sharing.invoke_share();
        until("it was asked for, and refused", || {
            file.exists() && sharing.get_stand() == SharingStand::None
        })
        .await;
        // And so does the camera's, which there's no video to send to.
        filming.invoke_turn_on();
        until("it was asked for, and refused", || {
            log.exists() && filming.get_stand() == SharingStand::None
        })
        .await;
        assert_eq!(cameras.opened(), 0, "not even for a moment");
        // So does the microphone's. There's no video here, so it's never opened.
        voice.invoke_speak(true);
        let wrote =
            || std::fs::read_to_string(&file).is_ok_and(|log| log.contains("microphone not turned on"));
        until("the microphone was asked for", wrote).await;
        assert!(voice.get_mic() == MicStand::Off);

        // The same presses in the other window get to the same places: its camera's and its microphone's. Its share asks for
        // Xovê first, which isn't there, so there's no picker.
        std::fs::write(&log, "").unwrap();
        its_camera.invoke_turn_on();
        until("it was asked for", || {
            std::fs::read(&log).is_ok_and(|log| !log.is_empty())
        })
        .await;
        std::fs::write(&file, "").unwrap();
        its_voice.invoke_speak(true);
        until("the microphone was asked for", wrote).await;
        its_share.invoke_choose();
        until("Xovê was asked for", || came.get() == 1).await;
        assert_eq!(sharing.get_brought(), 0);
        assert!(its_off());
        assert_eq!(cameras.opened(), 0);
    });
}
