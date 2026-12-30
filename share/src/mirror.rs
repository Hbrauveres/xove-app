//! What I share, small, for my own window: from this part's side of the graphics card to the window's, without ever
//! leaving the card.
use crate::{
    capture::Picture,
    card::{Card, Scaler},
    send::{Common, lock},
};
use anyhow::{Context, Result, ensure};
use std::{
    sync::{Arc, atomic::Ordering},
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

/// One picture, on the window's device. Nothing is drawn over it while this is held.
pub struct Mirrored {
    pub texture: ID3D11Texture2D,
    pub size: (u32, u32),
    /// It's whole once this counter, on the window's device, reaches this.
    pub made: ID3D11Fence,
    pub count: u64,
    _held: Arc<()>,
}

// SAFETY: its device is protected for more than one thread: `run` asks for that before it makes any.
unsafe impl Send for Mirrored {}

struct Slot {
    written: ID3D11Texture2D,
    seen: ID3D11Texture2D,
    held: Arc<()>,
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
            // The window still holds all of them.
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
    let free = (0..ROUND)
        .map(|step| (round.next + step) % ROUND)
        .find(|at| Arc::strong_count(&round.slots[*at].held) == 1);
    let Some(at) = free else { return Ok(None) };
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
        _held: slot.held.clone(),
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
                held: Arc::new(()),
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

    #[test]
    fn it_keeps_its_shape_and_never_grows() {
        assert_eq!(inside((2560, 1440), (1280, 720)), (1280, 720));
        assert_eq!(inside((1080, 1920), (1280, 720)), (405, 720));
        assert_eq!(inside((480, 270), (1280, 720)), (480, 270));
        assert_eq!(inside((5000, 3), (480, 270)), (480, 2));
    }
}
