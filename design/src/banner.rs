//! A person's banner on the card of signing in: the picture across its top, fading out, and the light it gives behind
//! the card. Both are made once, so nothing is worked out while they're shown.
use crate::{
    Banner,
    ambilight::{GRAIN, GRAIN_SEED, Grid, Light, Picture, ambilight, average, blurred, grain},
};
use slint::{Image, Rgba8Pixel};

/// The banner as the design draws it, on a card 340 wide. It's whole down to this part of it, and gone at its end.
const SHAPE: [f32; 2] = [340.0, 120.0];
const WHOLE: f32 = 0.35;
/// Twice that: more than the large card shows.
const MOST: [usize; 2] = [680, 240];
/// Its light has two parts: a bright rim close to the card, made as the light around a stream is, and a wide haze behind
/// it. Both go on down the card's sides past the banner's end, so they hold the card's top.
/// The picture of both, with the card's top left corner at this place in it. `Sizes.light-…` puts it behind the card.
const LIGHT: [usize; 2] = [294, 196];
const CARD: [usize; 2] = [79, 69];
/// The rim's grid is as wide as the card, and this many of its rows are beside the banner.
const RIM: Grid = Grid {
    columns: 68,
    rows: 46,
    reach: 14,
    corner: 4.0,
};
const BANNER_ROWS: usize = 24;
const RIM_STRENGTH: f32 = 0.7;
/// The haze is a copy of the banner, bigger than it, starting here and blurred this much.
const HAZE: [usize; 2] = [184, 68];
const HAZE_AT: [usize; 2] = [55, 56];
const BLUR: f32 = 18.4;
const HAZE_STRENGTH: f32 = 0.5;
const SATURATION: f32 = 1.3;
/// It fades out over this many points at the edge of the picture.
const EDGE: f32 = 12.0;

/// What the card needs of this picture. None, when there's nothing to see in it or it can't be read.
pub fn banner(from: &Image) -> Option<Banner> {
    let [picture, light] = banner_of(&from.to_rgba8_premultiplied()?)?.map(Image::from_rgba8_premultiplied);
    Some(Banner { picture, light })
}

/// The same, as its two pictures, the banner and its light: they can be made away from the window.
pub fn banner_of(from: &Picture) -> Option<[Picture; 2]> {
    if from.as_slice().iter().all(|point| point.a == 0) {
        return None;
    }
    let shown = middle(from);
    let light = light(&shown);
    Some([faded(shown), light])
}

/// The part of a picture that fills the banner: its middle, as wide or as tall as it can be. A big one is made smaller,
/// so it takes no longer and gives the same light.
fn middle(from: &Picture) -> Picture {
    let (wide, tall) = (from.width() as f32, from.height() as f32);
    let scale = (wide / SHAPE[0]).min(tall / SHAPE[1]);
    let size = SHAPE.map(|side| ((side * scale) as usize).max(1));
    let first = [(wide as usize - size[0]) / 2, (tall as usize - size[1]) / 2];
    let small = [size[0].min(MOST[0]), size[1].min(MOST[1])];
    let mut part = Picture::new(small[0] as u32, small[1] as u32);
    let taken = |side: usize, at: usize| {
        let start = at * size[side] / small[side];
        let end = (at + 1) * size[side] / small[side];
        first[side] + start..first[side] + end
    };
    for (index, point) in part.make_mut_slice().iter_mut().enumerate() {
        let (columns, rows) = (taken(0, index % small[0]), taken(1, index / small[0]));
        let [r, g, b, a] = average(from, &columns, &rows).map(|part| (part * 255.0).round() as u8);
        *point = Rgba8Pixel { r, g, b, a };
    }
    part
}

fn light(from: &Picture) -> Picture {
    let mut light = haze(from);
    let rim = ambilight(&lengthened(from), RIM, RIM_STRENGTH);
    let start = CARD.map(|side| side - RIM.around());
    let wide = rim.width() as usize;
    let rows = light
        .make_mut_slice()
        .as_chunks_mut::<{ LIGHT[0] }>()
        .0
        .iter_mut()
        .skip(start[1]);
    for (points, rim) in rows.zip(rim.as_slice().chunks_exact(wide)) {
        for (point, rim) in points[start[0]..].iter_mut().zip(rim) {
            let under = dimmed(*point, 1.0 - f32::from(rim.a) / 255.0);
            *point = Rgba8Pixel {
                r: under.r.saturating_add(rim.r),
                g: under.g.saturating_add(rim.g),
                b: under.b.saturating_add(rim.b),
                a: under.a.saturating_add(rim.a),
            };
        }
    }
    light
}

/// What gives the rim: the banner, going on down in the colours of its last row, and dimmer all the way to the end.
fn lengthened(from: &Picture) -> Picture {
    let (wide, tall) = (from.width() as usize, from.height() as usize);
    let mut long = Picture::new(wide as u32, (tall * RIM.rows).div_ceil(BANNER_ROWS) as u32);
    let end = long.height() as f32;
    for (row, points) in long.make_mut_slice().chunks_exact_mut(wide).enumerate() {
        let down = (row as f32 + 0.5) / end;
        // Slow at both ends, so there's no place where it starts or stops.
        let left = (1.0 + (down * std::f32::consts::PI).cos()) / 2.0;
        points.copy_from_slice(&from.as_slice()[row.min(tall - 1) * wide..][..wide]);
        for point in points {
            *point = dimmed(*point, left);
        }
    }
    long
}

