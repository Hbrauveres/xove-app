//! The multi-view I chose: going back to it, changing it, and taking a change back.
use super::*;

const PEOPLE: [&str; 5] = ["BIA", "LEO", "RAFA", "GIL", "NINA"];
const FIVE: &str = "BIA screen,LEO screen,RAFA screen,GIL screen,NINA camera";
/// From one stream: mine, or everyone's when I chose none.
const MANY: &str = "Multiview";
/// Pressed again, with some left in the row.
const ALL: &str = "Show all streams";

fn five() -> Watched {
    let room = Watched::new();
    room.show(&now(FIVE, &PEOPLE));
    // Windows gives it to a window that's opened.
    room.window.invoke_takes_the_keyboard();
    room
}

/// Bia is alone on the stage, and she, Rafa and Nina are my multi-view.
fn chosen() -> Watched {
    let room = five();
    for one in ["Watch Rafa's screen", "Watch Nina's camera"] {
        drop_on_stage(&room, one);
    }
    press(&room.window, "One stream");
    settle();
    assert_eq!(big(&room), ["BIA screen"]);
    room
}

fn drop_on_stage(room: &Watched, what: &str) {
    drag(&room.window, what, [700.0, 300.0]);
    settle();
}

fn brings_all(room: &Watched) -> bool {
    Watching::get(&room.window).get_next_is_all()
}

fn presses(room: &Watched, what: &str) {
    point_at(&room.window, what);
    press(&room.window, what);
    settle();
}

/// What plays big, in its order on the stage.
fn stage(room: &Watched) -> Vec<String> {
    let rows = Watching::get(&room.window).get_big();
    let mut rows: Vec<_> = rows.iter().filter(|row| !row.leaves).collect();
    rows.sort_by_key(|row| row.place);
    rows.into_iter().map(|row| row.id.into()).collect()
}

fn keys(room: &Watched, with: &[slint::platform::Key], letter: &str) {
    let window = room.window.window();
    let with: Vec<SharedString> = with.iter().map(|key| (*key).into()).collect();
    for text in with.iter().cloned() {
        window.dispatch_event(WindowEvent::KeyPressed { text });
    }
    window.dispatch_event(WindowEvent::KeyPressed { text: letter.into() });
    window.dispatch_event(WindowEvent::KeyReleased { text: letter.into() });
    for text in with {
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }
    settle();
}

fn undo(room: &Watched) {
    keys(room, &[slint::platform::Key::Control], "z");
}

fn redo(room: &Watched) {
    keys(
        room,
        &[slint::platform::Key::Control, slint::platform::Key::Shift],
        "Z",
    );
}

fn click(room: &Watched, what: &str) {
    let [x, y, wide, tall] = place(&room.window, what);
    let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 3.0);
    let button = PointerEventButton::Left;
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
}

#[test]
fn a_click_on_one_of_many_watches_it_alone_and_the_button_brings_mine_back() {
    let room = chosen();
    presses(&room, MANY);
    assert_eq!(stage(&room), ["BIA screen", "RAFA screen", "NINA camera"]);
    click(&room, "Rafa's screen");
    assert_eq!(stage(&room), ["RAFA screen"]);
    press(&room.window, "Watch Gil's screen");
    settle();
    presses(&room, MANY);
    assert_eq!(stage(&room), ["BIA screen", "RAFA screen", "NINA camera"]);
    presses(&room, ALL);
    assert_eq!(stage(&room).len(), 5, "pressed again, everyone");
}

#[test]
fn dropped_on_one_thats_alone_its_those_two_and_both_ways_of_undoing_work() {
    let room = chosen();
    drop_on_stage(&room, "Watch Nina's camera");
    assert_eq!(stage(&room), ["BIA screen", "NINA camera"], "and not Rafa's too");
    undo(&room);
    assert_eq!(stage(&room), ["BIA screen"]);
    redo(&room);
    assert_eq!(stage(&room), ["BIA screen", "NINA camera"]);
    undo(&room);
    keys(&room, &[slint::platform::Key::Control], "y");
    assert_eq!(stage(&room), ["BIA screen", "NINA camera"]);
    undo(&room);
    presses(&room, MANY);
    assert_eq!(
        stage(&room),
        ["BIA screen", "RAFA screen", "NINA camera"],
        "mine is as it was"
    );
}

