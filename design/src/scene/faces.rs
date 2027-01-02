//! Xovê's logo in squares when it says something: that an update is needed or on its way, or how something ended. Its
//! shape is the everyday logo's (`logo.rs`), which doesn't change: what's in its eye does, and its colour.
use super::{
    logo::{ACROSS, PICTURE},
    sheet::{BLUE, Colour, GREEN, RED, Sheet, WHITE, YELLOW, soft},
};
use crate::ambilight::Picture;
use std::f64::consts::PI;

/// From the middle of one square to the next one's, in the logo's own drawing, which is 146 tall.
pub(super) const STEP: f64 = 5.84;
const TALL: f64 = 146.0;
/// From the middle square to the picture's first one.
pub(super) const AROUND: i32 = PICTURE as i32 / 2;
/// Where the two arrows of an update are at rest, and how much they turn in a second.
pub const RESTS: f64 = PI / 4.0;
pub const TURNS: f64 = PI * 0.9;

/// What the logo says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    /// Nothing: it's only Xovê.
    #[default]
    Xove,
    /// A blue eye and corner, and two arrows for its ring.
    Update,
    /// A green check.
    Done,
    /// A yellow "!": it asks before it goes on.
    Asks,
    /// A red X, and all four corners red: one alone is the everyday logo.
    Failed,
}

/// One of them, and whose: `plain` is Xovê Stage's, which has no red of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Says {
    pub face: Face,
    pub plain: bool,
}

impl Says {
    fn colour(self) -> Colour {
        match self.face {
            Face::Done => GREEN,
            Face::Asks => YELLOW,
            Face::Failed => RED,
            _ if self.plain => WHITE,
            Face::Update => BLUE,
            Face::Xove => RED,
        }
    }
}

/// How far everything is: `came` is how much of it has come, from its middle outwards, `turn` where its arrows are, and
/// `mark` how much of its check or its "!" is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    pub came: f64,
    pub turn: f64,
    pub mark: f64,
}

impl Stands {
    /// All of it, at rest.
    #[cfg(test)]
    pub const WHOLE: Self = Self {
        came: 1.0,
        turn: RESTS,
        mark: 1.0,
    };

    /// This much has come. What's in its eye is drawn once there's an eye.
    pub fn came(came: f64, turn: f64) -> Self {
        Self {
            came,
            turn,
            mark: soft((came - 0.35) / 0.6),
        }
    }
}

/// The logo with squares of `point` of the screen's points, as big as `logo::logo`'s.
pub fn face(says: Says, point: u32, at: Stands) -> Picture {
    let mut sheet = Sheet::new([PICTURE as i32; 2], point);
    for row in -AROUND..=AROUND {
        for column in -AROUND..=AROUND {
            let place = [column, row].map(|cell| f64::from(cell) * STEP);
            let Some((colour, solid)) = square(says, place, at.turn, at.mark) else {
                continue;
            };
            let here = (at.came * 1.8 - place[0].hypot(place[1]) / TALL).clamp(0.0, 1.0);
            let solid = solid * soft(here) * here;
            if solid >= 0.01 {
                sheet.put([column + AROUND, row + AROUND], colour, solid);
            }
        }
    }
    sheet.picture()
}

/// The colour and how solid it is, when there's any of it there.
pub(super) fn square(says: Says, [x, y]: [f64; 2], turn: f64, mark: f64) -> Option<(Colour, f64)> {
    let far = x.hypot(y);
    let corner = {
        let at = [x.abs(), y.abs()];
        1.12 - to_line(at, [66.0, 68.0], [66.0, 45.0]).min(to_line(at, [66.0, 68.0], [43.0, 68.0])) / 9.5
    };
    let line = |away: f64| 1.12 - away / 8.5;
    let eye = match says.face {
        Face::Xove => (29.4 + 5.6 - far) / 11.0,
        Face::Update => (16.5 + 5.6 - far) / 11.0,
        Face::Failed => {
            let falls = to_line([x, y], [-19.0, -19.0], [19.0, 19.0]);
            line(falls.min(to_line([x, y], [-19.0, 19.0], [19.0, -19.0])))
        }
        Face::Done => line(check([x, y], mark)),
        Face::Asks => {
            let stroke = to_line([x, y], [0.0, -21.0], [0.0, -21.0 + 25.0 * mark]);
            let dot = if mark > 0.8 {
                to_line([x, y], [0.0, 20.0], [0.0, 20.1])
            } else {
                f64::MAX
            };
            line(stroke.min(dot))
        }
    };
    let ring = if says.face == Face::Update {
        arrows([x, y], turn)
    } else {
        1.12 - (far - 45.0).abs() / 9.5
    };
    let most = eye.max(ring).max(corner).min(1.0);
    if most <= 0.04 {
        return None;
    }
    let in_colour = (eye >= ring && eye >= corner)
        || (corner > ring && ((x > 0.0 && y < 0.0) || says.face == Face::Failed));
    let colour = if in_colour { says.colour() } else { WHITE };
    Some((colour, (most * 1.1).min(1.0)))
}

