//! Anything, in any order: thousands of presses, drags, keys, streams that start and end and connections that drop. After
//! each, what's on the screen is still right.
use super::*;
use crate::{Floating, PersonAt, RoomPerson, Sharing};
use i_slint_backend_testing::{MotionPreference, set_motion_preference};
use std::collections::{HashMap, HashSet};
use xove_core::tiles::Space;

struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn up_to(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % most.max(1)
    }

    fn one_of<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        (!all.is_empty()).then(|| all[self.up_to(all.len())].clone())
    }
}

const PEOPLE: [&str; 6] = ["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];

fn buttons(window: &AppWindow) -> Vec<(String, [f32; 4])> {
    let size = window.window().size().to_logical(window.window().scale_factor());
    ElementQuery::from_root(window)
        .match_predicate(|one| one.accessible_role() == Some(AccessibleRole::Button))
        .find_all()
        .into_iter()
        .filter(|one| one.accessible_enabled() != Some(false) && one.computed_opacity() > 0.5)
        .filter_map(|one| {
            let (at, by) = (one.absolute_position(), one.size());
            let inside = at.x + by.width / 2.0 < size.width && at.y + by.height / 2.0 < size.height;
            let there = by.width > 1.0 && by.height > 1.0 && at.x > -1.0 && at.y > -1.0 && inside;
            there.then(|| {
                (
                    one.accessible_label().unwrap_or_default().to_string(),
                    [at.x, at.y, by.width, by.height],
                )
            })
        })
        .collect()
}

use i_slint_backend_testing::ElementQuery;

fn pass(time: u64) {
    let mut left = time;
    while left > 0 {
        let step = left.min(25);
        mock_elapsed_time(Duration::from_millis(step));
        slint::platform::update_timers_and_animations();
        left -= step;
    }
}

fn right(room: &Watched, now: &Now, inside: bool) {
    let streams = &now.room.as_ref().unwrap().streams;
    let live: HashSet<String> = streams
        .iter()
        .map(|one| id(&Which::from(one)).to_string())
        .collect();
    let watching = Watching::get(&room.window);
    let state = room.inside.0.state.borrow();
    let rows: Vec<_> = room
        .inside
        .0
        .models
        .big
        .iter()
        .filter(|row| !row.leaves)
        .collect();
    let ids: Vec<_> = rows.iter().map(|row| row.id.to_string()).collect();
    if !inside {
        return;
    }
    assert_eq!(
        ids.len(),
        ids.iter().collect::<HashSet<_>>().len(),
        "one is twice on the stage"
    );
    assert!(
        ids.iter().all(|one| live.contains(one)),
        "{ids:?} aren't all live: {live:?}"
    );
    assert_eq!(
        live.is_empty(),
        ids.is_empty(),
        "somebody is live, and on the stage: {live:?} {ids:?}"
    );
    assert_eq!(ids.len(), state.view.big().len(), "the stage shows what's chosen");
    assert_eq!(watching.get_many(), state.view.is_many());
    let next: Vec<_> = watching.get_next().iter().map(|one| one.id.to_string()).collect();
    assert!(next.iter().all(|one| live.contains(one)), "{next:?} would show");
    assert!(next.is_empty() || next != ids, "a press would change nothing");
    assert!(
        watching
            .get_small()
            .iter()
            .all(|row| row.next < next.len() as i32)
    );
    // The last one goes in squares first, wherever it is. Without animations there are none.
    let goes = room.inside.0.models.big.row_count() > 0 && !Squares::get(&room.window).get_plain();
    if live.is_empty() && !goes {
        assert!(!watching.get_filled(), "nothing fills the screen");
    }
    let small: Vec<_> = room
        .inside
        .0
        .models
        .small
        .iter()
        .map(|row| row.id.to_string())
        .collect();
    assert!(
        small.iter().all(|one| live.contains(one) && !ids.contains(one)),
        "{small:?} beside {ids:?}"
    );
    // Everyone who shares can be reached: on the stage, over it, or in the row.
    let corner = watching.get_corner().to_string();
    for stream in streams {
        let one = id(&Which::from(stream)).to_string();
        let behind = room.inside.0.models.small.iter().any(|row| row.behind == one);
        let over = state.view.other(streams).is_some_and(|which| id(&which) == one);
        assert!(
            ids.contains(&one) || small.contains(&one) || behind || over || corner == one,
            "{one} is nowhere"
        );
    }
    let gap = 8.0;
    let size = [state.places.stage[0] as f32, state.places.stage[1] as f32];
    if size[0] > 1.0 {
        let tiles = room.inside.0.grid.lay(Space { size, gap });
        for (at, [x, y, wide, tall]) in tiles.iter().enumerate() {
            assert!(
                *x >= -1.0 && *y >= -1.0 && x + wide <= size[0] + 1.0 && y + tall <= size[1] + 1.0,
                "{tiles:?}"
            );
            for [ox, oy, owide, otall] in &tiles[at + 1..] {
                let apart = x + wide <= ox + 1.0
                    || ox + owide <= x + 1.0
                    || y + tall <= oy + 1.0
                    || oy + otall <= y + 1.0;
                assert!(apart, "one over another: {tiles:?}");
            }
        }
    }
    drop(state);
    let here: HashSet<_> = now
        .room
        .as_ref()
        .unwrap()
        .here
        .iter()
        .map(|one| one.code.to_string())
        .collect();
    for (sound, loud) in room.heard() {
        let (code, _) = sound.split_once(' ').unwrap();
        assert!(here.contains(code), "{code} left, and is still heard");
        assert!((0.0..=1.0).contains(&loud), "{sound} at {loud}");
        assert!(code != "HUGO", "I hear myself");
    }
}

#[derive(Clone, Debug)]
enum Op {
    Press {
        /// Only for the list of steps a failure prints.
        #[allow(dead_code)]
        name: String,
        at: [f32; 2],
        button: PointerEventButton,
        times: usize,
        waits: u64,
    },
    Drag {
        from: [f32; 2],
        to: [f32; 2],
        meanwhile: Option<Change>,
    },
    Now(Change),
    Key(slint::platform::Key),
    Size([f32; 2]),
    Cut,
    Shape(String, [u32; 2]),
    Home,
    Wheel([f32; 2]),
    /// Ctrl+Z, or the same with Shift.
    Undo {
        again: bool,
    },
}

/// Who shares what, and who is there.
type Change = (Vec<String>, Vec<String>);

fn news((streams, people): &Change) -> Now {
    let people: Vec<&str> = people.iter().map(String::as_str).collect();
    now(&streams.join(","), &people)
}

fn change(dice: &mut Dice, last: &mut Vec<String>) -> Change {
    let all: Vec<String> = PEOPLE
        .iter()
        .chain(&["HUGO"])
        .flat_map(|who| [format!("{who} screen"), format!("{who} camera")])
        .collect();
    match dice.up_to(5) {
        0 => last.clear(),
        1 | 2 if !last.is_empty() => {
            last.remove(dice.up_to(last.len()));
        }
        _ => {
            let one = dice.one_of(&all).unwrap();
            if !last.contains(&one) && last.len() < 6 {
                last.push(one);
            }
        }
    }
    let mut people: Vec<String> = last
        .iter()
        .map(|one| one.split(' ').next().unwrap().to_owned())
        .collect();
    people.extend(
        PEOPLE
            .iter()
            .filter(|_| dice.up_to(2) == 0)
            .map(|who| who.to_string()),
    );
    let mut seen = HashSet::from(["HUGO".to_owned()]);
    people.retain(|who| seen.insert(who.clone()));
    (last.clone(), people)
}

fn next(dice: &mut Dice, room: &Watched, last: &mut Vec<String>) -> Op {
    use slint::platform::Key;
    let win = room.window.window();
    let size = win.size().to_logical(win.scale_factor());
    let anywhere = |dice: &mut Dice| {
        [
            dice.up_to(size.width as usize) as f32,
            dice.up_to(size.height as usize) as f32,
        ]
    };
    match dice.up_to(22) {
        0..=6 => {
            let mut all = buttons(&room.window);
            all.retain(|(name, _)| !name.ends_with(" window"));
            let Some((name, [x, y, w, h])) = dice.one_of(&all) else {
                return Op::Home;
            };
            let left = PointerEventButton::Left;
            Op::Press {
                name,
                at: [x + w / 2.0, y + h / 2.0],
                button: [left, left, PointerEventButton::Right][dice.up_to(3)],
                times: 1 + usize::from(dice.up_to(5) == 0),
                waits: [0, 60, 120, 400][dice.up_to(4)],
            }
        }
        7 | 8 => Op::Drag {
            from: anywhere(dice),
            to: anywhere(dice),
            meanwhile: (dice.up_to(3) == 0).then(|| change(dice, last)),
        },
        9..=12 => Op::Now(change(dice, last)),
        13 | 14 => Op::Key(
            dice.one_of(&[
                Key::Tab,
                Key::Escape,
                Key::Return,
                Key::UpArrow,
                Key::DownArrow,
                Key::LeftArrow,
                Key::RightArrow,
                Key::Home,
                Key::End,
                Key::Backspace,
                Key::Space,
            ])
            .unwrap(),
        ),
        15 => Op::Size(
            dice.one_of(&[
                [1280.0, 720.0],
                [1920.0, 1080.0],
                [1280.0, 1400.0],
                [3440.0, 900.0],
            ])
            .unwrap(),
        ),
        16 => Op::Cut,
        17 => match dice.one_of(last) {
            Some(one) => Op::Shape(
                one,
                dice.one_of(&[[1920, 1080], [720, 1280], [3440, 1440], [1000, 1000], [2, 2]])
                    .unwrap(),
            ),
            None => Op::Home,
        },
        18 => Op::Home,
        19 | 20 => Op::Undo {
            again: dice.up_to(3) == 0,
        },
        _ => Op::Wheel(anywhere(dice)),
    }
}

fn does(room: &Watched, now: &mut Now, op: &Op) {
    let win = room.window.window();
    let at = |[x, y]: [f32; 2]| slint::LogicalPosition::new(x, y);
    let shows = |now: &Now| room.inside.show(&room.window, now, &Pictures::default());
    let left = PointerEventButton::Left;
    match op {
        Op::Press {
            at: spot,
            button,
            times,
            waits,
            ..
        } => {
            let (position, button) = (at(*spot), *button);
            win.dispatch_event(WindowEvent::PointerMoved { position });
            pass(*waits);
            for _ in 0..*times {
                win.dispatch_event(WindowEvent::PointerPressed { position, button });
                win.dispatch_event(WindowEvent::PointerReleased { position, button });
            }
        }
        Op::Drag { from, to, meanwhile } => {
            win.dispatch_event(WindowEvent::PointerMoved { position: at(*from) });
            win.dispatch_event(WindowEvent::PointerPressed {
                position: at(*from),
                button: left,
            });
            for step in 1..=4 {
                let part = step as f32 / 4.0;
                let position = at([0, 1].map(|side| from[side] + (to[side] - from[side]) * part));
                win.dispatch_event(WindowEvent::PointerMoved { position });
                pass(30);
                if let Some(change) = meanwhile.as_ref().filter(|_| step == 3) {
                    *now = news(change);
                    shows(now);
                }
            }
            win.dispatch_event(WindowEvent::PointerReleased {
                position: at(*to),
                button: left,
            });
        }
        Op::Now(change) => {
            *now = news(change);
            shows(now);
        }
        Op::Key(key) => {
            let text: SharedString = (*key).into();
            win.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            win.dispatch_event(WindowEvent::KeyReleased { text });
        }
        Op::Size([wide, tall]) => win.set_size(slint::LogicalSize::new(*wide, *tall)),
        Op::Cut => {
            now.link = Link::Cut;
            shows(now);
            pass(100);
            now.link = Link::Live;
            shows(now);
        }
        Op::Shape(which, size) => {
            if let Some(which) = super::super::which(which) {
                room.inside.saw(&which, *size);
            }
        }
        Op::Home => {
            room.window.set_open("".into());
            pass(120);
            room.window.set_open("SOFA".into());
        }
        Op::Undo { again } => {
            let shift = again.then_some(slint::platform::Key::Shift);
            let with: Vec<SharedString> = [Some(slint::platform::Key::Control), shift]
                .into_iter()
                .flatten()
                .map(SharedString::from)
                .collect();
            let letter: SharedString = if *again { "Z" } else { "z" }.into();
            for text in with.iter().chain([&letter]).cloned() {
                win.dispatch_event(WindowEvent::KeyPressed { text });
            }
            for text in [&letter].into_iter().chain(&with).cloned() {
                win.dispatch_event(WindowEvent::KeyReleased { text });
            }
        }
        Op::Wheel(spot) => {
            let position = at(*spot);
            win.dispatch_event(WindowEvent::PointerMoved { position });
            win.dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.0,
                delta_y: -60.0,
            });
        }
    }
}

