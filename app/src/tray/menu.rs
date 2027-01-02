//! The menu of the icon: a window of our own, made ahead and hidden, so it's there as soon as it's asked for. It's the one
//! in use while it's open, and closes when it isn't any more.
use crate::{
    TrayMenu, frame,
    over::{Pane, Use},
    place::{Rect, Screen},
};
use slint::{
    ComponentHandle, PhysicalSize, Timer,
    winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent},
};
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::Duration,
};

/// Between it and the icon, or the edge of the screen.
const AWAY: f64 = 8.0;
/// If it isn't drawn by then it shows all the same.
const DRAWN: Duration = Duration::from_millis(200);

pub struct Menu {
    pub window: TrayMenu,
    pane: OnceCell<Pane>,
    /// It's asked for, and its first picture isn't drawn yet. By the keyboard or not.
    waits: Cell<Option<bool>>,
    /// What it's beside.
    icon: Cell<Option<Rect>>,
}

/// Where the menu goes, in the screens' own pixels: beside the icon, towards the middle of the screen, and all of it in
/// sight. `size` is the menu's own, without its shadow.
fn place(icon: Rect, size: [i32; 2], screen: &Screen) -> [i32; 2] {
    let (free, away) = (screen.free, (AWAY * screen.scale).round() as i32);
    let [wide, tall] = size;
    let (right, foot) = (free.x + free.width, free.y + free.height);
    let middle = [icon.x + icon.width / 2, icon.y + icon.height / 2];
    let across = middle[0] - wide / 2;
    let along = middle[1] - tall / 2;
    // The icon is on the taskbar, which can be at any side, or in the small window of those that are hidden.
    let [x, y] = if middle[0] < free.x {
        [free.x + away, along]
    } else if middle[0] >= right {
        [right - away - wide, along]
    } else if middle[1] < free.y {
        [across, free.y + away]
    } else {
        let over = icon.y.min(foot) - away - tall;
        // Without room over it, as when the taskbar hides by itself at the top.
        let under = icon.y + icon.height + away;
        [across, if over >= free.y + away { over } else { under }]
    };
    let inside = |at: i32, long: i32, from: i32, to: i32| at.min(to - away - long).max(from + away);
    [inside(x, wide, free.x, right), inside(y, tall, free.y, foot)]
}

/// How big it is there, when its own height is `tall`: smaller only where the screen has no room for it.
fn part(tall: f64, screen: &Screen) -> f32 {
    let room = f64::from(screen.free.height) / screen.scale - 2.0 * AWAY;
    (room / tall).min(1.0) as f32
}

/// The screen an icon is on. One that was just unplugged may still have it.
fn screen_of(icon: Rect, screens: &[Screen]) -> Option<Screen> {
    let [x, y] = [icon.x + icon.width / 2, icon.y + icon.height / 2];
    let has = |screen: &&Screen| {
        let whole = screen.whole;
        (whole.x..whole.x + whole.width).contains(&x) && (whole.y..whole.y + whole.height).contains(&y)
    };
    let main = || screens.iter().find(|screen| screen.main);
    screens
        .iter()
        .find(has)
        .or_else(main)
        .or(screens.first())
        .copied()
}

impl Menu {
    pub fn new(see_through: bool) -> Result<Rc<Self>, slint::PlatformError> {
        let this = Rc::new(Self {
            window: TrayMenu::new()?,
            pane: OnceCell::new(),
            waits: Cell::default(),
            icon: Cell::default(),
        });
        this.window.set_see_through(see_through);
        let weak = Rc::downgrade(&this);
        this.window.on_closes(move || {
            // Asked for again while it was on its way out, it stays.
            let over = |this: &Rc<Self>| !this.window.get_on() && this.waits.get().is_none();
            if let Some(this) = weak.upgrade().filter(over) {
                this.hides();
            }
        });
        let weak = Rc::downgrade(&this);
        this.window.on_resized(move || {
            if let Some(this) = weak.upgrade().filter(|this| this.window.get_on()) {
                this.fits_again();
            }
        });
        this.window
            .window()
            .on_close_requested(|| slint::CloseRequestResponse::KeepWindowShown);
        Ok(this)
    }

