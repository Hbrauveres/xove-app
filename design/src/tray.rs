//! Xovê's icon in the tray, drawn for each size from the logo's own lines. It's always the same logo, in white, and its eye
//! and its corner say the state. Only sharing lights all of it.
//!
//! Each pixel is looked at in many places: at 16 px a line is hardly more than one, and has to keep its edges.
use slint::{Rgba8Pixel, SharedPixelBuffer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TraySign {
    Out,
    InRoom,
    Live,
    Update,
    Notice,
    SignedOut,
}

impl TraySign {
    pub const ALL: [Self; 6] = [
        Self::Out,
        Self::InRoom,
        Self::Live,
        Self::Update,
        Self::Notice,
        Self::SignedOut,
    ];
}

type Colour = [u8; 3];

const INK: Colour = [0xeb, 0xeb, 0xec];
/// The white parts on a light taskbar.
const DARK: Colour = [0x1b, 0x1b, 0x1f];
const REST: Colour = [0xef, 0x4b, 0x4b];
const GREEN: Colour = [0x2f, 0xce, 0x74];
const RED: Colour = [0xff, 0x2f, 0x3d];
const BLUE: Colour = [0x3d, 0x9b, 0xff];
const GOLD: Colour = [0xff, 0xcc, 0x33];
const NO_LIGHT: Colour = [0x85, 0x86, 0x8f];
/// Behind it, on the button in the taskbar.
const TILE: Colour = [0x0b, 0x0b, 0x0d];

/// The logo is drawn on this many parts of its own, and is a little narrower than tall.
const GRID: f32 = 146.0;
const ASIDE: f32 = 3.5;
/// In how many places a pixel is looked at, each way.
const LOOKS: u32 = 12;
/// Under this size its lines are thicker.
const SMALL: u32 = 30;
/// The button's picture, by the one it's drawn at: its corners, and the sign in it.
const BUTTON: f32 = 28.0;
const BUTTON_CORNER: f32 = 6.0;
const BUTTON_SIGN: f32 = 18.0;

struct Drawing {
    line: f32,
    small: bool,
    sign: TraySign,
    body: Colour,
    light: Option<Colour>,
    /// A pixel, in parts of the logo.
    pixel: f32,
    /// The "!": how wide its line is, and each of its parts, in whole pixels.
    mark: [f32; 2],
}

fn is_in([x, y]: [f32; 2], [left, top, right, bottom]: [f32; 4]) -> bool {
    x >= left && x < right && y >= top && y < bottom
}

/// A place at this angle around the eye, in degrees.
fn around(angle: f32, far: f32) -> [f32; 2] {
    let (sin, cos) = angle.to_radians().sin_cos();
    [69.5 + far * cos, 73.0 + far * sin]
}

fn is_in_triangle(at: [f32; 2], [a, b, c]: [[f32; 2]; 3]) -> bool {
    let side = |from: [f32; 2], to: [f32; 2]| {
        (to[0] - from[0]) * (at[1] - from[1]) - (to[1] - from[1]) * (at[0] - from[0])
    };
    let sides = [side(a, b), side(b, c), side(c, a)];
    sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
}

impl Drawing {
    fn new(sign: TraySign, size: u32, on_light: bool) -> Self {
        let small = size < SMALL;
        let ink = if on_light { DARK } else { INK };
        let (body, light) = match sign {
            TraySign::Out => (ink, Some(REST)),
            TraySign::InRoom => (ink, Some(GREEN)),
            TraySign::Live => (RED, Some(RED)),
            TraySign::Update => (ink, Some(BLUE)),
            TraySign::Notice => (ink, Some(GOLD)),
            TraySign::SignedOut => (NO_LIGHT, None),
        };
        let whole = |part: f32| (size as f32 / part).round().max(1.0);
        Self {
            line: if small { 13.0 } else { 10.0 },
            small,
            sign,
            body,
            light,
            pixel: GRID / size as f32,
            mark: [whole(8.0), whole(16.0)],
        }
    }

    /// The colour at this place of the logo, or none.
    fn at(&self, at: [f32; 2]) -> Option<Colour> {
        let half = self.line / 2.0;
        let says = self.sign == TraySign::Notice;
        let (middle, ring, eye) = match self.sign {
            TraySign::Notice if self.small => ([66.0, 76.0], 37.0, 22.0),
            TraySign::Notice => ([66.0, 76.0], 39.0, 25.0),
            TraySign::Update => ([69.5, 73.0], 45.0, if self.small { 22.0 } else { 25.0 }),
            _ => ([69.5, 73.0], 45.0, 29.4),
        };
        let far = (at[0] - middle[0]).hypot(at[1] - middle[1]);
        if let Some(light) = self.light.filter(|_| far < eye) {
            return Some(light);
        }
        let in_ring = (far - ring).abs() < half;
        let is_body = if self.sign == TraySign::Update {
            self.turns(at, in_ring)
        } else {
            in_ring
        };
        if is_body {
            return Some(self.body);
        }
        let corner = if says {
            self.is_mark(at)
        } else {
            self.is_corner(at)
        };
        if corner {
            return Some(self.light.unwrap_or(self.body));
        }
        let (near, low, [left, right]) = (5.0 - half, 5.0 + half, self.sides());
        let corners = [
            [left, near, 31.0, low],
            [left, near, low, 31.0],
            [left, 141.0 - half, 31.0, 141.0 + half],
            [left, 115.0, low, 141.0 + half],
            [108.0, 141.0 - half, right, 141.0 + half],
            [134.0 - half, 115.0, right, 141.0 + half],
        ];
        corners.iter().any(|part| is_in(at, *part)).then_some(self.body)
    }

    /// How far its corners go to the left and to the right. A small one's end with the picture, or both edges would be
    /// blurred: what's missing there is a quarter of a pixel.
    fn sides(&self) -> [f32; 2] {
        let half = self.line / 2.0;
        if self.small {
            [-ASIDE, GRID - ASIDE]
        } else {
            [5.0 - half, 134.0 + half]
        }
    }

    fn is_corner(&self, at: [f32; 2]) -> bool {
        let (half, [_, right]) = (self.line / 2.0, self.sides());
        let along = [108.0, 5.0 - half, right, 5.0 + half];
        let down = [134.0 - half, 5.0 - half, right, 31.0];
        is_in(at, along) || is_in(at, down)
    }

    /// The "!", on whole pixels at the right edge.
    fn is_mark(&self, at: [f32; 2]) -> bool {
        let ([wide, part], pixel) = (self.mark, self.pixel);
        let right = GRID - ASIDE;
        let left = right - wide * pixel;
        is_in(at, [left, 0.0, right, 4.0 * part * pixel])
            || is_in(at, [left, 5.0 * part * pixel, right, 7.0 * part * pixel])
    }

    /// Two arrows that go round.
    fn turns(&self, at: [f32; 2], in_ring: bool) -> bool {
        let (wide, long) = if self.small { (20.0, 36.0) } else { (17.0, 31.0) };
        let angle = (at[1] - 73.0).atan2(at[0] - 69.5).to_degrees();
        [0.0, 180.0].iter().any(|from| {
            let along = (angle - (from - 15.0)).rem_euclid(360.0);
            let head = [
                around(from + 107.0, 45.0 - wide),
                around(from + 107.0 + long, 43.0),
                around(from + 107.0, 45.0 + wide),
            ];
            in_ring && along < 124.0 || is_in_triangle(at, head)
        })
    }
}

/// The mean of what's seen in many places of a pixel.
fn painted(size: u32, seen: impl Fn([f32; 2]) -> Option<Colour>) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    for (index, pixel) in picture.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as u32 % size, index as u32 / size);
        let (mut sum, mut many) = ([0u32; 3], 0);
        for look in 0..LOOKS * LOOKS {
            let part = |at: u32, look: u32| at as f32 + (look as f32 + 0.5) / LOOKS as f32;
            if let Some(colour) = seen([part(x, look % LOOKS), part(y, look / LOOKS)]) {
                many += 1;
                sum.iter_mut()
                    .zip(colour)
                    .for_each(|(sum, one)| *sum += u32::from(one));
            }
        }
        if many > 0 {
            let [r, g, b] = sum.map(|sum| ((sum + many / 2) / many) as u8);
            let a = (many * 255 / (LOOKS * LOOKS)) as u8;
            *pixel = Rgba8Pixel { r, g, b, a };
        }
    }
    picture
}

