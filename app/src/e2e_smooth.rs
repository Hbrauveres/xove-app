//! What moves together stays together: the people, the stage and the cloth behind them, in every frame on the way.
use crate::{
    App, Squares, Watching,
    room::{
        chat::tests::Talked,
        tests::{Watched, now, place, settle},
    },
    rooms::tests::press,
};
use i_slint_backend_testing::{ElementQuery, MotionPreference, mock_elapsed_time, set_motion_preference};
use slint::{ComponentHandle, Global, LogicalSize, Model};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(16);
const ALL: &str = "BIA screen,LEO camera,RAFA screen";

fn room(streams: &str, wide: f32) -> Watched {
    let room = Watched::new();
    room.show(&now(streams, &["BIA", "LEO", "RAFA"]));
    if streams.contains(',') {
        press(&room.window, "Multiview");
    }
    sized(&room, wide, 720.0);
    settle();
    room
}

fn sized(room: &Watched, wide: f32, tall: f32) {
    room.window.window().set_size(LogicalSize::new(wide, tall));
    // As before each frame, and no time goes by.
    mock_elapsed_time(Duration::ZERO);
}

/// The people's right edge, the stream's place, and the room the cloth makes for it.
fn seen(room: &Watched) -> (f32, [f32; 4], [f32; 4]) {
    let squares = Squares::get(&room.window);
    let people = squares.get_people();
    let hole = squares.get_streams().row_data(0).unwrap();
    (
        people.x + people.width,
        place(&room.window, "Bia's screen"),
        [hole.x, hole.y, hole.width, hole.height],
    )
}

/// How far each of these has gone, of its whole way.
fn along(from: f32, now: f32, to: f32) -> f32 {
    if (to - from).abs() < 0.5 {
        return f32::NAN;
    }
    (now - from) / (to - from)
}

