//! What a person does on the bar and on Home, from one end to the other: many rooms, long names, only the keyboard.
use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference,
};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, Model, ModelRc, SharedString, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use xove_design::{
    HomeAsk, HomeEvent, HomePart, HomePlan, HomeSpot, RailRoom, RoomFace, Roomed, home_plan,
    lights_of_roomed, names_of_roomed,
};

/// As long as a name can be.
const LONG: &str = "Família Gonçalves de Assunção 🎮";

struct Open {
    window: Roomed,
    rooms: Rc<VecModel<RailRoom>>,
    did: Rc<RefCell<Vec<String>>>,
}

fn room(name: &str, people: i32, live: bool) -> RailRoom {
    RailRoom {
        code: name.to_uppercase().into(),
        name: name.into(),
        letters: name.chars().take(2).collect::<String>().into(),
        people,
        live,
        ..Default::default()
    }
}

fn ask(id: &str, name: &str, room: &str) -> HomeAsk {
    HomeAsk {
        id: id.into(),
        name: name.into(),
        room: room.into(),
        ..Default::default()
    }
}

fn event(name: &str, live: bool, room: &str, when: &str) -> HomeEvent {
    HomeEvent {
        id: format!("{name} {room} {when}").into(),
        name: name.into(),
        live,
        room: room.into(),
        when: when.into(),
        ..Default::default()
    }
}

fn numbered(count: usize) -> Vec<RailRoom> {
    (0..count)
        .map(|at| room(&format!("{at:02} room"), 0, false))
        .collect()
}

impl Open {
    fn with(rooms: Vec<RailRoom>) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(MotionPreference::Reduced);
        let window = Roomed::new().unwrap();
        lights_of_roomed(&window);
        names_of_roomed(&window);
        window.set_plan(home_plan!(rooms, 1));
        let rooms = Rc::new(VecModel::from(rooms));
        window.set_rooms(ModelRc::from(rooms.clone()));
        let did: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = did.clone();
        window.on_did(move |what| log.borrow_mut().push(what.into()));
        window.show().unwrap();
        let open = Self { window, rooms, did };
        open.send(WindowEvent::WindowActiveChanged(true));
        open.size(1280.0, 720.0);
        open
    }

    fn send(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
        self.settle();
    }

    fn settle(&self) {
        (0..16).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
    }

    fn size(&self, width: f32, height: f32) {
        let size = LogicalSize::new(width, height);
        self.window.window().set_size(size);
        self.send(WindowEvent::Resized { size });
    }

    fn plan(&self) {
        let rooms: Vec<_> = self.rooms.iter().collect();
        self.window
            .set_plan(home_plan!(rooms, self.window.get_plan().turn + 1));
    }

    fn key(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.send(WindowEvent::KeyPressed { text: text.clone() });
        self.send(WindowEvent::KeyReleased { text });
    }

    fn piece(&self, name: &str) -> ElementHandle {
        let mut all: Vec<_> = ElementHandle::find_by_accessible_label(&self.window, name).collect();
        all.sort_by(|a, b| a.absolute_position().x.total_cmp(&b.absolute_position().x));
        assert!(!all.is_empty(), "nothing is named {name}");
        all.remove(0)
    }

    fn kind(&self, kind: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_element_type_name(&self.window, kind).collect()
    }

    fn point(&self, name: &str) -> LogicalPosition {
        let [left, top, right, bottom] = sides(&self.piece(name));
        let position = LogicalPosition::new((left + right) / 2.0, (top + bottom) / 2.0);
        self.send(WindowEvent::PointerMoved { position });
        position
    }

    fn click(&self, name: &str) {
        let position = self.point(name);
        let button = PointerEventButton::Left;
        self.send(WindowEvent::PointerPressed { position, button });
        self.send(WindowEvent::PointerReleased { position, button });
    }

    fn asks(&self, asks: Vec<HomeAsk>) -> Rc<VecModel<HomeAsk>> {
        let asks = Rc::new(VecModel::from(asks));
        self.window.set_asks(ModelRc::from(asks.clone()));
        self.settle();
        asks
    }

    fn earlier(&self, events: Vec<HomeEvent>) -> Rc<VecModel<HomeEvent>> {
        let events = Rc::new(VecModel::from(events));
        self.window.set_earlier(ModelRc::from(events.clone()));
        self.settle();
        events
    }

    fn says(&self, name: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, name)
            .next()
            .is_some()
    }

    fn hint_middle(&self) -> f32 {
        let [_, top, _, bottom] = sides(&self.kind("RailHint")[0]);
        (top + bottom) / 2.0
    }
}

