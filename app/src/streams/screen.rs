//! The window's side: takes each stream's newest picture, brings it to the size of each place it's shown in, with the
//! light around it, and gives it to the window. It all happens on the window's thread, and takes a fraction of a
//! millisecond: the work itself is the graphics card's.
use super::{
    arrival::{Around, Arrival},
    card::{Bridge, Card, Lookout, Round},
    decoder::{Picture, What, coloured},
    feed::Feeds,
};
use crate::log;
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
use xove_core::{
    log::{Entry, Why},
    look::Cover,
    tiles,
    view::Which,
};
use xove_design::{Along, Arrivals, Arriving, Lights, Lit, SeenStream};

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

/// Where in the window a stream is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum At {
    /// On the stage, alone or beside others.
    Stage,
    /// In the row, or over the one on the stage.
    Small,
    /// In the small picture that goes along to the other pages.
    Pip,
    /// Over that one.
    PipCorner,
    /// In its row.
    PipRow,
}

/// One place where a stream is shown. The one on the stage has its preview too.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub which: Which,
    pub at: At,
}

impl Spot {
    pub fn new(which: &Which, at: At) -> Self {
        Self {
            which: which.clone(),
            at,
        }
    }

    /// It's what I watch, and not one of those around it.
    pub fn is_main(&self) -> bool {
        matches!(self.at, At::Stage | At::Pip)
    }
}

/// How a place wants its stream.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// The room it has, in the screen's points: the picture is the biggest one that fits.
    pub room: [u32; 2],
    pub lit: bool,
    /// I only look into its room: never its picture.
    pub covered: bool,
    /// Where it is in the window, for its squares to be on the cloth's lines, and how big each is.
    pub at: [f32; 2],
    pub cell: f32,
    pub corner: f32,
    /// How far over it the window's own bar is.
    pub above: f32,
    /// It comes where nothing was.
    pub opens: bool,
    /// The picture fills its place, and what doesn't fit in it is cut away.
    pub fills: bool,
}

/// One takes another's place, from where it was pressed: a part of the place's width and height.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub before: Spot,
    pub now: Spot,
    pub from: [f32; 2],
}

/// What's new for a place.
#[derive(Default)]
pub struct New {
    pub picture: Option<Image>,
    /// As it's sent, for its shape.
    pub size: [u32; 2],
    pub light: Option<Image>,
    /// Its squares, over all of its place. An empty one: they're gone.
    pub squares: Option<Image>,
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
    /// Its newest picture on the card.
    came: Option<SeenStream>,
    /// On its way from squares to its picture. None: it's all there.
    arrives: Option<Arrives>,
}

struct Arrives {
    arrival: Arrival,
    made: Option<Arriving>,
    /// The one before it, and where the press was.
    before: Option<SeenStream>,
    from: [f32; 2],
    /// As it was drawn, and whether there's a new picture since.
    drawn: Option<Along>,
    fresh: bool,
}

impl Arrives {
    fn new(arrival: Arrival) -> Self {
        Self {
            arrival,
            made: None,
            before: None,
            from: [0.5; 2],
            drawn: None,
            fresh: true,
        }
    }

    /// Its squares as they are now. The picture comes only when it's another one. `before` is for a place that keeps
    /// none itself.
    fn draw(
        &mut self,
        arrivals: &Arrivals,
        shown: &Shown,
        waits: f32,
        cover: Option<&wgpu::Texture>,
        seen: Option<&SeenStream>,
        before: Option<&SeenStream>,
    ) -> Option<Image> {
        let arrival = &self.arrival;
        let along = Along {
            size: shown.room,
            at: shown.at,
            cell: shown.cell.max(2.0),
            far: arrival.far,
            live: arrival.live,
            open: arrival.open,
            hole: arrival.hole,
            waits,
            swap: arrival.swap,
            nothing: arrival.nothing,
            words: arrival.words,
            from: self.from,
            corner: shown.corner,
            gone: arrival.gone.unwrap_or_default(),
            plays: arrival.plays,
            fills: shown.fills,
        };
        // Covered, or with no picture yet, it stands still, and isn't drawn again.
        if self.drawn == Some(along) && !std::mem::take(&mut self.fresh) {
            return None;
        }
        self.drawn = Some(along);
        self.fresh = false;
        arrivals.draw(
            &mut self.made,
            &along,
            cover,
            seen,
            before.or(self.before.as_ref()),
        )
    }
}

