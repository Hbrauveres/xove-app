//! What the owner and the moderators of a room can do about someone in it: a time-out, out of the room now, or banned. Who
//! may act on whom is the API's to say (ADR-0164): what's offered here follows the same rule, and a no is said and read
//! again.
#[cfg(test)]
pub mod drawn;
mod several;
#[cfg(test)]
pub mod tests;

use crate::{
    AppWindow, MayDo, Moderated, Moderates, RoomSettings, Sanctioned, Sanctions as Page, Scene, SettingsPage,
    clock,
    join::words,
    person::{initials, tag},
    pictures::{Pictures, Read},
    rows::{and_who_leaves, arrange, made_here},
    streams::Feeds,
};
use slint::{ComponentHandle, Global, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::{Api, Problem},
    hearing::{Part, Sound},
    live::Core,
    moderation::{self, Lasts, Sanction, Sanctions, Several, Stops, Unit},
    now::{Link, Now},
    room::{Code, Kind},
    rooms::{Member, Role},
    rules,
    since::Timestamp,
};
use xove_design::ToastLine;

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
const NOT_STOPPED: &str = "You can't stop that stream.";
const NOT_READ: &str = "Couldn't read who is banned or timed out.";
/// How late what's left of a time-out may be.
const TICK: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 5000 });
/// Until what couldn't be read is asked for again.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });

/// What time it is, and how many seconds this PC's clock is ahead of UTC.
pub type Clock = Rc<dyn Fn() -> (Timestamp, i64)>;

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Desk(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    news: watch::Receiver<Now>,
    /// Whose microphone is on, and whose screen has its sound.
    sounding: watch::Receiver<HashSet<Sound>>,
    toasts: ToastLine,
    clock: Clock,
    /// The room I'm in, and the one whose page is open, when I look after them.
    rooms: RefCell<HashMap<Code, Known>>,
    /// Counts what was asked: an answer to an older question changes nothing.
    turn: Cell<u32>,
    timed_out: ModelRc<Sanctioned>,
    banned: ModelRc<Sanctioned>,
    /// The room those two are of.
    page: RefCell<Code>,
    /// Whose time-out or ban is on its way to end.
    ending: RefCell<HashSet<Code>>,
    faces: RefCell<Pictures>,
    tell: mpsc::UnboundedSender<Read>,
    /// What the window was last told of each person.
    said: RefCell<Vec<Line>>,
    several: several::Asked,
    again: Timer,
}

/// What's known of a room I look after.
#[derive(Default)]
struct Known {
    /// None until they're read.
    members: Option<Vec<Member>>,
    sanctions: Option<Sanctions>,
    asked: u32,
    /// What I was in it then: with more, there's more to read.
    role: Role,
    reading: bool,
    failed: bool,
}

/// Someone in the room I'm in: what I may do about them, and what their time-out says.
#[derive(Clone, PartialEq)]
struct Line {
    code: Code,
    may: MayDo,
    /// What they share.
    shares: Vec<Kind>,
    left: String,
    until: String,
}

/// What's done about someone.
enum Act {
    MicrophoneOff,
    MuteStream,
    /// These of theirs.
    Stop(Vec<Kind>),
    TimeOut(Timestamp, Option<String>),
    EndTimeOut,
    Disconnect,
    Ban(Option<String>, bool),
    Unban,
}

impl Act {
    async fn ask(&self, api: &Api, room: &str, person: &str) -> Result<(), Problem> {
        match self {
            Self::MicrophoneOff => api.microphone_off(room, person).await,
            Self::MuteStream => api.mute_stream(room, person).await,
            Self::Stop(kinds) => {
                let stops = |kind: &Kind| Stops {
                    code: person.into(),
                    kind: Some(*kind),
                };
                let stops: Vec<Stops> = kinds.iter().map(stops).collect();
                let Several { refused, .. } = api.stop_streams(room, &stops).await?;
                if refused.is_empty() {
                    Ok(())
                } else {
                    Err(Problem::Refused(NOT_STOPPED.into()))
                }
            }
            Self::TimeOut(until, why) => api.time_out(room, person, *until, why.as_deref()).await,
            Self::EndTimeOut => api.end_time_out(room, person).await,
            Self::Disconnect => api.disconnect(room, person).await,
            Self::Ban(why, messages) => api.ban(room, person, why.as_deref(), *messages).await,
            Self::Unban => api.unban(room, person).await,
        }
    }

