//! The people of a room and my place in it, as each person would try them: from outside, joining, the queue, the column,
//! what I hear, and what happens when something goes away midway.
use crate::{
    AppWindow, Hinting, RailRoom, RoomPerson, Scene, Watching, made_up,
    pictures::Pictures,
    room::{
        self, Inside,
        tests::{among, now},
    },
    rooms::tests::{press, window},
    streams::{Feeds, Screen, Wanted},
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
use slint::{
    ComponentHandle, Global, LogicalPosition, Model, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::watch;
use xove_core::{
    live,
    now::{Link, Now, Seat, SeatProblem},
    status::Video,
};

mod away;

/// Who belongs to the room, each with their role.
type Members = Arc<Mutex<Vec<(&'static str, &'static str)>>>;

struct There {
    window: AppWindow,
    inside: Inside,
    wanted: watch::Receiver<Wanted>,
    look: Arc<Mutex<Option<String>>>,
    looks: Arc<AtomicUsize>,
    members: Members,
    /// Gives the window the next answer about a room from outside, if one came.
    hear: RefCell<Box<dyn FnMut() -> bool>>,
    _work: tokio::runtime::Runtime,
}

impl There {
    fn new() -> Self {
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
        window.set_open_room(RailRoom {
            code: "SOFA".into(),
            name: "Sofá".into(),
            letters: "So".into(),
            people: 5,
            ..Default::default()
        });
        window.set_open("SOFA".into());
        window.set_may_invite(true);
        let work = tokio::runtime::Runtime::new().unwrap();
        let look = Arc::new(Mutex::new(None::<String>));
        let looks = Arc::new(AtomicUsize::new(0));
        let (theirs, count) = (look.clone(), looks.clone());
        let members = Members::default();
        let belong = members.clone();
        let (api, _) = made_up::api(move |what| {
            if what.ends_with("/members") {
                let one = |(name, role): (&str, &str)| {
                    serde_json::json!({ "code": name.to_uppercase(), "name": name, "picture": null, "role": role,
                        "since": "2026-10-01T10:00:00Z" })
                };
                let all: Vec<_> = belong.lock().unwrap().iter().copied().map(one).collect();
                return made_up::Answer::ok(serde_json::json!(all).to_string());
            }
            if !what.ends_with("/outside") {
                return made_up::Answer::no(404);
            }
            count.fetch_add(1, Ordering::SeqCst);
            let look = theirs.lock().unwrap().clone();
            look.map_or_else(|| made_up::Answer::no(500), made_up::Answer::ok)
        });
        let (core, _following) = live::start(api.clone());
        let (wants, wanted) = watch::channel(Wanted::default());
        let screen = Screen::new(&Feeds::default());
        let inside = room::connect(&window, work.handle(), &api, &core, &screen, wants);
        crate::card::tests::pretend(&window);
        let (mut answers, tell) = (inside.answers().unwrap(), inside.clone());
        let hear = move || {
            let Ok(answer) = answers.try_recv() else {
                return false;
            };
            let is_look = matches!(answer, room::Answer::Look(..));
            tell.answered(answer);
            is_look
        };
        Self {
            window,
            inside,
            wanted,
            look,
            looks,
            members,
            hear: RefCell::new(Box::new(hear)),
            _work: work,
        }
    }

    fn show(&self, now: &Now) {
        self.inside.show(&self.window, now, &Pictures::default());
        settle();
    }

    /// From outside, with this answer or none.
    fn look(&self, now: &mut Now, streams: &str, people: &[&str], [total, waiting]: [usize; 2]) {
        let there = room::tests::now(streams, people).room.unwrap();
        let people: Vec<_> = there.here.iter().skip(1).map(|one| {
            serde_json::json!({ "code": one.code, "name": one.name, "picture": null, "since": one.since.to_string() })
        }).collect();
        let streams: Vec<_> = there.streams.iter().map(|one| {
            serde_json::json!({ "kind": one.kind.word(), "code": one.code, "name": one.name, "picture": null,
                "since": one.since.to_string(), "cover": null })
        }).collect();
        let look = serde_json::json!({ "total": total, "taken": people.len(), "waiting": waiting, "people": people, "streams": streams });
        *self.look.lock().unwrap() = Some(look.to_string());
        self.asks(now);
    }

    fn asks(&self, now: &mut Now) {
        now.rooms[0].version += 1;
        self.show(now);
        assert!(self.hears(), "the API was asked, and answered");
        self.show(now);
    }

    fn hears(&self) -> bool {
        (0..300).any(|_| {
            let heard = (self.hear.borrow_mut())();
            if !heard {
                std::thread::sleep(Duration::from_millis(5));
            }
            heard
        })
    }

    fn says(&self, words: &str) -> bool {
        find(&self.window, words).is_some()
    }

    fn heard(&self) -> Vec<(String, f32)> {
        let wanted = self.wanted.borrow();
        let mut all: Vec<_> = wanted
            .heard
            .iter()
            .map(|(sound, loud)| (format!("{} {:?}", sound.code, sound.part), *loud))
            .collect();
        all.sort_by(|one, other| one.0.cmp(&other.0));
        all
    }

    /// What shows with the mouse at rest on it.
    fn hint(&self, name: &str) -> String {
        let [x, y, wide, tall] = place(&self.window, name);
        for position in [
            LogicalPosition::new(1000.0, 400.0),
            LogicalPosition::new(x + wide / 2.0, y + tall / 2.0),
        ] {
            self.window
                .window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            settle();
        }
        let hint = Hinting::get(&self.window);
        if hint.get_on() {
            hint.get_name().into()
        } else {
            String::new()
        }
    }

    fn watching(&self) -> Watching<'_> {
        Watching::get(&self.window)
    }
}

fn find(window: &AppWindow, name: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(window, name).next()
}

fn settle() {
    for _ in 0..15 {
        mock_elapsed_time(Duration::from_millis(50));
        slint::platform::update_timers_and_animations();
    }
}

fn place(window: &AppWindow, name: &str) -> [f32; 4] {
    let piece = find(window, name).expect(name);
    let (at, size) = (piece.absolute_position(), piece.size());
    [at.x, at.y, size.width, size.height]
}

fn click(window: &AppWindow, name: &str, button: PointerEventButton) {
    let [x, y, wide, tall] = place(window, name);
    let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    let window = window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
}

fn key(window: &AppWindow, key: Key) {
    let text: SharedString = key.into();
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.window().dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

/// What the API said no to, and in which room.
fn no(room: &str, why: &str) -> Option<SeatProblem> {
    let (room, why) = (room.into(), why.into());
    Some(SeatProblem { room, why })
}

/// Out of every room.
fn out() -> Now {
    let mut now = now("", &[]);
    (now.room, now.seat, now.wants, now.at) = (None, Seat::Out, None, None);
    now
}

const TWENTY: [&str; 19] = [
    "AAA", "BBB", "CCC", "DDD", "EEE", "FFF", "GGG", "HHH", "III", "JJJ", "KKK", "LLL", "MMM", "NNN", "OOO",
    "PPP", "QQQ", "RRR", "SSS",
];

#[test]
fn twenty_people_scroll_inside_the_column_and_im_at_its_foot_or_folded_the_last_of_them() {
    let room = There::new();
    for folded in [false, true] {
        room.show(&now("", &["AAA"]));
        room.watching().invoke_set_folded(folded);
        settle();
        let [me, exit] =
            ["Hugo, your menu", "Leave room"].map(|name| among(&room.window, "PeopleColumn", name));
        let mic = among(&room.window, "PeopleColumn", "Unmute microphone");
        room.show(&now("", &TWENTY));
        if !folded {
            assert_eq!(place(&room.window, "Hugo, your menu"), me);
        }
        assert_eq!(among(&room.window, "PeopleColumn", "Leave room"), exit);
        assert!(exit[1] + exit[3] <= 720.0);
        let first = place(&room.window, "Aaa");
        let far = || {
            find(&room.window, "Sss").is_some_and(|_| {
                let last = place(&room.window, "Sss");
                last[1] >= first[1] - 1.0 && last[1] + last[3] <= if folded { mic[1] } else { me[1] }
            })
        };
        assert!(!far(), "there are more than fit");
        room.window.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(first[0] + 10.0, first[1] + 10.0),
            delta_x: 0.0,
            delta_y: -10_000.0,
        });
        settle();
        assert!(far(), "the wheel brings the last one, folded: {folded}");
        let me_now = place(&room.window, "Hugo, your menu");
        if folded {
            let last = place(&room.window, "Sss");
            assert!(me_now[1] >= last[1] + last[3] - 1.0 && me_now[1] + me_now[3] <= mic[1]);
        } else {
            assert_eq!(me_now, me);
        }
    }
}