/// Left, top, right and bottom.
fn sides(piece: &ElementHandle) -> [f32; 4] {
    let (at, size) = (piece.absolute_position(), piece.size());
    [at.x, at.y, at.x + size.width, at.y + size.height]
}

fn middle(piece: &ElementHandle) -> f32 {
    let [_, top, _, bottom] = sides(piece);
    (top + bottom) / 2.0
}

#[test]
fn the_keyboard_goes_through_homes_cards_from_the_top_to_the_bottom() {
    let open = Open::with(vec![
        room("Empty favorite", 0, false),
        room("With people", 2, false),
        room("With a stream", 1, true),
    ]);
    open.click("Enter a room code");
    open.did.borrow_mut().clear();
    for _ in 0..3 {
        open.key(Key::Tab);
        open.key(Key::Return);
    }
    assert_eq!(
        *open.did.borrow(),
        ["enter WITH A STREAM", "enter WITH PEOPLE", "enter EMPTY FAVORITE"]
    );
}

#[test]
fn the_keyboard_reaches_every_card_of_forty_and_each_comes_whole_into_sight() {
    let open = Open::with(numbered(40));
    open.click("Enter a room code");
    for at in 0..40 {
        open.key(Key::Tab);
        open.key(Key::Return);
        let name = format!("Open {at:02} room");
        let [_, top, _, bottom] = sides(&open.piece(&name));
        assert!(top >= 55.0 && bottom <= 720.5, "{name}: {top} to {bottom}");
        assert_eq!(*open.did.borrow().last().unwrap(), format!("enter {at:02} ROOM"));
    }
}

#[test]
fn the_name_beside_the_bar_is_level_with_the_room_the_keyboard_is_on() {
    let open = Open::with(numbered(40));
    open.click("Home");
    for at in 0..40 {
        open.key(Key::Tab);
        let name = format!("{at:02} room");
        assert_eq!(open.window.get_hint(), name);
        let (hint, room) = (open.hint_middle(), middle(&open.piece(&name)));
        assert!(
            (hint - room).abs() < 2.0,
            "{name}: the name at {hint}, the room at {room}"
        );
    }
}

#[test]
fn the_name_beside_the_bar_is_of_the_room_under_the_mouse_after_the_wheel() {
    let open = Open::with(numbered(40));
    let position = open.point("03 room");
    assert_eq!(open.window.get_hint(), "03 room");
    open.send(WindowEvent::PointerScrolled {
        position,
        delta_x: 0.0,
        delta_y: -90.0,
    });
    let hint = open.window.get_hint();
    if !hint.is_empty() {
        let [_, top, _, bottom] = sides(&open.piece(&hint));
        assert!(
            position.y >= top && position.y <= bottom,
            "it says {hint}, which is at {top} to {bottom}, and the mouse at {}",
            position.y
        );
        assert!(
            (open.hint_middle() - middle(&open.piece(&hint))).abs() < 2.0,
            "{hint}"
        );
    }
}

