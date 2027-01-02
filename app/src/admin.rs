//! Every room, for Xovê's admins: the list, and what's done to a whole room from outside it. The API says who is an admin
//! and has the last word on each: a no is said, and the list is read again.
use crate::{
    Admin, AdminAsks, AnyRoom as Row, AppWindow, RoomSettings, Scene, SettingsPage, clock,
    join::words,
    person::initials,
    pictures::{Pictures, Read},
    rows::{and_who_leaves, arrange, made_here},
};
use slint::{ComponentHandle, Global, Model, ModelRc, Timer, TimerMode, VecModel, Weak};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    admin::{AnyRoom, Kept},
    api::{Api, Problem},
    live::Core,
    moderation::{self, Lasts, Unit},
    now::{Link, Now},
    room::Code,
    rules,
    since::Timestamp,
};
use xove_design::ToastLine;

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
const NOT_READ: &str = "Couldn't load the rooms.";
const MINUTE: Duration = Duration::from_secs(60);
/// It's over only when someone lifts it: the fourth of the times that are ready.
const UNTIL_LIFTED: i32 = 3;

/// What time it is, and how many seconds this PC's clock is ahead of UTC.
pub type Clock = Rc<dyn Fn() -> (Timestamp, i64)>;

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Desk(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    toasts: ToastLine,
    clock: Clock,
    rows: ModelRc<Row>,
    /// As last read. None until then.
    read: RefCell<Option<Vec<AnyRoom>>>,
    faces: RefCell<Pictures>,
    tell: mpsc::UnboundedSender<Read>,
    /// Counts what was asked: an answer to an older question changes nothing.
    turn: Cell<u32>,
    minutes: Timer,
}

/// What's done to a room.
enum Act {
    Stop,
    Disconnect,
    Restrict {
        kind: Kept,
        until: Option<Timestamp>,
        reason: String,
        /// It takes another one's place.
        changes: bool,
    },
    Lift,
    Transfer {
        to: Code,
        name: String,
    },
    Delete,
}

impl Act {
    /// What's said once it's done.
    async fn ask(self, api: &Api, room: &str, name: &str) -> Result<String, Problem> {
        Ok(match self {
            Self::Stop => match api.stop_every_stream(room).await? {
                0 => format!("No streams were live in {name}"),
                1 => format!("1 stream was stopped in {name}"),
                many => format!("{many} streams were stopped in {name}"),
            },
            Self::Disconnect => match api.disconnect_everyone(room).await? {
                0 => format!("No one else was in {name}"),
                1 => format!("1 person was disconnected from {name}"),
                many => format!("{many} people were disconnected from {name}"),
            },
            Self::Restrict {
                kind,
                until,
                reason,
                changes,
            } => {
                api.restrict(room, kind, until, &reason).await?;
                if changes {
                    "The restriction was changed".into()
                } else {
                    format!("{name} is restricted")
                }
            }
            Self::Lift => {
                api.lift(room).await?;
                format!("{name} is no longer restricted")
            }
            Self::Transfer { to, name: theirs } => {
                api.transfer(room, &to).await?;
                format!("{theirs} is now the owner of {name}")
            }
            Self::Delete => {
                api.delete_any_room(room).await?;
                format!("{name} was deleted")
            }
        })
    }
}

/// How long the chosen one lasts: one of the three that are ready, or what's written. None for one that can't be.
fn lasts(ready: i32, many: i32, unit: i32) -> Option<Lasts> {
    match ready {
        0 => Unit::Days.times(1),
        1 => Unit::Days.times(7),
        2 => Unit::Days.times(31),
        UNTIL_LIFTED => None,
        _ => {
            let unit = Unit::ALL.get(usize::try_from(unit).ok()?)?;
            unit.times(u32::try_from(many).ok()?)
        }
    }
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine) {
    let clock = || (Timestamp::now(), clock::ahead());
    listen(window, work, api, core.now(), toasts, Rc::new(clock));
}

