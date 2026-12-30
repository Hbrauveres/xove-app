//! AMD's own interface; the calls are in `amf.cpp`.
use super::{Encoder, Frame};
use crate::card::Card;
use anyhow::{Result, bail};
use std::ffi::c_void;
use windows::{Win32::Graphics::Direct3D11::ID3D11Texture2D, core::Interface};
use xove_core::sharing::Copy;

/// There's no AMD card, or its driver is older than this interface.
const NO_AMD: i32 = -1;
/// It's working on what it has.
const WAITS: i32 = -2;

// SAFETY: these are the functions of `amf.cpp`, with the same arguments.
unsafe extern "C" {
    fn xove_amf_open(
        device: *mut c_void,
        width: i32,
        height: i32,
        fps: i32,
        bits: i64,
        out: *mut *mut c_void,
    ) -> i32;
    fn xove_amf_send(encoder: *mut c_void, picture: *mut c_void, time_us: i64, whole: i32) -> i32;
    fn xove_amf_take(
        encoder: *mut c_void,
        data: *mut *const u8,
        size: *mut usize,
        time_us: *mut i64,
        whole: *mut i32,
    ) -> i32;
    fn xove_amf_limit(encoder: *mut c_void, bits: i64);
    fn xove_amf_close(encoder: *mut c_void);
}

/// How many pictures it may have at once. It keeps each one's texture meanwhile, and there are `AT_ONCE` of them; with this
/// many waiting it's late already.
const HAS: u32 = 4;

pub struct Amd {
    encoder: *mut c_void,
    has: u32,
}

impl Amd {
    pub fn open(card: &Card, copy: Copy) -> Result<Self> {
        let mut encoder = std::ptr::null_mut();
        let (width, height, fps) = (copy.width as i32, copy.height as i32, copy.fps as i32);
        // SAFETY: the device is whole, and AMD's side keeps its own hold on it.
        let answer = unsafe {
            xove_amf_open(
                card.device.as_raw(),
                width,
                height,
                fps,
                copy.limit.into(),
                &mut encoder,
            )
        };
        match answer {
            0 => Ok(Self { encoder, has: 0 }),
            NO_AMD => bail!("there is no AMD card, or its driver is too old"),
            wrong => bail!("AMD's encoder didn't open ({wrong})"),
        }
    }
}

impl Encoder for Amd {
    fn ready(&mut self) -> Result<bool> {
        Ok(self.has < HAS)
    }

    fn send(&mut self, picture: &ID3D11Texture2D, time_us: i64, whole: bool) -> Result<bool> {
        // SAFETY: the encoder is open until it's dropped, and AMD's side holds the picture while it needs it.
        match unsafe { xove_amf_send(self.encoder, picture.as_raw(), time_us, whole.into()) } {
            0 => {
                self.has += 1;
                Ok(true)
            }
            WAITS => Ok(false),
            wrong => bail!("AMD's encoder refused a picture ({wrong})"),
        }
    }

    fn take(&mut self) -> Result<Option<Frame>> {
        let (mut data, mut size, mut time_us, mut whole) = (std::ptr::null(), 0, 0, 0);
        // SAFETY: the encoder is open until it's dropped; the rest is ours to fill.
        match unsafe { xove_amf_take(self.encoder, &mut data, &mut size, &mut time_us, &mut whole) } {
            0 if data.is_null() => bail!("AMD's encoder gave an empty frame"),
            0 => {
                self.has = self.has.saturating_sub(1);
                Ok(Some(Frame {
                    // SAFETY: AMD's side keeps it until the next call.
                    bytes: unsafe { std::slice::from_raw_parts(data, size) }.to_vec(),
                    time_us,
                    whole: whole != 0,
                }))
            }
            WAITS => Ok(None),
            wrong => bail!("AMD's encoder failed ({wrong})"),
        }
    }

    fn limit(&mut self, bits: u32) {
        // SAFETY: the encoder is open until it's dropped.
        unsafe { xove_amf_limit(self.encoder, bits.into()) };
    }
}

impl Drop for Amd {
    fn drop(&mut self) {
        // SAFETY: it was open, and nobody has it any more.
        unsafe { xove_amf_close(self.encoder) };
    }
}
