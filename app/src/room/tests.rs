use super::*;
use crate::{
    made_up,
    rooms::tests::{press, room, window},
    streams::Feeds,
};
use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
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
