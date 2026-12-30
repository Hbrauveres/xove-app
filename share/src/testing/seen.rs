//! What a decoded picture shows, compared with what the window drew.
use super::window::{BITS, CORNERS};
use xove_core::sharing::fit;

/// A decoded picture: the brightness of each point, and two colours for every four.
pub struct Seen {
    pub width: usize,
    pub height: usize,
    /// How many rows the brightness has, with those a video adds below. The colours come after them.
    pub rows: usize,
    pub bytes: Vec<u8>,
}

impl Seen {
    /// Red, green and blue at a point, read as every browser reads this video (BT.709, 16 to 235).
    pub fn at(&self, x: usize, y: usize) -> [i32; 3] {
        let bright = self.bytes[y * self.width + x];
        let colours = (self.rows + y / 2) * self.width + x / 2 * 2;
        let light = 1.164 * (f64::from(bright) - 16.0);
        let (u, v) = (
            f64::from(self.bytes[colours]) - 128.0,
            f64::from(self.bytes[colours + 1]) - 128.0,
        );
        [
            light + 1.793 * v,
            light - 0.213 * u - 0.533 * v,
            light + 2.112 * u,
        ]
        .map(|one| one.clamp(0.0, 255.0) as i32)
    }

    fn near(&self, x: usize, y: usize, colour: [u8; 3], what: &str) {
        let seen = self.at(x, y);
        let far = seen
            .iter()
            .zip(colour)
            .map(|(one, other)| one.abs_diff(other.into()))
            .max();
        assert!(far <= Some(12), "{what}: {seen:?} at {x},{y}, and not {colour:?}");
    }

    /// The four corners in place, in their colours and shape, and black where the window has no picture.
    pub fn shows(&self, window: (u32, u32)) {
        let (x, y, w, h) = fit(window, (self.width as u32, self.height as u32));
        let [x, y, w, h] = [x, y, w, h].map(|one| one as usize);
        for (i, colour) in CORNERS.into_iter().enumerate() {
            let (left, top) = (i % 2 == 0, i / 2 == 0);
            // The middle of each corner, and almost its outer edge.
            for part in [2, 16] {
                let across = if left { w / 2 / part } else { w - w / 2 / part };
                let down = if top { h / 4 / part } else { h - h / 4 / part };
                self.near(x + across, y + down, colour, &format!("corner {i}"));
            }
        }
        if x > 8 {
            self.near(x - 8, self.height / 2, [0; 3], "the left of it");
            self.near(x + w + 7, self.height / 2, [0; 3], "the right of it");
        }
        if y > 8 {
            self.near(self.width / 2, y - 8, [0; 3], "above it");
            self.near(self.width / 2, y + h + 7, [0; 3], "below it");
        }
    }

    /// The number of the window's picture.
    pub fn number(&self, window: (u32, u32)) -> u32 {
        let (x, _, w, _) = fit(window, (self.width as u32, self.height as u32));
        // The window's squares are whole points wide, so together they may end a little before its edge.
        let side = f64::from(window.0 / BITS) * f64::from(w) / f64::from(window.0);
        (0..BITS)
            .filter(|bit| {
                let across = f64::from(x) + (f64::from(*bit) + 0.5) * side;
                self.at(across as usize, self.height / 2)[1] > 128
            })
            .map(|bit| 1 << bit)
            .sum()
    }
}
