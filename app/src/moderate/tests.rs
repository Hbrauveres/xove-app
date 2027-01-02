use super::*;
use crate::{
    Showing,
    made_up::{self, Answer, Asked, pause, until},
    room::tests::now as room_of,
    rooms::tests::press,
    signing,
};
use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::{Model, platform::Key};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
};
use xove_core::{moderation::TimeOut, now::Seat, rooms::MyRoom};

const NOON: i64 = 1_798_804_800;
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;

fn then(seconds: i64) -> Timestamp {
    Timestamp::from_second(NOON + seconds).unwrap()
}

/// A room with me, its moderator Leo, and Nina, who is timed out for 5 hours. Lia was banned from it.
struct There {
    window: AppWindow,
    tell: watch::Sender<Now>,
    sounds: watch::Sender<HashSet<Sound>>,
    /// Seconds after noon.
    clock: Rc<Cell<i64>>,
    changes: Arc<Mutex<Vec<Asked>>>,
    reads: Arc<AtomicUsize>,
    _work: tokio::runtime::Runtime,
}

impl There {
    /// `refuses`: what a change is answered, if it isn't done.
    fn new(mine: Role, refuses: impl Fn() -> Option<Answer> + Send + Sync + 'static) -> Self {
        let work = tokio::runtime::Runtime::new().unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let (count, unbanned) = (reads.clone(), AtomicBool::new(false));
        let (api, changes) = made_up::api(move |what| match what {
            "GET /api/rooms/SOFA/members" => {
                let all = [
                    ("LEO", "MODERATOR"),
                    ("NINA", "MEMBER"),
                    ("GIL", "MEMBER"),
                    ("DAVI", "MEMBER"),
                ];
                let all = all.map(|(code, role)| {
                    serde_json::json!({ "code": code, "name": code, "picture": null, "role": role, "since": then(0) })
                });
                Answer::ok(serde_json::json!(all).to_string())
            }
            "GET /api/rooms/SOFA/bans" => {
                count.fetch_add(1, SeqCst);
                let one = |code: &str, until: Option<Timestamp>| {
                    serde_json::json!({
                        "code": code, "name": code, "picture": null, "by": { "code": "HUGO", "name": "Hugo" },
                        "at": then(0), "reason": "Ads", "until": until,
                    })
                };
                let bans = (!unbanned.load(SeqCst)).then(|| one("LIA", None));
                let time_outs = [
                    one("NINA", Some(then(5 * HOUR))),
                    one("LEO", Some(then(9 * HOUR))),
                ];
                let all = serde_json::json!({ "bans": Vec::from_iter(bans), "timeOuts": time_outs });
                Answer::ok(all.to_string())
            }
            what if what.starts_with("GET") => Answer::no(404),
            what => refuses().unwrap_or_else(|| {
                if what == "DELETE /api/rooms/SOFA/bans/LIA" {
                    unbanned.store(true, SeqCst);
                }
                Answer::no(204)
            }),
        });
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.show().unwrap();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        window.set_open("SOFA".into());
        let mut now = room_of("LEO screen", &["LEO", "NINA", "GIL"]);
        now.rooms[0].role = mine;
        let (tell, news) = watch::channel(now);
        let (sounds, sounding) = watch::channel(HashSet::new());
        let clock = Rc::new(Cell::new(0));
        let hands = clock.clone();
        listen(
            &window,
            work.handle(),
            &api,
            (news, sounding),
            &signing::toasts(&window),
            Rc::new(move || (then(hands.get()), 0)),
        );
        Self {
            window,
            tell,
            sounds,
            clock,
            changes,
            reads,
            _work: work,
        }
    }

