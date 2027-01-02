//! Bringing people into the open room: its invites, its link, and who asks to join.
use crate::{
    AppWindow, AskRow, InviteRow, Invites, RoomSettings, Scene, SettingsPage, clock,
    join::words,
    person::{initials, tag},
    pictures::{Pictures, Read},
    rows::{Row, and_who_leaves, arrange, made_here},
};
use slint::{ComponentHandle, Global, ModelRc, Timer, TimerMode, VecModel, Weak};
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
    api::{Api, Problem},
    coming_in::{Asker, Invite, Lasts, State, written},
    live::Core,
    now::{Link, Now},
    room::Code,
    since,
};
use xove_design::ToastLine;

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
const MADE: &str = "Invite created. Its link is in the room's settings.";
const NOT_READ: &str = "Couldn't load the invites.";
const MINUTE: Duration = Duration::from_secs(60);
const LASTS: [Lasts; 3] = [Lasts::Hour, Lasts::Day, Lasts::Week];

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
    asks: ModelRc<AskRow>,
    unused: ModelRc<InviteRow>,
    used: ModelRc<InviteRow>,
    /// As last read, to show them again when a face comes.
    read: RefCell<(Vec<Asker>, Vec<Invite>)>,
    /// Which room that was.
    room: RefCell<Code>,
    faces: RefCell<Pictures>,
    tell: mpsc::UnboundedSender<Read>,
    /// Goes up when someone else is signed in: what the last one asked for isn't theirs.
    whose: Cell<u32>,
    /// Counts what was asked: an answer to an older question is dropped.
    turn: Cell<u32>,
    /// The invite whose link is offered at the top, and whether the list had it already.
    made: RefCell<Option<(String, bool)>>,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine) {
    let (ways, read) = ways(window, work, api, toasts);
    slint::spawn_local(ways.follow(core.now(), read)).expect("the window's thread is this one");
}

fn ways(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    toasts: &ToastLine,
) -> (Ways, mpsc::UnboundedReceiver<Read>) {
    let (tell, read) = mpsc::unbounded_channel();
    let lists = Lists {
        asks: ModelRc::new(VecModel::default()),
        unused: ModelRc::new(VecModel::default()),
        used: ModelRc::new(VecModel::default()),
        read: RefCell::default(),
        room: RefCell::default(),
        faces: RefCell::default(),
        tell,
        whose: Cell::default(),
        turn: Cell::default(),
        made: RefCell::default(),
    };
    let ways = Ways {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        toasts: toasts.clone(),
        lists: Rc::new(lists),
    };
    let screen = Invites::get(window);
    screen.set_asks(ways.lists.asks.clone());
    screen.set_unused(ways.lists.unused.clone());
    screen.set_used(ways.lists.used.clone());
    let here = ways.clone();
    screen.on_begin(move || here.begin());
    let here = ways.clone();
    screen.on_read(move || {
        // Now, and not when the asking starts: a second press comes sooner.
        here.screen(|screen| screen.set_reading(true));
        here.later(Ways::read);
    });
    let here = ways.clone();
    screen.on_make(move |lasts| {
        let lasts = LASTS[usize::try_from(lasts).unwrap_or(1).min(2)];
        // Now, and not when the asking starts: a second press comes sooner.
        here.screen(|screen| screen.set_making(true));
        here.later(move |here| here.make(lasts));
    });
    let here = ways.clone();
    screen.on_revoke(move |id| {
        here.screen(|screen| screen.set_busy_with(id.clone()));
        here.later(move |here| here.revoke(id.into()));
    });
    let here = ways.clone();
    screen.on_answer(move |person, let_in| {
        here.screen(|screen| screen.set_busy_with(person.clone()));
        here.later(move |here| here.answer(person.into(), let_in));
    });
    (ways, read)
}

