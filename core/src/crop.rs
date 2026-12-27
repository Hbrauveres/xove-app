//! Which part of a photo is kept. The person moves and zooms it behind a frame, and the API cuts what the frame holds.
//! The numbers are the web app's, so a picture placed in one opens the same in the other.
use serde::{Deserialize, Serialize};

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

/// What a photo is cut to: a square for a picture, and one three times as wide as tall for a banner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Square,
    Banner,
}

impl Shape {
    /// The frame's points, across: a photo's place is measured in these, however big it's drawn.
    pub fn width(self) -> f64 {
        match self {
            Self::Square => 512.0,
            Self::Banner => 1500.0,
        }
    }

    fn ratio(self) -> u32 {
        match self {
            Self::Square => 1,
            Self::Banner => 3,
        }
    }

    fn size(self) -> [f64; 2] {
        [self.width(), self.width() / f64::from(self.ratio())]
    }
}

/// A photo behind its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framed {
    pub photo: Photo,
    pub shape: Shape,
}

impl Framed {
    fn sides(self) -> [f64; 2] {
        [self.photo.width.into(), self.photo.height.into()]
    }

    /// How tall the largest part it can hold is.
    fn tallest(self) -> f64 {
        let [width, height] = self.sides();
        height.min(width / f64::from(self.shape.ratio()))
    }

    /// How many of the frame's points one of the photo's is.
    pub fn scale(self, zoom: f64) -> f64 {
        self.shape.size()[1] / self.tallest() * zoom
    }

    /// The most it can be zoomed: beyond it, the part would be smaller than the API keeps.
    pub fn most(self) -> f64 {
        (self.tallest() / LEAST).clamp(1.0, ZOOM_MOST)
    }

    /// The closest place to this one where the photo covers the whole frame.
    pub fn within(self, view: View) -> View {
        let zoom = view.zoom.clamp(1.0, self.most());
        let scale = self.scale(zoom);
        let [x, y] = [(0, view.x), (1, view.y)].map(|(side, at)| {
            let room = ((self.sides()[side] * scale - self.shape.size()[side]) / 2.0).max(0.0);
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

    /// How big the photo is drawn, in parts of the frame's width.
    pub fn drawn(self, zoom: f64) -> [f64; 2] {
        self.sides()
            .map(|side| side * self.scale(zoom) / self.shape.width())
    }

    /// What the frame holds, in whole points and inside the photo.
    pub fn crop(self, view: View) -> Crop {
        let scale = self.scale(view.zoom);
        let [width, height] = self.sides();
        // One that's too narrow is cut as big as it can be, and the API says it's too small.
        let tallest = self.tallest().floor().max(1.0);
        let tall = (self.shape.size()[1] / scale)
            .round()
            .clamp(LEAST.min(tallest), tallest);
        let wide = tall * f64::from(self.shape.ratio());
        let from = |all: f64, frame: f64, part: f64, moved: f64| {
            let at = (all - frame / scale) / 2.0 - moved / scale;
            at.round().clamp(0.0, (all - part).max(0.0)) as u32
        };
        let frame = self.shape.size();
        Crop {
            x: from(width, frame[0], wide, view.x),
            y: from(height, frame[1], tall, view.y),
            w: wide as u32,
            h: tall as u32,
        }
    }

    /// Where a kept part puts the photo again.
    pub fn view(self, crop: Crop) -> View {
        let scale = self.shape.size()[1] / f64::from(crop.h.max(1));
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

    const fn framed(width: u32, height: u32, shape: Shape) -> Framed {
        Framed {
            photo: Photo { width, height },
            shape,
        }
    }

    const PHOTO: Framed = framed(3000, 2000, Shape::Square);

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
        let wide = framed(2000, 1000, Shape::Square);
        // Moved to the right, it shows more of its left.
        assert_eq!(wide.crop(at(1.0, 128.0, 0.0)).x, 250);
        assert_eq!(wide.drawn(1.5), [3.0, 1.5]);
    }

    #[test]
    fn it_never_shows_past_the_photo() {
        let wide = framed(2000, 1000, Shape::Square);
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
        let old = framed(512, 512, Shape::Square);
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
        let small = framed(200, 160, Shape::Square);
        assert_eq!(small.most(), 2.5);
        assert_eq!(small.crop(small.within(at(4.0, 0.0, 0.0))).h, 64);
        assert_eq!(PHOTO.within(at(9.0, 0.0, 0.0)).zoom, 4.0);
        // Smaller than the API keeps: whole, and it says no.
        let tiny = framed(20, 9, Shape::Square);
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

    #[test]
    fn a_banner_is_three_times_as_wide_as_tall_and_opens_where_it_was_left() {
        let banner = framed(3000, 2000, Shape::Banner);
        for zoom in [1.0, 1.37, 2.9, 4.0] {
            let crop = banner.crop(at(zoom, 13.7, -4.2));
            assert_eq!(crop.w, crop.h * 3);
        }
        let crop = Crop {
            x: 900,
            y: 300,
            w: 1200,
            h: 400,
        };
        assert_eq!(banner.crop(banner.view(crop)), crop);
        let corner = banner.crop(banner.within(at(1.0, -9999.0, -9999.0)));
        assert_eq!((corner.x + corner.w, corner.y + corner.h), (3000, 2000));
        assert_eq!(framed(300, 900, Shape::Banner).most(), 100.0 / 64.0);
        let narrow = framed(100, 1000, Shape::Banner).crop(View::START);
        assert_eq!((narrow.x, narrow.w, narrow.h), (0, 99, 33));
    }
}
