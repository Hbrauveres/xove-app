//! The background of the screens before Xovê is open: a slow cloth in small squares that answers the mouse, with
//! Xovê's logo and a person's banner in squares too. What moves is in `moves.rs`; the logo in `logo.rs`; the rest is
//! drawn on the graphics card, by `card.rs` and `scene.wgsl`, the cloth itself by `cloth.wgsl`.
mod arrive;
mod banner;
pub(crate) mod bar;
pub(crate) mod built;
mod card;
pub(crate) mod faces;
mod light;
mod logo;
mod lost;
mod moves;
mod page;
mod sheet;

pub use arrive::{Along, Arrivals, Arriving, Nothing, Seen as SeenStream};
pub use banner::{across as banner_across, squares as banner_squares, whole as whole_banner};
pub use card::has_graphics_card;
pub use lost::{LOST_FOR, lost};
pub use light::{Lights, Lit, REACH as LIGHT_REACH, grid_around};
pub use moves::{Look, Mood};
pub use page::{Goes, PageDrawn, PageWanted, StreamPlace};

use crate::ambilight::Picture;
use card::{Card, Room};
use moves::Moves;
use page::{Page, PageCard, Wave};
use slint::{Color, ComponentHandle, GraphicsAPI, Image, RenderingState, Timer, Window, wgpu_30::wgpu};
use std::{
    cell::{Cell, RefCell},
    hash::{BuildHasher, RandomState},
    rc::Rc,
    time::{Duration, Instant},
};

/// The mark is this tall on a window 1920 wide.
const MARK: f32 = 72.0;

/// What the window says of itself before each frame.
pub struct Wanted {
    /// One of these screens is what's shown. If not, nothing is drawn.
    pub shown: bool,
    /// The window is the one in use. Otherwise it stands still and asks for nothing.
    pub in_use: bool,
    /// Windows shows no animations.
    pub still: bool,
    pub look: Look,
    pub mood: Mood,
    /// The screen has Xovê's logo.
    pub marked: bool,
    /// Whose account it is, while that's asked.
    pub banner: Option<Image>,
    /// How much of the banner is in squares, and how big the face over it is, across.
    pub squares: f32,
    pub face: f32,
    /// The banner is being changed by hand right now: it shows each change at once, instead of going from one to the
    /// other.
    pub by_hand: bool,
    /// The cloth dims under the mouse.
    pub follows_mouse: bool,
    /// How many of Slint's pixels one of the drawing's is.
    pub part: f32,
    /// And once Xovê is open, what its page has.
    pub page: PageWanted,
}

/// What it gives the window to show: only what's new.
#[derive(Default)]
pub struct Drawn {
    /// There's no graphics card.
    pub plain: bool,
    pub cloth: Option<Image>,
    pub banner: Option<Image>,
    pub mark: Option<Image>,
    pub page: PageDrawn,
}

/// The cloth moves so slowly that this often is enough, and it's half the work.
const CLOTH: Duration = Duration::from_millis(33);

/// Does something with the window, while there's one.
type WithWindow = Box<dyn Fn(&dyn Fn(&Window))>;
/// Told before each frame how long the last one took to make.
type OnFrame = Box<dyn FnMut(Duration)>;
/// Given the graphics card that draws the window, and nothing when it's gone.
type OnCard = Box<dyn FnMut(Option<(&wgpu::Device, &wgpu::Queue)>)>;
/// Draws its own before each frame, and says whether it wants another one after it.
type Before = Box<dyn FnMut() -> bool>;

#[derive(Clone)]
pub struct Background(Rc<Inner>);