/// The icon, `size` pixels wide and tall. `on_light`: the taskbar is light.
pub fn tray_icon(sign: TraySign, size: u32, on_light: bool) -> SharedPixelBuffer<Rgba8Pixel> {
    let drawing = Drawing::new(sign, size, on_light);
    let part = drawing.pixel;
    painted(size, |[x, y]| drawing.at([x * part - ASIDE, y * part]))
}

/// The button in the taskbar while I share: the same sign, on the dark it's always seen on.
pub fn live_button(size: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    on_tile(TraySign::Live, size)
}

/// The logo in the same way, for what Windows says for Xovê.
pub fn app_button(size: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    on_tile(TraySign::Out, size)
}

fn on_tile(sign: TraySign, size: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    let whole = size as f32;
    // On whole pixels, as the one in the tray.
    let inside = (whole * BUTTON_SIGN / BUTTON).round() as u32;
    let inside = inside + (size - inside) % 2;
    let (drawing, from) = (Drawing::new(sign, inside, false), (size - inside) as f32 / 2.0);
    let corner = whole * BUTTON_CORNER / BUTTON;
    painted(size, |[x, y]| {
        let out = |at: f32| (corner - at).max(at - (whole - corner)).max(0.0);
        if out(x).hypot(out(y)) > corner {
            return None;
        }
        let at = [(x - from) * drawing.pixel - ASIDE, (y - from) * drawing.pixel];
        drawing.at(at).or(Some(TILE))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn at(picture: &SharedPixelBuffer<Rgba8Pixel>, x: u32, y: u32) -> Rgba8Pixel {
        picture.as_slice()[(y * picture.width() + x) as usize]
    }

    fn colour(pixel: Rgba8Pixel) -> Colour {
        [pixel.r, pixel.g, pixel.b]
    }

    #[test]
    fn its_eye_says_the_state_at_every_size() {
        for size in [16, 20, 24, 32, 40] {
            let eye = |sign| at(&tray_icon(sign, size, false), size / 2, size / 2);
            for (sign, light) in [
                (TraySign::Out, REST),
                (TraySign::InRoom, GREEN),
                (TraySign::Live, RED),
                (TraySign::Update, BLUE),
                (TraySign::Notice, GOLD),
            ] {
                assert_eq!(colour(eye(sign)), light, "{sign:?} at {size}");
            }
            assert_eq!(eye(TraySign::SignedOut).a, 0, "no light at {size}");
        }
    }

    #[test]
    fn each_state_looks_like_none_of_the_others() {
        for size in [16, 20, 24, 32] {
            let all: HashSet<Vec<u8>> = TraySign::ALL
                .iter()
                .map(|sign| tray_icon(*sign, size, false).as_bytes().to_vec())
                .collect();
            assert_eq!(all.len(), TraySign::ALL.len());
        }
    }

    #[test]
    fn on_a_light_taskbar_only_the_white_is_dark() {
        let has = |sign, on_light, wanted: Colour| {
            let picture = tray_icon(sign, 32, on_light);
            picture
                .as_slice()
                .iter()
                .any(|pixel| pixel.a == 255 && colour(*pixel) == wanted)
        };
        for sign in [
            TraySign::Out,
            TraySign::InRoom,
            TraySign::Update,
            TraySign::Notice,
        ] {
            assert!(has(sign, false, INK) && !has(sign, false, DARK), "{sign:?}");
            assert!(has(sign, true, DARK) && !has(sign, true, INK), "{sign:?}");
        }
        for sign in [TraySign::Live, TraySign::SignedOut] {
            let same = tray_icon(sign, 32, true).as_bytes() == tray_icon(sign, 32, false).as_bytes();
            assert!(same, "{sign:?}");
        }
    }

    /// At 16 px the "!" is two whole pixels wide, with one clear of the ring.
    #[test]
    fn the_mark_of_a_notice_is_sharp_and_stands_clear() {
        let picture = tray_icon(TraySign::Notice, 16, false);
        for y in [0, 1, 2, 3, 5, 6] {
            for x in [14, 15] {
                assert_eq!((at(&picture, x, y).a, colour(at(&picture, x, y))), (255, GOLD));
            }
        }
        for y in 0..8 {
            assert_eq!(at(&picture, 13, y).a, 0, "line {y}");
        }
        assert_eq!(at(&picture, 15, 4).a, 0);
    }

    #[test]
    fn the_taskbars_button_has_the_sign_on_its_tile() {
        for size in [24, 32, 48] {
            let picture = live_button(size);
            assert_eq!(at(&picture, 0, 0).a, 0, "round");
            assert_eq!(colour(at(&picture, size / 2, 1)), TILE);
            assert_eq!(colour(at(&picture, size / 2, size / 2)), RED);
        }
    }

    /// Writes them all in `XOVE_PICTURES`, to look at.
    #[test]
    #[ignore = "writes pictures"]
    fn pictures_of_the_tray_icon() {
        let folder = std::path::PathBuf::from(std::env::var("XOVE_PICTURES").unwrap());
        let save = |name: String, picture: SharedPixelBuffer<Rgba8Pixel>| {
            let file = std::fs::File::create(folder.join(name)).unwrap();
            let mut to = png::Encoder::new(file, picture.width(), picture.height());
            to.set_color(png::ColorType::Rgba);
            let mut to = to.write_header().unwrap();
            to.write_image_data(picture.as_bytes()).unwrap();
        };
        for size in [16, 20, 24, 32, 40] {
            for sign in TraySign::ALL {
                for on_light in [false, true] {
                    let on = if on_light { "light" } else { "dark" };
                    save(
                        format!("icon-{sign:?}-{size}-{on}.png"),
                        tray_icon(sign, size, on_light),
                    );
                }
            }
            save(format!("icon-button-{size}.png"), live_button(size));
        }
    }
}
