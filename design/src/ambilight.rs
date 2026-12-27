//! The light around a picture, like the wall behind a television with ambilight. It's the web app's, moved here: the
//! picture's own edges stretched outward, blurred a little, and faded with the distance, strong at the frame and with a
//! long tail. It's drawn on a small picture that the window only stretches, so its size on the screen costs nothing.
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Points of the light for each cell of its grid.
pub const POINTS: usize = 2;
/// Cells past the reach, so the fade ends inside and nothing is cut.
const MARGIN: usize = 3;
/// How thick a strip of the picture's edge is stretched outward, in the picture's own points.
const STRIP: usize = 6;
/// The blur over the stretched edges, as a part of the reach.
const BLUR: f32 = 3.0 / 16.0;
/// How quickly the light falls off from the frame.
const FALLOFF: f32 = 3.4;
/// A fixed grain, this many shades wide, so the darkest ones don't show as bands.
pub const GRAIN: f32 = 1.6;
pub const GRAIN_SEED: u32 = 118;

pub type Picture = SharedPixelBuffer<Rgba8Pixel>;
/// Red, green, blue and how solid it is, already dimmed by it.
pub type Light = [f32; 4];

/// The grid of a light: the picture's cells, how many cells past it the light reaches, and how round its corners are.
#[derive(Clone, Copy)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    pub reach: usize,
    pub corner: f32,
}

impl Grid {
    pub fn around(self) -> usize {
        (self.reach + MARGIN) * POINTS
    }

    pub fn size(self) -> (usize, usize) {
        let both = 2 * self.around();
        (self.columns * POINTS + both, self.rows * POINTS + both)
    }
}

/// The light around this picture, with the picture's own place in its middle. `strength` is from 0 to 1.
pub fn ambilight(from: &Picture, grid: Grid, strength: f32) -> Picture {
    let (wide, tall) = grid.size();
    let across = spans(grid.columns * POINTS, grid.around(), from.width() as usize);
    let down = spans(grid.rows * POINTS, grid.around(), from.height() as usize);
    let edges: Vec<Light> = down
        .iter()
        .flat_map(|rows| across.iter().map(|columns| average(from, columns, rows)))
        .collect();
    let spread = BLUR * (grid.reach * POINTS) as f32;
    let soft = blurred(&blurred(&edges, spread, wide, 1), spread, tall, wide);

    let mut light = Picture::new(wide as u32, tall as u32);
    let mut grain = grain(GRAIN_SEED);
    for (index, (point, soft)) in light.make_mut_slice().iter_mut().zip(soft).enumerate() {
        let fade = falloff(far(grid, index % wide, index / wide));
        let grain = (grain() - 0.5) * GRAIN;
        let left = if fade == 0.0 {
            0.0
        } else {
            fade * strength + grain / 255.0
        };
        let [r, g, b, a] = soft.map(|part| (part * left * 255.0).round() as u8);
        *point = Rgba8Pixel { r, g, b, a };
    }
    light
}

/// For each point of the light, what it takes from the picture on one side: its own place inside, and the edge outside.
fn spans(inside: usize, around: usize, picture: usize) -> Vec<std::ops::Range<usize>> {
    let edge = STRIP.min(picture);
    (0..inside + 2 * around)
        .map(|at| {
            if at < around {
                0..edge
            } else if at >= around + inside {
                picture - edge..picture
            } else {
                let first = (at - around) * picture / inside;
                let last = ((at - around + 1) * picture).div_ceil(inside);
                first..last.max(first + 1)
            }
        })
        .collect()
}

pub fn average(from: &Picture, columns: &std::ops::Range<usize>, rows: &std::ops::Range<usize>) -> Light {
    let whole = (columns.len() * rows.len()) as f32 * 255.0;
    let mut light = [0.0; 4];
    for row in rows.clone() {
        for point in &from.as_slice()[row * from.width() as usize..][columns.clone()] {
            for (sum, part) in light.iter_mut().zip([point.r, point.g, point.b, point.a]) {
                *sum += f32::from(part) / whole;
            }
        }
    }
    light
}

/// Blurred along lines of this many points, where the next point of a line is `next` away.
pub fn blurred(lights: &[Light], spread: f32, line: usize, next: usize) -> Vec<Light> {
    let reach = (3.0 * spread).ceil() as isize;
    let weights: Vec<f32> = (-reach..=reach)
        .map(|far| (-(far as f32).powi(2) / (2.0 * spread * spread)).exp())
        .collect();
    let whole: f32 = weights.iter().sum();
    (0..lights.len())
        .map(|index| {
            let place = index / next % line;
            let start = index - place * next;
            let mut light = [0.0; 4];
            for (weight, far) in weights.iter().zip(-reach..=reach) {
                // Past the end, the edge goes on: the fade is what ends the light.
                let near = place.saturating_add_signed(far).min(line - 1);
                for (sum, part) in light.iter_mut().zip(lights[start + near * next]) {
                    *sum += part * weight / whole;
                }
            }
            light
        })
        .collect()
}

