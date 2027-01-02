//! Small squares on a picture, each a whole number of the screen's points. What's drawn here begins with nothing and is
//! put down square by square, as the logo's pieces, the bar and the digits are.
use crate::ambilight::Picture;
use slint::Rgba8Pixel;

/// A colour, each part from 0 to 255.
pub(super) type Colour = [f64; 3];

pub(super) const WHITE: Colour = [255.0, 255.0, 255.0];
pub(super) const RED: Colour = [255.0, 79.0, 77.0];
pub(super) const BLUE: Colour = [61.0, 155.0, 255.0];
pub(super) const GREEN: Colour = [47.0, 206.0, 116.0];
pub(super) const YELLOW: Colour = [255.0, 204.0, 51.0];

/// Part of the way from one colour to the other.
pub(super) fn mixed(from: Colour, to: Colour, part: f64) -> Colour {
    std::array::from_fn(|one| from[one] + (to[one] - from[one]) * part)
}

/// From 0 to 1, slow at both ends.
pub(super) fn soft(at: f64) -> f64 {
    let at = at.clamp(0.0, 1.0);
    at * at * (3.0 - 2.0 * at)
}

/// A number from 0 to 1 that's always the same for the same two: what looks like chance can be drawn again.
pub(super) fn noise(x: f64, y: f64) -> f64 {
    let value = (x * 127.1 + y * 311.7).sin() * 43758.5453;
    value - value.floor()
}

pub(super) struct Sheet {
    picture: Picture,
    point: u32,
    /// Squares across and down.
    size: [i32; 2],
}

impl Sheet {
    /// `point`: the screen's points to each side of a square. Two at least, or nothing would keep them apart.
    pub fn new(size: [i32; 2], point: u32) -> Self {
        let point = point.max(2);
        let [wide, tall] = size.map(|side| side.max(0) as u32 * point);
        Self {
            picture: Picture::new(wide, tall),
            point,
            size,
        }
    }

    /// Puts one down. It takes the place of what's there, but for the dim last point of its sides, which goes over it.
    /// One outside isn't drawn.
    pub fn put(&mut self, [column, row]: [i32; 2], colour: Colour, solid: f64) {
        if !(0..self.size[0]).contains(&column) || !(0..self.size[1]).contains(&row) {
            return;
        }
        let (wide, point) = (self.picture.width(), self.point);
        let [left, top] = [column, row].map(|cell| cell as u32 * point);
        let colour = colour.map(f64::trunc);
        let edge = solid * edge(point);
        let whole = of(colour, solid);
        let points = self.picture.make_mut_slice();
        for down in 0..point {
            for along in 0..point {
                let at = &mut points[((top + down) * wide + left + along) as usize];
                *at = if along == point - 1 || down == point - 1 {
                    over(*at, colour, edge)
                } else {
                    whole
                };
            }
        }
    }

    pub fn picture(self) -> Picture {
        self.picture
    }
}

/// How strong the last point of each side is, which keeps the squares apart. In small squares it's most of what's seen, so
/// there it's stronger than the everyday logo's.
fn edge(point: u32) -> f64 {
    if point > 3 { 0.42 } else { 0.7 }
}

fn of(colour: Colour, solid: f64) -> Rgba8Pixel {
    over(Rgba8Pixel::default(), colour, solid)
}

/// The colours of a picture are already dimmed by how solid they are.
fn over(under: Rgba8Pixel, colour: Colour, solid: f64) -> Rgba8Pixel {
    let on = |under: u8, part: f64| (part * solid + f64::from(under) * (1.0 - solid)).round() as u8;
    Rgba8Pixel {
        r: on(under.r, colour[0]),
        g: on(under.g, colour[1]),
        b: on(under.b, colour[2]),
        a: on(under.a, 255.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_keeps_apart_from_the_next_one_and_nothing_is_drawn_outside() {
        let mut sheet = Sheet::new([2, 1], 4);
        sheet.put([1, 0], WHITE, 1.0);
        for outside in [[-1, 0], [2, 0], [0, -1], [0, 1]] {
            sheet.put(outside, WHITE, 1.0);
        }
        let picture = sheet.picture();
        assert_eq!((picture.width(), picture.height()), (8, 4));
        let solid: Vec<u8> = picture.as_slice().iter().map(|point| point.a).collect();
        assert_eq!(solid[..8], [0, 0, 0, 0, 255, 255, 255, 107]);
        assert_eq!(solid[24..], [0, 0, 0, 0, 107, 107, 107, 107]);
    }

    #[test]
    fn another_one_in_the_same_place_takes_it() {
        let mut sheet = Sheet::new([1, 1], 3);
        sheet.put([0, 0], WHITE, 1.0);
        sheet.put([0, 0], RED, 0.5);
        let at = sheet.picture().as_slice()[0];
        assert_eq!([at.r, at.g, at.b, at.a], [128, 40, 39, 128]);
    }

    #[test]
    fn its_chance_is_always_the_same() {
        // As the drawing's: these were read from it.
        for ([x, y], is) in NOISES {
            assert!((noise(x, y) - is).abs() < 1e-6, "{x} {y}: {}", noise(x, y));
        }
    }

    const NOISES: [([f64; 2], f64); 4] = [
        ([0.0, 0.0], 0.0),
        ([1.0, 2.0], 0.482_878_474_309_472_95),
        ([-3.0, 7.0], 0.486_690_015_037_311_24),
        ([20.0, 5.0], 0.111_165_397_425_793_34),
    ];
}
