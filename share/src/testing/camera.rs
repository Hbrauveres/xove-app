//! A PC's cameras that were made up: no real one is ever opened, or even listed.
use super::window::{BITS, CORNERS, GREY};
use crate::{
    CameraId,
    camera::{Allowed, Camera, Cameras, Else, Lens, Lid, Opened},
    send::lock,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
    time::Duration,
};
use xove_core::camera::NoCamera;

/// The size of their pictures.
pub const SEEN: (u32, u32) = (480, 270);

#[derive(Default)]
pub struct MadeUp {
    pub there: Mutex<Vec<Camera>>,
    /// What the next ones that are opened say instead of giving a picture.
    pub refuses: Mutex<Option<NoCamera>>,
    /// They open and never give a picture.
    pub silent: Mutex<bool>,
    /// What the ones that are on say from now on.
    pub breaks: Arc<Mutex<Option<NoCamera>>>,
    on: Arc<AtomicU32>,
    opened: AtomicU32,
}

impl MadeUp {
    /// These are there, numbered from 1.
    pub fn with(names: &[&str]) -> Arc<Self> {
        let made = Self::default();
        made.has(names);
        Arc::new(made)
    }

    pub fn has(&self, names: &[&str]) {
        let one = |(at, name): (usize, &&str)| Camera {
            id: CameraId(at as u64 + 1),
            name: (*name).to_owned(),
        };
        *lock(&self.there) = names.iter().enumerate().map(one).collect();
    }

    /// How many have their light on.
    pub fn on(&self) -> u32 {
        self.on.load(SeqCst)
    }

    /// How many times one was opened.
    pub fn opened(&self) -> u32 {
        self.opened.load(SeqCst)
    }
}

impl Cameras for MadeUp {
    fn list(&self) -> Result<Vec<Camera>, NoCamera> {
        Ok(lock(&self.there).clone())
    }

    fn open(&self, allowed: Allowed, or: Else) -> Result<Opened, NoCamera> {
        self.opened.fetch_add(1, SeqCst);
        let there = lock(&self.there);
        let asked = there.iter().find(|one| one.id == allowed.camera());
        let found = asked.or_else(|| there.first().filter(|_| or == Else::First));
        let found = found.ok_or(NoCamera::None)?;
        self.on.fetch_add(1, SeqCst);
        // From here on its light is on, so a refusal has to close it.
        let light = Arc::new(Light {
            on: self.on.clone(),
            closed: Mutex::new(false),
        });
        if let Some(why) = lock(&self.refuses).clone() {
            light.close();
            return Err(why);
        }
        Ok(Opened {
            id: found.id,
            lens: Box::new(Pictures {
                light: light.clone(),
                breaks: self.breaks.clone(),
                silent: *lock(&self.silent),
                number: 0,
            }),
            lid: Box::new(light),
        })
    }
}

struct Light {
    on: Arc<AtomicU32>,
    closed: Mutex<bool>,
}

impl Light {
    fn close(&self) {
        let mut closed = lock(&self.closed);
        if !std::mem::replace(&mut *closed, true) {
            self.on.fetch_sub(1, SeqCst);
        }
    }
}

impl Lid for Arc<Light> {
    fn close(&self) {
        Light::close(self);
    }
}

struct Pictures {
    light: Arc<Light>,
    breaks: Arc<Mutex<Option<NoCamera>>>,
    silent: bool,
    number: u32,
}

impl Lens for Pictures {
    fn next(&mut self, onto: &mut Vec<u8>) -> Result<(u32, u32), NoCamera> {
        loop {
            // As often as a real one.
            std::thread::sleep(Duration::from_millis(33));
            if *lock(&self.light.closed) {
                return Err(NoCamera::Failed("it was closed".into()));
            }
            if let Some(why) = lock(&self.breaks).clone() {
                return Err(why);
            }
            if !self.silent {
                break;
            }
        }
        self.number += 1;
        paint(self.number, onto);
        Ok(SEEN)
    }
}

/// The same picture as the tests' window has: a colour in each corner, and its number in the middle.
fn paint(number: u32, onto: &mut Vec<u8>) {
    let (width, height) = SEEN;
    let side = width / BITS;
    onto.clear();
    for y in 0..height {
        for x in 0..width {
            let [red, green, blue] = if !(height * 2 / 5..height * 3 / 5).contains(&y) {
                CORNERS[(x / (width / 2) + y / (height / 2) * 2) as usize]
            } else if x / side >= BITS {
                GREY
            } else if number >> (x / side) & 1 == 1 {
                [255; 3]
            } else {
                [0; 3]
            };
            onto.extend_from_slice(&[blue, green, red, 255]);
        }
    }
}
