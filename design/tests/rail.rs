//! What the bar on the left and Home do with the mouse, the keyboard and a screen reader. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference};
use slint::{
    ComponentHandle, Global, LogicalPosition, LogicalSize, Model, ModelRc, SharedString, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{
    GoesLive, HomeAsk, HomePart, HomePlan, HomeSpot, RailRoom, RoomStream, Roomed, Squares, glow_around,
    home_plan, lights_of_roomed,
};

struct Open {
    window: Roomed,
    did: Rc<RefCell<Vec<String>>>,
}

fn room(name: &str) -> RailRoom {
    RailRoom {
        code: name.to_uppercase().into(),
        name: name.into(),
        letters: name[..2].into(),
        ..Default::default()
    }
}

impl Open {
    fn with(rooms: Vec<RailRoom>) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(MotionPreference::Reduced);
        let window = Roomed::new().unwrap();
        lights_of_roomed(&window);
        window.set_plan(home_plan!(rooms, 1));
        window.set_rooms(ModelRc::new(VecModel::from(rooms)));
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = did.clone();
        window.on_did(move |what| log.borrow_mut().push(what.into()));
        let open = Self { window, did };
        open.window.show().unwrap();
        open.send(WindowEvent::WindowActiveChanged(true));
        open.size(1280.0, 720.0);
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        self.settle();
    }

    fn settle(&self) {
        (0..12).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
    }

    fn rooms(&self) -> Vec<RailRoom> {
        self.window.get_rooms().iter().collect()
    }

    /// What the app does when a room changes.
    fn plan(&self) {
        let turn = self.window.get_plan().turn + 1;
        self.window.set_plan(home_plan!(self.rooms(), turn));
        self.settle();
    }

    fn size(&self, width: f32, height: f32) {
        let size = LogicalSize::new(width, height);
        self.window.window().set_size(size);
        self.send(WindowEvent::Resized { size });
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    /// The pieces with this name, from left to right: the bar's come first.
    fn all(&self, name: &str) -> Vec<ElementHandle> {
        let mut all: Vec<_> = ElementHandle::find_by_accessible_label(&self.window, name).collect();
        all.sort_by(|a, b| a.absolute_position().x.total_cmp(&b.absolute_position().x));
        all
    }

    fn there(&self, name: &str) -> bool {
        !self.all(name).is_empty()
    }

    fn piece(&self, name: &str) -> ElementHandle {
        let mut all = self.all(name);
        assert!(!all.is_empty(), "nothing is named {name}");
        all.remove(0)
    }

    fn click(&self, piece: &ElementHandle) {
        let (at, size) = (piece.absolute_position(), piece.size());
        let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        let button = PointerEventButton::Left;
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn top(&self, name: &str) -> f32 {
        self.piece(name).absolute_position().y
    }
}

#[test]
fn a_room_says_what_its_marks_mean_and_opens() {
    let sofa = RailRoom {
        favorite: true,
        mine: true,
        live: true,
        ..room("Sofa")
    };
    let open = Open::with(vec![sofa, room("Games")]);
    open.window.set_open("SOFA".into());
    open.settle();
    let sofa = open.piece("Sofa");
    let says = sofa.accessible_description().unwrap();
    assert_eq!(says, "Favorite. My room. You are here. Someone is live.");
    assert_eq!(sofa.accessible_checked(), Some(true));
    let games = open.piece("Games");
    assert_eq!(games.accessible_description().unwrap(), "");
    assert_ne!(games.accessible_checked(), Some(true));
    assert!(open.top("Sofa") < open.top("Games"));
    // Being in one and looking at the other are two things.
    open.window.set_open("GAMES".into());
    open.window.set_in_room("SOFA".into());
    open.settle();
    let says = open.piece("Sofa").accessible_description().unwrap();
    assert!(says.contains("You are here."), "{says}");
    assert_ne!(open.piece("Sofa").accessible_checked(), Some(true));
    assert_eq!(open.piece("Games").accessible_checked(), Some(true));
    open.click(&games);
    open.click(&open.piece("Home"));
    assert_eq!(*open.did.borrow(), ["open GAMES", "home"]);
}

#[test]
fn only_an_admin_has_the_way_to_every_room() {
    let open = Open::with(vec![room("Games")]);
    open.click(&open.piece("Administration"));
    assert_eq!(*open.did.borrow(), ["administration"]);
    open.window.set_admin(false);
    open.settle();
    assert!(!open.there("Administration"));
}

#[test]
fn what_doesnt_exist_yet_says_so_and_does_nothing() {
    let open = Open::with(vec![room("Games")]);
    for name in ["Notifications", "Buy me a coffee"] {
        let piece = open.piece(name);
        assert_eq!(piece.accessible_description().unwrap(), "Soon", "{name}");
        open.click(&piece);
    }
    assert!(open.did.borrow().is_empty());
    for row in ["Create a room", "Enter a room code"] {
        open.click(&open.piece("Add a room"));
        open.click(&open.piece(row));
    }
    open.click(&open.piece("Settings"));
    assert_eq!(*open.did.borrow(), ["create", "enter", "settings"]);
}

#[test]
fn the_name_beside_the_bar_follows_the_room_and_goes_with_it() {
    let open = Open::with(vec![room("Games"), room("Sofa")]);
    open.click(&open.piece("Sofa"));
    assert_eq!(open.window.get_hint(), "Sofa");
    let rooms = open.window.get_rooms();
    let sofa = |name: &str| RailRoom {
        code: "SOFA".into(),
        ..room(name)
    };
    rooms.set_row_data(1, sofa("Couch"));
    open.settle();
    assert_eq!(open.window.get_hint(), "Couch");
    let rooms = rooms.as_any().downcast_ref::<VecModel<RailRoom>>().unwrap();
    rooms.remove(1);
    open.settle();
    assert_eq!(open.window.get_hint(), "");
}

#[test]
fn a_room_that_leaves_loses_its_name_and_its_light_and_the_next_one_under_the_mouse_says_its_own() {
    let open = Open::with(vec![room("Games"), room("Sofa"), room("Tea")]);
    let settled = Rc::new(RefCell::new(0));
    let count = settled.clone();
    open.window.on_bar_settled(move || *count.borrow_mut() += 1);
    open.window.set_open("GAMES".into());
    open.click(&open.piece("Sofa"));
    let sofa = open.piece("Sofa").absolute_position();
    assert_eq!(open.window.get_hint(), "Sofa");
    open.did.borrow_mut().clear();
    let rooms = open.window.get_rooms();
    let leaves = RailRoom {
        leaves: true,
        ..room("Sofa")
    };
    rooms.set_row_data(1, leaves);
    open.settle();
    assert_eq!(open.window.get_hint(), "", "nothing speaks for one that's gone");
    assert_eq!(open.piece("Sofa").accessible_enabled(), Some(false));
    open.click(&open.piece("Sofa"));
    open.key(Key::Return);
    assert!(open.did.borrow().is_empty(), "{:?}", open.did.borrow());
    assert_eq!(open.piece("Games").accessible_checked(), Some(true));
    let rooms = rooms.as_any().downcast_ref::<VecModel<RailRoom>>().unwrap();
    rooms.remove(1);
    open.settle();
    assert_eq!(open.top("Tea"), sofa.y);
    open.settle();
    assert_eq!(
        *settled.borrow(),
        1,
        "whoever knows where the mouse is says it again"
    );
    let position = LogicalPosition::new(sofa.x + 10.0, sofa.y + 10.0);
    open.send(WindowEvent::PointerMoved { position });
    assert_eq!(open.window.get_hint(), "Tea");
}

#[test]
fn my_face_has_the_way_out() {
    let open = Open::with(vec![]);
    open.click(&open.piece("Hugo"));
    assert!(open.there("Profile") && open.there("Sign out"));
    open.click(&open.piece("Sign out"));
    assert_eq!(*open.did.borrow(), ["sign out"]);
}

#[test]
fn only_the_rooms_scroll_and_the_keyboard_reaches_them_all() {
    let names: Vec<String> = (10..40).map(|number| format!("{number} room")).collect();
    let open = Open::with(names.iter().map(|name| room(name)).collect());
    let fixed = ["Home", "Add a room", "Notifications", "Hugo"].map(|name| (name, open.top(name)));
    assert!(
        fixed.iter().all(|(_, top)| (0.0..700.0).contains(top)),
        "{fixed:?}"
    );
    open.key(Key::Tab);
    for name in &names {
        open.key(Key::Tab);
        open.key(Key::Return);
        assert!(
            open.there(name),
            "{name} is out of sight after {:?}",
            open.did.borrow().last()
        );
        let at = open.top(name);
        assert!(
            at > open.top("Home") && at < open.top("Add a room"),
            "{name} at {at}"
        );
    }
    let opened: Vec<String> = names
        .iter()
        .map(|name| format!("open {}", name.to_uppercase()))
        .collect();
    assert_eq!(*open.did.borrow(), opened);
    assert_eq!(fixed.map(|(name, _)| (name, open.top(name))), fixed);
}

/// How far down a room's card on Home is, and how far along.
fn card(open: &Open, name: &str) -> (f32, f32) {
    let at = open.piece(name).absolute_position();
    (at.y, at.x)
}

#[test]
fn home_puts_each_room_in_the_part_that_says_what_happens_in_it() {
    let games = |people, live| RailRoom {
        people,
        live,
        ..room("Games")
    };
    let open = Open::with(vec![room("Sofa"), games(3, true)]);
    let parts = || ["Live Now", "Hanging Around", "Offline"].map(|part| open.there(part));
    assert_eq!(parts(), [true, false, true]);
    assert!(open.top("Live Now") < open.top("Open Games"));
    assert!(open.top("Open Games") < open.top("Offline"));
    assert!(open.top("Offline") < open.top("Open Sofa"));
    let who = |name| open.piece(name).accessible_description().unwrap();
    assert_eq!(who("Open Games"), "Someone is live. 3 people are here");
    assert_eq!(who("Open Sofa"), "No one is here");

    // The stream ends, and then everyone leaves.
    open.window.get_rooms().set_row_data(1, games(3, false));
    open.plan();
    assert_eq!(parts(), [false, true, true]);
    open.window.get_rooms().set_row_data(1, games(0, false));
    open.plan();
    assert_eq!(parts(), [false, false, true]);
    let [sofa, games] = ["Open Sofa", "Open Games"].map(|name| card(&open, name));
    assert!(sofa.0 == games.0 && sofa.1 < games.1, "side by side");
}

#[test]
fn live_cards_fill_their_row_and_a_row_is_never_past_the_box_beside_it() {
    let open = Open::with(vec![room("Sofa")]);
    for many in 1..=6 {
        let live = |number: usize| RailRoom {
            live: true,
            people: 1,
            ..room(&format!("Room {number}"))
        };
        let rooms: Vec<_> = (0..many).map(live).collect();
        open.window.set_rooms(ModelRc::new(VecModel::from(rooms)));
        open.plan();
        let ends: Vec<_> = (0..many)
            .map(|number| {
                let card = open.piece(&format!("Open Room {number}"));
                card.absolute_position().x + card.size().width
            })
            .collect();
        let last = ends[many - 1];
        let most = ends.iter().copied().fold(0.0, f32::max);
        assert!((last - most).abs() < 0.5, "{many}: {ends:?}");
        assert!(most < open.piece("Activity").absolute_position().x);
    }
}

#[test]
fn the_window_changing_size_never_makes_the_cards_glide() {
    let live = RailRoom {
        live: true,
        people: 1,
        ..room("Games")
    };
    let open = Open::with(vec![live, room("Sofa")]);
    set_motion_preference(MotionPreference::NoPreference);
    let place = || {
        let card = open.piece("Open Sofa");
        (card.absolute_position().y, card.size().width)
    };
    let before = place();
    let size = LogicalSize::new(1920.0, 1080.0);
    open.window.window().set_size(size);
    open.window.window().dispatch_event(WindowEvent::Resized { size });
    mock_elapsed_time(Duration::from_millis(1));
    let at_once = place();
    assert!(
        at_once.0 > before.0 && at_once.1 > before.1,
        "{before:?} {at_once:?}"
    );
    open.settle();
    open.settle();
    assert_eq!(place(), at_once);
}

#[test]
fn a_card_takes_its_time_to_its_new_place() {
    let open = Open::with(vec![room("Sofa"), room("Games")]);
    set_motion_preference(MotionPreference::NoPreference);
    let place = || open.piece("Open Games").size().width;
    let before = place();
    let games = RailRoom {
        people: 1,
        ..room("Games")
    };
    open.window.get_rooms().set_row_data(1, games);
    open.window.set_plan(home_plan!(open.rooms(), 9));
    mock_elapsed_time(Duration::from_millis(1));
    let _ = place();
    mock_elapsed_time(Duration::from_millis(200));
    let between = place();
    open.settle();
    open.settle();
    let after = place();
    assert!(before < between && between < after, "{before} {between} {after}");
}

#[test]
fn the_whole_card_opens_its_room_also_by_the_keyboard() {
    let around = |name| RailRoom {
        people: 1,
        ..room(name)
    };
    let open = Open::with(vec![around("Games"), around("Sofa")]);
    open.window.set_open("SOFA".into());
    open.settle();
    // Its corner, and its far end.
    let card = open.piece("Open Games");
    let (at, size) = (card.absolute_position(), card.size());
    assert!(size.width > 800.0);
    for x in [at.x + 4.0, at.x + size.width - 4.0] {
        let position = LogicalPosition::new(x, at.y + size.height / 2.0);
        let button = PointerEventButton::Left;
        open.send(WindowEvent::PointerMoved { position });
        open.send(WindowEvent::PointerPressed { position, button });
        open.send(WindowEvent::PointerReleased { position, button });
    }
    // The next card, which is the room I'm in.
    let who = |people| {
        let sofa = RailRoom {
            people,
            ..room("Sofa")
        };
        open.window.get_rooms().set_row_data(1, sofa);
        open.settle();
        open.piece("Return to Sofa").accessible_description().unwrap()
    };
    // The count may come after I do.
    assert_eq!([who(0), who(1)], ["Only you are here"; 2]);
    assert_eq!(
        [who(2), who(6)],
        ["You and 1 other are here", "You and 5 others are here"]
    );
    open.key(Key::Tab);
    open.key(Key::Return);
    assert_eq!(*open.did.borrow(), ["enter GAMES", "enter GAMES", "enter SOFA"]);
}

#[test]
fn a_room_is_live_only_once_its_ring_begins() {
    let games = RailRoom {
        live: true,
        people: 1,
        ..room("Games")
    };
    let open = Open::with(vec![games]);
    let squares = Squares::get(&open.window);
    let signs = || {
        let of = |kind: &str| ElementHandle::find_by_element_type_name(&open.window, kind).count();
        [of("LiveSign"), of("LiveDot")]
    };
    assert_eq!(signs(), [1, 1]);
    let goes = |stream, on| GoesLive {
        code: open.rooms()[0].code.clone(),
        stream,
        on,
    };
    squares.set_goes(goes(-1, false));
    open.settle();
    assert_eq!(signs(), [0, 0], "it's on its way");
    squares.set_goes(goes(-1, true));
    open.settle();
    let card = open.piece("Open Games").size();
    assert_eq!(
        (squares.get_card().width, squares.get_card().height),
        (card.width, card.height)
    );
    squares.set_begun(true);
    open.settle();
    assert_eq!(signs(), [1, 1]);
    // One more stream: it was live already, and stays so.
    squares.set_begun(false);
    squares.set_goes(goes(1, false));
    open.settle();
    assert_eq!(signs(), [1, 1]);
}

#[test]
fn one_stream_more_than_fit_darkens_nobody_elses() {
    let streams = |many| ModelRc::new(VecModel::from(vec![RoomStream::default(); many]));
    let games = RailRoom {
        live: true,
        people: 5,
        streams: streams(4),
        ..room("Games")
    };
    let open = Open::with(vec![games]);
    let squares = Squares::get(&open.window);
    let goes = |stream| GoesLive {
        code: "GAMES".into(),
        stream,
        on: true,
    };
    squares.set_goes(goes(3));
    open.settle();
    let card = squares.get_card();
    assert!(
        card.wide > 0.0 && card.tall > 0.0 && card.x > 1.0 && card.y > 1.0,
        "the last of four"
    );
    open.window.get_rooms().set_row_data(
        0,
        RailRoom {
            streams: streams(5),
            ..open.rooms()[0].clone()
        },
    );
    squares.set_goes(goes(4));
    open.settle();
    let card = squares.get_card();
    assert_eq!((card.wide, card.tall), (0.0, 0.0));
}

#[test]
fn the_streams_of_a_card_make_room_and_show_little_by_little_when_one_ends() {
    let stream = |of: &str| RoomStream {
        of: of.into(),
        name: of.into(),
        ..Default::default()
    };
    let streams = std::rc::Rc::new(VecModel::from(vec![stream("Bia")]));
    let open = Open::with(vec![RailRoom {
        live: true,
        people: 3,
        streams: ModelRc::from(streams.clone()),
        ..room("Games")
    }]);
    set_motion_preference(MotionPreference::NoPreference);
    let first = || {
        let tile = ElementHandle::find_by_element_type_name(&open.window, "StreamTile")
            .next()
            .unwrap();
        (tile.size().width, tile.computed_opacity())
    };
    let (whole, _) = first();
    let squares = Squares::get(&open.window);
    squares.set_goes(GoesLive {
        code: "GAMES".into(),
        stream: 1,
        on: false,
    });
    streams.push(stream("Leo"));
    first();
    mock_elapsed_time(Duration::from_millis(300));
    let (between, _) = first();
    assert!(
        between < whole - 10.0 && between > whole / 2.0 + 10.0,
        "{between} of {whole}"
    );
    open.settle();
    assert!(first().0 < whole / 2.0);
    squares.set_goes(GoesLive::default());
    open.settle();
    assert_eq!(first().1, 1.0);
    streams.remove(1);
    let (wide, seen) = first();
    assert!(wide == whole && seen < 0.2, "{wide} and {seen}");
    open.settle();
    assert_eq!(first(), (whole, 1.0));
}

#[test]
fn a_card_that_comes_during_the_ring_says_where_it_is() {
    let games = RailRoom {
        live: true,
        people: 1,
        ..room("Games")
    };
    let open = Open::with(vec![]);
    let squares = Squares::get(&open.window);
    squares.set_goes(GoesLive {
        code: "GAMES".into(),
        stream: -1,
        on: true,
    });
    open.settle();
    assert_eq!(squares.get_card().width, 0.0, "it has no card yet");
    let rooms = vec![games];
    open.window.set_plan(home_plan!(rooms, 2));
    open.window.set_rooms(ModelRc::new(VecModel::from(rooms)));
    open.settle();
    assert_eq!(squares.get_card().width, open.piece("Open Games").size().width);
}

#[test]
fn the_neon_blinks_on_and_goes_out_little_by_little() {
    let open = Open::with(vec![room("Sofa")]);
    set_motion_preference(MotionPreference::NoPreference);
    let light = || {
        let edges = ElementHandle::find_by_element_type_name(&open.window, "EdgeLight");
        // From the top: the logo's, the room's and my face's.
        let mut edges: Vec<_> = edges.collect();
        edges.sort_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y));
        assert_eq!(edges.len(), 3);
        edges[1].computed_opacity()
    };
    // Every 30 ms, for a second.
    let seen = || -> Vec<f32> {
        (0..34)
            .map(|_| {
                mock_elapsed_time(Duration::from_millis(30));
                light()
            })
            .collect()
    };
    // Read before too, as when it's drawn: only then can it move.
    assert_eq!(light(), 0.0);
    open.window.set_open("SOFA".into());
    let on = seen();
    let bright = on.iter().position(|light| *light > 0.8).unwrap();
    let dark = bright + on[bright..].iter().position(|light| *light < 0.2).unwrap();
    assert!(
        on[dark..].iter().any(|light| *light > 0.9),
        "it comes back: {on:?}"
    );
    assert_eq!(on.last(), Some(&1.0));
    open.window.set_open("".into());
    let off = seen();
    assert!(off.is_sorted_by(|a, b| a >= b), "it never blinks out: {off:?}");
    assert_eq!(off.last(), Some(&0.0));
}

