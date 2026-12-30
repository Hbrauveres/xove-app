//! Videos as they come, turned into pictures by the decoders Windows has: on the graphics card, or by the processor on a
//! computer without one.
use super::card::{Card, Piece};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Graphics::Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Texture2D},
        Media::MediaFoundation::*,
        System::{
            Com::CoTaskMemFree,
            LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{Error, GUID, Interface, Result, w},
};
use xove_share::Mirrored;

/// What a stream can be coded in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Vp9,
    Av1,
}

impl Codec {
    fn format(self) -> GUID {
        match self {
            Self::H264 => MFVideoFormat_H264,
            Self::Vp9 => MFVideoFormat_VP90,
            Self::Av1 => MFVideoFormat_AV1,
        }
    }
}

/// The biggest side taken. What comes is someone else's word, and a screen of 8K is less than this.
const LARGEST: u32 = 8192;
const KEPT: u32 = 4;

pub fn is_a_size([width, height]: [u32; 2]) -> bool {
    (2..=LARGEST).contains(&width) && (2..=LARGEST).contains(&height)
}

/// A picture on the graphics card. While `_sample` is held the decoder doesn't draw over it.
pub struct OnCard {
    pub texture: ID3D11Texture2D,
    pub slice: u32,
    _sample: IMFSample,
}

pub enum What {
    OnCard(OnCard),
    /// My own screen, in a screen's colours. It was never encoded.
    Mine(Mirrored),
    /// Its light, row by row, and then its colours, one for each four points.
    InMemory {
        bytes: Vec<u8>,
        stride: usize,
        rows: usize,
    },
}

impl What {
    /// As the card brings it to the window. None: it isn't on the card.
    pub fn piece(&self) -> Option<Piece<'_>> {
        match self {
            Self::OnCard(one) => Some(Piece {
                texture: &one.texture,
                slice: one.slice,
                of_screen: false,
                after: None,
            }),
            Self::Mine(one) => Some(Piece {
                texture: &one.texture,
                slice: 0,
                of_screen: true,
                after: Some((&one.made, one.count)),
            }),
            Self::InMemory { .. } => None,
        }
    }
}

pub struct Picture {
    pub size: [u32; 2],
    pub what: What,
}

// SAFETY: the texture's device is protected for more than one thread, and the sample is only held and let go of.
unsafe impl Send for Picture {}

pub struct Decoder {
    transform: IMFTransform,
    /// The card it decodes on, which it needs for as long as it lives.
    _manager: Option<IMFDXGIDeviceManager>,
    size: [u32; 2],
    stride: usize,
    rows: usize,
    time: i64,
}

fn wrong(what: &str) -> Error {
    Error::new(E_FAIL, what)
}

/// Whether a picture in memory has all its light and colours. There's a line of colours for each two of light, and with
/// an odd number of them the last one has a line of its own.
const fn is_whole(length: usize, stride: usize, rows: usize) -> bool {
    stride > 1 && rows > 0 && length >= stride * (rows + rows.div_ceil(2))
}

fn start() -> Result<()> {
    // Some editions of Windows come without it, and a call into what isn't there would end the program.
    // SAFETY: a system library, only from Windows' own folder.
    unsafe { LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }?;
    // SAFETY: it can be started any number of times, and stays for as long as the program.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }
}

impl Decoder {
    /// Without a card, by the processor.
    pub fn new(card: Option<&Card>, codec: Codec, size: [u32; 2]) -> Result<Self> {
        if !is_a_size(size) {
            return Err(Error::new(E_INVALIDARG, "not a size"));
        }
        start()?;
        let mut last = wrong("Windows has no decoder for it");
        for transform in decoders(codec)? {
            match Self::with(transform, card, codec, size) {
                Ok(decoder) => return Ok(decoder),
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn with(transform: IMFTransform, card: Option<&Card>, codec: Codec, size: [u32; 2]) -> Result<Self> {
        // SAFETY: calls on objects that are alive, with values of the kinds Windows documents for each.
        unsafe {
            let about = transform.GetAttributes()?;
            let manager = card
                .map(|card| {
                    if about.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                        return Err(wrong("this decoder doesn't use the graphics card"));
                    }
                    let (mut token, mut manager) = (0, None);
                    MFCreateDXGIDeviceManager(&raw mut token, &raw mut manager)?;
                    let manager: IMFDXGIDeviceManager = manager.ok_or_else(|| wrong("no manager"))?;
                    manager.ResetDevice(&card.device, token)?;
                    transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
                    Ok(manager)
                })
                .transpose()?;
            // Each picture comes out as soon as it's in. Not every decoder has it.
            let _ = about.SetUINT32(&MF_LOW_LATENCY, 1);
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &codec.format())?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(size[0]) << 32 | u64::from(size[1]))?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            transform.SetInputType(0, &input, 0)?;
            let mut decoder = Self {
                transform,
                _manager: manager,
                size,
                stride: 0,
                rows: 0,
                time: 0,
            };
            // One is on the screen, one waits for it, and one is on its way: the decoder has these besides its own.
            if let Ok(out) = decoder.transform.GetOutputStreamAttributes(0) {
                let _ = out.SetUINT32(&MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT, KEPT);
            }
            decoder.choose_output()?;
            let begin = [
                MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
                MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            ];
            for message in begin {
                decoder.transform.ProcessMessage(message, 0)?;
            }
            Ok(decoder)
        }
    }