/// A check is drawn as a hand does, its short side first.
fn check(at: [f64; 2], mark: f64) -> f64 {
    let short = (mark * 3.0).min(1.0);
    let long = (mark * 1.5 - 0.5).max(0.0);
    let first = to_line(at, [-19.0, 1.0], [-19.0 + 13.0 * short, 1.0 + 13.0 * short]);
    if long > 0.0 {
        first.min(to_line(
            at,
            [-6.0, 14.0],
            [-6.0 + 25.0 * long, 14.0 - 28.0 * long],
        ))
    } else {
        first
    }
}

/// How much of the two arrows is at this place. Each is an arc and a head, and the second is the first half a turn on.
fn arrows([x, y]: [f64; 2], turn: f64) -> f64 {
    let one = |half: f64| {
        let (sin, cos) = (-turn - half).sin_cos();
        let (along, down) = (x * cos - y * sin, x * sin + y * cos);
        let mut angle = down.atan2(along).to_degrees();
        if angle < -120.0 {
            angle += 360.0;
        }
        let far = along.hypot(down);
        let past = if angle < 0.0 {
            -angle
        } else {
            (angle - 96.0).max(0.0)
        };
        let arc = 1.12 - (far - 45.0).hypot(past * 0.785) / 8.5 * if past > 0.0 { 1.25 } else { 1.0 };
        // The head: from 94 to 136 degrees, wide at its back and closing to its point.
        if angle <= 90.0 || angle >= 142.0 {
            return arc;
        }
        let half_wide = 17.0 * (1.0 - (angle - 94.0) / 42.0);
        let head = ((half_wide + 3.0 - (far - 47.0).abs()) / 5.0)
            .min((angle - 90.0) / 5.0)
            .min((142.0 - angle) / 5.0);
        arc.max(head)
    };
    one(0.0).max(one(PI)).max(0.0)
}

