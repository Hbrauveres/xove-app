//! The page of a person's profile: who they are, where else they are, our rooms, and what's written to them. It opens at
//! once with what's known of them already, and asks for the rest. Changing mine is in `edit`, and the comments in
//! `comments`.
use crate::{
    AppWindow, PageAccount, PageLive, PageName, PageRoom, PageStand, PageStream, ProfilePage, RoomFace,
    RoomRole, Scene, SettingsPage, Watching,
    banner::{Editor as Banners, spots},
    browser,
    card::{self, NO_BROWSER, Read, banner_of, known, page, place},
    person::{initials, tag},
    picture,
    pictures::{self, Pictures},
    rooms,
    rows::{and_who_leaves, arrange, made_here},
    stills::soft,
};
use slint::{Color, ComponentHandle, Global, Image, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::{Api, Problem},
    live::Core,
    networks::Account,
    now::{Banner, Link, Now},
    profile::{MyOwn, Person, SharedRoom},
    room::{Code, Kind},
    rooms::{MyRoom, Role},
    since::{self, Timestamp},
};
use xove_design::{Picture, ToastLine, drawn, lost, tones_of};

mod comments;
mod does;
#[cfg(test)]
mod drawn;
mod edit;
#[cfg(test)]
pub(crate) mod staged;
#[cfg(test)]
pub(crate) mod tests;

/// After this, waiting is said.
const SLOW: Duration = Duration::from_millis(500);
/// How often what's said of time is looked at again.
const MINUTE: Duration = Duration::from_secs(60);
/// How many faces LIVE's card shows. The others are counted.
const FACES: usize = 4;

/// What they stream in a room, and since when, if that's known.
type Streams = Vec<(Kind, Option<Timestamp>)>;

/// What anyone outside sees of their streams: since when, and the colours until nothing can be told in them. It's asked
/// for once for each room and what they stream there, and again each minute.
#[derive(Default)]
struct Looked {
    at: Option<(Code, Vec<Kind>)>,
    streams: Vec<(Kind, Timestamp, Image)>,
}

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Desk(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    core: Core,
    news: watch::Receiver<Now>,
    toasts: ToastLine,
    /// What's known of everyone so far, with the cards'.
    read: Read,
    pictures: RefCell<Pictures>,
    desk_of_images: picture::Desk,
    banners: Rc<Banners>,
    tell: mpsc::UnboundedSender<Told>,
    /// Whose page it is.
    whose: RefCell<Option<Code>>,
    /// Counts the pages and what was asked for each: an answer to an older question changes nothing.
    turn: Cell<u32>,
    stand: Cell<PageStand>,
    trying: Cell<bool>,
    /// Who they were when the page opened: whoever's gone is still called by their name.
    called: RefCell<(String, Option<String>)>,
    rooms: RefCell<Option<Vec<SharedRoom>>>,
    looked: RefCell<Looked>,
    next_name: Cell<Option<Timestamp>>,
    waits: Timer,
    minutes: Timer,
    /// Counts what was asked of the comments.
    talks: Cell<u32>,
    /// The colour of each name, by their picture: it's worked out once.
    inks: RefCell<HashMap<String, Color>>,
    talk: RefCell<comments::Talk>,
    /// Counts how often it was asked what they did.
    counted: Cell<u32>,
    did: RefCell<does::Did>,
    edit: RefCell<Option<edit::Edit>>,
}

enum Told {
    Read(pictures::Read),
    NoBrowser,
}

/// What the page needs from the rest of the window.
pub(crate) struct Around {
    pub read: Read,
    pub desk_of_images: picture::Desk,
    pub banners: Rc<Banners>,
    pub toasts: ToastLine,
    pub news: watch::Receiver<Now>,
}