#[test]
fn the_oldest_stream_is_first_and_who_only_came_is_in_the_order_they_came() {
    let room = There::new();
    room.show(&now(
        "LEO camera,BIA screen,LEO screen",
        &["ANA", "BIA", "LEO", "GIL"],
    ));
    let names =
        |rows: slint::ModelRc<RoomPerson>| rows.iter().map(|row| row.name.to_string()).collect::<Vec<_>>();
    assert_eq!(names(room.watching().get_live()), ["Leo", "Bia"]);
    assert_eq!(names(room.watching().get_others()), ["Ana", "Gil"]);
    let lines: Vec<_> = room
        .watching()
        .get_live()
        .row_data(0)
        .unwrap()
        .lines
        .iter()
        .collect();
    assert_eq!(lines, ["Sharing a screen and a camera"]);
}

#[test]
fn a_menu_stays_with_its_person_when_someone_above_them_leaves() {
    let room = There::new();
    room.show(&now("", &["BIA", "LEO", "RAFA"]));
    click(&room.window, "Rafa", PointerEventButton::Right);
    assert!(room.says("Mute Rafa for me"));
    room.show(&now("", &["LEO", "RAFA"]));
    assert!(room.says("Mute Rafa for me") && !room.says("Mute Leo for me"));
    press(&room.window, "Mute Rafa for me");
    settle();
    assert!(!room.watching().invoke_person_sound("RAFA".into(), 0));
    assert!(room.watching().invoke_person_sound("LEO".into(), 0));
}

