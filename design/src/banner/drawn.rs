//! A banner made of colours, drawn as the web app draws it.
use super::{
    ASPECT, Spot,
    colour::{from_oklch, to_oklch},
};
use crate::ambilight::Picture;
use slint::Rgba8Pixel;

/// In points: stretched to the banner, it's smooth at any size.
const SIZE: [usize; 2] = [150, 50];

/// Nothing without a colour.
pub fn drawn(spots: &[Spot]) -> Option<Picture> {
    let mut picture = Picture::new(SIZE[0] as u32, SIZE[1] as u32);
    let at = |index: usize| {
        let (column, row) = (index % SIZE[0], index / SIZE[0]);
        [
            (column as f64 + 0.5) / SIZE[0] as f64 * ASPECT,
            (row as f64 + 0.5) / SIZE[1] as f64,
        ]
    };
    let draw: Box<dyn Fn([f64; 2]) -> [f64; 3]> = match spots {
        [] => return None,
        [one] => Box::new(spotlight(*one)),
        many => Box::new(blend(many)),
    };
    for (index, point) in picture.make_mut_slice().iter_mut().enumerate() {
        let [r, g, b] = draw(at(index)).map(|part| part.round().clamp(0.0, 255.0) as u8);
        *point = Rgba8Pixel { r, g, b, a: 255 };
    }
    Some(picture)
}

/// Each colour's share falls from 1 at its place to 0 at the next one's.
fn blend(spots: &[Spot]) -> impl Fn([f64; 2]) -> [f64; 3] {
    let places: Vec<_> = spots
        .iter()
        .map(|spot| [spot.x / 100.0 * ASPECT, spot.y / 100.0, spot.strength / 100.0])
        .collect();
    // Against each other colour, a straight line across the banner: -1 at this one, 1 at the other.
    let sides: Vec<Vec<[f64; 3]>> = places
        .iter()
        .enumerate()
        .map(|(index, a)| {
            let others = places.iter().enumerate().filter(|(other, _)| *other != index);
            others
                .map(|(_, b)| {
                    let gap = (a[0] - b[0]).hypot(a[1] - b[1]).max(0.6).powi(2);
                    let middle = a[0] * a[0] + a[1] * a[1] - b[0] * b[0] - b[1] * b[1];
                    [
                        (b[0] - a[0]) / (gap / 2.0),
                        (b[1] - a[1]) / (gap / 2.0),
                        middle / gap - 0.7 * (a[2] - b[2]),
                    ]
                })
                .collect()
        })
        .collect();
    let colours: Vec<_> = spots.iter().map(|spot| spot.colour.map(f64::from)).collect();
    move |[x, y]| {
        // How far past its sides, the largest of them softened, so nothing jumps where three meet.
        let past = |sides: &Vec<[f64; 3]>| {
            let at = |side: &[f64; 3]| side[0] * x + side[1] * y + side[2];
            let top = sides.iter().map(at).fold(f64::NEG_INFINITY, f64::max);
            let sum: f64 = sides.iter().map(|side| ((at(side) - top) / 0.12).exp()).sum();
            top + 0.12 * sum.ln()
        };
        let shares: Vec<_> = sides
            .iter()
            .map(|sides| ((1.0 - past(sides)) / 2.0).clamp(0.0, 1.0))
            .collect();
        let total: f64 = shares.iter().sum();
        let mut mixed = [0.0; 3];
        for (colour, share) in colours.iter().zip(&shares) {
            let share = if total > 0.0 {
                share / total
            } else {
                1.0 / shares.len() as f64
            };
            for (part, from) in mixed.iter_mut().zip(colour) {
                *part += share * from;
            }
        }
        mixed
    }
}

