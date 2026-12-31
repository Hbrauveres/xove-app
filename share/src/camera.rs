//! My camera, while it's on. What opens one is behind `Cameras`, so the tests have one of their own: Windows' is in
//! `capture.rs`, with everything else that captures.
use crate::{
    Shown,
    capture::Newest,
    send::lock,
    sources::{CameraId, Source},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};
use xove_core::{camera::NoCamera, press::Press};

/// How long one may take to give its first picture. Some need two or three seconds to wake up.
const FIRST: Duration = Duration::from_secs(5);
/// One that was on and gives nothing for this long isn't coming back by itself.
const SILENT: Duration = Duration::from_secs(10);
/// How often whoever waits for the first one asks whether it's still wanted.
const ASKS: Duration = Duration::from_millis(20);

/// A camera there is on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub id: CameraId,
    pub name: String,
}

/// Which one, when the one that's asked for isn't there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Else {
    /// The PC's first: the person wants a camera, and that one was from another time.
    First,
    /// None: they chose it just now.
    No,
}

/// The right to open one camera, once. Only a press gives it.
pub struct Allowed(CameraId);

impl Allowed {
    /// None when something else was pressed for.
    pub(crate) fn by(press: &Press<Shown>) -> Option<Self> {
        match press.what().source {
            Source::Camera(id) => Some(Self(id)),
            Source::Window(_) | Source::Screen(_) => None,
        }
    }

    pub fn camera(&self) -> CameraId {
        self.0
    }
}

/// The cameras of a PC.
pub trait Cameras: Send + Sync {
    /// It opens none of them, so no light goes on.
    fn list(&self) -> Result<Vec<Camera>, NoCamera>;

    /// It waits, and what it opened is closed when it fails.
    fn open(&self, allowed: Allowed, or: Else) -> Result<Opened, NoCamera>;
}

/// One that's open, on the thread that takes its pictures.
pub struct Opened {
    pub id: CameraId,
    pub lens: Box<dyn Lens>,
    pub lid: Box<dyn Lid>,
}

pub trait Lens {
    /// Waits for the next picture, and puts it in `onto`: blue, green, red and 255 for each point, from the top. After an
    /// error there are no more.
    fn next(&mut self, onto: &mut Vec<u8>) -> Result<(u32, u32), NoCamera>;
}

pub trait Lid: Send {
    /// Closes the camera, from any thread, also while `next` waits: its light goes off now.
    fn close(&self);
}

/// While this is there, the camera is on.
pub struct Eye {
    id: CameraId,
    inside: Arc<Inside>,
}

struct Inside {
    closed: AtomicBool,
    lid: Mutex<Option<Box<dyn Lid>>>,
    seen: Mutex<Seen>,
    over: Mutex<Option<NoCamera>>,
}

struct Seen {
    /// The newest one, in the computer's own memory: the card may go meanwhile, and the camera stays on.
    bytes: Vec<u8>,
    size: (u32, u32),
    at: Instant,
    onto: Option<Arc<Newest>>,
}

impl Eye {
    /// Opens that camera, and waits for its first picture, for as long as `wanted`. Whatever goes wrong,
    /// nothing stays open.
    pub fn open(
        allowed: Allowed,
        cameras: Arc<dyn Cameras>,
        or: Else,
        wanted: impl Fn() -> bool,
    ) -> Result<Arc<Self>, NoCamera> {
        let inside = Arc::new(Inside {
            closed: AtomicBool::new(false),
            lid: Mutex::default(),
            seen: Mutex::new(Seen {
                bytes: Vec::new(),
                size: (0, 0),
                at: Instant::now(),
                onto: None,
            }),
            over: Mutex::default(),
        });
        // Closes it on every way out of here but the last.
        let mut eye = Self {
            id: allowed.camera(),
            inside: inside.clone(),
        };
        let (tell, told) = channel();
        std::thread::Builder::new()
            .name("camera".into())
            .spawn(move || {
                let first = |id| {
                    // Whoever asked may have stopped waiting.
                    let _ = tell.send(id);
                };
                if let Err(why) = inside.run(&*cameras, allowed, or, first) {
                    lock(&inside.over).get_or_insert(why);
                }
                inside.close();
            })
            .map_err(|e| NoCamera::Failed(e.to_string()))?;
        let begin = Instant::now();
        loop {
            match told.recv_timeout(ASKS) {
                Ok(id) => {
                    eye.id = id;
                    return Ok(Arc::new(eye));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let why = lock(&eye.inside.over).clone();
                    return Err(why.unwrap_or_else(|| NoCamera::Failed("it was closed".into())));
                }
                Err(RecvTimeoutError::Timeout) if !wanted() => {
                    return Err(NoCamera::Failed("it isn't wanted any more".into()));
                }
                Err(RecvTimeoutError::Timeout) if begin.elapsed() > FIRST => {
                    return Err(NoCamera::Failed(format!("no picture in {} s", FIRST.as_secs())));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    pub fn id(&self) -> CameraId {
        self.id
    }

    /// It gives no more, from now on: its light goes off.
    pub fn close(&self) {
        self.inside.close();
    }

    /// Why it gives no more by itself. Asked once a second.
    pub fn over(&self) -> Option<NoCamera> {
        let silent = lock(&self.inside.seen).at.elapsed() > SILENT;
        let why = lock(&self.inside.over).clone();
        why.or_else(|| silent.then(|| NoCamera::Failed(format!("no picture for {} s", SILENT.as_secs()))))
    }

    /// Its pictures go here from now on, the one there is first.
    pub(crate) fn goes_onto(&self, newest: Arc<Newest>) -> anyhow::Result<()> {
        let mut seen = lock(&self.inside.seen);
        newest.put(&seen.bytes, seen.size)?;
        seen.onto = Some(newest);
        Ok(())
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        self.close();
    }
}

impl Inside {
    fn run(
        &self,
        cameras: &dyn Cameras,
        allowed: Allowed,
        or: Else,
        first: impl FnOnce(CameraId),
    ) -> Result<(), NoCamera> {
        let Opened { id, mut lens, lid } = cameras.open(allowed, or)?;
        *lock(&self.lid) = Some(lid);
        let (mut first, mut bytes) = (Some(first), Vec::new());
        // Asked after its lid is there: closed before that, it's closed by whoever called this.
        while !self.closed.load(Ordering::Acquire) {
            let size = lens.next(&mut bytes)?;
            if self.closed.load(Ordering::Acquire) {
                break;
            }
            let mut seen = lock(&self.seen);
            std::mem::swap(&mut seen.bytes, &mut bytes);
            (seen.size, seen.at) = (size, Instant::now());
            if let Some(onto) = &seen.onto {
                // A card that's gone refuses it. The next one gets it from here.
                let _ = onto.put(&seen.bytes, size);
            }
            drop(seen);
            if let Some(first) = first.take() {
                first(id);
            }
        }
        Ok(())
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        // Not while the lock is held: closing one can take a moment.
        let lid = lock(&self.lid).take();
        if let Some(lid) = lid {
            lid.close();
        }
    }
}