struct Inner {
    window: WithWindow,
    moves: RefCell<Moves>,
    moving: Cell<bool>,
    page: RefCell<Page>,
    wave: RefCell<Option<Wave>>,
    /// There's a graphics card.
    draws: Cell<bool>,
    /// What draws is the processor.
    plain: Cell<bool>,
    /// The next picture of the cloth is on its way.
    waits: Cell<bool>,
    /// How many of Slint's pixels one of the drawing's is.
    part: Cell<f32>,
    /// When it last moved.
    last: Cell<Option<Instant>>,
    banner: RefCell<Option<Image>>,
    /// The logo as it was drawn: its square, its corners, its light and how much of it has come.
    mark: Cell<Option<(u32, u8, u8, u8)>>,
    on_frame: RefCell<Option<OnFrame>>,
    on_card: RefCell<Option<OnCard>>,
    before: RefCell<Option<Before>>,
    /// `before` wants another frame.
    more: Cell<bool>,
    /// When this frame began, and how long the last one took to make.
    began: Cell<Option<Instant>>,
    took: Cell<Duration>,
}

impl Background {
    /// Before each frame it asks what's `wanted`, and gives what's new to `show`. Without a graphics card it never does,
    /// and the window keeps its plain colour. `background_of!` puts it behind a window.
    pub fn behind<W: ComponentHandle + 'static>(
        window: &W,
        wanted: impl Fn(&W) -> Wanted + 'static,
        show: impl Fn(&W, Drawn) + 'static,
    ) -> Self {
        let weak = window.as_weak();
        let this = Self(Rc::new(Inner {
            window: Box::new(move |then| {
                if let Some(window) = weak.upgrade() {
                    then(window.window());
                }
            }),
            moves: RefCell::new(Moves::new(Look::OPENING)),
            moving: Cell::default(),
            page: RefCell::default(),
            wave: RefCell::default(),
            draws: Cell::default(),
            plain: Cell::default(),
            waits: Cell::default(),
            part: Cell::new(1.0),
            last: Cell::default(),
            banner: RefCell::default(),
            mark: Cell::default(),
            on_frame: RefCell::default(),
            on_card: RefCell::default(),
            before: RefCell::default(),
            more: Cell::default(),
            began: Cell::default(),
            took: Cell::default(),
        }));
        let (drawn, weak, mut card) = (this.clone(), window.as_weak(), None);
        // Another part of the cloth each time Xovê opens, and the same one until it closes, even on a new card.
        let ground = RandomState::new().hash_one(0) as u32;
        // Refused only where there's no graphics card, as in the tests.
        let _ = window
            .window()
            .set_rendering_notifier(move |state, api| match (state, api) {
                (RenderingState::RenderingSetup, GraphicsAPI::WGPU30 { device, queue, .. }) => {
                    card = Some((Card::new(device, queue, ground), PageCard::new(device, queue)));
                    drawn.0.draws.set(true);
                    let by = device.adapter_info().device_type;
                    drawn.0.plain.set(by == wgpu::DeviceType::Cpu);
                    drawn.0.banner.take();
                    if let Some(told) = drawn.0.on_card.borrow_mut().as_mut() {
                        told((!drawn.0.plain.get()).then_some((device, queue)));
                    }
                }
                (RenderingState::RenderingTeardown, _) => {
                    card = None;
                    if let Some(told) = drawn.0.on_card.borrow_mut().as_mut() {
                        told(None);
                    }
                }
                (RenderingState::BeforeRendering, _) => {
                    drawn.0.began.set(Some(Instant::now()));
                    if let Some(told) = drawn.0.on_frame.borrow_mut().as_mut() {
                        told(drawn.0.took.get());
                    }
                    let more = drawn
                        .0
                        .before
                        .borrow_mut()
                        .as_mut()
                        .is_some_and(|before| before());
                    drawn.0.more.set(more);
                    if let (Some((card, page)), Some(window)) = (&mut card, weak.upgrade()) {
                        let mut wanted = wanted(&window);
                        wanted.still |= drawn.0.plain.get();
                        let new = if wanted.shown {
                            let left = drawn.0.wave.take().is_some();
                            if left {
                                page.forget();
                            }
                            drawn.draw(card, window.window(), wanted).map(|mut new| {
                                new.page.waved = left;
                                new
                            })
                        } else {
                            drawn.0.moves.borrow_mut().leave();
                            drawn.draw_page(page, window.window(), &wanted)
                        };
                        if let Some(mut new) = new {
                            new.plain = drawn.0.plain.get();
                            show(&window, new);
                        }
                    }
                }
                (RenderingState::AfterRendering, _) => {
                    let took = drawn.0.began.take().map(|began| began.elapsed());
                    drawn.0.took.set(took.unwrap_or_default());
                    if drawn.0.moving.get() || drawn.0.more.get() {
                        drawn.again();
                    }
                }
                _ => {}
            });
        this
    }

    fn draw(&self, card: &mut Card, window: &Window, mut wanted: Wanted) -> Option<Drawn> {
        let this = &self.0;
        let mut moves = this.moves.borrow_mut();
        if moves.is_still() != wanted.still {
            moves.keep_still(wanted.still);
        }
        moves.follows_mouse = wanted.follows_mouse;
        self.follow_banner(card, &mut moves, wanted.banner, wanted.by_hand);
        // A person with no banner to show never gets the last one's.
        let bare = !wanted.marked && !moves.has_banner;
        let dropped = bare && card.drop_banner();
        if bare {
            wanted.look.person = 0.0;
        }
        moves.become_like(wanted.look, wanted.marked);
        (moves.squares, moves.face) = (wanted.squares, wanted.face);
        moves.feel(wanted.mood);
        this.moving.set(moves.go_on(wanted.in_use));
        let now = Instant::now();
        if let Some(last) = this.last.replace(this.moving.get().then_some(now)) {
            moves.advance(now - last);
        }

        let (size, scale) = (window.size(), window.scale_factor());
        this.part.set(wanted.part);
        let room = Room {
            size: [size.width, size.height],
            scale: wanted.part * scale,
        };
        let new = card.draw(room, &moves);
        Some(Drawn {
            cloth: new.cloth,
            banner: new.banner.or(dropped.then(Image::default)),
            mark: self.mark(logo::point_for(MARK * room.scale), &moves),
            ..Drawn::default()
        })
    }

    /// What's on the page once Xovê is open. It's drawn whenever the window is, and asks for that only while something
    /// moves.
    fn draw_page(&self, card: &mut PageCard, window: &Window, wanted: &Wanted) -> Option<Drawn> {
        let this = &self.0;
        let mut wave = this.wave.borrow_mut();
        if !wanted.page.home {
            this.page.borrow_mut().leave();
        }
        if !wanted.page.home && wanted.page.goes.is_none() && wave.is_none() {
            this.moving.set(false);
            this.last.set(None);
            return None;
        }
        let now = Instant::now();
        // After a while with nothing drawn it goes on from where it was.
        let by = this
            .last
            .replace(Some(now))
            .map_or(Duration::ZERO, |last| now - last);
        let mut page = this.page.borrow_mut();
        let by = by.min(Duration::from_millis(100));
        let rings = page.advance(&wanted.page, by, wanted.still);
        if let Some(wave) = wave.as_mut().filter(|wave| wave.before.is_none()) {
            wave.since += by.as_secs_f32();
        }
        if wave.is_some() {
            page.is_whole();
        }
        let waved = wave.as_ref().is_some_and(Wave::is_over);
        if waved {
            *wave = None;
        }
        let moves = rings || wave.is_some() || page.settles(&wanted.page);
        // Once more after it ends, to let go of what it had.
        this.moving.set(moves || waved);
        if !moves && wanted.in_use && !wanted.still && !this.waits.replace(true) {
            let again = self.clone();
            Timer::single_shot(CLOTH, move || {
                again.0.waits.set(false);
                again.again();
            });
        }
        let size = window.size();
        let size = [size.width, size.height];
        let mut page = card.draw(size, window.scale_factor(), &wanted.page, &page, wave.as_mut());
        page.waved = waved;
        Some(Drawn {
            page,
            ..Drawn::default()
        })
    }

    /// Works out its colours when it's another one, or can't be shown.
    fn follow_banner(&self, card: &mut Card, moves: &mut Moves, banner: Option<Image>, by_hand: bool) {
        let mut last = self.0.banner.borrow_mut();
        if *last == banner {
            return;
        }
        let whole = banner
            .as_ref()
            .and_then(Image::to_rgba8_premultiplied)
            .and_then(|picture| banner::whole(&picture));
        if let Some(whole) = &whole
            && let Some(squares) = banner::squares(whole)
        {
            let swaps = moves.has_banner && !by_hand && moves.swap_banner();
            card.take_banner(whole, &squares, swaps);
            if !moves.has_banner {
                moves.show_banner(true);
            }
        } else {
            moves.show_banner(false);
        }
        *last = banner;
    }

    /// The logo, when it isn't as it was.
    fn mark(&self, point: u32, moves: &Moves) -> Option<Image> {
        let part = |of: f32| (of * 255.0).round() as u8;
        // As many steps as can be seen: the corners have 28, and the light more.
        let open = (moves.open() * 28.0).round() / 28.0;
        let mark = (point, part(open), part(moves.lit), part(moves.logo_came));
        if self.0.mark.replace(Some(mark)) == Some(mark) {
            return None;
        }
        Some(Image::from_rgba8_premultiplied(logo::logo(
            point,
            open,
            moves.lit,
            moves.logo_came,
        )))
    }

    /// Goes from the page that was `before` to the one that's there now, with a wave from this place in the window. False
    /// without a graphics card. `along`: it goes before a stream on its way to the stage. `whole`: the page before had no bar,
    /// so it's taken from there too.
    pub fn wave(&self, before: Picture, from: [f32; 2], tones: [Color; 2], along: bool, whole: bool) -> bool {
        if self.0.draws.get() {
            *self.0.wave.borrow_mut() = Some(Wave::new(before, from, tones, along, whole));
            self.again();
        }
        self.0.draws.get()
    }

    /// Told before each frame how long the last one took to make, to measure them.
    pub fn on_frame(&self, told: impl FnMut(Duration) + 'static) {
        *self.0.on_frame.borrow_mut() = Some(Box::new(told));
    }

    /// Given the graphics card once the window has one, for whatever else is drawn on it. A window has only one place
    /// for this, and it's here.
    pub fn on_card(&self, told: impl FnMut(Option<(&wgpu::Device, &wgpu::Queue)>) + 'static) {
        *self.0.on_card.borrow_mut() = Some(Box::new(told));
    }

    /// Draws with the window, before each of its frames.
    pub fn before(&self, before: impl FnMut() -> bool + 'static) {
        *self.0.before.borrow_mut() = Some(Box::new(before));
    }

    /// Where the mouse is in the window, in Slint's pixels, or nothing when it left.
    pub fn point(&self, at: Option<[f32; 2]>) {
        let part = self.0.part.get();
        self.0
            .moves
            .borrow_mut()
            .point(at.map(|at| at.map(|along| along / part)));
    }

    /// A press where the mouse is.
    pub fn press(&self) {
        self.0.moves.borrow_mut().press();
    }

    /// Something changed that Slint can't see: it draws the window again.
    pub fn again(&self) {
        (self.0.window)(&Window::request_redraw);
    }
}

