//! A banner made of colours: the ones a person chose, or the ones drawn from their code.
mod colour;
mod drawn;
mod palette;

pub use colour::{Hsv, colour, written};
pub use drawn::drawn;
pub use palette::{Kept, MOST, Palette, Random, from_code};

/// How wide a banner is for its height. Distances have its height as 1.
const ASPECT: f64 = 3.0;

/// One colour and where it is, all out of 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub colour: [u8; 3],
    pub x: f64,
    pub y: f64,
    pub strength: f64,
}
