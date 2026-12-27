//! The background of the screens before Xovê is open: slow height lines in small squares that answer the mouse, with
//! Xovê's logo and a person's banner in squares too. What moves is in `moves.rs`; the logo in `logo.rs`; the rest is
//! drawn on the graphics card, by `card.rs` and `scene.wgsl`.
mod banner;
mod card;
mod logo;
mod moves;

pub use banner::whole as whole_banner;
pub use moves::{Look, Mood};

use card::{Card, Room};
use moves::Moves;
use slint::{ComponentHandle, GraphicsAPI, Image, RenderingState, Window};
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
    /// The lines sink under the mouse.
    pub follows_mouse: bool,
    /// How many of Slint's pixels one of the drawing's is.
    pub part: f32,
}

/// What it gives the window to show: only what's new.
#[derive(Default)]
pub struct Drawn {
    pub lines: Option<Image>,
    pub banner: Option<Image>,
    pub mark: Option<Image>,
}

/// Does something with the window, while there's one.
type WithWindow = Box<dyn Fn(&dyn Fn(&Window))>;
/// Told before each frame how long the last one took to make.
type OnFrame = Box<dyn FnMut(Duration)>;

#[derive(Clone)]
pub struct Background(Rc<Inner>);

struct Inner {
    window: WithWindow,
    moves: RefCell<Moves>,
    moving: Cell<bool>,
    /// How many of Slint's pixels one of the drawing's is.
    part: Cell<f32>,
    /// When it last moved.
    last: Cell<Option<Instant>>,
    banner: RefCell<Option<Image>>,
    /// The logo as it was drawn: its square, its corners, its light and how much of it has come.
    mark: Cell<Option<(u32, u8, u8, u8)>>,
    on_frame: RefCell<Option<OnFrame>>,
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
            part: Cell::new(1.0),
            last: Cell::default(),
            banner: RefCell::default(),
            mark: Cell::default(),
            on_frame: RefCell::default(),
            began: Cell::default(),
            took: Cell::default(),
        }));
        let (drawn, weak, mut card) = (this.clone(), window.as_weak(), None);
        // Other lines each time Xovê opens, and the same ones until it closes, even on a new card.
        let ground = RandomState::new().hash_one(0) as u32;
        // Refused only where there's no graphics card, as in the tests.
        let _ = window
            .window()
            .set_rendering_notifier(move |state, api| match (state, api) {
                (RenderingState::RenderingSetup, GraphicsAPI::WGPU30 { device, queue, .. }) => {
                    card = Some(Card::new(device, queue, ground));
                    drawn.0.banner.take();
                }
                (RenderingState::RenderingTeardown, _) => card = None,
                (RenderingState::BeforeRendering, _) => {
                    drawn.0.began.set(Some(Instant::now()));
                    if let Some(told) = drawn.0.on_frame.borrow_mut().as_mut() {
                        told(drawn.0.took.get());
                    }
                    if let (Some(card), Some(window)) = (&mut card, weak.upgrade()) {
                        let wanted = wanted(&window);
                        if let Some(new) = drawn.draw(card, window.window(), wanted) {
                            show(&window, new);
                        }
                    }
                }
                (RenderingState::AfterRendering, _) => {
                    let took = drawn.0.began.take().map(|began| began.elapsed());
                    drawn.0.took.set(took.unwrap_or_default());
                    if drawn.0.moving.get() {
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
        if !wanted.shown {
            this.moving.set(false);
            this.last.set(None);
            moves.leave();
            return None;
        }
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
            lines: new.lines,
            banner: new.banner.or(dropped.then(Image::default)),
            mark: self.mark(logo::point_for(MARK * room.scale), &moves),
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

    /// Told before each frame how long the last one took to make, to measure them.
    pub fn on_frame(&self, told: impl FnMut(Duration) + 'static) {
        *self.0.on_frame.borrow_mut() = Some(Box::new(told));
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
                }
            },
            |window, new| {
                let scene = Scene::get(window);
                if let Some(lines) = new.lines {
                    scene.set_lines(lines);
                }
                if let Some(banner) = new.banner {
                    scene.set_banner(banner);
                }
                if let Some(mark) = new.mark {
                    scene.set_mark(mark);
                }
            },
        );
        let again = background.clone();
        Scene::get($window).on_wake(move || again.again());
        background
    }};
}
