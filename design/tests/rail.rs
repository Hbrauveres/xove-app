//! What the bar on the left and Home do with the mouse, the keyboard and a screen reader. Nothing is drawn.
use i_slint_backend_testing::{ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc, SharedString, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{RailRoom, Roomed, lights_of_roomed};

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
fn what_doesnt_exist_yet_says_so_and_does_nothing() {
    let open = Open::with(vec![room("Games")]);
    for name in [
        "Create a room",
        "Notifications",
        "Buy me a coffee",
        "Admin",
        "Settings",
    ] {
        let piece = open.piece(name);
        assert_eq!(piece.accessible_description().unwrap(), "Soon", "{name}");
        open.click(&piece);
    }
    assert!(open.did.borrow().is_empty());
    open.window.set_admin(false);
    open.settle();
    assert!(!open.there("Admin"));
    open.window.set_can_create(true);
    open.settle();
    assert_eq!(open.piece("Create a room").accessible_description().unwrap(), "");
    open.click(&open.piece("Create a room"));
    assert_eq!(*open.did.borrow(), ["create"]);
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
fn my_face_has_the_way_out() {
    let open = Open::with(vec![]);
    open.click(&open.piece("Hugo"));
    assert!(open.there("Profile") && open.there("Sign out…"));
    open.click(&open.piece("Sign out…"));
    assert_eq!(*open.did.borrow(), ["sign out"]);
}

#[test]
fn only_the_rooms_scroll_and_the_keyboard_reaches_them_all() {
    let names: Vec<String> = (10..40).map(|number| format!("{number} room")).collect();
    let open = Open::with(names.iter().map(|name| room(name)).collect());
    let fixed = ["Home", "Create a room", "Notifications", "Hugo"].map(|name| (name, open.top(name)));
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
            at > open.top("Home") && at < open.top("Create a room"),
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

#[test]
fn home_shows_all_my_rooms_or_only_some() {
    let mine = RailRoom {
        mine: true,
        people: 1,
        ..room("Sofa")
    };
    let open = Open::with(vec![
        mine,
        RailRoom {
            people: 3,
            ..room("Games")
        },
    ]);
    let shown = || ["Enter Sofa", "Enter Games"].map(|name| open.all(name).len());
    assert_eq!(shown(), [1, 1]);
    let who = |name| open.piece(name).accessible_description().unwrap();
    assert_eq!(who("Enter Sofa"), "1 person is here");
    assert_eq!(who("Enter Games"), "3 people are here");
    open.click(&open.piece("My rooms"));
    assert_eq!(shown(), [1, 0]);
    open.click(&open.piece("Invited"));
    assert_eq!(shown(), [0, 1]);
    open.click(&open.piece("Enter Games"));
    assert_eq!(*open.did.borrow(), ["enter GAMES"]);
}

#[test]
fn the_whole_card_opens_its_room_also_by_the_keyboard() {
    let open = Open::with(vec![room("Games"), room("Sofa")]);
    open.window.set_open("SOFA".into());
    open.settle();
    // Its corner, and its far end.
    let card = open.piece("Enter Games");
    let (at, size) = (card.absolute_position(), card.size());
    assert!(size.width > 1000.0);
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
fn choosing_only_some_with_none_of_them_says_so() {
    let open = Open::with(vec![room("Games")]);
    open.click(&open.piece("My rooms"));
    assert!(open.there("Rooms you create appear here."));
    open.click(&open.piece("Invited"));
    assert!(!open.there("Rooms you are invited to appear here."));
}

#[test]
fn with_no_rooms_home_says_so() {
    let open = Open::with(vec![]);
    assert!(open.there("No rooms") && !open.there("Live now"));
    assert_eq!(open.all("Create a room").len(), 2, "in the bar and on Home");
}

#[test]
fn it_all_grows_with_the_window() {
    let open = Open::with(vec![room("Games")]);
    let small = open.piece("Games").size().width;
    open.size(1920.0, 1080.0);
    let whole = open.piece("Games").size().width;
    assert!((whole / small - 1.2).abs() < 0.01, "{small} to {whole}");
}