    fn asks(&self) -> Moderates<'_> {
        Moderates::get(&self.window)
    }

    /// Time out, End time-out, Disconnect and Ban.
    fn may(&self, code: &str) -> [bool; 4] {
        let may = self.asks().invoke_may(code.into(), 0);
        [may.time_out, may.ends, may.disconnect, may.ban]
    }

    fn left(&self, code: &str) -> String {
        self.asks().invoke_left(code.into(), 0).into()
    }

    fn toast(&self) -> String {
        crate::Toasts::get(&self.window).get_text().into()
    }

    fn asks_about(&self, what: crate::ModerateAsks, code: &str) {
        self.asks().invoke_ask(
            what,
            Moderated {
                code: code.into(),
                name: code.into(),
                ..Default::default()
            },
        );
    }

    fn sent(&self) -> Vec<(String, String)> {
        let mut changes = self.changes.lock().unwrap();
        changes.drain(..).map(|one| (one.what, one.body)).collect()
    }

    fn streams(&self, streams: &str) {
        let room = room_of(streams, &["LEO", "NINA", "GIL"]).room;
        self.tell.send_modify(|now| now.room = room);
    }

    fn read(&self) -> usize {
        self.reads.load(SeqCst)
    }

    async fn knows(&self) {
        until("who is timed out", || !self.left("NINA").is_empty()).await;
    }
}

const NOTHING: [bool; 4] = [false; 4];