/// How far a place is from a line. One of no length is a point: a mark begins as one.
fn to_line([x, y]: [f64; 2], from: [f64; 2], to: [f64; 2]) -> f64 {
    let way = [to[0] - from[0], to[1] - from[1]];
    let long = way[0] * way[0] + way[1] * way[1];
    let along = if long > 0.0 {
        (((x - from[0]) * way[0] + (y - from[1]) * way[1]) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (x - from[0] - along * way[0]).hypot(y - from[1] - along * way[1])
}

/// The most points a square can have for the logo to be about this tall.
pub fn face_point(tall: f64) -> u32 {
    ((tall / f64::from(ACROSS)).round() as u32).max(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Face; 5] = [Face::Xove, Face::Update, Face::Done, Face::Asks, Face::Failed];

    /// The colour of each square, by its place from the middle one: what's nearly solid, and nothing else.
    fn colours(face_: Face, plain: bool, at: Stands) -> impl Fn(i32, i32) -> Option<&'static str> {
        let picture = face(Says { face: face_, plain }, 3, at);
        move |column, row| {
            let of = |cell: i32| (cell + AROUND) as u32 * 3;
            let point = picture.as_slice()[(of(row) * picture.width() + of(column)) as usize];
            (point.a > 100).then_some(match [point.r, point.g, point.b] {
                [r, g, b] if r == g && g == b => "white",
                [r, g, b] if b > r && b > g => "blue",
                [r, g, b] if g > r && g > b => "green",
                [r, g, _] if g > r / 2 => "yellow",
                _ => "red",
            })
        }
    }

    const CORNERS: [[i32; 2]; 4] = [[11, -11], [-11, -11], [-11, 11], [11, 11]];

    #[test]
    fn each_says_its_own_thing_in_its_own_colour() {
        for (one, eye, corners) in [
            (Face::Xove, "red", ["red", "white", "white", "white"]),
            (Face::Update, "blue", ["blue", "white", "white", "white"]),
            (Face::Done, "green", ["green", "white", "white", "white"]),
            (Face::Asks, "yellow", ["yellow", "white", "white", "white"]),
            (Face::Failed, "red", ["red"; 4]),
        ] {
            let is = colours(one, false, Stands::WHOLE);
            // A check's own middle is beside the logo's.
            let middle = if one == Face::Done { [-1, 2] } else { [0, 0] };
            assert_eq!(is(middle[0], middle[1]), Some(eye), "{one:?}");
            assert_eq!(CORNERS.map(|[x, y]| is(x, y)), corners.map(Some), "{one:?}");
            assert_eq!(is(16, 0), None);
        }
    }

    #[test]
    fn xove_stage_has_no_red_of_its_own() {
        for one in [Face::Xove, Face::Update] {
            let is = colours(one, true, Stands::WHOLE);
            for row in -AROUND..=AROUND {
                for column in -AROUND..=AROUND {
                    assert!(matches!(is(column, row), None | Some("white")), "{one:?}");
                }
            }
        }
        // But how something ended is the same in both.
        assert_eq!(colours(Face::Failed, true, Stands::WHOLE)(0, 0), Some("red"));
    }

    #[test]
    fn an_update_has_two_arrows_half_a_turn_apart() {
        let same = |one: &Picture, other: &Picture| {
            one.as_slice()
                .iter()
                .zip(other.as_slice())
                .all(|(one, other)| one.a.abs_diff(other.a) <= 1)
        };
        let at = |turn| {
            let says = Says {
                face: Face::Update,
                plain: false,
            };
            face(
                says,
                3,
                Stands {
                    turn,
                    ..Stands::WHOLE
                },
            )
        };
        assert!(same(&at(RESTS), &at(RESTS + PI)));
        assert!(!same(&at(RESTS), &at(RESTS + PI / 2.0)));
        // There's room between them.
        let is = colours(Face::Update, false, Stands::WHOLE);
        let ring: Vec<bool> = (0..72)
            .map(|step| {
                let (sin, cos) = (f64::from(step) * PI / 36.0).sin_cos();
                is((7.7 * cos).round() as i32, (7.7 * sin).round() as i32).is_some()
            })
            .collect();
        let gaps = (0..72).filter(|at| ring[*at] && !ring[(at + 1) % 72]).count();
        assert_eq!(gaps, 2);
    }

    #[test]
    fn it_comes_from_its_middle_outwards() {
        for one in ALL {
            let solid = |came: f64, column: i32, row: i32| {
                let says = Says {
                    face: one,
                    plain: false,
                };
                let picture = face(
                    says,
                    3,
                    Stands {
                        came,
                        ..Stands::WHOLE
                    },
                );
                let of = |cell: i32| (cell + AROUND) as u32 * 3;
                picture.as_slice()[(of(row) * picture.width() + of(column)) as usize].a
            };
            let middle = |came: f64| (-3..=3).map(|row| solid(came, 0, row)).max();
            assert!(middle(0.45) > Some(solid(0.45, -11, -11)), "{one:?}");
            assert_eq!(middle(0.0), Some(0));
            assert!(solid(1.0, -11, -11) > 200);
        }
    }

    #[test]
    fn a_check_and_a_warning_are_drawn_in_front_of_you() {
        let drawn = |one, mark| {
            let is = colours(
                one,
                false,
                Stands {
                    mark,
                    ..Stands::WHOLE
                },
            );
            move |column, row| is(column, row).is_some()
        };
        // The short side first, and then the long one.
        let [begun, half, whole] = [0.0, 0.34, 1.0].map(|mark| drawn(Face::Done, mark));
        assert!(begun(-3, 0) && !begun(-1, 2));
        assert!(half(-1, 2) && !half(3, -2));
        assert!(whole(-1, 2) && whole(3, -2));
        // A mark of no length is one square, and not a whole eye or none.
        let [begun, whole] = [0.0, 1.0].map(|mark| drawn(Face::Asks, mark));
        assert!(begun(0, -4) && !begun(0, 0) && !begun(0, 4));
        assert!(whole(0, -4) && whole(0, 0) && whole(0, 4) && !whole(0, 2));
    }

    #[test]
    fn nothing_of_it_is_ever_a_wrong_number() {
        for one in ALL {
            for step in 0..=20 {
                let at = Stands::came(f64::from(step) / 20.0, f64::from(step));
                for row in -AROUND..=AROUND {
                    for column in -AROUND..=AROUND {
                        let place = [column, row].map(|cell| f64::from(cell) * STEP);
                        let says = Says {
                            face: one,
                            plain: false,
                        };
                        if let Some((_, solid)) = square(says, place, at.turn, at.mark) {
                            assert!((0.0..=1.0).contains(&solid), "{one:?} {solid}");
                        }
                    }
                }
            }
        }
    }
}
