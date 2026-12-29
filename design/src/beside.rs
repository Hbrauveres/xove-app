//! What a room's picture gives the bar on the left: the colour of the bar's edge beside the room that's open, and the
//! glow around the room I'm in.
use crate::ambilight::{Light, Picture, average, blurred};
use slint::{Color, Rgba8Pixel};

/// For a room with no picture: the red of the logo (`logo-red`). For a picture with no colour: a soft white.
const RED: [f32; 3] = [239.0 / 255.0, 75.0 / 255.0, 75.0 / 255.0];
const WHITE: [f32; 3] = [172.0 / 255.0, 172.0 / 255.0, 180.0 / 255.0];

/// The picture is read in this many squares on each side.
const READ: usize = 16;
/// Colours are put together by their hue, in this many groups: the one with the most colour gives the edge's.
const HUES: usize = 12;
/// Less colour than this, all together, is none.
const PLAIN: f32 = 0.003;
/// How bright the edge's colour is made, and how far from grey at least: a pale photo's light has a colour too.
const BRIGHT: f32 = 0.88;
const CLEAR: f32 = 0.55;

/// The room in the glow's picture, and how far the glow goes past it. `rail.slint` has the same shape.
const ROOM: usize = 30;
const PAST: usize = 12;
/// The light starts a little outside the room, and is blurred by this much.
const OUT: usize = 2;
const BLUR: f32 = 5.0;
/// Over how much of its end it's faded to nothing, so nothing is cut.
const END: f32 = 5.0;
const STRENGTH: f32 = 0.8;
/// More colour, and at least this bright on average.
const COLOUR: f32 = 1.7;
const LEAST: f32 = 0.6;
const LIT: f32 = 1.35;
const DARK: f32 = 0.06;

/// The colour of the bar's edge beside this room: the picture's main one, white when it has none, and red under a room
/// with only its letters.
pub fn tone_of(picture: Option<&Picture>) -> Color {
    let [r, g, b] = picture.and_then(read).map_or(RED, |read| main_colour(&read));
    Color::from_rgb_f32(r, g, b)
}

/// The two colours a wave into this room has: the main one of each half of its picture.
pub fn tones_of(picture: Option<&Picture>) -> [Color; 2] {
    let halves = picture.and_then(read).map_or([RED; 2], |read| {
        [0, READ / 2].map(|from| {
            let half: Vec<_> = read
                .chunks(READ)
                .flat_map(|row| &row[from..from + READ / 2])
                .copied()
                .collect();
            main_colour(&half)
        })
    });
    halves.map(|[r, g, b]| Color::from_rgb_f32(r, g, b))
}

/// The glow around this room, with the room's own place in its middle.
pub fn glow_around(picture: Option<&Picture>) -> Picture {
    let read = picture.and_then(read).map_or([RED; READ * READ], lit);
    let side = ROOM + 2 * PAST;
    let (from, wide) = (PAST - OUT, ROOM + 2 * OUT);
    let mut lights: Vec<Light> = vec![[0.0; 4]; side * side];
    for (index, light) in lights.iter_mut().enumerate() {
        let (column, row) = (index % side, index / side);
        let inside = from..from + wide;
        if inside.contains(&column) && inside.contains(&row) {
            let [r, g, b] = read[(row - from) * READ / wide * READ + (column - from) * READ / wide];
            *light = [r, g, b, 1.0];
        }
    }
    let soft = blurred(&blurred(&lights, BLUR, side, 1), BLUR, side, side);
    let mut made = Picture::new(side as u32, side as u32);
    for (index, (to, soft)) in made.make_mut_slice().iter_mut().zip(soft).enumerate() {
        let to_the_end = |at: usize| at.min(side - 1 - at) as f32 / END;
        let end = to_the_end(index % side).min(1.0) * to_the_end(index / side).min(1.0);
        let [r, g, b, a] = soft.map(|part| (part * STRENGTH * end * 255.0).round() as u8);
        *to = Rgba8Pixel { r, g, b, a };
    }
    made
}

