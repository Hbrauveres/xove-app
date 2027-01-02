//! The picture of a notification in Windows: a person's in a circle, a room's in a square with round corners, or the letters
//! that stand for either, as in the window.
use crate::Picture;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
    zeno::{Format, Vector},
};

/// The window's own, for names and letters.
const FONT: &[u8] = include_bytes!("../fonts/WixMadeforText-SemiBold.ttf");
/// `Colours.text` and `Colours.face`.
const INK: [u8; 3] = [0xf1, 0xf0, 0xf2];
const TILE: [u8; 3] = [0x3a, 0x3a, 0x43];
/// The size of the letters, and a room's corner, by how wide it all is.
const LETTERS: f32 = 16.0 / 48.0;
const CORNER: f32 = 8.0 / 48.0;
/// In how many places a pixel at the edge is looked at, each way.
const LOOKS: u32 = 8;

/// `size` pixels wide and tall. None when it has nothing to show: no picture, and letters that the font doesn't have.
pub fn said_picture(
    picture: Option<&Picture>,
    letters: &str,
    round: bool,
    size: u32,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let mut made = match picture.filter(|picture| picture.width() > 0 && picture.height() > 0) {
        Some(picture) => fills(picture, size),
        None => lettered(letters, size)?,
    };
    let corner = size as f32 * if round { 0.5 } else { CORNER };
    for (index, pixel) in made.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as u32 % size, index as u32 / size);
        pixel.a = (f32::from(pixel.a) * inside(x, y, size as f32, corner)).round() as u8;
    }
    Some(made)
}

/// How much of this pixel is inside the shape.
fn inside(x: u32, y: u32, size: f32, corner: f32) -> f32 {
    let out = |at: f32| (corner - at).max(at - (size - corner)).max(0.0);
    let part = |at: u32, look: u32| at as f32 + (look as f32 + 0.5) / LOOKS as f32;
    let looks = (0..LOOKS * LOOKS)
        .filter(|look| out(part(x, look % LOOKS)).hypot(out(part(y, look / LOOKS))) <= corner)
        .count();
    looks as f32 / (LOOKS * LOOKS) as f32
}

/// The middle of it, as big as fits, over the tile: a picture can be see-through. Each pixel is the mean of what it covers.
fn fills(picture: &Picture, size: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    let (wide, tall) = (picture.width(), picture.height());
    let side = wide.min(tall);
    let [left, top] = [wide, tall].map(|whole| (whole - side) / 2);
    let reach = |at: u32| {
        let from = at * side / size;
        from..((at + 1) * side).div_ceil(size).clamp(from + 1, side)
    };
    let (from, mut made) = (picture.as_slice(), SharedPixelBuffer::new(size, size));
    for (index, pixel) in made.make_mut_slice().iter_mut().enumerate() {
        let (mut sum, mut many) = ([0u32; 4], 0);
        for y in reach(index as u32 / size) {
            for x in reach(index as u32 % size) {
                let one = from[((top + y) * wide + left + x) as usize];
                let parts = [one.r, one.g, one.b, one.a].map(u32::from);
                sum.iter_mut().zip(parts).for_each(|(sum, part)| *sum += part);
                many += 1;
            }
        }
        let [r, g, b, a] = sum.map(|sum| sum / many);
        // Its colours already count how see-through it is.
        let over = |part: u32, tile: u8| (part + u32::from(tile) * (255 - a) / 255).min(255) as u8;
        *pixel = Rgba8Pixel {
            r: over(r, TILE[0]),
            g: over(g, TILE[1]),
            b: over(b, TILE[2]),
            a: 255,
        };
    }
    made
}

