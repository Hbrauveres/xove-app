//! The newest picture of a window, a screen or a camera, from Windows itself, kept on the card. And my microphone, while
//! it's open.
use crate::{
    camera::{Allowed, Camera, Cameras, Else, Eye, Lens, Lid, Opened},
    card::{Card, For},
    encode::windows::start,
    microphone::{self, NotOpen},
    send::lock,
    sources::{CameraId, Chosen, Source},
};
use anyhow::{Result, bail, ensure};
use livekit::{PlatformAudio, RecordingDeviceId, track::LocalAudioTrack};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Graphics::{
            Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Texture2D},
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
        },
        Media::MediaFoundation::*,
        System::Com::CoTaskMemFree,
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible},
    },
    core::{GUID, IInspectable, Interface, PWSTR, factory},
};
use xove_core::{
    camera::{NoCamera, Shape, best, upright},
    press::Press,
    sharing::{Listed, Unplugged},
    voice::Speaks,
};

/// A window is hidden when its program closes it and stays by the clock. For a moment, it can also be on its way elsewhere.
const HIDDEN: u32 = 3;
/// How many pictures Windows may have on the way.
const ON_THE_WAY: i32 = 3;

pub struct Picture {
    pub texture: ID3D11Texture2D,
    pub size: (u32, u32),
}

/// A picture out of the card, row after row.
struct Points {
    bytes: Vec<u8>,
    size: (u32, u32),
}

/// What the capture leaves and the encoders take, each at its own pace.
pub(crate) struct Newest {
    card: Arc<Card>,
    /// The same card, as Windows' own capture wants it. A camera has no use for it.
    device: Option<IDirect3DDevice>,
    picture: Mutex<Option<Picture>>,
    count: AtomicU64,
}

// SAFETY: the pictures belong to a device that protects itself, and are only reached with the lock held. Windows allows its
// own face of the device from any thread.
unsafe impl Send for Newest {}
// SAFETY: as above.
unsafe impl Sync for Newest {}

/// While this is there, the window or screen is being captured, or the camera's pictures come to this card.
pub struct Capture {
    newest: Arc<Newest>,
    from: From,
}

enum From {
    Shown(Box<Shown>),
    Camera(Arc<Eye>),
}

/// A window or a screen.
struct Shown {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    source: Source,
    /// The same, told from any other even when its number changes while the card is away.
    chosen: Chosen,
    unplugged: Mutex<Unplugged>,
    /// The last picture of a window while it's minimised, in the computer's own memory: Windows gives no other until it's
    /// open again, and the card may go meanwhile.
    remembered: Mutex<Option<Points>>,
    /// How many times in a row it was hidden when asked.
    hidden: AtomicU32,
}

impl Drop for Shown {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Capture {
    pub fn start(card: Arc<Card>, source: Source) -> Result<Self> {
        let chosen = Chosen::new(source);
        let make = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: a window or a screen that's no longer there is an error, and not a danger.
        let item: GraphicsCaptureItem = unsafe {
            match source {
                Source::Window(window) => make.CreateForWindow(window.handle())?,
                Source::Screen(screen) => make.CreateForMonitor(screen.handle())?,
                Source::Camera(_) => bail!("a camera is opened in another way"),
            }
        };
        let size = item.Size()?;
        ensure!(size.Width > 0 && size.Height > 0, "it has no size");
        // SAFETY: the device is whole; the answer is checked.
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&card.device.cast::<IDXGIDevice>()?)? }.cast()?;
        let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, format, ON_THE_WAY, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let newest = Arc::new(Newest {
            card,
            device: Some(device),
            picture: Mutex::new(None),
            count: AtomicU64::new(0),
        });