#[test]
fn the_keyboard_opens_the_menu_of_whoever_it_is_on() {
    let room = There::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]));
    for (name, menu) in [("Leo, live", "Mute Leo for me"), ("Rafa", "Mute Rafa for me")] {
        // Of someone live too, whose press shows their stream.
        for shift in [false, true] {
            click(&room.window, name, PointerEventButton::Left);
            if room.says(menu) {
                key(&room.window, Key::Escape);
            }
            let shifts: SharedString = Key::Shift.into();
            if shift {
                (room.window.window()).dispatch_event(WindowEvent::KeyPressed { text: shifts.clone() });
            }
            key(&room.window, if shift { Key::F10 } else { Key::Menu });
            if shift {
                room.window
                    .window()
                    .dispatch_event(WindowEvent::KeyReleased { text: shifts });
            }
            assert!(room.says(menu), "{menu}, shift: {shift}");
            key(&room.window, Key::Escape);
            assert!(!room.says(menu));
        }
    }
}

#[test]
fn someone_who_leaves_takes_their_menu_and_the_next_one_still_opens() {
    let room = There::new();
    room.show(&now("", &["BIA", "LEO"]));
    click(&room.window, "Bia", PointerEventButton::Right);
    assert!(room.says("Mute Bia for me"));
    room.show(&now("", &["LEO"]));
    assert!(!room.says("Mute Bia for me") && !room.says("Bia"));
    click(&room.window, "Leo", PointerEventButton::Right);
    settle();
    assert!(room.says("Mute Leo for me"));
    key(&room.window, Key::Escape);
    assert!(!room.says("Mute Leo for me"));
}

#[test]
fn a_press_on_who_only_is_there_opens_their_card_and_on_who_is_live_shows_them() {
    let room = There::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]));
    click(&room.window, "Rafa", PointerEventButton::Left);
    assert_eq!(open(&room), "RAFA");
    assert!(!room.says("Mute Rafa for me"));
    click(&room.window, "Leo, live", PointerEventButton::Left);
    assert!(room.says("Leo's camera") && open(&room).is_empty());
    click(&room.window, "Leo, live", PointerEventButton::Right);
    assert!(room.says("Mute Leo for me"));
}

#[test]
fn whoever_may_not_invite_has_no_button_for_it_open_or_folded() {
    let room = There::new();
    room.window.set_may_invite(false);
    for streams in ["", "BIA screen"] {
        room.show(&now(streams, &["BIA"]));
        for folded in [false, true] {
            room.watching().invoke_set_folded(folded);
            settle();
            assert!(!room.says("Invite people"));
            room.window.set_may_invite(true);
            settle();
            assert!(room.says("Invite people"));
            room.window.set_may_invite(false);
            settle();
        }
    }
}

#[test]
fn the_queue_is_said_for_nobody_one_and_many() {
    let (room, mut now) = (There::new(), out());
    for (waiting, words) in [
        (0, "Every seat is taken"),
        (1, "1 person is in the queue"),
        (4, "4 people are in the queue"),
    ] {
        room.look(&mut now, "", &["BIA", "LEO"], [2, waiting]);
        assert!(
            room.says("Sofá is full") && room.says(words) && room.says("Join queue"),
            "{words}"
        );
    }
}

#[test]
fn who_is_there_is_named_up_to_three_and_the_rest_are_others() {
    let (room, mut now) = (There::new(), out());
    for (people, words) in [
        (&["BIA"][..], "Bia is in the room"),
        (&["BIA", "LEO", "RAFA"], "Bia, Leo and Rafa are in the room"),
        (
            &["BIA", "LEO", "RAFA", "GIL"],
            "Bia, Leo and 2 others are in the room",
        ),
        (&[], "No one is in the room"),
    ] {
        room.look(&mut now, "", people, [20, 0]);
        assert!(room.says("No one is sharing") && room.says(words), "{words}");
    }
}

#[test]
fn joining_says_so_everywhere_and_a_no_is_said_with_the_button_back() {
    let (room, mut now) = (There::new(), out());
    room.look(&mut now, "BIA screen", &["BIA"], [20, 0]);
    now.wants = Some("SOFA".into());
    room.show(&now);
    let both = |name: &str| {
        let all: Vec<_> = ElementHandle::find_by_accessible_label(&room.window, name).collect();
        (
            all.len(),
            all.iter().all(|one| one.accessible_enabled() == Some(true)),
        )
    };
    assert_eq!(both("Joining"), (2, false));
    let mine: Vec<_> = room.watching().get_me().lines.iter().collect();
    assert_eq!(mine, ["Joining"]);
    (now.wants, now.seat_problem) = (None, no("SOFA", "You were removed from this room."));
    room.show(&now);
    assert_eq!(both("Join room"), (2, true));
    assert!(room.says("You were removed from this room."));
}

