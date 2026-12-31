//! For the tests, here and in the app: a small window of their own, the only thing they ever capture, cameras that are made
//! up, and a friend who watches. Not in the program people get.
pub mod camera;
pub mod decode;
pub mod friend;
pub mod seen;
pub mod window;

use crate::{Looking, Shown, Source};
use xove_core::{
    press::{Gate, Press, Stay},
    sound::Sound,
};

/// As if the person had pressed Share on it, without its sound, or turned this camera on.
pub fn pressed(source: Source) -> Press<Shown> {
    let sound = Sound { on: false };
    Gate::of_a_test().press(Shown { source, sound }, &Stay::default())
}

/// As if they had opened the picker.
pub fn looking() -> Press<Looking> {
    Gate::of_a_test().press(Looking, &Stay::default())
}