pub(crate) fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, around: Around) {
    let (tell, told) = mpsc::unbounded_channel();
    let desk = Desk(Rc::new(Inner {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        core: core.clone(),
        news: around.news.clone(),
        toasts: around.toasts,
        read: around.read,
        pictures: RefCell::default(),
        desk_of_images: around.desk_of_images,
        banners: around.banners,
        tell,
        whose: RefCell::default(),
        turn: Cell::default(),
        stand: Cell::new(PageStand::Loading),
        trying: Cell::default(),
        called: RefCell::default(),
        rooms: RefCell::default(),
        looked: RefCell::default(),
        next_name: Cell::default(),
        waits: Timer::default(),
        minutes: Timer::default(),
        talks: Cell::default(),
        inks: RefCell::default(),
        talk: RefCell::default(),
        counted: Cell::default(),
        did: RefCell::default(),
        edit: RefCell::default(),
    }));
    let page = ProfilePage::get(window);
    page.set_before(rows());
    page.set_accounts(rows());
    page.set_rooms(rows());
    page.on_lost(|at, points| Image::from_rgba8_premultiplied(lost(points.max(1).unsigned_abs(), at.into())));
    let shown = window.as_weak();
    page.on_opens(move |code| {
        if let Some(window) = shown.upgrade() {
            window.invoke_go_person(code);
        }
    });
    let (shown, read) = (window.as_weak(), desk.0.read.clone());
    window.on_show_person(move |code| {
        let Some(window) = shown.upgrade() else { return };
        // In their banner's colours. Before it's known, in those their code gives it.
        let known = read.borrow().get(code.as_str()).map(|known| known.banner.clone());
        let banner = known.and_then(|banner| banner.to_rgba8_premultiplied());
        let banner = banner.or_else(|| drawn(&spots(&Banner::default(), &code)));
        rooms::open_person(&window, &code, tones_of(banner.as_ref()));
    });
    let (shown, news) = (window.as_weak(), around.news);
    window.on_go_mine(move || {
        let me = news.borrow().me.as_ref().map(|me| me.code.clone());
        if let (Some(window), Some(me)) = (shown.upgrade(), me) {
            window.invoke_go_person(me.into());
        }
    });
    let here = desk.clone();
    page.on_comes(move |code| here.comes(&code));
    let here = desk.clone();
    page.on_try_again(move || {
        here.0.trying.set(true);
        here.draw();
        here.ask();
        here.ask_for_comments();
        here.ask_what_they_did();
    });
    let toasts = desk.0.toasts.clone();
    page.on_copied(move |says| toasts.good(says));
    let here = desk.clone();
    page.on_go_to(move |network| here.go_to(network));
    let here = desk.clone();
    page.on_goes_live(move || here.goes_live());
    let shown = window.as_weak();
    page.on_goes_back(move || {
        let Some(window) = shown.upgrade() else { return };
        if window.get_can_go_back() {
            window.invoke_back();
        } else {
            window.invoke_go("".into(), SettingsPage::None);
        }
    });
    desk.counts(window);
    desk.writes(&page);
    desk.edits(&page);
    slint::spawn_local(desk.follow(told)).expect("the window's thread is this one");
}

fn rows<T: Clone + 'static>() -> ModelRc<T> {
    ModelRc::new(VecModel::default())
}

/// What a change in the news is about, for this page.
#[derive(PartialEq, Clone)]
struct Numbers {
    people: [u32; 2],
    comments: u32,
    live: bool,
    rooms: Vec<(Code, Role)>,
}

fn numbers(now: &Now) -> Numbers {
    Numbers {
        people: [now.members_news, now.profile_news],
        comments: now.comments_news,
        live: now.link == Link::Live,
        rooms: now
            .rooms
            .iter()
            .map(|room| (room.code.clone(), room.role))
            .collect(),
    }
}

