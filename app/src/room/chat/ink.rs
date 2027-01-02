//! The colour of someone's name in the chat: the one there's most of in their picture, light enough to be read.
use slint::Color;
use xove_design::Picture;

/// The picture is looked at in this many squares a side.
const SQUARES: usize = 48;
/// The circle of colours is cut in this many parts.
const PARTS: usize = 24;
/// A colour with less than this is grey, and doesn't count.
const GREY: f32 = 0.03;
/// Less than this in all of it, and the whole picture is.
const ALL_GREY: f32 = 0.012;
/// How light every name is.
const LIGHT: f32 = 0.77;
const PLAIN: [u8; 3] = [0xdd, 0xdb, 0xe1];
/// For whoever has no picture.
const INKS: [[u8; 3]; 4] = [
    [0xc7, 0x7d, 0xff],
    [0x3e, 0xcf, 0xc4],
    [0xff, 0x86, 0xb8],
    [0xa9, 0xb4, 0xff],
];

fn colour([red, green, blue]: [u8; 3]) -> Color {
    Color::from_rgb_u8(red, green, blue)
}

/// Before it's known whether their picture has one.
pub fn plain() -> Color {
    colour(PLAIN)
}

/// Always the same for the same person.
pub fn of_code(code: &str) -> Color {
    let sum: usize = code.bytes().map(usize::from).sum();
    colour(INKS[sum % INKS.len()])
}

fn linear(part: u8) -> f32 {
    let part = f32::from(part) / 255.0;
    if part <= 0.04045 {
        part / 12.92
    } else {
        ((part + 0.055) / 1.055).powf(2.4)
    }
}

/// How light, and how far to red and to yellow: Oklab.
fn lab([red, green, blue]: [f32; 3]) -> [f32; 3] {
    let long = (0.412_221_47 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let middle = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    [
        0.210_454_26 * long + 0.793_617_8 * middle - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * middle + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * middle - 0.808_675_77 * short,
    ]
}

/// The screen's colour for one of those, as near as it has.
fn screen([light, a, b]: [f32; 3]) -> Color {
    let long = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let middle = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let short = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let parts = [
        4.076_741_7 * long - 3.307_711_6 * middle + 0.230_969_94 * short,
        -1.268_438 * long + 2.609_757_4 * middle - 0.341_319_4 * short,
        -0.004_196_086_3 * long - 0.703_418_6 * middle + 1.707_614_7 * short,
    ];
    colour(parts.map(|part| {
        let part = part.clamp(0.0, 1.0);
        let part = if part <= 0.003_130_8 {
            part * 12.92
        } else {
            1.055 * part.powf(1.0 / 2.4) - 0.055
        };
        (part * 255.0).round() as u8
    }))
}

pub fn of_picture(picture: &Picture) -> Color {
    let [wide, tall] = [picture.width() as usize, picture.height() as usize];
    if wide == 0 || tall == 0 {
        return plain();
    }
    let all = picture.as_slice();
    // Of each part of the circle: how much colour, and where it points.
    let mut parts = [[0.0_f32; 3]; PARTS];
    let mut whole = 0.0;
    for row in 0..SQUARES {
        for column in 0..SQUARES {
            let at = (row * tall / SQUARES) * wide + column * wide / SQUARES;
            let one = all[at];
            let [_, a, b] = lab([one.r, one.g, one.b].map(linear));
            let strength = a.hypot(b);
            whole += strength;
            if strength < GREY {
                continue;
            }
            let turn = b.atan2(a).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
            let part = &mut parts[((turn * PARTS as f32) as usize).min(PARTS - 1)];
            part[0] += strength;
            part[1] += a * strength;
            part[2] += b * strength;
        }
    }
    if whole / ((SQUARES * SQUARES) as f32) < ALL_GREY {
        return plain();
    }
    // With half of each one beside it: a colour can fall between two of them.
    let with_those_beside = |at: usize| {
        let beside = [parts[(at + PARTS - 1) % PARTS], parts[(at + 1) % PARTS]];
        [0, 1, 2].map(|what| parts[at][what] + (beside[0][what] + beside[1][what]) / 2.0)
    };
    let most = (0..PARTS).map(with_those_beside);
    let most = most.max_by(|one, other| one[0].total_cmp(&other[0]));
    let [weight, a, b] = most.unwrap_or_default();
    if weight == 0.0 {
        return plain();
    }
    let [a, b] = [a / weight, b / weight];
    let strength = a.hypot(b);
    let wanted = (strength * 1.3).clamp(0.09, 0.16);
    screen([LIGHT, a / strength * wanted, b / strength * wanted])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose left part, in hundredths, is of one colour, and the rest of another.
    fn picture(one: [u8; 3], part: u32, other: [u8; 3]) -> Picture {
        let mut picture = Picture::new(100, 100);
        for (at, pixel) in picture.make_mut_slice().iter_mut().enumerate() {
            let [r, g, b] = if (at as u32 % 100) < part { one } else { other };
            (pixel.r, pixel.g, pixel.b, pixel.a) = (r, g, b, 255);
        }
        picture
    }

    fn hue(colour: Color) -> f32 {
        let [_, a, b] = lab([colour.red(), colour.green(), colour.blue()].map(linear));
        b.atan2(a).to_degrees().rem_euclid(360.0)
    }

    fn light(colour: Color) -> f32 {
        lab([colour.red(), colour.green(), colour.blue()].map(linear))[0]
    }

    #[test]
    fn its_the_colour_theres_most_of_and_always_light_enough() {
        let (red, blue, grey) = ([150, 20, 20], [20, 40, 160], [90, 90, 92]);
        for (picture, like) in [
            (picture(red, 70, blue), red),
            (picture(red, 30, blue), blue),
            // A little colour counts more than a lot of grey.
            (picture(red, 20, grey), red),
        ] {
            let ink = of_picture(&picture);
            let away = (hue(ink) - hue(colour(like))).abs();
            assert!(away.min(360.0 - away) < 12.0, "{like:?} {ink:?}");
            assert!((light(ink) - LIGHT).abs() < 0.03, "{ink:?}");
        }
    }

    #[test]
    fn with_no_colour_its_plain_and_with_no_picture_its_the_persons() {
        assert_eq!(of_picture(&picture([20; 3], 50, [230; 3])), plain());
        assert_eq!(of_picture(&Picture::new(0, 0)), plain());
        assert_eq!(of_code("BIA"), of_code("BIA"));
        let all: std::collections::HashSet<_> = ["A", "B", "C", "D"]
            .map(|code| of_code(code).as_argb_encoded())
            .into();
        assert_eq!(all.len(), 4);
    }
}
