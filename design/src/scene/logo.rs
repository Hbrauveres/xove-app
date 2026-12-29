//! Xovê's logo in small squares, each a whole number of the screen's points, so they're all the same size. The mark has
//! 25 of them from side to side, with soft, round edges, and its four corners can open.
use crate::ambilight::Picture;
use slint::Rgba8Pixel;

/// Squares across the mark itself, and across the picture, which has room around it for the corners to open.
pub const ACROSS: u32 = 25;
pub const PICTURE: u32 = 35;
/// The logo's own drawing is this tall.
const TALL: f32 = 146.0;
const LENS: f32 = 29.4;
const RING: f32 = 45.0;
/// How far the corners go when they're fully open, in the logo's drawing.
const OPENS: f32 = 7.0;
const SMALL_OPENS: f32 = 10.0;

const WHITE: [f32; 3] = [255.0, 255.0, 255.0];
const RED: [f32; 3] = [255.0, 79.0, 77.0];

/// How a square is drawn: the last point of each side is a dim edge, which keeps the squares apart.
fn edge(point: u32) -> f32 {
    if point > 2 { 0.42 } else { 0.7 }
}

/// The logo with squares of `point` of the screen's points. `open` is how far its corners are, and `light` how bright
/// it is, both from 0 to 1. `came` is how much of it has come, from its middle outwards.
pub fn logo(point: u32, open: f32, light: f32, came: f32) -> Picture {
    let side = PICTURE * point;
    let mut picture = Picture::new(side, side);
    // A quarter of a step at a time: smoother can't be seen.
    let open = (open * OPENS * 4.0).round() / 4.0;
    let middle = (PICTURE / 2) as f32;
    for (index, drawn) in picture.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as u32 % side, index as u32 / side);
        let at = [x / point, y / point].map(|cell| (cell as f32 - middle) * TALL / ACROSS as f32);
        let Some((colour, solid)) = square(at, open, light) else {
            continue;
        };
        let here = (came * 1.8 - at[0].hypot(at[1]) / TALL).clamp(0.0, 1.0);
        let solid = solid * here * here * (3.0 - 2.0 * here);
        let last = |along: u32| point > 1 && along % point == point - 1;
        let solid = if last(x) || last(y) {
            solid * edge(point)
        } else {
            solid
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

/// Its colour and how solid it is, when there's any of the logo there.
fn square([x, y]: [f32; 2], open: f32, light: f32) -> Option<([f32; 3], f32)> {
    let far = x.hypot(y);
    let corner = {
        let at = [x.abs() - open, y.abs() - open];
        to_line(at, [66.0, 68.0], [66.0, 45.0]).min(to_line(at, [66.0, 68.0], [43.0, 68.0]))
    };
    let lens = (LENS + 5.6 - far) / 11.0;
    let ring = 1.12 - (far - RING).abs() / 9.5;
    let corner = 1.12 - corner / 9.5;
    let most = lens.max(ring).max(corner).min(1.0);
    if most <= 0.04 {
        return None;
    }
    // The light goes out of the red first, and never all the way.
    let (colour, lit) = if lens >= ring && lens >= corner {
        (RED, light)
    } else if corner > ring && x > 0.0 && y < 0.0 {
        (RED, 0.35 + 0.65 * light)
    } else {
        (WHITE, 0.55 + 0.45 * light)
    };
    Some((colour, (most * 1.1).min(1.0) * lit.max(0.16)))
}

fn to_line([x, y]: [f32; 2], from: [f32; 2], to: [f32; 2]) -> f32 {
    let way = [to[0] - from[0], to[1] - from[1]];
    let along = ((x - from[0]) * way[0] + (y - from[1]) * way[1]) / (way[0] * way[0] + way[1] * way[1]);
    let along = along.clamp(0.0, 1.0);
    (x - from[0] - along * way[0]).hypot(y - from[1] - along * way[1])
}

/// The same logo for the bar, where it's small: `across` squares from side to side, with two more on each side for its
/// corners to open into. The fewer they are, the softer its edges.
pub fn small_logo(point: u32, across: u32, open: f32, came: f32) -> Picture {
    let all = across + 4;
    let unit = TALL / across as f32;
    let soft = unit * 1.55;
    let middle = (all / 2) as f32;
    let mut picture = Picture::new(all * point, all * point);
    // Bright, as Xovê's own sign: the squares are still apart, and that's all the dark there is.
    let dim = if point > 2 { 0.5 } else { 0.72 };
    for (index, drawn) in picture.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as u32 % (all * point), index as u32 / (all * point));
        let [a, b] = [x / point, y / point].map(|cell| (cell as f32 - middle) * unit);
        let far = a.hypot(b);
        let at = [a.abs() - open * SMALL_OPENS, b.abs() - open * SMALL_OPENS];
        let corner = to_line(at, [66.0, 68.0], [66.0, 45.0]).min(to_line(at, [66.0, 68.0], [43.0, 68.0]));
        let lens = (LENS + soft * 0.5 - far) / soft;
        let ring = 1.12 - (far - RING - 1.0).abs() / (soft * 0.86);
        let corner = 1.12 - corner / (soft * 0.86);
        let most = lens.max(ring).max(corner).min(1.0);
        if most <= 0.06 {
            continue;
        }
        let red = (lens >= ring && lens >= corner) || (corner > ring && a > 0.0 && b < 0.0);
        let colour = if red { RED } else { [245.0, 245.0, 246.0] };
        let here = (came * 1.8 - far / TALL).clamp(0.0, 1.0);
        let mut solid = (most * 1.35).min(1.0) * here * here * (3.0 - 2.0 * here);
        if x % point == point - 1 || y % point == point - 1 {
            solid *= dim;
        }
        let [r, g, b] = colour.map(|part| (part * solid).round() as u8);
        let a = (solid * 255.0).round() as u8;
        *drawn = Rgba8Pixel { r, g, b, a };
    }
    picture
}

