use super::*;
use crate::{
    made_up,
    rooms::tests::{press, room, window},
    streams::Feeds,
};
use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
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
        let (api, _) = made_up::api(|_| made_up::Answer::no(404));
        let (core, _following) = live::start(api.clone());
        let (wants, wanted) = watch::channel(Wanted::default());
        let screen = Screen::new(&Feeds::default());
        let inside = connect(&window, work.handle(), &api, &core, &screen, wants);
        Self {
            window,
            inside,
            wanted,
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
fn the_other_thing_they_share_is_in_the_corner() {
    let room = Watched::new();
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    assert!(room.says("Their camera, in the corner"));
    // Its buttons come with the mouse.
    let near = |x| {
        let position = slint::LogicalPosition::new(x, 300.0);
        room.window
            .window()
            .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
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
