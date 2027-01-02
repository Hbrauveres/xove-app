//! The pictures of streams on Home. Each is asked for at its own moment, and only while Home is on the screen: asking is
//! what keeps whoever shares sending them. Until one comes, or when they turned theirs off, it's the stream's colours. When
//! each is asked for is `core/src/stills.rs`. All of it is only in memory.
use crate::{AppWindow, person::decoded, rooms};
use slint::{ComponentHandle, Image, Timer, TimerMode, Weak};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
    time::Instant,
};
use xove_core::{
    api::{Api, Problem},
    live::Core,
    look::{Cover, Look},
    now::{Link, Now},
    room::Code,
    stills::{Ask, One, Still, Stills, apart},
};
use xove_design::{HOME_STREAMS, Picture};

/// At the least between two looks at a room's colours, which can change all the time.
const LOOKS_AGAIN: Duration = Duration::from_secs(5);

/// The image of each stream, for the cards, and whoever draws them hears of a new one.
#[derive(Clone, Default)]
pub struct Shown {
    all: Rc<RefCell<HashMap<One, Image>>>,
    pub news: Arc<Notify>,
}

impl Shown {
    /// Without size when there's none.
    pub fn get(&self, one: &One) -> Image {
        self.all.borrow().get(one).cloned().unwrap_or_default()
    }
}

/// A room's colours, as they were at the last look.
#[derive(Default)]
struct Colours {
    /// What the room's count was then: with the same one there's nothing new.
    version: Option<u64>,
    asked: bool,
    next: Option<Instant>,
    all: HashMap<One, (Cover, Image)>,
}

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Ways {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    news: watch::Receiver<Now>,
    kept: Rc<Kept>,
    shown: Shown,
}

#[derive(Default)]
struct Kept {
    list: RefCell<Stills>,
    stills: RefCell<HashMap<One, Image>>,
    colours: RefCell<HashMap<Code, Colours>>,
    /// Whose Home it is.
    me: RefCell<Option<Code>>,
    again: Timer,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) -> Shown {
    listen(window, work, api, core.now())
}

fn listen(window: &AppWindow, work: &Handle, api: &Api, news: watch::Receiver<Now>) -> Shown {
    let ways = Ways {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        news: news.clone(),
        kept: Rc::default(),
        shown: Shown::default(),
    };
    let here = ways.clone();
    window.on_home_seen_or_not(move || here.goes_on());
    let (here, shown) = (ways.clone(), ways.shown.clone());
    slint::spawn_local(async move {
        let mut news = news;
        loop {
            here.goes_on();
            if news.changed().await.is_err() {
                return;
            }
            news.borrow_and_update();
        }
    })
    .expect("the window's thread is this one");
    shown
}

impl Ways {
    /// Asks for what's to be asked for now, and looks again when it's time.
    fn goes_on(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let now = self.news.borrow().clone();
        let me = now.me.as_ref().map(|me| me.code.clone());
        if now.link == Link::SignedOut || *self.kept.me.borrow() != me {
            self.kept.me.replace(me);
            self.kept.list.take();
            self.kept.stills.take();
            self.kept.colours.take();
        }
        let sees = window.get_home_seen();
        let live = live(&now);
        let time = Instant::now();
        let (closed, (asks, mut wait)) = {
            let mut list = self.kept.list.borrow_mut();
            let closed = list.home(sees);
            list.link(now.link == Link::Live);
            list.are(live.iter().filter(|(_, may)| *may).map(|(one, _)| one.clone()));
            (closed, list.turn(time))
        };
        if closed {
            // Whoever sent only for me stops.
            let api = self.api.clone();
            self.work.spawn(async move { api.no_more_stills().await });
        }
        self.kept
            .stills
            .borrow_mut()
            .retain(|one, _| self.kept.list.borrow().has(one));
        for ask in asks {
            let asking = self.clone().ask(ask);
            slint::spawn_local(asking).expect("the window's thread is this one");
        }
        if let Some(left) = self.looks(&now, &live, sees, time) {
            wait = Some(wait.map_or(left, |wait| wait.min(left)));
        }
        self.show(&live);
        self.kept.again.stop();
        if let Some(wait) = wait {
            let here = self.clone();
            let again = move || here.goes_on();
            self.kept.again.start(TimerMode::SingleShot, wait, again);
        }
    }

