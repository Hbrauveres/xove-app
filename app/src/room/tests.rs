use super::*;
use crate::{
    made_up,
    rooms::tests::{press, room, window},
    streams::Feeds,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, mock_elapsed_time};
use slint::platform::{PointerEventButton, WindowEvent};
use std::sync::{Arc, Mutex};
use xove_core::live;

/// A room with these people and streams, such as "BIA screen,LEO camera". Hugo, me, is in it.
pub fn now(streams: &str, others: &[&str]) -> Now {
    let person = |code: &str, minute: usize| serde_json::json!({ "code": code, "name": name(code), "picture": null, "since": format!("2026-12-29T09:{minute:02}:00Z") });
    let people: Vec<_> = ["HUGO"]
        .iter()
        .chain(others)
        .enumerate()
        .map(|(at, code)| person(code, at))
        .collect();
    let streams: Vec<_> = streams
        .split(',')
        .filter(|one| !one.is_empty())
        .enumerate()
        .map(|(at, one)| {
            let (code, kind) = one.trim().split_once(' ').unwrap();
            serde_json::json!({
                "kind": kind, "code": code, "name": name(code), "picture": null,
                "since": format!("2026-12-29T01:{at:02}:00Z"), "settings": { "quality": "1080p", "mode": "smooth" },
            })
        })
        .collect();
    Now {
        link: Link::Live,
        me: serde_json::from_value(
            serde_json::json!({ "code": "HUGO", "name": "Hugo", "picture": null, "status": "MEMBER" }),
        )
        .unwrap(),
        loaded: true,
        rooms: vec![room("SOFA")],
        wants: Some("SOFA".into()),
        at: Some("SOFA".into()),
        seat: Seat::In,
        room: serde_json::from_value(serde_json::json!({
            "free": 3, "streams": streams, "watching": [], "here": people,
            "seats": { "total": 20, "taken": people.len(), "waiting": 0 },
        }))
        .unwrap(),
        ..Now::default()
    }
}

fn name(code: &str) -> String {
    let (first, rest) = code.split_at(1);
    first.to_owned() + &rest.to_lowercase()
}

/// A window on the page of the room, and what it asks for.
struct Watched {
    window: AppWindow,
    inside: Inside,
    wanted: watch::Receiver<Wanted>,
    /// What the API was told.
    told: Arc<Mutex<Vec<made_up::Asked>>>,
    _work: tokio::runtime::Runtime,
}

impl Watched {
    fn new() -> Self {
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
        window.set_open_room(crate::RailRoom {
            code: "SOFA".into(),
            name: "Sofá".into(),
            letters: "So".into(),
            ..Default::default()
        });
        window.set_open("SOFA".into());
        window.set_may_invite(true);
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, told) = made_up::api(|_| made_up::Answer::no(404));
        let (core, _following) = live::start(api.clone());
        let (wants, wanted) = watch::channel(Wanted::default());
        let screen = Screen::new(&Feeds::default());
        let inside = connect(&window, work.handle(), &api, &core, &screen, wants);
        Self {
            window,
            inside,
            wanted,
            told,
            _work: work,
        }
    }

    fn show(&self, now: &Now) {
        self.inside.show(&self.window, now, &Pictures::default());
        settle();
    }

    fn says(&self, words: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, words)
            .next()
            .is_some()
    }

    /// What's downloaded: whose, and whether it's big.
    fn seen(&self) -> Vec<(String, bool)> {
        let wanted = self.wanted.borrow();
        wanted
            .seen
            .iter()
            .map(|seen| (id(&seen.which).into(), seen.big))
            .collect()
    }

    fn heard(&self) -> Vec<(String, f32)> {
        let wanted = self.wanted.borrow();
        let all = wanted.heard.iter();
        let mut all: Vec<_> = all
            .map(|(sound, loud)| (format!("{} {:?}", sound.code, sound.part), *loud))
            .collect();
        all.sort_by(|one, other| one.0.cmp(&other.0));
        all
    }
}

/// The mouse goes from the middle of one thing to a place, with its button down.
fn drag(window: &AppWindow, from: &str, to: [f32; 2]) {
    drag_and(window, from, to, || {});
}

