//! What I share, small, for my own window: from this part's side of the graphics card to the window's, without ever
//! leaving the card.
use crate::{
    capture::Picture,
    card::{Card, Scaler},
    send::{Common, lock},
};
use anyhow::{Context, Result, ensure};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, GENERIC_ALL, HANDLE},
        Graphics::{
            Direct3D11::*,
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIDevice, IDXGIResource1,
            },
        },
    },
    core::Interface,
};

/// 30 a second: it's to see what I share, not to watch it.
const PACE: Duration = Duration::from_millis(33);
/// A still picture goes again this often, for a window that let go of the one before.
const AGAIN: Duration = Duration::from_secs(1);
/// Pictures that go round: one is shown, one waits to be, and the card may still be reading another.
const ROUND: usize = 4;

/// Where my window wants it.
pub struct Place {
    /// The device its pictures have to be on. It has to be of the card that captures.
    pub device: ID3D11Device,
    /// Never bigger than this.
    pub most: (u32, u32),
}

/// One picture, on the window's device. Nothing is drawn over it while this is held, nor until the card has read it, once
/// `is_read` was called.
pub struct Mirrored {
    pub texture: ID3D11Texture2D,
    pub size: (u32, u32),
    /// It's whole once this counter, on the window's device, reaches this.
    pub made: ID3D11Fence,
    pub count: u64,
    reads: Arc<Reads>,
    held: Held,
}

/// Whoever has a picture has this too. It says which of the window's reads was the last one of it.
type Held = Arc<AtomicU64>;

/// What the window's device has read. Letting go of a picture says nothing of the card: it may still be reading it.
struct Reads {
    done: ID3D11Fence,
    asked: AtomicU64,
}

impl Reads {
    fn new(there: &ID3D11Device5) -> Result<Self> {
        let mut done = None::<ID3D11Fence>;
        // SAFETY: the place is ours, and the answer is checked.
        unsafe { there.CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut done)? };
        Ok(Self {
            done: done.context("no counter")?,
            asked: AtomicU64::new(0),
        })
    }

    /// The first one from `next` on that nobody holds and that the card has read. It's asked and never waited for: the
    /// card would hold up what the others see too, which is made on the same side.
    fn free<'a>(&self, slots: impl Iterator<Item = &'a mut Held>, next: usize) -> Option<usize> {
        // SAFETY: only a question.
        let done = unsafe { self.done.GetCompletedValue() };
        let mut free: Vec<bool> = slots
            .map(|held| Arc::get_mut(held).is_some_and(|last| *last.get_mut() <= done))
            .collect();
        free.rotate_left(next);
        let step = free.iter().position(|free| *free)?;
        Some((next + step) % free.len())
    }
}

impl Mirrored {
    /// The last thing after drawing from it, with the context it was drawn with. The card is told at the next flush.
    pub fn is_read(&self, with: &ID3D11DeviceContext4) -> windows::core::Result<()> {
        let read = self.reads.asked.fetch_add(1, Ordering::Relaxed) + 1;
        self.held.store(read, Ordering::Release);
        // SAFETY: the counter is of this context's device, and only goes up.
        unsafe { with.Signal(&self.reads.done, read) }
    }
}

// SAFETY: its device is protected for more than one thread: `run` asks for that before it makes any.
unsafe impl Send for Mirrored {}

struct Slot {
    written: ID3D11Texture2D,
    seen: ID3D11Texture2D,
    held: Held,
}

struct Round {
    card: Arc<Card>,
    place: ID3D11Device,
    from: (u32, u32),
    size: (u32, u32),
    scaler: Scaler,
    slots: Vec<Slot>,
    next: usize,
    made: ID3D11Fence,
    awaited: ID3D11Fence,
    count: u64,
    reads: Arc<Reads>,
}