    async fn ask(self, ask: Ask) {
        let (api, which) = (self.api.clone(), ask.clone());
        let asking = self.work.spawn(async move {
            let One { room, of } = &which.one;
            let answer = api.still(room, of, which.tag.as_deref()).await;
            let picture = match &answer {
                Ok(Still::New { jpeg, .. }) => {
                    let jpeg = jpeg.clone();
                    // It takes some milliseconds, away from the window and from what answers the network.
                    let made = tokio::task::spawn_blocking(move || decoded(&jpeg, None));
                    made.await.ok().flatten()
                }
                _ => None,
            };
            (answer, picture)
        });
        let (answer, picture) = asking.await.unwrap_or((Err(Problem::NotReached), None));
        // One that Home doesn't wait for any more isn't shown, nor kept.
        if self
            .kept
            .list
            .borrow_mut()
            .came(&ask, &answer, Instant::now(), apart())
        {
            let mut stills = self.kept.stills.borrow_mut();
            match (answer, picture) {
                (Ok(Still::New { .. }), Some(picture)) => {
                    stills.insert(ask.one, Image::from_rgba8_premultiplied(picture));
                }
                (Ok(Still::NotYet | Still::Gone), _) => _ = stills.remove(&ask.one),
                _ => {}
            }
        }
        self.goes_on();
    }

    /// Looks at the rooms with a stream that has no picture, when something there is new. How long until the next look.
    fn looks(&self, now: &Now, live: &[(One, bool)], sees: bool, time: Instant) -> Option<Duration> {
        let mut all = self.kept.colours.borrow_mut();
        all.retain(|code, _| live.iter().any(|(one, _)| one.room == *code));
        if !sees || now.link != Link::Live {
            return None;
        }
        let stills = self.kept.stills.borrow();
        let without = live.iter().filter(|(one, may)| !may || !stills.contains_key(one));
        let rooms: HashSet<_> = without.map(|(one, _)| &one.room).collect();
        let mut wait = None::<Duration>;
        for room in now.rooms.iter().filter(|room| rooms.contains(&room.code)) {
            let colours = all.entry(room.code.clone()).or_default();
            if colours.asked || colours.version == Some(room.version) {
                continue;
            }
            let left = colours
                .next
                .map(|next| next.duration_since(time))
                .unwrap_or_default();
            if !left.is_zero() {
                wait = Some(wait.map_or(left, |wait| wait.min(left)));
                continue;
            }
            colours.asked = true;
            let looking = self.clone().look(room.code.clone(), room.version);
            slint::spawn_local(looking).expect("the window's thread is this one");
        }
        wait
    }

    async fn look(self, room: Code, version: u64) {
        let (api, code) = (self.api.clone(), room.clone());
        let asking = self.work.spawn(async move { api.look(&code).await });
        let answer = asking.await.unwrap_or(Err(Problem::NotReached));
        if let Some(colours) = self.kept.colours.borrow_mut().get_mut(&room) {
            (colours.asked, colours.next) = (false, Some(Instant::now() + LOOKS_AGAIN));
            if let Ok(look) = answer {
                colours.version = Some(version);
                colours.are(&room, look);
            }
        }
        self.goes_on();
    }

