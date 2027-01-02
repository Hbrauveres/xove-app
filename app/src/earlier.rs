//! What happened in my rooms, on Home: who was live, and who joined. What's asked, and when, is `core/src/earlier.rs`.
use crate::{
    AppWindow, HomeEvent, Scene, clock,
    person::initials,
    pictures::{Pictures, Read},
    rows::{and_who_leaves, arrange, made_here},
};
use slint::{ComponentHandle, Global, ModelRc, Timer, TimerMode, VecModel, Weak};
use std::{cell::RefCell, rc::Rc, time::Duration};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
    time::Instant,
};
use xove_core::{
    api::{Api, Problem},
    earlier::{Ask, Earlier, Turn, What},
    live::Core,
    now::{Link, Now},
    room::Code,
    since::{self, Timestamp},
};

/// "2 hours ago" is another number by then.
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct Clock {
    /// What time it is, and how many seconds this person's clock is ahead of UTC.
    today: fn() -> (Timestamp, i64),
    /// For what's waited for.
    passed: fn() -> Instant,
}

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Ways {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    clock: Clock,
    kept: Rc<Kept>,
}

struct Kept {
    shown: ModelRc<HomeEvent>,
    list: RefCell<Earlier>,
    /// Mine, by the last news: the code and the name.
    rooms: RefCell<Vec<(Code, String)>>,
    faces: RefCell<Pictures>,
    tell: mpsc::UnboundedSender<Read>,
    again: Timer,
    minutes: Timer,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let clock = Clock {
        today: || (Timestamp::now(), clock::ahead()),
        passed: Instant::now,
    };
    listen(window, work, api, core.now(), clock);
}

fn listen(window: &AppWindow, work: &Handle, api: &Api, news: watch::Receiver<Now>, clock: Clock) {
    let (tell, read) = mpsc::unbounded_channel();
    let ways = Ways {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        clock,
        kept: Rc::new(Kept {
            shown: ModelRc::new(VecModel::default()),
            list: RefCell::default(),
            rooms: RefCell::default(),
            faces: RefCell::default(),
            tell,
            again: Timer::default(),
            minutes: Timer::default(),
        }),
    };
    window.set_home_earlier(ways.kept.shown.clone());
    window.set_home_earlier_loading(true);
    let here = ways.clone();
    window.on_home_near_end(move |near| {
        here.kept.list.borrow_mut().near_end(near);
        here.goes_on();
    });
    let here = ways.clone();
    window.on_home_comes_or_goes(move || {
        here.counts_again();
        here.goes_on();
    });
    let here = ways.clone();
    let minute = move || here.counts_again();
    ways.kept.minutes.start(TimerMode::Repeated, MINUTE, minute);
    slint::spawn_local(ways.follow(news, read)).expect("the window's thread is this one");
}

impl Ways {
    /// Says again how long ago each was. Only those that say something else are drawn again.
    fn counts_again(&self) {
        let window = self.window.upgrade();
        if window.is_some_and(|window| window.get_home_shows()) {
            self.show();
        }
    }

    /// Asks for what's to be asked for now, or looks again when it's time.
    fn goes_on(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let turn = {
            let mut list = self.kept.list.borrow_mut();
            list.home(window.get_home_shows());
            list.turn((self.clock.passed)())
        };
        self.kept.again.stop();
        match turn {
            Turn::Ask(ask) => {
                let asking = self.clone().ask(ask);
                slint::spawn_local(asking).expect("the window's thread is this one");
            }
            Turn::Wait(wait) => {
                let here = self.clone();
                let again = move || here.goes_on();
                self.kept.again.start(TimerMode::SingleShot, wait, again);
            }
            Turn::Nothing => {}
        }
    }

    async fn ask(self, ask: Ask) {
        let (api, before) = (self.api.clone(), ask.before.clone());
        let asking = self
            .work
            .spawn(async move { api.earlier(before.as_deref()).await });
        let answer = asking.await.unwrap_or(Err(Problem::NotReached));
        {
            let mut list = self.kept.list.borrow_mut();
            list.came(&ask, answer, (self.clock.passed)());
            // The window says it again once it has shown this answer.
            list.near_end(false);
        }
        self.show();
        if let Some(window) = self.window.upgrade() {
            window.set_home_earlier_answers(window.get_home_earlier_answers().wrapping_add(1));
        }
        self.goes_on();
    }

