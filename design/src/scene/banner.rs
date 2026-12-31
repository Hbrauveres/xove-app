//! What the graphics card needs of a person's banner: one colour for each of its squares, and the colours it gives the
//! cloth. Both are worked out once.
use crate::ambilight::{Picture, average};
use slint::Rgba8Pixel;

/// The banner's squares, in a shape of 440 by 132.
pub const SQUARES: [usize; 2] = [109, 33];
const SHAPE: [f32; 2] = [440.0, 132.0];
/// The cloth takes its colours from a few places of the banner, mixed over a small picture that's stretched.
const PLACES: [usize; 2] = [8, 4];
pub const TONES: [usize; 2] = [32, 18];
/// The darkest colour the cloth gets: a dark banner still gives one that can be seen.
const LEAST: f32 = 205.0;

/// The banner as a whole picture, at most: as sharp as the largest window shows it.
pub const WHOLE: [usize; 2] = [880, 264];

/// The part of a picture that fills the banner, no bigger than it's ever drawn: it can be made away from the window.
/// None when there's nothing to see in it.
pub fn whole(from: &Picture) -> Option<Picture> {
    // A small one stays small: the graphics card stretches it more softly.
    let (_, size) = middle(from);
    filling(from, [WHOLE[0].min(size[0]), WHOLE[1].min(size[1])])
}

/// The part of a picture that fills the banner, its middle, as one colour for each of its squares.
pub fn squares(from: &Picture) -> Option<Picture> {
    filling(from, SQUARES)
}

/// How many colours the line round a person's card has.
pub const ACROSS: usize = 5;

/// The banner's colours from its left edge to its right one, each of a narrow strip of its upper half.
pub fn across(banner: &Picture) -> [Rgba8Pixel; ACROSS] {
    let (wide, tall) = (banner.width() as usize, banner.height() as usize);
    let strip = (wide / 24).max(1);
    std::array::from_fn(|at| {
        let first = at * (wide - strip) / (ACROSS - 1);
        let [r, g, b, _] = average(banner, &(first..first + strip), &(0..(tall / 2).max(1)))
            .map(|part| (part * 255.0).round() as u8);
        Rgba8Pixel { r, g, b, a: 255 }
    })
}

fn filling(from: &Picture, to: [usize; 2]) -> Option<Picture> {
    if from.as_slice().iter().all(|point| point.a == 0) {
        return None;
    }
    // It already is.
    if [from.width(), from.height()] == to.map(|side| side as u32) {
        return Some(from.clone());
    }
    let (first, size) = middle(from);
    Some(smaller(from, first, size, to))
}

/// The largest part of the banner's shape: where it begins, and its size.
fn middle(from: &Picture) -> ([usize; 2], [usize; 2]) {
    let (wide, tall) = (from.width() as f32, from.height() as f32);
    let scale = (wide / SHAPE[0]).min(tall / SHAPE[1]);
    // A little more, or a side that's just right would lose a point.
    let size = SHAPE.map(|side| ((side * scale + 0.01) as usize).max(1));
    (
        [(wide as usize - size[0]) / 2, (tall as usize - size[1]) / 2],
        size,
    )
}

fn smaller(from: &Picture, first: [usize; 2], size: [usize; 2], to: [usize; 2]) -> Picture {
    let mut small = Picture::new(to[0] as u32, to[1] as u32);
    let taken = |side: usize, at: usize| {
        let start = at * size[side] / to[side];
        // At least one point, also of a picture with less of them than squares.
        let end = ((at + 1) * size[side] / to[side]).max(start + 1);
        first[side] + start..first[side] + end
    };
    for (index, point) in small.make_mut_slice().iter_mut().enumerate() {
        let (columns, rows) = (taken(0, index % to[0]), taken(1, index / to[0]));
        let [r, g, b, a] = average(from, &columns, &rows).map(|part| (part * 255.0).round() as u8);
        *point = Rgba8Pixel { r, g, b, a };
    }
    small
}

