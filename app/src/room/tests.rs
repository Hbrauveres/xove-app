use super::*;
use crate::{
    made_up,
    rooms::tests::{press, room, window},
    streams::{
        Feeds,
        feed::tests::{grey, unknown},
    },
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery, mock_elapsed_time};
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

/// Where a control is, in the window: the one in this piece of it, where two have it.
pub(crate) fn among(window: &AppWindow, piece: &str, name: &str) -> [f32; 4] {
    let found = held(window, piece, name).unwrap_or_else(|| panic!("{name} in {piece}"));
    let (at, size) = (found.absolute_position(), found.size());
    [at.x, at.y, size.width, size.height]
}

pub(crate) fn held(window: &AppWindow, piece: &str, name: &str) -> Option<ElementHandle> {
    let there = ElementQuery::from_root(window).match_inherits(piece).find_all();
    there.iter().find_map(|piece| {
        let inside = piece.query_descendants();
        inside.match_accessible_label(name).find_first()
    })
}

fn name(code: &str) -> String {
    let (first, rest) = code.split_at(1);
    first.to_owned() + &rest.to_lowercase()
}

/// A window on the page of the room, and what it asks for.
pub(crate) struct Watched {
    pub(crate) window: AppWindow,
    pub(crate) inside: Inside,
    pub(crate) feeds: Feeds,
    wanted: watch::Receiver<Wanted>,
    /// What the API was told.
    told: Arc<Mutex<Vec<made_up::Asked>>>,
    /// What it tells of a room from outside.
    look: Arc<Mutex<made_up::Answer>>,
    answers: RefCell<mpsc::UnboundedReceiver<Answer>>,
    pub(crate) api: Api,
    pub(crate) core: Core,
    pub(crate) work: tokio::runtime::Runtime,
}

impl Watched {
    pub(crate) fn new() -> Self {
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
        let look = Arc::new(Mutex::new(made_up::Answer::no(404)));
        let theirs = look.clone();
        let (api, told) = made_up::api(move |what| {
            let look = theirs.lock().unwrap();
            if what.ends_with("/outside") {
                made_up::Answer {
                    status: look.status,
                    body: look.body.clone(),
                }
            } else {
                made_up::Answer::no(404)
            }
        });
        let (core, _following) = live::start(api.clone());
        let (wants, wanted) = watch::channel(Wanted::default());
        let feeds = Feeds::default();
        let screen = Screen::new(&feeds);
        let inside = connect(&window, work.handle(), &api, &core, &screen, wants);
        let answers = RefCell::new(inside.answers().unwrap());
        Self {
            window,
            inside,
            feeds,
            wanted,
            told,
            look,
            answers,
            api,
            core,
            work,
        }
    }

    pub(crate) fn show(&self, now: &Now) {
        self.inside.show(&self.window, now, &Pictures::default());
        settle();
    }

    /// The same, and no time passes.
    pub(crate) fn show_now(&self, now: &Now) {
        self.inside.show(&self.window, now, &Pictures::default());
        slint::platform::update_timers_and_animations();
    }

    /// From outside: these share and those are there, of so many seats, with so many waiting. It's asked, and told.
    pub(crate) fn look(&self, now: &mut Now, streams: &str, people: &[&str], seats: [usize; 2]) {
        let there = self::now(streams, people).room.unwrap();
        let person = |code: &str, name: &str| serde_json::json!({ "code": code, "name": name, "picture": null, "since": "2026-12-29T01:00:00Z" });
        let people: Vec<_> = there
            .here
            .iter()
            .skip(1)
            .map(|one| person(&one.code, &one.name))
            .collect();
        let streams: Vec<_> = there
            .streams
            .iter()
            .map(|one| {
                serde_json::json!({
                    "kind": one.kind.word(), "code": one.code, "name": one.name, "picture": null,
                    "since": one.since.to_string(), "cover": null,
                })
            })
            .collect();
        let look = serde_json::json!({
            "total": seats[0], "taken": people.len(), "waiting": seats[1], "people": people, "streams": streams,
        });
        *self.look.lock().unwrap() = made_up::Answer::ok(look.to_string());
        self.tells(now);
    }

    fn tells(&self, now: &mut Now) {
        now.rooms[0].version += 1;
        self.show(now);
        let answer = self.next_look();
        self.inside.answered(answer);
        self.show(now);
    }

    /// The next answer about a room from outside. Who belongs to it may come before.
    fn next_look(&self) -> Answer {
        loop {
            let answer = self.answers.borrow_mut().blocking_recv().unwrap();
            if matches!(answer, Answer::Look(..)) {
                return answer;
            }
            self.inside.answered(answer);
        }
    }

    pub(crate) fn says(&self, words: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, words)
            .next()
            .is_some()
    }

    /// What's downloaded: whose, and whether it's big.
    pub(crate) fn seen(&self) -> Vec<(String, bool)> {
        let wanted = self.wanted.borrow();
        wanted
            .seen
            .iter()
            .map(|seen| (id(&seen.which).into(), seen.big))
            .collect()
    }

    /// How big each one that shows is asked for.
    pub(crate) fn sizes(&self) -> Vec<(String, bool, [u32; 2])> {
        let wanted = self.wanted.borrow();
        let all = wanted.seen.iter();
        all.map(|seen| (id(&seen.which).into(), seen.big, seen.shown))
            .collect()
    }

    /// Pictures of this size came of this stream.
    pub(crate) fn has_shape(&self, stream: &str, size: [u32; 2]) {
        self.inside.saw(&which(stream).unwrap(), size);
        settle();
    }

    pub(crate) fn heard(&self) -> Vec<(String, f32)> {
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

pub(crate) fn settle() {
    for _ in 0..15 {
        mock_elapsed_time(Duration::from_millis(50));
        slint::platform::update_timers_and_animations();
    }
}

#[test]
fn the_first_to_share_is_on_the_stage_and_only_what_shows_is_downloaded() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]));
    for words in ["Bia's screen", "Watch Leo's camera", "Bia, live", "Rafa"] {
        assert!(room.says(words), "{words}");
    }
    assert!(!room.says("Watch Bia's screen"), "she's on the stage already");
    let all = [("BIA screen", true), ("LEO camera", false)];
    assert_eq!(room.seen(), all.map(|(which, big)| (which.to_owned(), big)));
    // Hers is heard, and his isn't even downloaded.
    assert_eq!(
        room.heard(),
        [("BIA Screen".to_owned(), 1.0), ("BIA Voice".to_owned(), 1.0)]
    );
    // Home shows only what I was watching, small, and the sound goes on.
    room.window.set_open("".into());
    settle();
    assert_eq!(room.seen(), [("BIA screen".to_owned(), false)]);
    assert_eq!(room.heard().len(), 2);
}