pub fn what_they_send_is_ended_from_their_menu_when_there_is_any() {
    let there = There::new(Role::Moderator, || {
        let stopped = r#"{"stopped":[{"code":"NINA","kind":"camera"}],"refused":[]}"#;
        Some(Answer::ok(stopped))
    });
    made_up::run(async move {
        there.knows().await;
        let asks = there.asks();
        let may = |code: &str| {
            let may = asks.invoke_may(code.into(), 0);
            (may.mic, may.sound, may.stop)
        };
        assert_eq!(may("NINA"), (false, false, 0), "nothing of theirs goes out");
        there.streams("NINA screen,NINA camera,LEO screen");
        let on = |all: &[(&str, Part)]| {
            let all = all.iter().map(|(code, part)| Sound::new(code, *part));
            there.sounds.send_replace(all.collect());
        };
        on(&[
            ("NINA", Part::Voice),
            ("NINA", Part::Screen),
            ("LEO", Part::Voice),
            ("LEO", Part::Screen),
            ("GIL", Part::Voice),
        ]);
        until("all of it", || may("NINA") == (true, true, 2)).await;
        assert_eq!(may("GIL"), (true, false, 0));
        assert_eq!(may("LEO"), (false, false, 0), "another moderator");
        on(&[]);
        until("they're silent", || may("NINA") == (false, false, 2)).await;

        asks.invoke_microphone_off("NINA".into());
        until("it's off", || {
            there.toast() == "Nina's microphone is off for everyone"
        })
        .await;
        asks.invoke_mute_stream("NINA".into());
        until("it's muted", || {
            there.toast() == "Nina's stream is muted for everyone"
        })
        .await;
        asks.invoke_stop_streams("NINA".into(), "NINA camera".into());
        until("one stopped", || there.toast() == "Nina's stream was stopped").await;
        asks.invoke_stop_streams("NINA".into(), "NINA".into());
        until("both", || there.toast() == "Nina's streams were stopped").await;
        asks.invoke_stop_streams("LEO".into(), "HUGO".into());
        let [mic, sound, one, both] = &there.sent()[..] else {
            panic!("four of them");
        };
        assert_eq!(mic.0, "POST /api/rooms/SOFA/members/NINA/microphone/off");
        assert_eq!(sound.0, "POST /api/rooms/SOFA/members/NINA/streams/screen/mute");
        assert_eq!(one.1, r#"{"streams":[{"code":"NINA","kind":"camera"}]}"#);
        let all = r#"{"streams":[{"code":"NINA","kind":"screen"},{"code":"NINA","kind":"camera"}]}"#;
        assert_eq!(both.1, all);
    });
}

pub fn one_of_xoves_admins_only_stops_and_disconnects() {
    let there = There::new(Role::Member, || None);
    made_up::run(async move {
        let read = there.read();
        there.streams("LEO screen");
        there.tell.send_modify(|now| now.rooms[0].admin = true);
        until("they may", || there.may("LEO") == [false, false, true, false]).await;
        let may = there.asks().invoke_may("LEO".into(), 0);
        assert_eq!((may.stop, may.mic, may.sound), (1, false, false));
        assert_eq!(there.may("HUGO"), NOTHING);
        pause().await;
        assert_eq!(there.read(), read, "who is banned isn't theirs to read");
    });
}

pub fn several_are_only_those_who_show_as_chosen() {
    static SAYS: Mutex<&str> = Mutex::new("");
    let there = There::new(Role::Owner, || Some(Answer::ok(*SAYS.lock().unwrap())));
    made_up::run(async move {
        there.knows().await;
        let several = crate::Several::get(&there.window);
        there.streams("");
        until("no streams", || !several.get_may_stop()).await;
        assert!(!several.get_may_stop() && several.get_may_disconnect());
        there.streams("LEO screen,NINA screen,NINA camera");
        until("there are streams", || several.get_may_stop()).await;
        let list = || several::listed(&several);
        let row = |code: &str, on| (code.to_owned(), on);

        several.invoke_ask(true);
        assert_eq!(list(), [row("Leo", true), row("Nina", true)]);
        assert_eq!((several.get_chosen(), several.get_streams()), (2, 3));
        // Whoever starts now wasn't chosen by anyone.
        there.streams("LEO screen,NINA screen,NINA camera,GIL screen");
        until("Gil is there", || list().len() == 3).await;
        assert_eq!(list()[2], row("Gil", false));
        several.invoke_turn("LEO".into());
        assert_eq!((several.get_chosen(), several.get_streams()), (1, 2));
        several.invoke_turn_all();
        assert_eq!(several.get_chosen(), 3, "first all of them");
        several.invoke_turn_all();
        assert_eq!(several.get_chosen(), 0);
        several.invoke_go();
        several.invoke_turn("NINA".into());
        several.invoke_turn("GIL".into());
        *SAYS.lock().unwrap() = r#"{"stopped":[{"code":"NINA","kind":"screen"},{"code":"NINA","kind":"camera"}],"refused":["GIL"]}"#;
        let closes = several.get_closes();
        several.invoke_go();
        several.invoke_go();
        assert!(several.get_busy());
        until("who wasn't", || {
            there.toast() == "You can't stop the streams of Gil"
        })
        .await;
        until("it closes", || {
            several.get_closes() > closes && !several.get_busy()
        })
        .await;
        several.invoke_closed();
        let sent = there.sent();
        assert_eq!(sent.len(), 1, "once, and never with nobody");
        assert!(!sent[0].1.contains("LEO") && sent[0].1.contains("GIL"));

        // A bad one stays for longer than the next would wait.
        while !there.toast().is_empty() {
            crate::Toasts::get(&there.window).invoke_dismiss();
            pause().await;
        }
        several.invoke_ask(false);
        assert_eq!(several.get_chosen(), 3);
        *SAYS.lock().unwrap() = r#"{"disconnected":["GIL","LEO","NINA"],"refused":[]}"#;
        several.invoke_go();
        until("they're out", || there.toast() == "3 people were disconnected").await;
        until("it's over", || !several.get_busy()).await;
        several.invoke_closed();

        // I may no longer: it closes by itself.
        several.invoke_ask(false);
        let closes = several.get_closes();
        there.tell.send_modify(|now| now.rooms[0].role = Role::Member);
        until("not mine to do", || several.get_closes() > closes).await;
        assert!(!several.get_may_stop() && !several.get_may_disconnect());
    });
}

pub fn what_i_may_do_goes_by_both_roles() {
    let there = There::new(Role::Owner, || None);
    made_up::run(async move {
        there.knows().await;
        assert_eq!(there.may("GIL"), [true, false, true, true]);
        assert_eq!(there.may("NINA"), [false, true, true, true], "timed out");
        assert_eq!(
            there.may("LEO"),
            [false, true, true, true],
            "the owner may act on a moderator"
        );
        assert_eq!(
            there.may("DAVI"),
            [true, false, false, true],
            "not inside, there's nowhere to take them from"
        );
        for code in ["HUGO", "LIA", ""] {
            assert_eq!(there.may(code), NOTHING, "{code}");
        }

        there.tell.send_modify(|now| now.rooms[0].role = Role::Moderator);
        until("less", || there.may("LEO") == NOTHING).await;
        assert_eq!(there.may("GIL"), [true, false, true, true]);
        assert!(there.left("LEO").starts_with("Timed out"), "it's still known");

        there.tell.send_modify(|now| now.rooms[0].role = Role::Member);
        until("nothing", || there.may("GIL") == NOTHING).await;
        assert_eq!(there.left("NINA"), "");
        assert!(there.sent().is_empty());
    });
}

pub fn what_is_left_counts_down_by_itself() {
    let there = There::new(Role::Owner, || None);
    made_up::run(async move {
        there.knows().await;
        let until_when = || there.asks().invoke_until("NINA".into(), 0).to_string();
        assert_eq!(
            (there.left("NINA").as_str(), until_when().as_str()),
            ("Timed out, 5 hours left", "Until 17:00")
        );
        for (at, left) in [
            (2 * HOUR, "Timed out, 3 hours left"),
            (5 * HOUR - 10 * MINUTE, "Timed out, 10 minutes left"),
            (5 * HOUR - 20, "Timed out, 1 minute left"),
            (5 * HOUR, ""),
        ] {
            there.clock.set(at);
            until(left, || there.left("NINA") == left).await;
        }
        assert_eq!(there.may("NINA"), [true, false, true, true], "it's over");
        assert!(there.sent().is_empty(), "nobody had to end it");

        // Mine too, in the room I'm in.
        there.clock.set(0);
        let why = Some("Spoilers".to_owned());
        there.tell.send_modify(|now| {
            now.rooms[0].time_out = Some(TimeOut {
                until: then(HOUR),
                reason: why,
            });
        });
        let asks = there.asks();
        until("mine", || asks.get_my_title() == "Timed out until 13:00").await;
        assert_eq!(asks.get_my_left(), "Timed out, 1 hour left");
        assert_eq!(asks.get_my_reason(), "Reason: Spoilers");
        there.clock.set(HOUR);
        until("the box", || {
            asks.get_my_title().is_empty() && asks.get_my_reason().is_empty()
        })
        .await;
    });
}

pub fn a_time_out_and_a_ban_say_what_was_chosen() {
    let there = There::new(Role::Moderator, || None);
    made_up::run(async move {
        there.knows().await;
        let asks = there.asks();
        let ends = |ready, many, unit| asks.invoke_ends(ready, many, unit, 0).to_string();
        for (chosen, says) in [
            ((0, 0, 0), "Until 12:05"),
            ((1, 0, 0), "Until 13:00"),
            ((2, 0, 0), "Until tomorrow at 12:00"),
            ((4, 90, 0), "Until 13:30"),
            ((4, 0, 1), ""),
            ((4, 366, 2), ""),
            ((4, -1, 2), ""),
        ] {
            assert_eq!(ends(chosen.0, chosen.1, chosen.2), says, "{chosen:?}");
        }
        there.asks_about(crate::ModerateAsks::TimeOut, "GIL");
        asks.set_ready(4);
        asks.set_many(2);
        asks.set_unit(1);
        asks.set_reason("  Too  loud ".into());
        // It lasts from when it's confirmed.
        there.clock.set(MINUTE);
        let (closes, read) = (asks.get_closes(), there.read());
        asks.invoke_time_out();
        assert!(asks.get_busy());
        until("it's done", || there.toast() == "GIL is timed out").await;
        until("it closes", || asks.get_closes() > closes && !asks.get_busy()).await;
        until("it's read again", || there.read() > read).await;
        let sent = there.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "PUT /api/rooms/SOFA/members/GIL/time-out");
        let body: serde_json::Value = serde_json::from_str(&sent[0].1).unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "until": then(2 * HOUR + MINUTE), "reason": "Too loud" })
        );

        there.asks_about(crate::ModerateAsks::Ban, "GIL");
        assert_eq!(
            (asks.get_reason().as_str(), asks.get_ready()),
            ("", 1),
            "nothing of the last one"
        );
        asks.set_messages(true);
        asks.invoke_ban();
        until("they're banned", || there.toast() == "GIL is banned").await;
        let body = there.sent().remove(0);
        assert_eq!(body.0, "PUT /api/rooms/SOFA/bans/GIL");
        let body: serde_json::Value = serde_json::from_str(&body.1).unwrap();
        assert_eq!(body, serde_json::json!({ "reason": null, "messages": true }));
    });
}

