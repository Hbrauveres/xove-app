//! Xovê in Windows' tray: its icon and its menu, what closing the window means, and what Windows says for it meanwhile.
//! `xove_core::tray` decides; here it's only carried out.
//!
//! Nothing that comes from outside does more than open the window or the menu. What starts my microphone is a press in the
//! menu's own window, and goes through the same gate as the one in Xovê's.
mod icon;
mod kept;
mod menu;
pub mod notify;
mod starts;

pub use icon::TrayIcon;
pub use kept::Kept;
pub use notify::{Allows, Chosen};
pub use starts::{Registry, Starts, given};

use crate::{
    AppWindow, Chat, MyCamera, Showing, ThisComputer, TrayAbout, Voice,
    place::Rect,
    room,
    sharing::{Controls, stops_sharing},
    window,
};
use icon::{Icon, Pixels, Press};
use menu::Menu;
use notify::LastSaid;
use slint::{ComponentHandle, Global, Image, Model, Timer, TimerMode, Weak};
use std::{
    cell::{Cell, RefCell},
    io,
    rc::Rc,
    time::{Duration, SystemTime},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    live::Core,
    notify::Hearer,
    now::Now,
    tray::{Closing, Holds, Notices, Said, Says, Sends, Sign, closing, does, is_signed_out, room_of, tip},
    version::Standing,
};
use xove_design::{TraySign, tray_icon};

/// How often it's seen whether the window was last open too long ago. A PC that slept is noticed this late.
const LOOKS: Duration = Duration::from_hours(1);
/// The menu's window is made this long after Xovê's own, which comes first.
const MADE: Duration = Duration::from_secs(2);
/// The update's sign at the top of the menu, drawn for the sharpest screens.
const SIGN: u32 = 104;

/// Opens the icon, once there's someone to hear what's done to it.
type Opens = Box<dyn FnOnce(TraySign, &str, mpsc::UnboundedSender<Press>) -> io::Result<Box<dyn Icon>>>;

/// What the tray is made with. The tests have made-up ones.
pub struct Ways {
    pub icon: Opens,
    pub kept: Kept,
    pub chosen: Chosen,
    pub allows: Allows,
    pub starts: Option<Starts>,
    pub clock: fn() -> SystemTime,
    pub see_through: bool,
}

/// What it reaches: the API, and the room I'm in.
pub struct Reaches<'a> {
    pub work: &'a Handle,
    pub api: &'a Api,
    pub core: &'a Core,
    pub inside: &'a room::Inside,
}

/// Windows' own icon.
pub fn windows(sign: TraySign, tip: &str, heard: mpsc::UnboundedSender<Press>) -> io::Result<Box<dyn Icon>> {
    let icon = TrayIcon::new(sign, tip, move |press| {
        let _ = heard.send(press);
    })?;
    Ok(Box::new(icon))
}

/// Everything here is on the window's thread.
#[derive(Clone)]
pub struct Tray(Rc<Inside>);

struct Inside {
    window: Weak<AppWindow>,
    core: Core,
    work: Handle,
    api: Api,
    inside: room::Inside,
    news: watch::Receiver<Now>,
    /// None once Xovê ends, or when Windows gave none.
    icon: RefCell<Option<Box<dyn Icon>>>,
    menu: Rc<Menu>,
    kept: Kept,
    chosen: Chosen,
    allows: Allows,
    starts: Option<Starts>,
    clock: fn() -> SystemTime,
    sends: Cell<Sends>,
    too_old: Cell<bool>,
    notices: RefCell<Notices>,
    hearer: RefCell<Hearer>,
    said: LastSaid,
    /// Exit was pressed, and what isn't saved is asked about.
    exits: Cell<bool>,
    looks: Timer,
}

#[cfg(test)]
mod drawn;
#[cfg(test)]
pub mod tests;

fn drawn(sign: Sign) -> TraySign {
    match sign {
        Sign::Live => TraySign::Live,
        Sign::Update => TraySign::Update,
        Sign::SignedOut => TraySign::SignedOut,
        Sign::Notice => TraySign::Notice,
        Sign::InRoom => TraySign::InRoom,
        Sign::Out => TraySign::Out,
    }
}