#[test]
fn one_thats_slow_to_come_says_so_over_its_squares_after_a_moment() {
    let room = Watched::new();
    let bia = Spot {
        which: Which::new("BIA", Kind::Screen),
        at: At::Stage,
    };
    let image = || slint::Image::from_rgba8(slint::SharedPixelBuffer::new(16, 9));
    let now = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    room.inside.show(&room.window, &now, &Pictures::default());
    let squares = New {
        squares: Some(image()),
        ..New::default()
    };
    room.inside.picture(&bia, squares);
    let pass = |millis| {
        for _ in 0..millis / 50 {
            mock_elapsed_time(Duration::from_millis(50));
            slint::platform::update_timers_and_animations();
        }
    };
    let says = "Loading Bia's screen";
    pass(700);
    assert!(!room.says(says), "the squares are enough");
    pass(700);
    assert!(room.says(says));
    let picture = New {
        picture: Some(image()),
        size: [1920, 1080],
        ..New::default()
    };
    room.inside.picture(&bia, picture);
    pass(300);
    assert!(!room.says(says));
}

#[test]
fn one_that_was_pressed_before_any_of_it_came_is_loading_too() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO screen", &["BIA", "LEO"]));
    Squares::get(&room.window).set_plain(false);
    let bia = Spot {
        which: Which::new("BIA", Kind::Screen),
        at: At::Stage,
    };
    let picture = New {
        picture: Some(slint::Image::from_rgba8(slint::SharedPixelBuffer::new(16, 9))),
        size: [1920, 1080],
        ..New::default()
    };
    room.inside.picture(&bia, picture);
    settle();
    press(&room.window, "Watch Leo's screen");
    settle();
    assert!(room.says("Loading Leo's screen"));
}

#[test]
fn one_that_cant_be_shown_says_so() {
    let room = Watched::new();
    let now = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    room.show(&now);
    assert!(room.says("Loading Bia's screen"));
    unknown(&room.feeds, &Which::new("BIA", Kind::Screen));
    // It's looked at each second.
    settle();
    settle();
    assert!(room.says("Bia's screen can't be shown") && !room.says("Loading Bia's screen"));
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
    press(&room.window, "Multiview");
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
    press(&room.window, "Take Leo's camera out of multiview");
    settle();
    assert_eq!(big(&room), ["BIA screen", "RAFA screen"]);
    assert_eq!(rows(&room), 2, "it's gone once it faded");
    assert!(room.says("Watch Leo's camera"), "and can come back");
    room.show(&now("RAFA screen", &["RAFA"]));
    assert_eq!(big(&room), ["RAFA screen"]);
    room.show(&now("", &["RAFA"]));
    assert!(room.says("No one is sharing"));
    assert!(room.seen().is_empty() && room.heard().is_empty() && rows(&room) == 0);
}

/// The mouse goes to the middle of a piece, and the piece answers.
fn point_at(window: &AppWindow, piece: &str) {
    let [x, y, wide, tall] = place(window, piece);
    let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    settle();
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
    assert!(room.says("Your screen") && !room.says("Watch your screen"));
    assert!(room.says("Watch Bia's screen"));
    assert!(
        !room.says("Change what you share") && !room.says("Stop sharing"),
        "my controls have them"
    );
    assert_eq!(watching.get_big().row_data(0).unwrap().watchers.row_count(), 2);
    assert!(room.seen().contains(&("HUGO screen".to_owned(), true)) && room.heard().is_empty());
    press(&room.window, "Multiview");
    settle();
    assert!(room.says("Take your screen out of multiview"));
    // Folded I still have the mark, and it goes when I stop.
    press(&room.window, "Hide the names");
    settle();
    assert!(room.says("Hugo, live"));
    room.show(&self::now("BIA screen", &["BIA", "LEO", "RAFA"]));
    assert!(!room.says("Hugo, live") && !watching.get_me_live());
}

#[test]
fn the_other_thing_they_share_is_over_the_stage_and_folds_into_a_button() {
    let room = Watched::new();
    let (camera, screen) = ("Bia's camera, over the stage", "Bia's screen, over the stage");
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    let at = place(&room.window, camera);
    press(&room.window, "Swap with the stage");
    settle();
    assert!(room.says(screen) && room.says("Bia's camera"));
    assert_eq!(place(&room.window, screen), at, "it stays where it was");
    drag(&room.window, screen, [600.0, 400.0]);
    away(&room.window);
    let at = place(&room.window, screen);
    press(&room.window, "Minimize");
    settle();
    assert!(!room.says(screen));
    let downloads = |room: &Watched| {
        room.seen()
            .iter()
            .filter(|(which, _)| which == "BIA screen")
            .count()
    };
    let folded = downloads(&room);
    press(&room.window, "Show Bia's screen");
    settle();
    assert_eq!(place(&room.window, screen), at, "it opens where it was");
    assert_eq!(downloads(&room), folded + 1, "folded, it isn't downloaded");
    assert!(!room.says("Show Bia's screen"));
}

#[test]
fn the_small_one_rises_under_the_mouse_and_settles_when_it_leaves() {
    let room = Watched::new();
    let camera = "Bia's camera, over the stage";
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    let rests = place(&room.window, camera);
    point_at(&room.window, camera);
    let up = place(&room.window, camera);
    assert!(up[1] < rests[1] && up[2] > rests[2], "{rests:?} {up:?}");
    assert!(
        (up[1] + up[3] - rests[1] - rests[3]).abs() < 0.1,
        "its foot stays"
    );
    away(&room.window);
    assert_eq!(place(&room.window, camera), rests);
    // Also when it goes from under the mouse by itself.
    point_at(&room.window, camera);
    Watching::get(&room.window).invoke_set_corner(0.0, 1.0, 0.24);
    away(&room.window);
    assert_eq!(place(&room.window, camera)[2], rests[2]);
    point_at(&room.window, "Swap with the stage");
    away(&room.window);
    assert_eq!(place(&room.window, camera)[2], rests[2]);
}

/// The mouse leaves the window.
fn away(window: &AppWindow) {
    window.window().dispatch_event(WindowEvent::PointerExited);
    settle();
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
    room.look(&mut now, "BIA screen", &["BIA", "LEO"], [2, 2]);
    assert!(room.says("Position 2 in queue") && room.says("Leave queue") && room.says("Bia, live"));
    now.seat = Seat::Offered { seconds: 60 };
    room.show(&now);
    assert!(room.says("A seat is available") && room.says("Decline") && room.says("Join room"));
    assert!((55..=60).contains(&Watching::get(&room.window).get_held()));
    // In another room, this one's page only offers to go in the queue, which I'm out of.
    (now.seat, now.at, now.wants) = (Seat::In, Some("OTHER".into()), Some("OTHER".into()));
    room.show(&now);
    assert!(room.says("Sofá is full") && room.says("1 person is in the queue"));
    assert!(room.says("Join queue") && !room.says("Decline"));
    // Out of the queue, it asked again how many are in it.
    room.next_look();
    // A seat is free, and held for whoever waits first: I'd still go in the queue.
    now.at = None;
    room.look(&mut now, "BIA screen", &["BIA", "LEO"], [3, 1]);
    assert!(room.says("Join queue") && !room.says("Join room"));
    room.look(&mut now, "BIA screen", &["BIA", "LEO"], [3, 0]);
    assert!(room.says("Join room"));
    // Another Xovê of mine has a seat in it, and it's mine.
    now.at = Some("SOFA".into());
    room.look(&mut now, "BIA screen", &["BIA", "LEO"], [2, 0]);
    assert!(room.says("Join room") && !room.says("Sofá is full"));
}