#[test]
fn a_letter_alone_and_with_the_wrong_keys_is_no_undo() {
    let room = chosen();
    drop_on_stage(&room, "Watch Gil's screen");
    for with in [
        &[][..],
        &[slint::platform::Key::Control, slint::platform::Key::Alt],
    ] {
        keys(&room, with, "z");
        assert_eq!(stage(&room).len(), 2);
    }
    room.show(&now(FIVE, &PEOPLE));
    undo(&room);
    assert_eq!(stage(&room).len(), 1, "news change nothing about it");
}

#[test]
fn undo_waits_for_a_menu_to_close() {
    let room = chosen();
    drop_on_stage(&room, "Watch Gil's screen");
    press(&room.window, "Stream settings");
    settle();
    undo(&room);
    assert_eq!(stage(&room).len(), 2);
    keys(&room, &[], &SharedString::from(slint::platform::Key::Escape));
    undo(&room);
    assert_eq!(stage(&room).len(), 1);
}

#[test]
fn the_mark_is_on_mine_and_takes_one_out() {
    let room = chosen();
    let marks = |room: &Watched| {
        ["Rafa's screen", "Nina's camera", "Leo's screen", "Gil's screen"]
            .map(|one| room.says(&format!("Take {one} out of multiview")))
    };
    away(&room.window);
    assert_eq!(marks(&room), [true, true, false, false]);
    presses(&room, "Take Rafa's screen out of multiview");
    assert_eq!(
        (stage(&room), marks(&room)),
        (vec!["BIA screen".into()], [false, true, false, false])
    );
    presses(&room, "Take Nina's camera out of multiview");
    assert_eq!(marks(&room), [false; 4]);
    assert!(brings_all(&room), "there's nothing of mine");
    undo(&room);
    assert_eq!(marks(&room), [false, true, false, false]);
    // Side by side, what's in the row isn't in it.
    presses(&room, MANY);
    let small = Watching::get(&room.window).get_small();
    assert!(small.iter().all(|row| row.marked.is_empty()));
}

#[test]
fn the_button_of_a_small_one_begins_a_new_one_beside_a_stranger() {
    let room = chosen();
    presses(&room, "Watch Gil's screen");
    point_at(&room.window, "Watch Leo's screen");
    presses(&room, "Watch Leo's screen side by side with the stage");
    assert_eq!(stage(&room), ["GIL screen", "LEO screen"]);
}

#[test]
fn beside_one_of_mine_all_of_mine_shows_with_it() {
    let room = chosen();
    point_at(&room.window, "Watch Gil's screen");
    presses(&room, "Add Gil's screen to multiview");
    assert_eq!(
        stage(&room),
        ["BIA screen", "RAFA screen", "NINA camera", "GIL screen"]
    );
}

#[test]
fn the_mouse_on_the_button_shows_who_goes_where_and_they_go_there() {
    let room = chosen();
    let shows = |what: &str| {
        let piece = ElementHandle::find_by_accessible_label(&room.window, what).next();
        piece.is_some_and(|piece| piece.computed_opacity() > 0.9)
    };
    let names = ["Bia", "Rafa", "Nina"].map(|name| format!("{name} goes here"));
    for button in [MANY, ALL] {
        assert!(!shows(&names[0]));
        point_at(&room.window, button);
        settle();
        settle();
        assert!(names.iter().all(|name| shows(name)), "{button}");
        assert_eq!(shows("Gil goes here"), button == ALL);
        let said = names.clone().map(|name| place(&room.window, &name));
        press(&room.window, button);
        settle();
        away(&room.window);
        settle();
        let went = ["Bia's screen", "Rafa's screen", "Nina's camera"].map(|what| place(&room.window, what));
        for (said, went) in said.iter().zip(went) {
            let off = said.iter().zip(went).map(|(one, other)| (one - other).abs());
            assert!(off.fold(0.0, f32::max) < 1.0, "{button}: {said:?} said, {went:?}");
        }
    }
    point_at(&room.window, MANY);
    settle();
    settle();
    assert!(!room.says("Bia goes here"), "a press would do nothing");
}

#[test]
fn it_only_passes_over_the_button_and_nothing_shows() {
    let room = chosen();
    let [x, y, wide, tall] = place(&room.window, MANY);
    let position = slint::LogicalPosition::new(x + wide / 2.0, y + tall / 2.0);
    room.window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
    assert!(!Watching::get(&room.window).get_next_shows());
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
    assert!(Watching::get(&room.window).get_next_shows());
    away(&room.window);
    assert!(!Watching::get(&room.window).get_next_shows());
}