/// `standing` is how this version stands.
pub fn connect(
    window: &AppWindow,
    reaches: Reaches,
    controls: &Controls,
    standing: watch::Receiver<Standing>,
    ways: Ways,
) -> Result<Tray, slint::PlatformError> {
    let core = reaches.core;
    let menu = Menu::new(ways.see_through)?;
    controls.are_in_the_menu(&menu.window);
    let tray = Tray(Rc::new(Inside {
        window: window.as_weak(),
        core: core.clone(),
        work: reaches.work.clone(),
        api: reaches.api.clone(),
        inside: reaches.inside.clone(),
        news: core.now(),
        icon: RefCell::default(),
        menu,
        kept: ways.kept,
        chosen: ways.chosen,
        allows: ways.allows,
        starts: ways.starts,
        clock: ways.clock,
        sends: Cell::default(),
        too_old: Cell::default(),
        notices: RefCell::default(),
        hearer: RefCell::default(),
        said: LastSaid::default(),
        exits: Cell::default(),
        looks: Timer::default(),
    }));
    let (tell, heard) = mpsc::unbounded_channel();
    let (sign, words) = tray.says_now();
    match (ways.icon)(drawn(sign), &words, tell) {
        Ok(icon) => drop(tray.0.icon.replace(Some(icon))),
        // Then the window's × ends Xovê: nothing would bring it back.
        Err(error) => eprintln!("Xovê has no icon in the tray: {error}"),
    }
    tray.listen(window);
    tray.listen_menu();
    tray.settings(window);
    tray.choices(window);
    let this = tray.clone();
    controls.follow_what_goes_out(move |sends| this.sends(sends));
    run(tray.clone().presses(heard));
    run(tray.clone().follows(core.now(), standing));
    let this = tray.clone();
    tray.0
        .looks
        .start(TimerMode::Repeated, LOOKS, move || this.look());
    Ok(tray)
}

fn run(what: impl Future<Output = ()> + 'static) {
    slint::spawn_local(what).expect("the window's thread is this one");
}

impl Tray {
    fn listen(&self, window: &AppWindow) {
        let this = self.clone();
        window.on_stays(move || this.closes());
        // Whatever was asked before is no longer what's wanted.
        let this = self.clone();
        window.on_close_pressed(move || this.0.exits.set(false));
        let this = self.clone();
        window.on_is_used(move || {
            this.0.notices.borrow_mut().opened();
            this.0.kept.seen((this.0.clock)());
            this.looks_if_its_allowed();
            this.shows();
        });
        let this = self.clone();
        window.on_share_lost_its_window(move || {
            if let Some(window) = this.0.window.upgrade()
                && window::is_away(&window)
            {
                this.says("Your share ended", "The window you shared was closed.");
            }
        });
    }

    fn listen_menu(&self) {
        let menu = &self.0.menu.window;
        let this = self.clone();
        menu.on_does(move |what| {
            let Some(window) = this.0.window.upgrade() else {
                return;
            };
            match what.as_str() {
                "stop" => stops_sharing(&window),
                "camera" => MyCamera::get(&window).invoke_turn_off(),
                "leave" => this.leaves(),
                "settings" => {
                    window::come_forward(&window);
                    if window.get_showing() == Showing::App {
                        window.invoke_open_mine();
                    }
                }
                "exit" => this.exits(&window),
                _ => window::come_forward(&window),
            }
        });
        let this = self.clone();
        menu.on_escaped(move || {
            if let Some(icon) = &*this.0.icon.borrow() {
                icon.takes_the_keyboard();
            }
        });
        let this = self.clone();
        Voice::get(menu).on_silence(move |silent| {
            if let Some(window) = this.0.window.upgrade() {
                Voice::get(&window).invoke_silence(silent);
                this.fills();
            }
        });
        let menu = self.0.menu.clone();
        Timer::single_shot(MADE, move || {
            run(async move {
                menu.is_made().await;
            });
        });
    }

