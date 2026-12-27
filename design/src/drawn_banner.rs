//! The banner of someone who never chose one, drawn from their code, and one made of colours they chose. The same
//! numbers in the same order as the web app's, so a person looks the same in both.
use crate::ambilight::Picture;
use slint::Rgba8Pixel;

/// One colour and where it is, all out of 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub colour: [u8; 3],
    pub x: f64,
    pub y: f64,
    pub strength: f64,
}

/// In points: stretched to the banner, it's smooth at any size.
const SIZE: [usize; 2] = [150, 50];
/// How wide a banner is for its height. Distances have its height as 1.
const ASPECT: f64 = 3.0;

/// `#rrggbb`, or none for anything else.
pub fn colour(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6 && d.is_ascii())?;
    let all = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = all.to_be_bytes();
    Some([r, g, b])
}

/// The colours of someone who never chose any.
pub fn from_code(code: &str) -> Vec<Spot> {
    let mut random = Random::new(code);
    let count = if random.next() < 0.6 { 3 } else { 2 };
    let colours = palette(&mut random, hue_of(code));
    let mut taken: Vec<[f64; 2]> = Vec::new();
    for _ in 0..3 {
        let place = free_place(&mut random, &taken);
        taken.push(place);
    }
    let mut spots: Vec<_> = colours
        .into_iter()
        .zip(taken)
        .map(|(colour, [x, y])| Spot {
            colour,
            x,
            y,
            strength: random.between(50.0, 95.0).round(),
        })
        .collect();
    spots.truncate(count);
    spots
}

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

/// Numbers from 0 to 1, always the same ones for the same text.
struct Random(u32);

impl Random {
    fn new(text: &str) -> Self {
        Self(text.chars().fold(2_166_136_261, |hash, letter| {
            (hash ^ letter as u32).wrapping_mul(16_777_619)
        }))
    }

    fn next(&mut self) -> f64 {
        let mut h = self.0;
        h = (h ^ (h >> 15)).wrapping_mul(2_246_822_507);
        h = (h ^ (h >> 13)).wrapping_mul(3_266_489_909);
        h ^= h >> 16;
        self.0 = h;
        f64::from(h) / 4_294_967_296.0
    }

    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + self.next() * (to - from)
    }

    fn sign(&mut self) -> f64 {
        if self.next() < 0.5 { 1.0 } else { -1.0 }
    }
}

/// A person's own colour, 0 to 360 on the wheel.
fn hue_of(code: &str) -> f64 {
    let hash = code
        .encode_utf16()
        .fold(7_u32, |hash, unit| (hash * 31 + u32::from(unit)) % 9973);
    (f64::from(hash) * 137.508 % 360.0).round()
}

/// How far a colour turns from the first, how strong it is beside the others, and its own light if it has one.
struct Turned(f64, f64, Option<f64>);

/// Three colours that go together, starting at this one.
fn palette(random: &mut Random, start: f64) -> [[u8; 3]; 3] {
    let way = random.sign();
    let turned = harmony(random);
    let chroma = random.between(0.12, 0.19);
    let step = random.between(0.04, 0.07) * random.sign();
    let light = random.between(0.58, 0.66);
    let mut index = 0.0;
    turned.map(|Turned(turn, strength, own)| {
        let light = light + own.unwrap_or(step * index);
        index += 1.0;
        toned(light, chroma * strength, start + way * turn)
    })
}

fn harmony(random: &mut Random) -> [Turned; 3] {
    // Neighbours, a bridge, a soft opposite, one hue: how often each comes, out of 95.
    let pick = random.next() * 95.0;
    let apart = |span: f64, middle: f64| {
        [
            Turned(0.0, 1.0, None),
            Turned(span / 2.0, middle, None),
            Turned(span, 1.0, None),
        ]
    };
    if pick < 40.0 {
        let step = random.between(20.0, 45.0);
        [0.0, 1.0, 2.0].map(|at| Turned(at * step, 1.0, None))
    } else if pick < 70.0 {
        apart(random.between(90.0, 150.0), 1.0)
    } else if pick < 85.0 {
        apart(random.between(160.0, 180.0), 0.8)
    } else {
        [(0.0, 0.0, -0.1), (10.0, 18.0, 0.0), (20.0, 30.0, 0.12)]
            .map(|(from, to, light)| Turned(random.between(from, to), 1.0, Some(light)))
    }
}