/// Until the share ends. While `wanted` says nothing it does nothing.
pub fn run(common: &Common, wanted: impl Fn() -> Option<Place>, show: impl Fn(Result<Mirrored>)) {
    let mut round: Option<Round> = None;
    let mut last: Option<(u64, Instant)> = None;
    let mut refused: Option<(ID3D11Device, Arc<Card>)> = None;
    while !common.stop.load(Ordering::Acquire) && lock(&common.ended).is_none() {
        std::thread::sleep(PACE);
        let Some(place) = wanted() else {
            (round, last) = (None, None);
            continue;
        };
        let capture = lock(&common.capture).clone();
        let card = capture.card();
        if refused
            .as_ref()
            .is_some_and(|(there, from)| *there == place.device && Arc::ptr_eq(from, card))
        {
            continue;
        }
        let count = capture.count();
        if last.is_some_and(|(before, at)| before == count && at.elapsed() < AGAIN) {
            continue;
        }
        let made = {
            let picture = capture.picture();
            let Some(picture) = picture.as_ref() else { continue };
            draw(card, &place, picture, &mut round)
        };
        last = Some((count, Instant::now()));
        match made {
            Ok(Some(made)) => show(Ok(made)),
            // The window still holds all of them, or the card still reads them.
            Ok(None) => {}
            // It comes back with another card, or the share ends.
            Err(_) if card.lost().is_some() => round = None,
            Err(e) => {
                (round, refused) = (None, Some((place.device, card.clone())));
                show(Err(e));
            }
        }
    }
}

fn draw(
    card: &Arc<Card>,
    place: &Place,
    picture: &Picture,
    round: &mut Option<Round>,
) -> Result<Option<Mirrored>> {
    let size = inside(picture.size, place.most);
    let fits = |round: &Round| {
        (round.from, round.size) == (picture.size, size)
            && round.place == place.device
            && Arc::ptr_eq(&round.card, card)
    };
    if !round.as_ref().is_some_and(fits) {
        *round = Some(Round::new(card, place, picture.size, size)?);
    }
    let round = round.as_mut().context("nowhere to draw")?;
    let held = round.slots.iter_mut().map(|slot| &mut slot.held);
    let Some(at) = round.reads.free(held, round.next) else {
        return Ok(None);
    };
    round.next = (at + 1) % ROUND;
    let slot = &round.slots[at];
    round.scaler.draw(&picture.texture, &slot.written)?;
    round.count += 1;
    // SAFETY: the counter is of this device, and only goes up. Without the flush the card could keep it for later.
    unsafe {
        let context: ID3D11DeviceContext4 = card.context.cast()?;
        context.Signal(&round.made, round.count)?;
        context.Flush();
    }
    Ok(Some(Mirrored {
        texture: slot.seen.clone(),
        size,
        made: round.awaited.clone(),
        count: round.count,
        reads: round.reads.clone(),
        held: slot.held.clone(),
    }))
}

impl Round {
    fn new(card: &Arc<Card>, place: &Place, from: (u32, u32), size: (u32, u32)) -> Result<Self> {
        // SAFETY: plain questions and calls, whose answers are checked. Each handle is closed once the other side has it.
        unsafe {
            let theirs = place
                .device
                .cast::<IDXGIDevice>()?
                .GetAdapter()?
                .GetDesc()?
                .AdapterLuid;
            ensure!(
                theirs == card.luid,
                "the window is drawn by another graphics card"
            );
            let _ = place
                .device
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let (mut made, mut awaited) = (None::<ID3D11Fence>, None::<ID3D11Fence>);
            card.device
                .cast::<ID3D11Device5>()?
                .CreateFence(0, D3D11_FENCE_FLAG_SHARED, &mut made)?;
            let made = made.context("no counter")?;
            let there: ID3D11Device5 = place.device.cast()?;
            let handle = made.CreateSharedHandle(None, GENERIC_ALL.0, None)?;
            let opened = there.OpenSharedFence(handle, &mut awaited);
            let _ = CloseHandle(handle);
            opened?;
            Ok(Self {
                card: card.clone(),
                place: place.device.clone(),
                from,
                size,
                scaler: Scaler::new(card, from, size, false)?,
                slots: (0..ROUND)
                    .map(|_| Slot::new(card, &there, size))
                    .collect::<Result<_>>()?,
                next: 0,
                made,
                awaited: awaited.context("no counter")?,
                count: 0,
                reads: Arc::new(Reads::new(&there)?),
            })
        }
    }
}