    fn settings(&self, window: &AppWindow) {
        let mine = ThisComputer::get(window);
        mine.set_stays(self.0.kept.closes_to_tray());
        let this = self.clone();
        mine.on_close_to_tray(move |yes| this.0.kept.close_to_tray(yes));
        let this = self.clone();
        mine.on_look(move || this.shows_starts());
        let this = self.clone();
        mine.on_start_with_windows(move |on| {
            if let Some(Err(error)) = this.0.starts.as_ref().map(|starts| starts.turn(on)) {
                eprintln!("Start with Windows wasn't changed: {error}");
            }
            this.shows_starts();
        });
    }

    fn shows_starts(&self) {
        if let Some(window) = self.0.window.upgrade() {
            let on = self.0.starts.as_ref().is_some_and(Starts::is_on);
            ThisComputer::get(&window).set_starts(on);
        }
    }

    async fn presses(self, mut heard: mpsc::UnboundedReceiver<Press>) {
        while let Some(press) = heard.recv().await {
            match press {
                Press::Opens => {
                    if let Some(window) = self.0.window.upgrade() {
                        window::come_forward(&window);
                    }
                }
                Press::Said => self.said_was_pressed(),
                Press::Menu { at: [x, y], by_keys } => {
                    let mouse = Rect {
                        x,
                        y,
                        width: 1,
                        height: 1,
                    };
                    let place = self.0.icon.borrow().as_ref().and_then(|icon| icon.place());
                    self.fills();
                    let menu = self.0.menu.clone();
                    menu.opens(place.unwrap_or(mouse), by_keys).await;
                }
            }
        }
    }

    async fn follows(self, mut news: watch::Receiver<Now>, mut standing: watch::Receiver<Standing>) {
        loop {
            self.0
                .too_old
                .set(*standing.borrow_and_update() != Standing::Allowed);
            {
                let now = news.borrow_and_update();
                let window = self.0.window.upgrade();
                let is_open = window.is_some_and(|window| !window::is_away(&window));
                self.0.notices.borrow_mut().hear(&now, is_open);
                self.hears(&now);
            }
            self.shows();
            tokio::select! {
                Ok(()) = news.changed() => {}
                Ok(()) = standing.changed() => {}
                else => return,
            }
        }
    }

    /// What goes out now. With the window closed, once my last share is over there's nobody here: the seat is free at once,
    /// as when closing it. My microphone that's only muted keeps it, or I couldn't unmute it.
    fn sends(&self, sends: Sends) {
        let was = self.0.sends.replace(sends);
        let is_closed = || {
            self.0
                .window
                .upgrade()
                .is_some_and(|window| window.get_put_away())
        };
        if was.is_live() && !sends.any() && is_closed() {
            self.leaves();
        }
        self.shows();
    }

    fn leaves(&self) {
        let room = self.0.news.borrow().wants.clone();
        if let Some(room) = room {
            self.0.core.go_out(room);
        }
    }

    fn says_now(&self) -> (Sign, String) {
        let now = self.0.news.borrow();
        let sign = Holds {
            live: self.0.sends.get().is_live(),
            update: self.0.too_old.get(),
            signed_out: is_signed_out(&now),
            notice: self.0.notices.borrow().latest().is_some(),
            in_room: now.seated_in().is_some(),
        }
        .sign();
        (sign, tip(sign, room_of(&now).map(|room| room.name.as_str())))
    }

    /// The icon as things are now, and the menu while it's open.
    fn shows(&self) {
        let (sign, words) = self.says_now();
        if let Some(icon) = &*self.0.icon.borrow() {
            icon.shows(drawn(sign), &words);
        }
        if let Some(window) = self.0.window.upgrade() {
            window::shows_live(&window, sign == Sign::Live);
        }
        if self.0.menu.window.get_on() {
            self.fills();
        }
    }