/// The row a pile is at the end of: the first two are the room's.
fn row_of(pile: i32) -> At {
    if pile < 2 { At::Small } else { At::PipRow }
}

/// The small one of this stream, in the row of this pile.
fn small<'a>(places: &'a HashMap<Spot, Place>, which: &Which, pile: i32) -> Option<&'a Place> {
    places.get(&Spot::new(which, row_of(pile)))
}

/// What's known of a stream I don't see, as the card has it.
fn cover_of<'a>(
    arrivals: &Arrivals,
    made: &'a mut HashMap<Which, wgpu::Texture>,
    covers: &HashMap<Which, Cover>,
    which: &Which,
) -> Option<&'a wgpu::Texture> {
    let cover = covers.get(which)?;
    let size = [Cover::WIDE as u32, Cover::TALL as u32];
    let made = made.entry(which.clone());
    Some(made.or_insert_with(|| arrivals.cover(cover.colours(), size)))
}

/// What's on top of a pile of small ones. Its picture is the small one's own: only its squares are made here.
struct Top {
    which: Which,
    shown: Shown,
    /// The last picture of it on the card, once the small one is gone.
    kept: Option<SeenStream>,
    before: Option<Before>,
    arrives: Option<Arrives>,
}

struct Before {
    which: Which,
    kept: Option<SeenStream>,
}

/// How big a waiting square is, of the most it can be: on the stage, and in the small ones.
const WAITS: f32 = 0.8;
const WAITS_SMALL: f32 = 0.608;

struct Drawing {
    queue: wgpu::Queue,
    bridge: Bridge,
    lights: Lights,
    arrivals: Arrivals,
    /// The covers, as the card has them.
    covers: HashMap<Which, wgpu::Texture>,
    _lookout: Option<Lookout>,
}

type Show = Box<dyn Fn(&Spot, New)>;
type Again = Box<dyn Fn()>;
type Lost = fn(String);
type ShowPile = Box<dyn Fn(i32, Image)>;

#[derive(Clone)]
pub struct Screen(Rc<Inner>);

struct Inner {
    feeds: Feeds,
    drawing: RefCell<Option<Drawing>>,
    places: RefCell<HashMap<Spot, Place>>,
    piles: RefCell<HashMap<i32, Top>>,
    /// The picture each stream shows now: a place that changes its size needs it again.
    now: RefCell<HashMap<Which, Picture>>,
    covers: RefCell<HashMap<Which, Cover>>,
    /// How big the words over the stage are, while there are any.
    words: Cell<Option<[f32; 2]>>,
    stepped: Cell<Option<Instant>>,
    show: RefCell<Option<Show>>,
    again: RefCell<Option<Again>>,
    lost: Cell<Option<Lost>>,
    show_pile: RefCell<Option<ShowPile>>,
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
            piles: RefCell::default(),
            now: RefCell::default(),
            covers: RefCell::default(),
            words: Cell::default(),
            stepped: Cell::default(),
            show: RefCell::default(),
            again: RefCell::default(),
            lost: Cell::default(),
            show_pile: RefCell::default(),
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

    /// `lost` is told, from any thread, when Windows takes the decoders' side of the card away. It's said before
    /// `draw_on`.
    pub fn on_lost(&self, lost: Lost) {
        self.0.lost.set(Some(lost));
    }

    /// The squares of what's on top of a pile, or an empty picture once they're gone.
    pub fn on_pile(&self, show: impl Fn(i32, Image) + 'static) {
        *self.0.show_pile.borrow_mut() = Some(Box::new(show));
    }