type Done = std::sync::Arc<Mutex<Vec<(Op, u64)>>>;

/// Goes through them, or makes them up as it goes, and says what each was in `done`.
fn wild(seed: u64, script: Option<Vec<(Op, u64)>>, steps: usize, motion: bool, done: &Done) {
    let mut dice = Dice::new(seed);
    let room = Watched::new();
    if motion {
        set_motion_preference(MotionPreference::NoPreference);
        Squares::get(&room.window).set_plain(false);
    }
    let mut last = vec!["BIA screen".to_owned(), "LEO camera".to_owned()];
    let mut now = now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]);
    room.show(&now);
    let steps = script.as_ref().map_or(steps, Vec::len);
    for step in 0..steps {
        let (op, waits) = match &script {
            Some(script) => script[step].clone(),
            None => (next(&mut dice, &room, &mut last), [0, 20, 90, 250][dice.up_to(4)]),
        };
        done.lock().unwrap().push((op.clone(), waits));
        does(&room, &mut now, &op);
        pass(waits);
        room.inside.show(&room.window, &now, &Pictures::default());
        right(
            &room,
            &now,
            room.window.get_open() == "SOFA" && now.seat == Seat::In,
        );
    }
    for _ in 0..6 {
        does(&room, &mut now, &Op::Key(slint::platform::Key::Escape));
        pass(400);
    }
    now = super::now("BIA screen,LEO camera,RAFA screen", &["BIA", "LEO", "RAFA"]);
    room.show(&now);
    pass(1500);
    right(&room, &now, true);
    assert!(
        std::env::var("XOVE_ESCAPE").is_err() || !Watching::get(&room.window).get_filled(),
        "Escape leaves full screen"
    );
    let left = room.inside.0.models.big.iter().filter(|row| row.leaves).count();
    assert_eq!(left, 0, "one that left is still there");
    // Mine, if there's one, and everyone.
    for _ in 0..2 {
        Watching::get(&room.window).invoke_show_many(true);
        room.show(&now);
        pass(1500);
    }
    right(&room, &now, true);
    assert_eq!(room.inside.0.models.big.row_count(), 3);
}