#[test]
fn a_room_i_look_into_is_followed_each_second_while_someone_is_live() {
    let (room, mut now) = (Watched::new(), out());
    room.look(&mut now, "", &["BIA"], [20, 0]);
    assert!(!room.inside.0.ticks.running());
    // Xovê may be on the taskbar when she starts. Only the next second knows that it's back.
    room.look(&mut now, "BIA screen", &["BIA"], [20, 0]);
    assert!(room.inside.0.ticks.running());
    room.look(&mut now, "", &["BIA"], [20, 0]);
    assert!(!room.inside.0.ticks.running());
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
fn the_headphones_silence_everyone_for_me_and_bring_them_back_as_they_were() {
    let room = Watched::new();
    let mut there = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    room.show(&there);
    let watching = Watching::get(&room.window);
    watching.invoke_set_person_volume("BIA".into(), 0.25);
    watching.invoke_set_person_sound("LEO".into(), true);
    settle();
    let before = room.heard();
    assert_eq!(before.iter().filter(|(_, loud)| *loud > 0.0).count(), 4);
    press(&room.window, "Mute sound");
    settle();
    assert!(room.says("Unmute sound") && !room.says("Mute sound"));
    let silent = room.heard();
    assert!(silent.iter().all(|(_, loud)| *loud == 0.0));
    assert_eq!(silent.len(), before.len(), "ready to be heard again");
    // Someone who starts meanwhile, and another room, are silent too.
    (there.room, there.at) = (now("ANA screen", &["ANA"]).room, Some("GAMES".into()));
    there.wants = there.at.clone();
    room.show(&there);
    assert!(room.heard().iter().all(|(_, loud)| *loud == 0.0));
    room.window.set_open("GAMES".into());
    room.show(&there);
    press(&room.window, "Unmute sound");
    settle();
    assert!(room.heard().contains(&("ANA Screen".to_owned(), 0.25)));
    // Someone else who signs in here hears.
    press(&room.window, "Mute sound");
    settle();
    let theirs = serde_json::json!({ "code": "RAFA", "name": "Rafa", "picture": null, "status": "MEMBER" });
    there.me = serde_json::from_value(theirs).unwrap();
    room.show(&there);
    assert!(room.says("Mute sound"));
    assert!(room.heard().iter().any(|(_, loud)| *loud > 0.0));
}

#[test]
fn who_i_hear_is_what_the_rooms_owner_chose() {
    let room = Watched::new();
    let mut there = now("BIA screen", &["BIA", "LEO", "RAFA"]);
    let sounds = |there: &Now| {
        room.show(there);
        let mut heard = room.heard();
        heard.retain(|(_, loud)| *loud > 0.0);
        let mut names: Vec<_> = heard.into_iter().map(|(name, _)| name).collect();
        names.sort();
        names
    };
    assert_eq!(sounds(&there), ["BIA Screen", "BIA Voice"]);
    there.rooms[0].voice = Voices::Everyone;
    assert_eq!(
        sounds(&there),
        ["BIA Screen", "BIA Voice", "LEO Voice", "RAFA Voice"]
    );
    // Someone who streams nothing is turned down as anyone else.
    let watching = Watching::get(&room.window);
    watching.invoke_set_person_sound("LEO".into(), false);
    settle();
    assert_eq!(sounds(&there), ["BIA Screen", "BIA Voice", "RAFA Voice"]);
    assert!(!watching.invoke_person_sound("LEO".into(), 0));
    there.rooms[0].voice = Voices::Nobody;
    assert_eq!(sounds(&there), ["BIA Screen"]);
    // Nobody on the stage, and everyone still talks.
    let mut quiet = now("", &["BIA", "LEO", "RAFA"]);
    quiet.rooms[0].voice = Voices::Everyone;
    assert_eq!(sounds(&quiet), ["BIA Voice", "RAFA Voice"]);
    press(&room.window, "Mute sound");
    settle();
    assert!(sounds(&quiet).is_empty());
}

#[test]
fn whoever_speaks_has_a_ring_and_only_where_their_voice_comes() {
    let room = Watched::new();
    let mut there = now("BIA screen", &["BIA", "LEO", "RAFA"]);
    there.rooms[0].voice = Voices::Everyone;
    room.show(&there);
    let rings = |who: &[&str]| {
        room.inside
            .speak(who.iter().map(|code| (*code).to_owned()).collect());
        ringed(&room)
    };
    assert!(rings(&[]).is_empty());
    assert_eq!(rings(&["BIA", "RAFA", "HUGO"]), ["BIA", "RAFA", "HUGO"]);
    room.show(&there);
    assert_eq!(ringed(&room), ["BIA", "RAFA", "HUGO"], "whatever else changes");
    let watching = Watching::get(&room.window);
    watching.invoke_set_person_sound("RAFA".into(), false);
    settle();
    assert_eq!(rings(&["BIA", "RAFA"]), ["BIA"], "I don't hear him");
    there.rooms[0].voice = Voices::Streams;
    room.show(&there);
    assert_eq!(rings(&["BIA", "LEO"]), ["BIA"]);
    assert!(rings(&[]).is_empty());
}

fn ringed(room: &Watched) -> Vec<String> {
    let models = &room.inside.0.models;
    let people = models.live.iter().chain(models.others.iter());
    let me = Watching::get(&room.window).get_me();
    let ringed = people.chain([me]).filter(|person| person.speaks);
    ringed.map(|person| person.code.into()).collect()
}

#[test]
fn my_controls_are_on_one_line_and_the_microphone_says_why_its_off() {
    let room = Watched::new();
    room.show(&now("BIA screen", &["BIA"]));
    let voice = Voice::get(&room.window);
    voice.set_why_not("This room has no voice".into());
    for size in [[1280.0, 720.0], [1920.0, 1080.0]] {
        room.window
            .window()
            .set_size(slint::LogicalSize::new(size[0], size[1]));
        settle();
        let row = ["Unmute microphone", "Mute sound", "Leave room"]
            .map(|name| among(&room.window, "PeopleColumn", name));
        let level = |one: &[f32; 4]| (one[1] + one[3] / 2.0 - row[0][1] - row[0][3] / 2.0).abs() < 1.0;
        assert!(row.iter().all(level), "{row:?}");
        assert!(
            row.windows(2).all(|two| two[0][0] + two[0][2] < two[1][0]),
            "{row:?}"
        );
    }
    let pressed = Rc::new(Cell::new(0));
    let counts = pressed.clone();
    voice.on_speak(move |_| counts.set(counts.get() + 1));
    let mic = || ElementHandle::find_by_accessible_label(&room.window, "Unmute microphone").next();
    assert_eq!(mic().unwrap().accessible_enabled(), Some(false));
    voice.set_why_not("".into());
    settle();
    press(&room.window, "Unmute microphone");
    assert_eq!(pressed.get(), 1);
    voice.set_mic(crate::MicStand::On);
    settle();
    assert!(room.says("Mute microphone"));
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
    watching.invoke_show_many(false);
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
    grey(&room.feeds, &which("BIA screen").unwrap(), [16, 9]);
    grey(&room.feeds, &which("LEO camera").unwrap(), [16, 9]);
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

fn alone(id: &str) -> Option<Playing> {
    Some(Playing {
        main: which(id)?,
        also: vec![],
        full_screen: false,
        over: false,
    })
}

/// What the API is told plays here.
pub(crate) fn told_of(room: &Watched) -> Option<Playing> {
    room.inside.0.state.borrow().told.clone()?.1
}

#[test]
fn the_api_hears_all_that_plays_side_by_side_and_full_screen() {
    let room = Watched::new();
    let watching = Watching::get(&room.window);
    let all = "BIA screen,LEO camera,GIL camera,HUGO camera";
    for id in ["BIA screen", "LEO camera", "HUGO camera"] {
        grey(&room.feeds, &which(id).unwrap(), [16, 9]);
    }
    room.show(&now(all, &["BIA", "LEO", "GIL"]));
    settle();
    let bia = alone("BIA screen").unwrap();
    assert_eq!(told_of(&room).as_ref(), Some(&bia), "the small ones don't count");
    press(&room.window, "Multiview");
    settle();
    let also = vec![which("LEO camera").unwrap()];
    let many = Playing { also, ..bia.clone() };
    // Nothing of Gil's came, and the other one is mine.
    assert_eq!(told_of(&room).as_ref(), Some(&many));
    grey(&room.feeds, &which("GIL camera").unwrap(), [16, 9]);
    room.inside.follow();
    let also = vec![which("LEO camera").unwrap(), which("GIL camera").unwrap()];
    let many = Playing { also, ..many };
    assert_eq!(told_of(&room).as_ref(), Some(&many));
    watching.set_filled(true);
    settle();
    let filled = Playing {
        full_screen: true,
        ..many.clone()
    };
    assert_eq!(told_of(&room).as_ref(), Some(&filled));
    watching.set_filled(false);
    settle();
    assert_eq!(told_of(&room).as_ref(), Some(&many));
    // In the small picture only one plays.
    room.window.set_open("".into());
    room.inside.follow();
    assert_eq!(told_of(&room).as_ref(), Some(&bia));
}

#[test]
fn full_screen_of_my_own_stream_says_nothing_of_it() {
    let room = Watched::new();
    grey(&room.feeds, &which("HUGO camera").unwrap(), [16, 9]);
    room.show(&now("HUGO camera", &["BIA"]));
    settle();
    Watching::get(&room.window).set_filled(true);
    settle();
    assert_eq!(told_of(&room), alone("HUGO camera"));
}

#[test]
fn nobody_hears_that_i_watch_what_never_got_here() {
    let room = Watched::new();
    let bia = which("BIA screen");
    let told = || {
        room.inside
            .0
            .state
            .borrow()
            .told
            .clone()
            .and_then(|(_, what)| what)
            .map(|what| what.main)
    };
    room.show(&now("BIA screen", &["BIA"]));
    settle();
    assert_eq!(told(), None, "nothing of it came");
    grey(&room.feeds, bia.as_ref().unwrap(), [16, 9]);
    // It's looked at each second.
    settle();
    settle();
    assert_eq!(told(), bia);
}

#[test]
fn what_stops_playing_is_told_only_when_nothing_takes_its_place() {
    let (bia, leo) = (alone("BIA screen"), alone("LEO camera"));
    let told = |what: &Option<Playing>| Some(("SOFA".to_owned(), what.clone()));
    let (began, mut quiet) = (Instant::now(), None);
    let at = |ms| began + Duration::from_millis(ms);
    let mut hears = |last: &Option<Told>, now: &Option<Playing>, ms| {
        news(last.as_ref(), told(now).unwrap(), &mut quiet, at(ms))
    };
    assert_eq!(
        hears(&None, &None, 0),
        told(&None),
        "a new connection hears it at once"
    );
    assert_eq!(hears(&told(&None), &bia, 0), told(&bia));
    assert_eq!(hears(&told(&bia), &bia, 100), None);
    assert_eq!(hears(&told(&bia), &None, 200), None);
    assert_eq!(hears(&told(&bia), &leo, 900), told(&leo), "the other one came");
    assert_eq!(hears(&told(&leo), &None, 1300), None, "it counts from now");
    assert_eq!(hears(&told(&leo), &None, 2299), None);
    assert_eq!(hears(&told(&leo), &None, 2300), told(&None));
    let other = Some(("GAMES".to_owned(), leo));
    assert_eq!(
        hears(&other, &None, 2400),
        told(&None),
        "another room doesn't wait"
    );
}

#[test]
fn the_display_is_kept_on_only_while_someones_video_plays_on_the_page() {
    let room = Watched::new();
    let watches = || room.inside.watches_someone(&room.inside.0.state.borrow());
    room.show(&now("BIA screen", &["BIA"]));
    settle();
    assert!(!watches(), "nothing of it came");
    grey(&room.feeds, &which("BIA screen").unwrap(), [16, 9]);
    assert!(watches());
    let settings = RoomSettings::get(&room.window);
    settings.set_page(SettingsPage::General);
    room.inside.follow();
    assert!(watches(), "it's small over the settings");
    settings.set_page(SettingsPage::None);
    room.inside.follow();
    assert!(watches());
    room.window.set_open("".into());
    room.inside.follow();
    assert!(watches(), "and over Home");
    crate::Pip::get(&room.window).invoke_close();
    settle();
    assert!(!watches(), "closed, it's only heard");
}

/// Where something is, and how big.
pub(crate) fn place(window: &AppWindow, what: &str) -> [f32; 4] {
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
    press(&room.window, "Multiview");
    settle();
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
    let landed = place(&room.window, "Watch Leo's camera");
    assert!(
        opened
            .iter()
            .zip(landed)
            .all(|(one, other)| (one - other).abs() < 1.0),
        "{opened:?} opened, and it's at {landed:?}"
    );
    assert_eq!(big(&room), ["BIA screen", "RAFA screen"]);
    assert!(room.says("Watch Leo's camera"), "it's in the row again");
    assert!(!room.says("Take Leo back to the row"));
}

fn big(room: &Watched) -> Vec<String> {
    let seen = room.seen().into_iter().filter(|(_, big)| *big);
    seen.map(|(which, _)| which).collect()
}

#[test]
fn a_click_on_a_small_one_watches_it_alone_and_its_button_adds_it() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera,RAFA screen", &["BIA", "LEO", "RAFA"]));
    point_at(&room.window, "Watch Leo's camera");
    settle();
    press(&room.window, "Watch Leo's camera side by side with the stage");
    settle();
    assert_eq!(big(&room), ["BIA screen", "LEO camera"]);
    press(&room.window, "Watch Rafa's screen");
    settle();
    assert_eq!(big(&room), ["RAFA screen"]);
    assert!(!Watching::get(&room.window).get_many());
    assert!(room.says("Watch Bia's screen") && room.says("Watch Leo's camera"));
}

#[test]
fn one_dropped_on_another_changes_places_with_it_and_nothing_else_does() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera,RAFA screen", &["BIA", "LEO", "RAFA"]));
    press(&room.window, "Multiview");
    settle();
    let names = ["Bia's screen", "Leo's camera", "Rafa's screen"];
    let places = || names.map(|name| place(&room.window, name));
    let [bia, leo, rafa] = places();
    let heard = room.heard();
    drag(
        &room.window,
        names[1],
        [bia[0] + bia[2] / 2.0, bia[1] + bia[3] / 2.0],
    );
    assert_eq!(places(), [leo, bia, rafa]);
    assert_eq!(room.heard(), heard, "I still hear Bia");
    drag(&room.window, names[1], [bia[0] + 20.0, bia[1] + 20.0]);
    assert_eq!(places(), [leo, bia, rafa], "on itself, it stays");
    let nowhere = [bia[0] - 4.0, rafa[1] + rafa[3] / 2.0];
    drag(&room.window, names[1], nowhere);
    assert_eq!(places(), [leo, bia, rafa], "and beside them all");
}