#[test]
fn joining_that_takes_long_can_be_cancelled() {
    let (room, mut now) = (There::new(), out());
    for (total, joins) in [(20, "Join room"), (1, "Join queue")] {
        room.look(&mut now, "", &["BIA"], [total, 0]);
        now.wants = Some("SOFA".into());
        room.show(&now);
        assert!(
            room.says("Joining") && !room.says("Cancel"),
            "most of the time it's quick"
        );
        let early = std::rc::Rc::new(std::cell::Cell::new(false));
        let told = early.clone();
        room.watching().on_take_back(move || told.set(true));
        // It has just opened: someone who presses Join again, right there, doesn't cancel it.
        for _ in 0..8 {
            mock_elapsed_time(Duration::from_millis(50));
            slint::platform::update_timers_and_animations();
        }
        click(&room.window, "Cancel", PointerEventButton::Left);
        assert!(!early.get() && room.says("Joining"));
        settle();
        let taken_back = std::rc::Rc::new(std::cell::Cell::new(false));
        let told = taken_back.clone();
        room.watching().on_take_back(move || told.set(true));
        click(&room.window, "Cancel", PointerEventButton::Left);
        assert!(taken_back.get());
        // What the core says while the API still answers.
        now.leaving = now.wants.clone();
        room.show(&now);
        assert!(!room.says("Cancel") && !room.says("Joining") && room.says(joins));
        // The keyboard goes on from there.
        let entered = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = entered.clone();
        room.watching().on_enter(move || count.set(count.get() + 1));
        key(&room.window, Key::Return);
        assert_eq!(entered.get(), 1, "{joins}");
        (now.wants, now.leaving) = (None, None);
    }
}

#[test]
fn trying_another_room_keeps_the_one_im_in_until_its_answered() {
    let room = There::new();
    let mut now = now("LEO screen", &["LEO"]);
    now.rooms.push(crate::rooms::tests::room("OTHER"));
    (now.at, now.wants) = (Some("OTHER".into()), Some("OTHER".into()));
    room.look(&mut now, "BIA screen", &["BIA"], [20, 0]);
    let heard = room.heard();
    assert_eq!(heard.len(), 2);
    // Refused, I'm still where I was.
    now.seat_problem = no("SOFA", "No.");
    room.show(&now);
    assert!(room.says("Join room") && room.says("No."));
    assert_eq!(room.heard(), heard);
}

#[test]
fn out_of_a_room_its_covered_at_once_before_the_api_answers() {
    let room = There::new();
    let mut now = now("BIA screen", &["BIA", "LEO"]);
    room.show(&now);
    assert!(room.says("Leave room") && !room.heard().is_empty());
    // What the core says from the press on: the seat is still mine for the API.
    now.wants = None;
    room.show(&now);
    assert!(room.says("Bia is live") && room.says("Join room") && !room.says("Leave room"));
    assert!(room.heard().is_empty());
}

#[test]
fn how_loud_someone_is_goes_with_them_to_another_room() {
    let room = There::new();
    room.show(&now("BIA screen", &["BIA"]));
    room.watching().invoke_set_person_volume("BIA".into(), 0.25);
    let mut other = now("BIA screen", &["BIA"]);
    other.rooms = vec![crate::rooms::tests::room("OTHER")];
    (other.at, other.wants) = (Some("OTHER".into()), Some("OTHER".into()));
    room.window.set_open("OTHER".into());
    room.show(&other);
    assert_eq!(room.heard()[0], ("BIA Screen".to_owned(), 0.25));
}

#[test]
fn someone_who_leaves_and_comes_back_is_as_loud_as_i_left_them() {
    let room = There::new();
    let watching = room.watching();
    room.show(&now("BIA screen,LEO screen", &["BIA", "LEO"]));
    watching.invoke_set_person_volume("LEO".into(), 0.5);
    watching.invoke_set_person_sound("LEO".into(), false);
    room.show(&now("BIA screen", &["BIA"]));
    room.show(&now("BIA screen,LEO screen", &["BIA", "LEO"]));
    assert_eq!(watching.invoke_person_volume("LEO".into(), 0), 0.5);
    assert!(!watching.invoke_person_sound("LEO".into(), 0));
}

#[test]
fn a_held_seat_that_runs_out_offers_the_queue_again() {
    let (room, mut now) = (There::new(), out());
    (now.at, now.wants) = (Some("SOFA".into()), Some("SOFA".into()));
    now.seat = Seat::Offered { seconds: 30 };
    room.look(&mut now, "", &["BIA", "LEO"], [2, 1]);
    assert!(room.says("A seat is available") && room.says("Decline"));
    assert_eq!(room.watching().get_held_of(), 60, "half of the ring is left");
    (now.seat, now.at, now.wants) = (Seat::Out, None, None);
    room.show(&now);
    assert!(room.says("Sofá is full") && room.says("Join queue") && !room.says("Decline"));
}

#[test]
fn a_menu_near_the_foot_of_the_smallest_window_stays_inside_it() {
    let room = There::new();
    room.show(&now("", &TWENTY));
    let last = TWENTY
        .iter()
        .map(|code| code[..1].to_owned() + &code[1..].to_lowercase())
        .rfind(|name| {
            find(&room.window, name).is_some_and(|row| row.absolute_position().y + row.size().height < 600.0)
        })
        .unwrap();
    click(&room.window, &last, PointerEventButton::Right);
    let [x, y, wide, tall] = place(&room.window, &format!("Mute {last} for me"));
    assert!(x >= 0.0 && y >= 0.0 && x + wide <= 1280.0 && y + tall <= 720.0);
}

