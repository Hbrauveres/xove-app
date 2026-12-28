//! A colour as it's written, as eyes order them (OKLCH: light, strength, place on the wheel) and as a picker takes them
//! apart (hue, saturation, brightness).

/// `#rrggbb`, or none for anything else.
pub fn colour(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6 && d.is_ascii())?;
    let all = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = all.to_be_bytes();
    Some([r, g, b])
}

/// As `#rrggbb`.
pub fn written([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Hue from 0 to 360, saturation and brightness from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub hue: f64,
    pub saturation: f64,
    pub brightness: f64,
}

impl Hsv {
    /// A grey has no hue, and black no saturation either: they keep the ones from before, so a picker doesn't jump.
    pub fn of(colour: [u8; 3], before: Self) -> Self {
        let [r, g, b] = colour.map(|part| f64::from(part) / 255.0);
        let most = r.max(g).max(b);
        let span = most - r.min(g).min(b);
        let hue = if span == 0.0 {
            before.hue
        } else if most == r {
            60.0 * ((g - b) / span).rem_euclid(6.0)
        } else if most == g {
            60.0 * ((b - r) / span + 2.0)
        } else {
            60.0 * ((r - g) / span + 4.0)
        };
        Self {
            hue,
            saturation: if most == 0.0 {
                before.saturation
            } else {
                span / most
            },
            brightness: most,
        }
    }

    pub fn colour(self) -> [u8; 3] {
        [5.0, 3.0, 1.0].map(|start| {
            let at = (start + self.hue / 60.0) % 6.0;
            let less = at.min(4.0 - at).clamp(0.0, 1.0);
            (self.brightness * (1.0 - self.saturation * less) * 255.0).round() as u8
        })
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

pub fn to_oklch(colour: [u8; 3]) -> [f64; 3] {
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
pub fn from_oklch([light, chroma, hue]: [f64; 3]) -> [u8; 3] {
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

    #[test]
    fn a_colour_is_read_and_written_and_whats_not_one_is_none() {
        assert_eq!(colour("#0aF010").map(written).as_deref(), Some("#0af010"));
        for wrong in ["", "#", "#12345", "#1234567", "123456", "#12345g", "#éé12", "red"] {
            assert_eq!(colour(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_picker_takes_it_apart_and_gives_the_same_one_back() {
        for text in [
            "#ef4b4b", "#e8b93a", "#3fc46a", "#3f7be0", "#d63f9a", "#000000", "#ffffff",
        ] {
            let one = colour(text).unwrap();
            assert_eq!(written(Hsv::of(one, Hsv::default()).colour()), text);
        }
        let blue = Hsv::of([0, 0, 200], Hsv::default());
        assert_eq!((blue.hue, blue.saturation), (240.0, 1.0));
        assert_eq!(Hsv::of([90; 3], blue).hue, 240.0, "a grey keeps the last hue");
        assert_eq!(
            Hsv::of([0; 3], blue).saturation,
            1.0,
            "and black how strong it was"
        );
    }
}
