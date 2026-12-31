//! The newest picture of a window or a screen, from Windows itself, kept on the card. And my microphone, while it's open.
use crate::{
    card::{Card, For},
    microphone::{self, NotOpen},
    send::lock,
    sources::{Chosen, Source},
};
use anyhow::{Result, ensure};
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
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible},
    },
    core::{IInspectable, Interface, factory},
};
use xove_core::{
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
struct Newest {
    card: Arc<Card>,
    /// The same card, as this part of Windows wants it.
    device: IDirect3DDevice,
    picture: Mutex<Option<Picture>>,
    count: AtomicU64,
}

// SAFETY: the pictures belong to a device that protects itself, and are only reached with the lock held. Windows allows its
// own face of the device from any thread.
unsafe impl Send for Newest {}
// SAFETY: as above.
unsafe impl Sync for Newest {}

/// While this is there, the window or screen is being captured.
pub struct Capture {
    newest: Arc<Newest>,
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

impl Drop for Capture {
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
            device,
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
                return pool.Recreate(&keeper.device, format, ON_THE_WAY, now);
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
        Ok(Self {
            newest,
            session,
            pool,
            source,
            chosen,
            unplugged: Mutex::default(),
            remembered: Mutex::default(),
            hidden: AtomicU32::new(0),
        })
    }

    /// The card its pictures are on. Whatever takes them has to be of the same one.
    pub fn card(&self) -> &Arc<Card> {
        &self.newest.card
    }

    pub fn source(&self) -> Source {
        self.source
    }

    /// The number of the newest picture; 0 before the first.
    pub fn count(&self) -> u64 {
        self.newest.count.load(Ordering::Acquire)
    }

    /// What to capture to go on with the same: a screen may have another number now. None when it isn't there.
    pub fn source_now(&self) -> Option<Source> {
        self.chosen.now()
    }

    /// Whether the window was closed, or the screen unplugged; and whether it has to be captured again, as `source_now`.
    /// Asked once a second, because Windows only says it to a thread that has windows of its own. `card_settles`: it's away,
    /// or was a moment ago.
    pub fn gone(&self, card_settles: bool) -> (bool, bool) {
        if self.source.hidden() {
            return (self.hidden.fetch_add(1, Ordering::Relaxed) + 1 >= HIDDEN, false);
        }
        self.hidden.store(0, Ordering::Relaxed);
        let listed = self.chosen.listed();
        // No card takes a window with it.
        let settles = card_settles && matches!(self.source, Source::Screen(_));
        let gone = lock(&self.unplugged).is(listed, settles);
        (gone, !gone && listed == Listed::Renumbered)
    }

    /// Asked often: takes the picture of a window that was just minimised out of the card, once.
    pub fn remember(&self) -> Result<()> {
        let mut remembered = lock(&self.remembered);
        if !self.source.minimised() {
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
        let remembered = lock(&before.remembered);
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
            Self::Screen(_) => false,
        }
    }

    fn minimised(self) -> bool {
        match self {
            // SAFETY: only a question; a window that's gone is a no.
            Self::Window(window) => unsafe { IsIconic(window.handle()) }.as_bool(),
            Self::Screen(_) => false,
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