pub fn listen(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    news: watch::Receiver<Now>,
    toasts: &ToastLine,
    clock: Clock,
) {
    let (tell, read) = mpsc::unbounded_channel();
    let desk = Desk(Rc::new(Inner {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        toasts: toasts.clone(),
        clock,
        rows: ModelRc::new(VecModel::default()),
        read: RefCell::default(),
        faces: RefCell::default(),
        tell,
        turn: Cell::default(),
        minutes: Timer::default(),
    }));
    let screen = Admin::get(window);
    screen.set_rooms(desk.0.rows.clone());
    let here = desk.clone();
    screen.on_read(move || here.read());
    let here = desk.clone();
    screen.on_ends(move |ready, many, unit, _| {
        let until = here.until(ready, many, unit).map(|until| here.says(until));
        until.unwrap_or_default().into()
    });
    screen.on_reason_wrong(|reason| rules::reason(&reason).unwrap_or_default().into());
    screen.on_is_empty(|reason| rules::tidy_line(&reason).is_empty());
    let here = desk.clone();
    screen.on_confirm(move || here.confirm());
    let here = desk.clone();
    screen.on_lift(move |room| here.lift(&room));
    // "Tomorrow at 21:13" is "21:13" after midnight, and a restriction that ended isn't one.
    let here = Rc::downgrade(&desk.0);
    desk.0.minutes.start(TimerMode::Repeated, MINUTE, move || {
        if let Some(here) = here.upgrade().map(Desk)
            && here.shows()
        {
            here.screen(|screen| screen.set_turn(screen.get_turn() + 1));
            here.show();
        }
    });
    slint::spawn_local(desk.follow(news, read)).expect("the window's thread is this one");
}

/// "September 20, 2025" is wider than its column: "Sep 20, 2025".
fn short(day: String) -> String {
    match day.split_once(' ') {
        Some((month, rest)) if rest.contains(',') => {
            let month: String = month.chars().take(3).collect();
            format!("{month} {rest}")
        }
        _ => day,
    }
}

impl Desk {
    fn screen(&self, change: impl FnOnce(&Admin)) {
        if let Some(window) = self.0.window.upgrade() {
            change(&Admin::get(&window));
        }
    }

    fn until(&self, ready: i32, many: i32, unit: i32) -> Option<Timestamp> {
        (self.0.clock)().0.checked_add(lasts(ready, many, unit)?).ok()
    }

    fn says(&self, until: Timestamp) -> String {
        let (now, ahead) = (self.0.clock)();
        format!("Until {}", moderation::until(until, now, ahead))
    }

    /// Its page is the one that shows.
    fn shows(&self) -> bool {
        let window = self.0.window.upgrade();
        window.is_some_and(|window| RoomSettings::get(&window).get_page() == SettingsPage::EveryRoom)
    }

    /// Asks again for every room. Those that were read stay meanwhile.
    fn read(&self) {
        let turn = self.0.turn.get().wrapping_add(1);
        self.0.turn.set(turn);
        self.screen(|screen| screen.set_reading(true));
        let api = self.0.api.clone();
        let asking = self.0.work.spawn(async move { api.every_room().await });
        let here = self.clone();
        let reading = async move {
            let answer = asking.await.unwrap_or(Err(Problem::NotReached));
            if here.0.turn.get() != turn {
                return;
            }
            here.screen(|screen| {
                screen.set_reading(false);
                screen.set_failed(if answer.is_err() { NOT_READ } else { "" }.into());
                screen.set_known(answer.is_ok() || screen.get_known());
            });
            if let Ok(rooms) = answer {
                here.0.read.replace(Some(rooms));
                here.show();
            }
        };
        slint::spawn_local(reading).expect("the window's thread is this one");
    }

    fn show(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let read = self.0.read.borrow();
        let Some(rooms) = read.as_ref() else { return };
        let pictures = rooms.iter().flat_map(|room| {
            let people = [&room.owner, &room.next].into_iter().flatten();
            room.picture
                .iter()
                .chain(people.filter_map(|one| one.picture.as_ref()))
        });
        (self.0.faces.borrow_mut()).read(pictures, &self.0.work, &self.0.api, &self.0.tell, |read| read);
        let rows = rooms.iter().map(|room| self.row(room)).collect();
        let rows = and_who_leaves(&self.0.rows, rows, Scene::get(&window).get_still());
        arrange(made_here(&self.0.rows), rows, |row| &row.code);
        // Someone else deleted it: what's asked about it is over.
        let screen = Admin::get(&window);
        let asked = screen.get_room();
        let is_there = rooms.iter().any(|room| room.code == asked.code.as_str());
        if !screen.get_busy() && !asked.code.is_empty() && !is_there {
            // Its name stays while the question leaves.
            screen.set_room(Row {
                code: "".into(),
                ..asked
            });
            screen.set_closes(screen.get_closes() + 1);
        } else if let Some(room) = rooms.iter().find(|room| room.code == asked.code.as_str())
            && screen.get_asks()
            && !screen.get_busy()
        {
            self.follows(&screen, room, asked);
        }
    }

