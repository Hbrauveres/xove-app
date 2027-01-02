//! The small picture's window over the other programs. It's as big as the free part of its screen, and see-through but
//! for the picture and its row: nothing of it has to move or change size while they do. It's made while there's
//! something to watch, hidden, so it's ready when it has to show.
use crate::{
    App, Floating, OverWindow, Pip, frame,
    place::{Rect, Screen},
};
use slint::{
    ComponentHandle, Global, LogicalPosition, PhysicalSize, RenderingState, Timer, TimerMode,
    platform::WindowEvent, winit_030::WinitWindowAccessor,
};
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::Duration,
};
use xove_core::{
    pip::{Area, Kept},
    tiles::Tile,
};

mod pane;
pub use pane::{Pane, Use, is_another_in_use};

/// How often it's looked at where the mouse is: over what isn't drawn it belongs to the program under it.
const LOOKS: Duration = Duration::from_millis(30);
/// An open menu goes this many looks after the mouse left all of it: a press out there is the other program's, and never
/// heard here.
const MENU_STAYS: u32 = 27;
/// And, in looks, how often whether the screens are still the same.
const SCREENS: u32 = 33;
const FADES: Duration = Duration::from_millis(200);

/// Where the small picture can go.
pub enum Desk {
    /// Windows' own screens.
    Windows,
    /// Made up, and with nothing on a real one.
    #[cfg(test)]
    Made(Rc<std::cell::RefCell<Vec<Screen>>>),
}

impl Desk {
    fn screens(&self) -> Vec<Screen> {
        match self {
            Self::Windows => frame::screens(),
            #[cfg(test)]
            Self::Made(screens) => screens.borrow().clone(),
        }
    }
}

pub struct Over {
    pub window: OverWindow,
    desk: Desk,
    pane: OnceCell<Pane>,
    on: Cell<Option<Screen>>,
    /// The one it was dragged to, when that isn't Xovê's: by its corner.
    home: Cell<Option<[i32; 2]>>,
    shown: Cell<bool>,
    /// Where on it the mouse has it, once it was dragged to another screen.
    held: Cell<Option<[f32; 2]>>,
    /// Its first picture isn't drawn yet.
    waits: Cell<bool>,
    left_out: Cell<bool>,
    looks: Timer,
    looked: Cell<u32>,
    /// For how many looks the mouse isn't on anything while a menu is open.
    left: Cell<u32>,
    fades: Timer,
    /// I share a whole screen now.
    shares: Box<dyn Fn() -> bool>,
    /// Whether it's out of what I share.
    tells: Box<dyn Fn(bool)>,
}

/// A point of the screens, as one of the window over this one.
fn local(at: [f32; 2], screen: &Screen) -> [f32; 2] {
    let scale = screen.scale as f32;
    [
        (at[0] - screen.free.x as f32) / scale,
        (at[1] - screen.free.y as f32) / scale,
    ]
}

/// The corner of what's drawn of a window, on the screens.
pub fn corner_of(window: &slint::Window) -> [f32; 2] {
    let inner = window.with_winit_window(|under| under.inner_position().ok());
    let [x, y] = inner.flatten().map_or_else(
        || {
            let at = window.position();
            [at.x, at.y]
        },
        |at| [at.x, at.y],
    );
    [x as f32, y as f32]
}

fn is_in(at: [i32; 2], place: Rect) -> bool {
    at[0] >= place.x && at[0] < place.x + place.width && at[1] >= place.y && at[1] < place.y + place.height
}

/// How much of a window is on a screen.
fn shared(one: Rect, other: Rect) -> i64 {
    let along = |at: i32, long: i32, other: i32, other_long: i32| {
        i64::from(((at + long).min(other + other_long) - at.max(other)).max(0))
    };
    along(one.x, one.width, other.x, other.width) * along(one.y, one.height, other.y, other.height)
}