    fn show(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let (list, rooms) = (self.kept.list.borrow(), self.kept.rooms.borrow());
        let mut faces = self.kept.faces.borrow_mut();
        let shown = list.shown(&rooms).filter_map(|(entry, _)| entry.picture.as_ref());
        faces.read(shown, &self.work, &self.api, &self.kept.tell, |one| one);
        let (now, ahead) = (self.clock.today)();
        let rows = list.shown(&rooms).map(|(entry, room)| HomeEvent {
            id: entry.id().into(),
            name: entry.name.as_str().into(),
            live: entry.what == What::Live,
            room: room.into(),
            when: since::lately(entry.at, now, ahead).into(),
            initials: initials(&entry.name).into(),
            picture: faces.get(entry.picture.as_ref()),
            leaves: false,
        });
        let still = Scene::get(&window).get_still();
        let rows = and_who_leaves(&self.kept.shown, rows.collect(), still);
        arrange(made_here(&self.kept.shown), rows, |row| &row.id);
        window.set_home_earlier_loading(!list.answered());
    }

    async fn follow(self, mut news: watch::Receiver<Now>, mut read: mpsc::UnboundedReceiver<Read>) {
        let mut link = Link::Connecting;
        loop {
            let now = news.borrow_and_update().clone();
            if now.link == Link::Live && link != Link::Live {
                self.kept.faces.borrow_mut().try_again();
            }
            link = now.link;
            {
                let mut list = self.kept.list.borrow_mut();
                if link == Link::SignedOut {
                    list.clear();
                    self.kept.faces.borrow_mut().clear();
                }
                list.link(link == Link::Live);
                list.news(now.earlier_news);
            }
            let rooms: Vec<_> = now.rooms.into_iter().map(|room| (room.code, room.name)).collect();
            if link == Link::SignedOut || *self.kept.rooms.borrow() != rooms {
                self.kept.rooms.replace(rooms);
                self.show();
            }
            self.goes_on();
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Some(one) = read.recv() => {
                    self.kept.faces.borrow_mut().came(one);
                    self.show();
                }
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        Showing,
        made_up::{self, Answer, pause, until},
        rooms::tests::{room, show},
    };
    use i_slint_backend_testing::ElementHandle;
    use slint::{LogicalPosition, LogicalSize, Model, platform::WindowEvent};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicI64, AtomicU16, AtomicU64, Ordering::SeqCst},
    };

    /// Minutes after noon on a Friday.
    static MINUTES: AtomicI64 = AtomicI64::new(0);

    /// Time passes only when a test says so. Between two looks there are ten seconds, so nothing is waited for.
    const CLOCK: Clock = Clock {
        today: || {
            let noon: Timestamp = "2027-01-01T12:00:00Z".parse().unwrap();
            let minutes = MINUTES.load(SeqCst);
            (
                Timestamp::from_second(noon.as_second() + minutes * 60).unwrap(),
                0,
            )
        },
        passed: || {
            static LOOKS: AtomicU64 = AtomicU64::new(0);
            static FIRST: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
            *FIRST + Duration::from_secs(10 * LOOKS.fetch_add(1, SeqCst))
        },
    };

    const NINA: &str = r#"{"room":"SOFA0000","code":"NINA","name":"Nina","picture":null,"what":"live",
        "from":"2027-01-01T09:00:00Z","at":"2027-01-01T10:00:00Z"}"#;
    const DAVI: &str = r#"{"room":"GAMES000","code":"DAVI","name":"Davi","picture":null,"what":"joined",
        "from":null,"at":"2026-12-30T10:00:00Z"}"#;

    fn page(entries: &[&str], next: &str) -> Answer {
        Answer::ok(format!(r#"{{"entries":[{}],"next":{next}}}"#, entries.join(",")))
    }

    struct Home {
        window: AppWindow,
        rooms: Rc<VecModel<crate::RailRoom>>,
        tell: watch::Sender<Now>,
        asked: Arc<Mutex<Vec<String>>>,
        _work: tokio::runtime::Runtime,
    }

    impl Home {
        fn new(answer: impl Fn(&str) -> Answer + Send + Sync + 'static) -> Self {
            let work = tokio::runtime::Runtime::new().unwrap();
            let asked: Arc<Mutex<Vec<String>>> = Arc::default();
            let noted = asked.clone();
            let (api, _) = made_up::api(move |what| {
                noted.lock().unwrap().push(what.into());
                answer(what)
            });
            let window = AppWindow::new().unwrap();
            window.set_showing(Showing::App);
            window.show().unwrap();
            window.window().set_size(LogicalSize::new(1280.0, 720.0));
            let rooms = Rc::new(VecModel::default());
            window.set_rooms(ModelRc::from(rooms.clone()));
            let (tell, news) = watch::channel(Now::default());
            listen(&window, work.handle(), &api, news, CLOCK);
            let home = Self {
                window,
                rooms,
                tell,
                asked,
                _work: work,
            };
            home.now(|now| {
                now.link = Link::Live;
                now.rooms = vec![room("SOFA0000")];
            });
            home
        }

        fn now(&self, change: impl FnOnce(&mut Now)) {
            self.tell.send_modify(change);
            let now = self.tell.borrow().clone();
            show(&self.window, &self.rooms, &now, &Pictures::default());
        }

        fn says(&self, name: &str) -> bool {
            ElementHandle::find_by_accessible_label(&self.window, name)
                .next()
                .is_some()
        }

        fn asked(&self) -> usize {
            self.asked.lock().unwrap().len()
        }

        fn many(&self) -> usize {
            self.window.get_home_earlier().row_count()
        }
    }

    fn alive(test: impl Future<Output = ()> + 'static) {
        made_up::run(async move {
            test.await;
            let _ = slint::quit_event_loop();
        });
    }

    /// Run by `made_up`, with the window alive.
    pub fn what_happened_is_read_while_home_shows_and_again_after_a_change() {
        static WORKS: AtomicU16 = AtomicU16::new(200);
        let home = Home::new(|_| match WORKS.load(SeqCst) {
            200 => page(&[NINA, DAVI], "null"),
            no => Answer::no(no),
        });
        assert!(!home.says("Nothing new"), "it isn't known yet");
        alive(async move {
            let nina = "Nina was live in SOFA0000, 2 hours ago";
            until("Nina", || home.says(nina)).await;
            until("its title", || home.says("Earlier")).await;
            assert_eq!(home.many(), 1, "one of a room that isn't known yet is left out");
            home.now(|now| now.rooms.push(room("GAMES000")));
            until("Davi", || home.says("Davi joined GAMES000, Wednesday")).await;
            pause().await;
            assert_eq!(home.asked(), 1, "the room's name is known here");

            // With another page open it isn't asked for, and it is when Home is back.
            home.window.set_open("SOFA0000".into());
            pause().await;
            home.now(|now| now.earlier_news += 1);
            pause().await;
            assert_eq!(home.asked(), 1);
            MINUTES.store(60, SeqCst);
            home.window.set_open("".into());
            until("asked again", || home.asked() == 2).await;
            let later = "Nina was live in SOFA0000, 3 hours ago";
            until("the time moved on", || home.says(later)).await;
            pause().await;

            home.now(|now| now.earlier_news += 1);
            until("asked after a change", || home.asked() == 3).await;
            pause().await;
            // No answer keeps what's there, and it's asked for again by itself.
            WORKS.store(500, SeqCst);
            home.now(|now| now.earlier_news += 1);
            until("tried twice", || home.asked() >= 5).await;
            assert!(home.says(later));
            // A room that's gone takes what happened in it.
            home.now(|now| {
                now.rooms.remove(0);
            });
            until("only Davi", || home.many() == 1).await;
        });
    }

    /// Run by `made_up`, with the window alive.
    pub fn older_ones_come_when_its_scrolled() {
        let home = Home::new(|what| {
            let page_of = |from: i32, next: &str| {
                let entries: Vec<_> = (from..from + 30)
                    .map(|at| {
                        DAVI.replace("DAVI", &format!("P{at}"))
                            .replace("GAMES000", "SOFA0000")
                    })
                    .collect();
                page(&entries.iter().map(String::as_str).collect::<Vec<_>>(), next)
            };
            match what {
                "GET /api/earlier" => page_of(0, r#""1_a""#),
                "GET /api/earlier?before=1_a" => page_of(30, "null"),
                _ => Answer::no(400),
            }
        });
        alive(async move {
            until("the first page", || home.many() == 30).await;
            pause().await;
            assert_eq!(home.asked(), 1, "nobody has scrolled");
            let position = LogicalPosition::new(1200.0, 400.0);
            home.window
                .window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            home.window.window().dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.0,
                delta_y: -600.0,
            });
            until("the second page", || home.many() == 60).await;
            pause().await;
            assert_eq!(home.asked(), 2);
        });
    }

    /// Run by `made_up`, with the window alive.
    pub fn an_api_without_it_leaves_home_without_it() {
        let home = Home::new(|_| Answer::no(404));
        alive(async move {
            until("it's known", || home.says("Nothing new")).await;
            home.now(|now| now.earlier_news += 1);
            home.window.set_open("SOFA0000".into());
            pause().await;
            home.window.set_open("".into());
            pause().await;
            assert!(!home.says("Earlier") && home.asked() == 1);
            home.now(|now| now.link = Link::Cut);
            pause().await;
            home.now(|now| now.link = Link::Live);
            until("asked again", || home.asked() == 2).await;
        });
    }
}