impl Desk {
    async fn follow(self, mut told: mpsc::UnboundedReceiver<Told>) {
        let mut news = self.0.news.clone();
        let mut last = numbers(&news.borrow_and_update());
        loop {
            tokio::select! {
                changed = news.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let (now, signed_out) = {
                        let now = news.borrow_and_update();
                        (numbers(&now), now.link == Link::SignedOut)
                    };
                    if signed_out {
                        self.0.pictures.borrow_mut().clear();
                        self.0.read.borrow_mut().clear();
                    }
                    let back = now.live && !last.live;
                    if back {
                        self.0.pictures.borrow_mut().try_again();
                    }
                    if self.whose().is_some() {
                        if back || now.people != last.people || now.rooms != last.rooms {
                            self.ask();
                        }
                        // The last room we both were in may have ended.
                        if back || now.people[0] != last.people[0] || now.rooms != last.rooms {
                            self.ask_what_they_did();
                        }
                        if back || now.comments != last.comments || now.people[1] != last.people[1] {
                            self.ask_for_comments();
                        }
                        self.draw();
                        self.draw_comments();
                    }
                    last = now;
                }
                Some(one) = told.recv() => match one {
                    Told::NoBrowser => self.0.toasts.bad(NO_BROWSER),
                    Told::Read(one) => {
                        self.0.pictures.borrow_mut().came(one);
                        self.draw();
                        self.draw_comments();
                    }
                },
            }
        }
    }

    fn page(&self, with: impl FnOnce(&AppWindow, &ProfilePage)) {
        if let Some(window) = self.0.window.upgrade() {
            with(&window, &ProfilePage::get(&window));
        }
    }

    fn whose(&self) -> Option<Code> {
        self.0.whose.borrow().clone()
    }

    fn is_mine(&self) -> bool {
        let now = self.0.news.borrow();
        let me = now.me.as_ref().map(|me| &me.code);
        me.is_some() && me == self.0.whose.borrow().as_ref()
    }

    /// Nothing moves: Windows shows no animations.
    fn is_still(&self) -> bool {
        (self.0.window.upgrade()).is_none_or(|window| Scene::get(&window).get_still())
    }

    fn next_turn(&self) -> u32 {
        self.0.turn.set(self.0.turn.get().wrapping_add(1));
        self.0.turn.get()
    }

    /// Whoever's page comes, right away: what's drawn next is theirs. Nobody's: it's no longer there.
    fn comes(&self, code: &str) {
        self.stop_editing();
        self.next_turn();
        let inner = &self.0;
        // Perhaps only from a comment on the page before this one.
        *inner.called.borrow_mut() = self.seen(code).unwrap_or_default();
        *inner.talk.borrow_mut() = comments::Talk::default();
        *inner.rooms.borrow_mut() = None;
        *inner.looked.borrow_mut() = Looked::default();
        self.forget_what_they_did();
        inner.trying.set(false);
        inner.next_name.set(None);
        if code.is_empty() {
            *inner.whose.borrow_mut() = None;
            inner.waits.stop();
            inner.minutes.stop();
            return;
        }
        *inner.whose.borrow_mut() = Some(code.to_owned());
        let known = inner.read.borrow().contains_key(code);
        inner.stand.set(if known {
            PageStand::Here
        } else {
            PageStand::Loading
        });
        self.page(|_, page| {
            page.set_slow(false);
            page.set_writes(false);
            page.set_answers(SharedString::default());
            page.set_picture(Image::default());
            made_here(&page.get_accounts()).clear();
            made_here(&page.get_rooms()).clear();
            made_here(&page.get_before()).clear();
            made_here(&page.get_comments()).clear();
        });
        self.draw();
        self.draw_comments();
        let here = self.clone();
        inner.waits.start(TimerMode::SingleShot, SLOW, move || {
            here.page(|_, page| page.set_slow(true));
        });
        let here = self.clone();
        inner.minutes.start(TimerMode::Repeated, MINUTE, move || {
            here.0.looked.borrow_mut().at = None;
            here.draw();
            here.draw_comments();
        });
        self.ask();
        self.ask_for_comments();
        self.ask_what_they_did();
    }

    /// Their name and their picture, wherever they were seen last.
    fn seen(&self, code: &str) -> Option<(String, Option<String>)> {
        if let Some(known) = self.0.read.borrow().get(code) {
            let profile = &known.person.profile;
            return Some((profile.name.clone(), profile.picture.clone()));
        }
        let now = self.0.news.borrow();
        let me = now.me.iter().map(|me| (&me.code, &me.name, &me.picture));
        let there = now.room.iter().flat_map(|room| &room.here);
        let there = there.map(|one| (&one.code, &one.name, &one.picture));
        let outside = now.rooms.iter().flat_map(|room| &room.here);
        let outside = outside.map(|one| (&one.code, &one.name, &one.picture));
        let found = me.chain(there).chain(outside).find(|(one, ..)| *one == code);
        let found = found.map(|(_, name, picture)| (name.clone(), picture.clone()));
        found.or_else(|| self.0.talk.borrow().wrote(code))
    }

    /// Asks who they are, and our rooms. What's known stays meanwhile.
    fn ask(&self) {
        let Some(code) = self.whose() else { return };
        let (turn, mine) = (self.next_turn(), self.is_mine());
        let (api, asked) = (self.0.api.clone(), code.clone());
        let asking = self.0.work.spawn(async move {
            let who = async {
                let own = if mine {
                    Some(api.my_own().await?)
                } else {
                    let person = api.find_person(&asked).await?;
                    person.map(|person| MyOwn {
                        person,
                        next_name: None,
                    })
                };
                let Some(own) = own else { return Ok(None) };
                let banner = banner_of(&api, &own.person.profile.banner, &asked).await;
                Ok(Some((own, banner)))
            };
            let rooms = async {
                if mine {
                    return None;
                }
                api.shared_rooms(&asked).await.ok().flatten()
            };
            tokio::join!(who, rooms)
        });
        let here = self.clone();
        let answer = async move {
            let (who, rooms) = asking.await.unwrap_or((Err(Problem::NotReached), None));
            if turn != here.0.turn.get() || here.whose().as_ref() != Some(&code) {
                return;
            }
            here.0.trying.set(false);
            if let Some(rooms) = rooms {
                *here.0.rooms.borrow_mut() = Some(rooms);
            }
            match who {
                Ok(Some((own, banner))) => {
                    here.0.next_name.set(own.next_name);
                    here.knows(code, own.person, banner);
                    here.0.stand.set(PageStand::Here);
                }
                Ok(None) => {
                    here.stop_editing();
                    here.0.read.borrow_mut().remove(&code);
                    here.0.stand.set(PageStand::Gone);
                }
                Err(Problem::SignedOut) => here.0.core.session_ended(),
                // What's there is still good enough to read.
                Err(_) if here.0.stand.get() == PageStand::Here => {}
                Err(_) => here.0.stand.set(PageStand::Failed),
            }
            here.draw();
            here.draw_comments();
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn knows(&self, code: Code, person: Person, banner: Option<Picture>) {
        *self.0.called.borrow_mut() = (person.profile.name.clone(), person.profile.picture.clone());
        let mut read = self.0.read.borrow_mut();
        // The same banner stays the same picture, so nothing of it is drawn again.
        let was = read.get(&code);
        let same = was.filter(|was| was.person.profile.banner == person.profile.banner && banner.is_some());
        let new = match same {
            Some(was) => card::Known {
                person,
                ..was.clone()
            },
            None => known(person, banner),
        };
        read.insert(code, new);
    }

    /// The pictures of everyone on the page are read once, and the page is drawn again as each comes.
    fn read_pictures(&self) {
        let now = self.0.news.borrow();
        let talk = self.0.talk.borrow();
        let rooms = self.0.rooms.borrow();
        let called = self.0.called.borrow();
        let live = self.live_in(&now).map(|(room, _)| room);
        let here = live.iter().flat_map(|room| room.here.iter().take(FACES + 1));
        let all = called.1.iter();
        let all = all.chain(now.rooms.iter().filter_map(|room| room.picture.as_ref()));
        let all = all.chain(rooms.iter().flatten().filter_map(|room| room.picture.as_ref()));
        let all = all.chain(here.filter_map(|face| face.picture.as_ref()));
        let all = all.chain(talk.pictures());
        self.0
            .pictures
            .borrow_mut()
            .read(all, &self.0.work, &self.0.api, &self.0.tell, Told::Read);
    }

    /// The page as it all is now. What's the same isn't touched.
    fn draw(&self) {
        let Some(code) = self.whose() else { return };
        self.read_pictures();
        let (mine, still) = (self.is_mine(), self.is_still());
        let inner = &self.0;
        let (read, pictures) = (inner.read.borrow(), inner.pictures.borrow());
        let now = inner.news.borrow();
        let (name, picture) = inner.called.borrow().clone();
        let known = read.get(&code).filter(|_| inner.stand.get() == PageStand::Here);
        self.page(|_, page| {
            page.set_stand(inner.stand.get());
            page.set_trying(inner.trying.get());
            page.set_mine(mine);
            page.set_initials(initials(&name).into());
            page.set_name(name.as_str().into());
            page.set_tag(tag(&code).into());
            let face = pictures.get(picture.as_ref());
            // The last one stays until the new one is here.
            if face.size().width > 0 || picture.is_none() {
                page.set_picture(face);
            }
            page.set_whole(known.is_some());
            match read.get(&code) {
                Some(known) => {
                    page.set_banner(known.banner.clone());
                    page.set_pixels(known.person.profile.banner.pixels);
                }
                None => page.set_banner(Image::default()),
            }
            let profile = known.map(|known| &known.person.profile);
            page.set_about(
                profile
                    .and_then(|one| one.about.as_deref())
                    .unwrap_or_default()
                    .trim()
                    .into(),
            );
            page.set_joined(profile.and_then(|one| one.joined_on()).unwrap_or_default().into());
            page.set_admin(profile.is_some_and(|one| one.admin));
            page.set_founder(profile.is_some_and(|one| one.founder));
            let previous = known.iter().flat_map(|known| &known.person.previous);
            let previous = previous.map(|name| PageName {
                name: name.as_str().into(),
                leaves: false,
            });
            arrange(made_here(&page.get_before()), previous.collect(), |one| &one.name);
            let accounts = profile.iter().flat_map(|one| &one.accounts).map(account);
            let list = page.get_accounts();
            let accounts = and_who_leaves(&list, accounts.collect(), still);
            arrange(made_here(&list), accounts, |one| &one.id);
            let shared = inner.rooms.borrow();
            let rooms: Vec<_> = if mine {
                let all = xove_core::rooms::in_order(&now.rooms).into_iter();
                all.map(|room| (&room.code, &room.name, room.picture.as_ref(), room.role))
                    .collect()
            } else {
                let all = shared.iter().flatten();
                all.map(|room| (&room.code, &room.name, room.picture.as_ref(), room.role))
                    .collect()
            };
            page.set_rooms_known(mine || shared.is_some());
            let rooms = rooms.into_iter().map(|(code, name, picture, role)| PageRoom {
                code: code.as_str().into(),
                name: name.as_str().into(),
                letters: xove_core::rooms::letters(name).into(),
                picture: pictures.get(picture),
                role: match role {
                    Role::Owner => RoomRole::Owner,
                    Role::Moderator => RoomRole::Moderator,
                    Role::Member => RoomRole::Member,
                },
                leaves: false,
            });
            let list = page.get_rooms();
            let rooms = and_who_leaves(&list, rooms.collect(), still);
            arrange(made_here(&list), rooms, |room| &room.code);
            match self
                .live_in(&now)
                .filter(|_| inner.stand.get() != PageStand::Gone)
            {
                Some((room, streams)) => {
                    self.looks(&room.code, &streams);
                    let live = self::live(room, &streams, &now, &pictures, &inner.looked.borrow());
                    if !same_live(&page.get_live(), &live) {
                        page.set_live(live);
                    }
                    page.set_is_live(true);
                }
                None => page.set_is_live(false),
            }
        });
        drop(now);
        self.draw_edit();
    }

    /// Looks at their streams as anyone outside does, when that wasn't done yet for these.
    fn looks(&self, room: &Code, streams: &[(Kind, Option<Timestamp>)]) {
        let at = Some((room.clone(), streams.iter().map(|(kind, _)| *kind).collect()));
        let Some(code) = self.whose().filter(|_| self.0.looked.borrow().at != at) else {
            return;
        };
        self.0.looked.borrow_mut().at.clone_from(&at);
        let (api, room) = (self.0.api.clone(), room.clone());
        let asking = self.0.work.spawn(async move { api.look(&room).await });
        let here = self.clone();
        let answer = async move {
            let Ok(Ok(look)) = asking.await else { return };
            if here.0.looked.borrow().at != at || here.whose().as_ref() != Some(&code) {
                return;
            }
            let theirs = look.streams.into_iter().filter(|one| one.code == code);
            let theirs = theirs.map(|one| {
                let colours = one.cover.map(|cover| Image::from_rgba8(soft(&cover)));
                (one.kind, one.since, colours.unwrap_or_default())
            });
            here.0.looked.borrow_mut().streams = theirs.collect();
            here.draw();
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    /// The room of mine where they're live, mine of now first, with what they stream there and since when, when that's known.
    fn live_in<'a>(&self, now: &'a Now) -> Option<(&'a MyRoom, Streams)> {
        let whose = self.0.whose.borrow();
        let code = whose.as_ref()?;
        let streams = |room: &'a MyRoom| -> Streams {
            match now.room.as_ref().filter(|_| now.mine() == Some(&room.code)) {
                Some(inside) => {
                    let theirs = inside.streams.iter().filter(|one| one.code == *code);
                    theirs.map(|one| (one.kind, Some(one.since))).collect()
                }
                None => {
                    let theirs = room.streams.iter().filter(|one| one.code == *code);
                    theirs.map(|one| (one.kind, None)).collect()
                }
            }
        };
        let (here, others): (Vec<_>, Vec<_>) =
            now.rooms.iter().partition(|room| now.mine() == Some(&room.code));
        let all = here.into_iter().chain(others).map(|room| (room, streams(room)));
        all.into_iter().find(|(_, streams)| !streams.is_empty())
    }

    /// To their room. With a seat in it, their stream goes on the stage; otherwise it's looked at from outside.
    fn goes_live(&self) {
        let Some((window, code)) = self.0.window.upgrade().zip(self.whose()) else {
            return;
        };
        let to = {
            let now = self.0.news.borrow();
            self.live_in(&now).map(|(room, streams)| {
                let seated = now.seated_in() == Some(&room.code);
                let screen = streams.iter().any(|(kind, _)| *kind == Kind::Screen);
                (room.code.clone(), seated, screen)
            })
        };
        if let Some((room, seated, screen)) = to {
            window.invoke_go(room.into(), SettingsPage::None);
            if seated {
                let what = if screen { "screen" } else { "camera" };
                Watching::get(&window).invoke_pick(format!("{code} {what}").into());
            }
        }
    }

    fn go_to(&self, network: i32) {
        let page = self.whose().and_then(|code| {
            let read = self.0.read.borrow();
            let accounts = &read.get(&code)?.person.profile.accounts;
            page(
                accounts
                    .iter()
                    .find(|account| place(account.network) == network)?,
            )
        });
        if let Some(page) = page {
            let tell = self.0.tell.clone();
            browser::open(&page, move |error| {
                eprintln!("The browser didn't open: {error}");
                let _ = tell.send(Told::NoBrowser);
            });
        }
    }
}

fn account(account: &Account) -> PageAccount {
    let link = account.url.as_deref().unwrap_or_default();
    PageAccount {
        id: account.network.title().into(),
        network: place(account.network),
        handle: account.handle.as_str().into(),
        link: link.into(),
        says: link.trim_start_matches("https://").into(),
        has_page: page(account).is_some(),
        leaves: false,
    }
}

fn live(
    room: &MyRoom,
    streams: &[(Kind, Option<Timestamp>)],
    now: &Now,
    pictures: &Pictures,
    looked: &Looked,
) -> PageLive {
    let seen = |kind: Kind| looked.streams.iter().find(|(one, ..)| *one == kind);
    let inside = now.room.as_ref().filter(|_| now.mine() == Some(&room.code));
    let here: Vec<_> = match inside {
        Some(inside) => {
            let here = inside.here.iter();
            here.map(|one| (&one.code, &one.name, one.picture.as_ref()))
                .collect()
        }
        None => {
            let here = room.here.iter();
            here.map(|one| (&one.code, &one.name, one.picture.as_ref()))
                .collect()
        }
    };
    let people = inside
        .map_or(room.people as usize, |inside| inside.here.len())
        .max(here.len());
    let faces = here
        .into_iter()
        .take(FACES)
        .map(|(code, name, picture)| RoomFace {
            code: code.as_str().into(),
            name: name.as_str().into(),
            initials: initials(name).into(),
            picture: pictures.get(picture),
            leaves: false,
        });
    let said = |(kind, since): &(Kind, Option<Timestamp>)| -> SharedString {
        let since = since.or_else(|| seen(*kind).map(|(_, since, _)| *since));
        let time = since.map(|since| since::lasted(since, Timestamp::now()));
        time.unwrap_or_default().into()
    };
    PageLive {
        time: streams.first().map(said).unwrap_or_default(),
        room: room.code.as_str().into(),
        name: room.name.as_str().into(),
        letters: room.letters().into(),
        picture: pictures.get(room.picture.as_ref()),
        people: people as i32,
        faces: ModelRc::new(VecModel::from(faces.collect::<Vec<_>>())),
        streams: ModelRc::new(VecModel::from_iter(streams.iter().map(|one| {
            PageStream {
                camera: one.0 == Kind::Camera,
                still: seen(one.0)
                    .map(|(.., colours)| colours.clone())
                    .unwrap_or_default(),
                time: said(one),
            }
        }))),
    }
}

/// Two lists with the same in them aren't equal to Slint.
fn same_live(one: &PageLive, other: &PageLive) -> bool {
    use slint::Model;
    let apart = PageLive {
        faces: other.faces.clone(),
        streams: other.streams.clone(),
        ..one.clone()
    };
    apart == *other && one.faces.iter().eq(other.faces.iter()) && one.streams.iter().eq(other.streams.iter())
}