#[test]
fn those_side_by_side_leave_the_bars_line_clear_and_the_switch_ends_with_them() {
    let room = Watched::new();
    let watching = Watching::get(&room.window);
    let all = [
        "BIA screen",
        "LEO camera",
        "RAFA screen",
        "GIL screen",
        "ANA screen",
    ];
    for (wide, tall) in [(1280.0, 720.0), (960.0, 1080.0), (2000.0, 800.0)] {
        room.window.window().set_size(slint::LogicalSize::new(wide, tall));
        for count in 2..=all.len() {
            room.show(&now(
                &all[..count].join(","),
                &["BIA", "LEO", "RAFA", "GIL", "ANA"],
            ));
            watching.invoke_show_many(true);
            settle();
            let switch = place(&room.window, "One stream");
            let mut ends: f32 = 0.0;
            for index in 0..count {
                let row = watching.get_big().row_data(index).unwrap();
                let what = if row.camera { "camera" } else { "screen" };
                let [x, y, w, h] = place(&room.window, &format!("{}'s {what}", row.name));
                assert!(w > 100.0 && x + w <= wide + 0.5 && y + h <= tall + 0.5);
                assert!(
                    y + h <= switch[1] - 11.0,
                    "{count} in {wide}: {:?} and {switch:?}",
                    [x, y, w, h]
                );
                ends = f32::max(ends, x + w);
            }
            let [cog, last] =
                ["Stream settings", "Full screen"].map(|name| among(&room.window, "ViewSwitch", name));
            let bar = among(&room.window, "RoomBar", "Leave room");
            let (apart, right) = (cog[0] - bar[0] - bar[2], last[0] + last[2]);
            assert!(right <= wide && apart > 0.0, "{count} in {wide}: over the bar");
            assert!(
                (right - ends).abs() < 8.0 || apart < 13.0,
                "{count} in {wide}: {right}, {ends}, {apart}"
            );
        }
    }
    room.window
        .window()
        .set_size(slint::LogicalSize::new(960.0, 1080.0));
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    settle();
    let [bia, leo] = ["Bia's screen", "Leo's camera"].map(|name| place(&room.window, name));
    assert!(
        (bia[0] - leo[0]).abs() < 1.0 && leo[1] > bia[1] + bia[3],
        "a pile"
    );
}