/// What broke, in words. None: nothing did.
fn breaks(
    seed: u64,
    script: Option<Vec<(Op, u64)>>,
    steps: usize,
    motion: bool,
) -> (Option<String>, Vec<(Op, u64)>) {
    let done = Done::default();
    let noted = done.clone();
    let run = std::thread::spawn(move || wild(seed, script, steps, motion, &noted));
    let broke = run.join().err().map(|why| {
        let words = why.downcast_ref::<String>().cloned();
        let words = words
            .or_else(|| why.downcast_ref::<&str>().map(|why| why.to_string()))
            .unwrap_or_default();
        words
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(70)
            .collect()
    });
    let done = done.lock().unwrap_or_else(|gone| gone.into_inner()).clone();
    (broke, done)
}

/// The fewest steps that still break the same way.
fn shortest(mut script: Vec<(Op, u64)>, motion: bool, why: &str) -> Vec<(Op, u64)> {
    let kind = |words: &str| words.chars().take(24).collect::<String>();
    let mut size = script.len().div_ceil(2);
    loop {
        let tries: Vec<Vec<_>> = (0..script.len())
            .step_by(size)
            .map(|from| [&script[..from], &script[(from + size).min(script.len())..]].concat())
            .collect();
        let shorter = tries.chunks(14).find_map(|some| {
            let runs: Vec<_> = some
                .iter()
                .cloned()
                .map(|one| std::thread::spawn(move || (breaks(0, Some(one.clone()), 0, motion).0, one)))
                .collect();
            let all: Vec<_> = runs.into_iter().map(|run| run.join().unwrap()).collect();
            all.into_iter()
                .find(|(broke, _)| broke.as_ref().is_some_and(|broke| kind(broke) == kind(why)))
                .map(|(_, one)| one)
        });
        match shorter {
            Some(one) => script = one,
            None if size == 1 => return script,
            None => size = size.div_ceil(2),
        }
        size = size.min(script.len()).max(1);
    }
}