    /// What's asked about a room is about as many as there are now. With none left there's nothing to ask.
    fn follows(&self, screen: &Admin, room: &AnyRoom, asked: Row) {
        let nothing = match screen.get_what() {
            AdminAsks::Stop if room.streams == 0 => format!("No streams are live in {} any more", room.name),
            AdminAsks::Disconnect if room.people == 0 => format!("No one is in {} any more", room.name),
            _ => {
                let (people, streams) = (room.people as i32, room.streams as i32);
                screen.set_room(Row {
                    people,
                    streams,
                    ..asked
                });
                return;
            }
        };
        screen.set_closes(screen.get_closes() + 1);
        self.0.toasts.note(nothing);
    }

    fn row(&self, room: &AnyRoom) -> Row {
        let (now, ahead) = (self.0.clock)();
        let faces = self.0.faces.borrow();
        let (owner, next) = (room.owner.clone(), room.next.clone());
        let (owner_picture, next_picture) = [&owner, &next]
            .map(|one| faces.get(one.as_ref().and_then(|one| one.picture.as_ref())))
            .into();
        let owner = owner.map_or("No one".into(), |one| one.name);
        let (next_code, next) = next.map(|one| (one.code, one.name)).unwrap_or_default();
        let restriction = room.restricted(now);
        let until = restriction.map(|one| match one.until {
            Some(until) => self.says(until),
            None => "Until it's lifted".into(),
        });
        let kind = restriction.and_then(|one| Kept::ALL.iter().position(|kind| *kind == one.kind));
        let reason = restriction.and_then(|one| one.reason.as_deref());
        Row {
            code: room.code.as_str().into(),
            name: room.name.as_str().into(),
            letters: room.letters().into(),
            picture: faces.get(room.picture.as_ref()),
            owner_initials: initials(&owner).into(),
            owner: owner.into(),
            owner_picture,
            people: room.people as i32,
            streams: room.streams as i32,
            restriction: restriction.map_or("", |one| one.kind.name()).into(),
            until: until.unwrap_or_default().into(),
            kind: kind.map_or(-1, |kind| kind as i32),
            ends: restriction.is_some_and(|one| one.until.is_some()),
            reason: reason.unwrap_or_default().into(),
            created: short(moderation::since_when(room.created, now, ahead)).into(),
            next_initials: initials(&next).into(),
            next: next.into(),
            next_code: next_code.into(),
            next_picture,
            leaves: false,
        }
    }

    /// With nothing to ask first.
    fn lift(&self, room: &str) {
        let name = {
            let read = self.0.read.borrow();
            let known = read.iter().flatten().find(|one| one.code == room);
            known.map(|one| one.name.clone())
        };
        // From the room's own menu, and not from the list.
        let mine = || {
            let window = self.0.window.upgrade()?;
            let room = window.get_rooms().iter().find(|one| one.code == room)?;
            Some(room.name.into())
        };
        let Some(name) = name.or_else(mine) else { return };
        self.screen(|screen| screen.set_busy_with(room.into()));
        let (here, room) = (self.clone(), room.to_owned());
        let lifting = async move {
            let _ = here.act(room, name, Act::Lift).await;
            here.screen(|screen| screen.set_busy_with("".into()));
        };
        slint::spawn_local(lifting).expect("the window's thread is this one");
    }

