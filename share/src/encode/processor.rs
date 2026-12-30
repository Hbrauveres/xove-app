//! Windows' own encoder, on the processor: for a PC whose card can't. It's asked for less (`Way::carries`).
use super::{Encoder, Frame, windows::Machine};
use crate::card::{Card, For};
use anyhow::{Context, Result};
use std::sync::Arc;
use windows::Win32::{
    Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::Common::DXGI_FORMAT_NV12},
    Media::MediaFoundation::*,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
};
use xove_core::sharing::Copy;

pub struct Processor {
    machine: Machine,
    card: Arc<Card>,
    through: ID3D11Texture2D,
    size: (usize, usize),
    /// How much memory a frame may need.
    room: u32,
    /// Where the next frame goes. It's asked for far more often than there is one.
    into: Option<IMFSample>,
}

impl Processor {
    pub fn open(card: &Arc<Card>, copy: Copy) -> Result<Self> {
        super::windows::start()?;
        let size = (copy.width, copy.height);
        // SAFETY: Windows' own encoder, by its number.
        let encoder: IMFTransform =
            unsafe { CoCreateInstance(&CMSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)? };
        let machine = Machine::prepare(encoder, copy, copy.limit)?;
        // SAFETY: only a question.
        let room = unsafe { machine.encoder.GetOutputStreamInfo(0)? }.cbSize;
        Ok(Self {
            machine,
            card: card.clone(),
            through: card.texture(size, DXGI_FORMAT_NV12, For::Reading)?,
            size: (copy.width as usize, copy.height as usize),
            // A whole picture that doesn't fit would be lost.
            room: room.max(copy.width * copy.height * 3 / 2),
            into: None,
        })
    }
}

impl Encoder for Processor {
    /// It finishes each picture before it takes the next.
    fn ready(&mut self) -> Result<bool> {
        Ok(true)
    }

    fn send(&mut self, picture: &ID3D11Texture2D, time_us: i64, whole: bool) -> Result<bool> {
        let (width, height) = self.size;
        // The brightness of every point, then the colours of every four.
        let rows = height * 3 / 2;
        // SAFETY: the memory is ours from Lock to Unlock, exactly as large as asked for.
        let buffer = unsafe {
            let buffer = MFCreateMemoryBuffer((width * rows) as u32)?;
            let mut into = std::ptr::null_mut();
            buffer.Lock(&mut into, None, None)?;
            let into = std::slice::from_raw_parts_mut(into, width * rows);
            let copied = self.card.read(picture, &self.through, rows, |bytes, pitch| {
                for (into, from) in into.chunks_exact_mut(width).zip(bytes.chunks_exact(pitch)) {
                    into.copy_from_slice(&from[..width]);
                }
            });
            buffer.Unlock()?;
            copied?;
            buffer.SetCurrentLength((width * rows) as u32)?;
            buffer
        };
        self.machine.send(&buffer, time_us, whole)?;
        Ok(true)
    }

    fn take(&mut self) -> Result<Option<Frame>> {
        let into = match self.into.take() {
            Some(into) => into,
            // SAFETY: plain calls, whose answers are checked.
            None => unsafe {
                let sample = MFCreateSample().context("Windows gave no memory")?;
                sample.AddBuffer(&MFCreateMemoryBuffer(self.room)?)?;
                sample
            },
        };
        let frame = self.machine.take(Some(into.clone()))?;
        if frame.is_none() {
            self.into = Some(into);
        }
        Ok(frame)
    }

    fn limit(&mut self, bits: u32) {
        self.machine.limit(bits);
    }
}