fn seeds() -> std::ops::Range<u64> {
    let of = |name: &str, or: u64| {
        std::env::var(name)
            .ok()
            .and_then(|one| one.parse().ok())
            .unwrap_or(or)
    };
    let from = of("XOVE_SEED", 1);
    from..from + of("XOVE_SEEDS", 3)
}

#[test]
fn anything_in_any_order_leaves_the_room_right() {
    // A window belongs to one thread, so each has its own.
    let steps = std::env::var("XOVE_STEPS")
        .ok()
        .and_then(|steps| steps.parse().ok())
        .unwrap_or(120);
    let all: Vec<_> = seeds().flat_map(|seed| [(seed, false), (seed, true)]).collect();
    let mut ways: HashMap<String, Way> = HashMap::new();
    for some in all.chunks(14) {
        let runs: Vec<_> = some
            .iter()
            .map(|&(seed, motion)| {
                (
                    motion,
                    std::thread::spawn(move || breaks(seed, None, steps, motion)),
                )
            })
            .collect();
        for (motion, run) in runs {
            if let (Some(why), done) = run.join().unwrap() {
                let kind = why.chars().take(24).collect();
                let way = ways.entry(kind).or_insert_with(|| (0, motion, done.clone()));
                way.0 += 1;
                if done.len() < way.2.len() {
                    (way.1, way.2) = (motion, done);
                }
            }
        }
    }
    println!(
        "RUNS {} of {steps} steps, {} ways to break",
        all.len(),
        ways.len()
    );
    for (why, (times, motion, script)) in &ways {
        println!(
            "WAY {why:?}, {times} times, motion {motion}, shortest: {:#?}",
            shortest(script.clone(), *motion, why)
        );
    }
    assert!(ways.is_empty());
}

