//! Xovê's logo in squares when who it looks for isn't there: its eye closes and its ring shrinks into a small magnifying
//! glass inside its four corners. It looks around, grows back into the ring, and a red question mark lights up in the
//! eye's place.
use crate::ambilight::Picture;
use slint::Rgba8Pixel;
use std::f64::consts::FRAC_1_SQRT_2;

/// Squares across the picture, and from the middle of one to the next one's in the logo's own drawing.
const LOST_ACROSS: u32 = 41;
const STEP: f64 = 4.13;
/// How long all of it takes, in seconds. After that it's still.
pub const LOST_FOR: f64 = 3.7;
const WHITE: [f64; 3] = [255.0, 255.0, 255.0];
const RED: [f64; 3] = [255.0, 79.0, 77.0];
/// How solid the last point of each side is, which keeps the squares apart.
const GAP: f64 = 0.45;
/// All of it is lines of one softness: whole in the middle, and out over this much at their edge.
const SOFT: f64 = STEP * 1.35;
/// Where each shape is, from the middle, and half of how wide it is.
const CORNERS: [f64; 3] = [66.0, 67.0, 43.0];
const LINE_HALF: f64 = 5.4;
const EYE: f64 = 29.4;
/// The ring as the logo's and as the glass's: how far from its middle, and half of how wide.
const RING: [f64; 2] = [45.0, 22.0];
const RING_HALF: [f64; 2] = [LINE_HALF, 4.9];
/// The handle is apart from the lens: this far from the middle of its line, this long and half this wide.
const HANDLE_FROM: f64 = 18.5;
const HANDLE: f64 = 18.0;
const HANDLE_HALF: f64 = 6.2;
/// How far up and to the left the glass is at rest.
const ASIDE: f64 = 8.0;
/// When each thing begins, and for how long: the eye closes, the ring shrinks into the glass, and grows back.
const CLOSES: [f64; 2] = [0.3, 0.25];
const SHRINKS: [f64; 2] = [0.4, 0.5];
const GROWS: [f64; 2] = [2.75, 0.5];

/// The question mark: most of a circle, from its left over the top to its foot, a short stem and a dot. How wide the
/// circle is, where the dot is, and half of how wide the line and the dot are.
const HOOK: f64 = STEP * 3.0;
const DOT: f64 = STEP * 5.5;
const DOT_HALF: f64 = 5.2;
/// When it lights up, and its flicker: how long after that, and how bright. Its light is on what's inside the ring, less
/// the further from it.
const ASKS_AT: f64 = 3.25;
const FLICKER: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [0.06, 1.0],
    [0.13, 0.15],
    [0.2, 0.9],
    [0.27, 0.4],
    [0.36, 1.0],
];
const LIGHT: f64 = 0.16;
const LIGHT_REACHES: f64 = 6.0;
/// Where the glass goes to look, from where it's at rest, and when it begins and how long that takes.
const LOOKS: [[f64; 2]; 5] = [[0.0, 0.0], [-9.0, 3.0], [3.0, -10.0], [9.0, 2.0], [0.0, 0.0]];
const LOOKS_AT: f64 = 1.0;
const LOOKS_FOR: f64 = 1.7;

fn soft(at: f64) -> f64 {
    let at = at.clamp(0.0, 1.0);
    at * at * (3.0 - 2.0 * at)
}

/// How far something has come that begins at one moment and takes so long.
fn since([from, long]: [f64; 2], now: f64) -> f64 {
    soft((now - from) / long)
}

fn mixed([from, to]: [f64; 2], part: f64) -> f64 {
    from + (to - from) * part
}

/// Where everything is at one moment.
struct Stands {
    /// How much of a magnifying glass it is, and where its middle is.
    glass: f64,
    middle: [f64; 2],
    eye: f64,
    lit: f64,
}

