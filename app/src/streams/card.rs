//! The graphics card as the decoders use it, and how a decoded picture gets to Slint. It stays on the card all the way:
//! decoded by Direct3D 11, turned into colours at the size it's shown, in a texture that Direct3D 12, which draws the
//! window, has too.
use slint::wgpu_30::wgpu;
use std::{collections::HashMap, mem::ManuallyDrop};
use windows::{
    Win32::{
        Foundation::{CloseHandle, GENERIC_ALL, HANDLE, HMODULE, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Direct3D12::{ID3D12CommandQueue, ID3D12Fence, ID3D12Resource},
            Dxgi::{Common::*, *},
        },
    },
    core::{Error, Interface, Result},
};

type Dx12 = wgpu::hal::api::Dx12;

/// Pictures of one stream that go round: one is shown while the next is made, and the last may still be on its way.
const ROUND: usize = 3;

fn wrong(what: &str) -> Error {
    Error::new(windows::Win32::Foundation::E_FAIL, what)
}

/// The decoders' side of the graphics card.
#[derive(Clone)]
pub struct Card {
    pub device: ID3D11Device,
    context: ID3D11DeviceContext,
}

// SAFETY: the device is made protected for more than one thread.
unsafe impl Send for Card {}
// SAFETY: the same.
unsafe impl Sync for Card {}

impl Card {
    /// On the same card that draws the window: a picture can't go from one card to another.
    pub fn of(drawing: &wgpu::Device) -> Result<Self> {
        // SAFETY: only asks the device, which is alive, which card it's on.
        let which = unsafe {
            let hal = drawing.as_hal::<Dx12>().ok_or_else(|| wrong("not Direct3D 12"))?;
            hal.raw_device().GetAdapterLuid()
        };
        // SAFETY: asks Windows for a card it has by its number.
        let adapter: IDXGIAdapter1 = unsafe {
            let all: IDXGIFactory4 = CreateDXGIFactory1()?;
            all.EnumAdapterByLuid(which)?
        };
        Self::on(&adapter)
    }

    fn on(adapter: &IDXGIAdapter1) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: the two places are ours, and Windows fills both when it says yes.
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
        }
        let (Some(device), Some(context)) = (device, context) else {
            return Err(wrong("no device"));
        };
        // SAFETY: a setting of the device just made, before anyone else has it.
        unsafe {
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        Ok(Self { device, context })
    }
}

/// Told when Windows took the card away: it was reset, or its driver changed. Not when we let go of it.
pub fn when_lost(drawing: &wgpu::Device, tell: impl Fn(String) + Send + 'static) {
    drawing.set_device_lost_callback(move |reason, why| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            tell(why);
        }
    });
}

/// One texture with two owners: the decoders' side writes it, and the window's reads it.
struct Shared {
    written: ID3D11Texture2D,
    read: wgpu::Texture,
}

/// A picture to bring to the window.
#[derive(Clone, Copy)]
pub struct Piece<'a> {
    pub texture: &'a ID3D11Texture2D,
    pub slice: u32,
    /// It's in a screen's colours, and not a video's.
    pub of_screen: bool,
    /// Another device makes it, and it's whole once this counter reaches this.
    pub after: Option<(&'a ID3D11Fence, u64)>,
}

/// Turns pictures of one size into colours. Each takes up to 10 MB of the card, so the streams of a size share one.
type Converter = (ID3D11VideoProcessorEnumerator, ID3D11VideoProcessor);

/// Where one stream's pictures go, at the size it's shown.
pub struct Round {
    size: [u32; 2],
    all: Vec<Shared>,
    next: usize,
}

impl Round {
    fn after(&self) -> usize {
        (self.next + 1) % ROUND
    }
}

/// One counter that both sides have.
fn counter(card: &Card, drawing: &wgpu::Device) -> Result<(ID3D11Fence, ID3D12Fence)> {
    let mut ours: Option<ID3D11Fence> = None;
    let mut theirs: Option<ID3D12Fence> = None;
    // SAFETY: both devices are alive, the places are ours, and the handle is closed once the other side has it.
    unsafe {
        let device: ID3D11Device5 = card.device.cast()?;
        device.CreateFence(0, D3D11_FENCE_FLAG_SHARED, &raw mut ours)?;
        let handle = ours
            .as_ref()
            .ok_or_else(|| wrong("no counter"))?
            .CreateSharedHandle(None, GENERIC_ALL.0, None)?;
        let hal = drawing.as_hal::<Dx12>().ok_or_else(|| wrong("not Direct3D 12"))?;
        let opened = hal.raw_device().OpenSharedHandle(handle, &raw mut theirs);
        let _ = CloseHandle(handle);
        opened?;
    }
    ours.zip(theirs).ok_or_else(|| wrong("no counter"))
}