impl Slot {
    fn new(card: &Card, there: &ID3D11Device5, (width, height): (u32, u32)) -> Result<Self> {
        let about = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE).0 as u32,
        };
        let mut written = None;
        // SAFETY: `about` is whole and lives through the call; the handle is closed once the other side has it.
        unsafe {
            card.device.CreateTexture2D(&about, None, Some(&mut written))?;
            let written: ID3D11Texture2D = written.context("no picture to draw on")?;
            let access = DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE;
            let handle: HANDLE = written
                .cast::<IDXGIResource1>()?
                .CreateSharedHandle(None, access.0, None)?;
            let seen = there.OpenSharedResource1::<ID3D11Texture2D>(handle);
            let _ = CloseHandle(handle);
            Ok(Self {
                written,
                seen: seen?,
                held: Held::default(),
            })
        }
    }
}

/// As big as fits, in its own shape, and never bigger than it is.
fn inside(from: (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let part = (f64::from(most.0) / f64::from(from.0)).min(f64::from(most.1) / f64::from(from.1));
    let side = |side: u32| ((f64::from(side) * part.min(1.0)).round() as u32).max(2);
    (side(from.0), side(from.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{Foundation::HMODULE, Graphics::Direct3D::D3D_DRIVER_TYPE_WARP};

    #[test]
    fn it_keeps_its_shape_and_never_grows() {
        assert_eq!(inside((2560, 1440), (1280, 720)), (1280, 720));
        assert_eq!(inside((1080, 1920), (1280, 720)), (405, 720));
        assert_eq!(inside((480, 270), (1280, 720)), (480, 270));
        assert_eq!(inside((5000, 3), (480, 270)), (480, 2));
    }

    /// Windows' own drawing, by the processor.
    fn by_processor() -> (ID3D11Device5, ID3D11DeviceContext4) {
        let (mut device, mut context) = (None, None);
        // SAFETY: plain calls, whose answers are checked.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .unwrap();
            let device: ID3D11Device = device.unwrap();
            let _ = device
                .cast::<ID3D11Multithread>()
                .unwrap()
                .SetMultithreadProtected(true);
            (device.cast().unwrap(), context.unwrap().cast().unwrap())
        }
    }

    #[test]
    fn a_picture_the_window_let_go_of_is_free_only_once_the_card_has_read_it() {
        let ((there, context), (other, others)) = (by_processor(), by_processor());
        let about = D3D11_TEXTURE2D_DESC {
            Width: 16,
            Height: 16,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let (mut texture, mut opens, mut gate) = (None, None::<ID3D11Fence>, None::<ID3D11Fence>);
        // SAFETY: plain calls, whose answers are checked. The handle is closed once the other side has it.
        unsafe {
            there.CreateTexture2D(&about, None, Some(&mut texture)).unwrap();
            other.CreateFence(0, D3D11_FENCE_FLAG_SHARED, &mut opens).unwrap();
            let handle = opens
                .as_ref()
                .unwrap()
                .CreateSharedHandle(None, GENERIC_ALL.0, None)
                .unwrap();
            there.OpenSharedFence(handle, &mut gate).unwrap();
            CloseHandle(handle).unwrap();
        }
        let (texture, opens, gate) = (texture.unwrap(), opens.unwrap(), gate.unwrap());
        let reads = Arc::new(Reads::new(&there).unwrap());
        let mut slots: Vec<Held> = (0..3).map(|_| Held::default()).collect();
        let given = |held: &Held| Mirrored {
            texture: texture.clone(),
            size: (16, 16),
            made: gate.clone(),
            count: 1,
            reads: reads.clone(),
            held: held.clone(),
        };

        let (first, second) = (given(&slots[0]), given(&slots[1]));
        assert_eq!(reads.free(slots.iter_mut(), 0), Some(2), "the window has them");
        // The card is busy with something before it, and the window has another picture already.
        // SAFETY: the counters are of these contexts' devices.
        unsafe { context.Wait(&gate, 1).unwrap() };
        first.is_read(&context).unwrap();
        drop(first);
        // SAFETY: a plain call.
        unsafe { context.Flush() };
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            reads.free(slots.iter_mut(), 0),
            Some(2),
            "the card still reads it"
        );
        // One that was never drawn from is free at once.
        drop(second);
        assert_eq!(reads.free(slots.iter_mut(), 0), Some(1));

        // SAFETY: as above.
        unsafe {
            others.Signal(&opens, 1).unwrap();
            others.Flush();
        }
        let until = Instant::now() + Duration::from_secs(5);
        while reads.free(slots.iter_mut(), 0) != Some(0) {
            assert!(Instant::now() < until, "it was never free again");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(reads.free(slots.iter_mut(), 2), Some(2), "they go round");
    }
}