#[test]
fn mine_is_there_when_xove_opens_again_and_only_in_that_room() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("multi-view.json");
    // Each is another run of Xovê.
    let opens = |then: fn(Watched)| {
        let file = file.clone();
        let run = std::thread::spawn(move || {
            let room = Watched::new();
            room.inside.keeps(Some(file));
            room.show(&now(FIVE, &PEOPLE));
            room.window.invoke_takes_the_keyboard();
            then(room);
        });
        run.join().unwrap();
    };
    opens(|room| {
        drop_on_stage(&room, "Watch Rafa's screen");
        drop_on_stage(&room, "Watch Nina's camera");
        let [x, y, wide, tall] = place(&room.window, "Bia's screen");
        drag(&room.window, "Nina's camera", [x + wide / 2.0, y + tall / 2.0]);
        assert_eq!(stage(&room), ["NINA camera", "RAFA screen", "BIA screen"]);
    });
    opens(|room| {
        assert_eq!(stage(&room), ["BIA screen"], "it begins with one");
        undo(&room);
        assert_eq!(stage(&room), ["BIA screen"], "that was another time");
        presses(&room, MANY);
        assert_eq!(stage(&room), ["NINA camera", "RAFA screen", "BIA screen"]);
        presses(&room, ALL);
    });
    opens(|room| assert!(brings_all(&room), "everyone from now on"));
}

#[test]
fn mine_waits_while_im_out_of_the_room_and_what_i_did_there_cant_be_undone() {
    let room = chosen();
    let mut away = now(FIVE, &PEOPLE);
    (away.room, away.at, away.wants, away.seat) = (None, None, None, Seat::Out);
    room.show(&away);
    room.show(&now(FIVE, &PEOPLE));
    undo(&room);
    assert_eq!(stage(&room), ["BIA screen"]);
    presses(&room, MANY);
    assert_eq!(stage(&room), ["BIA screen", "RAFA screen", "NINA camera"]);
}

#[test]
fn undo_leaves_the_keyboard_on_the_stage() {
    let room = chosen();
    // The one that has the keyboard goes from the row.
    for _ in 0..80 {
        keys(&room, &[], &SharedString::from(slint::platform::Key::Tab));
    }
    drop_on_stage(&room, "Watch Gil's screen");
    press(&room.window, "Take Gil's screen out of multiview");
    settle();
    undo(&room);
    undo(&room);
    assert_eq!(stage(&room), ["BIA screen"]);
    redo(&room);
    assert_eq!(
        stage(&room),
        ["BIA screen", "GIL screen"],
        "the keys still answer"
    );
}

/// Both at once, in one place.
fn twice(room: &Watched, [x, y]: [f32; 2]) {
    let position = slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let window = room.window.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    settle();
    for _ in 0..2 {
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        mock_elapsed_time(Duration::from_millis(120));
    }
    settle();
}

fn middle(room: &Watched, what: &str) -> [f32; 2] {
    let [x, y, wide, tall] = place(&room.window, what);
    [x + wide / 2.0, y + tall / 2.0]
}

#[test]
fn two_quick_clicks_at_the_foot_of_one_fill_the_screen_with_it_and_not_with_a_small_one() {
    let room = five();
    presses(&room, MANY);
    // Where a small one is once the row is there.
    let mut found = 0;
    for name in ["Leo's screen", "Gil's screen", "Nina's camera"] {
        let [x, y, wide, tall] = place(&room.window, name);
        if y + tall < 630.0 {
            continue;
        }
        found += 1;
        twice(&room, [x + wide / 2.0, y + tall - 20.0]);
        assert!(room.window.get_filled(), "{name}");
        assert_eq!(stage(&room).len(), 1);
        assert!(room.says(name));
        press(&room.window, "Exit full screen");
        settle();
        presses(&room, MANY);
    }
    assert!(found > 0, "none reaches the foot");
}

#[test]
fn a_click_alone_leaves_nothing_over_the_page() {
    let room = chosen();
    presses(&room, MANY);
    click(&room, "Rafa's screen");
    settle();
    assert!(!Watching::get(&room.window).get_clicked() && !room.window.get_filled());
}

#[test]
fn two_quick_clicks_on_the_button_bring_mine_and_forget_nothing() {
    let room = chosen();
    twice(&room, middle(&room, MANY));
    assert_eq!(stage(&room), ["BIA screen", "RAFA screen", "NINA camera"]);
}

