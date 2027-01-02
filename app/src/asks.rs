//! Who asks to join the rooms I look after, on Home, with the answer right there.
use crate::{
    AppWindow, HomeAsk, Scene,
    join::words,
    person::initials,
    pictures::{Pictures, Read},
    rows::{and_who_leaves, arrange, made_here},
};
use slint::{ComponentHandle, Global, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::{Api, Problem},
    coming_in::Asker,
    live::Core,
    now::{Link, Now},
    room::Code,
    rooms::MyRoom,
};
use xove_design::ToastLine;

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
/// Until what couldn't be read is asked for again.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });

/// Someone, and the room they ask to join: its code and its name.
struct Ask {
    room: Code,
    named: String,
    who: Asker,
}

impl Ask {
    fn id(&self) -> String {
        format!("{}/{}", self.room, self.who.code)
    }
}

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Ways {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    toasts: ToastLine,
    lists: Rc<Lists>,
}

struct Lists {
    shown: ModelRc<HomeAsk>,
    read: RefCell<Vec<Ask>>,
    faces: RefCell<Pictures>,
    tell: mpsc::UnboundedSender<Read>,
    /// The rooms someone waits at, by the last news.
    rooms: RefCell<Vec<(Code, String)>>,
    /// Those that take nobody new for now: who waits at one can only be declined.
    shut: RefCell<HashSet<Code>>,
    /// Those whose answer is on its way: a second press says nothing new.
    answering: RefCell<HashSet<String>>,
    /// Counts what was asked: an answer to an older question is dropped.
    turn: Cell<u32>,
    again: Timer,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine) {
    listen(window, work, api, core.now(), toasts);
}

pub fn listen(window: &AppWindow, work: &Handle, api: &Api, news: watch::Receiver<Now>, toasts: &ToastLine) {
    let (tell, read) = mpsc::unbounded_channel();
    let ways = Ways {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        toasts: toasts.clone(),
        lists: Rc::new(Lists {
            shown: ModelRc::new(VecModel::default()),
            read: RefCell::default(),
            faces: RefCell::default(),
            tell,
            rooms: RefCell::default(),
            shut: RefCell::default(),
            answering: RefCell::default(),
            turn: Cell::default(),
            again: Timer::default(),
        }),
    };
    window.set_home_asks(ways.lists.shown.clone());
    let here = ways.clone();
    window.on_let_in(move |id| here.answers(&id, true));
    let here = ways.clone();
    window.on_decline(move |id| here.answers(&id, false));
    slint::spawn_local(ways.follow(news, read)).expect("the window's thread is this one");
}

