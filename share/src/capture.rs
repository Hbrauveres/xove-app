//! The newest picture of a window or a screen, from Windows itself, kept on the card.
use crate::{
    card::{Card, For},
    sources::{Source, screens},
};
use anyhow::{Result, ensure};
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

/// A window is hidden when its program closes it and stays by the clock. For a moment, it can also be on its way elsewhere.
const HIDDEN: u32 = 3;
/// How many pictures Windows may have on the way.
const ON_THE_WAY: i32 = 3;

pub struct Picture {
    pub texture: ID3D11Texture2D,
    pub size: (u32, u32),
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

    /// Whether the window was closed, or the screen unplugged. Asked once a second.
    pub fn gone(&self) -> bool {
        if self.source.hidden() {
            return self.hidden.fetch_add(1, Ordering::Relaxed) + 1 >= HIDDEN;
        }
        self.hidden.store(0, Ordering::Relaxed);
        self.source.gone()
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
    /// Asked, because Windows only says it to a thread that has windows of its own.
    fn gone(self) -> bool {
        match self {
            // SAFETY: only a question.
            Self::Window(window) => !unsafe { IsWindow(Some(window.handle())) }.as_bool(),
            Self::Screen(screen) => !screens().iter().any(|one| one.id == screen),
        }
    }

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