    fn done(&self, name: &str) -> String {
        match self {
            Self::MicrophoneOff => format!("{name}'s microphone is off for everyone"),
            Self::MuteStream => format!("{name}'s stream is muted for everyone"),
            Self::Stop(kinds) if kinds.len() > 1 => format!("{name}'s streams were stopped"),
            Self::Stop(_) => format!("{name}'s stream was stopped"),
            Self::TimeOut(..) => format!("{name} is timed out"),
            Self::EndTimeOut => format!("{name}'s time-out ended"),
            Self::Disconnect => format!("{name} was disconnected"),
            Self::Ban(..) => format!("{name} is banned"),
            Self::Unban => format!("{name} is unbanned. A new invite is needed to return."),
        }
    }
}

/// "Timed out until 22:13", for me in the room I'm in, or nothing.
pub fn mine(now: &Now, (at, ahead): (Timestamp, i64)) -> String {
    let time_out = now.timed_out().filter(|one| one.until > at);
    time_out
        .map(|one| format!("Timed out until {}", moderation::until(one.until, at, ahead)))
        .unwrap_or_default()
}

fn time() -> (Timestamp, i64) {
    (Timestamp::now(), clock::ahead())
}

/// Tells how my own time-out is said now, and again when its words change: "tomorrow at 22:13" is "22:13" after midnight.
/// It goes on until `tell` says that nobody is there to hear it.
pub fn follow_mine(news: watch::Receiver<Now>, tell: impl Fn(SharedString) -> bool + 'static) {
    follow_words(news, mine, tell);
}

/// The same for what's said of anything that ends at some time.
pub fn follow_words(
    mut news: watch::Receiver<Now>,
    says: fn(&Now, (Timestamp, i64)) -> String,
    tell: impl Fn(SharedString) -> bool + 'static,
) {
    let (tick, mut ticks) = watch::channel(());
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, TICK, move || {
        tick.send_replace(());
    });
    let following = async move {
        let _ticking = timer;
        let mut last = None;
        loop {
            let words = says(&news.borrow_and_update(), time());
            if last.as_ref() != Some(&words) {
                if !tell(words.as_str().into()) {
                    return;
                }
                last = Some(words);
            }
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                _ = ticks.changed() => {}
            }
        }
    };
    slint::spawn_local(following).expect("the window's thread is this one");
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine, feeds: &Feeds) {
    let news = (core.now(), feeds.sounding());
    listen(window, work, api, news, toasts, Rc::new(time));
}

pub fn listen(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    (news, sounding): (watch::Receiver<Now>, watch::Receiver<HashSet<Sound>>),
    toasts: &ToastLine,
    clock: Clock,
) {
    let (tell, read) = mpsc::unbounded_channel();
    let desk = Desk(Rc::new(Inner {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        news: news.clone(),
        sounding: sounding.clone(),
        toasts: toasts.clone(),
        clock,
        rooms: RefCell::default(),
        turn: Cell::default(),
        timed_out: ModelRc::new(VecModel::default()),
        banned: ModelRc::new(VecModel::default()),
        page: RefCell::default(),
        ending: RefCell::default(),
        faces: RefCell::default(),
        tell,
        said: RefCell::default(),
        several: several::Asked::default(),
        again: Timer::default(),
    }));
    let page = Page::get(window);
    page.set_timed_out(desk.0.timed_out.clone());
    page.set_banned(desk.0.banned.clone());
    let here = desk.clone();
    page.on_read(move || here.read_page());
    let here = desk.clone();
    page.on_end_time_out(move |code| here.end(&code, Act::EndTimeOut));
    let here = desk.clone();
    page.on_unban(move |code| here.end(&code, Act::Unban));

    desk.several(window);

    let asks = Moderates::get(window);
    let here = desk.clone();
    asks.on_microphone_off(move |code| here.at_once(&code, Act::MicrophoneOff));
    let here = desk.clone();
    asks.on_mute_stream(move |code| here.at_once(&code, Act::MuteStream));
    let here = desk.clone();
    asks.on_stop_streams(move |code, of| here.stop(&code, &of));
    let here = desk.clone();
    asks.on_may(move |code, _| here.line(&code).map(|line| line.may).unwrap_or_default());
    let here = desk.clone();
    asks.on_left(move |code, _| here.line(&code).map(|line| line.left).unwrap_or_default().into());
    let here = desk.clone();
    asks.on_until(move |code, _| here.line(&code).map(|line| line.until).unwrap_or_default().into());
    asks.on_reason_wrong(|reason| rules::reason(&reason).unwrap_or_default().into());
    let here = desk.clone();
    asks.on_ends(move |ready, many, unit, _| here.ends(ready, many, unit));
    let here = desk.clone();
    asks.on_disconnect(move |code| here.at_once(&code, Act::Disconnect));
    let here = desk.clone();
    asks.on_end_time_out(move |code| here.at_once(&code, Act::EndTimeOut));
    let here = desk.clone();
    asks.on_time_out(move || here.time_out());
    let here = desk.clone();
    asks.on_ban(move || here.ban());
    let here = desk.clone();
    asks.on_room_changed(move || here.room_changed());
    slint::spawn_local(desk.follow(news, sounding, read)).expect("the window's thread is this one");
}