        let (keeper, last) = (newest.clone(), Mutex::new(size));
        let arrived = move |pool: windows::core::Ref<Direct3D11CaptureFramePool>,
                            _: windows::core::Ref<IInspectable>| {
            let Some(pool) = pool.as_ref() else { return Ok(()) };
            let frame = pool.TryGetNextFrame()?;
            // Minimised, a window has nothing to show or a strip of its title: the last picture stays.
            if source.minimised() {
                return Ok(());
            }
            let now = frame.ContentSize()?;
            let mut before = last.lock().unwrap_or_else(PoisonError::into_inner);
            if now != *before && now.Width > 0 && now.Height > 0 {
                *before = now;
                drop(frame);
                return pool.Recreate(keeper.device.as_ref(), format, ON_THE_WAY, now);
            }
            // SAFETY: the frame's surface is a picture of our own device.
            let picture: ID3D11Texture2D = unsafe {
                frame
                    .Surface()?
                    .cast::<IDirect3DDxgiInterfaceAccess>()?
                    .GetInterface()?
            };
            // What the card refuses is seen as no new picture, and a lost card by the encoder.
            let _ = keeper.keep(&picture);
            Ok(())
        };
        pool.FrameArrived(&TypedEventHandler::new(arrived))?;
        // Asked for 60 a second, Windows gives 55. All are taken instead, and each encoder has its own pace.
        let _ = session.SetMinUpdateInterval(TimeSpan {
            Duration: Duration::from_millis(1).as_nanos() as i64 / 100,
        });
        // Windows 10 always draws its yellow border.
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        let shown = Shown {
            session,
            pool,
            source,
            chosen,
            unplugged: Mutex::default(),
            remembered: Mutex::default(),
            hidden: AtomicU32::new(0),
        };
        Ok(Self {
            newest,
            from: From::Shown(Box::new(shown)),
        })
    }

    /// Of a camera that's on. It stays on when this ends: the card may be another one from then on.
    pub fn of_camera(card: Arc<Card>, eye: Arc<Eye>) -> Result<Self> {
        let newest = Arc::new(Newest {
            card,
            device: None,
            picture: Mutex::new(None),
            count: AtomicU64::new(0),
        });
        eye.goes_onto(newest.clone())?;
        Ok(Self {
            newest,
            from: From::Camera(eye),
        })
    }

    pub fn eye(&self) -> Option<&Arc<Eye>> {
        match &self.from {
            From::Shown(_) => None,
            From::Camera(eye) => Some(eye),
        }
    }

    fn shown(&self) -> Option<&Shown> {
        match &self.from {
            From::Shown(shown) => Some(shown),
            From::Camera(_) => None,
        }
    }

    /// The card its pictures are on. Whatever takes them has to be of the same one.
    pub fn card(&self) -> &Arc<Card> {
        &self.newest.card
    }

    pub fn source(&self) -> Source {
        match &self.from {
            From::Shown(shown) => shown.source,
            From::Camera(eye) => Source::Camera(eye.id()),
        }
    }

    /// The number of the newest picture; 0 before the first.
    pub fn count(&self) -> u64 {
        self.newest.count.load(Ordering::Acquire)
    }

    /// What to capture to go on with the same: a screen may have another number now. None when it isn't there.
    pub fn source_now(&self) -> Option<Source> {
        self.shown()?.chosen.now()
    }

    /// Whether the window was closed, or the screen unplugged; and whether it has to be captured again, as `source_now`.
    /// Asked once a second, because Windows only says it to a thread that has windows of its own. `card_settles`: it's away,
    /// or was a moment ago.
    pub fn gone(&self, card_settles: bool) -> (bool, bool) {
        let Some(shown) = self.shown() else {
            return (false, false); // a camera says why, in `over`
        };
        if shown.source.hidden() {
            return (shown.hidden.fetch_add(1, Ordering::Relaxed) + 1 >= HIDDEN, false);
        }
        shown.hidden.store(0, Ordering::Relaxed);
        let listed = shown.chosen.listed();
        // No card takes a window with it.
        let settles = card_settles && matches!(shown.source, Source::Screen(_));
        let gone = lock(&shown.unplugged).is(listed, settles);
        (gone, !gone && listed == Listed::Renumbered)
    }

    /// Asked often: takes the picture of a window that was just minimised out of the card, once.
    pub fn remember(&self) -> Result<()> {
        let Some(shown) = self.shown() else { return Ok(()) };
        let mut remembered = lock(&shown.remembered);
        if !shown.source.minimised() {
            *remembered = None;
            return Ok(());
        }
        if remembered.is_some() {
            return Ok(());
        }
        let picture = self.picture();
        let Some(Picture { texture, size }) = picture.as_ref() else {
            return Ok(());
        };
        let card = self.card();
        let through = card.texture(*size, DXGI_FORMAT_B8G8R8A8_UNORM, For::Reading)?;
        let (row, rows) = (size.0 as usize * 4, size.1 as usize);
        let bytes = card.read(texture, &through, rows, |all, pitch| {
            let mut bytes = Vec::with_capacity(row * rows);
            all.chunks(pitch)
                .for_each(|line| bytes.extend_from_slice(&line[..row]));
            bytes
        })?;
        *remembered = Some(Points { bytes, size: *size });
        Ok(())
    }

    /// Goes on with what the one before remembers, until Windows gives a picture.
    pub fn go_on_from(&self, before: &Self) -> Result<()> {
        let Some(shown) = before.shown() else {
            return Ok(());
        };
        let remembered = lock(&shown.remembered);
        let Some(Points { bytes, size }) = remembered.as_ref() else {
            return Ok(());
        };
        let texture = self
            .card()
            .texture(*size, DXGI_FORMAT_B8G8R8A8_UNORM, For::Drawing)?;
        // SAFETY: `bytes` is every row of a picture of this size.
        unsafe {
            let context = &self.card().context;
            context.UpdateSubresource(&texture, 0, None, bytes.as_ptr().cast(), size.0 * 4, 0);
        }
        let mut newest = self.picture();
        if newest.is_none() {
            *newest = Some(Picture { texture, size: *size });
            self.newest.count.fetch_add(1, Ordering::Release);
        }
        Ok(())
    }

    /// The newest picture; no other comes while it's held.
    pub fn picture(&self) -> MutexGuard<'_, Option<Picture>> {
        self.newest.picture()
    }
}