#[test]
fn the_name_beside_the_bar_goes_when_its_room_moves_away_from_the_mouse() {
    let open = Open::with(numbered(5));
    let position = open.point("04 room");
    let mouse = position.y;
    // As the app does.
    let shown = open.window.as_weak();
    open.window.on_bar_settled(move || {
        let moved = WindowEvent::PointerMoved { position };
        shown.unwrap().window().dispatch_event(moved);
    });
    assert_eq!(open.window.get_hint(), "04 room");
    let moved = open.rooms.remove(4);
    open.rooms.insert(0, moved);
    open.settle();
    let [_, top, _, bottom] = sides(&open.piece("03 room"));
    assert!(top <= mouse && mouse <= bottom, "{mouse}: {top} to {bottom}");
    assert_eq!(open.window.get_hint(), "03 room", "it's under the mouse now");
    assert!((open.hint_middle() - middle(&open.piece("03 room"))).abs() < 2.0);
}

#[test]
fn the_name_beside_the_bar_stays_when_another_room_comes() {
    let open = Open::with(numbered(5));
    open.point("01 room");
    open.rooms.push(room("New", 0, false));
    open.settle();
    assert_eq!(open.window.get_hint(), "01 room", "the mouse never left it");
}

#[test]
fn a_long_name_stays_inside_the_activity_box() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    open.asks(vec![
        ask("1", LONG, LONG),
        ask("2", "Bia", LONG),
        ask("3", LONG, "Sofa"),
    ]);
    open.earlier(vec![
        event(LONG, true, LONG, "2 hours ago"),
        event("Bia", false, LONG, "Yesterday"),
        event(LONG, true, "Sofa", "Friday"),
    ]);
    for size in [[1280.0, 720.0], [1920.0, 1080.0]] {
        open.size(size[0], size[1]);
        let whole = sides(&open.piece("Activity"));
        for words in open.kind("Words") {
            let [left, _, right, _] = sides(&words);
            if left >= whole[0] && left < whole[2] {
                assert!(
                    right <= whole[2] - 1.0,
                    "{size:?}: to {right}, and the box to {}",
                    whole[2]
                );
            }
        }
    }
}

#[test]
fn the_words_between_two_names_are_whole() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    open.asks(vec![ask("1", "Alexandre", "Sofa")]);
    let short = said_wide(&open);
    open.asks(vec![ask("1", "Alexandre Magalhães", "Friday games")]);
    let long = said_wide(&open);
    assert!(
        (short - long).abs() < 1.0,
        "asks to join: {short} wide, and {long}"
    );
}

#[test]
fn what_happened_says_who_did_what_in_which_room_and_when() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    assert!(open.says("Nothing new") && !open.says("Earlier"));
    open.earlier(vec![
        event("Nina", true, "Racing", "2 hours ago"),
        event("Davi", false, "Diving", "Yesterday"),
    ]);
    assert!(open.says("Earlier") && !open.says("Nothing new") && !open.says("Waiting for You"));
    let nina = middle(&open.piece("Nina was live in Racing, 2 hours ago"));
    let davi = middle(&open.piece("Davi joined Diving, Yesterday"));
    assert!(nina < davi);
}

#[test]
fn nothing_new_is_said_only_once_its_known() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    open.window.set_earlier_loading(true);
    mock_elapsed_time(Duration::from_millis(100));
    assert!(
        !open.says("Nothing new") && !open.says("Loading"),
        "it may come soon"
    );
    open.settle();
    assert!(!open.says("Nothing new") && open.says("Loading"));
    open.window.set_earlier_loading(false);
    open.settle();
    assert!(open.says("Nothing new") && !open.says("Loading"));
}

#[test]
fn something_that_just_happened_pushes_the_others_little_by_little() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    let events = open.earlier(vec![event("Nina", true, "Sofa", "2 hours ago")]);
    let nina = || middle(&open.piece("Nina was live in Sofa, 2 hours ago"));
    let before = nina();
    set_motion_preference(MotionPreference::NoPreference);
    events.insert(0, event("Bia", true, "Sofa", "Just now"));
    mock_elapsed_time(Duration::from_millis(1));
    let bia = open.piece("Bia was live in Sofa, Just now");
    assert!((nina() - before).abs() < 10.0 && bia.computed_opacity() < 0.5);
    open.settle();
    assert!(nina() - before > 30.0 && bia.computed_opacity() > 0.9);
    let gone = HomeEvent {
        leaves: true,
        ..events.row_data(0).unwrap()
    };
    events.set_row_data(0, gone);
    open.settle();
    assert!(open.piece("Bia was live in Sofa, Just now").computed_opacity() < 0.1);
    events.remove(0);
    mock_elapsed_time(Duration::from_millis(1));
    assert!(nina() - before > 30.0, "it goes up little by little");
    open.settle();
    assert!((nina() - before).abs() < 1.0);
}