impl Stands {
    fn at(now: f64) -> Self {
        let glass = since(SHRINKS, now) * (1.0 - since(GROWS, now));
        let way = (now - LOOKS_AT) / LOOKS_FOR * (LOOKS.len() - 1) as f64;
        let leg = (way.floor().max(0.0) as usize).min(LOOKS.len() - 2);
        let part = soft(way - leg as f64);
        let middle = [0, 1].map(|side| mixed([LOOKS[leg][side], LOOKS[leg + 1][side]], part) - ASIDE * glass);
        let on = now - ASKS_AT;
        let lit = match FLICKER.iter().position(|step| step[0] > on) {
            _ if on < 0.0 => 0.0,
            None => 1.0,
            Some(next) => {
                let ([from, dim], [to, bright]) = (FLICKER[next - 1], FLICKER[next]);
                mixed([dim, bright], (on - from) / (to - from))
            }
        };
        Self {
            glass,
            middle,
            eye: 1.0 - since(CLOSES, now),
            lit,
        }
    }

    /// The colour of a place and how solid it is, when there's anything there.
    fn square(&self, [x, y]: [f64; 2]) -> Option<([f64; 3], f64)> {
        let [u, v] = [x - self.middle[0], y - self.middle[1]];
        let far = u.hypot(v);
        let corner = {
            let (at, [side, other, end]) = ([x.abs(), y.abs()], CORNERS);
            let away = to_line(at, [side, other], [side, end]).min(to_line(at, [side, other], [end, other]));
            covers(away, LINE_HALF)
        };
        let radius = mixed(RING, self.glass);
        let ring = covers((far - radius).abs(), mixed(RING_HALF, self.glass));
        let handle = if self.glass > 0.0 {
            // Along it, and across it.
            let [along, across] = [u + v, (u - v).abs()].map(|way| way * FRAC_1_SQRT_2);
            let from = radius + HANDLE_FROM;
            let past = along - along.clamp(from, from + HANDLE * self.glass);
            covers(past.hypot(across), HANDLE_HALF) * (self.glass * 1.5 - 0.5).max(0.0)
        } else {
            0.0
        };
        let eye = if self.eye > 0.0 {
            covers(far, EYE * self.eye)
        } else {
            0.0
        };
        let (asks, light) = if self.lit > 0.0 {
            let out = from_question([x, y]);
            let light = LIGHT * (-out.max(0.0) / LIGHT_REACHES).exp();
            (covers(out, 0.0), if far < radius { light } else { 0.0 })
        } else {
            (0.0, 0.0)
        };
        let white = ring.max(handle).max(corner);
        let red = eye.max(asks.max(light) * self.lit);
        let most = white.max(red);
        let is_red = red > white || (corner >= white && x > 0.0 && y < 0.0);
        (most > 0.03).then_some((if is_red { RED } else { WHITE }, most))
    }
}

/// How much of a square is in a line this wide.
fn covers(far: f64, half: f64) -> f64 {
    ((half - far) / SOFT + 0.5).clamp(0.0, 1.0)
}

/// How far a place is from the question mark's edge: less than nothing inside it.
fn from_question([x, y]: [f64; 2]) -> f64 {
    let down = y + HOOK;
    // Its circle is open at the lower left, and ends where the stem begins.
    let hook = if x < 0.0 && down > 0.0 {
        (x + HOOK).hypot(down).min(x.hypot(down - HOOK))
    } else {
        (x.hypot(down) - HOOK).abs()
    };
    let line = hook.min(to_line([x, y], [0.0, 0.0], [0.0, STEP])) - LINE_HALF;
    line.min(x.abs().max((y - DOT).abs()) - DOT_HALF)
}

/// How far a place is from a line. One of no length is a point.
fn to_line([x, y]: [f64; 2], from: [f64; 2], to: [f64; 2]) -> f64 {
    let way = [to[0] - from[0], to[1] - from[1]];
    let long = way[0] * way[0] + way[1] * way[1];
    let along = ((x - from[0]) * way[0] + (y - from[1]) * way[1]) / if long > 0.0 { long } else { 1.0 };
    let along = along.clamp(0.0, 1.0);
    (x - from[0] - along * way[0]).hypot(y - from[1] - along * way[1])
}

