use super::*;
use crate::{
    Showing,
    made_up::{self, Answer, pause, until},
    room_settings::tests::there,
    rooms::tests::press,
    signing,
};
use i_slint_backend_testing::{ElementHandle, ElementQuery, mock_elapsed_time};
use slint::Model;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering::SeqCst},
};
use xove_core::now::Me;

const SOFA: &str = r#"{"code":"SOFA","name":"Sofá","picture":null,
    "owner":{"code":"BIA","name":"Bia Lima","picture":null},"people":7,"streams":4,"created":"2026-08-20T10:00:00Z",
    "restriction":{"kind":"people","until":"2027-01-08T21:13:00Z","reason":"Too many strangers"},
    "next":{"code":"LEO","name":"Leo","picture":null}}"#;
const ALONE: &str = r#"{"code":"ALONE","name":"Alone","picture":null,
    "owner":{"code":"RAFA","name":"Rafa","picture":null},"people":1,"streams":1,"created":"2027-01-01T10:00:00Z",
    "restriction":{"kind":"closed","until":null,"reason":"A test"},"next":null}"#;

fn at(time: &str) -> Timestamp {
    time.parse().unwrap()
}

fn clock() -> Clock {
    Rc::new(|| (at("2027-01-01T21:13:00Z"), 0))
}

fn me(admin: bool) -> Option<Me> {
    let me = r#"{"code":"HUGO","name":"Hugo","picture":null,"status":"ACTIVE"}"#;
    let me: Me = serde_json::from_str(me).unwrap();
    Some(Me { admin, ..me })
}

