//! Whose sound goes with my screen: the apps in the window to share, and what's said of them there. Choosing records
//! nothing. Windows is only asked who can be heard, while their page is open.
use super::{Desk, sharer::Ask};
use crate::{AppWindow, Sharing, SoundApp, SoundApps, rows::arrange};
use slint::{ComponentHandle, Global, Image, ModelRc, VecModel};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use xove_core::{
    apps::{App, Apps},
    sound::Sound,
};
use xove_share::{AppHeard, Shown, Source};

/// Says who can be heard now, or nothing when Windows doesn't. It may take long, and isn't asked on the window's thread.
pub type Hears = Arc<dyn Fn() -> Option<Vec<AppHeard>> + Send + Sync>;

/// How often they're asked about again, to say who plays now and who came.
const AGAIN: Duration = Duration::from_secs(1);

struct Listed {
    app: App,
    icon: Image,
}

pub(super) struct Sounds {
    hears: Hears,
    /// The ones on the page, in their places for as long as it's open.
    all: RefCell<Vec<Listed>>,
    /// Those of them that the search finds.
    shown: Rc<VecModel<SoundApp>>,
    chosen: RefCell<Apps>,
    /// They're asked about while this is there.
    asks: RefCell<Option<Sender<()>>>,
    /// An answer to a page that was closed says another number.
    turn: Cell<u32>,
    /// The page is for what's shared now: what's pressed on it counts at once.
    for_now: Cell<bool>,
}

impl Sounds {
    pub fn new(hears: Hears) -> Self {
        Self {
            hears,
            all: RefCell::default(),
            shown: Rc::default(),
            chosen: RefCell::default(),
            asks: RefCell::default(),
            turn: Cell::default(),
            for_now: Cell::default(),
        }
    }

    pub fn is_for_now(&self) -> bool {
        self.for_now.get()
    }

    pub fn chosen(&self) -> Apps {
        self.chosen.borrow().clone()
    }
}

/// What goes, on the button that opens the page.
pub(super) fn says(apps: &Apps) -> String {
    let mut named = apps.named();
    match (apps.others_go(), named.len()) {
        (true, 0) => "All apps".into(),
        (false, 0) => "No apps".into(),
        (true, 1) => format!("All but {}", named.next().map_or("", |(_, name)| name)),
        (false, 1) => named.next().map_or("", |(_, name)| name).into(),
        (true, many) => format!("{many} apps blocked"),
        (false, many) => format!("{many} apps"),
    }
}

/// Every one and those that open later, none of them, or something between the two.
fn how_many(apps: &Apps) -> SoundApps {
    match (apps.others_go(), apps.named().len()) {
        (true, 0) => SoundApps::Every,
        (false, 0) => SoundApps::None,
        _ => SoundApps::Some,
    }
}

/// Those that are there keep their places. New ones come after them, the ones that play first and then by name, and so do
/// the ones I chose about that aren't open.
fn joins(all: &mut Vec<Listed>, heard: Vec<AppHeard>, chosen: &Apps) {
    for one in all.iter_mut() {
        let now = heard.iter().find(|heard| heard.app.key == one.app.key);
        one.app.plays = now.is_some_and(|now| now.app.plays);
    }
    let closed = chosen.named().map(|(key, name)| AppHeard {
        app: App {
            key: key.clone(),
            name: name.into(),
            plays: false,
        },
        icon: None,
    });
    let old = all.len();
    for AppHeard { app, icon } in heard.into_iter().chain(closed) {
        let icon = icon.map(|small| Image::from_rgba8_premultiplied(super::pictures::made(&small)));
        match all.iter_mut().find(|one| one.app.key == app.key) {
            // It was closed until now.
            Some(one) if one.icon.size().width == 0 => one.icon = icon.unwrap_or_default(),
            Some(_) => {}
            None => all.push(Listed {
                app,
                icon: icon.unwrap_or_default(),
            }),
        }
    }
    all[old..].sort_by_cached_key(|one| (!one.app.plays, one.app.name.to_lowercase()));
}