#[test]
fn the_small_one_goes_anywhere_on_the_stage_and_never_past_its_edge() {
    let room = Watched::new();
    let camera = "Bia's camera, over the stage";
    let streams = "BIA screen,BIA camera,LEO screen,LEO camera";
    room.show(&now(streams, &["BIA", "LEO"]));
    let stage = place(&room.window, "Bia's screen");
    let middle = |[x, y, w, h]: [f32; 4]| [x + w / 2.0, y + h / 2.0];
    // It rises under the mouse, and is there all the way.
    point_at(&room.window, camera);
    let from = middle(place(&room.window, camera));
    let to = [from[0] - 200.0, from[1] + 90.0];
    let at = |[x, y]: [f32; 2]| slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button,
    });
    for part in [0.2, 0.5, 0.8, 1.0] {
        let now = [0, 1].map(|side| from[side] + (to[side] - from[side]) * part);
        window.dispatch_event(WindowEvent::PointerMoved { position: at(now) });
        let there = middle(place(&room.window, camera));
        let off = [there[0] - now[0], there[1] - now[1]];
        assert!(off.iter().all(|side| side.abs() < 1.0), "{off:?} from the mouse");
    }
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button,
    });
    settle();
    let there = middle(place(&room.window, camera));
    assert!((there[0] - to[0]).abs() < 1.0 && (there[1] - to[1]).abs() < 1.0);
    assert!(room.says("Bia's screen"), "that wasn't a press");
    let inside = |[x, y, w, h]: [f32; 4]| {
        x >= stage[0] && y >= stage[1] && x + w <= stage[0] + stage[2] && y + h <= stage[1] + stage[3]
    };
    for corner in [[0.0, 0.0], [1280.0, 0.0], [1280.0, 720.0], [0.0, 720.0]] {
        drag(&room.window, camera, corner);
        assert!(inside(place(&room.window, camera)), "{corner:?}");
    }
    away(&room.window);
    let kept = place(&room.window, camera);
    press(&room.window, "Watch Leo's screen");
    settle();
    assert_eq!(
        place(&room.window, "Leo's camera, over the stage"),
        kept,
        "the same in another stream"
    );
    // It keeps its side when the window changes size.
    room.window
        .window()
        .set_size(slint::LogicalSize::new(1600.0, 900.0));
    settle();
    let stage = place(&room.window, "Leo's screen");
    let [x, y, _, h] = place(&room.window, "Leo's camera, over the stage");
    assert!((x - stage[0]) < 20.0 && stage[1] + stage[3] - y - h < 20.0);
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
fn on_a_screen_with_another_scale_the_words_of_an_empty_stage_have_as_much_room_as_before() {
    let room = Watched::new();
    room.show(&now("", &["BIA"]));
    let size_of_words = || room.inside.0.screen.size_of_words().expect("it says something");
    let before = size_of_words();
    let window = room.window.window();
    let size = window.size().to_logical(window.scale_factor());
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    window.set_size(size);
    window.dispatch_event(WindowEvent::Resized { size });
    settle();
    let after = size_of_words();
    for side in 0..2 {
        assert!(
            (before[side] * 1.5 - after[side]).abs() < 2.0,
            "{before:?} {after:?}"
        );
    }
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
    press(&room.window, "Multiview");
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
fn full_screen_has_one_way_in_and_a_way_out_in_both_views() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    let how_many = |what: &str| ElementHandle::find_by_accessible_label(&room.window, what).count();
    for view in ["One stream", "Multiview"] {
        press(&room.window, view);
        settle();
        assert_eq!(
            (how_many("Full screen"), how_many("Exit full screen")),
            (1, 0),
            "{view}"
        );
        assert_eq!(how_many("Stream settings"), 1, "{view}: one for all the streams");
        press(&room.window, "Full screen");
        settle();
        assert!(room.window.get_filled(), "{view}");
        assert_eq!(
            (how_many("Full screen"), how_many("Exit full screen")),
            (0, 1),
            "{view}"
        );
        assert_eq!(how_many("Stream settings"), 1, "{view}, filled");
        press(&room.window, "Exit full screen");
        settle();
        assert!(!room.window.get_filled(), "{view}");
    }
}