fn role_in(now: &Now, room: &str) -> Option<Role> {
    let mine = now.rooms.iter().find(|one| one.code == room);
    mine.map(|one| one.role)
}

/// One of Xovê's, who may stop streams and disconnect people in a room they're in.
fn is_admin(now: &Now, room: &str) -> bool {
    now.rooms.iter().any(|one| one.code == room && one.admin)
}

fn looks_after(now: &Now, room: &str) -> bool {
    role_in(now, room).is_some_and(|role| role != Role::Member)
}

/// How long the chosen time-out lasts: one of the four that are ready, or what's written.
fn lasts(ready: i32, many: i32, unit: i32) -> Option<Lasts> {
    match ready {
        0 => Unit::Minutes.times(5),
        1 => Unit::Hours.times(1),
        2 => Unit::Days.times(1),
        3 => Unit::Days.times(7),
        _ => {
            let unit = Unit::ALL.get(usize::try_from(unit).ok()?)?;
            unit.times(u32::try_from(many).ok()?)
        }
    }
}

/// What's written as a reason, or none.
fn reason(typed: &str) -> Option<String> {
    Some(rules::tidy_line(typed)).filter(|why| !why.is_empty())
}

impl Known {
    /// Whether I may act on them. Until the members are read only the owner may: everyone else is under them.
    fn may(&self, mine: Role, person: &str) -> bool {
        match &self.members {
            Some(all) => {
                let member = all.iter().find(|one| one.code == person);
                member.is_some_and(|one| mine.may_act_on(one.role))
            }
            None => mine == Role::Owner,
        }
    }
}