/// The colour of the cloth at each part of the window: the nearer a place of the banner, the more of its colour.
pub fn tones(squares: &Picture) -> Picture {
    let places = smaller(squares, [0, 0], SQUARES, PLACES);
    let mut tones = Picture::new(TONES[0] as u32, TONES[1] as u32);
    let part = |at: usize, of: usize| (at as f32 + 0.5) / of as f32;
    for (index, tone) in tones.make_mut_slice().iter_mut().enumerate() {
        let at = [part(index % TONES[0], TONES[0]), part(index / TONES[0], TONES[1])];
        let (mut colour, mut whole) = ([0.0; 3], 0.0);
        for (index, place) in places.as_slice().iter().enumerate() {
            let across = at[0] - part(index % PLACES[0], PLACES[0]);
            let down = at[1] - part(index / PLACES[0], PLACES[1]);
            let weight = 1.0 / (0.012 + across * across + down * down);
            whole += weight;
            for (sum, part) in colour.iter_mut().zip([place.r, place.g, place.b]) {
                *sum += f32::from(part) * weight;
            }
        }
        let colour = colour.map(|part| part / whole);
        let brightest = colour.into_iter().fold(1.0, f32::max);
        let brighter = (LEAST / brightest).max(1.0);
        let [r, g, b] = colour.map(|part| (part * brighter).min(255.0).round() as u8);
        *tone = Rgba8Pixel { r, g, b, a: 255 };
    }
    tones
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves(wide: u32, tall: u32, left: [u8; 3], right: [u8; 3]) -> Picture {
        let mut picture = Picture::new(wide, tall);
        for (index, point) in picture.make_mut_slice().iter_mut().enumerate() {
            let [r, g, b] = if (index as u32 % wide) * 2 < wide {
                left
            } else {
                right
            };
            *point = Rgba8Pixel { r, g, b, a: 255 };
        }
        picture
    }

    #[test]
    fn a_picture_of_any_size_fills_it() {
        for [wide, tall] in [[1500, 500], [40, 12], [300, 900], [1, 1]] {
            let squares = squares(&halves(wide, tall, [200, 0, 0], [200, 0, 0])).unwrap();
            let all = squares.as_slice().iter();
            assert!(
                all.clone().all(|point| point.r == 200 && point.a == 255),
                "{wide} by {tall}"
            );
        }
    }

    #[test]
    fn a_whole_one_is_never_made_bigger_and_stays_as_it_is() {
        for ([wide, tall], size) in [([1500, 500], [880, 264]), ([150, 50], [150, 45])] {
            let once = whole(&halves(wide, tall, [200, 0, 0], [0, 0, 200])).unwrap();
            assert_eq!([once.width(), once.height()], size);
            assert_eq!(whole(&once).unwrap().as_slice(), once.as_slice());
        }
    }

    #[test]
    fn its_colours_go_from_its_left_edge_to_its_right_one() {
        for (wide, tall) in [(880, 264), (109, 33), (5, 1)] {
            let all = across(&halves(wide, tall, [200, 0, 0], [0, 0, 200]));
            assert_eq!((all[0].r, all[1].r, all[0].b), (200, 200, 0), "{wide}");
            assert_eq!((all[3].b, all[4].b, all[4].r), (200, 200, 0));
        }
    }

    #[test]
    fn its_squares_stay_as_they_are() {
        let once = squares(&halves(440, 132, [250, 20, 20], [20, 20, 250])).unwrap();
        assert_eq!(squares(&once).unwrap().as_slice(), once.as_slice());
    }

    #[test]
    fn without_a_picture_there_are_none() {
        assert!(squares(&Picture::new(12, 4)).is_none());
    }

    #[test]
    fn the_lines_have_the_colours_of_their_own_side() {
        let squares = squares(&halves(440, 132, [250, 20, 20], [20, 20, 250])).unwrap();
        let tones = tones(&squares);
        let row = &tones.as_slice()[TONES[0] * 9..][..TONES[0]];
        assert!(row[1].r > row[1].b * 3 && row[30].b > row[30].r * 3);
    }

    #[test]
    fn a_dark_banner_gives_lines_that_can_be_seen() {
        let squares = squares(&halves(440, 132, [10, 5, 5], [5, 5, 10])).unwrap();
        let brightest = |tone: &Rgba8Pixel| tone.r.max(tone.g).max(tone.b);
        assert!(
            tones(&squares)
                .as_slice()
                .iter()
                .all(|tone| brightest(tone) >= 204)
        );
    }
}
