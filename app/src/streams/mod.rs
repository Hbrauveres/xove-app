//! The videos and sounds of a room: which are asked for (`orders`), from the video server to here (`follow`), decoded
//! (`feed` and `decoder`), heard where Windows plays (`ears`), and brought to the window (`card` and `screen`).
mod arrival;
pub mod card;
pub mod decoder;
mod ears;
pub mod feed;
mod follow;
#[cfg(test)]
mod late;
mod orders;
mod screen;

pub use ears::Ears;
pub use feed::Feeds;
pub use follow::Tracks;
pub use orders::{Seen, Wanted};
pub use screen::{At, New, Screen, Shown, Spot, Swap};
