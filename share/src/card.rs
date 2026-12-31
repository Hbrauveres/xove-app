//! The graphics card everything runs on, and drawing a picture at another size there.
use anyhow::{Context, Result};
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::{HMODULE, LUID, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};
use xove_core::sharing::fit;

pub struct Card {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub luid: LUID,
    pub name: String,
    /// It's none: Windows draws with the processor. It says this for a moment while a card's driver starts again.
    pub software: bool,
    /// A test says that it's gone. A real one can only go with every other program's.
    #[cfg(test)]
    pub taken: std::sync::atomic::AtomicBool,
}

// SAFETY: the device is told below to protect itself, so any thread may call it and its context.
unsafe impl Send for Card {}
// SAFETY: as above.
unsafe impl Sync for Card {}

impl Card {
    /// The fastest one: a laptop has another for saving battery.
    pub fn open() -> Result<Self> {
        // SAFETY: plain calls, whose answers are checked.
        unsafe {
            let all: IDXGIFactory6 = CreateDXGIFactory1()?;
            let adapter: IDXGIAdapter1 =
                all.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)?;
            let about = adapter.GetDesc1()?;
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.context("the card gave no device")?;
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            Ok(Self {
                device,
                context: context.context("the card gave no context")?,
                luid: about.AdapterLuid,
                name: String::from_utf16_lossy(&about.Description)
                    .trim_end_matches('\0')
                    .to_owned(),
                software: about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
                #[cfg(test)]
                taken: Default::default(),
            })
        }
    }

    /// Whether Windows took it away: it was reset, or its driver changed. Nothing made on it works any more.
    pub fn lost(&self) -> Option<String> {
        #[cfg(test)]
        if self.taken.load(std::sync::atomic::Ordering::Relaxed) {
            return Some("said by the test".into());
        }
        // SAFETY: only a question.
        let why = unsafe { self.device.GetDeviceRemovedReason() };
        why.err().map(|why| format!("{:#010x}", why.code().0))
    }

    pub fn texture(
        &self,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        for_what: For,
    ) -> Result<ID3D11Texture2D> {
        let (usage, bind, read) = match for_what {
            For::Drawing => (
                D3D11_USAGE_DEFAULT,
                D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE,
                false,
            ),
            For::Encoding => (
                D3D11_USAGE_DEFAULT,
                D3D11_BIND_RENDER_TARGET | D3D11_BIND_VIDEO_ENCODER,
                false,
            ),
            For::Reading => (D3D11_USAGE_STAGING, D3D11_BIND_FLAG(0), true),
        };
        let about = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: bind.0 as u32,
            CPUAccessFlags: if read { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: `about` is whole, and lives through the call.
        unsafe { self.device.CreateTexture2D(&about, None, Some(&mut texture))? };
        texture.context("the card gave no picture to draw on")
    }

    /// Brings a picture to the processor's memory: `each` gets every row of it, as many bytes as the card keeps for one.
    /// `rows` is more than its height when colours are kept after the brightness, as in the video's own format.
    pub fn read<T>(
        &self,
        from: &ID3D11Texture2D,
        through: &ID3D11Texture2D,
        rows: usize,
        with: impl FnOnce(&[u8], usize) -> T,
    ) -> Result<T> {
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both have the same size and format. The memory is there from Map to Unmap, `rows` rows of it.
        unsafe {
            self.context.CopyResource(through, from);
            self.context.Map(through, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let pitch = map.RowPitch as usize;
            let answer = with(
                std::slice::from_raw_parts(map.pData as *const u8, pitch * rows),
                pitch,
            );
            self.context.Unmap(through, 0);
            Ok(answer)
        }
    }
}

/// What a picture on the card is for.
pub enum For {
    Drawing,
    Encoding,
    /// By the processor.
    Reading,
}

/// Draws pictures of one size as another, in the video's colours or the screen's. The shape is kept: the rest is black.
pub struct Scaler {
    pub from: (u32, u32),
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    sizes: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

/// Bit 2 is BT.709, and 1 in bits 4 and 5 is 16 to 235: what every browser expects from a video.
const VIDEO: D3D11_VIDEO_PROCESSOR_COLOR_SPACE = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
    _bitfield: 1 << 2 | 1 << 4,
};
const SCREEN: D3D11_VIDEO_PROCESSOR_COLOR_SPACE = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };

impl Scaler {
    pub fn new(card: &Card, from: (u32, u32), into: (u32, u32), for_video: bool) -> Result<Self> {
        // It only needs some rate: it makes no pictures in between.
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let about = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: into.0,
            OutputHeight: into.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let (x, y, w, h) = fit(from, into);
        let corners = |x: u32, y: u32, w: u32, h: u32| RECT {
            left: x as i32,
            top: y as i32,
            right: (x + w) as i32,
            bottom: (y + h) as i32,
        };
        let (video, context): (ID3D11VideoDevice, ID3D11VideoContext) =
            (card.device.cast()?, card.context.cast()?);
        // SAFETY: what's passed lives through each call.
        unsafe {
            let sizes = video.CreateVideoProcessorEnumerator(&about)?;
            let processor = video.CreateVideoProcessor(&sizes, 0)?;
            let whole = corners(0, 0, from.0, from.1);
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&whole));
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&corners(x, y, w, h)));
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // The driver's own sharpening and the like would change the picture.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &SCREEN);
            context.VideoProcessorSetOutputColorSpace(&processor, if for_video { &VIDEO } else { &SCREEN });
            Ok(Self {
                from,
                video,
                context,
                sizes,
                processor,
            })
        }
    }

    pub fn draw(&self, picture: &ID3D11Texture2D, onto: &ID3D11Texture2D) -> Result<()> {
        let input = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let output = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let (mut from, mut into) = (None, None);
        // SAFETY: both pictures are of this device, and the view inside `stream`, which nothing else lets go, is let go
        // once after the call.
        unsafe {
            self.video
                .CreateVideoProcessorInputView(picture, &self.sizes, &input, Some(&mut from))?;
            self.video
                .CreateVideoProcessorOutputView(onto, &self.sizes, &output, Some(&mut into))?;
            let into = into.context("the card can't draw on this picture")?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(from),
                ..Default::default()
            };
            let done =
                self.context
                    .VideoProcessorBlt(&self.processor, &into, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            Ok(done?)
        }
    }
}
