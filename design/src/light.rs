//! The soft light behind the card of signing in: a small picture, made once from its colours, that the window
//! stretches. Nothing is blurred while it's on the screen.
use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};

/// The design's light, on a card 340 wide: a shape in the colours, blurred, more vivid, and half see-through.
const WIDTH: f32 = 460.0;
const HEIGHT: f32 = 170.0;
const BLUR: f32 = 46.0;
const VIVID: f32 = 1.3;
const STRENGTH: f32 = 0.5;
/// The way the colours follow each other, as CSS counts it.
const ANGLE: f32 = 120.0;
/// One point of the picture is this many of the design's. It's so soft that nothing is lost.
const POINT: f32 = 4.0;
/// The picture, with the shape in its middle and the blur all around. `Sizes.light-…` puts it behind the card.
const ACROSS: usize = 184;
const DOWN: usize = 112;

/// Red, green, blue and how solid it is, from 0 to 1, with the colours already dimmed by it.
type Light = [f32; 4];

/// The light in these colours, each at its place from 0, at the top left, to 1. Without colours, there's none.
pub fn light(colours: &[(Color, f32)]) -> Image {
    if colours.is_empty() {
        return Image::default();
    }
    let shape = (0..DOWN)
        .flat_map(|row| (0..ACROSS).map(move |column| (row, column)))
        .map(|(row, column)| point(colours, column, row))
        .collect::<Vec<_>>();
    let soft = blurred(&blurred(&shape, 1), ACROSS);
    let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(ACROSS as u32, DOWN as u32);
    for (pixel, light) in picture.make_mut_slice().iter_mut().zip(soft) {
        let [r, g, b, a] = vivid(light).map(|part| (part * STRENGTH * 255.0).round() as u8);
        *pixel = Rgba8Pixel { r, g, b, a };
    }
    Image::from_rgba8_premultiplied(picture)
}

/// The shape before the blur, at one point.
fn point(colours: &[(Color, f32)], column: usize, row: usize) -> Light {
    let x = (column as f32 + 0.5 - ACROSS as f32 / 2.0) * POINT;
    let y = (row as f32 + 0.5 - DOWN as f32 / 2.0) * POINT;
    if x.abs() > WIDTH / 2.0 || y.abs() > HEIGHT / 2.0 {
        return [0.0; 4];
    }
    let (sin, cos) = ANGLE.to_radians().sin_cos();
    let length = (WIDTH * sin).abs() + (HEIGHT * cos).abs();
    let place = (x * sin - y * cos) / length + 0.5;
    let next = colours
        .iter()
        .position(|(_, at)| *at >= place)
        .unwrap_or(colours.len() - 1);
    let (from, to) = (colours[next.saturating_sub(1)], colours[next]);
    let part = if to.1 > from.1 {
        ((place - from.1) / (to.1 - from.1)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let mix = |from: u8, to: u8| (f32::from(from) * (1.0 - part) + f32::from(to) * part) / 255.0;
    [
        mix(from.0.red(), to.0.red()),
        mix(from.0.green(), to.0.green()),
        mix(from.0.blue(), to.0.blue()),
        1.0,
    ]
}

/// Blurred one way: along the rows when the next point is 1 away, along the columns when it's a row away.
fn blurred(picture: &[Light], next: usize) -> Vec<Light> {
    let spread = BLUR / POINT;
    let reach = (3.0 * spread).ceil() as isize;
    let weights: Vec<f32> = (-reach..=reach)
        .map(|far| (-(far as f32).powi(2) / (2.0 * spread * spread)).exp())
        .collect();
    let whole: f32 = weights.iter().sum();
    let (line, places) = if next == 1 { (ACROSS, 1) } else { (DOWN, ACROSS) };
    (0..picture.len())
        .map(|index| {
            let place = (index / places) % line;
            let mut light = [0.0; 4];
            for (weight, far) in weights.iter().zip(-reach..=reach) {
                // Nothing shines from outside the picture.
                let Some(from) = place.checked_add_signed(far).filter(|from| *from < line) else {
                    continue;
                };
                let near = picture[index - place * next + from * next];
                for (sum, part) in light.iter_mut().zip(near) {
                    *sum += part * weight / whole;
                }
            }
            light
        })
        .collect()
}

/// More vivid, as CSS's `saturate` does it, and never brighter than it's solid.
fn vivid([r, g, b, a]: Light) -> Light {
    let grey = 0.213 * r + 0.715 * g + 0.072 * b;
    let more = |part: f32| (grey + (part - grey) * VIVID).clamp(0.0, a);
    [more(r), more(g), more(b), a]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(colours: &[(Color, f32)]) -> SharedPixelBuffer<Rgba8Pixel> {
        light(colours).to_rgba8_premultiplied().unwrap()
    }

    fn at(picture: &SharedPixelBuffer<Rgba8Pixel>, column: usize, row: usize) -> Rgba8Pixel {
        picture.as_slice()[row * ACROSS + column]
    }

    #[test]
    fn without_colours_there_is_no_light() {
        assert_eq!(light(&[]).size().width, 0);
    }

    #[test]
    fn the_first_colour_is_at_the_left_and_the_last_at_the_right() {
        let red = Color::from_rgb_u8(255, 0, 0);
        let blue = Color::from_rgb_u8(0, 0, 255);
        let picture = pixels(&[(red, 0.0), (blue, 1.0)]);
        let left = at(&picture, ACROSS / 4, DOWN / 2);
        let right = at(&picture, ACROSS * 3 / 4, DOWN / 2);
        assert!(left.r > 2 * left.b, "{left:?}");
        assert!(right.b > 2 * right.r, "{right:?}");
    }

    #[test]
    fn it_is_strongest_in_the_middle_and_gone_at_its_edges() {
        let picture = pixels(&[(Color::from_rgb_u8(255, 255, 255), 0.0)]);
        let middle = at(&picture, ACROSS / 2, DOWN / 2).a;
        assert!((100..=128).contains(&middle), "{middle}");
        for (column, row) in [
            (0, DOWN / 2),
            (ACROSS - 1, DOWN / 2),
            (ACROSS / 2, 0),
            (ACROSS / 2, DOWN - 1),
        ] {
            assert!(at(&picture, column, row).a <= 1, "{column}, {row}");
        }
        // It never goes up again on its way out.
        let row: Vec<u8> = (ACROSS / 2..ACROSS)
            .map(|column| at(&picture, column, DOWN / 2).a)
            .collect();
        assert!(row.is_sorted_by(|near, far| near >= far));
    }

    #[test]
    fn no_colour_is_brighter_than_it_is_solid() {
        let picture = pixels(&[
            (Color::from_rgb_u8(255, 0, 40), 0.0),
            (Color::from_rgb_u8(255, 220, 0), 1.0),
        ]);
        assert!(
            picture
                .as_slice()
                .iter()
                .all(|p| p.r <= p.a && p.g <= p.a && p.b <= p.a)
        );
    }
}
