//! Windows' own decoder, on the processor: what a friend's browser does with our frames.
use crate::{encode::Frame, testing::seen::Seen};
use std::mem::ManuallyDrop;
use windows::Win32::{
    Media::MediaFoundation::*,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
};

pub struct Decoder {
    decoder: IMFTransform,
    size: (usize, usize),
}

impl Decoder {
    pub fn open() -> Self {
        // SAFETY: plain calls; a wrong answer fails the test.
        unsafe {
            let decoder: IMFTransform =
                CoCreateInstance(&CMSH264DecoderMFT, None, CLSCTX_INPROC_SERVER).unwrap();
            decoder
                .GetAttributes()
                .unwrap()
                .SetUINT32(&MF_LOW_LATENCY, 1)
                .unwrap();
            let kind = MFCreateMediaType().unwrap();
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).unwrap();
            decoder.SetInputType(0, &kind, 0).unwrap();
            let mut decoder = Self {
                decoder,
                size: (0, 0),
            };
            decoder.agree();
            decoder
        }
    }

    fn agree(&mut self) {
        // SAFETY: plain calls; a wrong answer fails the test.
        unsafe {
            let kind = (0..)
                .map(|i| self.decoder.GetOutputAvailableType(0, i).unwrap())
                .find(|kind| kind.GetGUID(&MF_MT_SUBTYPE).unwrap() == MFVideoFormat_NV12)
                .unwrap();
            let size = kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            self.size = ((size >> 32) as usize, size as u32 as usize);
            self.decoder.SetOutputType(0, &kind, 0).unwrap();
        }
    }

    /// Gives it a frame, and takes the pictures that come out; `height` is without the rows a video adds below.
    pub fn decode(&mut self, frame: &Frame, height: usize) -> Vec<Seen> {
        // SAFETY: the memory is ours from Lock to Unlock, as long as the frame.
        unsafe {
            let buffer = MFCreateMemoryBuffer(frame.bytes.len() as u32).unwrap();
            let mut into = std::ptr::null_mut();
            buffer.Lock(&mut into, None, None).unwrap();
            into.copy_from_nonoverlapping(frame.bytes.as_ptr(), frame.bytes.len());
            buffer.Unlock().unwrap();
            buffer.SetCurrentLength(frame.bytes.len() as u32).unwrap();
            let sample = MFCreateSample().unwrap();
            sample.AddBuffer(&buffer).unwrap();
            sample.SetSampleTime(frame.time_us * 10).unwrap();
            self.decoder.ProcessInput(0, &sample, 0).unwrap();
        }
        std::iter::from_fn(|| self.take(height)).collect()
    }

    fn take(&mut self, height: usize) -> Option<Seen> {
        loop {
            // SAFETY: each thing in `out` is let go once; the bytes are read between Lock and Unlock.
            unsafe {
                let room = self.decoder.GetOutputStreamInfo(0).unwrap().cbSize.max(1);
                let sample = MFCreateSample().unwrap();
                sample.AddBuffer(&MFCreateMemoryBuffer(room).unwrap()).unwrap();
                let mut out = [MFT_OUTPUT_DATA_BUFFER {
                    pSample: ManuallyDrop::new(Some(sample)),
                    ..Default::default()
                }];
                let done = self.decoder.ProcessOutput(0, &mut out, &mut 0);
                drop(ManuallyDrop::take(&mut out[0].pEvents));
                let sample = ManuallyDrop::take(&mut out[0].pSample).unwrap();
                match done {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return None,
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.agree();
                        continue;
                    }
                    done => done.unwrap(),
                }
                let buffer = sample.ConvertToContiguousBuffer().unwrap();
                let (mut data, mut length) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut length)).unwrap();
                let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
                buffer.Unlock().unwrap();
                let (width, rows) = self.size;
                let (y, colours) = bytes.split_at(width * rows);
                let colours = &colours[..width * height / 2];
                return Some(Seen {
                    width,
                    height,
                    rows: (width, width / 2),
                    y: y[..width * height].to_vec(),
                    u: colours.iter().copied().step_by(2).collect(),
                    v: colours.iter().copied().skip(1).step_by(2).collect(),
                });
            }
        }
    }
}