/// Puts the background behind a window that has `Scene`, `Place` and `Mood` from `scene.slint`: this crate's own, or the
/// app's.
#[macro_export]
macro_rules! background_of {
    ($window:expr) => {{
        use slint::Global as _;
        let background = $crate::Background::behind(
            $window,
            |window| {
                let scene = Scene::get(window);
                let banner = scene.get_banner_of();
                let squares = Squares::get(window);
                let (away, goes) = (squares.get_away(), squares.get_goes());
                let quiet = if squares.get_in_person() {
                    squares.get_person()
                } else if away {
                    squares.get_words()
                } else {
                    squares.get_quiet()
                };
                let (card, bar, stage) = (squares.get_card(), squares.get_bar(), squares.get_stage());
                let people = squares.get_people();
                let page = $crate::PageWanted {
                    home: squares.get_home(),
                    person: squares.get_in_person(),
                    part: App::get(window).get_part(),
                    quiet: quiet
                        .on
                        .then_some([quiet.left, quiet.top, quiet.right, quiet.bottom]),
                    fades: quiet.fades,
                    goes: goes.on.then(|| $crate::Goes {
                        card: if squares.get_home() && !away {
                            [card.width, card.height]
                        } else {
                            [0.0; 2]
                        },
                        corner: card.corner,
                        grows: [card.x, card.y, card.wide, card.tall],
                        dot: squares.get_dot() - bar.y,
                    }),
                    bar: [bar.x, bar.y, bar.width, bar.height],
                    bar_corner: bar.corner,
                    people: [people.x, people.y, people.width, people.height],
                    streams: if away && stage.on {
                        let tiles = squares.get_streams();
                        slint::Model::iter(&tiles)
                            .filter(|one| one.on)
                            .map(|one| $crate::StreamPlace {
                                id: one.id.into(),
                                place: [one.x, one.y, one.width, one.height],
                                corner: one.corner,
                                lit: one.lit,
                                light: one.light.to_wgpu_30_texture(),
                                light_place: [one.light_x, one.light_y, one.light_width, one.light_height],
                            })
                            .collect()
                    } else {
                        vec![]
                    },
                };
                let theirs = matches!(scene.get_place(), Place::Person | Place::Profile);
                $crate::Wanted {
                    shown: scene.get_shown(),
                    in_use: scene.get_in_use(),
                    still: scene.get_still(),
                    look: match scene.get_place() {
                        Place::Opening => $crate::Look::OPENING,
                        Place::SignIn => $crate::Look::SIGN_IN,
                        Place::Browser => $crate::Look::BROWSER,
                        Place::Person => $crate::Look::PERSON,
                        Place::Ask => $crate::Look::ASK,
                        Place::Pending => $crate::Look::PENDING,
                        Place::Profile => $crate::Look::PROFILE,
                        Place::Stopped => $crate::Look::STOPPED,
                    },
                    mood: match scene.get_mood() {
                        MarkMood::Calm => $crate::Mood::Calm,
                        MarkMood::Working => $crate::Mood::Working,
                        MarkMood::Trying => $crate::Mood::Trying,
                        MarkMood::Out => $crate::Mood::Out,
                    },
                    marked: !theirs,
                    banner: (theirs && banner.size().width > 0).then_some(banner),
                    squares: scene.get_squares(),
                    face: scene.get_face(),
                    by_hand: scene.get_by_hand(),
                    follows_mouse: scene.get_follows_mouse(),
                    part: scene.get_part(),
                    page,
                }
            },
            |window, new| {
                let scene = Scene::get(window);
                if let Some(cloth) = new.cloth {
                    scene.set_cloth(cloth);
                }
                if let Some(banner) = new.banner {
                    scene.set_banner(banner);
                }
                if let Some(mark) = new.mark {
                    scene.set_mark(mark);
                }
                let (squares, page) = (Squares::get(window), new.page);
                squares.set_plain(new.plain);
                if let Some(cloth) = page.cloth {
                    squares.set_cloth(cloth);
                }
                if let Some(on_card) = page.on_card {
                    squares.set_on_card(on_card);
                }
                if let Some(in_bar) = page.in_bar {
                    squares.set_in_bar(in_bar);
                }
                if let Some(wave) = page.wave {
                    squares.set_wave(wave);
                }
                if page.waved {
                    squares.set_waves(false);
                    squares.set_wave(slint::Image::default());
                }
                if page.begun && !squares.get_begun() {
                    squares.set_begun(true);
                }
            },
        );
        let (waves, window) = (background.clone(), slint::ComponentHandle::as_weak($window));
        Squares::get($window).on_start_wave(move |before, x, y, one, other, along, whole| {
            let Some(picture) = before.to_rgba8() else { return };
            if waves.wave(picture, [x, y], [one, other], along, whole)
                && let Some(window) = window.upgrade()
            {
                // Its first picture comes in the same frame, before anything is drawn.
                Squares::get(&window).set_waves(true);
            }
        });
        let again = background.clone();
        Scene::get($window).on_wake(move || again.again());
        background
    }};
}