/// One colour, fading to its own darker shade at an oval just outside the banner.
fn spotlight(spot: Spot) -> impl Fn([f64; 2]) -> [f64; 3] {
    let inner = spot.colour.map(f64::from);
    let outer = if spot.strength >= 100.0 {
        inner
    } else {
        let [light, chroma, hue] = to_oklch(spot.colour);
        let keep = 0.45 + 0.55 * spot.strength / 100.0;
        from_oklch([light * keep, chroma * (0.6 + 0.4 * keep), hue]).map(f64::from)
    };
    let past = std::f64::consts::SQRT_2 / 2.0 * 1.04;
    let (wide, tall) = ((ASPECT * past).powi(2), past.powi(2));
    let (dx, dy) = ((spot.x / 100.0 - 0.5) * ASPECT, spot.y / 100.0 - 0.5);
    let inside = dx * dx / wide + dy * dy / tall - 1.0;
    move |[x, y]| {
        let (ux, uy) = (x - 0.5 * ASPECT - dx, y - 0.5 - dy);
        let a = ux * ux / wide + uy * uy / tall;
        let b = 2.0 * (dx * ux / wide + dy * uy / tall);
        // How much of the way from the colour's place to the oval this point is.
        let way = if a > 0.0 {
            (2.0 * a / (-b + (b * b - 4.0 * a * inside).sqrt())).min(1.0)
        } else {
            0.0
        };
        let share = 1.0 - way * way * (3.0 - 2.0 * way);
        [0, 1, 2].map(|part| inner[part] * share + outer[part] * (1.0 - share))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::banner::{colour, from_code};

    fn at(picture: &Picture, column: usize, row: usize) -> [u8; 3] {
        let point = picture.as_slice()[row * SIZE[0] + column];
        [point.r, point.g, point.b]
    }

    /// What the web app gives for these codes: the colours and their strengths, the first one's place, and three points.
    #[test]
    fn a_code_gives_the_same_banner_as_on_the_web() {
        type Web = (
            &'static str,
            &'static [(&'static str, f64)],
            [f64; 2],
            [[u8; 3]; 3],
        );
        let web: [Web; 5] = [
            (
                "CZ7ZYB3S",
                &[("#8964d6", 61.0), ("#d76b68", 71.0)],
                [24.88048137538135, 10.017587639391422],
                [[137, 100, 214], [215, 107, 104], [215, 107, 104]],
            ),
            (
                "K7Q4M2XP",
                &[("#df5082", 59.0), ("#d13e4c", 64.0), ("#b93800", 73.0)],
                [7.444689830765128, 55.20834053307772],
                [[220, 78, 120], [202, 60, 53], [209, 62, 76]],
            ),
            (
                "K7Q4M2XQ",
                &[("#4da139", 72.0), ("#00b3a4", 85.0), ("#04bef6", 69.0)],
                [48.05123792588711, 20.177927209995687],
                [[77, 161, 57], [72, 162, 64], [4, 190, 246]],
            ),
            (
                "AAAAAAAA",
                &[("#747ffe", 85.0), ("#04978a", 50.0), ("#e2b90c", 72.0)],
                [39.81162231229246, 30.51618756726384],
                [[226, 185, 12], [116, 127, 254], [116, 127, 254]],
            ),
            (
                "P0000999",
                &[("#487ad5", 90.0), ("#8f49a1", 93.0), ("#9b283c", 54.0)],
                [15.325435884296894, 21.083370045758784],
                [[72, 122, 213], [111, 95, 184], [143, 73, 161]],
            ),
        ];
        for (code, colours, [x, y], points) in web {
            let spots = from_code(code);
            let mine: Vec<_> = spots.iter().map(|spot| (spot.colour, spot.strength)).collect();
            let theirs: Vec<_> = colours
                .iter()
                .map(|(text, strength)| (colour(text).unwrap(), *strength))
                .collect();
            assert_eq!(mine, theirs, "{code}");
            assert!(
                (spots[0].x - x).abs() < 1e-9 && (spots[0].y - y).abs() < 1e-9,
                "{code}"
            );
            let picture = drawn(&spots).unwrap();
            assert_eq!(
                [at(&picture, 0, 0), at(&picture, 75, 25), at(&picture, 149, 49)],
                points,
                "{code}"
            );
        }
    }

    #[test]
    fn one_colour_is_a_light_as_on_the_web_and_plain_at_full_strength() {
        let mut one = Spot {
            colour: colour("#8a63d9").unwrap(),
            x: 30.0,
            y: 40.0,
            strength: 60.0,
        };
        let picture = drawn(&[one]).unwrap();
        assert_eq!(
            [at(&picture, 0, 0), at(&picture, 45, 20), at(&picture, 149, 49)],
            [[100, 64, 167], [138, 99, 217], [99, 63, 166]]
        );
        one.strength = 100.0;
        let plain = drawn(&[one]).unwrap();
        assert!((0..150).all(|column| at(&plain, column, 7) == one.colour));
    }

    #[test]
    fn without_a_colour_theres_nothing() {
        assert!(drawn(&[]).is_none());
    }
}