/// Everything that can be pressed, state by state: with a name of its own, inside the window, and big enough.
#[test]
#[ignore = "a list to read"]
fn everything_that_can_be_pressed() {
    let long = "Maximiliana Wolfeschlegelsteinhausen";
    let states: [(&'static str, &'static str, &'static [&'static str]); 5] = [
        ("nobody", "", &["BIA"]),
        ("one", "BIA screen", &["BIA"]),
        (
            "both",
            "BIA screen,BIA camera,LEO screen",
            &["BIA", "LEO", "RAFA"],
        ),
        (
            "six",
            "BIA screen,LEO camera,RAFA screen,GIL screen,NINA screen,DAVI camera",
            &PEOPLE,
        ),
        ("mine", "HUGO screen,BIA screen", &["BIA"]),
    ];
    for size in [[1280.0, 720.0], [1920.0, 1080.0]] {
        for (state, streams, people) in states {
            for many in [false, true] {
                for folded in [false, true] {
                    std::thread::spawn(move || {
                    let room = Watched::new();
                    room.window.window().set_size(slint::LogicalSize::new(size[0], size[1]));
                    let mut now = now(streams, people);
                    if state == "six" {
                        now.room.as_mut().unwrap().streams[0].name = long.into();
                    }
                    room.show(&now);
                    let watching = Watching::get(&room.window);
                    watching.invoke_show_many(many);
                    watching.invoke_set_folded(folded);
                    settle();
                    room.window.window().dispatch_event(WindowEvent::PointerMoved {
                        position: slint::LogicalPosition::new(size[0] * 0.6, size[1] * 0.4),
                    });
                    settle();
                    let all = buttons(&room.window);
                    let mut names: HashMap<&str, usize> = HashMap::new();
                    all.iter().for_each(|(name, _)| *names.entry(name).or_default() += 1);
                    let twice: Vec<_> = names.iter().filter(|(_, times)| **times > 1).collect();
                    let tiny: Vec<_> = all.iter().filter(|(_, [_, _, w, h])| *w < 20.0 || *h < 20.0).collect();
                    let out: Vec<_> = all.iter().filter(|(_, [x, y, w, h])| *x < 0.0 || *y < 0.0 || x + w > size[0] + 0.5 || y + h > size[1] + 0.5).collect();
                    let none = names.get("").copied().unwrap_or_default();
                    println!("LIST {state} {size:?} many={many} folded={folded}: {} pressable, no name {none}, same name {twice:?}, tiny {tiny:?}, out {out:?}", all.len());
                    if size[0] < 1300.0 && !folded {
                        println!("NAMES {state} many={many}: {:?}", all.iter().map(|(name, _)| name).collect::<Vec<_>>());
                    }
                    })
                    .join()
                    .unwrap();
                }
            }
        }
    }
}

fn mouse(window: &AppWindow, piece: &str, button: PointerEventButton) {
    let [x, y, w, h] = place(window, piece);
    let position = slint::LogicalPosition::new(x + w / 2.0, y + h / 2.0);
    let win = window.window();
    win.dispatch_event(WindowEvent::PointerMoved { position });
    settle();
    win.dispatch_event(WindowEvent::PointerPressed { position, button });
    win.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
}