pub fn a_refusal_is_said_and_all_of_it_is_read_again() {
    static LOST: AtomicBool = AtomicBool::new(false);
    let there = There::new(Role::Moderator, || {
        Some(if LOST.load(SeqCst) {
            Answer::no(503)
        } else {
            Answer {
                status: 403,
                body: r#"{"detail":"Only the room's owner can do that."}"#.into(),
            }
        })
    });
    made_up::run(async move {
        there.knows().await;
        let asks = there.asks();
        let read = there.read();
        asks.invoke_disconnect("GIL".into());
        until("the no", || there.toast() == "Only the room's owner can do that.").await;
        until("it's read again", || there.read() > read).await;

        there.asks_about(crate::ModerateAsks::TimeOut, "GIL");
        let closes = asks.get_closes();
        asks.invoke_time_out();
        until("there's nothing to try again", || asks.get_closes() > closes).await;

        // Nobody was reached: what was written isn't lost.
        LOST.store(true, SeqCst);
        there.asks_about(crate::ModerateAsks::Ban, "GIL");
        asks.set_reason("Ads".into());
        let closes = asks.get_closes();
        asks.invoke_ban();
        until("it's said", || there.toast() == NOT_DONE).await;
        until("it can be tried again", || !asks.get_busy()).await;
        assert_eq!((asks.get_closes(), asks.get_reason().as_str()), (closes, "Ads"));
    });
}