impl Newest {
    fn picture(&self) -> MutexGuard<'_, Option<Picture>> {
        self.picture.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A picture in the computer's own memory, whole and from the top.
    pub fn put(&self, bytes: &[u8], size: (u32, u32)) -> Result<()> {
        let row = size.0 as usize * 4;
        ensure!(row > 0 && bytes.len() == row * size.1 as usize, "it isn't whole");
        let mut kept = self.picture();
        if kept.as_ref().is_none_or(|kept| kept.size != size) {
            *kept = Some(Picture {
                texture: self
                    .card
                    .texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, For::Drawing)?,
                size,
            });
        }
        if let Some(kept) = kept.as_ref() {
            // SAFETY: `bytes` is every row of a picture of this size.
            unsafe {
                let context = &self.card.context;
                context.UpdateSubresource(&kept.texture, 0, None, bytes.as_ptr().cast(), row as u32, 0);
            }
        }
        self.count.fetch_add(1, Ordering::Release);
        Ok(())
    }

    /// Windows takes its picture back soon, so it's copied, on the card.
    fn keep(&self, picture: &ID3D11Texture2D) -> Result<()> {
        let mut about = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `about` is ours to fill.
        unsafe { picture.GetDesc(&mut about) };
        let size = (about.Width, about.Height);
        let mut kept = self.picture();
        if kept.as_ref().is_none_or(|kept| kept.size != size) {
            *kept = Some(Picture {
                texture: self
                    .card
                    .texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, For::Drawing)?,
                size,
            });
        }
        if let Some(kept) = kept.as_ref() {
            // SAFETY: both have the same size and format, of the same device.
            unsafe { self.card.context.CopyResource(&kept.texture, picture) };
        }
        self.count.fetch_add(1, Ordering::Release);
        Ok(())
    }
}

impl Source {
    /// Not minimised, nor on another desktop: closed, to the eye.
    fn hidden(self) -> bool {
        match self {
            // SAFETY: only questions; a window that's gone is no hidden one.
            Self::Window(window) => unsafe {
                let window = window.handle();
                IsWindow(Some(window)).as_bool() && !IsWindowVisible(window).as_bool()
            },
            Self::Screen(_) | Self::Camera(_) => false,
        }
    }

    fn minimised(self) -> bool {
        match self {
            // SAFETY: only a question; a window that's gone is a no.
            Self::Window(window) => unsafe { IsIconic(window.handle()) }.as_bool(),
            Self::Screen(_) | Self::Camera(_) => false,
        }
    }
}

/// This PC's own cameras, through Windows' Media Foundation.
pub struct WindowsCameras;

/// It isn't in the crate's list. With 1 a camera is opened beside whoever has it, and nobody is kept from it: it comes in
/// the shape the other one asked for. Windows before 11 24H2 doesn't know it, and one program at a time may have a camera.
const SHARED: GUID = GUID::from_u128(0x44d1a9bc_2999_4238_ae43_0730ceb2ab1b);
/// Which of its streams is read: the video.
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

fn failed(e: &windows::core::Error, was_on: bool) -> NoCamera {
    NoCamera::from_code(e.code().0, was_on, e.to_string())
}

fn began() -> Result<(), NoCamera> {
    start().map_err(|e| NoCamera::Failed(format!("{e:#}")))
}