fn key(window: &AppWindow, key: slint::platform::Key) {
    let text: SharedString = key.into();
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.window().dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

/// How often it broke, with animations or not, and the steps.
type Way = (usize, bool, Vec<(Op, u64)>);
type Case = (&'static str, fn(&Watched) -> bool);

const ALL: &str = "BIA screen,LEO camera,RAFA screen";

fn left(room: &Watched, what: &str) {
    mouse(&room.window, what, PointerEventButton::Left);
}

fn other(room: &Watched, what: &str) {
    mouse(&room.window, what, PointerEventButton::Right);
}

fn fills_and(room: &Watched, then: impl FnOnce(&Watched)) -> bool {
    left(room, "Full screen");
    assert!(room.window.get_filled());
    then(room);
    let still = room.window.get_filled();
    key(&room.window, slint::platform::Key::Escape);
    if room.window.get_filled() {
        key(&room.window, slint::platform::Key::Escape);
    }
    still && !room.window.get_filled()
}

const WITH_A_MENU_OPEN: &[Case] = &[
    ("a person's menu, and they leave", |room| {
        other(room, "Davi");
        room.show(&now(ALL, &["BIA", "LEO", "RAFA"]));
        true
    }),
    ("a person's menu, and they go live", |room| {
        other(room, "Davi");
        room.show(&now(
            "BIA screen,LEO camera,RAFA screen,DAVI screen",
            &["BIA", "LEO", "RAFA", "DAVI"],
        ));
        true
    }),
    ("the menu of someone live in the list, and they stop", |room| {
        other(room, "Leo, live");
        room.show(&now("BIA screen,RAFA screen", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    ("the menu on a small one, and it ends", |room| {
        other(room, "Watch Leo's camera");
        room.show(&now("BIA screen,RAFA screen", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    ("the menu on a small one, and it goes to the stage", |room| {
        other(room, "Watch Leo's camera");
        room.show(&now("LEO camera,RAFA screen", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    ("the menu on the stage, and it ends", |room| {
        other(room, "Bia's screen");
        room.show(&now("LEO camera,RAFA screen", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    ("the menu on the stage, and everyone stops", |room| {
        other(room, "Bia's screen");
        room.show(&now("", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    ("the menu on one side by side, and it ends", |room| {
        left(room, "Multiview");
        other(room, "Leo's camera");
        room.show(&now("BIA screen,RAFA screen", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    ("the streams' settings, and everyone stops", |room| {
        left(room, "Stream settings");
        room.show(&now("", &["BIA", "LEO", "RAFA", "DAVI"]));
        true
    }),
    (
        "the streams' settings in full screen, and everyone stops",
        |room| {
            left(room, "Full screen");
            left(room, "Stream settings");
            room.show(&now("", &["BIA", "LEO", "RAFA", "DAVI"]));
            true
        },
    ),
    ("a person's menu, and I go Home", |room| {
        other(room, "Davi");
        room.window.set_open("".into());
        settle();
        true
    }),
    ("a person's menu, and I'm out of the room", |room| {
        other(room, "Davi");
        let mut now = now(ALL, &["BIA", "LEO", "RAFA", "DAVI"]);
        now.seat = Seat::Out;
        room.show(&now);
        true
    }),
    ("a person's menu, and the names fold", |room| {
        other(room, "Davi");
        Watching::get(&room.window).invoke_set_folded(true);
        settle();
        true
    }),
    ("the room's menu, and I go Home", |room| {
        left(room, "Sofá, room menu");
        room.window.set_open("".into());
        settle();
        true
    }),
    ("a small one is held, and it ends", |room| {
        let button = PointerEventButton::Left;
        let [x, y, w, h] = place(&room.window, "Watch Leo's camera");
        let at = |by: f32| slint::LogicalPosition::new(x + w / 2.0, y + h / 2.0 - by);
        let win = room.window.window();
        win.dispatch_event(WindowEvent::PointerMoved { position: at(0.0) });
        win.dispatch_event(WindowEvent::PointerPressed {
            position: at(0.0),
            button,
        });
        win.dispatch_event(WindowEvent::PointerMoved { position: at(40.0) });
        win.dispatch_event(WindowEvent::PointerMoved { position: at(150.0) });
        settle();
        room.show(&now("BIA screen,RAFA screen", &["BIA", "LEO", "RAFA", "DAVI"]));
        win.dispatch_event(WindowEvent::PointerReleased {
            position: at(150.0),
            button,
        });
        settle();
        !Watching::get(&room.window).get_many()
    }),
];

const ESCAPE: &[Case] = &[
    ("Escape right after the press", |room| fills_and(room, |_| {})),
    ("Escape after the sound's button", |room| {
        fills_and(room, |room| left(room, "Mute Bia"))
    }),
    ("Escape after the picture was pressed", |room| {
        fills_and(room, |room| left(room, "Bia's screen"))
    }),
    ("Escape after the settings opened and closed", |room| {
        fills_and(room, |room| {
            left(room, "Stream settings");
            key(&room.window, slint::platform::Key::Escape);
        })
    }),
    ("Escape after the person's menu", |room| {
        fills_and(room, |room| {
            other(room, "Bia's screen");
            key(&room.window, slint::platform::Key::Escape);
        })
    }),
    ("Escape after the one on the stage ended", |room| {
        fills_and(room, |room| {
            left(room, "Mute Bia");
            room.show(&now("LEO camera,RAFA screen", &["BIA", "LEO", "RAFA"]));
        })
    }),
    ("Escape after the menu's stream ended", |room| {
        left(room, "Multiview");
        fills_and(room, |room| {
            left(room, "Take Leo's camera out of multiview");
        })
    }),
    ("Escape after the connection was cut", |room| {
        fills_and(room, |room| {
            let mut now = now(ALL, &["BIA", "LEO", "RAFA"]);
            now.link = Link::Cut;
            room.show(&now);
            now.link = Link::Live;
            room.show(&now);
        })
    }),
    ("Home by the mouse's own button leaves full screen", |room| {
        left(room, "Full screen");
        room.window.set_open("".into());
        settle();
        !room.window.get_filled()
    }),
    (
        "a second press on Full screen's place does nothing else",
        |room| {
            let [x, y, w, h] = place(&room.window, "Full screen");
            let position = slint::LogicalPosition::new(x + w / 2.0, y + h / 2.0);
            for _ in 0..2 {
                let button = PointerEventButton::Left;
                room.window
                    .window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
                room.window
                    .window()
                    .dispatch_event(WindowEvent::PointerPressed { position, button });
                room.window
                    .window()
                    .dispatch_event(WindowEvent::PointerReleased { position, button });
            }
            settle();
            room.window.get_filled()
        },
    ),
];

fn say(cases: &'static [Case]) -> Vec<String> {
    let runs: Vec<_> = cases
        .iter()
        .map(|(name, case)| {
            let run = std::thread::spawn(move || {
                let room = Watched::new();
                room.show(&now(ALL, &["BIA", "LEO", "RAFA", "DAVI"]));
                case(&room)
            });
            (name, run)
        })
        .collect();
    let mut broke = Vec::new();
    for (name, run) in runs {
        let how = match run.join() {
            Ok(true) => continue,
            Ok(false) => "wrong",
            Err(_) => "CRASHED",
        };
        broke.push(format!("{how}: {name}"));
    }
    println!("CASES {} of {} broke: {broke:#?}", broke.len(), cases.len());
    broke
}

#[test]
fn whatever_goes_while_its_menu_is_open_breaks_nothing() {
    assert!(say(WITH_A_MENU_OPEN).is_empty());
}

#[test]
fn escape_always_leaves_full_screen() {
    assert!(say(ESCAPE).is_empty());
}

/// A menu open on someone, closing or not, and the list changes at every moment of it.
fn menu_and_change(opened: usize, closes: usize, waits: u64, change: usize, folded: bool, motion: bool) {
    let room = Watched::new();
    if motion {
        set_motion_preference(MotionPreference::NoPreference);
        Squares::get(&room.window).set_plain(false);
    }
    room.show(&now(ALL, &["BIA", "LEO", "RAFA", "DAVI", "NINA"]));
    Watching::get(&room.window).invoke_set_folded(folded);
    pass(600);
    let win = room.window.window();
    let mut nothing = now(ALL, &[]);
    let mut key = |key| does(&room, &mut nothing, &Op::Key(key));
    match opened {
        0 => left(&room, "Nina"),
        1 => other(&room, "Nina"),
        2 => other(&room, "Leo, live"),
        3 => other(&room, "Watch Leo's camera"),
        _ => {
            ElementHandle::find_by_accessible_label(&room.window, "Nina")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            key(slint::platform::Key::Tab);
        }
    }
    let position = slint::LogicalPosition::new(700.0, 60.0);
    let button = PointerEventButton::Left;
    match closes {
        0 => {}
        1 => key(slint::platform::Key::Escape),
        2 => {
            win.dispatch_event(WindowEvent::PointerMoved { position });
            win.dispatch_event(WindowEvent::PointerPressed { position, button });
        }
        _ => {
            room.window.set_open("".into());
            pass(20);
            room.window.set_open("SOFA".into());
        }
    }
    pass(waits);
    let then = match change {
        0 => now("BIA screen,RAFA screen", &["BIA", "RAFA", "DAVI"]),
        1 => now(
            "BIA screen,LEO camera,RAFA screen,NINA screen",
            &["BIA", "LEO", "RAFA", "DAVI", "NINA"],
        ),
        2 => now("", &[]),
        _ => now("RAFA screen,GIL camera", &["RAFA", "GIL"]),
    };
    room.inside.show(&room.window, &then, &Pictures::default());
    pass(25);
    win.dispatch_event(WindowEvent::PointerMoved { position });
    win.dispatch_event(WindowEvent::PointerReleased { position, button });
    pass(500);
    room.show(&then);
}

#[test]
#[ignore = "720 of them, by hand"]
fn a_list_that_changes_under_an_open_menu_closes_nothing_but_the_menu() {
    let mut all = Vec::new();
    for opened in 0..5 {
        for closes in 0..4 {
            for waits in [0, 60, 150] {
                for change in 0..4 {
                    for (folded, motion) in [(false, false), (false, true), (true, true)] {
                        all.push((opened, closes, waits, change, folded, motion));
                    }
                }
            }
        }
    }
    let mut broke = Vec::new();
    for some in all.chunks(14) {
        let runs: Vec<_> = some
            .iter()
            .map(|&one| {
                (
                    one,
                    std::thread::spawn(move || menu_and_change(one.0, one.1, one.2, one.3, one.4, one.5)),
                )
            })
            .collect();
        broke.extend(runs.into_iter().filter_map(|(one, run)| {
            let why = run.join().err()?;
            let words = why
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| why.downcast_ref::<&str>().map(|why| why.to_string()));
            Some((one, words.unwrap_or_default()))
        }));
    }
    println!("MENUS {} of {}", broke.len(), all.len());
    broke.iter().for_each(|one| println!("MENU {one:?}"));
    assert!(broke.is_empty());
}

#[test]
fn someone_who_leaves_while_their_menu_closes_closes_only_their_menu() {
    let press = |at: [f32; 2], button, times, waits| Op::Press {
        name: String::new(),
        at,
        button,
        times,
        waits,
    };
    let to = |people: &[&str], streams: &[&str]| {
        let own = |all: &[&str]| all.iter().map(|one| one.to_string()).collect::<Vec<_>>();
        Some((own(streams), own(people)))
    };
    let (left, right) = (PointerEventButton::Left, PointerEventButton::Right);
    let script = vec![
        (press([290.0, 72.0], left, 1, 0), 0),
        (Op::Key(slint::platform::Key::Backspace), 90),
        (
            Op::Drag {
                from: [105.0, 553.0],
                to: [1112.0, 1210.0],
                meanwhile: to(&["BIA", "LEO", "RAFA", "DAVI"], &["HUGO camera"]),
            },
            0,
        ),
        (press([116.0, 379.0], left, 1, 60), 250),
        (Op::Home, 250),
        (press([116.0, 299.0], right, 1, 0), 90),
        (press([116.0, 379.0], right, 2, 60), 250),
        (
            Op::Drag {
                from: [59.0, 251.0],
                to: [968.0, 575.0],
                meanwhile: to(&["BIA", "NINA"], &[]),
            },
            0,
        ),
    ];
    let (broke, _) = breaks(0, Some(script), 0, true);
    assert_eq!(broke, None);
}

#[test]
fn a_room_that_goes_leaves_no_menu_of_a_person_and_nothing_dragged() {
    let room = Watched::new();
    let now = now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]);
    room.show(&now);
    pass(300);
    PersonAt::get(&room.window).invoke_open(
        RoomPerson {
            code: "LEO".into(),
            ..Default::default()
        },
        "LEO".into(),
        100.0,
        200.0,
    );
    pass(300);
    assert!(PersonAt::get(&room.window).get_is_open());
    let watching = Watching::get(&room.window);
    watching.set_brought("LEO camera".into());
    watching.set_taken("BIA screen".into());
    watching.set_in_hand("BIA screen".into());
    watching.set_handed(true);
    room.window.set_open("".into());
    pass(500);
    assert!(!PersonAt::get(&room.window).get_is_open());
    assert_eq!(
        (watching.get_brought().as_str(), watching.get_taken().as_str()),
        ("", "")
    );
    // Or its controls would never leave again.
    assert_eq!(watching.get_in_hand(), "");
    assert!(!watching.get_handed());
}

#[test]
fn a_persons_menu_has_only_what_i_may_do_and_follows_it_while_open() {
    let room = Watched::new();
    room.show(&now("BIA screen", &["BIA", "GIL"]));
    pass(300);
    let asks = crate::Moderates::get(&room.window);
    let may = Rc::new(std::cell::Cell::new([false; 7]));
    let told = may.clone();
    asks.on_may(move |_, _| {
        let [mic, sound, stops, time_out, ends, disconnect, ban] = told.get();
        crate::MayDo {
            mic,
            sound,
            stop: if stops { 2 } else { 0 },
            time_out,
            ends,
            disconnect,
            ban,
        }
    });
    let gone = Rc::new(std::cell::Cell::new(0));
    let count = gone.clone();
    asks.on_disconnect(move |code| {
        assert_eq!(code, "GIL");
        count.set(count.get() + 1);
    });
    let open = || {
        let gil = RoomPerson {
            code: "GIL".into(),
            name: "Gil".into(),
            ..Default::default()
        };
        PersonAt::get(&room.window).invoke_open(gil, "GIL".into(), 100.0, 200.0);
        pass(300);
    };
    let says = |name: &str| {
        let mut all = ElementHandle::find_by_accessible_label(&room.window, name);
        all.next().is_some()
    };
    let rows = || {
        [
            "Turn off mic",
            "Mute stream",
            "Stop both streams",
            "Time out",
            "End time-out",
            "Disconnect",
            "Ban",
        ]
        .map(says)
    };
    let now_i_may = |all| {
        may.set(all);
        asks.set_turn(asks.get_turn() + 1);
        pass(100);
        assert_eq!(rows(), all);
    };
    open();
    assert!(says("View profile") && rows() == [false; 7]);
    for all in [
        [true, true, true, true, false, true, true],
        [false, false, true, false, true, true, true],
        [true, false, false, true, false, false, true],
        [false; 7],
        [false, true, true, true, false, true, true],
    ] {
        now_i_may(all);
        assert!(PersonAt::get(&room.window).get_is_open());
    }
    crate::rooms::tests::press(&room.window, "Disconnect");
    pass(300);
    assert!(gone.get() == 1 && !PersonAt::get(&room.window).get_is_open());
    open();
    crate::rooms::tests::press(&room.window, "Ban");
    pass(500);
    assert!(asks.get_what() == crate::ModerateAsks::Ban && asks.get_who().code == "GIL");
    assert!(says("Cancel"), "it asks first");
}

#[test]
fn losing_my_seat_while_my_shares_menu_closes_is_only_that() {
    let mut now = now("BIA screen", &["BIA"]);
    let mut out = now.clone();
    (out.room, out.seat, out.wants, out.at) = (None, Seat::Out, None, None);
    let room = Watched::new();
    Sharing::get(&room.window).set_stand(crate::SharingStand::Live);
    set_motion_preference(MotionPreference::NoPreference);
    for waits in (0..320).step_by(16) {
        room.show(&now);
        pass(300);
        press(&room.window, "Your share, menu");
        pass(300);
        assert!(room.says("Stop sharing"));
        does(&room, &mut now, &Op::Key(slint::platform::Key::Escape));
        pass(waits);
        room.inside.show(&room.window, &out, &Pictures::default());
        pass(300);
        assert!(!room.says("Stop sharing") && !room.says("Your share, menu"));
    }
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn a_room_that_goes_with_a_menu_open_leaves_the_next_one_its_keyboard_and_its_menus() {
    let room = Watched::new();
    let mut now = now("BIA screen,LEO camera", &["BIA", "LEO", "RAFA"]);
    now.link = Link::Live;
    room.show(&now);
    pass(300);
    press(&room.window, "Stream settings");
    pass(300);
    assert!(Floating::get(&room.window).get_menu_open());
    room.window.set_open("".into());
    pass(200);
    assert!(!Floating::get(&room.window).get_menu_open());
    room.window.set_open("SOFA".into());
    room.show(&now);
    pass(300);
    press(&room.window, "Full screen");
    pass(500);
    assert!(Watching::get(&room.window).get_filled());
    does(&room, &mut now, &Op::Key(slint::platform::Key::Escape));
    pass(500);
    assert!(!Watching::get(&room.window).get_filled());
}