/// `there` looks before the button goes up.
fn drag_and(window: &AppWindow, from: &str, to: [f32; 2], there: impl FnOnce()) {
    let piece = ElementHandle::find_by_accessible_label(window, from)
        .next()
        .expect(from);
    let (at, size) = (piece.absolute_position(), piece.size());
    let start = [at.x + size.width / 2.0, at.y + size.height / 2.0];
    let button = PointerEventButton::Left;
    let place = |part: f32| {
        let [x, y] = [0, 1].map(|side| start[side] + (to[side] - start[side]) * part);
        slint::LogicalPosition::new(x, y)
    };
    let window = window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position: place(0.0) });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: place(0.0),
        button,
    });
    for step in 1..=5 {
        window.dispatch_event(WindowEvent::PointerMoved {
            position: place(step as f32 / 5.0),
        });
    }
    settle();
    there();
    window.dispatch_event(WindowEvent::PointerReleased {
        position: place(1.0),
        button,
    });
    settle();
}

fn settle() {
    for _ in 0..15 {
        mock_elapsed_time(Duration::from_millis(50));
        slint::platform::update_timers_and_animations();
    }
}

#[test]
fn the_first_to_share_is_on_the_stage_and_only_what_shows_is_downloaded() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]));
    for words in [
        "Bia's screen",
        "Bia's screen, on the stage",
        "Watch Leo's camera",
        "Bia, live",
        "Rafa",
    ] {
        assert!(room.says(words), "{words}");
    }
    let all = [("BIA screen", true), ("BIA screen", false), ("LEO camera", false)];
    assert_eq!(room.seen(), all.map(|(which, big)| (which.to_owned(), big)));
    // Hers is heard, and his isn't even downloaded.
    assert_eq!(
        room.heard(),
        [("BIA Screen".to_owned(), 1.0), ("BIA Voice".to_owned(), 1.0)]
    );
    // Home shows none of it, and the sound goes on.
    room.window.set_open("".into());
    settle();
    assert!(room.seen().is_empty());
    assert_eq!(room.heard().len(), 2);
}

#[test]
fn a_small_one_goes_to_the_stage_with_one_press_and_its_sound_with_it() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    press(&room.window, "Watch Leo's camera");
    settle();
    assert!(room.says("Leo's camera") && room.says("Watch Bia's screen"));
    assert_eq!(
        room.heard(),
        [("LEO Screen".to_owned(), 1.0), ("LEO Voice".to_owned(), 1.0)]
    );
    // Turned on, a small one is heard beside the stage's.
    let watching = Watching::get(&room.window);
    watching.invoke_set_volume("BIA screen".into(), 0.5);
    settle();
    assert!(room.heard().contains(&("BIA Screen".to_owned(), 0.5)));
}

#[test]
fn every_stream_is_side_by_side_and_one_that_ends_leaves() {
    let room = Watched::new();
    let streams = "BIA screen,LEO camera,RAFA screen";
    room.show(&now(streams, &["BIA", "LEO", "RAFA"]));
    press(&room.window, "Multi-view: every stream");
    settle();
    let big = |room: &Watched| {
        room.seen()
            .into_iter()
            .filter(|(_, big)| *big)
            .map(|(which, _)| which)
            .collect::<Vec<_>>()
    };
    assert_eq!(big(&room), ["BIA screen", "LEO camera", "RAFA screen"]);
    let rows = |room: &Watched| room.inside.0.models.big.row_count();
    assert_eq!(rows(&room), 3);
    // Only the first is heard.
    assert!(room.heard().iter().all(|(sound, _)| sound.starts_with("BIA")));
    press(&room.window, "Take Leo's camera out of multi-view");
    settle();
    assert_eq!(big(&room), ["BIA screen", "RAFA screen"]);
    assert_eq!(rows(&room), 2, "it's gone once it faded");
    assert!(room.says("Add Leo's camera"), "and can come back");
    room.show(&now("RAFA screen", &["RAFA"]));
    assert_eq!(big(&room), ["RAFA screen"]);
    room.show(&now("", &["RAFA"]));
    assert!(room.says("No one is sharing"));
    assert!(room.seen().is_empty() && room.heard().is_empty() && rows(&room) == 0);
}

