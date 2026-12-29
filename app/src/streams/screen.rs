//! The window's side: takes each stream's newest picture, brings it to the size of each place it's shown in, with the
//! light around it, and gives it to the window. It all happens on the window's thread, and takes a fraction of a
//! millisecond: the work itself is the graphics card's.
use super::{
    card::{Bridge, Card, Round},
    decoder::{Picture, What, coloured},
    feed::Feeds,
};
use slint::{Image, Timer, TimerMode, wgpu_30::wgpu};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::AcqRel},
    },
    time::{Duration, Instant},
};
use xove_core::{tiles, view::Which};
use xove_design::{Contours, Lights, Lit};

/// The small ones wait this long for each other: every one that comes alone would draw the window once more.
const TOGETHER: Duration = Duration::from_millis(25);
/// The light follows the pictures this often at most, and hardly moves when Windows shows no animations.
const LIGHTS: Duration = Duration::from_millis(16);
const STILL_LIGHTS: Duration = Duration::from_millis(500);
/// With no new picture the light goes on this often, for this long.
const SETTLES: Duration = Duration::from_millis(33);
const SETTLED: Duration = Duration::from_millis(600);
/// Without a graphics card a picture is made by the processor, this often at most.
const BY_PROCESSOR: Duration = Duration::from_millis(33);

/// One place where a stream is shown. The one on the stage has its preview too.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub which: Which,
    pub big: bool,
}

/// How a place wants its stream.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// The room it has, in the screen's points: the picture is the biggest one that fits.
    pub room: [u32; 2],
    pub lit: bool,
}

/// What's new for a place.
pub struct New {
    pub picture: Image,
    /// As it's sent, for its shape.
    pub size: [u32; 2],
    pub light: Option<Image>,
}

#[derive(Default)]
struct Place {
    shown: Shown,
    /// Where its pictures go round on the card, and its light.
    round: Option<Round>,
    lit: Option<Lit>,
    lit_at: Option<Instant>,
    /// What it shows, and since when: with no other picture, its light still goes the rest of the way.
    last: Option<(wgpu::Texture, Instant)>,
}

struct Drawing {
    bridge: Bridge,
    lights: Lights,
    contours: Contours,
}

type Show = Box<dyn Fn(&Spot, New)>;
type Again = Box<dyn Fn()>;

#[derive(Clone)]
pub struct Screen(Rc<Inner>);

struct Inner {
    feeds: Feeds,
    drawing: RefCell<Option<Drawing>>,
    places: RefCell<HashMap<Spot, Place>>,
    /// The picture each stream shows now: a place that changes its size needs it again.
    now: RefCell<HashMap<Which, Picture>>,
    show: RefCell<Option<Show>>,
    again: RefCell<Option<Again>>,
    settles: Timer,
    /// Someone has said that there are new pictures, and nobody has looked yet.
    asked: Arc<AtomicBool>,
    drew: Cell<Option<Instant>>,
    waits: Cell<bool>,
    still: Cell<bool>,
}

thread_local! {
    /// The threads that decode can only ask for something that's told by its name.
    static OPEN: RefCell<Option<Screen>> = const { RefCell::new(None) };
}

impl Screen {
    pub fn new(feeds: &Feeds) -> Self {
        let this = Self(Rc::new(Inner {
            feeds: feeds.clone(),
            drawing: RefCell::default(),
            places: RefCell::default(),
            now: RefCell::default(),
            show: RefCell::default(),
            again: RefCell::default(),
            settles: Timer::default(),
            asked: Arc::default(),
            drew: Cell::default(),
            waits: Cell::default(),
            still: Cell::default(),
        }));
        OPEN.set(Some(this.clone()));
        let asked = this.0.asked.clone();
        feeds.on_picture(move |_| {
            if !asked.swap(true, AcqRel) {
                let _ = slint::invoke_from_event_loop(|| {
                    if let Some(screen) = OPEN.with_borrow(Clone::clone) {
                        screen.0.asked.store(false, std::sync::atomic::Ordering::Release);
                        screen.look();
                    }
                });
            }
        });
        this
    }

    /// `again` draws the window once more: only the light changed, and Slint can't see that.
    pub fn on_show(&self, show: impl Fn(&Spot, New) + 'static, again: impl Fn() + 'static) {
        *self.0.show.borrow_mut() = Some(Box::new(show));
        *self.0.again.borrow_mut() = Some(Box::new(again));
    }