#[test]
fn what_happened_goes_down_little_by_little_when_someone_asks_to_join() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    open.earlier(vec![event("Nina", true, "Sofa", "2 hours ago")]);
    let asks = open.asks(vec![]);
    let nina = || middle(&open.piece("Nina was live in Sofa, 2 hours ago"));
    let before = nina();
    set_motion_preference(MotionPreference::NoPreference);
    asks.push(ask("1", "Leo", "Sofa"));
    mock_elapsed_time(Duration::from_millis(1));
    assert!((nina() - before).abs() < 15.0, "{before} {}", nina());
    open.settle();
    assert!(nina() - before > 60.0 && open.says("Waiting for You"));
    asks.remove(0);
    mock_elapsed_time(Duration::from_millis(1));
    assert!(nina() - before > 45.0);
    open.settle();
    assert!((nina() - before).abs() < 1.0 && !open.says("Waiting for You"));
}

#[test]
fn only_what_happened_scrolls_and_its_end_is_said() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    assert!(open.window.get_near_end(), "there's nothing under it");
    let name = |at: usize| format!("P{at}");
    let events = open.earlier(
        (0..40)
            .map(|at| event(&name(at), false, "Sofa", "Friday"))
            .collect(),
    );
    assert!(!open.window.get_near_end());
    let [card, title] = ["Open Sofa", "Activity"].map(|name| sides(&open.piece(name)));
    assert!(open.says("P0 joined Sofa, Friday"));
    let scroll = |by: f32| {
        open.send(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(title[0] + 60.0, 400.0),
            delta_x: 0.0,
            delta_y: by,
        });
    };
    scroll(-9000.0);
    assert!(open.window.get_near_end());
    assert_eq!(
        [card, title],
        ["Open Sofa", "Activity"].map(|name| sides(&open.piece(name)))
    );
    let last = sides(&open.piece("P39 joined Sofa, Friday"));
    assert!(last[1] > title[1] && last[3] < title[3], "{last:?} in {title:?}");
    assert!(!open.says("P0 joined Sofa, Friday"), "it's out of sight");
    // What's left is in sight when most of it goes.
    while events.row_count() > 3 {
        events.remove(3);
    }
    open.settle();
    let left = sides(&open.piece("P2 joined Sofa, Friday"));
    assert!(left[1] > title[1] && left[3] < title[3], "{left:?} in {title:?}");
}

/// Where each piece of words of a `Said` begins and ends: who, what and where.
fn pieces_of(open: &Open, said: usize) -> Vec<[f32; 4]> {
    let words = open.kind("Said")[said]
        .query_descendants()
        .match_inherits("Words")
        .find_all();
    let mut words: Vec<_> = words.iter().map(sides).collect();
    words.sort_by(|a, b| a[0].total_cmp(&b[0]));
    words
}

