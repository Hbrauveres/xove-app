//! What moves together stays together: the people, the stage and the cloth behind them, in every frame on the way.
use crate::{
    App, Squares, Watching,
    room::tests::{Watched, now, place, settle},
    rooms::tests::press,
};
use i_slint_backend_testing::{MotionPreference, mock_elapsed_time, set_motion_preference};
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