/// The square in the picture's middle in this many points on each side, each the average of what it covers: the graphics
/// card only looks at a few of them, and a photo made that small comes out grainy. Its corners are this round. A smaller
/// picture keeps its size.
pub fn fitted(picture: &Picture, side: usize, corner: usize) -> Picture {
    let (wide, tall) = (picture.width() as usize, picture.height() as usize);
    let whole = wide.min(tall);
    let side = side.min(whole).max(1);
    if whole == 0 {
        return picture.clone();
    }
    let part = |at: usize, from: usize| from + at * whole / side..from + (at + 1) * whole / side;
    let mut made = Picture::new(side as u32, side as u32);
    for (index, to) in made.make_mut_slice().iter_mut().enumerate() {
        let columns = part(index % side, (wide - whole) / 2);
        let rows = part(index / side, (tall - whole) / 2);
        let round = corner.min(side / 2) as f32;
        let [x, y] = [index % side, index / side].map(|at| {
            let from_middle = (at as f32 + 0.5 - side as f32 / 2.0).abs();
            (from_middle - (side as f32 / 2.0 - round)).max(0.0)
        });
        let far = x.hypot(y);
        let inside = if far > 0.0 {
            (round + 0.5 - far).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let [r, g, b, a] =
            average(picture, &columns, &rows).map(|part| (part * inside * 255.0).round() as u8);
        *to = Rgba8Pixel { r, g, b, a };
    }
    made
}

/// The square in the picture's middle, as the bar shows it. None when it's too small to have one.
fn read(picture: &Picture) -> Option<[[f32; 3]; READ * READ]> {
    let (wide, tall) = (picture.width() as usize, picture.height() as usize);
    let side = wide.min(tall);
    let (left, top) = ((wide - side) / 2, (tall - side) / 2);
    let part = |at: usize| at * side / READ..(at + 1) * side / READ;
    let moved = |range: std::ops::Range<usize>, by: usize| range.start + by..range.end + by;
    (side >= READ).then(|| {
        std::array::from_fn(|index| {
            let (columns, rows) = (moved(part(index % READ), left), moved(part(index / READ), top));
            let [r, g, b, _] = average(picture, &columns, &rows);
            [r, g, b]
        })
    })
}

fn main_colour(read: &[[f32; 3]]) -> [f32; 3] {
    let mut groups = [([0.0; 3], 0.0); HUES];
    for colour in read {
        let (most, least) = ends(*colour);
        if most <= least {
            continue;
        }
        let [r, g, b] = *colour;
        let hue = if most == r {
            (g - b) / (most - least)
        } else if most == g {
            2.0 + (b - r) / (most - least)
        } else {
            4.0 + (r - g) / (most - least)
        };
        let weight = (most - least).powi(2);
        let (sum, whole) = &mut groups[(hue.rem_euclid(6.0) / 6.0 * HUES as f32) as usize % HUES];
        for (sum, part) in sum.iter_mut().zip(colour) {
            *sum += part * weight;
        }
        *whole += weight;
    }
    let (sum, whole) = groups
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or_default();
    if whole / (read.len() as f32) < PLAIN {
        return WHITE;
    }
    let colour = sum.map(|part| part / whole);
    let (most, least) = ends(colour);
    let more = (CLEAR * most / (most - least)).max(1.0);
    colour.map(|part| (most - (most - part) * more) * BRIGHT / most)
}

/// The picture's colours as a light: stronger, and bright enough to be seen around a dark picture.
fn lit(read: [[f32; 3]; READ * READ]) -> [[f32; 3]; READ * READ] {
    let bright = read.iter().map(|colour| ends(*colour).0).sum::<f32>() / read.len() as f32;
    if bright < DARK {
        return [WHITE; READ * READ];
    }
    let more = LIT.max(LEAST / bright);
    read.map(|colour| {
        let grey = colour.iter().sum::<f32>() / 3.0;
        colour.map(|part| ((grey + (part - grey) * COLOUR) * more).clamp(0.0, 1.0))
    })
}

fn ends([r, g, b]: [f32; 3]) -> (f32, f32) {
    (r.max(g).max(b), r.min(g).min(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(colour: impl Fn(usize, usize) -> [u8; 3]) -> Picture {
        let mut picture = Picture::new(96, 64);
        for (index, point) in picture.make_mut_slice().iter_mut().enumerate() {
            let [r, g, b] = colour(index % 96, index / 96);
            *point = Rgba8Pixel { r, g, b, a: 255 };
        }
        picture
    }

    fn tone(picture: Option<&Picture>) -> [u8; 3] {
        let tone = tone_of(picture);
        [tone.red(), tone.green(), tone.blue()]
    }

    #[test]
    fn the_edge_has_the_pictures_main_colour_made_bright() {
        // Mostly grey, a good part dark blue, and a little red.
        let sea = picture(|x, y| match (x, y) {
            (_, 0..=24) => [10, 20, 90],
            (40..=46, 40..=46) => [200, 30, 30],
            _ => [120, 120, 120],
        });
        let [r, g, b] = tone(Some(&sea));
        assert!(b > 215 && r < 60 && g < 80, "{r} {g} {b}");
    }

    #[test]
    fn a_pale_photo_gives_a_clear_colour() {
        // Greys with a little green in them, as grass on a dull day.
        let [r, g, b] = tone(Some(&picture(|_, _| [110, 125, 75])));
        assert!(g > 215 && b < 110 && r < g, "{r} {g} {b}");
    }

    #[test]
    fn a_picture_is_made_small_from_all_of_it() {
        // Lines of one point, and no colour of them is lost.
        let lines = picture(|x, _| if x % 2 == 0 { [200, 0, 0] } else { [0, 0, 200] });
        let small = fitted(&lines, 32, 0);
        assert_eq!((small.width(), small.height()), (32, 32));
        assert!(
            small
                .as_slice()
                .iter()
                .all(|point| (point.r, point.b, point.a) == (100, 100, 255))
        );
        assert_eq!(fitted(&lines, 200, 0).width(), 64, "never bigger");
        let round = fitted(&lines, 32, 8);
        let solid = |x: usize, y: usize| round.as_slice()[y * 32 + x].a;
        assert_eq!((solid(0, 0), solid(31, 31)), (0, 0), "its corners are cut");
        assert_eq!((solid(16, 0), solid(0, 16), solid(4, 4)), (255, 255, 255));
    }

    #[test]
    fn without_a_colour_its_light_is_white_and_without_a_picture_red() {
        let white = [172, 172, 180];
        for shade in [0, 12, 128, 255] {
            assert_eq!(tone(Some(&picture(|_, _| [shade; 3]))), white, "{shade}");
        }
        assert_eq!(tone(None), [239, 75, 75]);
        assert_eq!(
            tone(Some(&Picture::new(3, 3))),
            [239, 75, 75],
            "too small to read"
        );
    }

    #[test]
    fn the_glow_has_each_sides_own_colour_and_ends_before_its_edges() {
        let glow = glow_around(Some(&picture(
            |x, _| if x < 48 { [200, 20, 20] } else { [20, 20, 200] },
        )));
        let side = ROOM + 2 * PAST;
        let at = |column: usize, row: usize| glow.as_slice()[row * side + column];
        let (left, right) = (at(PAST - 1, side / 2), at(side - PAST, side / 2));
        assert!(left.a > 90 && left.r > 3 * left.b, "{left:?}");
        assert!(right.a > 90 && right.b > 3 * right.r, "{right:?}");
        assert!((0..side).all(|at_side| at(0, at_side).a == 0 && at(at_side, side - 1).a == 0));
    }

    #[test]
    fn a_black_picture_still_glows() {
        let glow = glow_around(Some(&picture(|_, _| [0; 3])));
        let side = ROOM + 2 * PAST;
        let point = glow.as_slice()[side / 2 * side + PAST - 1];
        assert!(point.r > 60 && point.b >= point.r, "{point:?}");
    }
}