#[test]
fn what_comes_after_a_name_is_as_close_when_the_name_is_cut() {
    const NAME: &str = "Maximiliana Aparecida dos Santos";
    let open = Open::with(vec![room("Sofa", 0, false)]);
    for size in [[1280.0, 720.0], [1920.0, 1080.0]] {
        open.size(size[0], size[1]);
        // Where the words begin after each way to cut it, as if that were the whole name.
        open.asks(vec![]);
        let cut = |letters: usize| format!("{}…", &NAME[..letters]);
        let begins = |said: usize| pieces_of(&open, said)[1][0];
        let mut after = Vec::new();
        // As many at a time as are in sight.
        for from in [1, 11, 21] {
            let some = (from..from + 10).map(|letters| event(&cut(letters), false, "S", "Friday"));
            open.earlier(some.collect());
            after.extend((0..10).map(begins));
        }
        for room in ["Sofa", "Movies", "Friday games", NAME] {
            open.asks(vec![ask("1", NAME, room)]);
            open.earlier(vec![
                event(NAME, true, room, "Friday"),
                event(NAME, false, room, "Friday"),
            ]);
            for said in 0..3 {
                let at = begins(said);
                let near = after.iter().any(|after| (at - after).abs() < 1.0);
                assert!(near, "{size:?} {room} {said}: {at} in {after:?}");
                let [who, did, place] = pieces_of(&open, said)[..] else {
                    panic!("who, what and where")
                };
                let gaps = [did[0] - who[2], place[0] - did[2]];
                assert!((gaps[0] - gaps[1]).abs() < 1.0, "{gaps:?}");
            }
        }
    }
}

/// How wide "asks to join" is.
fn said_wide(open: &Open) -> f32 {
    let said = &open.kind("Said")[0];
    let [left, _, right, _] = sides(said);
    let row = middle(said);
    let mut words: Vec<_> = open
        .kind("Words")
        .iter()
        .map(sides)
        .filter(|[x, top, _, bottom]| *x >= left && *x <= right && *top < row && *bottom > row)
        .collect();
    words.sort_by(|a, b| a[0].total_cmp(&b[0]));
    words[1][2] - words[1][0]
}

#[test]
fn many_faces_and_long_names_never_meet_on_a_card() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    for size in [[1280.0, 720.0], [1920.0, 1080.0]] {
        open.size(size[0], size[1]);
        for (people, live) in [
            (1, true),
            (5, true),
            (6, true),
            (20, true),
            (1, false),
            (6, false),
            (20, false),
        ] {
            open.rooms.set_vec(vec![RailRoom {
                faces: ModelRc::new(VecModel::from(vec![RoomFace::default(); people as usize])),
                ..room(LONG, people, live)
            }]);
            open.plan();
            open.settle();
            let case = format!("{size:?}, {people} people, live: {live}");
            let whole = sides(&open.piece(&format!("Open {LONG}")));
            let inside = |kind: &str| -> Vec<[f32; 4]> {
                let within = |at: &[f32; 4]| {
                    at[0] >= whole[0] && at[0] < whole[2] && at[1] >= whole[1] && at[3] <= whole[3]
                };
                open.kind(kind).iter().map(sides).filter(within).collect()
            };
            let faces = inside("Initials");
            let first = faces.iter().map(|face| face[0]).fold(whole[2], f32::min);
            assert!(
                !faces.is_empty() && faces.iter().all(|face| face[2] <= whole[2]),
                "{case}: {faces:?}"
            );
            let long: Vec<_> = inside("Words")
                .into_iter()
                .filter(|words| words[2] - words[0] > 40.0)
                .collect();
            assert!(!long.is_empty(), "{case}");
            for words in long {
                assert!(words[2] <= first + 0.5, "{case}: {words:?} and {first}");
            }
        }
    }
}

fn face(name: &str) -> RoomFace {
    RoomFace {
        code: name.into(),
        name: name.into(),
        ..Default::default()
    }
}