    /// Makes the real window, and doesn't show it.
    pub async fn is_made(self: &Rc<Self>) -> bool {
        if self.pane.get().is_some() {
            return true;
        }
        let Ok(under) = self.window.window().winit_window().await else {
            return false;
        };
        let Some(pane) = Pane::take(&under, Use::Takes) else {
            return false;
        };
        if !self.window.get_see_through() {
            pane.is_rounded();
        }
        if self.pane.set(pane).is_err() {
            // Made twice at once: the first one is it.
            return true;
        }
        let weak = Rc::downgrade(self);
        self.window.window().on_winit_window_event(move |_, event| {
            let Some(this) = weak.upgrade() else {
                return EventResult::Propagate;
            };
            match event {
                WindowEvent::Focused(false) if this.waits.get().is_none() => this.window.set_on(false),
                WindowEvent::RedrawRequested if this.waits.get().is_some() => {
                    let weak = Rc::downgrade(&this);
                    // Once it's drawn.
                    Timer::single_shot(Duration::ZERO, move || {
                        if let Some(this) = weak.upgrade() {
                            this.comes();
                        }
                    });
                }
                _ => {}
            }
            EventResult::Propagate
        });
        true
    }

    /// Beside the icon, or where the mouse is when Windows doesn't say where that one is.
    pub async fn opens(self: Rc<Self>, icon: Rect, by_keys: bool) {
        if !self.is_made().await {
            return;
        }
        let (Some(pane), Some(screen)) = (self.pane.get(), screen_of(icon, &frame::screens())) else {
            return;
        };
        pane.cover(true);
        self.icon.set(Some(icon));
        let there = self.fits(icon, &screen);
        // Twice: going to a screen of another scale changes the size Windows gives it.
        pane.put(there);
        pane.put(there);
        let size = PhysicalSize::new(there.width as u32, there.height as u32);
        self.window.window().set_size(size);
        self.waits.set(Some(by_keys));
        if self.window.show().is_err() {
            return;
        }
        pane.put(there);
        self.window.window().request_redraw();
        let weak = Rc::downgrade(&self);
        Timer::single_shot(DRAWN, move || {
            if let Some(this) = weak.upgrade() {
                this.comes();
            }
        });
    }

    /// Its size there, and the place of its whole window.
    pub fn fits(&self, icon: Rect, screen: &Screen) -> Rect {
        let window = &self.window;
        window.set_part(1.0);
        let around = f64::from(window.get_around());
        let part = part(f64::from(window.get_tall()) - 2.0 * around, screen);
        window.set_part(part);
        let real = |side: f64| (side * screen.scale).ceil() as i32;
        let [wide, tall] = [window.get_wide(), window.get_tall()].map(f64::from);
        let size = [wide - 2.0 * around, tall - 2.0 * around].map(real);
        let [x, y] = place(icon, size, screen);
        let edge = (around * screen.scale).round() as i32;
        Rect {
            x: x - edge,
            y: y - edge,
            width: real(wide),
            height: real(tall),
        }
    }

    /// A row came or went while it's open.
    fn fits_again(&self) {
        let (Some(pane), Some(icon)) = (self.pane.get(), self.icon.get()) else {
            return;
        };
        if let Some(screen) = screen_of(icon, &frame::screens()) {
            let there = self.fits(icon, &screen);
            pane.put(there);
            let size = PhysicalSize::new(there.width as u32, there.height as u32);
            self.window.window().set_size(size);
        }
    }

