//! Which part of a photo is kept. The person moves and zooms it behind a frame, and the API cuts what the frame holds.
//! The numbers are the web app's, so a picture placed in one opens the same in the other.
use serde::{Deserialize, Serialize};

/// What the frame of a picture is cut to. A photo's place is measured in these points, however big it's drawn.
pub const FRAME: f64 = 512.0;
/// The frame is always covered, and shows no less than a quarter of what it can.
const ZOOM_MOST: f64 = 4.0;
/// The smallest square the API keeps.
const LEAST: f64 = 64.0;
/// How much one pixel of the wheel zooms, so a trackpad is as smooth as a finger.
const WHEEL: f64 = 0.0015;

/// The part that's kept, in the photo's own points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A photo's size in points, standing upright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Photo {
    pub width: u32,
    pub height: u32,
}

/// How the photo is behind the frame: at 1 it just covers it, and `x` and `y` are how far its middle moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}

impl View {
    /// All that fits, in the middle.
    pub const START: Self = Self {
        zoom: 1.0,
        x: 0.0,
        y: 0.0,
    };
}

impl Photo {
    fn sides(self) -> [f64; 2] {
        [self.width.into(), self.height.into()]
    }

    fn short(self) -> f64 {
        self.width.min(self.height).into()
    }

    /// How many of the frame's points one of the photo's is.
    pub fn scale(self, zoom: f64) -> f64 {
        FRAME / self.short() * zoom
    }

    /// The most it can be zoomed: beyond it, the square would be smaller than the API keeps.
    pub fn most(self) -> f64 {
        (self.short() / LEAST).clamp(1.0, ZOOM_MOST)
    }

    /// The closest place to this one where the photo covers the whole frame.
    pub fn within(self, view: View) -> View {
        let zoom = view.zoom.clamp(1.0, self.most());
        let scale = self.scale(zoom);
        let [x, y] = [(0, view.x), (1, view.y)].map(|(side, at)| {
            let room = ((self.sides()[side] * scale - FRAME) / 2.0).max(0.0);
            at.clamp(-room, room)
        });
        View { zoom, x, y }
    }

    /// Zoomed with the point under the frame's `at` staying where it is, measured from the frame's middle.
    pub fn zoomed(self, view: View, zoom: f64, at: [f64; 2]) -> View {
        let zoom = zoom.clamp(1.0, self.most());
        let grows = zoom / view.zoom;
        self.within(View {
            zoom,
            x: at[0] - (at[0] - view.x) * grows,
            y: at[1] - (at[1] - view.y) * grows,
        })
    }

    /// How big the photo is drawn, in parts of the frame.
    pub fn drawn(self, zoom: f64) -> [f64; 2] {
        self.sides().map(|side| side * self.scale(zoom) / FRAME)
    }

    /// What the frame holds, in whole points and inside the photo.
    pub fn crop(self, view: View) -> Crop {
        let scale = self.scale(view.zoom);
        let side = (FRAME / scale)
            .round()
            .clamp(LEAST.min(self.short()), self.short());
        let from = |all: f64, moved: f64| {
            let at = (all - FRAME / scale) / 2.0 - moved / scale;
            at.round().clamp(0.0, all - side) as u32
        };
        let [width, height] = self.sides();
        Crop {
            x: from(width, view.x),
            y: from(height, view.y),
            w: side as u32,
            h: side as u32,
        }
    }

    /// Where a kept part puts the photo again.
    pub fn view(self, crop: Crop) -> View {
        let scale = FRAME / f64::from(crop.h.max(1));
        let moved = |all: f64, part: u32, at: u32| ((all - f64::from(part)) / 2.0 - f64::from(at)) * scale;
        let [width, height] = self.sides();
        self.within(View {
            zoom: scale / self.scale(1.0),
            x: moved(width, crop.w, crop.x),
            y: moved(height, crop.h, crop.y),
        })
    }
}

/// The zoom after the wheel turned this far: up comes closer.
pub fn wheel(zoom: f64, pixels: f64) -> f64 {
    zoom * (pixels * WHEEL).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHOTO: Photo = Photo {
        width: 3000,
        height: 2000,
    };

    fn at(zoom: f64, x: f64, y: f64) -> View {
        View { zoom, x, y }
    }

    // The web app's own cases (`crop-numbers.util.test.ts` and `crop-rect.util.test.ts`).

    #[test]
    fn the_square_is_what_the_frame_holds_in_whole_points() {
        let square = |x, y, side| Crop {
            x,
            y,
            w: side,
            h: side,
        };
        assert_eq!(PHOTO.crop(View::START), square(500, 0, 2000));
        assert_eq!(PHOTO.crop(at(3.0, 0.0, 0.0)), square(1167, 667, 667));
        let wide = Photo {
            width: 2000,
            height: 1000,
        };
        // Moved to the right, it shows more of its left.
        assert_eq!(wide.crop(at(1.0, 128.0, 0.0)).x, 250);
        assert_eq!(wide.drawn(1.5), [3.0, 1.5]);
    }

    #[test]
    fn it_never_shows_past_the_photo() {
        let wide = Photo {
            width: 2000,
            height: 1000,
        };
        assert_eq!(wide.within(at(1.0, 9999.0, 50.0)), at(1.0, 256.0, 0.0));
        assert_eq!(wide.within(at(1.0, -9999.0, 0.0)).x, -256.0);
        let corner = PHOTO.crop(at(1.5, -99999.0, -99999.0));
        assert_eq!((corner.x + corner.w, corner.y + corner.h), (3000, 2000));
    }

    #[test]
    fn a_kept_square_opens_where_it_was_left() {
        for crop in [
            Crop {
                x: 900,
                y: 300,
                w: 1200,
                h: 1200,
            },
            Crop {
                x: 0,
                y: 0,
                w: 2000,
                h: 2000,
            },
        ] {
            assert_eq!(PHOTO.crop(PHOTO.view(crop)), crop);
        }
        let old = Photo {
            width: 512,
            height: 512,
        };
        let whole = Crop {
            x: 0,
            y: 0,
            w: 512,
            h: 512,
        };
        assert_eq!(old.view(whole), View::START);
    }

    #[test]
    fn the_zoom_stops_at_the_smallest_square_the_api_keeps() {
        let small = Photo {
            width: 200,
            height: 160,
        };
        assert_eq!(small.most(), 2.5);
        assert_eq!(small.crop(small.within(at(4.0, 0.0, 0.0))).h, 64);
        assert_eq!(PHOTO.within(at(9.0, 0.0, 0.0)).zoom, 4.0);
        // Smaller than the API keeps: whole, and it says no.
        let tiny = Photo { width: 20, height: 9 };
        assert_eq!((tiny.most(), tiny.crop(View::START).w), (1.0, 9));
    }

    #[test]
    fn zooming_keeps_what_is_under_the_mouse() {
        let under = |view: View, at: f64| (at - view.x) / PHOTO.scale(view.zoom);
        let before = at(1.5, 30.0, -20.0);
        let after = PHOTO.zoomed(before, 2.0, [100.0, 0.0]);
        assert!((under(before, 100.0) - under(after, 100.0)).abs() < 1e-9);
        // The wheel there and back ends where it began.
        assert!((wheel(wheel(1.5, 120.0), -120.0) - 1.5).abs() < 1e-9);
        assert!(wheel(2.0, 100.0) > 2.0);
    }
}
