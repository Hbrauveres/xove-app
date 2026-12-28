//! The light under a room's picture, on its card on Home: the colours of the picture's lower part, spread along the
//! card's bottom edge and faded all around. It's drawn small, and the window only stretches it.
use crate::ambilight::{GRAIN, GRAIN_SEED, Picture, average, grain};
use slint::Rgba8Pixel;

/// The points of the light, and of the edge it comes from. `home.slint` has their places on the card.
const GLOW: [usize; 2] = [261, 72];
const EDGE: [usize; 2] = [190, 36];
/// The middle of the light, as a part of its width: the picture's own middle, at the bottom.
const MIDDLE: f32 = 101.0 / 521.0;
/// The part of the picture's width whose colours the light has.
const GLOW_HAS: f32 = 0.44;
/// How strong the light is where it starts, and at each part of its way out.
const STRENGTH: f32 = 0.55;
const FADE: [(f32, f32); 4] = [(0.0, 1.0), (0.35, 0.45), (0.65, 0.12), (1.0, 0.0)];
/// The part of the edge over which its end fades, below the picture.
const END: f32 = 0.12;
/// The shape a card shows a picture in, cut from its middle.
const SHAPE: f32 = 1.8;
/// A dark picture still gives a light that's seen: its brightest part is at least this.
const LEAST: f32 = 0.7;
/// So dark that it has no colour of its own.
const DARK: f32 = 0.06;
/// For a room with no picture: the red of the logo (`logo-red`).
pub const RED: [f32; 3] = [239.0 / 255.0, 75.0 / 255.0, 75.0 / 255.0];
/// For a picture that dark.
pub const WHITE: [f32; 3] = [172.0 / 255.0, 172.0 / 255.0, 180.0 / 255.0];

/// The light under this picture. Red under a room with only its letters.
pub fn glow_under(picture: Option<&Picture>) -> Picture {
    let [wide, tall] = GLOW;
    let colours = along(picture, wide, GLOW_HAS);
    let mut grain = grain(GRAIN_SEED);
    drawn(wide, tall, |column, row| {
        let across = ((column as f32 + 0.5) / wide as f32 - MIDDLE) / (1.0 - MIDDLE);
        let up = 1.0 - (row as f32 + 0.5) / tall as f32;
        let fade = fade(across.hypot(up)) * STRENGTH;
        let grain = (grain() - 0.5) * GRAIN / 255.0;
        let solid = if fade == 0.0 { 0.0 } else { (fade + grain).max(0.0) };
        (colours[column], solid)
    })
}

/// The card's edge under this picture, from its end to the card's corner and up the side. The card cuts it to its own
/// shape and shows only its outermost points.
pub fn edge_under(picture: Option<&Picture>) -> Picture {
    let [wide, tall] = EDGE;
    let colours = along(picture, wide, 1.0);
    drawn(wide, tall, |column, row| {
        let left = 1.0 - (column as f32 + 0.5) / wide as f32;
        let down = (row as f32 + 0.5) / tall as f32;
        (colours[column], (left / END).min(1.0) * down * down)
    })
}

fn drawn(wide: usize, tall: usize, mut point: impl FnMut(usize, usize) -> ([f32; 3], f32)) -> Picture {
    let mut made = Picture::new(wide as u32, tall as u32);
    for (index, to) in made.make_mut_slice().iter_mut().enumerate() {
        let (colour, solid) = point(index % wide, index / wide);
        let [r, g, b] = colour.map(|part| (part * solid * 255.0).round() as u8);
        let a = (solid * 255.0).round() as u8;
        *to = Rgba8Pixel { r, g, b, a };
    }
    made
}