/// What Windows lists. It opens none.
fn all_cameras() -> windows::core::Result<Vec<(Camera, IMFActivate)>> {
    // SAFETY: plain calls, whose answers are checked. The list is Windows' until it's freed, with each of its own taken out.
    unsafe {
        let mut about = None;
        MFCreateAttributes(&mut about, 1)?;
        if let Some(about) = &about {
            about.SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )?;
        }
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(about.as_ref(), &mut list, &mut count)?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let all: Vec<_> = std::slice::from_raw_parts_mut(list, count as usize)
            .iter_mut()
            .filter_map(Option::take)
            .collect();
        CoTaskMemFree(Some(list.cast()));
        let known = |one: IMFActivate| {
            let link = words_of(&one, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?;
            let name = words_of(&one, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_default();
            let id = CameraId::of(&link);
            Some((Camera { id, name }, one))
        };
        Ok(all.into_iter().filter_map(known).collect())
    }
}

fn words_of(one: &IMFActivate, what: &GUID) -> Option<String> {
    let (mut words, mut length) = (PWSTR::null(), 0);
    // SAFETY: Windows gives words that end, and that are ours to free.
    unsafe {
        one.GetAllocatedString(what, &mut words, &mut length).ok()?;
        let said = words.to_string().ok();
        CoTaskMemFree(Some(words.0.cast()));
        said
    }
}

impl Cameras for WindowsCameras {
    fn list(&self) -> Result<Vec<Camera>, NoCamera> {
        began()?;
        let all = all_cameras().map_err(|e| failed(&e, false))?;
        Ok(all.into_iter().map(|(camera, _)| camera).collect())
    }

    fn open(&self, allowed: Allowed, or: Else) -> Result<Opened, NoCamera> {
        began()?;
        let mut all = all_cameras().map_err(|e| failed(&e, false))?;
        let at = match all.iter().position(|(camera, _)| camera.id == allowed.camera()) {
            Some(at) => at,
            None if or == Else::First && !all.is_empty() => 0,
            None => return Err(NoCamera::None),
        };
        let (Camera { id, .. }, one) = all.swap_remove(at);
        // SAFETY: plain calls, whose answers are checked.
        let source: IMFMediaSource = unsafe {
            one.SetUINT32(&SHARED, 1)
                .and_then(|()| one.ActivateObject())
                .map_err(|e| failed(&e, false))?
        };
        // From here on it's closed however this ends.
        let source = Device(source);
        let reader = Reader::new(&source.0).map_err(|e| failed(&e, false))?;
        Ok(Opened {
            id,
            lens: Box::new(reader),
            lid: Box::new(source),
        })
    }
}

/// A camera that's open.
struct Device(IMFMediaSource);

// SAFETY: Media Foundation's own things may be called from any thread, and this one is only told to close.
unsafe impl Send for Device {}

impl Lid for Device {
    fn close(&self) {
        // SAFETY: it may be closed more than once, and while it's read.
        let _ = unsafe { self.0.Shutdown() };
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.close();
    }
}

struct Reader {
    reader: IMFSourceReader,
    size: (u32, u32),
    stride: i32,
    was_on: bool,
}

/// Two numbers that Windows keeps in one.
fn pair(both: u64) -> (u32, u32) {
    ((both >> 32) as u32, both as u32)
}

impl Reader {
    fn new(source: &IMFMediaSource) -> windows::core::Result<Self> {
        // SAFETY: plain calls, whose answers are checked, on what lives through each.
        unsafe {
            let mut about = None;
            MFCreateAttributes(&mut about, 1)?;
            if let Some(about) = &about {
                // It turns whatever the camera gives into plain points.
                about.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            }
            let reader = MFCreateSourceReaderFromMediaSource(source, about.as_ref())?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let (mut kinds, mut shapes) = (Vec::new(), Vec::new());
            while let Ok(kind) = reader.GetNativeMediaType(VIDEO, kinds.len() as u32) {
                shapes.push(shape(&kind));
                kinds.push(kind);
            }
            if let Some(best) = best(&shapes) {
                // Beside another program it stays as that one has it.
                let _ = reader.SetCurrentMediaType(VIDEO, None, &kinds[best]);
            }
            let now = reader.GetCurrentMediaType(VIDEO)?;
            let points = MFCreateMediaType()?;
            points.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            points.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            for same in [&MF_MT_FRAME_SIZE, &MF_MT_FRAME_RATE] {
                if let Ok(value) = now.GetUINT64(same) {
                    points.SetUINT64(same, value)?;
                }
            }
            reader.SetCurrentMediaType(VIDEO, None, &points)?;
            let mut made = Self {
                reader,
                size: (0, 0),
                stride: 0,
                was_on: false,
            };
            made.look()?;
            Ok(made)
        }
    }

    /// How its pictures are, from now on.
    fn look(&mut self) -> windows::core::Result<()> {
        // SAFETY: only questions.
        unsafe {
            let now = self.reader.GetCurrentMediaType(VIDEO)?;
            self.size = pair(now.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let said = now.GetUINT32(&MF_MT_DEFAULT_STRIDE);
            self.stride = match said {
                Ok(stride) => stride as i32,
                Err(_) => MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, self.size.0)?,
            };
        }
        Ok(())
    }

    /// The next one there is. False when Windows had none to give this time.
    fn read(&mut self, onto: &mut Vec<u8>) -> windows::core::Result<bool> {
        let (mut flags, mut sample) = (0, None::<IMFSample>);
        // SAFETY: the answers go to places that are ours. The bytes are there from Lock to Unlock.
        unsafe {
            self.reader
                .ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            let says = |flag: MF_SOURCE_READER_FLAG| flags & flag.0 as u32 != 0;
            if says(MF_SOURCE_READERF_ENDOFSTREAM) {
                return Err(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED.into());
            }
            if says(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
                self.look()?;
            }
            let Some(sample) = sample else { return Ok(false) };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut bytes, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut bytes, None, Some(&mut length))?;
            let from = std::slice::from_raw_parts(bytes, length as usize);
            let whole = upright(from, self.stride, self.size, onto);
            buffer.Unlock()?;
            Ok(whole)
        }
    }
}

