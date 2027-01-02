//! What Windows says for Xovê about the people and the rooms, while Xovê is out of sight, and the page that turns each kind
//! on and off. `xove_core::notify` decides what, and it's all said through the icon.
use super::{Pixels, Tray, icon, run};
use crate::{AppWindow, Notifications, SettingsPage, Showing, browser, person, place, rooms, window};
use slint::{ComponentHandle, Global, Model};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::watch, task::spawn_blocking, time::timeout};
use xove_core::{
    api::Api,
    notify::{About, Choices, Does, Live},
    now::Now,
    room::Code,
    rooms::letters,
    view::Which,
};
use xove_design::{Picture, said_picture};

/// How long a picture is waited for, and the news that what's said is true. Without the picture there are letters.
const PATIENCE: Duration = Duration::from_secs(3);

/// What the person chose, in a small file beside the tray's.
pub struct Chosen {
    file: Option<PathBuf>,
    now: RefCell<Choices>,
}

impl Chosen {
    /// In this folder. Without one, or with a file that can't be read, it's as if nothing was ever chosen.
    pub fn of(folder: Option<&Path>) -> Self {
        let file = folder.map(|folder| folder.join("notifications.json"));
        let written = file.as_ref().and_then(|file| fs::read(file).ok());
        let now = written.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            file,
            now: RefCell::new(now.unwrap_or_default()),
        }
    }

    fn change(&self, to: impl FnOnce(&mut Choices)) {
        to(&mut self.now.borrow_mut());
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &*self.now.borrow())
        {
            eprintln!("The notifications' choices weren't saved: {error}");
        }
    }
}

/// Windows' own switch for them, and its page. The tests have made-up ones.
pub struct Allows {
    pub is_off: Box<dyn Fn() -> bool>,
    pub opens: Box<dyn Fn()>,
}

impl Allows {
    pub fn windows() -> Self {
        Self {
            is_off: Box::new(icon::is_silenced),
            opens: Box::new(browser::open_notification_settings),
        }
    }
}

/// What the API has to say of it, and the picture.
#[derive(Default)]
struct More {
    message: Option<String>,
    picture: Option<Picture>,
}

/// None: it isn't true any more.
async fn more(api: Api, about: About, mut news: watch::Receiver<Now>) -> Option<More> {
    let (path, message) = match &about {
        About::Live { picture, .. } => (picture.clone(), None),
        About::Asked { room, who } => match api.askers(&room.code).await {
            Ok(waiting) => {
                let asker = waiting.into_iter().find(|asker| asker.code == who.code)?;
                (asker.picture, asker.message)
            }
            // It's said all the same.
            Err(_) => (None, None),
        },
        About::Seat { .. } | About::LetIn { .. } => (None, None),
    };
    let picture = match path {
        Some(path) => timeout(PATIENCE, api.picture(&path))
            .await
            .ok()
            .and_then(Result::ok),
        None => None,
    };
    let picture = match picture {
        Some(bytes) => spawn_blocking(move || person::decoded(&bytes, None))
            .await
            .ok()
            .flatten(),
        None => None,
    };
    // A request is told before the room says that someone waits.
    let does = about.does();
    let is_so = timeout(PATIENCE, news.wait_for(|now| does.holds(now))).await;
    matches!(is_so, Ok(Ok(_))).then_some(More { message, picture })
}

impl Tray {
    /// Everything that's heard, also in sight: what was seen there isn't said later.
    pub(super) fn hears(&self, now: &Now) {
        let news = self.0.hearer.borrow_mut().hear(now, (self.0.clock)());
        let over = self.0.said.take_if_over(now);
        if over && let Some(icon) = &*self.0.icon.borrow() {
            icon.takes_back();
        }
        if !self.is_out_of_sight() {
            return;
        }
        let choices = self.0.chosen.now.borrow();
        for about in news.into_iter().filter(|about| choices.lets(about)) {
            run(self.clone().tells(about));
        }
    }

    fn is_out_of_sight(&self) -> bool {
        let window = self.0.window.upgrade();
        window.is_some_and(|window| window::is_out_of_sight(&window))
    }

    async fn tells(self, about: About) {
        let asked = more(self.0.api.clone(), about.clone(), self.0.core.now());
        let Ok(Some(More { message, picture })) = self.0.work.spawn(asked).await else {
            return;
        };
        // Xovê may have been opened meanwhile.
        if !self.is_out_of_sight() {
            return;
        }
        let [title, line] = about.words(message.as_deref());
        let size = self.0.icon.borrow().as_ref().map(|icon| icon.picture_size());
        let drawn = size.and_then(|size| match &about {
            About::Live { who, .. } | About::Asked { who, .. } => {
                said_picture(picture.as_ref(), &person::initials(&who.name), true, size)
            }
            About::Seat { room, .. } | About::LetIn { room } => {
                let picture = self.picture_of(&room.code);
                said_picture(picture.as_ref(), &letters(&room.name), false, size)
            }
        });
        self.says_with(&title, &line, drawn.as_ref(), Some(about.does()));
    }