#[test]
fn whats_over_the_stage_comes_with_the_mouse_and_leaves_when_it_rests() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    settle();
    let shows = |what: &str| {
        let piece = ElementHandle::find_by_accessible_label(&room.window, what).next();
        piece.expect(what).computed_opacity() > 0.5
    };
    let rests = || (0..5).for_each(|_| settle());
    assert!(!shows("Mute Bia"));
    point_at(&room.window, "Bia's screen");
    assert!(shows("Mute Bia"));
    rests();
    assert!(!shows("Mute Bia"));
    press(&room.window, "Multiview");
    settle();
    rests();
    let out = "Take Leo's camera out of multiview";
    assert!(!shows("Mute Bia") && !shows(out));
    point_at(&room.window, "Bia's screen");
    assert!(shows("Mute Bia") && shows(out), "side by side too");
    rests();
    assert!(!shows("Mute Bia") && !shows(out));
    // In full screen the way out does the same.
    press(&room.window, "Full screen");
    settle();
    rests();
    assert!(!shows("Exit full screen"));
    point_at(&room.window, "Leo's camera");
    assert!(shows("Exit full screen"));
    rests();
    assert!(!shows("Exit full screen"));
}

#[test]
fn the_volume_is_a_button_until_the_mouse_is_on_it() {
    let room = Watched::new();
    room.show(&now("BIA screen", &["BIA"]));
    let mute = || {
        let found = |what: &str| {
            let first = ElementHandle::find_by_accessible_label(&room.window, what).next();
            first.is_some().then(|| place(&room.window, what))
        };
        found("Mute Bia")
            .or_else(|| found("Turn Bia's sound on"))
            .unwrap()
    };
    let slider = || place(&room.window, "Bia's volume");
    let hover = |[x, y, wide, tall]: [f32; 4]| {
        let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
        room.window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        settle();
    };
    let volume = || Watching::get(&room.window).get_big().row_data(0).unwrap().volume;
    let (button, before) = (PointerEventButton::Left, volume());
    let press_slider = || {
        let [x, y, wide, tall] = slider();
        let position = slint::LogicalPosition::new(x + wide * 0.25, y + tall / 2.0);
        let window = room.window.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    hover(place(&room.window, "Bia's screen"));
    press_slider();
    assert_eq!(volume(), before, "closed, there's only the picture there");
    settle();
    hover(place(&room.window, "Bia's screen"));
    hover(mute());
    press_slider();
    settle();
    assert_ne!(volume(), before, "open");
    hover(slider());
    press_slider();
    settle();
    let kept = volume();
    hover(place(&room.window, "Bia's screen"));
    press_slider();
    assert_eq!(volume(), kept, "closed again");
}

#[test]
fn a_small_one_has_its_buttons_inside_and_its_persons_menu() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera,LEO screen", &["BIA", "LEO"]));
    let small = if room.says("Watch Leo's camera") {
        "Watch Leo's camera"
    } else {
        "Watch Leo's screen"
    };
    point_at(&room.window, small);
    settle();
    let [x, y, wide, tall] = place(&room.window, small);
    let inside = |what: &str| {
        let [left, top, across, down] = place(&room.window, what);
        assert!(
            left >= x && top >= y && left + across <= x + wide && top + down <= y + tall,
            "{what}"
        );
        [left, left + across]
    };
    let sound = "Turn on the sound of Leo's screen";
    let many = ElementHandle::find_by_accessible_label(
        &room.window,
        "Watch Leo's screen side by side with the stage",
    );
    let many = if many.count() > 0 {
        "Watch Leo's screen"
    } else {
        "Watch Leo's camera"
    }
    .to_owned()
        + " side by side with the stage";
    inside(&many);
    // Open, its line stops before the ones at the right, with two of them there.
    point_at(&room.window, sound);
    settle();
    let line = inside("Volume of Leo's screen");
    assert!(line[0] > inside(sound)[1] && line[1] < inside(&many)[0] - (inside(&many)[1] - inside(&many)[0]));
    let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    let button = PointerEventButton::Right;
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
    assert!(
        room.says("Mute Leo for me") && room.says("Bia's screen"),
        "and he isn't put on the stage"
    );
}

#[test]
fn the_mouses_other_button_on_a_big_one_opens_its_persons_menu_in_both_views() {
    let room = Watched::new();
    let mut now = now("BIA screen,HUGO screen", &["BIA", "LEO"]);
    now.room.as_mut().unwrap().here.retain(|one| one.code != "LEO");
    room.show(&now);
    let right = |what: &str| {
        let [x, y, wide, ..] = place(&room.window, what);
        // On the name, at its upper left.
        let position = slint::LogicalPosition::new(x + wide * 0.05, y + 30.0);
        let button = PointerEventButton::Right;
        let window = room.window.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        settle();
        let opened =
            room.says("Mute for me") || room.says("Mute Bia for me") || room.says("Mute Hugo for me");
        let floating = crate::Floating::get(&room.window);
        floating.set_close_menu(floating.get_close_menu() + 1);
        settle();
        opened
    };
    assert!(right("Bia's screen"), "alone");
    press(&room.window, "Multiview");
    settle();
    assert!(right("Bia's screen"), "side by side");
    assert!(!right("Your screen"), "mine has none");
    assert_eq!(room.inside.0.models.big.row_count(), 2, "and nothing was moved");
}

#[test]
fn a_tall_one_alone_has_its_own_shape_and_takes_the_stage_in_squares() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO camera,RAFA screen", &["BIA", "LEO", "RAFA"]));
    let shape = |what: &str| {
        let [_, _, wide, tall] = place(&room.window, what);
        wide / tall
    };
    let near = |one: f32, other: f32| (one / other - 1.0).abs() < 0.02;
    let wide = place(&room.window, "Bia's screen");
    assert!(near(shape("Bia's screen"), 16.0 / 9.0));
    room.inside.saw(&Which::new("LEO", Kind::Camera), [720, 1280]);
    settle();
    let rows = &room.inside.0.models.big;
    // As with a graphics card.
    Squares::get(&room.window).set_plain(false);
    press(&room.window, "Watch Leo's camera");
    let states: Vec<_> = rows
        .iter()
        .map(|row| (row.id.to_string(), row.leaves, row.ends))
        .collect();
    assert_eq!(
        states,
        [
            ("BIA screen".into(), true, true),
            ("LEO camera".into(), false, false)
        ]
    );
    settle();
    let [x, y, across, down] = place(&room.window, "Leo's camera");
    assert!(near(across / down, 9.0 / 16.0), "no bars");
    assert!(near(x + across / 2.0, wide[0] + wide[2] / 2.0) && y + down <= wide[1] + wide[3] + 1.0);
    assert_eq!(rows.row_count(), 1);
    // When it ends it leaves in its own shape, and the next one comes in another place.
    room.inside.show(
        &room.window,
        &now("BIA screen,RAFA screen", &["BIA", "LEO", "RAFA"]),
        &Pictures::default(),
    );
    let ends: Vec<_> = rows.iter().map(|row| (row.id.to_string(), row.ends)).collect();
    assert_eq!(ends, [("LEO camera".into(), true), ("BIA screen".into(), false)]);
    settle();
    // To one of the same shape it's one ripple in the same place.
    settle();
    press(&room.window, "Watch Rafa's screen");
    assert_eq!(rows.row_count(), 1);
}