#[test]
fn pointing_at_a_face_says_whose_it_is() {
    let words = "A line as long as what a room is for can be, which a narrow card has no place to show whole";
    let open = Open::with(vec![RailRoom {
        faces: ModelRc::new(VecModel::from(vec![face("Ana"), face("Bia")])),
        about: words.into(),
        ..room(LONG, 6, true)
    }]);
    let card = sides(&open.piece(&format!("Open {LONG}")));
    let of_the_card = |one: &ElementHandle| {
        let at = sides(one);
        at[0] >= card[0] && at[2] <= card[2] && at[1] >= card[1] && at[3] <= card[3]
    };
    let faces: Vec<_> = open
        .kind("Initials")
        .into_iter()
        .filter(of_the_card)
        .map(|one| sides(&one))
        .collect();
    assert_eq!(faces.len(), 2);
    let says = |x: f32, y: f32| {
        let position = LogicalPosition::new(x, y);
        open.send(WindowEvent::PointerMoved { position });
        open.settle();
        open.window.get_hinted().to_string()
    };
    for (at, name) in faces.iter().zip(["Ana", "Bia"]) {
        // Not the edge that the next one is over.
        assert_eq!(says(at[0] + 4.0, (at[1] + at[3]) / 2.0), name);
    }
    assert_eq!(says(card[0] + 200.0, card[1] + 40.0), "", "its streams");
}

#[test]
fn a_face_that_comes_pushes_the_others_little_by_little() {
    let faces = Rc::new(VecModel::from(vec![face("Ana"), face("Bia")]));
    let open = Open::with(vec![RailRoom {
        faces: ModelRc::from(faces.clone()),
        ..room("Sofa", 2, false)
    }]);
    let card = sides(&open.piece("Open Sofa"));
    let first = || {
        let all = open.kind("Initials").into_iter().map(|one| sides(&one));
        all.filter(|at| at[0] > card[0] && at[2] < card[2] && at[1] > card[1] && at[3] < card[3])
            .map(|at| at[0])
            .fold(card[2], f32::min)
    };
    let before = first();
    set_motion_preference(MotionPreference::NoPreference);
    faces.push(face("Leo"));
    mock_elapsed_time(Duration::from_millis(1));
    assert!((first() - before).abs() < 4.0, "{before} to {}", first());
    open.settle();
    assert!(first() < before - 10.0, "{before} to {}", first());
}

#[test]
fn the_keyboard_goes_on_to_the_next_one_who_asks_after_an_answer() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    let asks = open.asks(vec![ask("1", "Ana", "Sofa"), ask("2", "Bia", "Sofa")]);
    open.click("Enter a room code");
    open.did.borrow_mut().clear();
    // "Decline" is the first of the two.
    open.key(Key::Tab);
    open.key(Key::Tab);
    open.key(Key::Return);
    assert_eq!(*open.did.borrow(), ["let in 1"]);
    asks.remove(0);
    open.settle();
    open.key(Key::Return);
    open.key(Key::Tab);
    open.key(Key::Return);
    let did = open.did.borrow();
    assert!(did.last().unwrap().ends_with(" 2"), "{did:?}");
}

#[test]
fn an_enter_meant_for_who_someone_else_answered_answers_nobody() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    let asks = open.asks(vec![ask("1", "Ana", "Sofa"), ask("2", "Bia", "Sofa")]);
    open.click("Enter a room code");
    open.did.borrow_mut().clear();
    open.key(Key::Tab);
    asks.remove(0);
    open.settle();
    open.key(Key::Return);
    open.key(" ");
    assert!(open.did.borrow().is_empty(), "{:?}", open.did.borrow());
    // It waits right there: the answers are the next thing.
    open.key(Key::Tab);
    open.key(Key::Return);
    assert_eq!(*open.did.borrow(), ["decline 2"]);
}

#[test]
fn an_answer_that_wasnt_taken_is_no_longer_mine() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    let asks = open.asks(vec![ask("1", "Ana", "Sofa"), ask("2", "Bia", "Sofa")]);
    open.click("Enter a room code");
    open.key(Key::Tab);
    open.key(Key::Return);
    for answering in [true, false] {
        let row = asks.row_data(0).unwrap();
        asks.set_row_data(0, HomeAsk { answering, ..row });
        open.settle();
    }
    open.did.borrow_mut().clear();
    asks.remove(0);
    open.settle();
    open.key(Key::Return);
    assert!(open.did.borrow().is_empty(), "{:?}", open.did.borrow());
}