#[test]
fn a_lost_connection_is_said_in_the_room_too() {
    let room = There::new();
    let mut now = now("BIA screen", &["BIA"]);
    now.link = Link::Cut;
    room.window.set_offline("Connection lost. Trying again".into());
    room.show(&now);
    let seen = ElementHandle::find_by_accessible_label(&room.window, "Connection lost. Trying again")
        .any(|one| one.size().width > 0.0 && one.absolute_position().x > 0.0);
    assert!(seen && !room.window.get_open().is_empty());
}

#[test]
fn why_one_room_said_no_isnt_said_in_another() {
    let (room, mut now) = (There::new(), out());
    now.rooms.push(crate::rooms::tests::room("OTHER"));
    now.seat_problem = no("SOFA", "You were removed from this room.");
    room.look(&mut now, "", &["BIA"], [20, 0]);
    assert!(room.says("You were removed from this room."));
    room.window.set_open("OTHER".into());
    room.asks(&mut now);
    assert!(room.says("Bia is in the room") && !room.says("You were removed from this room."));
}

#[test]
fn trouble_with_the_video_of_my_room_isnt_said_over_one_i_only_look_into() {
    let (room, mut now) = (There::new(), out());
    room.look(&mut now, "BIA screen", &["BIA"], [20, 0]);
    for (whose, said) in [("OTHER", false), ("SOFA", true)] {
        room::say_video(&room.window, Some(whose), &Video::TakenOver);
        settle();
        assert_eq!(room.says("Joined from another Xovê"), said, "{whose}");
    }
}

#[test]
fn what_the_video_server_answers_is_never_shown_as_it_is() {
    let room = There::new();
    room.show(&now("BIA screen", &["BIA"]));
    let why =
        "engine: signal failure: ws failure: wss://rtc.example.test/rtc?access_token=[token] HTTP error: 503";
    room::say_video(&room.window, Some("SOFA"), &Video::NotReached(why.into()));
    settle();
    let shown = room.watching().get_problem();
    assert!(
        !shown.is_empty() && !shown.contains("wss://") && !shown.contains("503"),
        "{shown}"
    );
}

#[test]
fn without_an_answer_the_column_doesnt_say_nobody_is_there() {
    let (room, mut now) = (There::new(), out());
    room.asks(&mut now);
    assert!(room.says("5 people are in the room"));
    assert!(!room.says("0 of 0 people"));
}

#[test]
fn a_look_that_failed_is_asked_again() {
    let (room, mut now) = (There::new(), out());
    room.asks(&mut now);
    let before = room.looks.load(Ordering::SeqCst);
    for _ in 0..80 {
        settle();
    }
    room.show(&now);
    assert!(room.hears() && room.looks.load(Ordering::SeqCst) > before);
}

#[test]
fn how_loud_i_made_someone_isnt_there_for_the_next_account() {
    let room = There::new();
    room.show(&now("BIA screen", &["BIA"]));
    room.watching().invoke_set_person_volume("BIA".into(), 0.25);
    room.show(&Now::signed_out(false));
    let mut other = now("BIA screen", &["BIA"]);
    let me = other.me.as_mut().unwrap();
    (me.code, me.name) = ("ANA".into(), "Ana".into());
    room.show(&other);
    assert_eq!(room.heard()[0], ("BIA Screen".to_owned(), 1.0));
}

#[test]
fn from_outside_the_people_dont_look_as_if_they_could_be_pressed() {
    let (room, mut now) = (There::new(), out());
    room.look(&mut now, "BIA screen", &["BIA", "RAFA"], [20, 0]);
    for name in ["Bia, live", "Rafa"] {
        let row = find(&room.window, name).unwrap();
        let pressable = row.accessible_role() == Some(AccessibleRole::Button);
        assert!(!pressable || row.accessible_enabled() == Some(false), "{name}");
    }
}

#[test]
fn the_keyboard_stays_on_what_folds_the_names() {
    let room = There::new();
    room.show(&now("", &["BIA"]));
    click(&room.window, "Hide the names", PointerEventButton::Left);
    assert!(room.watching().get_folded());
    key(&room.window, Key::Return);
    assert!(!room.watching().get_folded());
}

#[test]
fn long_names_on_the_stage_stay_beside_the_people() {
    let (room, mut now) = (There::new(), out());
    let long = ["B", "L", "R"].map(|letter| format!("{letter}{}", "A".repeat(31)));
    let codes: Vec<_> = long.iter().map(String::as_str).collect();
    let streams = codes
        .iter()
        .map(|code| format!("{code} screen"))
        .collect::<Vec<_>>()
        .join(",");
    room.look(&mut now, &streams, &codes, [20, 0]);
    let title = room.watching().get_says_who() + " are live";
    let [x, _, wide, _] = place(&room.window, &title);
    let column = place(&room.window, "People in Sofá");
    assert!(
        x >= column[0] + column[2] && x + wide <= 1280.0,
        "{x} {wide}, beside {column:?}"
    );
}