#[test]
fn i_am_live_as_anyone_else_and_my_screen_is_among_the_others() {
    let room = Watched::new();
    let mut now = now("BIA screen,HUGO screen", &["BIA", "LEO", "RAFA"]);
    for code in ["LEO", "RAFA"] {
        now.room.as_mut().unwrap().watching.push(xove_core::room::Watch {
            code: code.into(),
            sharer_code: "HUGO".into(),
            kind: Kind::Screen,
        });
    }
    room.show(&now);
    assert!(room.says("Bia, live") && room.says("Hugo, live") && room.says("Watch your screen"));
    let watching = Watching::get(&room.window);
    let count = |rows: ModelRc<RoomPerson>| rows.row_count();
    assert_eq!((count(watching.get_live()), count(watching.get_others())), (2, 2));
    assert!(watching.get_me_live());
    // My picture is one of what the window draws, and none of its sound is heard.
    assert!(room.seen().contains(&("HUGO screen".to_owned(), false)));
    press(&room.window, "Hugo, live");
    settle();
    assert!(room.says("Your screen") && room.says("Your screen, on the stage"));
    assert!(room.says("Change window") && room.says("Stop sharing") && room.says("Watch Bia's screen"));
    assert_eq!(watching.get_big().row_data(0).unwrap().watching, 2);
    assert!(room.seen().contains(&("HUGO screen".to_owned(), true)) && room.heard().is_empty());
    press(&room.window, "Multi-view: every stream");
    settle();
    assert!(room.says("Take your screen out of multi-view"));
    // Folded I still have the mark, and it goes when I stop.
    press(&room.window, "Hide the names");
    settle();
    assert!(room.says("Hugo, live"));
    room.show(&self::now("BIA screen", &["BIA", "LEO", "RAFA"]));
    assert!(!room.says("Hugo, live") && !watching.get_me_live());
}

#[test]
fn the_other_thing_they_share_is_in_the_corner() {
    let room = Watched::new();
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    assert!(room.says("Their camera, in the corner"));
    // Its buttons come with the mouse.
    let near = |x| {
        let position = slint::LogicalPosition::new(x, 300.0);
        room.window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        settle();
    };
    near(700.0);
    press(&room.window, "Swap with the stage");
    settle();
    assert!(room.says("Their screen, in the corner") && room.says("Bia's camera"));
    near(705.0);
    press(&room.window, "Hide it");
    settle();
    assert!(!room.says("Their screen, in the corner"));
}

#[test]
fn the_people_fold_to_their_faces_and_stay_there() {
    let room = Watched::new();
    room.show(&now("BIA screen", &["BIA", "RAFA"]));
    assert!(room.says("Bia, live") && room.says("Rafa") && room.says("Invite people"));
    press(&room.window, "Hide the names");
    settle();
    assert!(room.says("Bia, live") && room.says("Rafa") && room.says("Show the names"));
    press(&room.window, "Show the names");
    settle();
    assert!(room.says("Hide the names"));
}

#[test]
fn a_full_room_shows_my_place_and_then_the_seat() {
    let room = Watched::new();
    let mut now = now("", &[]);
    (now.room, now.seat) = (None, Seat::Waiting { place: 2 });
    room.show(&now);
    assert!(room.says("Sofá is full") && room.says("Position 2 in queue") && room.says("Leave queue"));
    now.seat = Seat::Offered { seconds: 60 };
    room.show(&now);
    assert!(room.says("A seat is available") && room.says("Decline") && room.says("Enter room"));
    assert!((55..=60).contains(&Watching::get(&room.window).get_held()));
    // In another room, this one's page only offers to go in.
    (now.seat, now.at, now.wants) = (Seat::In, Some("OTHER".into()), Some("OTHER".into()));
    room.show(&now);
    assert!(room.says("Enter room") && !room.says("Decline"));
}

#[test]
fn how_loud_someone_is_and_the_quality_are_only_mine() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]));
    let watching = Watching::get(&room.window);
    assert!(
        watching.invoke_person_sound("RAFA".into(), 0),
        "I didn't silence them"
    );
    assert!(
        !watching.invoke_person_sound("LEO".into(), 0),
        "a small one is silent"
    );
    watching.invoke_set_person_volume("BIA".into(), 0.25);
    settle();
    assert_eq!(
        room.heard(),
        [("BIA Screen".to_owned(), 0.25), ("BIA Voice".to_owned(), 0.25)]
    );
    watching.invoke_set_person_sound("BIA".into(), false);
    settle();
    assert!(
        room.heard().iter().all(|(_, loud)| *loud == 0.0),
        "ready to be heard again"
    );
    assert!(room.says("Turn Bia's sound on"));
    watching.invoke_set_quality("720".into());
    settle();
    assert_eq!(room.wanted.borrow().seen[0].quality, Quality::P720);
}