fn fill<T: Row + PartialEq>(list: &ModelRc<T>, rows: Vec<T>, still: bool) {
    let rows = and_who_leaves(list, rows, still);
    arrange(made_here(list), rows, T::key);
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What was written, with its lines, and never more than one empty line between two.
fn whole(text: &str) -> String {
    let mut lines: Vec<&str> = text.trim().lines().map(str::trim_end).collect();
    lines.dedup_by(|line, before| line.is_empty() && before.is_empty());
    lines.join("\n")
}

impl Ways {
    fn screen(&self, change: impl FnOnce(&Invites)) {
        if let Some(window) = self.window.upgrade() {
            change(&Invites::get(&window));
        }
    }

    fn later<F: Future<Output = ()> + 'static>(&self, what: impl FnOnce(Self) -> F) {
        slint::spawn_local(what(self.clone())).expect("the window's thread is this one");
    }

    async fn ask<T, F>(&self, what: impl FnOnce(Api) -> F) -> Result<T, Problem>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, Problem>> + Send + 'static,
    {
        let asking = self.work.spawn(what(self.api.clone()));
        asking.await.unwrap_or(Err(Problem::NotReached))
    }

    fn room(&self) -> Code {
        let window = self.window.upgrade();
        window.map(|window| window.get_open().into()).unwrap_or_default()
    }

    fn on_its_page(&self) -> bool {
        let window = self.window.upgrade();
        window.is_some_and(|window| RoomSettings::get(&window).get_page() == SettingsPage::Invites)
    }

    /// The one just made isn't offered any more.
    fn lets_go(&self) {
        self.lists.made.replace(None);
        self.screen(|screen| {
            screen.set_link("".into());
            screen.set_code("".into());
        });
    }

    /// Someone still looks where it's made: in the panel, or on the page.
    fn is_seen(&self) -> bool {
        let window = self.window.upgrade();
        window.is_some_and(|window| Invites::get(&window).get_panel_open()) || self.on_its_page()
    }

    /// Someone else is signed in, or nobody: the codes were for whoever made them.
    fn forget(&self) {
        self.lists.whose.set(self.lists.whose.get() + 1);
        self.lists.turn.set(self.lists.turn.get() + 1);
        self.lists.room.replace(Code::default());
        self.starts_empty();
        self.lets_go();
        self.screen(|screen| {
            screen.set_known(false);
            screen.set_reading(false);
        });
    }

    /// For the open room, with nothing left from another or from before.
    fn begin(&self) {
        let room = self.room();
        let link = self.api.link(true, &room);
        self.lets_go();
        self.screen(|screen| {
            screen.set_room_link(link.into());
            screen.set_making(false);
            screen.set_failed("".into());
            screen.set_not_read("".into());
            screen.set_busy_with("".into());
        });
        if *self.lists.room.borrow() != room {
            self.lists.room.replace(room);
            self.screen(|screen| screen.set_known(false));
            self.starts_empty();
        }
    }

    async fn make(self, lasts: Lasts) {
        let room = self.room();
        let asked = room.clone();
        self.screen(|screen| screen.set_failed("".into()));
        let turned = self.lists.whose.get();
        let answer = self.ask(async move |api| api.invite(&asked, lasts).await).await;
        if self.lists.whose.get() != turned {
            return;
        }
        if self.room() != room || !self.is_seen() {
            // Whoever asked for it went on to something else, and may think that it's copied.
            match answer {
                Ok(_) => self.toasts.note(MADE),
                Err(problem) => self.toasts.bad(words(problem, NOT_DONE)),
            }
            if self.room() == room {
                self.screen(|screen| screen.set_making(false));
            }
            return;
        }
        self.screen(|screen| {
            screen.set_making(false);
            match answer {
                Ok(invite) => {
                    self.lists.made.replace(Some((invite.id, false)));
                    let code = invite.code.unwrap_or_default();
                    screen.set_code(written(&code).into());
                    screen.set_lasts(since::left_from_now(invite.ends_at).into());
                    screen.set_link(self.api.link(false, &code).into());
                }
                Err(problem) => screen.set_failed(words(problem, NOT_DONE).into()),
            }
        });
        if self.on_its_page() {
            self.read().await;
        }
    }

    async fn revoke(self, id: String) {
        let room = self.room();
        let asked = room.clone();
        let which = id.clone();
        let answer = self.ask(async move |api| api.revoke(&asked, &which).await).await;
        if self.room() != room {
            return;
        }
        if answer.is_ok()
            && self
                .lists
                .made
                .borrow()
                .as_ref()
                .is_some_and(|(made, _)| *made == id)
        {
            self.lets_go();
        }
        self.screen(|screen| screen.set_busy_with("".into()));
        if let Err(problem) = answer {
            self.toasts.bad(words(problem, NOT_DONE));
        }
        self.read().await;
    }

    async fn answer(self, person: Code, let_in: bool) {
        let room = self.room();
        let answer = self
            .ask(async move |api| api.answer(&room, &person, let_in).await)
            .await;
        self.screen(|screen| screen.set_busy_with("".into()));
        if let Err(problem) = answer {
            self.toasts.bad(words(problem, NOT_DONE));
        }
        self.read().await;
    }

    async fn read(self) {
        let turn = self.lists.turn.get() + 1;
        self.lists.turn.set(turn);
        self.screen(|screen| screen.set_reading(true));
        let room = self.room();
        let asked = room.clone();
        let answer = self
            .ask(async move |api| tokio::try_join!(api.askers(&asked), api.invites(&asked)))
            .await;
        if turn != self.lists.turn.get() {
            return;
        }
        self.screen(|screen| screen.set_reading(false));
        if self.room() != room || !self.on_its_page() {
            return;
        }
        match answer {
            Ok((asks, invites)) => {
                self.screen(|screen| {
                    screen.set_not_read("".into());
                    screen.set_known(true);
                });
                let made = self.lists.made.borrow().clone();
                if let Some((made, was_there)) = made {
                    let is_there = invites
                        .iter()
                        .any(|one| one.id == made && matches!(one.state, State::Open | State::Waiting));
                    if is_there {
                        self.lists.made.replace(Some((made, true)));
                    } else if was_there {
                        // Someone used it, or took it back.
                        self.lets_go();
                    }
                }
                self.has(asks, invites);
            }
            // Those that were read before stay.
            Err(_) => self.screen(|screen| screen.set_not_read(NOT_READ.into())),
        }
    }

    /// Nothing of the last room, or of the last person, is left. It isn't seen leaving either.
    fn starts_empty(&self) {
        self.lists.read.take();
        made_here(&self.lists.asks).clear();
        made_here(&self.lists.unused).clear();
        made_here(&self.lists.used).clear();
    }

    fn has(&self, asks: Vec<Asker>, invites: Vec<Invite>) {
        self.lists.read.replace((asks, invites));
        self.show();
    }

    fn show(&self) {
        let read = self.lists.read.borrow();
        let (asks, invites) = &*read;
        let mut faces = self.lists.faces.borrow_mut();
        let named = invites
            .iter()
            .flat_map(|one| [one.by.as_ref(), one.used_by.as_ref()])
            .flatten()
            .filter_map(|who| who.picture.as_ref());
        let shown = asks.iter().filter_map(|one| one.picture.as_ref()).chain(named);
        faces.read(shown, &self.work, &self.api, &self.lists.tell, |one| one);
        let ahead = clock::ahead();
        let ask = |one: &Asker| AskRow {
            code: one.code.as_str().into(),
            name: one.name.as_str().into(),
            tag: tag(&one.code).into(),
            initials: initials(&one.name).into(),
            picture: faces.get(one.picture.as_ref()),
            // On the one line it has here, and whole for when that's cut.
            message: one_line(one.message.as_deref().unwrap_or_default()).into(),
            whole: whole(one.message.as_deref().unwrap_or_default()).into(),
            since: since::until_now(one.at, ahead).into(),
            leaves: false,
        };
        let window = self.window.upgrade();
        let still = window.is_none_or(|window| Scene::get(&window).get_still());
        fill(&self.lists.asks, asks.iter().map(ask).collect(), still);
        let row = |one: &Invite| {
            let name = |who: &Option<_>| -> String {
                let who: &Option<xove_core::coming_in::Named> = who;
                who.as_ref()
                    .map_or("Someone no longer on Xovê".into(), |who| who.name.clone())
            };
            let face = |who: &Option<xove_core::coming_in::Named>| {
                faces.get(who.as_ref().and_then(|who| who.picture.as_ref()))
            };
            let (by, used_by) = (name(&one.by), name(&one.used_by));
            InviteRow {
                id: one.id.as_str().into(),
                code: one.code.as_deref().map(written).unwrap_or_default().into(),
                link: one
                    .code
                    .as_deref()
                    .map(|code| self.api.link(false, code))
                    .unwrap_or_default()
                    .into(),
                by_initials: initials(&by).into(),
                by_picture: face(&one.by),
                by: by.into(),
                says: match (one.state, one.used_at) {
                    (State::Used, Some(at)) => since::until_now(at, ahead),
                    (State::Waiting, _) => "Waiting for an admin".into(),
                    _ => format!("Expires in {}", since::left_from_now(one.ends_at)),
                }
                .into(),
                used_initials: initials(&used_by).into(),
                used_picture: face(&one.used_by),
                used_by: used_by.into(),
                leaves: false,
            }
        };
        let some = |states: &[State]| -> Vec<InviteRow> {
            let these = invites.iter().filter(|one| states.contains(&one.state));
            these.map(row).collect()
        };
        fill(&self.lists.unused, some(&[State::Open, State::Waiting]), still);
        fill(&self.lists.used, some(&[State::Used]), still);
    }

    async fn follow(self, mut news: watch::Receiver<Now>, mut read: mpsc::UnboundedReceiver<Read>) {
        let (mut link, mut seen, mut who) = (Link::Connecting, (0, 0), None);
        // "5 minutes ago" is another number by then.
        let (minutes, here) = (Timer::default(), self.clone());
        minutes.start(TimerMode::Repeated, MINUTE, move || {
            if here.on_its_page() {
                here.show();
            }
        });
        loop {
            let now = news.borrow_and_update().clone();
            let me = now.me.as_ref().map(|me| me.code.clone());
            if who.is_some() && me != who {
                self.forget();
            }
            who = me;
            if now.link == Link::Live && link != Link::Live {
                self.lists.faces.borrow_mut().try_again();
            }
            link = now.link;
            let room = self.room();
            let asks = now
                .rooms
                .iter()
                .find(|one| one.code == room)
                .map_or(0, |one| one.asks);
            if seen != (now.members_news, asks) && self.on_its_page() {
                self.later(Self::read);
            }
            seen = (now.members_news, asks);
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

#[cfg(test)]
pub mod tests {
    use super::*;
    use slint::Model;

    /// As `connect`, with made-up news.
    pub fn listen(
        window: &AppWindow,
        work: &Handle,
        api: &Api,
        news: watch::Receiver<Now>,
        toasts: &ToastLine,
    ) {
        let (ways, read) = ways(window, work, api, toasts);
        slint::spawn_local(ways.follow(news, read)).unwrap();
    }

    #[test]
    fn a_message_keeps_its_lines_and_loses_the_empty_ones_past_the_first() {
        for (written, shown) in [
            ("  Hi!  \r\n\r\n\n \nIt's Caio.\n", "Hi!\n\nIt's Caio."),
            ("One line", "One line"),
            ("\n \n", ""),
        ] {
            assert_eq!(whole(written), shown);
        }
    }

    #[test]
    fn whoever_is_answered_and_an_invite_thats_revoked_leave_little_by_little() {
        let window = crate::rooms::tests::window();
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, _) = crate::made_up::api(|_| crate::made_up::Answer::no(404));
        let (ways, _read) = ways(&window, work.handle(), &api, &crate::signing::toasts(&window));
        crate::Scene::get(&window).set_still(false);
        let asks: Vec<Asker> = serde_json::from_str(
            r#"[{"code":"LEO","name":"Leo","picture":null,"message":null,"at":"2026-12-28T10:00:00Z"}]"#,
        )
        .unwrap();
        let open: Vec<Invite> = serde_json::from_str(
            r#"[{"id":"1","code":"K7Q2PX9M","state":"OPEN","by":null,"madeAt":"2026-12-28T10:00:00Z",
                "endsAt":"2099-01-01T00:00:00Z","usedBy":null,"usedAt":null}]"#,
        )
        .unwrap();
        let screen = Invites::get(&window);
        let counts = || (screen.get_asks().row_count(), screen.get_unused().row_count());
        ways.has(asks.clone(), open.clone());
        ways.has(Vec::new(), Vec::new());
        assert_eq!(counts(), (1, 1));
        assert!(screen.get_asks().row_data(0).unwrap().leaves);
        assert!(screen.get_unused().row_data(0).unwrap().leaves);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
        assert_eq!(counts(), (0, 0));
        // Those of another room, or of whoever signed out, are never seen leaving this one.
        ways.has(asks, open);
        ways.forget();
        assert_eq!(counts(), (0, 0));
    }

    /// For the pictures of the page: with a new invite just made, or without.
    pub fn sample(window: &AppWindow, made: bool, long: Option<&str>) {
        let screen = Invites::get(window);
        let link = "https://xove.app/i/K7Q2-PX9M";
        screen.set_link(if made { link.into() } else { "".into() });
        screen.set_code("K7Q2-PX9M".into());
        screen.set_lasts("1 day".into());
        screen.set_room_link("https://xove.app/r/SOFA-0000".into());
        let ask = |name: &str, letters: &str, message: &str, since: &str| AskRow {
            code: name.into(),
            name: name.into(),
            tag: "9XWT-H3NB".into(),
            initials: letters.into(),
            message: one_line(message).into(),
            whole: message.into(),
            since: since.into(),
            ..Default::default()
        };
        screen.set_known(true);
        screen.set_asks(ModelRc::new(VecModel::from(vec![
            ask(
                "Caio",
                "C",
                long.unwrap_or("Rafa's friend, from the Friday group"),
                "5 minutes ago",
            ),
            ask("Lia Moura", "LM", "", "Yesterday"),
        ])));
        let row = |by: &str, code: &str, says: &str, used_by: &str, letters: &str| InviteRow {
            id: says.into(),
            code: code.into(),
            link: if code.is_empty() { "".into() } else { link.into() },
            by: by.into(),
            by_initials: initials(by).into(),
            says: says.into(),
            used_by: used_by.into(),
            used_initials: letters.into(),
            ..Default::default()
        };
        screen.set_unused(ModelRc::new(VecModel::from(vec![
            row("Hugo Barros", "K7Q2-PX9M", "Expires in 23 hours", "", ""),
            row("Rafa", "", "Expires in 6 days", "", ""),
        ])));
        let used = row("Hugo Barros", "", "3 weeks ago", "Júlia Prado", "JP");
        screen.set_used(ModelRc::new(VecModel::from(vec![used])));
    }
}