impl Desk {
    fn later<F: Future<Output = ()> + 'static>(&self, what: impl FnOnce(Self) -> F) {
        slint::spawn_local(what(self.clone())).expect("the window's thread is this one");
    }

    fn time(&self) -> (Timestamp, i64) {
        (self.0.clock)()
    }

    fn line(&self, code: &str) -> Option<Line> {
        let said = self.0.said.borrow();
        said.iter().find(|line| line.code == code).cloned()
    }

    fn ends(&self, ready: i32, many: i32, unit: i32) -> SharedString {
        let (now, ahead) = self.time();
        let until = lasts(ready, many, unit).and_then(|lasts| now.checked_add(lasts).ok());
        until
            .map(|until| format!("Until {}", moderation::until(until, now, ahead)))
            .unwrap_or_default()
            .into()
    }

    /// The room I look after whose page is open.
    fn page_room(&self) -> Option<Code> {
        let window = self.0.window.upgrade()?;
        let open = window.get_open();
        let shows = RoomSettings::get(&window).get_page() == SettingsPage::Bans;
        (shows && looks_after(&self.0.news.borrow(), &open)).then(|| open.into())
    }

    /// The room I'm in, when I may act on someone there.
    fn here(&self) -> Option<Code> {
        let now = self.0.news.borrow();
        let may = |room: &&Code| looks_after(&now, room) || is_admin(&now, room);
        now.mine().filter(may).cloned()
    }

    /// The room that what I may do to someone is about: the one whose members show in its settings, or the one I'm in.
    fn about(&self) -> Option<Code> {
        let window = self.0.window.upgrade()?;
        let open = Code::from(window.get_open());
        let members = RoomSettings::get(&window).get_page() == SettingsPage::Members;
        {
            let now = self.0.news.borrow();
            if members && now.mine() != Some(&open) {
                return looks_after(&now, &open).then_some(open);
            }
        }
        self.here()
    }

    /// What was known of the room stays, so its menus are there at once.
    fn room_changed(&self) {
        if let Some(room) = self.about()
            && !self.0.rooms.borrow().contains_key(&room)
        {
            self.read(room);
        }
        self.show();
    }

    /// Stops this stream of theirs, or all they have.
    fn stop(&self, person: &str, of: &str) {
        let Some(Line { shares, .. }) = self.line(person) else {
            return;
        };
        let one = [Kind::Screen, Kind::Camera];
        let one = one
            .into_iter()
            .find(|kind| of == format!("{person} {}", kind.word()));
        let kinds = match one {
            Some(one) => vec![one],
            None => shares,
        };
        if !kinds.is_empty() {
            self.at_once(person, Act::Stop(kinds));
        }
    }

    fn read_page(&self) {
        if let Some(room) = self.page_room() {
            self.read(room);
        }
    }

    /// Asks again for what's known of a room. What was known stays meanwhile.
    fn read(&self, room: Code) {
        let turn = self.0.turn.get().wrapping_add(1);
        self.0.turn.set(turn);
        let (role, looks) = {
            let now = self.0.news.borrow();
            (role_in(&now, &room).unwrap_or_default(), looks_after(&now, &room))
        };
        {
            let mut rooms = self.0.rooms.borrow_mut();
            let known = rooms.entry(room.clone()).or_default();
            (known.asked, known.role) = (turn, role);
            known.reading = true;
        }
        self.show();
        let (api, asked) = (self.0.api.clone(), room.clone());
        let asking = self.0.work.spawn(async move {
            // Who is banned isn't for everyone who may stop a stream.
            let sanctions = async {
                if looks {
                    api.sanctions(&asked).await
                } else {
                    Ok(Sanctions::default())
                }
            };
            tokio::join!(api.members(&asked), sanctions)
        });
        self.later(async move |here| {
            let none = (Err(Problem::NotReached), Err(Problem::NotReached));
            let (members, sanctions) = asking.await.unwrap_or(none);
            {
                let mut rooms = here.0.rooms.borrow_mut();
                let Some(known) = rooms.get_mut(&room).filter(|known| known.asked == turn) else {
                    return;
                };
                known.reading = false;
                known.failed = members.is_err() || sanctions.is_err();
                if known.failed {
                    here.try_again();
                }
                known.members = members.ok().or(known.members.take());
                known.sanctions = sanctions.ok().or(known.sanctions.take());
            }
            here.show();
        });
    }

    fn try_again(&self) {
        let here = self.clone();
        self.0.again.start(TimerMode::SingleShot, AGAIN, move || {
            let failed = |known: &Known| known.failed && !known.reading;
            let again: Vec<Code> = {
                let rooms = here.0.rooms.borrow();
                let again = rooms.iter().filter(|(_, known)| failed(known));
                again.map(|(room, _)| room.clone()).collect()
            };
            // Without a connection, it's all read when there's one.
            if here.0.news.borrow().link == Link::Live {
                again.into_iter().for_each(|room| here.read(room));
            }
        });
    }

    /// Everything that says any of it, as it is now.
    fn show(&self) {
        if let Some(window) = self.0.window.upgrade() {
            self.show_me(&window);
            self.show_people(&window);
            self.show_several(&window);
            self.show_page(&window);
        }
    }

    fn show_me(&self, window: &AppWindow) {
        let (at, ahead) = self.time();
        let now = self.0.news.borrow();
        let asks = Moderates::get(window);
        let title = mine(&now, (at, ahead));
        let time_out = now.timed_out().filter(|_| !title.is_empty());
        let says = |words: Option<String>| SharedString::from(words.unwrap_or_default());
        asks.set_my_title(title.as_str().into());
        asks.set_my_left(says(time_out.map(|one| left(one.until, at))));
        asks.set_my_until(says(time_out.map(|one| until(one.until, at, ahead))));
        let why = time_out.and_then(|one| one.reason.as_ref());
        asks.set_my_reason(says(why.map(|why| format!("Reason: {why}"))));
    }

    /// What the menus and the lists ask for, of everyone in the room I'm in.
    fn show_people(&self, window: &AppWindow) {
        let lines = self.lines();
        let asks = Moderates::get(window);
        let changed = *self.0.said.borrow() != lines;
        if changed {
            *self.0.said.borrow_mut() = lines;
            asks.set_turn(asks.get_turn() + 1);
        }
        // They're gone, or I may no longer: what's asked about them is over.
        let who = asks.get_who();
        if !who.code.is_empty() && self.line(&who.code).is_none_or(|line| !line.may.ban) {
            // Their name stays while it leaves.
            asks.set_who(Moderated {
                code: "".into(),
                ..who
            });
            asks.set_closes(asks.get_closes() + 1);
        }
    }

    fn lines(&self) -> Vec<Line> {
        let Some(room) = self.about() else {
            return Vec::new();
        };
        let (at, ahead) = self.time();
        let now = self.0.news.borrow();
        let rooms = self.0.rooms.borrow();
        let (Some(mine), Some(known)) = (role_in(&now, &room), rooms.get(&room)) else {
            return Vec::new();
        };
        let admin = is_admin(&now, &room);
        let sounding = self.0.sounding.borrow();
        let me = now.me.as_ref().map(|me| &me.code);
        let inside = now.room.as_ref().filter(|_| now.mine() == Some(&room));
        let is_inside = |code: &Code| inside.is_some_and(|room| room.name_of(code).is_some());
        let here = inside.iter().flat_map(|room| {
            let here = room.here.iter().map(|one| &one.code);
            here.chain(room.streams.iter().map(|one| &one.code))
        });
        let members = known.members.iter().flatten().map(|one| &one.code);
        let mut all: Vec<&Code> = members.chain(here).filter(|code| Some(*code) != me).collect();
        all.sort();
        all.dedup();
        let line = |code: &Code| {
            let may = known.may(mine, code);
            let streams = inside.iter().flat_map(|room| &room.streams);
            let theirs = streams.filter(|one| one.code == *code);
            let shares: Vec<Kind> = theirs.map(|one| one.kind).collect();
            let sounds = |part| may && sounding.contains(&Sound::new(code, part));
            let over = known.sanctions.as_ref().and_then(|all| all.until(code, at));
            Line {
                code: code.clone(),
                may: MayDo {
                    mic: is_inside(code) && sounds(Part::Voice),
                    sound: shares.contains(&Kind::Screen) && sounds(Part::Screen),
                    stop: if may || admin { shares.len() as i32 } else { 0 },
                    time_out: may && over.is_none(),
                    ends: may && over.is_some(),
                    disconnect: (may || admin) && is_inside(code),
                    ban: may,
                },
                shares,
                left: over.map(|over| left(over, at)).unwrap_or_default(),
                until: over.map(|over| until(over, at, ahead)).unwrap_or_default(),
            }
        };
        all.into_iter().map(line).collect()
    }

    fn show_page(&self, window: &AppWindow) {
        let Some(room) = self.page_room() else { return };
        let page = Page::get(window);
        let mut still = Scene::get(window).get_still();
        if *self.0.page.borrow() != room {
            // The rows of another room don't leave this one's.
            self.0.page.borrow_mut().clone_from(&room);
            self.0.ending.borrow_mut().clear();
            still = true;
        }
        let rooms = self.0.rooms.borrow();
        let known = rooms.get(&room);
        let sanctions = known.and_then(|known| known.sanctions.as_ref());
        page.set_known(sanctions.is_some());
        page.set_reading(known.is_some_and(|known| known.reading));
        let failed = known.is_some_and(|known| known.failed);
        page.set_failed(if failed { NOT_READ } else { "" }.into());
        let none = Sanctions::default();
        let all = sanctions.unwrap_or(&none);
        let now = self.0.news.borrow();
        let mine = role_in(&now, &room).unwrap_or_default();
        let may = |code: &str| known.is_some_and(|known| known.may(mine, code));
        let pictures = all.bans.iter().chain(&all.time_outs);
        self.read_faces(pictures.filter_map(|one| one.picture.as_ref()));
        let (at, _) = self.time();
        let lasting = (all.time_outs.iter()).filter(|one| one.until.is_some_and(|until| until > at));
        let timed_out = lasting.map(|one| self.row(one, may(&one.code), &now));
        // Whoever looks after the room can undo any ban, whoever gave it.
        let banned = all.bans.iter().map(|one| self.row(one, true, &now));
        for (list, rows) in [
            (&self.0.timed_out, timed_out.collect::<Vec<_>>()),
            (&self.0.banned, banned.collect()),
        ] {
            let rows = and_who_leaves(list, rows, still);
            arrange(made_here(list), rows, |row| &row.code);
        }
    }

    fn read_faces<'a>(&self, pictures: impl Iterator<Item = &'a String>) {
        let Inner {
            work,
            api,
            tell,
            faces,
            ..
        } = &*self.0;
        faces.borrow_mut().read(pictures, work, api, tell, |read| read);
    }

    fn row(&self, one: &Sanction, may_end: bool, now: &Now) -> Sanctioned {
        let (at, ahead) = self.time();
        let me = now.me.as_ref().map(|me| &me.code);
        let by = match &one.by {
            Some(by) if Some(&by.code) == me => "You",
            Some(by) => by.name.as_str(),
            None => "",
        };
        let when = match one.until {
            Some(until) => moderation::until_when(until, at, ahead),
            None => moderation::since_when(one.at, at, ahead),
        };
        let left = one
            .until
            .map(|until| format!("{} left", moderation::left(until, at)));
        Sanctioned {
            code: one.code.as_str().into(),
            name: one.name.as_str().into(),
            tag: tag(&one.code).into(),
            initials: initials(&one.name).into(),
            picture: self.0.faces.borrow().get(one.picture.as_ref()),
            reason: one.reason.as_deref().unwrap_or_default().into(),
            when: when.into(),
            left: left.unwrap_or_default().into(),
            by: by.into(),
            may_end,
            ending: self.0.ending.borrow().contains(&one.code),
            leaves: false,
        }
    }

    /// From the page: nothing is asked first, and the row leaves once the API has done it.
    fn end(&self, person: &str, what: Act) {
        let Some(room) = self.page_room() else { return };
        let name = {
            let rooms = self.0.rooms.borrow();
            let all = rooms.get(&room).and_then(|known| known.sanctions.as_ref());
            let mut all = (all.into_iter()).flat_map(|all| all.bans.iter().chain(&all.time_outs));
            all.find(|one| one.code == person).map(|one| one.name.clone())
        };
        let Some(name) = name else { return };
        if self.0.ending.borrow_mut().insert(person.into()) {
            self.show();
            let person = person.to_owned();
            self.later(async move |here| {
                let _ = here.act(room, person.clone(), name, what).await;
                here.0.ending.borrow_mut().remove(&person);
                here.show();
            });
        }
    }

    /// From a menu, with nothing to ask first.
    fn at_once(&self, person: &str, what: Act) {
        if let (Some(room), Some(name)) = (self.about(), self.name_of(person)) {
            let person = person.to_owned();
            self.later(async move |here| {
                let _ = here.act(room, person, name, what).await;
            });
        }
    }

    fn name_of(&self, person: &str) -> Option<String> {
        let about = self.about()?;
        let now = self.0.news.borrow();
        let inside = now.room.as_ref().and_then(|room| room.name_of(person));
        inside.map(str::to_owned).or_else(|| {
            let rooms = self.0.rooms.borrow();
            let members = rooms.get(&about)?.members.as_ref()?;
            let member = members.iter().find(|one| one.code == person);
            member.map(|one| one.name.clone())
        })
    }

    fn time_out(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let asks = Moderates::get(&window);
        let lasts = lasts(asks.get_ready(), asks.get_many(), asks.get_unit());
        // From when it's confirmed: the dialog may have been open for a while.
        let until = lasts.and_then(|lasts| self.time().0.checked_add(lasts).ok());
        if let Some(until) = until {
            self.asked(&asks, Act::TimeOut(until, reason(&asks.get_reason())));
        }
    }

    fn ban(&self) {
        if let Some(window) = self.0.window.upgrade() {
            let asks = Moderates::get(&window);
            self.asked(&asks, Act::Ban(reason(&asks.get_reason()), asks.get_messages()));
        }
    }

    /// From a dialog. It stays until the API answers, and then too if nobody could be reached: what was written is kept.
    fn asked(&self, asks: &Moderates, what: Act) {
        let who = asks.get_who();
        let Some(room) = self.about().filter(|_| !who.code.is_empty()) else {
            return;
        };
        asks.set_busy(true);
        let asked = asks.get_asked();
        self.later(async move |here| {
            let answer = here.act(room, who.code.into(), who.name.into(), what).await;
            let Some(window) = here.0.window.upgrade() else {
                return;
            };
            let asks = Moderates::get(&window);
            // It may have been closed, and another one opened.
            if asks.get_asked() == asked {
                asks.set_busy(false);
                if !matches!(answer, Err(Problem::NotReached)) {
                    asks.set_closes(asks.get_closes() + 1);
                }
            }
        });
    }

    /// Asks the API, says what came of it, and reads the room again: after a no, what was offered here was old.
    async fn act(&self, room: Code, person: Code, name: String, what: Act) -> Result<(), Problem> {
        let (api, asked) = (self.0.api.clone(), room.clone());
        let asking = self.0.work.spawn(async move {
            let answer = what.ask(&api, &asked, &person).await;
            answer.map(|()| what.done(&name))
        });
        let answer = asking.await.unwrap_or(Err(Problem::NotReached));
        match &answer {
            Ok(done) => self.0.toasts.good(done.clone()),
            Err(problem) => self.0.toasts.bad(words(problem.clone(), NOT_DONE)),
        }
        if self.0.rooms.borrow().contains_key(&room) {
            self.read(room);
        }
        answer.map(drop)
    }

    async fn follow(
        self,
        mut news: watch::Receiver<Now>,
        mut sounding: watch::Receiver<HashSet<Sound>>,
        mut read: mpsc::UnboundedReceiver<Read>,
    ) {
        let (ticks, here) = (Timer::default(), self.clone());
        ticks.start(TimerMode::Repeated, TICK, move || {
            let lasts =
                |known: &Known| (known.sanctions.as_ref()).is_some_and(|all| !all.time_outs.is_empty());
            let mine = here.0.news.borrow().timed_out().is_some();
            let any = mine || here.0.rooms.borrow().values().any(lasts);
            if any {
                here.show();
            }
        });
        let (mut link, mut heard, mut who) = (Link::Connecting, (0, 0), None);
        loop {
            let now = news.borrow_and_update().clone();
            let me = now.me.as_ref().map(|me| me.code.clone());
            if me != who {
                // It was for whoever was signed in.
                self.0.rooms.borrow_mut().clear();
                who = me;
            }
            let fresh = now.link == Link::Live && link != Link::Live;
            let changed = (now.members_news, now.bans_news) != heard;
            (link, heard) = (now.link, (now.members_news, now.bans_news));
            if fresh {
                self.0.faces.borrow_mut().try_again();
            }
            // The one I'm in, and the one that shows: any other is read when it's needed.
            let mut wanted: Vec<Code> = (self.here().into_iter())
                .chain(self.about())
                .chain(self.page_room())
                .collect();
            wanted.dedup();
            self.0.rooms.borrow_mut().retain(|room, _| wanted.contains(room));
            for room in wanted {
                let role = role_in(&now, &room).unwrap_or_default();
                let known = (self.0.rooms.borrow().get(&room)).is_some_and(|known| known.role == role);
                if !known || fresh || changed {
                    self.read(room);
                }
            }
            self.show();
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Ok(()) = sounding.changed() => {
                    sounding.mark_unchanged();
                    self.show();
                }
                Some(one) = read.recv() => {
                    self.0.faces.borrow_mut().came(one);
                    self.show();
                }
            }
        }
    }
}

fn left(over: Timestamp, at: Timestamp) -> String {
    format!("Timed out, {} left", moderation::left(over, at))
}

fn until(over: Timestamp, at: Timestamp, ahead: i64) -> String {
    format!("Until {}", moderation::until(over, at, ahead))
}