    fn choose_output(&mut self) -> Result<()> {
        for at in 0.. {
            // SAFETY: a number past the last kind is an error, and that's where it ends.
            let kind = unsafe { self.transform.GetOutputAvailableType(0, at) }?;
            // SAFETY: only reads the kind, and gives it back to the decoder it came from.
            unsafe {
                if kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
                    let (wide, tall) = ((size >> 32) as usize, size as u32 as usize);
                    self.stride = kind
                        .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                        .map_or(wide, |stride| stride as usize);
                    self.rows = tall;
                    return self.transform.SetOutputType(0, &kind, 0);
                }
            }
        }
        Err(wrong("no picture this can show"))
    }

    /// Decodes what came, and hands each finished picture to `each`. `size` is what the sender says of it.
    pub fn decode(&mut self, bytes: &[u8], size: [u32; 2], mut each: impl FnMut(Picture)) -> Result<()> {
        if is_a_size(size) {
            self.size = size;
        } else if size.iter().any(|side| *side > LARGEST) {
            return Err(Error::new(E_INVALIDARG, "too big"));
        }
        let length = u32::try_from(bytes.len()).map_err(|_| Error::new(E_INVALIDARG, "too long"))?;
        // SAFETY: the buffer is as long as what's copied into it, and is locked while it is.
        let sample = unsafe {
            let buffer = MFCreateMemoryBuffer(length)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&raw mut to, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(length)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            // Only the order counts: each is shown when it comes.
            self.time += 1;
            sample.SetSampleTime(self.time * 10_000)?;
            sample.SetSampleDuration(10_000)?;
            sample
        };
        // SAFETY: the sample is whole.
        match unsafe { self.transform.ProcessInput(0, &sample, 0) } {
            Err(full) if full.code() == MF_E_NOTACCEPTING => {
                self.take(&mut each)?;
                // SAFETY: the same.
                unsafe { self.transform.ProcessInput(0, &sample, 0) }?;
            }
            done => done?,
        }
        self.take(&mut each)
    }

    fn take(&mut self, each: &mut impl FnMut(Picture)) -> Result<()> {
        loop {
            // SAFETY: only asks how it gives its pictures.
            let about = unsafe { self.transform.GetOutputStreamInfo(0) }?;
            let gives = MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
            let ours = if about.dwFlags & gives as u32 == 0 {
                // SAFETY: a new sample, with a buffer as big as it asks for.
                unsafe {
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&MFCreateMemoryBuffer(about.cbSize)?)?;
                    Some(sample)
                }
            } else {
                None
            };
            let mut out = [MFT_OUTPUT_DATA_BUFFER {
                pSample: ManuallyDrop::new(ours),
                ..Default::default()
            }];
            let mut status = 0;
            // SAFETY: both places are ours; what it leaves in them is taken once, here.
            let (done, sample) = unsafe {
                let done = self.transform.ProcessOutput(0, &mut out, &raw mut status);
                drop(ManuallyDrop::take(&mut out[0].pEvents));
                (done, ManuallyDrop::take(&mut out[0].pSample))
            };
            match done {
                Err(end) if end.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(other) if other.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.choose_output()?;
                    continue;
                }
                done => done?,
            }
            let sample = sample.ok_or_else(|| wrong("no picture"))?;
            let (what, whole) = self.read(sample)?;
            // The sender said its size, and it can't be more than what came.
            let size = [0, 1].map(|side| self.size[side].min(whole[side]));
            each(Picture { size, what });
        }
    }

    /// A picture, and how much of it there really is.
    fn read(&self, sample: IMFSample) -> Result<(What, [u32; 2])> {
        // SAFETY: the buffer is read only while it's locked, and only as far as it says it goes.
        unsafe {
            if self._manager.is_some() {
                // Only a picture on the card has this: it's also how it's known that the card decoded it.
                let on_card: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
                let mut texture: Option<ID3D11Texture2D> = None;
                on_card.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
                let texture = texture.ok_or_else(|| wrong("no texture"))?;
                let mut about = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&raw mut about);
                let on_card = OnCard {
                    texture,
                    slice: on_card.GetSubresourceIndex()?,
                    _sample: sample,
                };
                return Ok((What::OnCard(on_card), [about.Width, about.Height]));
            }
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut from, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&raw mut from, None, Some(&raw mut length))?;
            let bytes = std::slice::from_raw_parts(from, length as usize).to_vec();
            buffer.Unlock()?;
            if !is_whole(bytes.len(), self.stride, self.rows) {
                return Err(wrong("half a picture"));
            }
            let what = What::InMemory {
                bytes,
                stride: self.stride,
                rows: self.rows,
            };
            Ok((what, [self.stride as u32, self.rows as u32]))
        }
    }
}