/// How far a point is from the picture's frame, as a part of the reach. The light goes round the corners as the frame
/// does.
fn far(grid: Grid, column: usize, row: usize) -> f32 {
    let corner = grid.corner * POINTS as f32;
    let past = |at: usize, inside: usize| {
        let half = (inside * POINTS) as f32 / 2.0;
        let from_middle = (at as f32 + 0.5 - grid.around() as f32 - half).abs();
        (from_middle - half + corner).max(0.0)
    };
    let from_corner = past(column, grid.columns).hypot(past(row, grid.rows));
    (from_corner - corner).max(0.0) / (grid.reach * POINTS) as f32
}

/// The light's strength at this part of the reach: whole at the frame, nothing at its end, with no corner on the way.
fn falloff(far: f32) -> f32 {
    if far >= 1.0 {
        return 0.0;
    }
    (-FALLOFF * far).exp() * (1.0 - far.powi(3))
}

/// The same grain every time, from 0 to 1 (mulberry32).
pub fn grain(seed: u32) -> impl FnMut() -> f32 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut mixed = (state ^ (state >> 15)).wrapping_mul(1 | state);
        mixed = mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(61 | mixed)) ^ mixed;
        (mixed ^ (mixed >> 14)) as f32 / u32::MAX as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid {
        columns: 64,
        rows: 36,
        reach: 16,
        corner: 0.0,
    };
    /// The point in the middle of each side, `out` points past the frame.
    fn beside(out: usize) -> [(usize, usize); 4] {
        let (wide, tall) = GRID.size();
        let edge = GRID.around() - 1 - out;
        [
            (edge, tall / 2),
            (wide - 1 - edge, tall / 2),
            (wide / 2, edge),
            (wide / 2, tall - 1 - edge),
        ]
    }

    fn picture(colour: impl Fn(usize, usize) -> [u8; 3]) -> Picture {
        let mut picture = Picture::new(192, 108);
        for (index, point) in picture.make_mut_slice().iter_mut().enumerate() {
            let [r, g, b] = colour(index % 192, index / 192);
            *point = Rgba8Pixel { r, g, b, a: 255 };
        }
        picture
    }

    fn at(light: &Picture, (column, row): (usize, usize)) -> Rgba8Pixel {
        light.as_slice()[row * light.width() as usize + column]
    }

    #[test]
    fn each_side_takes_the_colour_of_the_edge_beside_it() {
        // Red at the left, green at the right, blue on top, white at the bottom, and black in the middle.
        let light = ambilight(
            &picture(|x, y| match (x, y) {
                (0..=30, 30..=78) => [255, 0, 0],
                (160.., 30..=78) => [0, 255, 0],
                (_, 0..=20) => [0, 0, 255],
                (_, 88..) => [255, 255, 255],
                _ => [0, 0, 0],
            }),
            GRID,
            1.0,
        );
        let [left, right, top, bottom] = beside(2).map(|place| at(&light, place));
        assert!(left.r > 100 && left.g < 20 && left.b < 20, "{left:?}");
        assert!(right.g > 100 && right.r < 20 && right.b < 20, "{right:?}");
        assert!(top.b > 100 && top.r < 20 && top.g < 20, "{top:?}");
        assert!(bottom.r > 100 && bottom.g > 100 && bottom.b > 100, "{bottom:?}");
    }

    #[test]
    fn it_is_strong_at_the_frame_and_fades_to_nothing_before_its_end() {
        let light = ambilight(&picture(|_, _| [255; 3]), GRID, 1.0);
        for side in 0..4 {
            assert!(at(&light, beside(0)[side]).r > 220);
            let half = at(&light, beside(16)[side]).r;
            assert!((30..=50).contains(&half), "{half}");
            assert_eq!(at(&light, beside(GRID.around() - 1)[side]).a, 0);
        }
    }

    #[test]
    fn it_goes_round_a_round_corner() {
        let white = picture(|_, _| [255; 3]);
        // Just past the frame's corner.
        let corner = (GRID.around() - 1, GRID.around() - 1);
        let round = Grid { corner: 8.0, ..GRID };
        let (sharp, soft) = (ambilight(&white, GRID, 1.0), ambilight(&white, round, 1.0));
        assert!(at(&soft, corner).r + 60 < at(&sharp, corner).r);
        // Beside the middle of a side nothing changes.
        assert_eq!(at(&soft, beside(4)[0]), at(&sharp, beside(4)[0]));
    }

    #[test]
    fn it_is_as_strong_as_asked() {
        let white = picture(|_, _| [255; 3]);
        let whole = at(&ambilight(&white, GRID, 1.0), beside(4)[0]).r;
        let half = at(&ambilight(&white, GRID, 0.5), beside(4)[0]).r;
        assert!(
            (f32::from(whole) / 2.0 - f32::from(half)).abs() <= 2.0,
            "{whole} {half}"
        );
    }

    #[test]
    fn a_picture_smaller_than_the_strip_lights_too() {
        let mut tiny = Picture::new(1, 1);
        tiny.make_mut_slice()[0] = Rgba8Pixel {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        assert!(at(&ambilight(&tiny, GRID, 1.0), beside(0)[0]).r > 220);
    }
}