    /// As the window has it already.
    fn picture_of(&self, room: &str) -> Option<Picture> {
        let window = self.0.window.upgrade()?;
        let room = window.get_rooms().iter().find(|one| one.code == room)?;
        room.picture.to_rgba8_premultiplied()
    }

    pub(super) fn says_with(&self, title: &str, line: &str, picture: Option<&Pixels>, does: Option<Does>) {
        if let Some(icon) = &*self.0.icon.borrow() {
            icon.says(title, line, picture);
            self.0.said.0.replace(does);
        }
    }

    /// What was said last was pressed. What can't be done any more only opens Xovê.
    pub(super) fn said_was_pressed(&self) {
        let does = self.0.said.0.take();
        let now = self.0.news.borrow().clone();
        match does.filter(|does| does.holds(&now)) {
            Some(does) => self.does(does),
            None => {
                if let Some(window) = self.0.window.upgrade() {
                    window::come_forward(&window);
                }
            }
        }
    }

    /// Each goes where a press in the window would, and none of them turns anything of mine on.
    pub fn does(&self, does: Does) {
        let core = &self.0.core;
        match does {
            Does::Watch { room, who, kind } => {
                if self.opens(&room, SettingsPage::None) {
                    self.0.inside.will_watch(&room, Which::new(&who, kind));
                    let is_in = self.0.news.borrow().seated_in() == Some(&room);
                    if !is_in {
                        core.enter(room);
                    }
                }
            }
            Does::Join { room } => {
                if self.opens(&room, SettingsPage::None) {
                    core.accept(room);
                }
            }
            Does::Decline { room } => core.go_out(room),
            Does::Asks { room } => {
                self.opens(&room, SettingsPage::Invites);
            }
            Does::LetIn { room, who } => run(self.clone().answers(room, who, true)),
            Does::TurnAway { room, who } => run(self.clone().answers(room, who, false)),
            Does::Room { room } => {
                self.opens(&room, SettingsPage::None);
            }
        }
    }

    /// Brings Xovê to the front, on this page. False when it isn't there: nobody is signed in, or something that isn't
    /// saved is asked about first.
    fn opens(&self, room: &str, page: SettingsPage) -> bool {
        let Some(window) = self.0.window.upgrade() else {
            return false;
        };
        window::come_forward(&window);
        if window.get_showing() != Showing::App {
            return false;
        }
        if !window.get_rooms().iter().any(|one| one.code == room) {
            rooms::open_once_listed(&window, room);
            return false;
        }
        window.invoke_go(room.into(), page);
        window.get_open() == room && crate::RoomSettings::get(&window).get_page() == page
    }

    async fn answers(self, room: Code, who: Code, let_in: bool) {
        let (api, of) = (self.0.api.clone(), room.clone());
        let answer = self
            .0
            .work
            .spawn(async move { api.answer(&of, &who, let_in).await });
        // It wasn't done, so whoever asks is shown where they can be answered.
        if !matches!(answer.await, Ok(Ok(_))) {
            self.opens(&room, SettingsPage::Invites);
        }
    }

    /// Its page in Settings.
    pub(super) fn choices(&self, window: &AppWindow) {
        let page = Notifications::get(window);
        let this = self.clone();
        page.on_look(move || this.shows_choices());
        let this = self.clone();
        page.on_open_windows_settings(move || (this.0.allows.opens)());
        // Each is as it shows by now.
        let (this, shown) = (self.clone(), window.as_weak());
        page.on_changed_it(move || {
            let Some(window) = shown.upgrade() else { return };
            let page = Notifications::get(&window);
            this.0.chosen.change(|now| {
                now.on = page.get_all();
                now.live = match page.get_live() {
                    1 => Live::Picked,
                    2 => Live::Off,
                    _ => Live::All,
                };
                (now.seat, now.asks) = (page.get_seat(), page.get_asks());
            });
        });
        let this = self.clone();
        page.on_picked(move |room, _| this.0.chosen.now.borrow().has_room(&room));
        let this = self.clone();
        page.on_pick(move |room, on| {
            let now = this.0.news.borrow();
            this.0.chosen.change(|chosen| chosen.pick(&room, on, &now.rooms));
            this.shows_choices();
        });
        self.shows_choices();
    }

    fn shows_choices(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let (page, now) = (Notifications::get(&window), self.0.chosen.now.borrow());
        page.set_blocked((self.0.allows.is_off)());
        page.set_all(now.on);
        page.set_live(match now.live {
            Live::All => 0,
            Live::Picked => 1,
            Live::Off => 2,
        });
        page.set_seat(now.seat);
        page.set_asks(now.asks);
        page.set_picks(page.get_picks() + 1);
    }

    /// The person may come back from Windows' settings.
    pub(super) fn looks_if_its_allowed(&self) {
        if let Some(window) = self.0.window.upgrade() {
            Notifications::get(&window).set_blocked((self.0.allows.is_off)());
        }
    }
}

#[cfg(test)]
pub mod tests;

/// What a press on the last thing said does. None for what's only about this Xovê, which opens it.
#[derive(Default)]
pub struct LastSaid(RefCell<Option<Does>>);

impl LastSaid {
    fn take_if_over(&self, now: &Now) -> bool {
        self.0.borrow_mut().take_if(|does| !does.holds(now)).is_some()
    }
}