#[test]
fn a_small_one_dragged_to_the_stage_is_beside_whats_there() {
    let room = Watched::new();
    let watching = Watching::get(&room.window);
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    drag(&room.window, "Watch Leo's camera", [700.0, 640.0]);
    assert!(!watching.get_many(), "let go outside, nothing happens");
    drag(&room.window, "Watch Leo's camera", [700.0, 300.0]);
    assert!(watching.get_many());
    assert_eq!(watching.get_count(), 2);
    watching.invoke_show_all(false);
    settle();
    let leo = ElementHandle::find_by_accessible_label(&room.window, "Watch Leo's camera")
        .next()
        .unwrap();
    let at = leo.absolute_position();
    drag(
        &room.window,
        "Watch Leo's camera",
        [at.x + 30.0, at.y + 30.0].map(f32::round),
    );
    assert!(!watching.get_many());
}

#[test]
fn the_api_hears_what_i_watch_and_again_after_a_cut() {
    let room = Watched::new();
    let mut now = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    let hears = |times: usize, last: &str| {
        for _ in 0..200 {
            let told = room.told.lock().unwrap();
            if told.len() == times && told[times - 1].body.contains(last) {
                return;
            }
            drop(told);
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never: {times}, {last}");
    };
    room.show(&now);
    room.show(&now);
    hears(1, "BIA");
    press(&room.window, "Watch Leo's camera");
    settle();
    hears(2, "LEO");
    now.link = Link::Cut;
    room.show(&now);
    now.link = Link::Live;
    room.show(&now);
    hears(3, "LEO");
}

/// Where something is, and how big.
pub(super) fn place(window: &AppWindow, what: &str) -> [f32; 4] {
    let piece = ElementHandle::find_by_accessible_label(window, what)
        .next()
        .expect(what);
    let (at, size) = (piece.absolute_position(), piece.size());
    [at.x, at.y, size.width, size.height]
}

#[test]
fn a_big_one_dragged_to_the_row_leaves_the_others_and_anywhere_else_it_stays() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera,RAFA screen", &["BIA", "LEO", "RAFA"]));
    press(&room.window, "Multi-view: every stream");
    settle();
    let big = |room: &Watched| {
        let seen = room.seen().into_iter().filter(|(_, big)| *big);
        seen.map(|(which, _)| which).collect::<Vec<_>>()
    };
    let [x, y, ..] = place(&room.window, "Leo's camera");
    drag(&room.window, "Leo's camera", [x + 20.0, y + 20.0]);
    assert_eq!(big(&room).len(), 3, "let go on the stage, it stays");
    assert!(
        !room.says("Take Leo back to the row"),
        "nothing is left of the drag"
    );
    let mut opened = [0.0; 4];
    drag_and(&room.window, "Leo's camera", [700.0, 660.0], || {
        assert!(room.says("Take Leo back to the row"), "said before it's let go");
        assert_eq!(big(&room).len(), 3);
        settle();
        opened = place(&room.window, "Drop here");
    });
    assert!(!room.says("Drop here"));
    let landed = place(&room.window, "Add Leo's camera");
    assert!(
        opened
            .iter()
            .zip(landed)
            .all(|(one, other)| (one - other).abs() < 1.0),
        "{opened:?} opened, and it's at {landed:?}"
    );
    assert_eq!(big(&room), ["BIA screen", "RAFA screen"]);
    assert!(room.says("Add Leo's camera"), "it's in the row again");
    assert!(!room.says("Take Leo back to the row"));
}

#[test]
fn the_corner_goes_where_its_taken_and_stays_there_in_another_stream() {
    let room = Watched::new();
    let camera = "Their camera, in the corner";
    let streams = "BIA screen,BIA camera,LEO screen,LEO camera";
    room.show(&now(streams, &["BIA", "LEO"]));
    let [stage_x, stage_y, wide, tall] = place(&room.window, "Bia's screen");
    let middle = [stage_x + wide / 2.0, stage_y + tall / 2.0];
    // Whether it's on the right, and whether it's low.
    let corner = |room: &Watched| {
        let [x, y, wide, tall] = place(&room.window, camera);
        [x + wide / 2.0 > middle[0], y + tall / 2.0 > middle[1]]
    };
    assert_eq!(corner(&room), [true, false]);
    // It's under the mouse all the way, though it moves with it.
    let [x, y, w, h] = place(&room.window, camera);
    let from = [x + w / 2.0, y + h / 2.0];
    let to = [from[0] - 200.0, from[1] + 90.0];
    let at = |[x, y]: [f32; 2]| slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position: at(from) });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button,
    });
    for part in [0.2, 0.5, 0.8, 1.0] {
        let now = [0, 1].map(|side| from[side] + (to[side] - from[side]) * part);
        window.dispatch_event(WindowEvent::PointerMoved { position: at(now) });
        let [x, y, w, h] = place(&room.window, camera);
        let away = [x + w / 2.0 - now[0], y + h / 2.0 - now[1]];
        assert!(
            away.iter().all(|side| side.abs() < 1.0),
            "{away:?} from the mouse"
        );
    }
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button,
    });
    settle();
    assert_eq!(
        corner(&room),
        [true, false],
        "nearer to where it was, it goes back"
    );
    drag(&room.window, camera, [stage_x + 60.0, stage_y + tall - 60.0]);
    assert_eq!(corner(&room), [false, true]);
    assert!(room.says("Bia's screen"), "that wasn't a press");
    press(&room.window, "Watch Leo's screen");
    settle();
    assert_eq!(corner(&room), [false, true]);
}