#[test]
fn the_small_one_over_the_stage_ripples_with_it() {
    let which = |code, kind| Which::new(code, kind);
    let (screen, camera) = (which("BIA", Kind::Screen), which("BIA", Kind::Camera));
    let both = swaps(
        screen.clone(),
        camera.clone(),
        [0.5, 0.5],
        Some(&screen),
        [At::Stage, At::Small],
    );
    let of = |one: &Swap| (one.before.clone(), one.now.clone());
    let spot = |which: &Which, big| Spot::new(which, if big { At::Stage } else { At::Small });
    assert_eq!(
        both.iter().map(of).collect::<Vec<_>>(),
        [
            (spot(&screen, true), spot(&camera, true)),
            (spot(&camera, false), spot(&screen, false))
        ]
    );
    // From someone else's, what's small over it wasn't there before.
    let leo = which("LEO", Kind::Screen);
    assert_eq!(
        swaps(leo, camera, [0.5, 0.5], Some(&screen), [At::Stage, At::Small]).len(),
        1
    );
}

#[test]
fn my_row_opens_my_menu_with_the_names_and_without() {
    let room = Watched::new();
    room.show(&now("", &["BIA"]));
    for folded in [false, true] {
        Watching::get(&room.window).invoke_set_folded(folded);
        settle();
        assert!(!room.says("Sign out"));
        press(&room.window, "Hugo, your menu");
        settle();
        assert!(room.says("Sign out"), "folded: {folded}");
        let floating = crate::Floating::get(&room.window);
        floating.set_close_menu(floating.get_close_menu() + 1);
        settle();
    }
}

#[test]
fn the_switch_keeps_its_height_and_stands_on_the_foot_of_the_small_ones() {
    let room = Watched::new();
    let one = "One stream";
    room.show(&now("BIA screen", &["BIA", "LEO"]));
    let alone = place(&room.window, one);
    room.show(&now("BIA screen,LEO camera", &["BIA", "LEO"]));
    let foot = |[_, y, _, tall]: [f32; 4]| y + tall;
    let small = place(&room.window, "Watch Leo's camera");
    let switch = among(&room.window, "RoomPage", "Stream settings");
    assert!(
        (foot(switch) - foot(small)).abs() < 5.0,
        "{switch:?} and {small:?}"
    );
    let watching = Watching::get(&room.window);
    for folded in [true, false] {
        watching.invoke_set_folded(folded);
        settle();
        assert_eq!(place(&room.window, one)[1..], alone[1..], "folded: {folded}");
    }
    watching.invoke_show_many(true);
    settle();
    assert_eq!(place(&room.window, one)[1..], alone[1..], "with many");
}

/// The button goes down at one place and up at another.
fn pull(window: &AppWindow, from: [f32; 2], to: [f32; 2]) {
    let at = |[x, y]: [f32; 2]| slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let window = window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position: at(from) });
    settle();
    window.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button,
    });
    for part in [0.3, 0.7, 1.0] {
        let now = [0, 1].map(|side| from[side] + (to[side] - from[side]) * part);
        window.dispatch_event(WindowEvent::PointerMoved { position: at(now) });
    }
    window.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    settle();
}

#[test]
fn the_small_one_is_pulled_by_any_side_or_corner_and_keeps_its_shape() {
    let room = Watched::new();
    let camera = "Bia's camera, over the stage";
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    let watching = Watching::get(&room.window);
    let stage = place(&room.window, "Bia's screen");
    let shape = 16.0 / 9.0;
    for (across, down) in [
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
    ] {
        watching.invoke_set_corner(0.5, 0.5, 0.24);
        settle();
        let [x, y, w, h] = place(&room.window, camera);
        let (across, down) = (across as f32, down as f32);
        let from = [
            x + w / 2.0 + across * (w / 2.0 - 2.0),
            y + h / 2.0 + down * (h / 2.0 - 2.0),
        ];
        let more = 64.0;
        let to = [from[0] + across * more, from[1] + down * more / shape];
        pull(&room.window, from, to);
        let [x2, y2, w2, h2] = place(&room.window, camera);
        assert!((w2 - w - more).abs() < 1.0, "{across} {down}: {w} became {w2}");
        assert!((w2 / h2 - shape).abs() < 0.01);
        // The other side is where it was, and a side that nobody pulled grows both ways.
        let fixed = |at: f32, long: f32, by: f32| at + long * (1.0 - by) / 2.0;
        assert!((fixed(x, w, across) - fixed(x2, w2, across)).abs() < 1.0);
        assert!((fixed(y, h, down) - fixed(y2, h2, down)).abs() < 1.0);
        assert!(room.says("Bia's screen"), "that wasn't a press");
    }
    // As big as the stage, and never past it; and never too small to see.
    let corner = |[x, y, w, h]: [f32; 4]| [x + w - 2.0, y + h - 2.0];
    pull(&room.window, corner(place(&room.window, camera)), [1280.0, 720.0]);
    let [x, y, w, h] = place(&room.window, camera);
    assert!(x + w <= stage[0] + stage[2] && y + h <= stage[1] + stage[3]);
    pull(&room.window, corner([x, y, w, h]), [x, y]);
    let least = place(&room.window, camera)[2];
    assert!((least / stage[2] - 0.14).abs() < 0.01, "{least}");
}

#[test]
fn the_keyboard_moves_the_small_one_and_changes_its_size() {
    let room = Watched::new();
    let camera = "Bia's camera, over the stage";
    room.show(&now("BIA screen,BIA camera", &["BIA"]));
    let watching = Watching::get(&room.window);
    let size = ElementHandle::find_by_accessible_label(&room.window, "Its size")
        .next()
        .unwrap();
    let before = place(&room.window, camera);
    size.invoke_accessible_increment_action();
    settle();
    assert!((watching.get_corner_size() - 0.29).abs() < 0.001);
    let after = place(&room.window, camera);
    assert!(after[2] > before[2]);
    assert!(
        (after[0] + after[2] - before[0] - before[2]).abs() < 1.0,
        "from its side"
    );
    for _ in 0..30 {
        size.invoke_accessible_decrement_action();
    }
    settle();
    assert!((watching.get_corner_size() - 0.14).abs() < 0.001);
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
    // Home and End are its own ends, while the keyboard or the mouse is on it.
    for (end, level) in [
        (slint::platform::Key::Home, 0.0),
        (slint::platform::Key::End, 1.0),
    ] {
        let text: SharedString = end.into();
        room.window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        room.window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        settle();
        assert_eq!(watching.get_glow_level(), level);
    }
    watching.invoke_set_glow(false);
    settle();
    assert_eq!(of(&room.window).accessible_enabled(), Some(false));
}