/// Asks again and again, on a thread of its own, until what it gives back is let go of.
fn ask(hears: Hears) -> (Sender<()>, UnboundedReceiver<Option<Vec<AppHeard>>>) {
    let (stop, stopped) = channel();
    let (tell, heard) = unbounded_channel();
    std::thread::spawn(move || {
        while tell.send(hears()).is_ok() && stopped.recv_timeout(AGAIN) == Err(RecvTimeoutError::Timeout) {}
    });
    (stop, heard)
}

impl Desk {
    pub(super) fn listen_sounds(self: &Rc<Self>, window: &AppWindow) {
        let sharing = Sharing::get(window);
        sharing.set_apps(ModelRc::from(self.sounds.shown.clone()));
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_apps_opened(move || {
            if let Some(window) = here.upgrade() {
                desk.open_apps(&window);
            }
        });
        let desk = self.clone();
        sharing.on_apps_closed(move || desk.close_apps());
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_searches(move || {
            if let Some(window) = here.upgrade() {
                desk.lists_apps(&window);
            }
        });
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_turn_app(move |id, on| {
            let Some(window) = here.upgrade() else { return };
            let at = id.parse::<usize>().ok();
            if let Some(one) = at.and_then(|at| desk.sounds.all.borrow().get(at).map(|one| one.app.clone())) {
                desk.sounds.chosen.borrow_mut().turn(&one.key, &one.name, on);
                desk.chose_apps(&window);
            }
        });
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_turn_apps(move || {
            let Some(window) = here.upgrade() else { return };
            let all = desk.sounds.chosen.borrow().is_all();
            *desk.sounds.chosen.borrow_mut() = Apps::all(!all);
            desk.chose_apps(&window);
        });
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_open_sound(move || {
            if let Some(window) = here.upgrade() {
                desk.open_sound(&window);
            }
        });
        let desk = self.clone();
        sharing.on_sound_closed(move || desk.close_apps());
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_turned_sound(move || {
            if let Some(window) = here.upgrade() {
                desk.changes_sound(&window);
            }
        });
        self.says_apps(window);
    }

    /// What the window has now, whoever chose it.
    pub(super) fn has_sound(&self, window: &AppWindow, sound: &Sound) {
        Sharing::get(window).set_sound(sound.on);
        self.sounds.chosen.replace(sound.apps.clone());
        self.says_apps(window);
    }

    fn says_apps(&self, window: &AppWindow) {
        let (sharing, chosen) = (Sharing::get(window), self.sounds.chosen.borrow());
        sharing.set_sound_says(says(&chosen).into());
        sharing.set_apps_go(how_many(&chosen));
        drop(chosen);
        self.lists_apps(window);
    }

    fn chose_apps(&self, window: &AppWindow) {
        self.says_apps(window);
        self.changes_sound(window);
    }

    /// From the share button's menu: only the sound, of what's shared now. It looks at no window and records nothing.
    pub(super) fn open_sound(self: &Rc<Self>, window: &AppWindow) {
        let Some((source, sound)) = self.live.borrow().clone() else {
            return;
        };
        self.has_sound(window, &sound);
        *self.opened_in.borrow_mut() = self.news.borrow().stay.clone();
        self.sounds.for_now.set(true);
        let sharing = Sharing::get(window);
        let screen = matches!(source, Source::Screen(_));
        sharing.set_sound_of_screen(screen);
        sharing.set_sound_page(sharing.get_sound_page() + 1);
        if screen {
            sharing.invoke_apps_opened();
        }
    }