    fn fills(&self) {
        let menu = &self.0.menu.window;
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let (sign, _) = self.says_now();
        let sends = self.0.sends.get();
        menu.set_screen(sends.screen);
        menu.set_camera(sends.camera);
        Voice::get(menu).set_silent(Voice::get(&window).get_silent());
        let (about, name, line) = match sign {
            Sign::Live | Sign::InRoom => {
                let now = self.0.news.borrow();
                let room = room_of(&now);
                let drawn = room.and_then(|room| window.get_rooms().iter().find(|one| one.code == room.code));
                let drawn = drawn.unwrap_or_default();
                menu.set_letters(drawn.letters);
                menu.set_picture(drawn.picture);
                let name = room.map_or("Xovê", |room| room.name.as_str());
                (TrayAbout::Room, name.to_owned(), does(&now, sends))
            }
            Sign::Notice => {
                let notices = self.0.notices.borrow();
                let words = notices.latest().map(|notice| [notice.title(), notice.line()]);
                let [title, line] = words.unwrap_or_default();
                (TrayAbout::Notice, title, line)
            }
            Sign::Update => {
                if menu.get_sign().size().width == 0 {
                    let sign = tray_icon(TraySign::Update, SIGN, false);
                    menu.set_sign(Image::from_rgba8(sign));
                }
                let line = "This version can’t be used".to_owned();
                (TrayAbout::Update, "Update needed".to_owned(), line)
            }
            Sign::SignedOut => {
                let line = "Nothing new arrives".to_owned();
                (TrayAbout::SignedOut, "Signed out".to_owned(), line)
            }
            Sign::Out => Default::default(),
        };
        menu.set_about(about);
        menu.set_name(name.as_str().into());
        menu.set_line(line.as_str().into());
    }

    /// Xovê crashed while I shared with its window closed, and is back in the tray.
    pub fn says_it_was_lost(&self) {
        self.says("Your share ended", "Xovê closed unexpectedly.");
    }

    fn says(&self, title: &str, line: &str) {
        self.says_with(title, line, None, None);
    }

    /// The window is being closed. Whether Xovê stays without it.
    fn closes(&self) -> bool {
        self.0.kept.seen((self.0.clock)());
        let to_tray = self.0.kept.closes_to_tray() && self.0.icon.borrow().is_some();
        if self.0.exits.take() || !to_tray {
            return false;
        }
        let now = self.0.news.borrow().clone();
        let sends = self.0.sends.get();
        let Closing::Stays { leaves, says } = closing(to_tray, &now, sends, self.0.kept.said()) else {
            return false;
        };
        let Some(window) = self.0.window.upgrade() else {
            return false;
        };
        window.set_put_away(true);
        Chat::get(&window).set_seen(false);
        if leaves {
            self.leaves();
        } else {
            // The small picture stays over the other programs.
            window.invoke_elsewhere(true);
        }
        if let Some(says) = says {
            let room = room_of(&now).map(|room| room.name.as_str());
            let [title, line] = says.words(room, now.seated_in().is_none(), sends);
            self.says(&title, &line);
            self.0.kept.say(Said {
                running: says == Says::Running,
                still_in: says == Says::StillIn,
            });
        }
        true
    }

    /// Exit, from the menu. What isn't saved in the window still asks first, and then it's there to be seen.
    fn exits(&self, window: &AppWindow) {
        self.0.exits.set(true);
        if window.invoke_may_close() {
            window.invoke_close_anyway();
        } else {
            window::come_forward(window);
        }
    }

    fn look(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let now = (self.0.clock)();
        if !window.get_put_away() {
            self.0.kept.seen(now);
        } else if self.0.kept.is_long_ago(now) {
            self.0.core.been_away();
        }
    }

    #[cfg(test)]
    pub fn menu(&self) -> crate::TrayMenu {
        self.0.menu.window.clone_strong()
    }

    /// Xovê ends: its icon goes at once.
    pub fn goes(&self) {
        self.0.looks.stop();
        drop(self.0.icon.take());
        let _ = self.0.menu.window.hide();
    }
}