#[test]
fn everything_someone_does_is_said_and_not_only_the_first_of_it() {
    let room = There::new();
    let mut now = now("BIA screen,LEO screen", &["BIA", "LEO"]);
    now.room.as_mut().unwrap().watching.push(xove_core::room::Watch {
        code: "BIA".into(),
        sharer_code: "LEO".into(),
        kind: xove_core::room::Kind::Screen,
    });
    room.show(&now);
    let said = find(&room.window, "Bia, live")
        .unwrap()
        .accessible_description()
        .unwrap();
    assert!(
        said.contains("Sharing a screen") && said.contains("Watching Leo"),
        "{said}"
    );
}

#[test]
fn my_two_rows_say_the_same_at_any_moment() {
    let room = There::new();
    let mut now = now("LEO screen,HUGO screen", &["LEO"]);
    let watch = |code: &str, sharer: &str| xove_core::room::Watch {
        code: code.into(),
        sharer_code: sharer.into(),
        kind: xove_core::room::Kind::Screen,
    };
    let watching = &mut now.room.as_mut().unwrap().watching;
    watching.extend([watch("LEO", "HUGO"), watch("HUGO", "LEO")]);
    room.show(&now);
    // Which of the lines is seen, in each row.
    let seen = |name: &str| -> Vec<bool> {
        let row = find(&room.window, name).unwrap();
        let lines = row.query_descendants().match_inherits("Lines").find_all();
        assert_eq!(lines.len(), 1, "{name}");
        let words = lines[0].query_descendants().match_inherits("Words").find_all();
        words.iter().map(|one| one.computed_opacity() > 0.5).collect()
    };
    // Nobody is using the window: nothing turns.
    let first = seen("Hugo, live");
    for _ in 0..20 {
        mock_elapsed_time(Duration::from_millis(1000));
        assert_eq!(seen("Hugo, live"), first);
    }
    Scene::get(&room.window).set_in_use(true);
    let mut both = Vec::new();
    for _ in 0..20 {
        let mine = seen("Hugo, live");
        assert_eq!(mine, seen("Hugo, your menu"));
        both.push(mine);
        mock_elapsed_time(Duration::from_millis(1000));
        settle();
    }
    both.dedup();
    assert!(both.len() > 2, "they take turns: {both:?}");
}

#[test]
fn a_menu_stays_open_when_its_person_starts_to_share() {
    let room = There::new();
    room.show(&now("BIA screen", &["BIA", "RAFA"]));
    click(&room.window, "Rafa", PointerEventButton::Right);
    assert!(room.says("Mute Rafa for me"));
    room.show(&now("BIA screen,RAFA screen", &["BIA", "RAFA"]));
    assert!(room.says("Mute Rafa for me"));
}

#[test]
fn alone_and_sharing_the_room_doesnt_count_nobody() {
    let room = There::new();
    room.show(&now("HUGO screen", &[]));
    assert!(room.says("Hugo, live") && room.says("1 of 20 people"));
    assert!(!room.says("0"), "In this room, 0");
}

#[test]
fn sharing_alone_shows_me_my_own_screen_in_silence() {
    let room = There::new();
    room.show(&now("HUGO screen", &[]));
    assert!(room.says("Your screen") && room.says("Hugo, live") && room.says("Hugo, your menu"));
    assert!(room.heard().is_empty());
    room.show(&now("", &[]));
    assert!(!room.says("Hugo, live") && room.says("No one is sharing"));
}

#[test]
fn leaving_the_queue_is_said_before_the_api_answers() {
    let (room, mut now) = (There::new(), out());
    (now.at, now.wants) = (Some("SOFA".into()), Some("SOFA".into()));
    now.seat = Seat::Waiting { place: 2 };
    room.look(&mut now, "", &["BIA", "LEO"], [2, 2]);
    assert!(room.says("Leave queue") && room.says("Position 2 in queue"));
    // What the core says from the press on.
    (now.wants, now.leaving) = (None, Some("SOFA".into()));
    room.show(&now);
    assert!(!room.says("Leave queue") && room.says("Join queue") && room.says("Sofá is full"));
}