    /// Each press there is a press for what's shared now. In the window to share it waits for its button.
    fn changes_sound(&self, window: &AppWindow) {
        let live = self.live.borrow();
        let Some((source, _)) = live.as_ref().filter(|_| self.sounds.is_for_now()) else {
            return;
        };
        let sound = self.chosen_sound(window);
        self.keep(self.kept().screen, sound.clone());
        let source = *source;
        let press = self.gate.press(Shown { source, sound }, &self.opened_in.borrow());
        let _ = self.asks.send(Ask::Sound(press));
    }

    fn open_apps(self: &Rc<Self>, window: &AppWindow) {
        self.begins_apps(window);
        let (stop, mut heard) = ask(self.sounds.hears.clone());
        *self.sounds.asks.borrow_mut() = Some(stop);
        let (desk, here, turn) = (self.clone(), window.as_weak(), self.sounds.turn.get());
        slint::spawn_local(async move {
            while let Some(heard) = heard.recv().await {
                let Some(window) = here.upgrade().filter(|_| desk.sounds.turn.get() == turn) else {
                    return;
                };
                desk.hears_apps(&window, heard);
            }
        })
        .expect("the window's thread is this one");
    }

    /// Every time it's opened, whoever plays by then comes first.
    pub(super) fn begins_apps(&self, window: &AppWindow) {
        self.sounds.turn.set(self.sounds.turn.get() + 1);
        self.sounds.all.borrow_mut().clear();
        let sharing = Sharing::get(window);
        sharing.set_apps_looked(false);
        sharing.set_apps_search(Default::default());
        self.lists_apps(window);
    }

    /// Without an answer, those there were stay, and so do the ones I chose about.
    pub(super) fn hears_apps(&self, window: &AppWindow, heard: Option<Vec<AppHeard>>) {
        let known = Sharing::get(window).get_apps_looked();
        if let Some(heard) = heard.or_else(|| (!known).then(Vec::new)) {
            joins(
                &mut self.sounds.all.borrow_mut(),
                heard,
                &self.sounds.chosen.borrow(),
            );
        }
        Sharing::get(window).set_apps_looked(true);
        self.lists_apps(window);
    }

    pub(super) fn close_apps(&self) {
        *self.sounds.asks.borrow_mut() = None;
        self.sounds.for_now.set(false);
        self.sounds.turn.set(self.sounds.turn.get() + 1);
    }

    fn lists_apps(&self, window: &AppWindow) {
        let (sharing, all) = (Sharing::get(window), self.sounds.all.borrow());
        let chosen = self.sounds.chosen.borrow();
        let search = sharing.get_apps_search().trim().to_lowercase();
        let rows = all.iter().enumerate();
        let rows = rows.filter(|(_, one)| one.app.name.to_lowercase().contains(&search));
        let rows = rows.map(|(at, Listed { app, icon })| SoundApp {
            // Its place says which one it is: it keeps that for as long as the page is open.
            id: at.to_string().into(),
            name: app.name.as_str().into(),
            icon: icon.clone(),
            letter: app
                .name
                .chars()
                .take(1)
                .flat_map(char::to_uppercase)
                .collect::<String>()
                .into(),
            plays: app.plays,
            goes: chosen.goes(&app.key),
        });
        arrange(&self.sounds.shown, rows.collect(), |row| &row.id);
        sharing.set_apps_many(all.len() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xove_core::apps::Key;

    #[test]
    fn it_says_in_few_words_what_goes() {
        let but = |others: bool, names: &[&str]| {
            let mut apps = Apps::all(others);
            for name in names {
                apps.turn(&Key::of(name), name, !others);
            }
            says(&apps)
        };
        for (others, names, words) in [
            (true, &[][..], "All apps"),
            (true, &["Discord"], "All but Discord"),
            (true, &["Discord", "Steam"], "2 apps blocked"),
            (false, &[], "No apps"),
            (false, &["Elden Ring"], "Elden Ring"),
            (false, &["Elden Ring", "Spotify", "Steam"], "3 apps"),
        ] {
            assert_eq!(but(others, names), words);
        }
    }
}