    /// What's on top of this pile now, and its place. The last one becomes it in squares. None: there's no pile.
    pub fn pile(&self, pile: i32, top: Option<(Which, Shown)>) {
        let clears = {
            let mut piles = self.0.piles.borrow_mut();
            let Some((which, shown)) = top else {
                let last = piles.remove(&pile);
                drop(piles);
                if last.is_some_and(|last| last.arrives.is_some()) {
                    self.show_pile(pile, Image::default());
                }
                return;
            };
            let last = piles.remove(&pile);
            let places = self.0.places.borrow();
            let seen = small(&places, &which, pile).and_then(|place| place.came.as_ref());
            let same = last.as_ref().is_some_and(|last| last.which == which);
            if same && let Some(last) = last {
                piles.insert(pile, Top { shown, ..last });
                return;
            }
            let was = last.as_ref().is_some_and(|last| last.arrives.is_some());
            let before = last.and_then(|last| {
                let there = small(&places, &last.which, pile).is_some_and(|place| place.came.is_some());
                (there || last.kept.is_some()).then_some(Before {
                    which: last.which,
                    kept: last.kept,
                })
            });
            let on_card = self.0.drawing.borrow().is_some();
            let waits = small(&places, &which, pile).is_some_and(|place| place.arrives.is_some());
            let arrival = if !on_card {
                None
            } else if seen.is_some() && !shown.covered && before.is_some() {
                Some(Arrival::swapping())
            } else if waits && seen.is_none() {
                // Nothing of it came yet, or I only look: it's in squares as the small one is.
                let has_cover = self.0.covers.borrow().contains_key(&which);
                Some(Arrival::waiting(has_cover, false))
            } else {
                None
            };
            let clears = was && arrival.is_none();
            let swaps = arrival.as_ref().is_some_and(|arrival| arrival.swap.is_some());
            let top = Top {
                which,
                shown,
                kept: None,
                before: before.filter(|_| swaps),
                arrives: arrival.map(Arrives::new),
            };
            piles.insert(pile, top);
            clears
        };
        if clears {
            self.show_pile(pile, Image::default());
        }
        self.draw_again();
    }

    fn show_pile(&self, pile: i32, squares: Image) {
        if let Some(show) = &*self.0.show_pile.borrow() {
            show(pile, squares);
        }
    }

    /// The card that draws the window. The decoders use the same one.
    pub fn draw_on(&self, card: Option<(&wgpu::Device, &wgpu::Queue)>) {
        let made = card.and_then(|(device, queue)| {
            let made = Card::of(device).and_then(|card| Bridge::new(card, device));
            let bridge = made
                .inspect_err(|error| {
                    eprintln!("The graphics card can't decode videos: {error}");
                    log::note(Entry::CardDoesntDecode(Why::of(&error.to_string())));
                })
                .ok()?;
            let lost = self.0.lost.get();
            let lookout = lost.and_then(|lost| {
                let looks = bridge.card().when_lost(lost);
                looks
                    .inspect_err(|error| eprintln!("Nobody looks after the decoders' card: {error}"))
                    .ok()
            });
            Some(Drawing {
                _lookout: lookout,
                queue: queue.clone(),
                bridge,
                lights: Lights::new(device, queue),
                arrivals: Arrivals::new(device, queue),
                covers: HashMap::new(),
            })
        });
        self.0
            .feeds
            .draw_on(made.as_ref().map(|made| made.bridge.card().clone()));
        for place in self.0.places.borrow_mut().values_mut() {
            (place.round, place.lit, place.last, place.came) = (None, None, None, None);
            place.arrives = made
                .as_ref()
                .map(|_| Arrives::new(Arrival::waiting(false, false)));
        }
        let piles: Vec<i32> = {
            let mut piles = self.0.piles.borrow_mut();
            for top in piles.values_mut() {
                (top.kept, top.before) = (None, None);
                top.arrives = made
                    .as_ref()
                    .map(|_| Arrives::new(Arrival::waiting(false, false)));
            }
            piles.keys().copied().collect()
        };
        for pile in piles {
            self.show_pile(pile, Image::default());
        }
        self.0.now.borrow_mut().clear();
        *self.0.drawing.borrow_mut() = made;
    }

    /// How big a stream's pictures come.
    pub fn size(&self, which: &Which) -> Option<[u32; 2]> {
        self.0.feeds.size(which)
    }

    /// It comes in a kind of video that can't be shown here, and nothing of it was.
    pub fn cant_show(&self, which: &Which) -> bool {
        self.0.feeds.cant_show(which)
    }

    pub fn keep_still(&self, still: bool) {
        self.0.still.set(still);
    }