    /// As `opens`, and it stays hidden from the screen.
    #[cfg(test)]
    pub fn draws(&self, icon: Rect, screen: &Screen, by_keys: bool) {
        let pane = self.pane.get().unwrap();
        pane.cover(true);
        let there = self.fits(icon, screen);
        pane.put(there);
        let size = PhysicalSize::new(there.width as u32, there.height as u32);
        self.window.window().set_size(size);
        self.window.show().unwrap();
        self.window.invoke_opens(by_keys);
    }

    /// Seen from now on, and the one in use.
    fn comes(&self) {
        let (Some(by_keys), Some(pane)) = (self.waits.take(), self.pane.get()) else {
            return;
        };
        pane.cover(false);
        pane.takes_the_keyboard();
        self.window.invoke_opens(by_keys);
    }

    fn hides(&self) {
        if let Some(pane) = self.pane.get() {
            pane.cover(true);
        }
        let _ = self.window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect { x, y, width, height }
    }

    fn screen(whole: Rect, free: Rect, scale: f64) -> Screen {
        Screen {
            whole,
            free,
            scale,
            main: true,
        }
    }

    const WHOLE: Rect = rect(0, 0, 1920, 1080);

    #[test]
    fn it_stands_beside_the_icon_at_any_side_of_the_screen() {
        let size = [268, 300];
        for (free, icon, there) in [
            // At the foot, the icon on the taskbar and then under the arrow, over it.
            (rect(0, 0, 1920, 1032), rect(1500, 1040, 24, 32), [1378, 724]),
            (rect(0, 0, 1920, 1032), rect(1500, 940, 40, 40), [1386, 632]),
            (rect(0, 48, 1920, 1032), rect(1500, 8, 24, 32), [1378, 56]),
            (rect(60, 0, 1860, 1080), rect(10, 600, 40, 40), [68, 470]),
            (rect(0, 0, 1860, 1080), rect(1870, 600, 40, 40), [1584, 470]),
            // In a corner it stays in sight.
            (rect(0, 0, 1920, 1032), rect(1890, 1040, 24, 32), [1644, 724]),
            (rect(60, 0, 1860, 1080), rect(10, 1040, 40, 40), [68, 772]),
            // The taskbar hides by itself, so the whole screen is free.
            (WHOLE, rect(1500, 1044, 24, 32), [1378, 736]),
            (WHOLE, rect(1500, 4, 24, 32), [1378, 44]),
        ] {
            let screen = screen(WHOLE, free, 1.0);
            assert_eq!(place(icon, size, &screen), there, "{free:?} {icon:?}");
        }
    }

    #[test]
    fn at_any_scale_all_of_it_is_on_the_screen() {
        for (width, height) in [(1280, 720), (1366, 768), (1920, 1080), (3840, 2160)] {
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                let bar = (48.0 * scale) as i32;
                let whole = rect(-width, 200, width, height);
                let screen = screen(whole, rect(-width, 200, width, height - bar), scale);
                let part = f64::from(part(420.0, &screen));
                assert!(part <= 1.0);
                let size = [268.0, 420.0].map(|side| (side * part * scale).floor() as i32);
                let icon = rect(-60, 200 + height - bar + 8, 32, 32);
                let [x, y] = place(icon, size, &screen);
                let free = screen.free;
                assert!(x > free.x && x + size[0] < free.x + free.width);
                assert!(
                    y > free.y && y + size[1] < free.y + free.height,
                    "{height} at {scale}"
                );
            }
        }
    }

    #[test]
    fn it_opens_on_the_icons_own_screen() {
        let right = Screen {
            main: false,
            ..screen(rect(1920, 0, 1280, 720), rect(1920, 0, 1280, 672), 1.5)
        };
        let screens = [screen(WHOLE, rect(0, 0, 1920, 1032), 1.0), right];
        assert_eq!(screen_of(rect(3000, 680, 24, 24), &screens), Some(right));
        assert_eq!(screen_of(rect(9000, 680, 24, 24), &screens), Some(screens[0]));
        assert_eq!(screen_of(rect(0, 0, 1, 1), &[]), None);
    }
}
