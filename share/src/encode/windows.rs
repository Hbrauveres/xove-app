//! The card's encoder through Windows' Media Foundation, which has the same interface for every card.
use super::{Encoder, Frame};
use crate::card::Card;
use anyhow::{Context, Result, bail};
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::LUID,
        Graphics::Direct3D11::ID3D11Texture2D,
        Media::MediaFoundation::*,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree},
            Variant::VARIANT,
        },
    },
    core::{GUID, Interface},
};
use xove_core::sharing::Copy;

/// It goes about a fifth over what it's told.
fn told(bits: u32) -> u32 {
    bits / 5 * 4
}

pub struct Windows {
    machine: Machine,
    events: IMFMediaEventGenerator,
    /// How many pictures it asked for, and how many frames it has.
    wants: u32,
    has: u32,
    _manager: IMFDXGIDeviceManager,
}

impl Windows {
    pub fn open(card: &Card, copy: Copy) -> Result<Self> {
        start()?;
        // SAFETY: plain calls, whose answers are checked; what's passed lives through each.
        unsafe {
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager: IMFDXGIDeviceManager = manager.context("Windows gave no manager")?;
            manager.ResetDevice(&card.device, token)?;

            let encoder = of_card(card.luid)?;
            let about = encoder.GetAttributes()?;
            about.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let _ = about.SetUINT32(&MF_LOW_LATENCY, 1);
            encoder
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)
                .context("the encoder refused the card")?;
            let machine = Machine::prepare(encoder, copy, told(copy.limit))?;
            Ok(Self {
                events: machine.encoder.cast()?,
                machine,
                wants: 0,
                has: 0,
                _manager: manager,
            })
        }
    }

    fn listen(&mut self) -> Result<()> {
        loop {
            // SAFETY: only questions.
            let event = match unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(e) => return Err(e).context("the encoder stopped answering"),
            };
            // SAFETY: only questions.
            let kind = MF_EVENT_TYPE(unsafe { event.GetType()? } as i32);
            if kind == METransformNeedInput {
                self.wants += 1;
            } else if kind == METransformHaveOutput {
                self.has += 1;
            } else if kind == MEError {
                // SAFETY: only a question.
                bail!("the encoder failed ({:?})", unsafe { event.GetStatus()? });
            }
        }
    }
}

impl Encoder for Windows {
    fn ready(&mut self) -> Result<bool> {
        self.listen()?;
        Ok(self.wants > 0)
    }

    fn send(&mut self, picture: &ID3D11Texture2D, time_us: i64, whole: bool) -> Result<bool> {
        if self.wants == 0 {
            return Ok(false);
        }
        // SAFETY: the picture is of the card it was given; Windows holds it while it needs it.
        let buffer = unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, picture, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            buffer
        };
        self.machine.send(&buffer, time_us, whole)?;
        self.wants -= 1;
        Ok(true)
    }

    fn take(&mut self) -> Result<Option<Frame>> {
        self.listen()?;
        if self.has == 0 {
            return Ok(None);
        }
        self.has -= 1;
        self.machine.take(None)
    }

    fn limit(&mut self, bits: u32) {
        self.machine.limit(told(bits));
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        // An encoder that works on its own time holds on to what it has until it's told.
        if let Ok(encoder) = self.machine.encoder.cast::<IMFShutdown>() {
            // SAFETY: nobody uses it after this.
            let _ = unsafe { encoder.Shutdown() };
        }
    }
}

/// Windows' Media Foundation, on this thread. Counted by Windows, so it may be asked for again.
pub(crate) fn start() -> Result<()> {
    // SAFETY: a thread that has it already says so, and that's as good.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        Ok(MFStartup(MF_VERSION, MFSTARTUP_LITE)?)
    }
}

/// An encoder of Media Foundation, on the card or not, with everything it's told.
pub(super) struct Machine {
    pub encoder: IMFTransform,
    codec: ICodecAPI,
    fps: u32,
    header: Vec<u8>,
}