    /// What its dialog asked. It stays until the API answers, and then too if nobody could be reached: what was written is
    /// kept.
    fn confirm(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let screen = Admin::get(&window);
        let room = screen.get_room();
        let act = match screen.get_what() {
            AdminAsks::Stop => Act::Stop,
            AdminAsks::Disconnect => Act::Disconnect,
            AdminAsks::Delete => Act::Delete,
            AdminAsks::Transfer => Act::Transfer {
                to: room.next_code.into(),
                name: room.next.into(),
            },
            AdminAsks::Restrict => {
                let ready = screen.get_ready();
                // From when it's confirmed: the dialog may have been open for a while.
                let until = self.until(ready, screen.get_many(), screen.get_unit());
                let kind = usize::try_from(screen.get_kind()).ok();
                let kind = kind.and_then(|at| Kept::ALL.get(at).copied());
                let Some(kind) = kind.filter(|_| until.is_some() || ready == UNTIL_LIFTED) else {
                    return;
                };
                Act::Restrict {
                    kind,
                    until,
                    reason: rules::tidy_line(&screen.get_reason()),
                    changes: !room.restriction.is_empty(),
                }
            }
        };
        // When it's mine too, it's gone by my own hand: nothing else has to say so.
        let deletes = matches!(act, Act::Delete);
        if deletes {
            RoomSettings::get(&window).set_leaving(room.code.clone());
        }
        screen.set_busy(true);
        let (here, asked) = (self.clone(), screen.get_asked());
        let doing = async move {
            let answer = here.act(room.code.into(), room.name.into(), act).await;
            let Some(window) = here.0.window.upgrade() else {
                return;
            };
            if deletes && answer.is_err() {
                RoomSettings::get(&window).set_leaving("".into());
            }
            let screen = Admin::get(&window);
            // It may have been closed, and another one opened.
            if screen.get_asked() == asked {
                screen.set_busy(false);
                if !matches!(answer, Err(Problem::NotReached)) {
                    screen.set_closes(screen.get_closes() + 1);
                }
            }
        };
        slint::spawn_local(doing).expect("the window's thread is this one");
    }

    /// Asks the API, says what came of it, and reads the list again: after a no, what was offered here was old.
    async fn act(&self, room: Code, name: String, what: Act) -> Result<(), Problem> {
        let api = self.0.api.clone();
        if let Some(window) = self.0.window.upgrade() {
            let is_mine = window.get_rooms().iter().any(|one| one.code == room.as_str());
            let hears = is_mine && !matches!(what, Act::Stop | Act::Disconnect);
            Admin::get(&window).set_by_me(if hears { room.as_str() } else { "" }.into());
        }
        let asking = (self.0.work).spawn(async move { what.ask(&api, &room, &name).await });
        let answer = match asking.await.unwrap_or(Err(Problem::NotReached)) {
            Ok(said) => {
                self.0.toasts.good(said);
                Ok(())
            }
            Err(problem) => {
                self.screen(|screen| screen.set_by_me("".into()));
                self.0.toasts.bad(words(problem.clone(), NOT_DONE));
                Err(problem)
            }
        };
        if self.shows() {
            self.read();
        }
        answer
    }

    /// Nobody, or someone else, is signed in, or I'm no admin any more.
    fn forget(&self) {
        self.0.turn.set(self.0.turn.get().wrapping_add(1));
        self.0.read.replace(None);
        self.0.faces.borrow_mut().clear();
        made_here(&self.0.rows).clear();
        self.screen(|screen| {
            screen.set_known(false);
            screen.set_reading(false);
            screen.set_failed("".into());
            screen.set_room(Row::default());
            screen.set_closes(screen.get_closes() + 1);
        });
    }

    async fn follow(self, mut news: watch::Receiver<Now>, mut read: mpsc::UnboundedReceiver<Read>) {
        let (mut link, mut who) = (Link::Connecting, None);
        loop {
            {
                let now = news.borrow_and_update().clone();
                let me = now.me.as_ref().filter(|me| me.admin);
                let me = me.map(|me| me.code.clone());
                if who.is_some() && me != who {
                    self.forget();
                }
                who = me;
                if now.link == Link::Live && link != Link::Live {
                    self.0.faces.borrow_mut().try_again();
                    if who.is_some() && self.shows() {
                        self.read();
                    }
                }
                link = now.link;
            }
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Some(one) = read.recv() => {
                    self.0.faces.borrow_mut().came(one);
                    self.show();
                }
            }
        }
    }
}

#[cfg(test)]
pub mod tests;