#[test]
fn a_queue_i_leave_doesnt_count_me_any_more() {
    let (room, mut now) = (There::new(), out());
    room.look(&mut now, "", &["BIA", "LEO"], [2, 1]);
    // I go into it, and the news of my place come before anything new about the room.
    (now.at, now.wants) = (Some("SOFA".into()), Some("SOFA".into()));
    now.seat = Seat::Waiting { place: 2 };
    room.show(&now);
    assert_eq!(room.watching().get_waiting(), 2);
    assert!(room.hears(), "its count may be another by now");
    room.look(&mut now, "", &["BIA", "LEO"], [2, 2]);
    assert_eq!(room.watching().get_waiting(), 2, "I'm in the one the API gives");
    // From the press on, until the API tells of the room again.
    (now.wants, now.leaving) = (None, Some("SOFA".into()));
    room.show(&now);
    assert!(room.says("1 person is in the queue"));
    *room.look.lock().unwrap() = Some(r#"{"total":2,"taken":2,"waiting":3,"people":[],"streams":[]}"#.into());
    let asked = room.looks.load(Ordering::SeqCst);
    (now.at, now.leaving, now.seat) = (None, None, Seat::Out);
    room.show(&now);
    assert!(room.says("1 person is in the queue"));
    assert!(room.hears());
    room.show(&now);
    assert!(room.says("3 people are in the queue"));
    assert_eq!(room.looks.load(Ordering::SeqCst), asked + 1);
}

#[test]
fn a_held_seat_answers_the_press_before_the_api_does() {
    let (room, mut now) = (There::new(), out());
    (now.at, now.wants) = (Some("SOFA".into()), Some("SOFA".into()));
    now.seat = Seat::Offered { seconds: 30 };
    room.look(&mut now, "", &["BIA", "LEO"], [2, 1]);
    now.accepting = true;
    room.show(&now);
    let off = |name: &str| {
        let mut all = ElementHandle::find_by_accessible_label(&room.window, name).peekable();
        all.peek().is_some() && all.all(|one| one.accessible_enabled() == Some(false))
    };
    assert!(
        off("Joining") && !off("Decline") && !room.says("Join room"),
        "there's a way out"
    );
    (now.accepting, now.wants, now.leaving) = (false, None, Some("SOFA".into()));
    room.show(&now);
    assert!(!room.says("Decline") && room.says("Join queue"));
}

/// Whose card is open.
fn open(room: &There) -> String {
    crate::Cards::get(&room.window).get_open().into()
}

fn points(room: &There, name: &str) {
    let [x, y, wide, tall] = place(&room.window, name);
    let position = LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    room.window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
}

fn passes(millis: u64) {
    for _ in 0..millis / 10 {
        mock_elapsed_time(Duration::from_millis(10));
        slint::platform::update_timers_and_animations();
    }
}

fn some_people() -> There {
    let room = There::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA", "GIL"]));
    settle();
    room
}

#[test]
fn a_card_comes_after_a_rest_and_the_next_one_sooner_and_leaves_a_moment_after_the_mouse() {
    let room = some_people();
    points(&room, "Rafa");
    passes(350);
    assert_eq!(open(&room), "");
    passes(80);
    assert_eq!(open(&room), "RAFA");
    points(&room, "Gil");
    passes(80);
    assert_eq!(open(&room), "RAFA", "it may only cross them on its way");
    passes(80);
    assert_eq!(open(&room), "GIL");
    // From the row to the card and back it stays.
    points(&room, "Gil's card");
    passes(600);
    assert_eq!(open(&room), "GIL");
    points(&room, "Copy Gil's code GIL");
    passes(600);
    assert_eq!(open(&room), "GIL", "over a button on it too");
    room.window.window().dispatch_event(WindowEvent::PointerExited);
    passes(200);
    assert_eq!(open(&room), "GIL");
    passes(100);
    assert_eq!(open(&room), "");
}

#[test]
fn a_card_points_at_its_row_and_stays_in_the_window() {
    let room = There::new();
    for (wide, tall) in [(1280.0, 720.0), (1920.0, 1080.0), (900.0, 600.0)] {
        room.window.window().set_size(slint::LogicalSize::new(wide, tall));
        room.show(&now("BIA screen", &["BIA", "LEO", "RAFA", "GIL", "NINA"]));
        settle();
        for name in ["Bia, live", "Leo", "Nina"] {
            points(&room, name);
            passes(700);
            let row = place(&room.window, name);
            let card = place(
                &room.window,
                &format!("{}'s card", name.trim_end_matches(", live")),
            );
            assert!(card[0] >= row[0] + row[2], "{name}: beside the list");
            assert!(
                card[1] >= 36.0 && card[1] + card[3] <= tall,
                "{name} at {wide}: {card:?}"
            );
            let middle = row[1] + row[3] / 2.0;
            assert!(
                card[1] < middle && middle < card[1] + card[3],
                "{name}: {row:?} {card:?}"
            );
            room.window.window().dispatch_event(WindowEvent::PointerExited);
            passes(700);
        }
    }
}

#[test]
fn a_click_on_who_is_live_watches_and_their_card_stays_away_until_the_mouse_has_left() {
    let room = some_people();
    points(&room, "Leo, live");
    passes(500);
    assert_eq!(open(&room), "LEO");
    click(&room.window, "Leo, live", PointerEventButton::Left);
    assert!(room.says("Leo's camera") && open(&room).is_empty());
    passes(1000);
    assert_eq!(open(&room), "");
    points(&room, "Gil");
    passes(20);
    points(&room, "Leo, live");
    passes(500);
    assert_eq!(open(&room), "LEO");
    // On the stage already, a click has nothing else to do.
    room.window.window().dispatch_event(WindowEvent::PointerExited);
    passes(600);
    click(&room.window, "Leo, live", PointerEventButton::Left);
    assert_eq!(open(&room), "LEO");
}

#[test]
fn the_menu_closes_the_card_and_none_comes_over_it() {
    let room = some_people();
    let went = Rc::new(RefCell::new(String::new()));
    let to = went.clone();
    crate::ProfilePage::get(&room.window).on_opens(move |code| *to.borrow_mut() = code.into());
    points(&room, "Rafa");
    passes(500);
    click(&room.window, "Rafa", PointerEventButton::Right);
    assert!(room.says("Mute Rafa for me") && open(&room).is_empty());
    assert!(!room.says("Watch"), "Rafa shares nothing");
    passes(1000);
    assert_eq!(open(&room), "");
    press(&room.window, "View profile");
    passes(1000);
    assert!(!room.says("Mute Rafa for me") && open(&room).is_empty());
    assert_eq!(*went.borrow(), "RAFA", "to their page");
    room.window.window().dispatch_event(WindowEvent::PointerExited);
    passes(1000);
    // Of who is live there's one more thing to do.
    click(&room.window, "Leo, live", PointerEventButton::Right);
    press(&room.window, "Watch");
    settle();
    assert!(room.says("Leo's camera") && !room.says("Mute Leo for me"));
}

#[test]
fn the_keyboard_opens_a_card_goes_into_it_and_escape_brings_it_back() {
    let room = some_people();
    let cards = || crate::Cards::get(&room.window);
    room.window.invoke_takes_the_keyboard();
    // Down the list with Tab, until it's on Rafa.
    let on = |code: &str| cards().get_keyed() == code;
    for _ in 0..60 {
        if on("RAFA") {
            break;
        }
        key(&room.window, Key::Tab);
    }
    assert!(on("RAFA"));
    passes(600);
    assert_eq!(open(&room), "RAFA");
    key(&room.window, Key::RightArrow);
    assert!(cards().get_inside() && open(&room) == "RAFA");
    passes(1000);
    assert_eq!(open(&room), "RAFA");
    // The first thing on it is the arrow of the names they had.
    key(&room.window, Key::Return);
    assert!(room.says("Captain"));
    key(&room.window, Key::Escape);
    assert_eq!(open(&room), "RAFA", "the list first");
    key(&room.window, Key::Escape);
    assert!(open(&room).is_empty() && !cards().get_inside() && on("RAFA"));
    passes(1000);
    assert_eq!(open(&room), "", "it stays away");
    key(&room.window, Key::Tab);
    assert!(on("GIL"));
    passes(600);
    assert_eq!(open(&room), "GIL");
    key(&room.window, Key::RightArrow);
    // Past its last piece, the keyboard is in the list again.
    for _ in 0..6 {
        if !cards().get_inside() {
            break;
        }
        key(&room.window, Key::Tab);
    }
    assert!(!cards().get_inside());
}

#[test]
fn the_owner_opens_the_roles_and_the_card_stays_meanwhile() {
    let room = some_people();
    let given = std::rc::Rc::new(RefCell::new(Vec::new()));
    let heard = given.clone();
    crate::Cards::get(&room.window).on_give(move |moderator| heard.borrow_mut().push(moderator));
    points(&room, "Rafa");
    passes(500);
    click(&room.window, "Add role to Rafa", PointerEventButton::Left);
    assert!(room.says("Moderator"));
    room.window.window().dispatch_event(WindowEvent::PointerExited);
    passes(1000);
    assert_eq!(open(&room), "RAFA");
    // A press elsewhere closes the list, and the card goes once the mouse isn't on it.
    let position = LogicalPosition::new(1100.0, 300.0);
    let window = room.window.window();
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    passes(20);
    assert_eq!(open(&room), "RAFA");
    passes(1000);
    assert_eq!(open(&room), "");
    points(&room, "Rafa");
    passes(500);
    click(&room.window, "Add role to Rafa", PointerEventButton::Left);
    click(&room.window, "Moderator", PointerEventButton::Left);
    assert_eq!(*given.borrow(), [true]);
    assert_eq!(open(&room), "RAFA");
}

#[test]
fn nothing_opens_while_a_stream_is_being_moved_and_who_leaves_takes_their_card() {
    let room = some_people();
    room.watching().set_brought("LEO camera".into());
    points(&room, "Rafa");
    passes(1000);
    assert_eq!(open(&room), "");
    room.watching().set_brought("".into());
    passes(600);
    assert_eq!(open(&room), "RAFA");
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "GIL"]));
    passes(600);
    assert_eq!(open(&room), "");
    assert_eq!(
        crate::Cards::get(&room.window).get_near(),
        "",
        "Rafa's row is gone"
    );
}

#[test]
fn folded_a_face_says_whose_it_is() {
    let room = There::new();
    room.show(&now("", &["BIA", "LEO"]));
    assert_eq!(room.hint("Hugo, your menu"), "", "its name is beside it");
    room.watching().invoke_set_folded(true);
    settle();
    assert_eq!(room.hint("Hugo, your menu"), "Hugo");
    // Inside, their card says it. From outside no card comes.
    let mut outside = out();
    room.look(&mut outside, "", &["BIA"], [1, 0]);
    room.watching().invoke_set_folded(true);
    settle();
    assert_eq!(room.hint("Bia"), "Bia");
}