fn folds_in_one_movement(streams: &str) {
    let room = room(streams, 1280.0);
    set_motion_preference(MotionPreference::NoPreference);
    for folded in [true, false] {
        let from = seen(&room);
        Watching::get(&room.window).invoke_set_folded(folded);
        let mut frames = Vec::new();
        for _ in 0..40 {
            mock_elapsed_time(FRAME);
            frames.push(seen(&room));
        }
        let to = *frames.last().unwrap();
        assert!((to.0 - from.0).abs() > 100.0, "the people folded");
        for (at, (people, stream, cloth)) in frames.iter().enumerate() {
            let gone = along(from.0, *people, to.0);
            for side in 0..4 {
                let its = along(from.1[side], stream[side], to.1[side]);
                assert!(
                    its.is_nan() || (its - gone).abs() < 0.02,
                    "{} ms: the people went {gone}, and side {side} of the stream {its}",
                    (at + 1) * 16
                );
                assert!((stream[side] - cloth[side]).abs() < 1.5, "the cloth is with it");
            }
        }
        assert_eq!(frames[22], to, "it ends when the people do");
    }
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn one_stream_goes_with_the_people_when_they_fold() {
    folds_in_one_movement("BIA screen");
}

#[test]
fn many_go_with_the_people_when_they_fold() {
    folds_in_one_movement(ALL);
}

#[test]
fn held_by_its_edge_nothing_takes_a_step_and_let_go_it_glides_there() {
    let room = room("BIA screen", 1280.0);
    set_motion_preference(MotionPreference::NoPreference);
    let watching = Watching::get(&room.window);
    let hold = |held| {
        App::get(&room.window).invoke_hold(held);
        watching.invoke_edge_held(held);
    };
    let part = || App::get(&room.window).get_part();
    assert_eq!(part(), 1.0);
    hold(true);
    let mut last = seen(&room);
    for step in 1..=160 {
        sized(&room, 1280.0 + 4.0 * step as f32, 720.0 + 2.25 * step as f32);
        let now = seen(&room);
        assert_eq!(part(), 1.0);
        assert_eq!(now.0, last.0, "the people stay as wide as they are");
        for side in 0..4 {
            let by = now.1[side] - last.1[side];
            assert!((-0.1..=4.1).contains(&by), "{step}: side {side} went by {by}");
            assert!((now.1[side] - now.2[side]).abs() < 0.1, "the cloth is with it");
        }
        last = now;
    }
    hold(false);
    let from = last;
    for frame in 0..30 {
        mock_elapsed_time(FRAME);
        let now = seen(&room);
        let by = now.0 - last.0;
        assert!(
            (-0.1..=8.0).contains(&by),
            "frame {frame}: the people grew by {by}"
        );
        assert!((now.1[0] - now.2[0]).abs() < 0.6, "the cloth is with the stream");
        last = now;
    }
    assert_eq!(part(), 1.2);
    assert!(last.0 > from.0 + 30.0, "it's there");
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn many_keep_their_rows_while_the_edge_is_held() {
    let room = room(ALL, 1280.0);
    let watching = Watching::get(&room.window);
    let rows = || {
        let tops = ["Bia's screen", "Leo's camera", "Rafa's screen"]
            .map(|what| place(&room.window, what)[1].round());
        [tops[1] == tops[0], tops[2] == tops[0]]
    };
    let before = rows();
    watching.invoke_edge_held(true);
    sized(&room, 1280.0, 1300.0);
    assert_eq!(rows(), before);
    watching.invoke_edge_held(false);
    settle();
    let after = rows();
    assert_ne!(after, before, "let go, they take the best places");
}

/// How tall the chat shows, and its first message (0 where nothing of it does), the streams' right edge, and that of what
/// follows them.
fn beside(talk: &Talked, stream: &str) -> [f32; 4] {
    let query = |piece: &str| {
        ElementQuery::from_root(talk.window())
            .match_inherits(piece)
            .find_first()
    };
    let panel = query("ChatPanel");
    let back = panel.and_then(|panel| {
        panel
            .query_descendants()
            .match_inherits("PeopleBack")
            .find_first()
    });
    let [x, _, wide, _] = place(talk.window(), stream);
    let switch = query("ViewSwitch").unwrap();
    [
        // Hidden, it's at its top, and nobody sees it.
        back.map_or(HEAD, |back| back.size().height),
        query("ChatMessage").map_or(0.0, |one| one.size().height),
        x + wide,
        switch.absolute_position().x + switch.size().width,
    ]
}

/// The chat's top, which it folds into.
const HEAD: f32 = 70.0;

/// Each goes one way, by no more than `most` in a frame, and there's no frame on the way where nothing moves.
fn goes_one_way(what: &str, frames: &[[f32; 4]], most: f32) {
    let moves = |from: &[f32; 4], to: &[f32; 4]| [0, 2, 3].map(|one| to[one] - from[one]);
    let whole = moves(&frames[0], frames.last().unwrap());
    let last = frames.len()
        - 1
        - frames
            .iter()
            .rev()
            .take_while(|one| *one == frames.last().unwrap())
            .count();
    let first = frames.iter().take_while(|one| **one == frames[0]).count();
    for (at, pair) in frames.windows(2).enumerate() {
        let now = moves(&pair[0], &pair[1]);
        for (by, whole) in now.iter().zip(whole) {
            assert!(
                by * whole.signum() > -0.05,
                "{what}, frame {at}: it went back by {by}"
            );
            assert!(by.abs() <= most, "{what}, frame {at}: it jumped by {by}");
        }
        if at >= first && at < last {
            assert!(
                now.iter().any(|by| by.abs() > 0.02),
                "{what}, frame {at}: everything stopped"
            );
        }
        let tall = [pair[0][1], pair[1][1]];
        assert!(
            tall[0] == tall[1] || tall.contains(&0.0),
            "{what}, frame {at}: its words were wrapped again"
        );
    }
}

fn opens_in_one_movement(many: bool) {
    let talk = Talked::new(ALL);
    for at in 0..30 {
        talk.says(
            &format!("B{at}"),
            "LEO",
            "words enough to go on in another line of the chat",
        );
    }
    if many {
        press(talk.window(), "Multiview");
    }
    settle();
    let stream = if many { "Leo's camera" } else { "Bia's screen" };
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(talk.window()).set_still(false);
    for open in [false, true] {
        let frame = || beside(&talk, stream);
        let mut frames = vec![frame()];
        talk.shown().invoke_set_open(open);
        for _ in 0..80 {
            mock_elapsed_time(FRAME);
            frames.push(frame());
        }
        let (from, to) = (frames[0], frames[80]);
        assert!((to[0] - from[0]).abs() > 400.0 && (to[2] - from[2]).abs() > 100.0);
        goes_one_way(if open { "opens" } else { "hides" }, &frames, 80.0);
        if !many {
            // The switch ends where the stream does, but for what it keeps free beside the buttons in the middle.
            for (at, one) in frames.iter().enumerate() {
                assert!((one[3] - one[2]).abs() < 4.0, "{at}: {} {}", one[2], one[3]);
            }
        }
        // The order that was approved: first the room for it, then the chat; and the other way around.
        let (chat, streams) = (frames[18][0] - from[0], frames[18][2] - from[2]);
        if open {
            assert!(chat == 0.0 && streams.abs() > 50.0);
        } else {
            assert!(chat.abs() > 300.0 && streams == 0.0);
        }
    }
    set_motion_preference(MotionPreference::Reduced);
}

#[test]
fn the_chat_opens_and_hides_in_one_movement_with_one_stream() {
    opens_in_one_movement(false);
}

#[test]
fn the_chat_opens_and_hides_in_one_movement_with_many() {
    opens_in_one_movement(true);
}

#[test]
fn a_message_that_comes_while_the_chat_opens_only_lifts_the_others() {
    let talk = Talked::new("BIA screen");
    for at in 0..30 {
        talk.says(&format!("B{at}"), "LEO", &format!("line {at}"));
    }
    talk.shown().invoke_set_open(false);
    settle();
    set_motion_preference(MotionPreference::NoPreference);
    crate::Scene::get(talk.window()).set_still(false);
    talk.types("BIA", true);
    talk.shown().invoke_set_open(true);
    let top = || place(talk.window(), "Leo: line 29")[1];
    let (mut last, first) = (top(), top());
    for frame in 0..80 {
        if frame == 40 {
            talk.says("C1", "BIA", "starting in a minute");
        }
        mock_elapsed_time(FRAME);
        let now = top();
        assert!(
            (-16.0..=0.05).contains(&(now - last)),
            "frame {frame}: {}",
            now - last
        );
        last = now;
    }
    assert!(last < first - 30.0, "{last} {first}");
    set_motion_preference(MotionPreference::Reduced);
}