#[test]
fn the_mouses_other_button_opens_the_menu_of_that_person_and_only_theirs_changes() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO screen", &["BIA", "LEO", "RAFA"]));
    let watching = Watching::get(&room.window);
    let sound = |code: &str| {
        let person = (code.into(), 0);
        (
            watching.invoke_person_sound(person.0, person.1),
            watching.invoke_person_volume(code.into(), 0),
        )
    };
    // Someone I never touched has the last volume I chose, so these two were touched.
    watching.invoke_set_person_volume("LEO".into(), 0.5);
    watching.invoke_set_person_volume("RAFA".into(), 0.75);
    watching.invoke_set_person_volume("BIA".into(), 1.0);
    settle();
    let (leo, rafa) = (sound("LEO"), sound("RAFA"));
    assert_eq!((leo.1, rafa.1), (0.5, 0.75));
    let [x, y, wide, tall] = place(&room.window, "Bia, live");
    let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    let button = PointerEventButton::Right;
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
    assert!(room.says("Mute Bia for me") && !room.says("Mute Leo for me") && !room.says("Mute Rafa for me"));
    let volume = "Bia's volume";
    let menu = place(&room.window, "Mute Bia for me");
    let slider = ElementHandle::find_by_accessible_label(&room.window, volume)
        .find(|one| {
            (one.absolute_position().y - menu[1]).abs() < 120.0
                && one.absolute_position().x < menu[0] + menu[2]
        })
        .expect(volume);
    slider.invoke_accessible_decrement_action();
    settle();
    assert_eq!(sound("BIA"), (true, 0.95));
    let hers = |room: &Watched| {
        let heard = room
            .heard()
            .into_iter()
            .filter(|(sound, _)| sound.starts_with("BIA"));
        heard.map(|(_, loud)| loud).collect::<Vec<_>>()
    };
    assert_eq!(hers(&room), [0.95, 0.95]);
    press(&room.window, "Mute Bia for me");
    settle();
    assert!(!sound("BIA").0);
    assert_eq!(hers(&room), [0.0, 0.0]);
    assert_eq!((sound("LEO"), sound("RAFA")), (leo, rafa), "nobody else changed");
    assert!(room.says("Bia's screen"), "that wasn't a press on them");
}

#[test]
fn full_screen_is_the_stage_alone_and_escape_or_the_last_stream_ends_it() {
    let room = Watched::new();
    let streams = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    room.show(&streams);
    let before = place(&room.window, "Bia's screen");
    let fill = |room: &Watched| {
        Watching::get(&room.window).set_filled(false);
        press(&room.window, "Full screen");
        settle();
        assert!(room.window.get_filled(), "the window is asked to");
    };
    fill(&room);
    assert_eq!(place(&room.window, "Bia's screen"), [0.0, 0.0, 1280.0, 720.0]);
    assert!(
        !room.says("Watch Leo's camera") && !room.says("Hide the names"),
        "nothing else is there"
    );
    press(&room.window, "Exit full screen");
    settle();
    assert!(!room.window.get_filled());
    assert_eq!(place(&room.window, "Bia's screen"), before);
    fill(&room);
    let text: SharedString = slint::platform::Key::Escape.into();
    room.window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    room.window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    settle();
    assert!(!room.window.get_filled() && room.says("Hide the names"));
    assert_eq!(place(&room.window, "Bia's screen"), before);
    // Two quick clicks on the picture do it too, on the stage and on a tile.
    let twice = |what: &str| {
        let [x, y, wide, tall] = place(&room.window, what);
        let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
        let button = PointerEventButton::Left;
        let window = room.window.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        for _ in 0..2 {
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        }
        settle();
        room.window.get_filled()
    };
    assert!(twice("Bia's screen"), "on");
    assert!(!twice("Bia's screen"), "and off");
    press(&room.window, "Multi-view: every stream");
    settle();
    assert!(twice("Leo's camera"), "a tile, on");
    assert!(!twice("Leo's camera"), "a tile, off");
    press(&room.window, "One stream");
    settle();
    fill(&room);
    room.show(&now("", &["BIA", "LEO"]));
    assert!(!room.window.get_filled() && room.says("No one is sharing"));
}