    /// The card that draws the window. The decoders use the same one.
    pub fn draw_on(&self, card: Option<(&wgpu::Device, &wgpu::Queue)>) {
        let made = card.and_then(|(device, queue)| {
            let made = Card::of(device).and_then(|card| Bridge::new(card, device));
            let bridge = made
                .inspect_err(|error| eprintln!("The graphics card can't decode videos: {error}"))
                .ok()?;
            Some(Drawing {
                bridge,
                lights: Lights::new(device, queue),
                contours: Contours::new(device, queue),
            })
        });
        self.0
            .feeds
            .draw_on(made.as_ref().map(|made| made.bridge.card().clone()));
        for place in self.0.places.borrow_mut().values_mut() {
            (place.round, place.lit, place.last) = (None, None, None);
        }
        self.0.now.borrow_mut().clear();
        *self.0.drawing.borrow_mut() = made;
    }

    /// How big a stream's pictures come.
    pub fn size(&self, which: &Which) -> Option<[u32; 2]> {
        self.0.feeds.size(which)
    }

    pub fn keep_still(&self, still: bool) {
        self.0.still.set(still);
    }

    /// The lines behind an empty stage, after this long. An image only when it's another one; without a graphics card,
    /// never. With no size nobody sees them.
    pub fn contours(&self, size: Option<[u32; 2]>, scale: f32, after: Duration) -> Option<Image> {
        let mut drawing = self.0.drawing.borrow_mut();
        let contours = &mut drawing.as_mut()?.contours;
        let Some(size) = size else {
            contours.forget();
            return None;
        };
        contours.draw(size, scale, after)
    }

    /// Where streams are shown now, and how big. A place that isn't here any more lets go of what it had.
    pub fn wants(&self, wanted: &[(Spot, Shown)]) {
        let changed: Vec<Spot> = {
            let mut places = self.0.places.borrow_mut();
            places.retain(|spot, _| wanted.iter().any(|(one, _)| one == spot));
            let mut changed = Vec::new();
            for (spot, shown) in wanted {
                let place = places.entry(spot.clone()).or_default();
                if place.shown != *shown {
                    place.shown = *shown;
                    changed.push(spot.clone());
                }
            }
            changed
        };
        let spots = wanted.iter().map(|(spot, _)| spot.clone());
        self.0.feeds.are_shown(spots.collect());
        let mut now = self.0.now.borrow_mut();
        now.retain(|which, _| wanted.iter().any(|(spot, _)| spot.which == *which));
        self.draw(&now, &changed);
    }

    /// Takes what's new, once the small ones have waited for each other.
    fn look(&self) {
        let this = &self.0;
        let at = Instant::now();
        let since = this.drew.get().map_or(Duration::MAX, |drew| at - drew);
        let on_card = this.drawing.borrow().is_some();
        let wait = {
            let places = this.places.borrow();
            let first = places.keys().filter(|spot| spot.big);
            let new = first.clone().any(|spot| this.feeds.has_new(&spot.which));
            match (on_card, new) {
                (true, true) => Duration::ZERO,
                (true, false) => TOGETHER.saturating_sub(since),
                (false, _) => BY_PROCESSOR.saturating_sub(since),
            }
        };
        if !wait.is_zero() {
            if !this.waits.replace(true) {
                let again = self.clone();
                Timer::single_shot(wait, move || {
                    again.0.waits.set(false);
                    again.look();
                });
            }
            return;
        }
        let spots: Vec<Spot> = this.places.borrow().keys().cloned().collect();
        let mut now = this.now.borrow_mut();
        let mut new = Vec::new();
        for spot in &spots {
            if let Some(picture) = this.feeds.take(&spot.which) {
                now.insert(spot.which.clone(), picture);
                new.push(spot.which.clone());
            }
        }
        if new.is_empty() {
            return;
        }
        this.drew.set(Some(at));
        let spots: Vec<Spot> = spots
            .into_iter()
            .filter(|spot| new.contains(&spot.which))
            .collect();
        self.draw(&now, &spots);
    }