/// From the decoders' side to the window's.
pub struct Bridge {
    card: Card,
    drawing: wgpu::Device,
    queue: ID3D12CommandQueue,
    /// The same counter on both sides: the window's waits, on the card, until the pictures are made.
    made: ID3D11Fence,
    awaited: ID3D12Fence,
    count: u64,
    /// The other way round: the decoders' side waits, on the card, until the window has read what it writes over.
    read: ID3D11Fence,
    given: ID3D12Fence,
    returned: u64,
    /// By the size of what comes, and whether it's of a screen.
    converters: HashMap<([u32; 2], bool), Converter>,
}

impl Bridge {
    pub fn new(card: Card, drawing: &wgpu::Device) -> Result<Self> {
        // SAFETY: the device is alive, and so is its queue while this has it.
        let queue = unsafe {
            let hal = drawing.as_hal::<Dx12>().ok_or_else(|| wrong("not Direct3D 12"))?;
            hal.raw_queue().clone()
        };
        let (made, awaited) = counter(&card, drawing)?;
        let (read, given) = counter(&card, drawing)?;
        Ok(Self {
            card,
            drawing: drawing.clone(),
            queue,
            made,
            awaited,
            count: 0,
            read,
            given,
            returned: 0,
            converters: HashMap::new(),
        })
    }

    pub fn card(&self) -> &Card {
        &self.card
    }