fn haze(from: &Picture) -> Picture {
    let [wide, tall] = LIGHT;
    let mut copy: Vec<Light> = vec![[0.0; 4]; wide * tall];
    let part = |at: usize, of: usize, picture: usize| {
        let first = at * picture / of;
        first..((at + 1) * picture).div_ceil(of)
    };
    for row in 0..HAZE[1] {
        for column in 0..HAZE[0] {
            copy[(HAZE_AT[1] + row) * wide + HAZE_AT[0] + column] = average(
                from,
                &part(column, HAZE[0], from.width() as usize),
                &part(row, HAZE[1], from.height() as usize),
            );
        }
    }
    let soft = blurred(&blurred(&copy, BLUR, wide, 1), BLUR, tall, wide);

    let mut haze = Picture::new(wide as u32, tall as u32);
    let mut grain = grain(GRAIN_SEED);
    for (index, (point, soft)) in haze.make_mut_slice().iter_mut().zip(soft).enumerate() {
        let [r, g, b, a] = saturated(soft);
        // Gone before the picture's edge, which would be seen as a line.
        let edge = [(index % wide, wide), (index / wide, tall)]
            .map(|(at, of)| (at.min(of - 1 - at) as f32 / EDGE).min(1.0));
        let left = HAZE_STRENGTH * edge[0] * edge[1] * (255.0 + (grain() - 0.5) * GRAIN);
        let [r, g, b, a] = [r, g, b, a].map(|part| (part.clamp(0.0, a) * left).round() as u8);
        *point = Rgba8Pixel { r, g, b, a };
    }
    haze
}

fn saturated([r, g, b, a]: Light) -> Light {
    let grey = 0.213 * r + 0.715 * g + 0.072 * b;
    let [r, g, b] = [r, g, b].map(|part| grey + (part - grey) * SATURATION);
    [r, g, b, a]
}

/// Fading out towards its bottom.
fn faded(mut picture: Picture) -> Picture {
    let (wide, tall) = (picture.width() as usize, picture.height() as f32);
    for (row, points) in picture.make_mut_slice().chunks_exact_mut(wide).enumerate() {
        let down = (row as f32 + 0.5) / tall;
        let left = ((1.0 - down) / (1.0 - WHOLE)).min(1.0);
        for point in points {
            *point = dimmed(*point, left);
        }
    }
    picture
}

fn dimmed(point: Rgba8Pixel, left: f32) -> Rgba8Pixel {
    let dim = |part: u8| (f32::from(part) * left).round() as u8;
    Rgba8Pixel {
        r: dim(point.r),
        g: dim(point.g),
        b: dim(point.b),
        a: dim(point.a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ambilight::POINTS;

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
        let mut clear = Picture::new(4, 2);
        clear.make_mut_slice().fill(Rgba8Pixel {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        });
        assert!(banner(&Image::from_rgba8(clear)).is_none());
    }

    #[test]
    fn its_light_has_its_own_colours_where_they_are() {
        let light = banner(&halves(680, 240, RED, BLUE)).unwrap().light;
        let (left, right) = (at(&light, 0.26, 0.45), at(&light, 0.74, 0.45));
        assert!(left.r > 2 * left.b, "{left:?}");
        assert!(right.b > 2 * right.r, "{right:?}");
    }

    /// How solid the light is at the card's left, this many points away from it and down from its top.
    fn beside(light: &Image, away: usize, down: usize) -> u8 {
        let light = light.to_rgba8_premultiplied().unwrap();
        light.as_slice()[(CARD[1] + down) * LIGHT[0] + CARD[0] - 1 - away].a
    }

    #[test]
    fn its_light_is_a_bright_rim_over_a_wide_haze() {
        let light = banner(&halves(680, 240, RED, BLUE)).unwrap().light;
        let (rim, haze) = (beside(&light, 0, 20), beside(&light, 28, 20));
        assert!(rim > 150, "{rim}");
        assert!((20..=70).contains(&haze), "{haze}");
        let points = light.to_rgba8_premultiplied().unwrap();
        let mut rows = points.as_slice().as_chunks::<{ LIGHT[0] }>().0.iter();
        assert!(rows.all(|row| row[0].a == 0 && row[LIGHT[0] - 1].a == 0));
    }

    #[test]
    fn its_light_goes_on_down_the_sides_past_its_end() {
        let light = banner(&halves(680, 240, RED, BLUE)).unwrap().light;
        let end = BANNER_ROWS * POINTS;
        let [start, end, past, last] = [15, end, end + 15, end + 65].map(|down| beside(&light, 0, down));
        assert!(
            start > end && end > past && past > last,
            "{start} {end} {past} {last}"
        );
        assert!(past > 40, "{past}");
        assert!(last < 6, "{last}");
    }

    #[test]
    fn a_big_picture_is_made_smaller_and_gives_the_same_light() {
        let [small, big] =
            [(680, 240), (2040, 720)].map(|(wide, tall)| banner(&halves(wide, tall, RED, BLUE)).unwrap());
        assert_eq!(big.picture.size(), small.picture.size());
        let [small, big] = [small, big].map(|banner| banner.light.to_rgba8_premultiplied().unwrap());
        assert_eq!(small.as_slice(), big.as_slice());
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
            assert!(at(&banner.light, 0.5, 0.4).a > 70, "{wide} x {tall}");
        }
    }
}