fn nobody_is_left(mine: bool) {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    let asks = open.asks(vec![ask("1", "Ana", "Sofa")]);
    open.click("Enter a room code");
    open.key(Key::Tab);
    if mine {
        open.key(Key::Return);
    }
    open.did.borrow_mut().clear();
    asks.remove(0);
    open.settle();
    open.key(Key::Return);
    assert!(open.did.borrow().is_empty(), "{:?}", open.did.borrow());
    open.key(Key::Tab);
    open.key(Key::Return);
    assert_eq!(*open.did.borrow(), ["enter SOFA"], "the first card is next");
}

#[test]
fn after_my_last_answer_the_keyboard_waits_beside_the_cards() {
    nobody_is_left(true);
}

#[test]
fn when_someone_else_gives_the_last_answer_the_keyboard_waits_beside_the_cards() {
    nobody_is_left(false);
}

#[test]
fn a_new_room_fades_in_on_the_bar_and_on_home() {
    let open = Open::with(numbered(3));
    set_motion_preference(MotionPreference::NoPreference);
    open.rooms.push(room("New", 0, false));
    open.plan();
    mock_elapsed_time(Duration::from_millis(1));
    for name in ["New", "Open New"] {
        let seen = open.piece(name).computed_opacity();
        assert!(seen < 0.5, "{name}: {seen}");
    }
}

#[test]
fn who_was_answered_leaves_little_by_little() {
    let open = Open::with(vec![room("Sofa", 0, false)]);
    let asks = open.asks(vec![ask("1", "Ana", "Sofa"), ask("2", "Bia", "Sofa")]);
    set_motion_preference(MotionPreference::NoPreference);
    let top = || open.piece("Bia asks to join Sofa").absolute_position().y;
    let before = top();
    asks.remove(0);
    mock_elapsed_time(Duration::from_millis(1));
    assert!((top() - before).abs() < 10.0, "{before} to {}", top());
}

#[test]
fn a_held_enter_opens_a_room_once() {
    let open = Open::with(numbered(2));
    open.click("Home");
    open.did.borrow_mut().clear();
    open.key(Key::Tab);
    let text: SharedString = Key::Return.into();
    open.send(WindowEvent::KeyPressed { text: text.clone() });
    for _ in 0..5 {
        open.send(WindowEvent::KeyPressRepeated { text: text.clone() });
    }
    open.send(WindowEvent::KeyReleased { text });
    assert_eq!(*open.did.borrow(), ["open 00 ROOM"]);
}

#[test]
fn escape_closes_the_menu_of_the_plus_and_the_keyboard_is_back_on_it() {
    let open = Open::with(vec![]);
    open.click("Home");
    open.did.borrow_mut().clear();
    open.key(Key::Tab);
    open.key(Key::Return);
    let there = || {
        ElementHandle::find_by_accessible_label(&open.window, "Create a room")
            .any(|one| one.accessible_role() == Some(AccessibleRole::ListItem))
    };
    assert!(there());
    open.key(Key::Escape);
    assert!(!there());
    open.key(Key::Return);
    assert!(there(), "Enter opens it again");
    open.key(Key::DownArrow);
    open.key(Key::Return);
    assert_eq!(*open.did.borrow(), ["enter"]);
}

#[test]
fn forty_rooms_leave_the_rest_of_the_bar_where_it_was() {
    let names = [
        "Home",
        "Add a room",
        "Notifications",
        "Buy me a coffee",
        "Administration",
        "Settings",
        "Hugo",
    ];
    let open = Open::with(numbered(40));
    for size in [[1280.0, 720.0], [1920.0, 1080.0]] {
        open.size(size[0], size[1]);
        let mut last = 0.0;
        for name in names {
            let [_, top, _, bottom] = sides(&open.piece(name));
            assert!(
                top >= last && bottom <= size[1],
                "{size:?} {name}: {top} to {bottom}, after {last}"
            );
            last = bottom;
        }
    }
}