/// The most points a square can have for the mark to be about this tall, and never less than 2.
pub fn point_for(tall: f32) -> u32 {
    ((tall / ACROSS as f32).round() as u32).max(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(picture: &Picture, point: u32, column: i32, row: i32) -> Rgba8Pixel {
        let of = |cell: i32| (cell + PICTURE as i32 / 2) as u32 * point;
        picture.as_slice()[(of(row) * picture.width() + of(column)) as usize]
    }

    #[test]
    fn it_has_its_lens_its_ring_and_one_red_corner() {
        let logo = logo(3, 0.0, 1.0, 1.0);
        let is = |column, row| {
            let point = at(&logo, 3, column, row);
            (point.a > 100).then_some(if point.g < 128 { "red" } else { "white" })
        };
        assert_eq!(is(0, 0), Some("red"));
        assert_eq!(is(8, 0), Some("white"));
        assert_eq!(is(11, -11), Some("red"));
        for (column, row) in [(-11, -11), (-11, 11), (11, 11)] {
            assert_eq!(is(column, row), Some("white"));
        }
        assert_eq!(is(16, 0), None);
    }

    #[test]
    fn both_sides_are_the_same_but_for_the_red() {
        let logo = logo(3, 0.6, 1.0, 1.0);
        for row in -17..=17 {
            for column in 1..=17 {
                let [left, right] = [-column, column].map(|column| at(&logo, 3, column, row).a);
                assert_eq!(left, right, "{column} across, {row} down");
            }
        }
    }

    #[test]
    fn the_corners_open_and_the_rest_stays() {
        let [closed, open] = [0.0, 1.0].map(|open| logo(3, open, 1.0, 1.0));
        assert_eq!(at(&closed, 3, 0, 8), at(&open, 3, 0, 8));
        assert!(at(&closed, 3, -13, -13).a < at(&open, 3, -13, -13).a);
    }

    #[test]
    fn without_light_it_can_still_be_seen() {
        let dark = logo(3, 0.0, 0.0, 1.0);
        assert!((30..60).contains(&at(&dark, 3, 0, 0).a));
        assert!(at(&dark, 3, 8, 0).a > 120);
    }

    #[test]
    fn its_squares_are_whole_points_at_every_size() {
        assert_eq!([48.0, 72.0, 96.0, 144.0].map(point_for), [2, 3, 4, 6]);
    }

    #[test]
    fn the_bars_is_the_same_logo_in_fewer_squares() {
        for across in [17, 19, 21] {
            let logo = small_logo(2, across, 0.0, 1.0);
            let at = |column: u32, row: u32| logo.as_slice()[(row * 2 * logo.width() + column * 2) as usize];
            let (middle, end) = ((across + 4) / 2, across + 1);
            let red = |point: Rgba8Pixel| point.a > 100 && point.g < point.r / 2;
            assert!(red(at(middle, middle)) && red(at(end, 2)), "{across}");
            for (column, row) in [(2, 2), (2, end), (end, end)] {
                assert!(at(column, row).g > 100, "{across}: {column}, {row}");
            }
        }
    }

    #[test]
    fn it_comes_from_its_middle_outwards() {
        let [none, half, whole] = [0.0, 0.4, 1.0].map(|came| logo(3, 1.0, 1.0, came));
        assert!(none.as_slice().iter().all(|point| point.a == 0));
        let solid = |picture: &Picture, column, row| at(picture, 3, column, row).a;
        assert!(solid(&half, 0, 0) > 200, "the lens is there");
        assert!(solid(&half, 12, -12) < 60, "and the corners are still to come");
        assert!(solid(&whole, 12, -12) > 200);
    }
}