impl Ways {
    fn later<F: Future<Output = ()> + 'static>(&self, what: impl FnOnce(Self) -> F) {
        slint::spawn_local(what(self.clone())).expect("the window's thread is this one");
    }

    fn answers(&self, id: &SharedString, let_in: bool) {
        let read = self.lists.read.borrow();
        let Some(ask) = read.iter().find(|ask| ask.id() == id.as_str()) else {
            return;
        };
        if self.lists.answering.borrow_mut().insert(ask.id()) {
            let (id, room, person) = (ask.id(), ask.room.clone(), ask.who.code.clone());
            self.later(move |here| here.answer(id, room, person, let_in));
            drop(read);
            self.show();
        }
    }

    async fn answer(self, id: String, room: Code, person: Code, let_in: bool) {
        let api = self.api.clone();
        let asking = self
            .work
            .spawn(async move { api.answer(&room, &person, let_in).await });
        let answer = asking.await.unwrap_or(Err(Problem::NotReached));
        self.lists.answering.borrow_mut().remove(&id);
        match answer {
            Ok(_) => {
                self.lists.read.borrow_mut().retain(|ask| ask.id() != id);
                self.show();
            }
            Err(problem) => {
                self.toasts.bad(words(problem, NOT_DONE));
                self.show();
            }
        }
        self.read().await;
    }

    async fn read(self) {
        let turn = self.lists.turn.get() + 1;
        self.lists.turn.set(turn);
        let rooms = self.lists.rooms.borrow().clone();
        let asking: Vec<_> = rooms
            .into_iter()
            .map(|(room, named)| {
                let api = self.api.clone();
                let asked = room.clone();
                let answer = self.work.spawn(async move { api.askers(&asked).await });
                (room, named, answer)
            })
            .collect();
        let (mut asks, mut failed) = (Vec::new(), false);
        for (room, named, answer) in asking {
            match answer.await.unwrap_or(Err(Problem::NotReached)) {
                Ok(some) => asks.extend(some.into_iter().map(|who| Ask {
                    room: room.clone(),
                    named: named.clone(),
                    who,
                })),
                // Those of this room that were read before stay.
                Err(_) if turn == self.lists.turn.get() => {
                    failed = true;
                    let mut read = self.lists.read.borrow_mut();
                    asks.extend(read.extract_if(.., |ask| ask.room == room));
                }
                Err(_) => return,
            }
        }
        if turn == self.lists.turn.get() {
            // Whoever waits for longer is first.
            asks.sort_by_key(|ask| ask.who.at);
            self.lists.read.replace(asks);
            self.show();
            self.says_failed(failed);
            if failed {
                let this = self.clone();
                let again = move || this.later(Self::read);
                self.lists.again.start(TimerMode::SingleShot, AGAIN, again);
            } else {
                self.lists.again.stop();
            }
        }
    }

    fn says_failed(&self, failed: bool) {
        if let Some(window) = self.window.upgrade() {
            window.set_home_asks_failed(failed);
        }
    }

    fn show(&self) {
        let read = self.lists.read.borrow();
        let mut faces = self.lists.faces.borrow_mut();
        let shown = read.iter().filter_map(|ask| ask.who.picture.as_ref());
        faces.read(shown, &self.work, &self.api, &self.lists.tell, |one| one);
        let answering = self.lists.answering.borrow();
        let shut = self.lists.shut.borrow();
        let row = |ask: &Ask| HomeAsk {
            answering: answering.contains(&ask.id()),
            leaves: false,
            id: ask.id().into(),
            name: ask.who.name.as_str().into(),
            initials: initials(&ask.who.name).into(),
            picture: faces.get(ask.who.picture.as_ref()),
            room: ask.named.as_str().into(),
            shut: shut.contains(&ask.room),
        };
        let still = self
            .window
            .upgrade()
            .is_none_or(|window| Scene::get(&window).get_still());
        // Whoever is no longer there leaves little by little, from where they are.
        let rows = and_who_leaves(&self.lists.shown, read.iter().map(row).collect(), still);
        arrange(made_here(&self.lists.shown), rows, |row| &row.id);
    }

    async fn follow(self, mut news: watch::Receiver<Now>, mut read: mpsc::UnboundedReceiver<Read>) {
        let (mut link, mut seen) = (Link::Connecting, (0, Vec::new()));
        loop {
            let now = news.borrow_and_update().clone();
            let back = now.link == Link::Live && link != Link::Live;
            if back {
                self.lists.faces.borrow_mut().try_again();
            }
            link = now.link;
            let waited_at = now.rooms.iter().filter(|room| room.asks > 0);
            let asks: Vec<_> = waited_at
                .map(|room| (room.code.clone(), room.name.clone(), room.asks))
                .collect();
            if seen != (now.members_news, asks.clone()) || (back && !asks.is_empty()) {
                let rooms = asks.iter().map(|(code, name, _)| (code.clone(), name.clone()));
                self.lists.rooms.replace(rooms.collect());
                // Whoever asked at a room that's no longer mine to look after, or of whoever signed out, goes at once.
                let here = |ask: &Ask| asks.iter().any(|(code, ..)| *code == ask.room);
                self.lists.read.borrow_mut().retain(here);
                self.show();
                self.later(Self::read);
            }
            seen = (now.members_news, asks);
            let keeps = |room: &&MyRoom| {
                room.restriction
                    .as_ref()
                    .is_some_and(|one| one.kind.keeps_people_out())
            };
            let shut = now.rooms.iter().filter(keeps).map(|room| room.code.clone());
            let shut: HashSet<_> = shut.collect();
            if *self.lists.shut.borrow() != shut {
                self.lists.shut.replace(shut);
                self.show();
            }
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Some(one) = read.recv() => {
                    self.lists.faces.borrow_mut().came(one);
                    self.show();
                }
            }
        }
    }
}