    /// Where streams are shown now, and how big. A place that isn't here any more lets go of what it had.
    /// Those that `ended` still go in squares, from their last picture.
    pub fn wants(&self, wanted: &[(Spot, Shown)], swaps: &[Swap], ended: &[Spot]) {
        let on_card = self.0.drawing.borrow().is_some();
        let covers = self.0.covers.borrow();
        let changed: Vec<Spot> = {
            let mut places = self.0.places.borrow_mut();
            // A small one that goes from the row leaves its last picture to the pile it was in.
            for (pile, top) in &mut *self.0.piles.borrow_mut() {
                let keep = |which: &Which, kept: &mut Option<SeenStream>| {
                    if let Some(place) = small(&places, which, *pile) {
                        kept.clone_from(&place.came);
                    }
                };
                keep(&top.which, &mut top.kept);
                if let Some(before) = &mut top.before {
                    keep(&before.which, &mut before.kept);
                }
            }
            let mut before: Vec<_> = swaps
                .iter()
                .filter_map(|swap| Some((swap, places.remove(&swap.before)?)))
                .collect();
            places.retain(|spot, place| {
                let leaves = |place: &Place| {
                    let arrives = place.arrives.as_ref();
                    arrives.is_some_and(|one| one.arrival.leaves())
                };
                if wanted.iter().any(|(one, _)| one == spot) {
                    // It's back before it was gone.
                    return !leaves(place);
                }
                if ended.contains(spot) && !leaves(place) {
                    if place.came.is_some() {
                        place.arrives = Some(Arrives::new(Arrival::leaving()));
                    } else if let Some(arrives) = &mut place.arrives {
                        arrives.arrival.leave();
                    }
                    place.shown.lit = false;
                }
                leaves(place)
            });
            let mut changed = Vec::new();
            for (spot, shown) in wanted {
                let there = places.contains_key(spot);
                let place = places.entry(spot.clone()).or_default();
                if !there && on_card {
                    let has_cover = covers.contains_key(&spot.which);
                    let mut arrives = Arrives::new(Arrival::waiting(has_cover, shown.opens));
                    // There's always a picture: the small one's, if it has one.
                    let has = self.0.now.borrow().contains_key(&spot.which) && !shown.covered;
                    let at = before.iter().position(|(swap, _)| swap.now == *spot && has);
                    match at.map(|at| before.swap_remove(at)) {
                        Some((swap, last)) if last.came.is_some() => {
                            arrives.arrival = Arrival::swapping();
                            (arrives.before, arrives.from) = (last.came, swap.from);
                            (place.lit, place.lit_at) = (last.lit, last.lit_at);
                            place.arrives = Some(arrives);
                        }
                        _ => {
                            // Whatever goes to another place, on the stage or in the row, comes there in squares.
                            if has {
                                arrives.arrival = Arrival::quick();
                            }
                            place.arrives = Some(arrives);
                        }
                    }
                }
                // I'm out of its room: covered again.
                if there && on_card && shown.covered && !place.shown.covered {
                    *place = Place {
                        arrives: Some(Arrives::new(Arrival::waiting(
                            covers.contains_key(&spot.which),
                            false,
                        ))),
                        ..Place::default()
                    };
                }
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
        drop(covers);
        self.draw(&now, &changed);
        drop(now);
        self.draw_again();
    }

    pub fn has(&self, spot: &Spot) -> bool {
        self.0.places.borrow().contains_key(spot)
    }

    /// The same picture goes on in another place, with all it has: nothing of it comes again.
    pub fn carries(&self, from: &Spot, to: Spot) {
        let mut places = self.0.places.borrow_mut();
        if let Some(place) = places.remove(from) {
            places.insert(to, place);
        }
    }

    /// From the small picture back to the stage: the small one goes in squares from its middle, and the one on the stage
    /// comes in squares from where that is, as parts of the stage's place. False: nothing of it was there to go.
    pub fn returns(&self, small: &Spot, stage: Spot, from: [f32; 2]) -> bool {
        let mut places = self.0.places.borrow_mut();
        let has = self.0.drawing.borrow().is_some() && self.0.now.borrow().contains_key(&small.which);
        let Some(last) = places.get_mut(small).filter(|place| has && place.came.is_some()) else {
            places.remove(small);
            return false;
        };
        last.shown.lit = false;
        last.arrives = Some(Arrives {
            before: last.came.clone(),
            ..Arrives::new(Arrival::into_nothing())
        });
        let comes = Arrives {
            from,
            ..Arrives::new(Arrival::out_of_nothing())
        };
        let comes = Place {
            arrives: Some(comes),
            ..Place::default()
        };
        places.insert(stage, comes);
        true
    }

    /// Another room's page: only the small picture goes on.
    pub fn starts_again(&self) {
        let goes_on = |spot: &Spot| !matches!(spot.at, At::Stage | At::Small);
        self.0.places.borrow_mut().retain(|spot, _| goes_on(spot));
    }

    /// What's known of streams I don't see: all of them.
    pub fn covers(&self, covers: HashMap<Which, Cover>) {
        if *self.0.covers.borrow() == covers {
            return;
        }
        if let Some(drawing) = &mut *self.0.drawing.borrow_mut() {
            drawing.covers.clear();
        }
        for (spot, place) in &mut *self.0.places.borrow_mut() {
            if let Some(arrives) = &mut place.arrives {
                arrives.arrival.has_cover(covers.contains_key(&spot.which));
                arrives.fresh = true;
            }
        }
        for top in self.0.piles.borrow_mut().values_mut() {
            if let Some(arrives) = &mut top.arrives {
                arrives.arrival.has_cover(covers.contains_key(&top.which));
                arrives.fresh = true;
            }
        }
        *self.0.covers.borrow_mut() = covers;
        self.draw_again();
    }

    /// How big the words over the stage are, in the screen's points.
    pub fn words(&self, words: Option<[f32; 2]>) {
        if self.0.words.replace(words) != words {
            self.draw_again();
        }
    }

    #[cfg(test)]
    pub fn size_of_words(&self) -> Option<[f32; 2]> {
        self.0.words.get()
    }

    fn draw_again(&self) {
        let arrives = self
            .0
            .places
            .borrow()
            .values()
            .any(|place| place.arrives.is_some())
            || self.0.piles.borrow().values().any(|top| top.arrives.is_some());
        if arrives && let Some(again) = &*self.0.again.borrow() {
            again();
        }
    }

    /// Before each frame: what's in squares goes on. Whether it wants another one.
    pub fn step(&self) -> bool {
        let at = Instant::now();
        // After a while with nothing moving, it goes on from where it was.
        let by = self.0.stepped.take().map_or(Duration::ZERO, |last| at - last);
        let goes_on = self.step_by(by);
        self.0.stepped.set(goes_on.then_some(at));
        goes_on
    }

    pub fn step_by(&self, by: Duration) -> bool {
        let this = &self.0;
        let mut new = Vec::new();
        let mut goes_on = false;
        let mut gone = Vec::new();
        let mut new_piles = Vec::new();
        {
            let mut drawing = this.drawing.borrow_mut();
            let Some(Drawing { arrivals, covers, .. }) = &mut *drawing else {
                return false;
            };
            let mut places = this.places.borrow_mut();
            for (spot, place) in &mut *places {
                let Some(arrives) = &mut place.arrives else {
                    continue;
                };
                let shown = place.shown;
                if shown.room.contains(&0) {
                    continue;
                }
                let around = Around {
                    covered: shown.covered,
                    words: this.words.get().filter(|_| spot.at == At::Stage),
                    seen: place.came.is_some(),
                    still: this.still.get(),
                };
                goes_on |= arrives
                    .arrival
                    .advance(by.min(Duration::from_millis(100)), around);
                if arrives.arrival.is_gone() {
                    gone.push(spot.clone());
                    continue;
                }
                if arrives.arrival.is_whole() {
                    place.arrives = None;
                    new.push((spot.clone(), Image::default()));
                    continue;
                }
                let waits = if spot.is_main() { WAITS } else { WAITS_SMALL };
                let seen = place.came.as_ref().filter(|_| !shown.covered);
                let cover = this.covers.borrow();
                let cover = cover_of(arrivals, covers, &cover, &spot.which);
                if let Some(made) = arrives.draw(arrivals, &shown, waits, cover, seen, None) {
                    new.push((spot.clone(), made));
                }
            }
            for (pile, top) in &mut *this.piles.borrow_mut() {
                let Some(arrives) = &mut top.arrives else { continue };
                let shown = top.shown;
                if shown.room.contains(&0) {
                    continue;
                }
                let there = small(&places, &top.which, *pile).map(|place| place.came.as_ref());
                let seen = there.unwrap_or(top.kept.as_ref());
                let around = Around {
                    covered: shown.covered,
                    words: None,
                    seen: seen.is_some(),
                    still: this.still.get(),
                };
                goes_on |= arrives
                    .arrival
                    .advance(by.min(Duration::from_millis(100)), around);
                if arrives.arrival.is_whole() {
                    (top.arrives, top.before) = (None, None);
                    new_piles.push((*pile, Image::default()));
                    continue;
                }
                let before = top.before.as_ref().and_then(|before| {
                    let there = small(&places, &before.which, *pile).map(|place| place.came.as_ref());
                    there.flatten().or(before.kept.as_ref())
                });
                // Theirs go on by themselves.
                arrives.fresh |= seen.is_some();
                let seen = seen.filter(|_| !shown.covered);
                let cover = this.covers.borrow();
                let cover = cover_of(arrivals, covers, &cover, &top.which);
                if let Some(made) = arrives.draw(arrivals, &shown, WAITS_SMALL, cover, seen, before) {
                    new_piles.push((*pile, made));
                }
            }
        }
        for (pile, squares) in new_piles {
            self.show_pile(pile, squares);
        }
        // Its row goes in a moment, and keeps its last squares until then.
        this.places.borrow_mut().retain(|spot, _| !gone.contains(spot));
        if let Some(show) = &*this.show.borrow() {
            for (spot, squares) in new {
                let squares = Some(squares);
                show(
                    &spot,
                    New {
                        squares,
                        ..New::default()
                    },
                );
            }
        }
        goes_on
    }

    /// Takes what's new, once the small ones have waited for each other.
    pub fn look(&self) {
        let this = &self.0;
        let at = Instant::now();
        let since = this.drew.get().map_or(Duration::MAX, |drew| at - drew);
        let on_card = this.drawing.borrow().is_some();
        let wait = {
            let places = this.places.borrow();
            let first = places.keys().filter(|spot| spot.is_main());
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
        if let Some(Drawing { bridge, queue, .. }) = &mut *drawing {
            let rounds = spots.iter().filter_map(|spot| places.get(spot)?.round.as_ref());
            if let Err(error) = bridge.take_back(queue, rounds) {
                eprintln!("The window doesn't give the pictures back: {error}");
                return;
            }
        }
        let mut made = Vec::new();
        for spot in spots {
            let (Some(place), Some(picture)) = (places.get_mut(spot), now.get(&spot.which)) else {
                continue;
            };
            if place.shown.covered {
                continue;
            }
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
        let mut fresh = false;
        let mut cleared = Vec::new();
        for (spot, size, one) in made {
            let Some(place) = places.get_mut(spot) else {
                continue;
            };
            let mut squares = None;
            let (picture, light) = match one {
                Made::InMemory(picture) => {
                    // The card can't draw squares out of it: it's there at once.
                    squares = place.arrives.take().map(|_| Image::default());
                    cleared.extend(self.clear_piles(spot));
                    (Ok(picture), None)
                }
                Made::OnCard(texture) => {
                    let seen = SeenStream {
                        picture: texture.clone(),
                        size,
                    };
                    let is_first = place.came.replace(seen).is_none();
                    fresh |= self.is_on_top(spot);
                    if let Some(arrives) = &mut place.arrives {
                        arrives.fresh = true;
                        fresh = true;
                        if is_first {
                            this.stepped.set(None);
                        }
                    }
                    let glows =
                        place.shown.lit && place.arrives.as_ref().is_none_or(|one| one.arrival.is_lit());
                    let above = place.shown.above / to_wide(size, place.shown.room);
                    let still = this.still.get();
                    let often = if still { STILL_LIGHTS } else { LIGHTS };
                    let since = place.lit_at.map_or(Duration::MAX, |last| at - last);
                    let light = match &*drawing {
                        Some(drawing) if glows && since >= often => {
                            place.lit_at = Some(at);
                            place.last = Some((texture.clone(), at));
                            let has = place.lit.is_some();
                            let light = drawing.lights.draw(&mut place.lit, &texture, above, since, still);
                            // One it took over from another stream is new here.
                            light.or_else(|| place.lit.as_ref().filter(|_| has && is_first)?.picture())
                        }
                        _ => None,
                    };
                    (Image::try_from(texture), light)
                }
            };
            if let Ok(picture) = picture {
                let picture = Some(picture);
                new.push((
                    spot,
                    New {
                        picture,
                        size,
                        light,
                        squares,
                    },
                ));
            }
        }
        let lit = places
            .values()
            .any(|place| place.shown.lit && place.last.is_some());
        // The window can ask for something while it's being told.
        drop((drawing, places));
        for pile in cleared {
            self.show_pile(pile, Image::default());
        }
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
        if fresh && let Some(again) = &*this.again.borrow() {
            again();
        }
    }

    /// It's on top of a pile, in squares.
    fn is_on_top(&self, spot: &Spot) -> bool {
        let piles = self.0.piles.borrow();
        let mut its = piles.iter().filter(|(pile, _)| row_of(**pile) == spot.at);
        its.any(|(_, top)| top.which == spot.which && top.arrives.is_some())
    }

    /// The piles that had squares over this one, which don't any more.
    fn clear_piles(&self, spot: &Spot) -> Vec<i32> {
        let mut piles = self.0.piles.borrow_mut();
        let theirs = piles
            .iter_mut()
            .filter(|(pile, top)| row_of(**pile) == spot.at && top.which == spot.which);
        theirs
            .filter_map(|(pile, top)| top.arrives.take().map(|_| *pile))
            .collect()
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
                    let size = place.came.as_ref().map_or([16, 9], |came| came.size);
                    let above = place.shown.above / to_wide(size, place.shown.room);
                    drawing.lights.draw(&mut place.lit, texture, above, since, still);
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

/// How wide a picture is in its place.
fn to_wide(size: [u32; 2], room: [u32; 2]) -> f32 {
    let shape = size[0].max(1) as f32 / size[1].max(1) as f32;
    tiles::fit(room.map(|side| side as f32), shape)[0].max(1.0)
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
    use super::{
        super::{card::tests::drawing, feed::tests::grey},
        *,
    };

    #[test]
    fn a_picture_the_processor_made_is_never_under_squares() {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return;
        };
        let feeds = Feeds::default();
        let screen = Screen::new(&feeds);
        // This thread ends, and nothing here waits to be told.
        OPEN.set(None);
        screen.draw_on(Some((&device, &queue)));
        let covered: Rc<RefCell<HashMap<Spot, bool>>> = Rc::default();
        let pictures = Rc::new(Cell::new(0));
        let (told, count) = (covered.clone(), pictures.clone());
        let show = move |spot: &Spot, new: New| {
            if let Some(squares) = new.squares {
                told.borrow_mut().insert(spot.clone(), squares.size().width > 0);
            }
            count.set(count.get() + u32::from(new.picture.is_some()));
        };
        screen.on_show(show, || {});
        let spot = |code: &str, at| Spot::new(&Which::new(code, xove_core::room::Kind::Screen), at);
        let (bia, leo) = (spot("BIA", At::Stage), spot("LEO", At::Stage));
        let leos_small = spot("LEO", At::Small);
        let shown = Shown {
            room: [320, 180],
            cell: 10.0,
            ..Shown::default()
        };
        screen.wants(&[(bia.clone(), shown), (leos_small.clone(), shown)], &[], &[]);
        screen.step();
        assert!(covered.borrow()[&bia] && covered.borrow()[&leos_small]);

        grey(&feeds, &leo.which, [32, 18]);
        screen.look();
        screen.step();
        assert_eq!(pictures.get(), 1);
        assert!(!covered.borrow()[&leos_small]);

        // Leo's takes the place of Bia's, which never came: her squares were still there.
        let swap = Swap {
            before: bia,
            now: leo.clone(),
            from: [0.5; 2],
        };
        screen.wants(&[(leo.clone(), shown), (leos_small, shown)], &[swap], &[]);
        screen.step();
        assert_eq!(covered.borrow().get(&leo), Some(&false));
    }

    #[test]
    fn the_decoders_card_is_looked_after_while_it_draws() {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return;
        };
        let screen = Screen::new(&Feeds::default());
        OPEN.set(None);
        screen.on_lost(|why| panic!("nothing was lost: {why}"));
        screen.draw_on(Some((&device, &queue)));
        let looks = || {
            let drawing = screen.0.drawing.borrow();
            drawing.as_ref().is_some_and(|drawing| drawing._lookout.is_some())
        };
        assert!(looks());
        screen.draw_on(None);
        assert!(!looks());
    }

    #[test]
    fn one_that_ends_before_its_first_picture_goes_in_its_squares() {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return;
        };
        let screen = Screen::new(&Feeds::default());
        OPEN.set(None);
        screen.draw_on(Some((&device, &queue)));
        let bia = Spot {
            which: Which::new("BIA", xove_core::room::Kind::Screen),
            at: At::Stage,
        };
        let shown = Shown {
            room: [320, 180],
            cell: 10.0,
            ..Shown::default()
        };
        screen.wants(&[(bia.clone(), shown)], &[], &[]);
        assert!(!screen.step(), "it stands still while it waits");
        screen.wants(&[], &[], std::slice::from_ref(&bia));
        assert!(screen.step(), "it's going");
        // It's back before it was gone, and waits again.
        screen.wants(&[(bia.clone(), shown)], &[], &[]);
        assert!(!screen.step());
        screen.wants(&[], &[], &[]);
        assert!(screen.0.places.borrow().is_empty());
    }

    type Told = Rc<RefCell<Vec<(i32, bool)>>>;

    /// The small ones of these, in squares or with a picture on the card, and what the piles were told.
    fn piled(came: &[(&str, bool)]) -> Option<(Screen, Told)> {
        let Some((device, queue)) = drawing() else {
            println!("no graphics card here");
            return None;
        };
        let screen = Screen::new(&Feeds::default());
        OPEN.set(None);
        screen.draw_on(Some((&device, &queue)));
        let told = Told::default();
        let tell = told.clone();
        screen.on_pile(move |pile, squares| tell.borrow_mut().push((pile, squares.size().width > 0)));
        let wanted: Vec<_> = came.iter().map(|(code, _)| (small_one(code), SHOWN)).collect();
        screen.wants(&wanted, &[], &[]);
        for (code, _) in came.iter().filter(|(_, came)| *came) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 16,
                    height: 9,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let mut places = screen.0.places.borrow_mut();
            let place = places.get_mut(&small_one(code)).unwrap();
            (place.came, place.arrives) = (
                Some(SeenStream {
                    picture: texture,
                    size: [16, 9],
                }),
                None,
            );
        }
        Some((screen, told))
    }

    const SHOWN: Shown = Shown {
        room: [46, 88],
        lit: false,
        covered: false,
        at: [0.0; 2],
        cell: 4.0,
        corner: 10.0,
        above: 0.0,
        opens: false,
        fills: true,
    };

    fn small_one(code: &str) -> Spot {
        Spot {
            which: Which::new(code, xove_core::room::Kind::Screen),
            at: At::Small,
        }
    }

    fn swaps(screen: &Screen, pile: i32) -> bool {
        let piles = screen.0.piles.borrow();
        let arrives = piles.get(&pile).and_then(|top| top.arrives.as_ref());
        arrives.is_some_and(|arrives| arrives.arrival.swap.is_some())
    }

    fn goes_on(screen: &Screen, times: usize) {
        for _ in 0..times {
            screen.step();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn what_comes_on_top_of_a_pile_takes_the_last_ones_place_in_squares() {
        let Some((screen, told)) = piled(&[("BIA", true), ("LEO", true)]) else {
            return;
        };
        let top = |code: &str| Some((small_one(code).which, SHOWN));
        screen.pile(1, top("BIA"));
        assert!(!swaps(&screen, 1), "a pile that comes has its picture");
        screen.pile(1, top("BIA"));
        assert!(!swaps(&screen, 1) && told.borrow().is_empty());
        screen.pile(1, top("LEO"));
        assert!(swaps(&screen, 1));
        screen.step();
        assert_eq!(told.borrow().last(), Some(&(1, true)));
        goes_on(&screen, 30);
        assert_eq!(
            told.borrow().last(),
            Some(&(1, false)),
            "and then its own picture"
        );
        // One that went to the stage, or ended, leaves its last picture to its pile.
        screen.wants(&[(small_one("BIA"), SHOWN)], &[], &[]);
        screen.pile(1, top("BIA"));
        assert!(swaps(&screen, 1));
        screen.pile(1, None);
        assert_eq!(
            told.borrow().last(),
            Some(&(1, false)),
            "a pile that goes has none"
        );
        assert!(screen.0.piles.borrow().is_empty());
    }

    #[test]
    fn without_animations_a_pile_changes_at_once() {
        let Some((screen, told)) = piled(&[("BIA", true), ("LEO", true)]) else {
            return;
        };
        screen.keep_still(true);
        for code in ["BIA", "LEO"] {
            screen.pile(0, Some((small_one(code).which, SHOWN)));
        }
        screen.step();
        assert_eq!(*told.borrow(), [(0, false)]);
    }

    #[test]
    fn one_that_never_came_waits_in_squares_on_top_of_a_pile_as_in_the_row() {
        let Some((screen, told)) = piled(&[("BIA", false)]) else {
            return;
        };
        screen.pile(0, Some((small_one("BIA").which, SHOWN)));
        screen.step();
        assert_eq!(*told.borrow(), [(0, true)]);
        assert!(!screen.step(), "it stands still while it waits");
    }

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
