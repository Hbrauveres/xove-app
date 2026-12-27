//! A person's banner on the card of signing in: the picture across its top, fading out, and the light it gives behind
//! the card, the same as the light around a stream. Both are made once, so nothing is worked out while they're shown.
use crate::{
    Banner,
    ambilight::{Grid, Picture, ambilight},
};
use slint::{Image, Rgba8Pixel};

/// The banner as the design draws it, on a card 340 wide. It's whole down to this part of it, and gone at its end.
const SHAPE: [f32; 2] = [340.0, 120.0];
const WHOLE: f32 = 0.35;
/// Its light, on a grid of the same shape. It reaches as far as the banner is tall, and is as strong as the light around
/// a stream. `Sizes.light-…` puts it behind the card.
const GRID: Grid = Grid {
    columns: 68,
    rows: 24,
    reach: 24,
    corner: 4.0,
};
const STRENGTH: f32 = 0.9;

/// What the card needs of this picture. None, when it's empty or can't be read.
pub fn banner(from: &Image) -> Option<Banner> {
    let from = from.to_rgba8_premultiplied()?;
    if from.width() == 0 || from.height() == 0 {
        return None;
    }
    // The light is of what's seen, so it fades towards the banner's end too.
    let shown = faded(middle(&from));
    let light = ambilight(&shown, GRID, STRENGTH);
    Some(Banner {
        picture: Image::from_rgba8_premultiplied(shown),
        light: Image::from_rgba8_premultiplied(light),
    })
}

/// The part of a picture that fills the banner: its middle, as wide or as tall as it can be.
fn middle(from: &Picture) -> Picture {
    let (wide, tall) = (from.width() as f32, from.height() as f32);
    let scale = (wide / SHAPE[0]).min(tall / SHAPE[1]);
    let size = SHAPE.map(|side| ((side * scale) as usize).max(1));
    let first = [(wide as usize - size[0]) / 2, (tall as usize - size[1]) / 2];
    let mut part = Picture::new(size[0] as u32, size[1] as u32);
    let rows = from.as_slice().chunks_exact(wide as usize).skip(first[1]);
    for (to, row) in part.make_mut_slice().chunks_exact_mut(size[0]).zip(rows) {
        to.copy_from_slice(&row[first[0]..first[0] + size[0]]);
    }
    part
}

/// Fading out towards its bottom.
fn faded(mut picture: Picture) -> Picture {
    let (wide, tall) = (picture.width() as usize, picture.height() as f32);
    for (row, points) in picture.make_mut_slice().chunks_exact_mut(wide).enumerate() {
        let down = (row as f32 + 0.5) / tall;
        let left = ((1.0 - down) / (1.0 - WHOLE)).min(1.0);
        for point in points {
            let dim = |part: u8| (f32::from(part) * left).round() as u8;
            *point = Rgba8Pixel {
                r: dim(point.r),
                g: dim(point.g),
                b: dim(point.b),
                a: dim(point.a),
            };
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    /// A picture with one colour at its left and another at its right.
    fn halves(wide: u32, tall: u32, left: [u8; 3], right: [u8; 3]) -> Image {
        let mut picture = Picture::new(wide, tall);
        for (index, pixel) in picture.make_mut_slice().iter_mut().enumerate() {
            let [r, g, b] = if index as u32 % wide < wide / 2 {
                left
            } else {
                right
            };
            *pixel = Rgba8Pixel { r, g, b, a: 255 };
        }
        Image::from_rgba8(picture)
    }

    fn at(picture: &Image, across: f32, down: f32) -> Rgba8Pixel {
        let picture = picture.to_rgba8_premultiplied().unwrap();
        let (wide, tall) = (picture.width() as f32, picture.height() as f32);
        let place = |part: f32, of: f32| (part * (of - 1.0)).round() as usize;
        picture.as_slice()[place(down, tall) * wide as usize + place(across, wide)]
    }

    #[test]
    fn without_a_picture_there_is_no_banner() {
        assert!(banner(&Image::default()).is_none());
    }

    #[test]
    fn its_light_has_its_own_colours_where_they_are() {
        let light = banner(&halves(680, 240, RED, BLUE)).unwrap().light;
        let (left, right) = (at(&light, 0.18, 0.5), at(&light, 0.82, 0.5));
        assert!(left.r > 2 * left.b, "{left:?}");
        assert!(right.b > 2 * right.r, "{right:?}");
    }

    #[test]
    fn it_is_whole_at_its_top_and_gone_at_its_bottom() {
        let picture = banner(&halves(680, 240, RED, BLUE)).unwrap().picture;
        assert_eq!(
            at(&picture, 0.0, 0.0),
            Rgba8Pixel {
                r: 255,
                g: 0,
                b: 0,
                a: 255
            }
        );
        assert_eq!(at(&picture, 1.0, 0.3).a, 255);
        assert!((110..=145).contains(&at(&picture, 0.0, 0.675).a));
        assert!(at(&picture, 0.0, 1.0).a <= 2);
    }

    #[test]
    fn a_picture_of_any_shape_fills_it_with_its_middle() {
        for (wide, tall) in [(1200, 100), (100, 1200), (1, 1)] {
            let banner = banner(&halves(wide, tall, RED, BLUE)).unwrap();
            let size = banner.picture.size();
            assert!(size.width <= wide && size.height <= tall, "{size:?}");
            assert!(at(&banner.picture, 0.0, 0.0).a > 150, "{wide} x {tall}");
            assert!(at(&banner.light, 0.5, 0.5).a > 90, "{wide} x {tall}");
        }
    }
}