/// The decoders Windows has for it, the best first.
fn decoders(codec: Codec) -> Result<Vec<IMFTransform>> {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: codec.format(),
    };
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    let which = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    // SAFETY: Windows makes the list and says how long it is. Each one in it is taken once, and then the list goes.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            which,
            Some(&raw const input),
            None,
            &raw mut list,
            &raw mut count,
        )?;
        let all: Vec<Option<IMFActivate>> = (0..count as usize)
            .map(|at| std::ptr::read(list.add(at)))
            .collect();
        CoTaskMemFree(Some(list.cast()));
        let made = all
            .into_iter()
            .flatten()
            .filter_map(|one| one.ActivateObject().ok());
        Ok(made.collect())
    }
}

/// A picture in memory, in the screen's colours and at this size.
pub fn coloured(
    bytes: &[u8],
    stride: usize,
    rows: usize,
    from: [u32; 2],
    to: [u32; 2],
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut made = SharedPixelBuffer::new(to[0], to[1]);
    let wide = to[0] as usize;
    let along =
        |at: usize, side: usize| (at * from[side] as usize + from[side] as usize / 2) / to[side] as usize;
    let across: Vec<usize> = (0..wide).map(|at| along(at, 0).min(stride - 1)).collect();
    let (light, colour) = bytes.split_at(stride * rows);
    for (row, line) in made.make_mut_slice().chunks_exact_mut(wide.max(1)).enumerate() {
        let y = along(row, 1).min(rows - 1);
        let (light, colour) = (
            &light[y * stride..][..stride],
            &colour[y / 2 * stride..][..stride],
        );
        for (point, x) in line.iter_mut().zip(&across) {
            let pair = (x & !1).min(stride - 2);
            let light = 298 * (i32::from(light[*x]) - 16) + 128;
            let (blue, red) = (i32::from(colour[pair]) - 128, i32::from(colour[pair + 1]) - 128);
            // BT.709, in parts of 256.
            let part = |of: i32| (of >> 8).clamp(0, 255) as u8;
            *point = Rgba8Pixel {
                r: part(light + 459 * red),
                g: part(light - 55 * blue - 136 * red),
                b: part(light + 541 * blue),
                a: 255,
            };
        }
    }
    made
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Twelve pictures of 320 by 180, orange at the left and blue at the right, made for these tests.
    pub fn sample(codec: Codec) -> Vec<Vec<u8>> {
        match codec {
            Codec::H264 => {
                let whole = include_bytes!("samples/two-colours.h264");
                // Each picture begins with a mark of its own.
                let starts: Vec<_> = (0..whole.len() - 5)
                    .filter(|at| whole[*at..*at + 5] == [0, 0, 0, 1, 9])
                    .chain([whole.len()])
                    .collect();
                starts
                    .windows(2)
                    .map(|two| whole[two[0]..two[1]].to_vec())
                    .collect()
            }
            Codec::Vp9 => parts(include_bytes!("samples/two-colours.vp9.ivf")),
            Codec::Av1 => parts(include_bytes!("samples/two-colours.av1.ivf")),
        }
    }

    /// An IVF file: 32 bytes, then each picture's length in 4, its time in 8, and itself.
    fn parts(file: &[u8]) -> Vec<Vec<u8>> {
        let (mut rest, mut all) = (&file[32..], Vec::new());
        while rest.len() > 12 {
            let length = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            all.push(rest[12..12 + length].to_vec());
            rest = &rest[12 + length..];
        }
        all
    }

    pub fn is_near(point: [u8; 4], colour: [u8; 3]) -> bool {
        point
            .iter()
            .zip(colour)
            .all(|(one, other)| one.abs_diff(other) < 24)
    }

    pub const LEFT: [u8; 3] = [0xc0, 0x30, 0x20];
    pub const RIGHT: [u8; 3] = [0x20, 0x40, 0xc0];

    #[test]
    fn a_video_is_decoded_by_the_processor_in_its_own_colours() {
        for codec in [Codec::H264, Codec::Vp9, Codec::Av1] {
            // Windows comes with the first. The others are the Store's, and not on every computer.
            let mut decoder = match Decoder::new(None, codec, [320, 180]) {
                Ok(decoder) => decoder,
                Err(error) => {
                    println!("{codec:?} by the processor: {error}");
                    continue;
                }
            };
            let mut last = None;
            let mut count = 0;
            for part in sample(codec) {
                decoder
                    .decode(&part, [320, 180], |picture| {
                        count += 1;
                        last = Some(picture);
                    })
                    .unwrap();
            }
            println!("{codec:?} by the processor: {count} pictures");
            assert!(count >= 8, "{codec:?}: {count}");
            let Some(Picture {
                size,
                what: What::InMemory { bytes, stride, rows },
            }) = last
            else {
                panic!("not in memory");
            };
            assert_eq!(size, [320, 180]);
            let small = coloured(&bytes, stride, rows, size, [32, 18]);
            let at = |x: usize| {
                let point = small.as_slice()[9 * 32 + x];
                [point.r, point.g, point.b, point.a]
            };
            assert!(
                is_near(at(4), LEFT) && is_near(at(28), RIGHT),
                "{codec:?}: {:?} {:?}",
                at(4),
                at(28)
            );
        }
    }

    #[test]
    fn what_is_not_a_video_is_refused_and_ends_nothing() {
        for size in [[0, 0], [1, 1080], [100_000, 1080]] {
            assert!(Decoder::new(None, Codec::H264, size).is_err());
        }
        if let Ok(mut decoder) = Decoder::new(None, Codec::H264, [320, 180]) {
            let noise: Vec<u8> = (0..4000_u32).map(|at| (at * 73 % 251) as u8).collect();
            let _ = decoder.decode(&noise, [320, 180], |_| {});
            let _ = decoder.decode(&[], [320, 180], |_| {});
        }
    }

    #[test]
    fn one_that_grows_too_big_is_refused() {
        let pictures = sample(Codec::H264);
        if let Ok(mut decoder) = Decoder::new(None, Codec::H264, [320, 180]) {
            assert!(decoder.decode(&pictures[0], [320, 180], |_| {}).is_ok());
            assert!(decoder.decode(&pictures[1], [LARGEST + 1, 180], |_| {}).is_err());
            // Only a whole picture says its size.
            assert!(decoder.decode(&pictures[1], [0, 0], |_| {}).is_ok());
        }
    }

    #[test]
    fn a_picture_with_an_odd_height_is_read_only_when_its_last_colours_came() {
        assert!(!is_whole(16 * 9 * 3 / 2, 16, 9) && is_whole(16 * 14, 16, 9));
        assert!(is_whole(16 * 12, 16, 8) && !is_whole(16 * 12 - 1, 16, 8));
        assert!(!is_whole(0, 0, 0) && !is_whole(100, 1, 9) && !is_whole(100, 16, 0));
        let made = coloured(&[128; 16 * 14], 16, 9, [16, 9], [16, 9]);
        assert_eq!(made.as_slice().len(), 16 * 9);
    }

    #[test]
    fn a_picture_that_says_it_is_bigger_than_it_is_is_read_only_where_it_is() {
        let bytes = vec![128; 16 * 8 * 3 / 2];
        let made = coloured(&bytes, 16, 8, [4000, 4000], [10, 10]);
        assert_eq!(made.as_slice().len(), 100);
    }
}