fn area(screen: &Screen) -> Area {
    let scale = screen.scale as f32;
    Area {
        size: [screen.free.width, screen.free.height].map(|side| side as f32 / scale),
        top: 0.0,
        part: 1.0,
        bar: [0.0; 4],
        row: 0.0,
    }
}

impl Over {
    /// `steps` is called before each of its frames, and says whether there's another one.
    pub fn new(
        desk: Desk,
        steps: impl Fn() -> bool + 'static,
        shares: impl Fn() -> bool + 'static,
        tells: impl Fn(bool) + 'static,
    ) -> Result<Rc<Self>, slint::PlatformError> {
        let this = Rc::new(Self {
            window: OverWindow::new()?,
            desk,
            pane: OnceCell::new(),
            on: Cell::default(),
            home: Cell::default(),
            shown: Cell::default(),
            held: Cell::default(),
            waits: Cell::default(),
            left_out: Cell::default(),
            looks: Timer::default(),
            looked: Cell::default(),
            left: Cell::default(),
            fades: Timer::default(),
            shares: Box::new(shares),
            tells: Box::new(tells),
        });
        let (weak, more) = (Rc::downgrade(&this), Cell::new(false));
        // Refused only where there's no graphics card, as in the tests.
        let _ = this
            .window
            .window()
            .set_rendering_notifier(move |state, _| match state {
                RenderingState::BeforeRendering => more.set(steps()),
                RenderingState::AfterRendering => {
                    let Some(this) = weak.upgrade() else { return };
                    if more.get() {
                        this.window.window().request_redraw();
                    }
                    if this.waits.get() {
                        let weak = weak.clone();
                        // Once it's on its way to the screen.
                        Timer::single_shot(Duration::ZERO, move || {
                            if let Some(this) = weak.upgrade() {
                                this.uncover();
                            }
                        });
                    }
                }
                _ => {}
            });
        // Nobody closes it but Xovê.
        this.window
            .window()
            .on_close_requested(|| slint::CloseRequestResponse::KeepWindowShown);
        Ok(this)
    }

    /// Makes the real window, hidden, on Xovê's screen. False: it can't be one that's over the others.
    pub async fn opens(self: &Rc<Self>, near: Option<Screen>) -> bool {
        if !matches!(self.desk, Desk::Windows) {
            return true;
        }
        let Ok(under) = self.window.window().winit_window().await else {
            return false;
        };
        let Some(pane) = Pane::take(&under, Use::Never) else {
            return false;
        };
        let _ = self.pane.set(pane);
        if let Some(screen) = near.or_else(|| self.desk.screens().into_iter().next()) {
            self.put_on(screen);
        }
        self.window.show().is_ok()
    }

    /// Whether its screens are the real ones, as Xovê's window is.
    pub fn is_real(&self) -> bool {
        matches!(self.desk, Desk::Windows)
    }