    /// Before `bring`: the texture each of these writes next comes back from the window's side. Direct3D 11 may touch one
    /// only in the common state, and once Direct3D 12 has read it. Without this a card can stop, and Windows resets it.
    pub fn take_back<'a>(
        &mut self,
        drawing: &wgpu::Queue,
        rounds: impl Iterator<Item = &'a Round>,
    ) -> Result<()> {
        let mut back = rounds.map(|round| &round.all[round.after()].read).peekable();
        if back.peek().is_none() {
            return Ok(());
        }
        let mut work = self
            .drawing
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let common = back.map(|texture| wgpu::wgt::TextureTransition {
            texture,
            selector: None,
            // What Direct3D 12 calls the common state.
            state: wgpu::wgt::TextureUses::PRESENT,
        });
        work.transition_resources(std::iter::empty(), common);
        drawing.submit([work.finish()]);
        self.returned += 1;
        // SAFETY: both counters are the same one, and only go up.
        unsafe {
            self.queue.Signal(&self.given, self.returned)?;
            let context: ID3D11DeviceContext4 = self.card.context.cast()?;
            context.Wait(&self.read, self.returned)
        }
    }

    /// The picture in colours, at this size. It can be drawn after `hand_over`.
    pub fn bring(
        &mut self,
        picture: Piece,
        from: [u32; 2],
        to: [u32; 2],
        round: &mut Option<Round>,
    ) -> Result<wgpu::Texture> {
        if round.as_ref().is_none_or(|round| round.size != to) {
            let all = (0..ROUND).map(|_| self.share(to)).collect::<Result<_>>()?;
            *round = Some(Round {
                size: to,
                all,
                next: 0,
            });
        }
        let (enumerator, processor) = self.converter(from, picture.of_screen)?;
        let Some(round) = round else {
            return Err(wrong("nowhere to go"));
        };
        round.next = round.after();
        let shared = &round.all[round.next];
        let whole = |size: [u32; 2]| RECT {
            left: 0,
            top: 0,
            right: size[0] as i32,
            bottom: size[1] as i32,
        };
        // SAFETY: every texture and view belongs to this one device and lives until the call is over; the picture's
        // sample, which keeps the decoder from drawing over it, is held by whoever called.
        unsafe {
            let device: ID3D11VideoDevice = self.card.device.cast()?;
            let context: ID3D11VideoContext = self.card.context.cast()?;
            if let Some((made, count)) = picture.after {
                let context: ID3D11DeviceContext4 = self.card.context.cast()?;
                context.Wait(made, count)?;
            }
            let (mut input, mut output) = (None, None);
            device.CreateVideoProcessorInputView(
                picture.texture,
                &enumerator,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV {
                            MipSlice: 0,
                            ArraySlice: picture.slice,
                        },
                    },
                    ..Default::default()
                },
                Some(&raw mut input),
            )?;
            device.CreateVideoProcessorOutputView(
                &shared.written,
                &enumerator,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    ..Default::default()
                },
                Some(&raw mut output),
            )?;
            let output = output.ok_or_else(|| wrong("nowhere to draw"))?;
            // A decoder's texture can be taller than the picture. Streams of one size share this, so it's said each time.
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&whole(from)));
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&whole(to)));
            context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&whole(to)));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input),
                ..Default::default()
            };
            let done = context.VideoProcessorBlt(&processor, &output, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
        }
        Ok(shared.read.clone())
    }

    /// What the window draws from here on waits, on the card, for every picture brought before.
    pub fn hand_over(&mut self) -> Result<()> {
        self.count += 1;
        // SAFETY: both counters are the same one, and only go up.
        unsafe {
            let context: ID3D11DeviceContext4 = self.card.context.cast()?;
            context.Signal(&self.made, self.count)?;
            context.Flush();
            self.queue.Wait(&self.awaited, self.count)
        }
    }

    /// Forgets the converters of sizes that no stream has any more.
    pub fn keep(&mut self, sizes: &[[u32; 2]]) {
        self.converters.retain(|(size, _), _| sizes.contains(size));
    }

    fn converter(&mut self, from: [u32; 2], of_screen: bool) -> Result<Converter> {
        if let Some(known) = self.converters.get(&(from, of_screen)) {
            return Ok(known.clone());
        }
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        // SAFETY: asks the device, which is alive, for new objects, and sets them before anyone else has them.
        let made = unsafe {
            let device: ID3D11VideoDevice = self.card.device.cast()?;
            let context: ID3D11VideoContext = self.card.context.cast()?;
            let enumerator = device.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: from[0],
                InputHeight: from[1],
                OutputFrameRate: rate,
                // Only a hint: a converter makes pictures of any size.
                OutputWidth: from[0],
                OutputHeight: from[1],
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            })?;
            let processor = device.CreateVideoProcessor(&enumerator, 0)?;
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            // From a video's colours (BT.709, 16 to 235) to the screen's, or from the screen's own.
            let colours = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                _bitfield: if of_screen { 0 } else { 1 << 2 | 1 << 4 },
            };
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &raw const colours);
            context
                .VideoProcessorSetOutputColorSpace(&processor, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE::default());
            (enumerator, processor)
        };
        self.converters.insert((from, of_screen), made.clone());
        Ok(made)
    }

    fn share(&self, [width, height]: [u32; 2]) -> Result<Shared> {
        let about = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE).0 as u32,
        };
        let (mut written, mut resource) = (None, None::<ID3D12Resource>);
        // SAFETY: both devices are alive and on the same card, and the handle is closed once the other side has it.
        unsafe {
            self.card
                .device
                .CreateTexture2D(&raw const about, None, Some(&raw mut written))?;
            let written: &ID3D11Texture2D = written.as_ref().ok_or_else(|| wrong("no texture"))?;
            let access = DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE;
            let handle: HANDLE = written
                .cast::<IDXGIResource1>()?
                .CreateSharedHandle(None, access.0, None)?;
            let hal = self
                .drawing
                .as_hal::<Dx12>()
                .ok_or_else(|| wrong("not Direct3D 12"))?;
            let opened = hal.raw_device().OpenSharedHandle(handle, &raw mut resource);
            let _ = CloseHandle(handle);
            opened?;
        }
        let (Some(written), Some(resource)) = (written, resource) else {
            return Err(wrong("no texture"));
        };
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let (format, dimension) = (wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureDimension::D2);
        // SAFETY: the resource was just made with this size, this format and one level.
        let read = unsafe {
            let raw = wgpu::hal::dx12::Device::texture_from_raw(resource, format, dimension, size, 1, 1);
            self.drawing.create_texture_from_hal::<Dx12>(
                raw,
                &wgpu::TextureDescriptor {
                    label: None,
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension,
                    format,
                    // Slint takes only a texture that it could also draw into.
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                },
                wgpu::wgt::TextureUses::UNINITIALIZED,
            )
        };
        Ok(Shared { written, read })
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::decoder::{
        Codec, Decoder,
        tests::{LEFT, RIGHT, is_near, sample},
    };
    use super::super::{At, Feeds, Spot};
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    use xove_core::{
        room::Kind,
        sharing::{Choice, Limits},
        view::Which,
    };
    use xove_share::{
        ScreenId, Share, Source,
        testing::window::{CORNERS, TestWindow},
    };

    /// The graphics card, as Slint opens it. None on a computer without one.
    pub fn drawing() -> Option<(wgpu::Device, wgpu::Queue)> {
        if !xove_design::has_graphics_card() {
            return None;
        }
        let mut about = wgpu::InstanceDescriptor::new_without_display_handle();
        about.backends = wgpu::Backends::DX12;
        let work = tokio::runtime::Builder::new_current_thread().build().unwrap();
        work.block_on(async {
            let card = wgpu::Instance::new(about)
                .request_adapter(&wgpu::RequestAdapterOptions::default())
                .await
                .unwrap();
            card.request_device(&wgpu::DeviceDescriptor::default()).await.ok()
        })
    }

    /// The points of a texture, read back.
    fn points(device: &wgpu::Device, queue: &wgpu::Queue, from: &wgpu::Texture) -> Vec<[u8; 4]> {
        let (wide, tall) = (from.width(), from.height());
        let row = (wide * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let to = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * tall),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut work = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        };
        let buffer = wgpu::TexelCopyBufferInfo { buffer: &to, layout };
        work.copy_texture_to_buffer(from.as_image_copy(), buffer, from.size());
        queue.submit([work.finish()]);
        let (tell, told) = mpsc::channel();
        to.slice(..)
            .map_async(wgpu::MapMode::Read, move |done| tell.send(done).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        told.recv().unwrap().unwrap();
        let bytes = to.slice(..).get_mapped_range().unwrap();
        bytes
            .chunks_exact(row as usize)
            .flat_map(|line| line[..wide as usize * 4].as_chunks::<4>().0.to_vec())
            .collect()
    }

    #[test]
    fn several_videos_go_from_the_decoder_to_the_window_without_leaving_the_card() {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return;
        };
        let card = Card::of(&device).unwrap();
        let mut bridge = Bridge::new(card.clone(), &device).unwrap();
        let codecs = [Codec::H264, Codec::Vp9, Codec::Av1];
        // Six at once, each with its own decoder and its own size, as in a full room.
        let mut streams: Vec<_> = (0..6)
            .filter_map(|number| {
                let codec = codecs[number % 3];
                match Decoder::new(Some(&card), codec, [320, 180]) {
                    Ok(decoder) => Some((decoder, sample(codec), None, [96 + 16 * number as u32, 54])),
                    Err(error) => {
                        println!("{codec:?} on the card: {error}");
                        None
                    }
                }
            })
            .collect();
        assert!(streams.len() >= 2, "every card decodes H.264");
        let mut shown = vec![None; streams.len()];
        for picture in 0..12 {
            let rounds = streams.iter().filter_map(|(_, _, round, _)| round.as_ref());
            bridge.take_back(&queue, rounds).unwrap();
            for (at, (decoder, parts, round, to)) in streams.iter_mut().enumerate() {
                let mut last = None;
                decoder
                    .decode(&parts[picture], [320, 180], |one| last = Some(one))
                    .unwrap();
                if let Some(last) = last {
                    let piece = last.what.piece().expect("it left the card");
                    shown[at] = Some(bridge.bring(piece, last.size, *to, round).unwrap());
                }
            }
            bridge.hand_over().unwrap();
        }
        assert_eq!(bridge.converters.len(), 1, "streams of one size share one");
        for (texture, (_, _, _, to)) in shown.iter().zip(&streams) {
            let texture = texture.as_ref().expect("a picture");
            let points = points(&device, &queue, texture);
            let middle = (to[0] * (to[1] / 2)) as usize;
            let (left, right) = (points[middle + 8], points[middle + to[0] as usize - 8]);
            assert!(is_near(left, LEFT) && is_near(right, RIGHT), "{left:?} {right:?}");
            assert!(
                slint::Image::try_from(texture.clone()).is_ok(),
                "the window takes it"
            );
        }
        bridge.keep(&[]);
        assert!(bridge.converters.is_empty());
    }

    /// In a program of its own: all of a program's Direct3D 12 is one device, and this takes it away.
    #[test]
    fn a_card_that_is_lost_is_told_at_once() {
        crate::e2e_rooms::alone_in(
            "streams::card::tests",
            "a_card_that_is_lost_is_told_at_once",
            loses_the_card,
        );
    }

    fn loses_the_card() {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return;
        };
        let (tell, told) = mpsc::channel();
        when_lost(&device, move |why| {
            let _ = tell.send(why);
        });
        assert!(told.try_recv().is_err());
        // SAFETY: only this test's own device goes, as when Windows resets the card.
        unsafe {
            let hal = device.as_hal::<Dx12>().unwrap();
            let raw: windows::Win32::Graphics::Direct3D12::ID3D12Device5 = hal.raw_device().cast().unwrap();
            raw.RemoveDevice();
        }
        let work = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        queue.submit([work.finish()]);
        let _ = device.poll(wgpu::PollType::Poll);
        assert!(told.try_recv().is_ok(), "nobody was told");
    }

    #[test]
    fn a_window_that_closes_is_no_lost_card() {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return;
        };
        let (tell, told) = mpsc::channel();
        when_lost(&device, move |why| {
            let _ = tell.send(why);
        });
        drop(queue);
        device.destroy();
        let _ = device.poll(wgpu::PollType::Poll);
        assert!(told.try_recv().is_err());
    }

    /// A small window of the test's own, from its capture to a texture of the window's.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a graphics card and a desk"]
    async fn my_own_screen_reaches_my_window_in_its_colours_without_leaving_the_card() {
        let window = TestWindow::open(480, 270);
        let (device, queue) = tokio::task::spawn_blocking(drawing)
            .await
            .unwrap()
            .expect("a graphics card");
        let card = Card::of(&device).unwrap();
        let mut bridge = Bridge::new(card.clone(), &device).unwrap();
        let feeds = Feeds::default();
        feeds.draw_on(Some(card));
        let mine = Which::new("ME", Kind::Screen);
        let share = Share::start(window.source(), Choice::default(), Limits::default())
            .await
            .unwrap();
        feeds.mine_is(Some(mine.clone()));
        feeds.mine_shows(Some(window.source()));
        let (wants, takes) = (feeds.clone(), feeds.clone());
        share
            .mirror(
                move || wants.mine_wanted(),
                move |picture| takes.mine_came(picture.unwrap()),
            )
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(feeds.take(&mine).is_none(), "nothing is made for nobody");

        let spot = Spot {
            which: mine.clone(),
            at: At::Stage,
        };
        feeds.are_shown(vec![spot]);
        let next = async || {
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(picture) = feeds.take(&mine) {
                    return picture;
                }
                assert!(Instant::now() < end, "no picture");
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let (begin, mut came, mut round, to) = (Instant::now(), 0, None, [320, 180]);
        while begin.elapsed() < Duration::from_secs(2) {
            let picture = next().await;
            assert_eq!(picture.size, [480, 270]);
            bridge.take_back(&queue, round.iter()).unwrap();
            let texture = bridge
                .bring(picture.what.piece().unwrap(), picture.size, to, &mut round)
                .unwrap();
            bridge.hand_over().unwrap();
            let points = points(&device, &queue, &texture);
            for (i, colour) in CORNERS.into_iter().enumerate() {
                let point = points[(30 + i / 2 * 120) * 320 + 80 + i % 2 * 160];
                let far = |at: usize| point[at].abs_diff(colour[at]);
                assert!((0..3).all(|at| far(at) <= 6), "{point:?} and not {colour:?}");
            }
            came += 1;
        }
        println!("{came} pictures in 2 s");
        assert!((30..=62).contains(&came), "{came}");

        // Of the screen the window is on it would be a tunnel.
        let screen = Source::Screen(ScreenId(1));
        feeds.mine_shows(Some(screen));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(feeds.take(&mine).is_none());
        feeds.cover_mine(window.source(), false);
        assert!(feeds.mine_wanted().is_none(), "that's another source");
        feeds.cover_mine(screen, false);
        next().await;
        feeds.mine_is(None);
        assert!(feeds.mine_wanted().is_none() && feeds.take(&mine).is_none());
    }
}