/// The colours of the picture's lower third at this many places, over this part of its width. Only a few are read, and
/// what's between them is mixed, so nothing small in the picture shows as a stripe.
fn along(picture: Option<&Picture>, places: usize, part: f32) -> Vec<[f32; 3]> {
    const READ: usize = 12;
    let Some(picture) = picture.filter(|picture| picture.width() as usize >= READ && picture.height() >= 3)
    else {
        return vec![RED; places];
    };
    let (wide, tall) = (picture.width() as usize, picture.height() as usize);
    let seen = [
        wide.min((tall as f32 * SHAPE) as usize),
        tall.min((wide as f32 / SHAPE) as usize),
    ];
    let (seen, left, bottom) = (
        seen.map(|side| side.max(1)),
        (wide - seen[0].min(wide)) / 2,
        tall - (tall - seen[1].min(tall)) / 2,
    );
    let rows = bottom - seen[1].div_ceil(3)..bottom;
    let read: Vec<_> = (0..READ)
        .map(|at| {
            let first = left + at * seen[0] / READ;
            let last = left + ((at + 1) * seen[0] / READ).max(at * seen[0] / READ + 1);
            seen_well(average(picture, &(first..last.min(wide)), &rows))
        })
        .collect();
    (0..places)
        .map(|place| {
            let at = (place as f32 + 0.5) / places as f32 * part * READ as f32 - 0.5;
            let at = at.clamp(0.0, (READ - 1) as f32);
            let (first, mix) = (at as usize, at.fract());
            let next = read[(first + 1).min(READ - 1)];
            std::array::from_fn(|part| read[first][part] * (1.0 - mix) + next[part] * mix)
        })
        .collect()
}

fn seen_well([r, g, b, _]: [f32; 4]) -> [f32; 3] {
    let most = r.max(g).max(b);
    if most < DARK {
        return WHITE;
    }
    [r, g, b].map(|part| part * (LEAST / most).max(1.0))
}

fn fade(far: f32) -> f32 {
    FADE.windows(2).find(|pair| far <= pair[1].0).map_or(0.0, |pair| {
        let ((from, a), (to, b)) = (pair[0], pair[1]);
        a + (b - a) * (far - from) / (to - from)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves(left: [u8; 3], right: [u8; 3]) -> Picture {
        let mut picture = Picture::new(180, 100);
        for (index, point) in picture.make_mut_slice().iter_mut().enumerate() {
            let [r, g, b] = if index % 180 < 90 { left } else { right };
            *point = Rgba8Pixel { r, g, b, a: 255 };
        }
        picture
    }

    fn at(picture: &Picture, column: usize, row: usize) -> Rgba8Pixel {
        picture.as_slice()[row * picture.width() as usize + column]
    }

    #[test]
    fn it_has_the_pictures_colours_and_ends_before_its_edges() {
        let picture = halves([200, 20, 20], [20, 20, 200]);
        let edge = edge_under(Some(&picture));
        let foot = EDGE[1] - 1;
        let (left, right) = (at(&edge, 40, foot), at(&edge, 140, foot));
        assert!(left.r > 150 && left.b < 60 && right.b > 150 && right.r < 60);
        assert!(at(&edge, EDGE[0] - 1, foot).a < 20, "it ends with the picture");
        let side: Vec<_> = (0..EDGE[1]).map(|row| at(&edge, 0, row).a).collect();
        assert!(
            side.is_sorted() && side[0] < 5 && side[foot] > 240,
            "it fades up the side"
        );

        let glow = glow_under(Some(&picture));
        let middle = (MIDDLE * GLOW[0] as f32) as usize;
        assert!((130..=142).contains(&at(&glow, middle, GLOW[1] - 1).a));
        assert!((0..GLOW[1]).all(|row| at(&glow, GLOW[0] - 1, row).a <= 1));
        assert!((0..GLOW[0]).all(|column| at(&glow, column, 0).a <= 1));
    }

    #[test]
    fn a_dark_picture_and_none_still_give_a_light() {
        let colour = |picture: Option<&Picture>| {
            let point = at(&edge_under(picture), 90, EDGE[1] - 1);
            [point.r, point.g, point.b]
        };
        let brown = halves([40, 20, 20], [40, 20, 20]);
        assert!(colour(Some(&brown))[0] > 165);
        let red = colour(None);
        assert!(red[0] > 225 && red[1] < 80 && red[2] < 80);
        assert_eq!(colour(Some(&halves([0; 3], [0; 3]))), [167, 167, 175]);
        // Too small to have a lower part.
        assert_eq!(colour(Some(&Picture::new(1, 1))), red);
    }
}
