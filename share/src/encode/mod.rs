//! H.264, as each way of making it: AMD's interface, Windows' for any card, and the processor.
mod amd;
mod processor;
pub(crate) mod windows;

use crate::card::Card;
use ::windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use anyhow::Result;
use std::sync::Arc;
use xove_core::sharing::{Copy, Way};

/// One picture of the video, ready to be sent.
pub struct Frame {
    pub bytes: Vec<u8>,
    /// When its picture was given, as said then.
    pub time_us: i64,
    /// Whether it can be seen without the ones before it.
    pub whole: bool,
}

/// Each is used by one thread, the one that opened it.
pub trait Encoder {
    /// Whether it can take a picture now. It may still refuse it.
    fn ready(&mut self) -> Result<bool>;
    /// False when it has enough for now: the picture wasn't taken.
    fn send(&mut self, picture: &ID3D11Texture2D, time_us: i64, whole: bool) -> Result<bool>;
    /// The next one that's done, if any.
    fn take(&mut self) -> Result<Option<Frame>>;
    /// Bits a second from now on.
    fn limit(&mut self, bits: u32);
}

/// The pictures it's given are of this card, in the video's format and exactly the copy's size.
pub fn open(way: Way, card: &Arc<Card>, copy: Copy) -> Result<Box<dyn Encoder>> {
    Ok(match way {
        Way::Amd => Box::new(amd::Amd::open(card, copy)?),
        Way::Windows => Box::new(windows::Windows::open(card, copy)?),
        Way::Processor => Box::new(processor::Processor::open(card, copy)?),
    })
}