pub fn a_dialog_i_may_no_longer_use_closes() {
    let there = There::new(Role::Owner, || None);
    made_up::run(async move {
        there.knows().await;
        let asks = there.asks();
        for (change, back) in [
            (Role::Member, "they aren't mine to ban"),
            (Role::Moderator, "nor is another moderator"),
        ] {
            there.asks_about(crate::ModerateAsks::Ban, "LEO");
            pause().await;
            let closes = asks.get_closes();
            assert!(!asks.get_who().code.is_empty());
            there.tell.send_modify(|now| now.rooms[0].role = change);
            until(back, || asks.get_closes() > closes).await;
            asks.invoke_ban();
            there.tell.send_modify(|now| now.rooms[0].role = Role::Owner);
            until("mine again", || there.may("LEO")[3]).await;
        }
        assert!(there.sent().is_empty());
    });
}

pub fn the_members_of_another_room_are_moderated_in_that_one() {
    let there = There::new(Role::Moderator, || None);
    there.tell.send_modify(|now| {
        // I'm in Movies, where I only belong, and Nina is there too.
        let movies = MyRoom {
            role: Role::Member,
            ..crate::rooms::tests::room("MOVIES")
        };
        now.rooms.push(movies);
        now.seat = Seat::In;
        (now.at, now.wants) = (Some("MOVIES".into()), Some("MOVIES".into()));
    });
    made_up::run(async move {
        pause().await;
        let mine = there.tell.borrow().mine().cloned();
        assert_eq!(mine.as_deref(), Some("MOVIES"));
        assert_eq!(there.may("NINA"), NOTHING, "not where I am");
        let settings = RoomSettings::get(&there.window);
        settings.set_page(SettingsPage::Members);
        there.knows().await;
        assert_eq!(
            there.may("NINA"),
            [false, true, false, true],
            "she isn't in that one to disconnect"
        );
        assert_eq!(there.may("LEO"), NOTHING);
        there.asks_about(crate::ModerateAsks::Ban, "GIL");
        there.asks().invoke_ban();
        until("it's done", || there.toast() == "GIL is banned").await;
        assert_eq!(there.sent()[0].0, "PUT /api/rooms/SOFA/bans/GIL");

        // The members of one where I only belong, from one that I look after.
        there.tell.send_modify(|now| {
            now.rooms.iter_mut().for_each(|room| {
                room.role = if room.code == "MOVIES" {
                    Role::Owner
                } else {
                    Role::Member
                };
            });
        });
        until("nothing in this one", || there.may("NINA") == NOTHING).await;
        settings.set_page(SettingsPage::None);
        until("where I am again", || {
            there.may("NINA") == [true, false, true, true]
        })
        .await;
    });
}