/// The letters in the middle of the tile.
fn lettered(letters: &str, size: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let font = FontRef::from_index(FONT, 0)?;
    let tall = size as f32 * LETTERS;
    let (map, widths) = (font.charmap(), font.glyph_metrics(&[]).scale(tall));
    let glyphs: Vec<_> = letters.chars().map(|letter| map.map(letter)).collect();
    if glyphs.is_empty() || glyphs.contains(&0) {
        return None;
    }
    let wide: f32 = glyphs.iter().map(|glyph| widths.advance_width(*glyph)).sum();
    let mut from = (size as f32 - wide) / 2.0;
    let foot = ((size as f32 + font.metrics(&[]).scale(tall).cap_height) / 2.0).round();
    let [r, g, b] = TILE;
    let mut made = SharedPixelBuffer::new(size, size);
    made.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(tall).hint(false).build();
    for glyph in glyphs {
        let drawn = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .offset(Vector::new(from.fract(), 0.0))
            .render(&mut scaler, glyph);
        // A space has nothing to draw.
        if let Some(drawn) = drawn.filter(|drawn| drawn.placement.width > 0) {
            let corner = [
                from.floor() as i32 + drawn.placement.left,
                foot as i32 - drawn.placement.top,
            ];
            for (index, ink) in drawn.data.iter().enumerate() {
                let [x, y] = [
                    index as u32 % drawn.placement.width,
                    index as u32 / drawn.placement.width,
                ];
                let [x, y] = [corner[0] + x as i32, corner[1] + y as i32];
                if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                    let pixel = &mut made.make_mut_slice()[(y as u32 * size + x as u32) as usize];
                    let mix = |from: u8, to: u8| {
                        ((u32::from(from) * (255 - u32::from(*ink)) + u32::from(to) * u32::from(*ink)) / 255)
                            as u8
                    };
                    (pixel.r, pixel.g, pixel.b) =
                        (mix(pixel.r, INK[0]), mix(pixel.g, INK[1]), mix(pixel.b, INK[2]));
                }
            }
        }
        from += widths.advance_width(glyph);
    }
    Some(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(picture: &SharedPixelBuffer<Rgba8Pixel>, x: u32, y: u32) -> [u8; 4] {
        let one = picture.as_slice()[(y * picture.width() + x) as usize];
        [one.r, one.g, one.b, one.a]
    }

    #[test]
    fn a_person_is_round_and_a_room_is_square() {
        let mut picture = Picture::new(300, 200);
        picture.make_mut_slice().fill(slint::Rgba8Pixel {
            r: 200,
            g: 0,
            b: 0,
            a: 255,
        });
        let person = said_picture(Some(&picture), "L", true, 32).unwrap();
        let room = said_picture(Some(&picture), "So", false, 32).unwrap();
        assert_eq!(at(&person, 16, 16), [200, 0, 0, 255]);
        assert_eq!([at(&person, 3, 3)[3], at(&room, 3, 3)[3]], [0, 255]);
        assert_eq!(at(&room, 0, 0)[3], 0, "its corners are round");
        assert_eq!(at(&person, 16, 0)[3], 255, "it's as big as it can be");
    }

    /// Writes them in `XOVE_PICTURES`, to look at.
    #[test]
    #[ignore = "writes pictures"]
    fn pictures_of_what_windows_says() {
        let painted = crate::drawn(&crate::from_code("S0FA0000")).unwrap();
        for size in [32, 40, 48, 64] {
            for round in [false, true] {
                let shape = if round { "person" } else { "room" };
                for (what, picture) in [("letters", None), ("picture", Some(&painted))] {
                    let made = said_picture(picture, "Lé", round, size).unwrap();
                    crate::tray::tests::save(format!("said-{shape}-{what}-{size}.png"), made);
                }
            }
        }
    }

    #[test]
    fn without_a_picture_its_letters_stand_in_the_middle() {
        for size in [32, 48, 64] {
            let tile = said_picture(None, "So", false, size).unwrap();
            let inked: Vec<_> = (0..size * size)
                .filter(|index| at(&tile, index % size, index / size)[0] > 0x90)
                .map(|index| [index % size, index / size])
                .collect();
            for side in [0, 1] {
                let all = inked.iter().map(|at| at[side]);
                let (least, most) = (all.clone().min().unwrap(), all.max().unwrap());
                let middle = (least + most + 1) as f32 / 2.0;
                assert!(
                    (middle - size as f32 / 2.0).abs() <= 1.5,
                    "{size}: {least} to {most}"
                );
            }
        }
        assert!(said_picture(None, "", true, 32).is_none());
        assert!(
            said_picture(None, "🛋", false, 32).is_none(),
            "it isn't in the font"
        );
    }
}