    pub fn pip(&self) -> Pip<'_> {
        Pip::get(&self.window)
    }

    pub fn screen(&self) -> Option<Screen> {
        self.on.get()
    }

    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    pub fn at(&self) -> Tile {
        let at = self.window.get_pip_at();
        [at.x, at.y, at.width, at.height]
    }

    pub fn area(&self) -> Area {
        // `part` follows a new screen a moment later.
        let part = App::get(&self.window).get_step();
        Area {
            part,
            ..self.on.get().map_or(area(&PLAIN), |screen| area(&screen))
        }
    }

    /// The screen it was dragged to and its corner, for the next time. None: it's on Xovê's.
    pub fn home(&self) -> Option<[i32; 2]> {
        self.home.get()
    }

    pub fn lives_on(&self, home: Option<[i32; 2]>) {
        self.home.set(home);
    }

    /// Xovê's screen: the one with most of its window.
    pub fn screen_of(&self, xove: Rect) -> Option<Screen> {
        let screens = self.desk.screens();
        let best = screens.iter().max_by_key(|screen| shared(xove, screen.whole));
        best.filter(|screen| shared(xove, screen.whole) > 0)
            .or(screens.iter().find(|screen| screen.main))
            .or(screens.first())
            .copied()
    }

    /// Over the other programs, on the screen it was dragged to or on Xovê's. It's seen with its first picture: it fades
    /// in then, but for one that comes from somewhere, which is on its way already.
    pub fn comes(self: &Rc<Self>, xove: Screen) {
        let screens = self.desk.screens();
        let home = self.home.get();
        let there = screens
            .iter()
            .find(|screen| Some([screen.whole.x, screen.whole.y]) == home);
        self.put_on(*there.unwrap_or(&xove));
        self.shown.set(true);
        self.closes_menus();
        self.stays_out();
        self.draws_first();
        let (weak, looks) = (Rc::downgrade(self), &self.looks);
        looks.start(TimerMode::Repeated, LOOKS, move || {
            if let Some(this) = weak.upgrade() {
                this.look();
            }
        });
    }

    /// Fades in instead of being there from its first picture on.
    pub fn waits_to_fade(&self) {
        self.pip().set_waits(true);
    }

    fn draws_first(self: &Rc<Self>) {
        self.waits.set(true);
        self.window.window().request_redraw();
        if self.pane.get().is_none() {
            // Nobody draws it.
            let this = self.clone();
            Timer::single_shot(Duration::ZERO, move || this.uncover());
        }
    }

    fn uncover(self: &Rc<Self>) {
        if !self.waits.take() || !self.shown.get() {
            return;
        }
        if let Some(pane) = self.pane.get() {
            pane.cover(false);
        }
        let pip = self.pip();
        if pip.get_waits() {
            pip.set_fades(true);
            pip.set_waits(false);
            let weak = Rc::downgrade(self);
            self.fades.start(TimerMode::SingleShot, FADES, move || {
                if let Some(this) = weak.upgrade() {
                    this.pip().set_fades(false);
                }
            });
        }
    }

    pub fn hides(&self) {
        self.looks.stop();
        self.shown.set(false);
        self.waits.set(false);
        self.closes_menus();
        self.pip().set_waits(false);
        if let Some(pane) = self.pane.get() {
            pane.cover(true);
            pane.lets_the_mouse_past(true);
        }
        self.stays_out();
    }

    /// With Xovê's own: while this one is open, the program goes on.
    pub fn closes(&self) {
        self.hides();
        let _ = self.window.hide();
    }

    fn put_on(&self, screen: Screen) {
        let same = self.on.replace(Some(screen)) == Some(screen);
        let app = App::get(&self.window);
        let scale = screen.scale as f32;
        app.set_width(screen.whole.width as f32 / scale);
        app.set_height(screen.whole.height as f32 / scale);
        let size = PhysicalSize::new(screen.free.width as u32, screen.free.height as u32);
        if let Some(pane) = self.pane.get() {
            // Twice: going to a screen of another scale changes the size Windows gives it.
            pane.put(screen.free);
            if !same {
                pane.put(screen.free);
                self.window.window().set_size(size);
                pane.put(screen.free);
            }
        } else if !same {
            let (window, scale_factor) = (self.window.window(), scale);
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
            window.set_size(slint::LogicalSize::new(
                size.width as f32 / scale,
                size.height as f32 / scale,
            ));
        }
    }

    fn look(self: &Rc<Self>) {
        self.stays_out();
        if !self.window.get_dragged() {
            // Also when it was put back.
            self.forgets_the_way();
        }
        if let Some(pane) = self.pane.get()
            && let (Some(mouse), Some(screen)) = (pane::mouse(), self.on.get())
        {
            let [x, y] = local(mouse.map(|side| side as f32), &screen);
            let takes = self.window.invoke_takes(x, y);
            pane.lets_the_mouse_past(!takes);
            self.menu_waits(takes);
            self.goes_along(mouse);
        }
        self.looked.set(self.looked.get().wrapping_add(1));
        if self.looked.get().is_multiple_of(SCREENS) {
            self.follows_the_screens();
        }
    }

    /// A look, with the mouse on something of it or not.
    pub fn menu_waits(&self, is_on_it: bool) {
        let left = if is_on_it || !Floating::get(&self.window).get_menu_open() {
            0
        } else {
            self.left.get() + 1
        };
        self.left.set(left);
        if left >= MENU_STAYS {
            self.left.set(0);
            self.closes_menus();
        }
    }

    fn closes_menus(&self) {
        let floating = Floating::get(&self.window);
        if floating.get_menu_open() {
            floating.set_close_menu(floating.get_close_menu() + 1);
        }
    }

    /// A screen was unplugged, or changed its size, or its taskbar moved.
    pub fn follows_the_screens(self: &Rc<Self>) {
        let Some(had) = self.on.get().filter(|_| !self.window.get_dragged()) else {
            return;
        };
        let screens = self.desk.screens();
        let there = screens
            .iter()
            .find(|screen| (screen.whole.x, screen.whole.y) == (had.whole.x, had.whole.y));
        let there = there.or(screens.iter().find(|screen| screen.main));
        if let Some(there) = there.or(screens.first()).filter(|there| **there != had) {
            self.put_on(*there);
        }
    }

    /// Out of what I share of a screen, or everybody would see it there. Only then: it's out of my screenshots too.
    fn stays_out(&self) {
        let shares = self.shown.get() && (self.shares)();
        let out = self.pane.get().map_or(shares, |pane| pane.leave_out(shares));
        if self.left_out.replace(out) != out {
            (self.tells)(out);
        }
    }

    /// Dragged to another screen: its window goes there too, and it stays under the mouse.
    pub fn goes_along(self: &Rc<Self>, mouse: [i32; 2]) {
        let Some(from) = self.on.get().filter(|_| self.window.get_dragged()) else {
            return;
        };
        let screens = self.desk.screens();
        let to = screens.iter().find(|screen| is_in(mouse, screen.free));
        let Some(to) = to.copied().filter(|to| *to != from) else {
            return;
        };
        let mouse = mouse.map(|side| side as f32);
        let pip = self.pip();
        // Where it was taken, and where on it that is: the mouse goes on past the screen's edge, and it doesn't.
        let taken = [self.window.get_taken_x(), self.window.get_taken_y()];
        let was = self.area().rest(kept(&pip), pip.get_shape());
        let part = self
            .held
            .get()
            .unwrap_or_else(|| [0, 1].map(|side| (taken[side] - was[side]) / was[side + 2].max(1.0)));
        self.held.set(Some(part));
        if let Some(pane) = self.pane.get() {
            pane.cover(true);
        }
        self.put_on(to);
        let new = local(mouse, &to);
        let rest = self.area().rest(kept(&pip), pip.get_shape());
        let aside =
            |side: usize| new[side] - part[side] * rest[side + 2] - rest[side] - (new[side] - taken[side]);
        pip.set_aside_x(aside(0));
        pip.set_aside_y(aside(1));
        let position = LogicalPosition::new(new[0], new[1]);
        self.window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        self.draws_first();
    }

    fn forgets_the_way(&self) {
        if self.held.take().is_some() {
            self.pip().set_aside_x(0.0);
            self.pip().set_aside_y(0.0);
        }
    }

    /// Let go: this is its screen from now on. Xovê's own isn't remembered, so it goes along when Xovê moves.
    pub fn let_go(&self, xove: Option<Screen>) {
        self.forgets_the_way();
        let there = self
            .on
            .get()
            .filter(|there| Some(there.whole) != xove.map(|xove| xove.whole));
        self.home.set(there.map(|there| [there.whole.x, there.whole.y]));
    }

    #[cfg(test)]
    pub fn is_left_out(&self) -> bool {
        self.left_out.get()
    }
}

/// Until its first screen is known.
const PLAIN: Screen = Screen {
    whole: Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    },
    free: Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    },
    scale: 1.0,
    main: true,
};

pub fn kept(pip: &Pip) -> Kept {
    Kept {
        size: pip.get_size(),
        at: [pip.get_across(), pip.get_down()],
    }
}