pub fn the_page_ends_what_my_role_allows() {
    let there = There::new(Role::Moderator, || None);
    made_up::run(async move {
        let page = Page::get(&there.window);
        RoomSettings::get(&there.window).set_page(SettingsPage::Bans);
        page.invoke_read();
        until("they're there", || {
            page.get_known() && page.get_timed_out().row_count() == 2
        })
        .await;
        let rows = |list: ModelRc<Sanctioned>| -> Vec<(String, bool)> {
            list.iter().map(|one| (one.name.into(), one.may_end)).collect()
        };
        assert_eq!(
            rows(page.get_timed_out()),
            [("NINA".into(), true), ("LEO".into(), false)]
        );
        // A ban is anyone's to undo, of those who look after the room.
        assert_eq!(rows(page.get_banned()), [("LIA".into(), true)]);
        let nina = page.get_timed_out().row_data(0).unwrap();
        assert_eq!(
            (nina.when.as_str(), nina.left.as_str()),
            ("Today at 17:00", "5 hours left")
        );
        assert_eq!((nina.by.as_str(), nina.reason.as_str()), ("You", "Ads"));

        page.invoke_unban("LIA".into());
        page.invoke_unban("LIA".into());
        until("it's done", || {
            there.toast() == "LIA is unbanned. A new invite is needed to return."
        })
        .await;
        until("they're out of the list", || page.get_banned().row_count() == 0).await;
        assert_eq!(there.sent().len(), 1, "pressed twice, it's asked once");

        // One that runs out leaves by itself.
        there.clock.set(5 * HOUR);
        until("it's over", || page.get_timed_out().row_count() == 1).await;
        assert!(there.sent().is_empty());
    });
}

fn pass() {
    (0..8).for_each(|_| mock_elapsed_time(Duration::from_millis(100)));
}

fn says(window: &AppWindow, name: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, name)
        .next()
        .is_some()
}

#[test]
fn a_list_in_a_dialog_opens_over_its_foot_and_closes_by_itself() {
    let window = crate::rooms::tests::window();
    window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
    let asks = Moderates::get(&window);
    asks.on_ends(|_, _, _, _| "Until 13:00".into());
    asks.invoke_ask(
        crate::ModerateAsks::TimeOut,
        Moderated {
            name: "Gil".into(),
            ..Default::default()
        },
    );
    pass();
    assert!(says(&window, "Time out Gil") && !says(&window, "days"));
    asks.set_ready(4);
    pass();
    press(&window, "Of what");
    pass();
    let place = |name: &str| {
        ElementHandle::find_by_accessible_label(&window, name)
            .last()
            .expect(name)
    };
    let (days, action) = (place("days"), place("Cancel"));
    assert!(days.size().height > 0.0 && action.size().height > 0.0);
    let key = |key: Key| {
        let text: SharedString = key.into();
        for event in [
            slint::platform::WindowEvent::KeyPressed { text: text.clone() },
            slint::platform::WindowEvent::KeyReleased { text },
        ] {
            window.window().dispatch_event(event);
        }
        pass();
    };
    key(Key::Escape);
    assert!(says(&window, "Cancel") && !says(&window, "days"), "only the list");
    press(&window, "Of what");
    pass();
    press(&window, "days");
    pass();
    assert_eq!(asks.get_unit(), 2);
    key(Key::Escape);
    assert!(!says(&window, "Cancel"));
}

#[test]
fn what_cannot_be_kept_turns_the_action_off() {
    let window = crate::rooms::tests::window();
    let asks = Moderates::get(&window);
    asks.on_ends(|_, many, _, _| if many == 0 { "" } else { "Until 13:00" }.into());
    asks.on_reason_wrong(|reason| rules::reason(&reason).unwrap_or_default().into());
    let done = Rc::new(Cell::new(0));
    let told = done.clone();
    asks.on_time_out(move || told.set(told.get() + 1));
    asks.invoke_ask(
        crate::ModerateAsks::TimeOut,
        Moderated {
            name: "Gil".into(),
            ..Default::default()
        },
    );
    pass();
    let action = || {
        ElementHandle::find_by_accessible_label(&window, "Time out")
            .last()
            .unwrap()
    };
    asks.set_reason("a".repeat(201).into());
    pass();
    action().invoke_accessible_default_action();
    assert_eq!(done.get(), 0);
    assert!(says(&window, rules::REASON_LONG));
    asks.set_reason("".into());
    asks.set_ready(4);
    asks.set_many(0);
    pass();
    action().invoke_accessible_default_action();
    assert_eq!(done.get(), 0);
    asks.set_many(3);
    pass();
    action().invoke_accessible_default_action();
    assert_eq!(done.get(), 1);
}