#[test]
fn whoever_asks_to_join_is_let_in_or_not_from_home() {
    let open = Open::with(vec![room("Sofa")]);
    assert!(open.there("Nothing new") && !open.there("Waiting for You"));
    let ask = HomeAsk {
        id: "7".into(),
        name: "Marina".into(),
        room: "Sofa".into(),
        ..Default::default()
    };
    open.window.set_asks(ModelRc::new(VecModel::from(vec![ask])));
    open.settle();
    assert!(open.there("Marina asks to join Sofa") && !open.there("Nothing new"));
    open.click(&open.piece("Let in Marina"));
    open.click(&open.piece("Decline Marina"));
    open.click(&open.piece("Enter a room code"));
    assert_eq!(*open.did.borrow(), ["let in 7", "decline 7", "enter a code"]);
    // The room takes nobody new for now.
    open.did.borrow_mut().clear();
    let shut = HomeAsk {
        shut: true,
        ..open.window.get_asks().row_data(0).unwrap()
    };
    open.window.get_asks().set_row_data(0, shut);
    open.settle();
    open.click(&open.piece("Let in Marina"));
    open.click(&open.piece("Decline Marina"));
    assert_eq!(*open.did.borrow(), ["decline 7"]);
}

#[test]
fn with_no_rooms_home_says_so() {
    let open = Open::with(vec![]);
    assert!(open.there("No Rooms") && !open.there("Rooms"));
    assert!(!open.there("Activity") && !open.there("Offline"));
    assert!(open.there("Create a room") && open.there("Enter a room code"));
}

#[test]
fn the_glow_of_the_room_im_in_is_made_as_big_as_its_shown() {
    let open = Open::with(vec![room("Sofa")]);
    open.window.set_open("SOFA".into());
    open.settle();
    let made = glow_around(None).width() as f32;
    let glows = open
        .piece("Sofa")
        .query_descendants()
        .match_inherits("Image")
        .find_all();
    let wide: Vec<_> = glows.iter().map(|glow| glow.size().width).collect();
    assert!(wide.contains(&made), "{made} in {wide:?}");
}

#[test]
fn it_all_grows_with_the_window() {
    let open = Open::with(vec![room("Games")]);
    let small = open.piece("Games").size().width;
    open.size(1920.0, 1080.0);
    let whole = open.piece("Games").size().width;
    assert!((whole / small - 1.2).abs() < 0.01, "{small} to {whole}");
}