    fn draw(&self, now: &HashMap<Which, Picture>, spots: &[Spot]) {
        let this = &self.0;
        let mut drawing = this.drawing.borrow_mut();
        let mut places = this.places.borrow_mut();
        let mut made = Vec::new();
        for spot in spots {
            let (Some(place), Some(picture)) = (places.get_mut(spot), now.get(&spot.which)) else {
                continue;
            };
            let to = inside(picture.size, place.shown.room);
            match (&picture.what, &mut *drawing) {
                (what @ (What::OnCard(_) | What::Mine(_)), Some(drawing)) => {
                    let Some(piece) = what.piece() else { continue };
                    match drawing.bridge.bring(piece, picture.size, to, &mut place.round) {
                        Ok(texture) => made.push((spot, picture.size, Made::OnCard(texture))),
                        Err(error) => eprintln!("A picture didn't get to the window: {error}"),
                    }
                }
                // The card it was on is gone. The next one comes on the new one.
                (What::OnCard(_) | What::Mine(_), None) => {}
                (What::InMemory { bytes, stride, rows }, _) => {
                    let small = coloured(bytes, *stride, *rows, picture.size, to);
                    made.push((spot, picture.size, Made::InMemory(Image::from_rgba8(small))));
                }
            }
        }
        if let Some(drawing) = &mut *drawing {
            let on_card = made.iter().any(|(_, _, one)| matches!(one, Made::OnCard(_)));
            if on_card && let Err(error) = drawing.bridge.hand_over() {
                eprintln!("The window can't wait for the pictures: {error}");
                return;
            }
            let sizes: Vec<_> = now.values().map(|picture| picture.size).collect();
            drawing.bridge.keep(&sizes);
        }
        let at = Instant::now();
        let mut new = Vec::new();
        for (spot, size, one) in made {
            let Some(place) = places.get_mut(spot) else {
                continue;
            };
            let (picture, light) = match one {
                Made::InMemory(picture) => (Ok(picture), None),
                Made::OnCard(texture) => {
                    let still = this.still.get();
                    let often = if still { STILL_LIGHTS } else { LIGHTS };
                    let since = place.lit_at.map_or(Duration::MAX, |last| at - last);
                    let light = match &*drawing {
                        Some(drawing) if place.shown.lit && since >= often => {
                            place.lit_at = Some(at);
                            place.last = Some((texture.clone(), at));
                            drawing.lights.draw(&mut place.lit, &texture, since, still)
                        }
                        _ => None,
                    };
                    (Image::try_from(texture), light)
                }
            };
            if let Ok(picture) = picture {
                new.push((spot, New { picture, size, light }));
            }
        }
        let lit = places
            .values()
            .any(|place| place.shown.lit && place.last.is_some());
        // The window can ask for something while it's being told.
        drop((drawing, places));
        if lit && !this.settles.running() {
            let after = self.clone();
            let settle = move || after.settle();
            this.settles.start(TimerMode::Repeated, SETTLES, settle);
        }
        if let Some(show) = &*this.show.borrow() {
            for (spot, new) in new {
                show(spot, new);
            }
        }
    }

    /// The light of a picture that stands still, until it's all there.
    fn settle(&self) {
        let this = &self.0;
        let at = Instant::now();
        let still = this.still.get();
        let (mut goes_on, mut drew) = (false, false);
        {
            let drawing = this.drawing.borrow();
            let mut places = this.places.borrow_mut();
            for place in places.values_mut() {
                let (Some(drawing), Some((texture, came))) = (&*drawing, &place.last) else {
                    continue;
                };
                if !place.shown.lit || at - *came > SETTLED {
                    place.last = None;
                    continue;
                }
                goes_on = true;
                let since = place.lit_at.map_or(SETTLES, |last| at - last);
                if since >= if still { STILL_LIGHTS } else { SETTLES } {
                    drawing.lights.draw(&mut place.lit, texture, since, still);
                    place.lit_at = Some(at);
                    drew = true;
                }
            }
        }
        if !goes_on {
            this.settles.stop();
        }
        if drew && let Some(again) = &*this.again.borrow() {
            again();
        }
    }
}

enum Made {
    OnCard(wgpu::Texture),
    InMemory(Image),
}

/// The biggest picture of this shape inside that room. It's never bigger than it came: the window makes it bigger, and
/// that costs nothing.
fn inside(size: [u32; 2], room: [u32; 2]) -> [u32; 2] {
    let shape = size[0] as f32 / size[1] as f32;
    let fits = tiles::fit(room.map(|side| side as f32), shape);
    [0, 1].map(|side| (fits[side].round() as u32).clamp(1, size[side].max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_as_big_as_its_place_and_keeps_its_shape() {
        assert_eq!(inside([1920, 1080], [1536, 864]), [1536, 864]);
        assert_eq!(inside([1920, 1080], [1000, 1000]), [1000, 563]);
        assert_eq!(inside([1080, 1920], [1536, 864]), [486, 864]);
        assert_eq!(
            inside([1280, 720], [3840, 2160]),
            [1280, 720],
            "the window makes it bigger"
        );
        assert_eq!(
            inside([1920, 1080], [0, 0]),
            [1, 1],
            "before the window has a size"
        );
    }
}