/// It at this many seconds, with squares as large as fit in `wide` of the screen's points.
pub fn lost(wide: u32, now: f64) -> Picture {
    let point = (f64::from(wide) / f64::from(LOST_ACROSS)).round().max(2.0) as u32;
    let side = LOST_ACROSS * point;
    let stands = Stands::at(now);
    let cell = |at: u32| (f64::from(at) - f64::from(LOST_ACROSS / 2)) * STEP;
    let squares: Vec<_> = (0..LOST_ACROSS * LOST_ACROSS)
        .map(|index| stands.square([cell(index % LOST_ACROSS), cell(index / LOST_ACROSS)]))
        .collect();
    let mut picture = Picture::new(side, side);
    for (index, drawn) in picture.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as u32 % side, index as u32 / side);
        let Some((colour, solid)) = squares[(y / point * LOST_ACROSS + x / point) as usize] else {
            continue;
        };
        let last = x % point == point - 1 || y % point == point - 1;
        let edge = solid * GAP;
        let solid = if last {
            edge
        } else {
            1.0 - (1.0 - solid) * (1.0 - edge)
        };
        let [r, g, b] = colour.map(|part| (part * solid).round() as u8);
        *drawn = Rgba8Pixel {
            r,
            g,
            b,
            a: (solid * 255.0).round() as u8,
        };
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(now: f64, column: i32, row: i32) -> Option<&'static str> {
        let picture = lost(LOST_ACROSS * 3, now);
        let of = |cell: i32| (cell + LOST_ACROSS as i32 / 2) as u32 * 3;
        let point = picture.as_slice()[(of(row) * picture.width() + of(column)) as usize];
        (point.a > 100).then_some(if point.g < 128 { "red" } else { "white" })
    }

    /// Its four corners, which never move, and nothing touches them.
    fn has_its_corners(now: f64) {
        for (column, row, colour) in [
            (16, -16, "red"),
            (-16, -16, "white"),
            (-16, 16, "white"),
            (16, 16, "white"),
        ] {
            assert_eq!(is(now, column, row), Some(colour), "{column} {row} at {now}");
        }
        assert_eq!(is(now, 13, 13), None, "at {now}");
    }

    #[test]
    fn it_begins_as_the_logo() {
        has_its_corners(0.0);
        assert_eq!(is(0.0, 0, 0), Some("red"));
        assert_eq!(is(0.0, 11, 0), Some("white"));
    }

    #[test]
    fn it_is_a_small_magnifying_glass_on_its_way() {
        for now in [1.0, 1.43, 1.85, 2.28, 2.7] {
            has_its_corners(now);
        }
        assert_eq!(is(1.0, -2, -2), None, "its eye is closed");
        assert_eq!(is(1.0, 11, 0), None, "its ring is smaller");
        assert_eq!(is(1.0, 3, -2), Some("white"));
        // From the lens to its handle: the lens, nothing, and the handle.
        assert_eq!(
            [2, 3, 7].map(|at| is(1.0, at, at)),
            [Some("white"), None, Some("white")]
        );
    }

    #[test]
    fn it_ends_as_the_logo_with_a_red_question_mark_for_an_eye() {
        has_its_corners(LOST_FOR);
        assert_eq!(is(LOST_FOR, 11, 0), Some("white"));
        assert_eq!(is(LOST_FOR, 0, -6), Some("red"));
        assert_eq!(is(LOST_FOR, 0, 1), Some("red"));
        assert_eq!(is(LOST_FOR, 0, 3), None, "between its stem and its dot");
        assert_eq!(is(LOST_FOR, 0, 6), Some("red"));
        assert_eq!(is(LOST_FOR, -2, -1), None, "the hook is open here");
    }

    #[test]
    fn it_looks_around_and_then_is_still() {
        let at = |now| lost(123, now);
        assert_ne!(at(1.3).as_bytes(), at(1.7).as_bytes());
        assert_eq!(at(LOST_FOR).as_bytes(), at(60.0).as_bytes());
    }

    #[test]
    fn its_squares_are_whole_points_of_the_screen() {
        assert_eq!([132, 158, 20].map(|wide| lost(wide, 9.0).width()), [123, 164, 82]);
    }
}