#[test]
fn the_switch_keeps_its_place_and_is_level_with_the_small_ones() {
    let room = Watched::new();
    let one = "One stream";
    room.show(&now("BIA screen", &["BIA", "LEO"]));
    let alone = place(&room.window, one);
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    let middle = |[_, y, _, tall]: [f32; 4]| y + tall / 2.0;
    let small = place(&room.window, "Watch Leo's camera");
    assert!((middle(alone) - middle(small)).abs() < 1.0);
    let watching = Watching::get(&room.window);
    for folded in [true, false] {
        watching.invoke_set_folded(folded);
        settle();
        assert_eq!(place(&room.window, one), alone, "folded: {folded}");
    }
    watching.invoke_show_all(true);
    settle();
    assert_eq!(place(&room.window, one), alone, "with many");
}

#[test]
fn the_small_one_in_the_corner_is_pulled_bigger_and_smaller_and_keeps_its_shape() {
    let room = Watched::new();
    let camera = "Their camera, in the corner";
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    let watching = Watching::get(&room.window);
    let [stage_x, stage_y, stage, tall] = place(&room.window, "Bia's screen");
    // Where it's fixed, and the corner that's free.
    for (right, low) in [(true, false), (true, true), (false, true), (false, false)] {
        watching.set_corner_size(0.24);
        watching.invoke_set_corner(right, low);
        settle();
        let before = place(&room.window, camera);
        let [x, y, w, h] = place(&room.window, "Its size");
        let to = |far: f32| {
            let across = if right { -far } else { far };
            let down = if low { -far } else { far } * 9.0 / 16.0;
            [x + w / 2.0 + across, y + h / 2.0 + down]
        };
        drag(&room.window, "Its size", to(80.0));
        let after = place(&room.window, camera);
        assert!((after[2] - before[2] - 80.0).abs() < 1.0, "{before:?} {after:?}");
        assert!((after[2] / after[3] - 16.0 / 9.0).abs() < 0.01);
        let fixed = |[x, y, w, h]: [f32; 4]| [if right { x + w } else { x }, if low { y + h } else { y }];
        let moved = [0, 1].map(|side| (fixed(before)[side] - fixed(after)[side]).abs());
        assert!(moved.iter().all(|by| *by < 1.0), "it stays in its corner");
        assert!(room.says("Bia's screen"), "that wasn't a press");
    }
    drag(&room.window, "Its size", [stage_x + stage, stage_y + tall]);
    assert!(
        (place(&room.window, camera)[2] / stage - 0.45).abs() < 0.01,
        "the most"
    );
    drag(&room.window, "Its size", [stage_x, stage_y]);
    assert!(
        (place(&room.window, camera)[2] / stage - 0.14).abs() < 0.01,
        "the least"
    );
}

#[test]
fn the_glow_is_made_stronger_and_weaker_in_the_stages_settings() {
    let room = Watched::new();
    room.show(&now("BIA screen", &["BIA"]));
    let watching = Watching::get(&room.window);
    press(&room.window, "Stream settings");
    settle();
    let strength = "Stage glow's strength";
    let of = |window: &AppWindow| {
        ElementHandle::find_by_accessible_label(window, strength)
            .find(|piece| piece.accessible_role() == Some(AccessibleRole::Slider))
            .expect(strength)
    };
    of(&room.window).invoke_accessible_increment_action();
    assert!((watching.get_glow_level() - 0.55).abs() < 0.001);
    // Dragged to its end in one go: the menu stays open under it.
    let [x, y, wide, tall] = place(&room.window, strength);
    drag(&room.window, strength, [x + wide + 40.0, y + tall / 2.0]);
    assert_eq!(watching.get_glow_level(), 1.0);
    assert_eq!(of(&room.window).accessible_value().unwrap(), "100%");
    watching.invoke_set_glow(false);
    settle();
    assert_eq!(of(&room.window).accessible_enabled(), Some(false));
}