fn shape(kind: &IMFMediaType) -> Shape {
    // SAFETY: only questions.
    let (size, rate, format) = unsafe {
        (
            kind.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0),
            kind.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0),
            kind.GetGUID(&MF_MT_SUBTYPE).unwrap_or_default(),
        )
    };
    let ((width, height), (count, each)) = (pair(size), pair(rate));
    let plain = [
        MFVideoFormat_NV12,
        MFVideoFormat_YUY2,
        MFVideoFormat_UYVY,
        MFVideoFormat_I420,
        MFVideoFormat_RGB24,
        MFVideoFormat_RGB32,
    ];
    Shape {
        width,
        height,
        fps: f64::from(count) / f64::from(each.max(1)),
        packed: !plain.contains(&format),
    }
}

impl Lens for Reader {
    fn next(&mut self, onto: &mut Vec<u8>) -> Result<(u32, u32), NoCamera> {
        loop {
            match self.read(onto) {
                Ok(true) => {
                    self.was_on = true;
                    return Ok(self.size);
                }
                Ok(false) => {}
                Err(e) => return Err(failed(&e, self.was_on)),
            }
        }
    }
}

/// My microphone, open. Letting go of it closes it, and Windows shows it in use no more.
///
/// The program has one at a time. Its sound goes through WebRTC, which takes out the echo and the noise and evens how loud
/// it is, in our copy alone: how loud the microphone is in Windows is never touched, and other programs can have it too.
pub struct Microphone {
    audio: PlatformAudio,
    now: RecordingDeviceId,
}

impl Microphone {
    /// It takes as long as Windows takes, so it's never asked on the window's thread.
    pub fn open(press: &Press<Speaks>) -> Result<Self, NotOpen> {
        if microphone::is_blocked() {
            return Err(NotOpen::Blocked);
        }
        let audio = PlatformAudio::new().map_err(|e| NotOpen::Failed(e.to_string()))?;
        let now = microphone::wanted(&audio, press.what()).ok_or(NotOpen::NoneThere)?;
        // From here on it's closed again whatever fails.
        let open = Self { audio, now };
        let failed = |e: livekit::AudioError| NotOpen::Failed(e.to_string());
        open.audio.set_recording_device(&open.now).map_err(failed)?;
        open.audio.allow_recording(true);
        open.audio.start_recording().map_err(failed)?;
        Ok(open)
    }

    /// Goes on with the one this press is for, or that Windows has now: one can be unplugged. Whether it's another one.
    pub fn follow(&mut self, press: &Press<Speaks>) -> Result<bool, NotOpen> {
        let wanted = microphone::wanted(&self.audio, press.what()).ok_or(NotOpen::NoneThere)?;
        if wanted == self.now {
            return Ok(false);
        }
        let moved = self.audio.switch_recording_device(&wanted);
        moved.map_err(|e| NotOpen::Failed(e.to_string()))?;
        self.now = wanted;
        Ok(true)
    }

    pub fn track(&self) -> LocalAudioTrack {
        LocalAudioTrack::create_audio_track(microphone::VOICE, self.audio.rtc_source())
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = self.audio.stop_recording();
        self.audio.allow_recording(false);
    }
}