/// Out of every room, on the page of this one.
fn out() -> Now {
    let mut now = now("", &[]);
    (now.room, now.seat, now.wants, now.at) = (None, Seat::Out, None, None);
    now
}

#[test]
fn a_room_opens_without_going_in_and_says_who_is_there_and_never_what_they_share() {
    let (room, mut now) = (Watched::new(), out());
    room.look(
        &mut now,
        "BIA screen,LEO camera",
        &["BIA", "LEO", "RAFA"],
        [20, 0],
    );
    for words in [
        "Bia and Leo are live",
        "Join the room to watch",
        "Join room",
        "Bia, live",
        "Rafa",
        "Bia's screen, covered",
        "Leo's camera, covered",
    ] {
        assert!(room.says(words), "{words}");
    }
    let watching = Watching::get(&room.window);
    let mine: Vec<_> = watching.get_me().lines.iter().collect();
    assert_eq!(mine, ["Snooping"]);
    assert!(
        room.seen().is_empty() && room.heard().is_empty(),
        "nothing is downloaded"
    );
    assert!(room.told.lock().unwrap().is_empty(), "and nobody hears of it");
    for words in [
        "Watch Leo's camera",
        "Stream settings",
        "Leave room",
        "One stream",
    ] {
        assert!(!room.says(words), "{words}");
    }
    press(&room.window, "Bia, live");
    settle();
    assert!(room.says("Bia and Leo are live"));
    // One of them stops, and then the other.
    room.look(&mut now, "LEO camera", &["LEO", "RAFA"], [20, 0]);
    assert!(room.says("Leo is live") && !room.says("Bia, live"));
    room.look(&mut now, "", &["LEO", "RAFA"], [20, 0]);
    assert!(room.says("No one is sharing") && room.says("Leo and Rafa are in the room"));
    room.look(&mut now, "", &["RAFA"], [1, 0]);
    assert!(room.says("Sofá is full") && room.says("Join queue"));
}

#[test]
fn joining_shows_the_same_streams_and_leaving_covers_them_again() {
    let (room, mut outside) = (Watched::new(), out());
    room.look(&mut outside, "BIA screen,LEO camera", &["BIA", "LEO"], [20, 0]);
    let covered = place(&room.window, "Bia's screen, covered");
    let inside = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    room.show(&inside);
    assert!(room.says("Watch Leo's camera") && !room.says("Join room") && !room.says("Bia and Leo are live"));
    assert_eq!(place(&room.window, "Bia's screen"), covered, "nothing moves");
    assert_eq!(room.seen().len(), 2);
    // Out again, it's as it was, before the API says anything.
    (outside.rooms[0].version, outside.link) = (9, Link::Cut);
    room.show(&outside);
    assert!(room.says("Bia and Leo are live") && room.says("Join room") && !room.says("Hugo"));
    assert!(room.seen().is_empty());
}

#[test]
fn i_look_into_a_room_and_still_hear_the_one_im_in() {
    let room = Watched::new();
    let mut now = now("LEO screen", &["LEO"]);
    now.rooms = vec![
        crate::rooms::tests::room("SOFA"),
        crate::rooms::tests::room("OTHER"),
    ];
    (now.wants, now.at) = (Some("OTHER".into()), Some("OTHER".into()));
    room.look(&mut now, "BIA screen", &["BIA"], [20, 0]);
    assert!(room.says("Bia is live") && room.says("Bia's screen, covered") && !room.says("Leo, live"));
    assert!(room.seen().is_empty());
    assert_eq!(room.heard().len(), 2, "Leo's, all along");
    room.window.set_open("OTHER".into());
    room.inside.follow();
    settle();
    assert!(room.says("Leo's screen") && !room.says("Bia, live"));
}

#[test]
fn an_api_that_cant_tell_leaves_how_many_there_are() {
    let (room, mut now) = (Watched::new(), out());
    room.tells(&mut now);
    assert!(room.says("Join room") && room.says("No one is in the room"));
}

#[test]
fn nobody_sharing_keeps_its_place_when_i_join() {
    let (room, mut outside) = (Watched::new(), out());
    room.look(&mut outside, "", &["LEO", "RAFA"], [20, 0]);
    let title = place(&room.window, "No one is sharing");
    room.show(&now("", &["LEO", "RAFA"]));
    assert!(room.says("Share a screen or a camera to start"));
    assert!(room.says("Share my screen") && room.says("Turn on camera"));
    assert_eq!(place(&room.window, "No one is sharing"), title);
}

mod bar;
mod remembers;
mod stress;

#[tokio::test(start_paused = true)]
async fn what_i_watch_is_said_again_until_it_arrives() {
    let said = Rc::new(RefCell::new(Vec::new()));
    let (tell, told) = mpsc::unbounded_channel();
    let (bia, leo) = (alone("BIA screen"), alone("LEO camera"));
    let answers = RefCell::new(vec![
        Ok(()),
        Err(Problem::NotReached),
        Ok(()),
        Err(Problem::TooMany(None)),
        Err(Problem::NotReached),
    ]);
    let (began, heard) = (tokio::time::Instant::now(), said.clone());
    let saying = say_what_i_watch(told, move |(_, what): Told| {
        heard.borrow_mut().push((began.elapsed().as_secs(), what));
        let answer = answers.borrow_mut().pop().unwrap();
        async { answer }
    });
    let telling = async {
        tell.send(("SOFA".into(), bia.clone())).unwrap();
        // After two that failed it arrives, and nothing more is said.
        tokio::time::sleep(Duration::from_secs(60)).await;
        // What's newer doesn't wait, and what it takes the place of isn't said again.
        tell.send(("SOFA".into(), bia.clone())).unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        tell.send(("SOFA".into(), leo.clone())).unwrap();
        tokio::time::sleep(Duration::from_secs(60)).await;
        drop(tell);
    };
    tokio::join!(saying, telling);
    let expected = [(0, &bia), (5, &bia), (10, &bia), (60, &bia), (62, &leo)];
    let expected = expected.map(|(at, what)| (at, what.clone()));
    assert_eq!(*said.borrow(), expected);
}

#[test]
fn what_i_watch_waits_for_a_seat_the_api_lost() {
    let room = Watched::new();
    let mut now = now("BIA screen", &["BIA"]);
    grey(&room.feeds, &which("BIA screen").unwrap(), [16, 9]);
    let told = || room.inside.0.state.borrow().told.clone();
    room.show(&now);
    assert!(told().is_some());
    // The API started again: my seat shows as mine until it's asked for.
    now.link = Link::Cut;
    room.show(&now);
    (now.link, now.unconfirmed) = (Link::Live, true);
    room.show(&now);
    assert_eq!(told(), None, "a no would be the last word");
    now.unconfirmed = false;
    room.show(&now);
    assert!(told().is_some());
}