    /// What each stream's card has from now on.
    fn show(&self, live: &[(One, bool)]) {
        let (stills, colours) = (self.kept.stills.borrow(), self.kept.colours.borrow());
        let of = |(one, may): &(One, bool)| {
            let still = stills.get(one).filter(|_| *may);
            let image = still.or_else(|| Some(&colours.get(&one.room)?.all.get(one)?.1))?;
            Some((one.clone(), image.clone()))
        };
        let now: HashMap<_, _> = live.iter().filter_map(of).collect();
        if *self.shown.all.borrow() != now {
            self.shown.all.replace(now);
            self.shown.news.notify_one();
        }
    }
}

impl Colours {
    /// Only what changed is drawn again.
    fn are(&mut self, room: &Code, look: Look) {
        let mut before = std::mem::take(&mut self.all);
        for shared in look.streams {
            let Some(cover) = shared.cover else { continue };
            let one = One {
                room: room.clone(),
                of: xove_core::view::Which {
                    code: shared.code,
                    kind: shared.kind,
                },
            };
            let had = before.remove(&one).filter(|(had, _)| *had == cover);
            let drawn = had.unwrap_or_else(|| {
                let image = Image::from_rgba8(soft(&cover));
                (cover, image)
            });
            self.all.insert(one, drawn);
        }
    }
}

/// The streams that Home's cards have a place for, and whether each may be seen or only its colours.
fn live(now: &Now) -> Vec<(One, bool)> {
    let rooms = now.rooms.iter().filter(|room| room.live);
    rooms
        .flat_map(|room| {
            let streams = rooms::live_in(room, now).into_iter().take(HOME_STREAMS);
            streams.map(|(of, may)| {
                let room = room.code.clone();
                (One { room, of }, may)
            })
        })
        .collect()
}

/// How big it's drawn: the window makes it as big as its place.
const WIDE: usize = 96;
const TALL: usize = 54;
/// How far each colour goes into the others, in colours, and how much of each side is outside the picture.
const SPREAD: f32 = 1.4;
const OUTSIDE: f32 = 0.11;

/// A stream's colours, blurred until nothing in them can be told.
pub(crate) fn soft(cover: &Cover) -> Picture {
    let weights = |to: usize, of: usize| -> Vec<Vec<f32>> {
        let at = |place: usize| {
            let part = OUTSIDE + (place as f32 + 0.5) / to as f32 * (1.0 - 2.0 * OUTSIDE);
            part * of as f32 - 0.5
        };
        (0..to)
            .map(|place| {
                let far = |one: usize| (one as f32 - at(place)) / SPREAD;
                let all: Vec<f32> = (0..of).map(|one| (-far(one).powi(2) / 2.0).exp()).collect();
                let whole: f32 = all.iter().sum();
                all.into_iter().map(|one| one / whole).collect()
            })
            .collect()
    };
    let (across, down) = (weights(WIDE, Cover::WIDE), weights(TALL, Cover::TALL));
    let colours = cover.colours();
    // First along each row, and then those down.
    let rows: Vec<[f32; 3]> = (0..Cover::TALL)
        .flat_map(|row| {
            across.iter().map(move |weights| {
                let mut sum = [0.0; 3];
                for (column, weight) in weights.iter().enumerate() {
                    let point = &colours[(row * Cover::WIDE + column) * 3..][..3];
                    sum.iter_mut()
                        .zip(point)
                        .for_each(|(sum, one)| *sum += weight * f32::from(*one));
                }
                sum
            })
        })
        .collect();
    let mut picture = Picture::new(WIDE as u32, TALL as u32);
    for (index, point) in picture.make_mut_slice().iter_mut().enumerate() {
        let mut sum = [0.0_f32; 3];
        for (row, weight) in down[index / WIDE].iter().enumerate() {
            let from = rows[row * WIDE + index % WIDE];
            sum.iter_mut()
                .zip(from)
                .for_each(|(sum, one)| *sum += weight * one);
        }
        let [r, g, b] = sum.map(|one| one.round() as u8);
        *point = slint::Rgba8Pixel { r, g, b, a: 255 };
    }
    picture
}

#[cfg(test)]
pub mod tests;