fn pack(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

impl Machine {
    pub fn prepare(encoder: IMFTransform, copy: Copy, bits: u32) -> Result<Self> {
        let machine = Self {
            codec: encoder.cast()?,
            encoder,
            fps: copy.fps,
            header: Vec::new(),
        };
        let constant = eAVEncCommonRateControlMode_CBR.0 as u32;
        machine.set("a steady rate", &CODECAPI_AVEncCommonRateControlMode, constant);
        machine.set("bits a second", &CODECAPI_AVEncCommonMeanBitRate, bits);
        machine.set("no waiting", &CODECAPI_AVLowLatencyMode, true);
        machine.set(
            "no pictures out of order",
            &CODECAPI_AVEncMPVDefaultBPictureCount,
            0u32,
        );
        machine.set(
            "whole pictures a minute apart",
            &CODECAPI_AVEncMPVGOPSize,
            copy.fps * 60,
        );
        let kind = |format: &GUID| -> Result<IMFMediaType> {
            // SAFETY: plain calls on what was just made.
            unsafe {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, format)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(copy.width, copy.height))?;
                kind.SetUINT64(&MF_MT_FRAME_RATE, pack(copy.fps, 1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                Ok(kind)
            }
        };
        let out = kind(&MFVideoFormat_H264)?;
        // SAFETY: plain calls, whose answers are checked.
        unsafe {
            out.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let encoder = &machine.encoder;
            encoder
                .SetOutputType(0, &out, 0)
                .context("the encoder refused this video")?;
            encoder
                .SetInputType(0, &kind(&MFVideoFormat_NV12)?, 0)
                .context("the encoder refused these pictures")?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(machine)
    }

    /// Some cards ignore one or another of these: the video still comes, only less well made.
    fn set(&self, _what: &str, key: &GUID, value: impl Into<VARIANT>) {
        // SAFETY: the value lives through the call.
        let _ = unsafe { self.codec.SetValue(key, &value.into()) };
    }

    pub fn limit(&self, bits: u32) {
        self.set("bits a second", &CODECAPI_AVEncCommonMeanBitRate, bits);
    }

    pub fn send(&self, buffer: &IMFMediaBuffer, time_us: i64, whole: bool) -> Result<()> {
        if whole {
            self.set("a whole picture now", &CODECAPI_AVEncVideoForceKeyFrame, 1u32);
        }
        // SAFETY: plain calls, whose answers are checked.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(buffer)?;
            sample.SetSampleTime(time_us * 10)?;
            sample.SetSampleDuration(10_000_000 / i64::from(self.fps))?;
            Ok(self.encoder.ProcessInput(0, &sample, 0)?)
        }
    }

    /// `into` is where the frame goes, for an encoder that doesn't bring its own memory.
    pub fn take(&mut self, into: Option<IMFSample>) -> Result<Option<Frame>> {
        let mut out = [MFT_OUTPUT_DATA_BUFFER {
            pSample: ManuallyDrop::new(into),
            ..Default::default()
        }];
        let mut status = 0;
        // SAFETY: what Windows leaves in `out` is ours, and each is let go once, here.
        let (done, sample) = unsafe {
            let done = self.encoder.ProcessOutput(0, &mut out, &mut status);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            (done, ManuallyDrop::take(&mut out[0].pSample))
        };
        match done {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                // SAFETY: plain calls, whose answers are checked.
                unsafe {
                    let offered = self.encoder.GetOutputAvailableType(0, 0)?;
                    self.encoder.SetOutputType(0, &offered, 0)?;
                }
                return Ok(None);
            }
            Err(e) => return Err(e).context("the encoder gave no frame"),
        }
        let sample = sample.context("the encoder gave an empty frame")?;
        // SAFETY: the bytes are there from Lock to Unlock, `length` of them.
        let (mut bytes, time_us, whole) = unsafe {
            let whole = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
            buffer.Unlock()?;
            (bytes, sample.GetSampleTime()? / 10, whole)
        };
        if whole && !has_header(&bytes) {
            if self.header.is_empty() {
                self.header = self.header()?;
            }
            bytes.splice(0..0, self.header.iter().copied());
        }
        Ok(Some(Frame {
            bytes,
            time_us,
            whole,
        }))
    }

    fn header(&self) -> Result<Vec<u8>> {
        // SAFETY: Windows says how long it is, and writes at most that.
        unsafe {
            let kind = self.encoder.GetOutputCurrentType(0)?;
            let mut header = vec![0; kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)? as usize];
            kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None)?;
            Ok(header)
        }
    }
}

/// Whether a frame says how to read the video, as someone who just arrived needs: some encoders keep it apart.
fn has_header(frame: &[u8]) -> bool {
    let mut starts = frame.windows(4).take(256);
    starts.any(|at| at[..3] == [0, 0, 1] && at[3] & 0x1f == 7)
}

/// The encoder of this very card: a PC may have two.
fn of_card(card: LUID) -> Result<IMFTransform> {
    // SAFETY: plain calls, whose answers are checked. The list is Windows' memory, let go once, after its entries are taken.
    unsafe {
        let mut about = None;
        MFCreateAttributes(&mut about, 1)?;
        let about = about.context("Windows gave no list")?;
        let card = pack(card.HighPart as u32, card.LowPart).to_ne_bytes();
        about.SetBlob(&MFT_ENUM_ADAPTER_LUID, &card)?;
        let video = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&video),
            &about,
            &mut list,
            &mut count,
        )?;
        if list.is_null() {
            bail!("this card has no encoder that Windows knows");
        }
        let all: Vec<IMFActivate> = std::slice::from_raw_parts_mut(list, count as usize)
            .iter_mut()
            .filter_map(Option::take)
            .collect();
        CoTaskMemFree(Some(list.cast()));
        let first = all
            .first()
            .context("this card has no encoder that Windows knows")?;
        Ok(first.ActivateObject()?)
    }
}

#[cfg(test)]
mod tests {
    use super::has_header;

    #[test]
    fn a_header_is_found_in_either_kind_of_start() {
        assert!(has_header(&[0, 0, 0, 1, 0x67, 1, 2]));
        assert!(has_header(&[0, 0, 0, 1, 0x09, 0x10, 0, 0, 1, 0x27, 1]));
        assert!(!has_header(&[0, 0, 0, 1, 0x65, 7, 7, 7]));
        assert!(!has_header(&[]));
    }
}