/// Lighter leans warm, and yellows and browns are only ever light.
fn toned(light: f64, chroma: f64, hue: f64) -> [u8; 3] {
    let light = light.clamp(0.45, 0.8);
    let hue = (hue + (light - 0.6) * 60.0).rem_euclid(360.0);
    let muddy = hue > 55.0 && hue < 135.0;
    from_oklch([if muddy { light.max(0.8) } else { light }, chroma, hue])
}

/// Anywhere, a little apart from the others and not under the face. After enough tries, the last one.
fn free_place(random: &mut Random, taken: &[[f64; 2]]) -> [f64; 2] {
    let under_face = |[x, y]: [f64; 2]| x > 38.0 && x < 62.0 && y > 66.0;
    let gap = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]) / 100.0 * ASPECT).hypot((a[1] - b[1]) / 100.0);
    let mut anywhere = || [random.between(6.0, 94.0), random.between(8.0, 92.0)];
    let mut place = anywhere();
    for _ in 1..60 {
        if !under_face(place) && taken.iter().all(|other| gap(place, *other) >= 0.45) {
            return place;
        }
        place = anywhere();
    }
    if under_face(place) {
        [place[0], 66.0]
    } else {
        place
    }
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

type Rows = [[f64; 3]; 3];

/// Björn Ottosson's OKLab.
const TO_LMS: Rows = [
    [0.4122214708, 0.5363325363, 0.0514459929],
    [0.2119034982, 0.6806995451, 0.1073969566],
    [0.0883024619, 0.2817188376, 0.6299787005],
];
const TO_LAB: Rows = [
    [0.2104542553, 0.793617785, -0.0040720468],
    [1.9779984951, -2.428592205, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.808675766],
];
const FROM_LAB: Rows = [
    [1.0, 0.3963377774, 0.2158037573],
    [1.0, -0.1055613458, -0.0638541728],
    [1.0, -0.0894841775, -1.291485548],
];
const TO_RGB: Rows = [
    [4.0767416621, -3.3077115913, 0.2309699292],
    [-1.2684380046, 2.6097574011, -0.3413193965],
    [-0.0041960863, -0.7034186147, 1.707614701],
];

fn times(rows: &Rows, by: [f64; 3]) -> [f64; 3] {
    rows.map(|row| row[0] * by[0] + row[1] * by[1] + row[2] * by[2])
}

fn to_oklch(colour: [u8; 3]) -> [f64; 3] {
    let linear = colour.map(|part| {
        let part = f64::from(part) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    let [light, a, b] = times(&TO_LAB, times(&TO_LMS, linear).map(f64::cbrt));
    [light, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

/// One a screen can't show keeps its light and its hue, and gets weaker until it can.
fn from_oklch([light, chroma, hue]: [f64; 3]) -> [u8; 3] {
    let (sin, cos) = hue.rem_euclid(360.0).to_radians().sin_cos();
    let linear = |chroma: f64| {
        let lms = times(&FROM_LAB, [light, chroma * cos, chroma * sin]);
        times(&TO_RGB, lms.map(|part| part.powi(3)))
    };
    let mut chroma = chroma.max(0.0);
    let mut colour = linear(chroma);
    while chroma > 0.0 && colour.iter().any(|part| !(-0.0005..=1.0005).contains(part)) {
        chroma = (chroma - 0.002).max(0.0);
        colour = linear(chroma);
    }
    colour.map(|part| {
        let part = part.clamp(0.0, 1.0);
        let shown = if part <= 0.0031308 {
            12.92 * part
        } else {
            1.055 * part.powf(1.0 / 2.4) - 0.055
        };
        (shown * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn what_is_not_a_colour_draws_nothing() {
        for wrong in ["", "#", "#12345", "#1234567", "123456", "#12345g", "#éé12", "red"] {
            assert_eq!(colour(wrong), None, "{wrong}");
        }
        assert!(drawn(&[]).is_none());
    }
}