/// The whole of it, against an API that's made up. Run by `made_up`, with the window alive.
pub fn an_admin_acts_on_a_whole_room_and_a_no_is_said() {
    let work = tokio::runtime::Runtime::new().unwrap();
    let (reads, no) = (Arc::new(AtomicU32::new(0)), Arc::new(Mutex::new(None::<Answer>)));
    let list = Arc::new(Mutex::new(format!("[{SOFA},{ALONE}]")));
    let (counted, refuses, rooms) = (reads.clone(), no.clone(), list.clone());
    let (api, changes) = made_up::api(move |what| {
        if what == "GET /api/admin/rooms" {
            counted.fetch_add(1, SeqCst);
            return Answer::ok(rooms.lock().unwrap().clone());
        }
        if let Some(no) = refuses.lock().unwrap().take() {
            return no;
        }
        match what {
            "POST /api/admin/rooms/SOFA/streams/stop" => Answer::ok(r#"{"count":4}"#),
            "POST /api/admin/rooms/ALONE/streams/stop" => Answer::ok(r#"{"count":1}"#),
            "POST /api/admin/rooms/SOFA/disconnect" => Answer::ok(r#"{"count":0}"#),
            _ => Answer::ok(""),
        }
    });
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.show().unwrap();
    window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
    let toasts = signing::toasts(&window);
    let (tell, news) = watch::channel(Now {
        link: Link::Live,
        me: me(true),
        ..Now::default()
    });
    window.set_admin(true);
    listen(&window, work.handle(), &api, news, &toasts, clock());
    let shown = window.as_weak();
    made_up::run(async move {
        let window = shown.unwrap();
        let (admin, settings) = (Admin::get(&window), RoomSettings::get(&window));
        let row = |at: usize| admin.get_rooms().row_data(at).unwrap();
        let toast = || crate::Toasts::get(&window).get_text().to_string();
        // Each waits for the one before it.
        let dismiss = || crate::Toasts::get(&window).invoke_dismiss();
        let sent = || -> Vec<(String, String)> {
            let mut changes = changes.lock().unwrap();
            changes.drain(..).map(|one| (one.what, one.body)).collect()
        };
        let refuse = |status: u16, body: &str| {
            *no.lock().unwrap() = Some(Answer {
                status,
                body: body.into(),
            });
        };
        pause().await;
        assert_eq!(reads.load(SeqCst), 0, "nothing is asked until its page opens");

        window.invoke_go("".into(), SettingsPage::EveryRoom);
        until("the rooms", || admin.get_rooms().row_count() == 2).await;
        let sofa = row(0);
        assert_eq!(
            (sofa.owner.as_str(), sofa.people, sofa.streams),
            ("Bia Lima", 7, 4)
        );
        assert_eq!(
            (sofa.restriction.as_str(), sofa.until.as_str()),
            ("No new people", "Until January 8 at 21:13")
        );
        assert_eq!((sofa.created.as_str(), sofa.next.as_str()), ("August 20", "Leo"));
        assert_eq!(row(1).until, "Until it's lifted");

        // Done: it's said, its dialog leaves, and what's counted is read again.
        admin.invoke_ask(AdminAsks::Stop, sofa.clone());
        until("the question", || there(&window, "Stop every stream in Sofá?")).await;
        let (closes, before) = (admin.get_closes(), reads.load(SeqCst));
        admin.invoke_confirm();
        assert!(admin.get_busy());
        until("it's done", || toast() == "4 streams were stopped in Sofá").await;
        dismiss();
        until("it's closed", || admin.get_closes() == closes + 1).await;
        until("read again", || reads.load(SeqCst) > before).await;
        assert!(!admin.get_busy());
        assert_eq!(
            sent(),
            [("POST /api/admin/rooms/SOFA/streams/stop".into(), "".into())]
        );
        admin.invoke_ask(AdminAsks::Stop, row(1));
        admin.invoke_confirm();
        until("one", || toast() == "1 stream was stopped in Alone").await;
        dismiss();
        admin.invoke_ask(AdminAsks::Disconnect, row(0));
        admin.invoke_confirm();
        until("nobody", || toast() == "No one else was in Sofá").await;
        dismiss();
        until("it's closed", || !admin.get_asks()).await;
        sent();

        // While it's asked, it's about as many as there are now. With none left there's nothing to ask.
        let now_has = |people: u32, streams: u32| {
            let now = format!(r#""people":{people},"streams":{streams}"#);
            let sofa = SOFA.replace(r#""people":7,"streams":4"#, &now);
            *list.lock().unwrap() = format!("[{sofa},{ALONE}]");
            admin.invoke_read();
        };
        for (asks, one_left, less, none, says) in [
            (
                AdminAsks::Stop,
                "Stop stream",
                (7, 1),
                (7, 0),
                "No streams are live in Sofá any more",
            ),
            (
                AdminAsks::Disconnect,
                "Disconnect 1 person",
                (1, 0),
                (0, 0),
                "No one is in Sofá any more",
            ),
        ] {
            admin.invoke_ask(asks, row(0));
            until("the question", || admin.get_asks()).await;
            now_has(less.0, less.1);
            until("one is left", || there(&window, one_left)).await;
            let closes = admin.get_closes();
            now_has(none.0, none.1);
            until("it says so", || toast() == says).await;
            dismiss();
            assert_eq!(admin.get_closes(), closes + 1);
            until("it's closed", || !admin.get_asks()).await;
            // Once: nobody is asked any more.
            let before = reads.load(SeqCst);
            admin.invoke_read();
            until("read again", || reads.load(SeqCst) > before).await;
            pause().await;
            assert_ne!(toast(), says);
            now_has(7, 4);
            until("as it was", || row(0).streams == 4).await;
        }
        assert_eq!(sent(), [], "nothing was done to it");

        // A change starts as the restriction is, and its end is counted from now.
        admin.invoke_ask(AdminAsks::Restrict, row(1));
        assert_eq!(
            (admin.get_kind(), admin.get_ready(), admin.get_reason().as_str()),
            (2, 3, "A test")
        );
        admin.invoke_ask(AdminAsks::Restrict, row(0));
        assert_eq!(
            (admin.get_kind(), admin.get_ready(), admin.get_reason().as_str()),
            (1, 1, "Too many strangers")
        );
        admin.set_kind(0);
        admin.set_reason("  A film   night ".into());
        admin.invoke_confirm();
        until("it's changed", || toast() == "The restriction was changed").await;
        dismiss();
        assert_eq!(
            sent(),
            [(
                "PUT /api/admin/rooms/SOFA/restriction".into(),
                r#"{"kind":"sharing","reason":"A film night","until":"2027-01-08T21:13:00Z"}"#.into()
            )]
        );
        // Until it's lifted.
        admin.set_ready(UNTIL_LIFTED);
        admin.invoke_confirm();
        until("it's sent", || !changes.lock().unwrap().is_empty()).await;
        assert!(sent()[0].1.contains(r#""until":null"#));
        admin.invoke_lift("ALONE".into());
        assert_eq!(admin.get_busy_with(), "ALONE");
        until("it's lifted", || toast() == "Alone is no longer restricted").await;
        dismiss();
        until("its button is back", || admin.get_busy_with().is_empty()).await;
        assert_eq!(sent()[0].0, "DELETE /api/admin/rooms/ALONE/restriction");

        // A no says why and closes it, as what was offered is old. Nobody reached keeps what was written.
        admin.invoke_ask(AdminAsks::Transfer, row(0));
        refuse(409, r#"{"detail":"Someone else would get this room now."}"#);
        let (closes, before) = (admin.get_closes(), reads.load(SeqCst));
        admin.invoke_confirm();
        until("the no", || toast() == "Someone else would get this room now.").await;
        dismiss();
        until("it's closed", || admin.get_closes() == closes + 1).await;
        until("read again", || reads.load(SeqCst) > before).await;
        assert_eq!(sent()[0].1, r#"{"to":"LEO"}"#);
        admin.invoke_ask(AdminAsks::Delete, row(0));
        refuse(503, "");
        let closes = admin.get_closes();
        admin.invoke_confirm();
        assert_eq!(settings.get_leaving(), "SOFA");
        until("nobody was reached", || toast() == NOT_DONE).await;
        dismiss();
        until("it can be tried again", || !admin.get_busy()).await;
        assert_eq!(
            (admin.get_closes(), settings.get_leaving().as_str()),
            (closes, "")
        );

        // Deleted: it leaves the list, and the room's own people hear it from the news, not from here.
        *list.lock().unwrap() = format!("[{ALONE}]");
        admin.invoke_confirm();
        until("it's deleted", || toast() == "Sofá was deleted").await;
        dismiss();
        until("it's out", || admin.get_rooms().row_count() == 1).await;
        assert_eq!(settings.get_leaving(), "SOFA");

        // Someone else deletes the one I'm asked about.
        admin.invoke_ask(AdminAsks::Delete, row(0));
        let closes = admin.get_closes();
        *list.lock().unwrap() = "[]".into();
        admin.invoke_read();
        until("it's closed", || admin.get_closes() == closes + 1).await;
        until("none", || there(&window, "There are no rooms.")).await;

        // No admin any more: its page is left, and nothing of it is kept.
        *list.lock().unwrap() = format!("[{SOFA}]");
        admin.invoke_read();
        until("it's back", || admin.get_rooms().row_count() == 1).await;
        window.set_admin(false);
        tell.send_modify(|now| now.me = me(false));
        until("it's forgotten", || admin.get_rooms().row_count() == 0).await;
        until("Home", || settings.get_page() == SettingsPage::None).await;
        window.invoke_go("".into(), SettingsPage::EveryRoom);
        pause().await;
        assert_eq!(settings.get_page(), SettingsPage::None);
    });
}

#[test]
fn what_lasts_is_one_thats_ready_or_written() {
    let hours = |ready, many, unit| lasts(ready, many, unit).map(|one| one.as_hours());
    assert_eq!(
        [0, 1, 2].map(|ready| hours(ready, 5, 0)),
        [Some(24), Some(168), Some(744)]
    );
    assert_eq!(hours(4, 3, 2), Some(72));
    for cannot in [
        (UNTIL_LIFTED, 3, 2),
        (4, 0, 2),
        (4, 366, 2),
        (4, -1, 0),
        (4, 1, 9),
    ] {
        assert_eq!(hours(cannot.0, cannot.1, cannot.2), None, "{cannot:?}");
    }
}

fn settle() {
    (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
}

/// The page with the drawing's rooms, and nobody who answers.
fn page() -> AppWindow {
    let window = crate::rooms::tests::window();
    window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
    sample(&window);
    window.set_admin(true);
    window.invoke_go("".into(), SettingsPage::EveryRoom);
    settle();
    window
}

fn off(window: &AppWindow, name: &str) -> bool {
    let all = ElementHandle::find_by_accessible_label(window, name);
    all.last().expect(name).accessible_enabled() == Some(false)
}

fn write(window: &AppWindow, name: &str, words: &str) {
    let all = ElementHandle::find_by_accessible_label(window, name);
    all.last().expect(name).set_accessible_value(words);
    settle();
}

fn menu(window: &AppWindow, room: &str) {
    press(window, &format!("More for {room}"));
    settle();
}

#[test]
fn its_menu_has_only_what_there_is_to_do() {
    let window = page();
    let all = [
        "Stop every stream",
        "Disconnect everyone",
        "Restrict room",
        "Change the restriction",
        "Lift the restriction",
        "Transfer room",
        "Delete room",
    ];
    for (room, has) in [
        ("Sofá", vec![0, 1, 2, 5, 6]),
        ("Studies", vec![1, 2, 5, 6]),
        ("Movies", vec![3, 4, 5, 6]),
        ("Racing", vec![3, 4, 5, 6]),
    ] {
        menu(&window, room);
        let shown: Vec<_> = (0..all.len()).filter(|at| there(&window, all[*at])).collect();
        assert_eq!(shown, has, "{room}");
        // Nobody else is in Racing.
        assert_eq!(off(&window, "Transfer room"), room == "Racing", "{room}");
        menu(&window, room);
    }
}

#[test]
fn giving_it_away_or_deleting_it_needs_its_name() {
    let window = page();
    let confirmed = Rc::new(Cell::new(0));
    let count = confirmed.clone();
    Admin::get(&window).on_confirm(move || count.set(count.get() + 1));
    for (row, asks, action) in [
        ("Transfer room", "Transfer Sofá to Leo?", "Transfer"),
        ("Delete room", "Delete Sofá?", "Delete room"),
    ] {
        confirmed.set(0);
        menu(&window, "Sofá");
        press(&window, row);
        settle();
        assert!(there(&window, asks), "{asks}");
        for (written, is_off) in [("", true), ("Sof", true), ("Sofá", false)] {
            write(&window, "Type Sofá to confirm", written);
            assert_eq!(off(&window, action), is_off, "{action} with {written:?}");
        }
        press(&window, action);
        assert_eq!(confirmed.get(), 1, "{action}");
        window.invoke_close_every_room();
        settle();
        assert!(!there(&window, asks));
    }
}

#[test]
fn a_restriction_needs_a_reason_and_an_end_that_can_be() {
    let window = page();
    let admin = Admin::get(&window);
    menu(&window, "Sofá");
    press(&window, "Restrict room");
    settle();
    assert!(there(&window, "Streams stop now, and no one can share."));
    assert!(there(&window, "Until January 8 at 21:13"));
    assert!(off(&window, "Restrict"));
    for (written, is_off) in [("  ", true), ("A film", false)] {
        write(&window, "Reason", written);
        assert_eq!(off(&window, "Restrict"), is_off, "{written:?}");
    }
    write(&window, "Reason", &"a".repeat(201));
    assert!(off(&window, "Restrict") && there(&window, rules::REASON_LONG));
    write(&window, "Reason", "A film");
    press(&window, "Custom");
    settle();
    assert!(there(&window, "Until January 4 at 21:13") && !off(&window, "Restrict"));
    admin.set_many(0);
    settle();
    assert!(off(&window, "Restrict"));
    press(&window, "Until lifted");
    press(&window, "Closed");
    settle();
    assert!(there(&window, "Everyone is disconnected, and no one can enter."));
    assert!(!off(&window, "Restrict"));
    assert_eq!((admin.get_kind(), admin.get_ready()), (2, UNTIL_LIFTED));
}

#[test]
fn why_a_room_is_restricted_is_said_over_it() {
    let window = page();
    let hint = crate::Hinting::get(&window);
    for (opens_at, says) in [("admin-hint", "Opened again after a closed room"), ("admin", "")] {
        opens(&window, opens_at);
        if says.is_empty() {
            let exits = slint::platform::WindowEvent::PointerExited;
            window.window().dispatch_event(exits);
        }
        settle();
        assert_eq!(hint.get_on(), !says.is_empty());
        assert!(says.is_empty() || hint.get_name() == says, "{}", hint.get_name());
    }
}

#[test]
fn a_long_reason_goes_on_more_lines_and_leaves_the_name_over_it_in_sight() {
    let window = page();
    for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        window.window().set_size(slint::LogicalSize::new(width, height));
        settle();
        let mut sizes = Vec::new();
        for name in ["admin-hint", "admin-long"] {
            opens(&window, name);
            settle();
            settle();
            let hint = ElementQuery::from_root(&window)
                .match_inherits("HintView")
                .find_first();
            let hint = hint.unwrap();
            let (at, size) = (hint.absolute_position(), hint.size());
            assert!(hint.computed_opacity() > 0.9 && at.x >= 0.0 && at.x + size.width <= width);
            sizes.push(size);
            if name == "admin-hint" {
                // "No new people", of the row above, which is in the middle of its own with a line under it.
                let rows = ElementQuery::from_root(&window)
                    .match_inherits("RoomsTable")
                    .match_descendants()
                    .match_inherits("ListRow")
                    .find_all();
                let above = &rows[3];
                let middle = above.absolute_position().y + above.size().height / 2.0;
                assert!(at.y >= middle, "{} {middle}", at.y);
                let below = rows[4].absolute_position().y + rows[4].size().height / 2.0;
                assert!(at.y + size.height < below);
            }
        }
        let [short, long] = sizes[..] else { unreachable!() };
        assert!(long.height > 2.0 * short.height, "{long:?}");
        let most = 272.0 * crate::App::get(&window).get_part();
        assert!(short.width < most && (long.width - most).abs() < 1.0, "{long:?}");
    }
}

#[test]
fn a_menu_and_a_question_are_never_open_together() {
    let window = page();
    let admin = Admin::get(&window);
    let floating = || {
        let open = crate::Floating::get(&window);
        (open.get_menu_open(), open.get_dialog_open())
    };
    let sofa = admin.get_rooms().row_data(0).unwrap();
    menu(&window, "Sofá");
    assert_eq!(floating(), (true, false));
    admin.invoke_ask(AdminAsks::Stop, sofa.clone());
    settle();
    assert_eq!(floating(), (false, true));
    // What's behind it can't open one over it, whoever asks.
    menu(&window, "Racing");
    assert_eq!(floating(), (false, true));
    assert!(there(&window, "Stop every stream in Sofá?"));
    // Another question takes its place.
    admin.invoke_ask(AdminAsks::Disconnect, sofa);
    settle();
    assert!(
        there(&window, "Disconnect everyone from Sofá?") && !there(&window, "Stop every stream in Sofá?")
    );
    window.invoke_close_every_room();
    settle();
    assert_eq!(floating(), (false, false));
}

#[test]
fn a_day_of_another_year_is_short() {
    for (day, says) in [
        ("September 20, 2025", "Sep 20, 2025"),
        ("September 20", "September 20"),
        ("Yesterday", "Yesterday"),
    ] {
        assert_eq!(short(day.into()), says);
    }
}

/// For the pictures: the rooms of the drawing.
pub fn sample(window: &AppWindow) {
    let face = |name: &str| format!(r#"{{"code":"{name}","name":"{name}","picture":null}}"#);
    let room = |name: &str, owner: &str, people, streams, created: &str, restriction: &str, next: &str| {
        let next = if next.is_empty() {
            "null".into()
        } else {
            face(next)
        };
        format!(
            r#"{{"code":"{name}","name":"{name}","picture":null,"owner":{},"people":{people},"streams":{streams},
            "created":"{created}T10:00:00Z","restriction":{restriction},"next":{next}}}"#,
            face(owner)
        )
    };
    let people = r#"{"kind":"people","until":"2027-01-04T18:00:00Z","reason":"Invites sent to strangers"}"#;
    let closed = r#"{"kind":"closed","until":null,"reason":"Opened again after a closed room"}"#;
    let rooms = [
        room("Sofá", "Bia", 7, 4, "2026-08-20", "null", "Leo"),
        room("Friday games", "Nina", 5, 1, "2026-08-28", "null", "Hugo"),
        room("Studies", "Davi", 3, 0, "2026-09-02", "null", "Gil"),
        room("Movies", "Leo", 0, 0, "2026-09-09", people, "Nina"),
        room("Racing", "Rafa", 0, 0, "2026-10-15", closed, ""),
        room("Music", "Gil", 2, 0, "2026-11-03", "null", "Davi"),
    ];
    let rooms: Vec<AnyRoom> = serde_json::from_str(&format!("[{}]", rooms.join(","))).unwrap();
    let work = tokio::runtime::Runtime::new().unwrap();
    let (api, _) = made_up::api(|_| Answer::no(404));
    let (tell, _read) = mpsc::unbounded_channel();
    let desk = Desk(Rc::new(Inner {
        window: window.as_weak(),
        work: work.handle().clone(),
        api,
        toasts: signing::toasts(window),
        clock: clock(),
        rows: ModelRc::new(VecModel::default()),
        read: RefCell::new(Some(rooms)),
        faces: RefCell::default(),
        tell,
        turn: Cell::default(),
        minutes: Timer::default(),
    }));
    let admin = Admin::get(window);
    admin.set_rooms(desk.0.rows.clone());
    desk.show();
    admin.set_known(true);
    admin.on_ends(move |ready, many, unit, _| {
        let until = desk.until(ready, many, unit).map(|until| desk.says(until));
        until.unwrap_or_default().into()
    });
    admin.on_reason_wrong(|reason| rules::reason(&reason).unwrap_or_default().into());
    admin.on_is_empty(|reason| rules::tidy_line(&reason).is_empty());
}

/// Opens what a picture is of: the page alone, a room's menu, or one of the dialogs.
pub fn opens(window: &AppWindow, name: &str) {
    let admin = Admin::get(window);
    let row = |at: usize| admin.get_rooms().row_data(at).unwrap();
    let written = "Streams of a paid channel";
    window.invoke_close_every_room();
    if name == "admin-long" {
        let long = "Maximiliana Aparecida dos Santos";
        let mut one = row(3);
        (one.name, one.owner, one.created) = (long.into(), long.into(), "Sep 20, 2025".into());
        // As long as one may be.
        let reason = "Streams of a paid channel, after two warnings. ".repeat(5);
        one.reason = reason.chars().take(199).chain(['.']).collect::<String>().into();
        admin.get_rooms().set_row_data(3, one);
    }
    match name {
        "admin-menu" => press(window, "More for Sofá"),
        "admin-menu-restricted" => press(window, "More for Racing"),
        "admin-stop" => admin.invoke_ask(AdminAsks::Stop, row(0)),
        "admin-disconnect" => admin.invoke_ask(AdminAsks::Disconnect, row(0)),
        "admin-transfer" => admin.invoke_ask(AdminAsks::Transfer, row(0)),
        "admin-delete" => admin.invoke_ask(AdminAsks::Delete, row(0)),
        "admin-restrict" => admin.invoke_ask(AdminAsks::Restrict, row(0)),
        "admin-restrict-custom" => {
            admin.invoke_ask(AdminAsks::Restrict, row(0));
            admin.set_ready(4);
        }
        "admin-restrict-written" => {
            admin.invoke_ask(AdminAsks::Restrict, row(0));
            admin.set_reason(written.into());
        }
        "admin-change" => admin.invoke_ask(AdminAsks::Restrict, row(4)),
        "admin-hint" | "admin-long" => {
            // Home's hidden cards have the same names.
            let rows = ElementQuery::from_root(window)
                .match_inherits("RoomsTable")
                .match_descendants()
                .match_inherits("ListRow")
                .find_all();
            let label = &rows[if name == "admin-long" { 3 } else { 4 }];
            let (at, size) = (label.absolute_position(), label.size());
            let position = slint::LogicalPosition::new(at.x + size.width * 0.66, at.y + size.height / 2.0);
            let moved = slint::platform::WindowEvent::PointerMoved { position };
            window.window().dispatch_event(moved);
        }
        _ => {}
    }
}