#[test]
fn undo_with_nothing_to_undo_leaves_the_keyboard_where_it_is() {
    let room = five();
    let tab = SharedString::from(slint::platform::Key::Tab);
    let shows = |room: &Watched| {
        ElementHandle::find_by_element_type_name(&room.window, "Ring")
            .next()
            .map(|ring| ring.absolute_position())
    };
    for _ in 0..4 {
        keys(&room, &[], &tab);
    }
    let before = shows(&room).expect("the outline");
    undo(&room);
    assert_eq!(shows(&room), Some(before));
}

#[test]
fn someone_with_one_of_two_in_mine_can_have_the_other_added() {
    let room = Watched::new();
    room.show(&now("BIA screen,LEO screen,LEO camera", &["BIA", "LEO"]));
    let watching = Watching::get(&room.window);
    watching.invoke_add("LEO screen".into());
    press(&room.window, "One stream");
    settle();
    let row = watching.get_small().row_data(0).unwrap();
    assert_eq!(
        (row.marked.as_str(), row.adds.as_str()),
        ("LEO screen", "LEO camera")
    );
    point_at(&room.window, "Watch Leo's screen");
    assert!(room.says("Take Leo's screen out of multiview"));
    presses(&room, "Add Leo's camera to multiview");
    assert_eq!(stage(&room), ["BIA screen", "LEO screen", "LEO camera"]);
}

#[test]
fn a_long_name_stays_in_its_place_before_the_button_is_pressed() {
    let room = Watched::new();
    let mut news = now("BIA screen,LEO camera", &["BIA", "LEO"]);
    for stream in &mut news.room.as_mut().unwrap().streams {
        stream.name =
            "Maximiliana Wolfeschlegelsteinhausenbergerdorff de Souza e Albuquerque Conceição".into();
    }
    room.show(&news);
    room.has_shape("LEO camera", [300, 1920]);
    settle();
    point_at(&room.window, MANY);
    settle();
    let places = ElementHandle::find_by_element_type_name(&room.window, "PlaceName");
    let wide: Vec<f32> = places.map(|name| name.size().width).collect();
    assert!(!wide.is_empty());
    let least = wide.iter().copied().fold(f32::MAX, f32::min);
    assert!(least < 300.0, "{wide:?}");
}

#[test]
fn the_box_for_one_taken_back_is_beside_the_small_ones_and_never_over_them() {
    let all = [
        "Bia's screen",
        "Leo's screen",
        "Rafa's screen",
        "Gil's screen",
        "Nina's camera",
    ];
    for size in [[1920.0, 1080.0], [1280.0, 720.0]] {
        for taken in 1..all.len() {
            let run = std::thread::spawn(move || {
                let room = five();
                room.window
                    .window()
                    .set_size(slint::LogicalSize::new(size[0], size[1]));
                settle();
                let what = all[taken];
                let id = FIVE.split(',').nth(taken).unwrap();
                Watching::get(&room.window).invoke_drop_on(id.into());
                settle();
                drag_and(&room.window, what, [size[0] * 0.6, size[1] - 150.0], || {
                    settle();
                    let [x, _, wide, _] = place(&room.window, "Drop here");
                    let small: Vec<_> = (1..all.len())
                        .filter(|at| *at != taken)
                        .map(|at| place(&room.window, &format!("Watch {}", all[at])))
                        .collect();
                    for [left, _, across, _] in &small {
                        assert!(
                            left + across <= x + 0.5 || x + wide <= left + 0.5,
                            "{what} at {size:?}: the box is at {x}, {wide} wide, over {small:?}"
                        );
                    }
                });
            });
            run.join().unwrap();
        }
    }
}

#[test]
fn the_multiview_button_says_what_its_press_brings() {
    let hint = |room: &Watched, name: &str| {
        point_at(&room.window, "One stream");
        settle();
        point_at(&room.window, name);
        settle();
        settle();
        crate::Hinting::get(&room.window).get_name().to_string()
    };
    // From one stream, to mine.
    let room = chosen();
    assert!(!brings_all(&room));
    assert_eq!(hint(&room, MANY), MANY);
    assert!(!room.says(ALL));
    // Mine, with others left in the row.
    presses(&room, MANY);
    assert_eq!(hint(&room, ALL), ALL);
    assert!(!room.says(MANY));
    // Nobody is left out.
    presses(&room, ALL);
    assert_eq!(hint(&room, MANY), MANY);
    assert!(!room.says(ALL));
}

#[test]
fn from_one_stream_to_everyones_the_button_says_multiview_too() {
    let room = five();
    assert!(brings_all(&room) && room.says(MANY) && !room.says(ALL));
}
