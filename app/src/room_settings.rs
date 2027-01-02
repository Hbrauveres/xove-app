//! Making a room, and what's changed in it: its name, picture and description, who can ask to join, and its people.
//! Its Moderators change all but its name, its people's roles and its end.
use crate::{
    AppWindow, Member as Row, NewRoom, RoomPicture, RoomSettings, Scene, SettingsPage, clock,
    join::{said, words},
    person::{initials, tag},
    pictures::{Pictures, Read},
    room_picture::{self, PictureFrame, ToSend},
    rooms,
    rows::{and_who_leaves, arrange, made_here},
};
use slint::{ComponentHandle, Global, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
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
    live::Core,
    now::{Link, Now},
    room::Code,
    rooms::{Change, Member, MyRoom, Role, letters},
    rules, since,
    voice::Voices,
};
use xove_design::ToastLine;

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
const MINUTE: Duration = Duration::from_secs(60);
const NO_MEMBERS: &str = "Couldn't load the members.";

/// Everything here is on the window's thread. The API is asked on `work`.
#[derive(Clone)]
struct Settings {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    news: watch::Receiver<Now>,
    toasts: ToastLine,
    frame: PictureFrame,
    people: Rc<People>,
    /// Counts the times they were opened: an answer from an earlier one changes nothing that's written now.
    openings: Rc<Cell<u32>>,
}

/// The room's members, as last read.
struct People {
    rows: ModelRc<Row>,
    all: RefCell<Vec<Member>>,
    faces: RefCell<Pictures>,
    tell: mpsc::UnboundedSender<Read>,
    /// Counts what was asked about them: an answer to an older question is dropped.
    turn: Cell<u32>,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine) {
    let (settings, read) = settings(window, work, api, core.now(), toasts);
    slint::spawn_local(settings.follow(read)).expect("the window's thread is this one");
}

fn settings(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    news: watch::Receiver<Now>,
    toasts: &ToastLine,
) -> (Settings, mpsc::UnboundedReceiver<Read>) {
    let (tell, read) = mpsc::unbounded_channel();
    let settings = Settings {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        news,
        toasts: toasts.clone(),
        frame: room_picture::connect(window, work),
        people: Rc::new(People {
            rows: ModelRc::new(VecModel::default()),
            all: RefCell::default(),
            faces: RefCell::default(),
            tell,
            turn: Cell::default(),
        }),
        openings: Rc::default(),
    };
    let screen = RoomSettings::get(window);
    screen.set_members(settings.people.rows.clone());
    screen.on_name_wrong(|name| said(rules::name(&name)));
    screen.on_description_wrong(|description| said(rules::description(&description)));
    NewRoom::get(window).on_letters(|name| letters(&name).into());
    let here = settings.clone();
    NewRoom::get(window).on_create(move || {
        // Now, and not when the asking starts: a second press comes sooner.
        here.screen(|window, _| NewRoom::get(window).set_busy(true));
        here.later(Settings::create);
    });
    let here = settings.clone();
    window.on_open_settings(move || here.open());
    let here = settings.clone();
    screen.on_save(move || {
        here.screen(|_, screen| screen.set_saving(true));
        here.later(Settings::save);
    });
    let here = settings.clone();
    screen.on_read_members(move || {
        // Now, as above.
        here.screen(|_, screen| screen.set_reading(true));
        here.later(Settings::read_members);
    });
    let known = settings.news.clone();
    let here = settings.clone();
    screen.on_is_here(move |code| {
        let now = known.borrow();
        let inside = now.room.as_ref().filter(|_| now.mine() == Some(&here.room()));
        inside.is_some_and(|room| room.name_of(&code).is_some())
    });
    let here = settings.clone();
    screen.on_give(move |who, moderator| {
        let role = if moderator { Role::Moderator } else { Role::Member };
        here.about_one(who, async move |api, room, who| {
            api.give_role(&room, &who, role).await.map(Some)
        });
    });
    let here = settings.clone();
    screen.on_remove(move |who| {
        here.about_one(who, async |api, room, who| {
            api.remove_member(&room, &who).await.map(Some)
        });
    });
    let here = settings.clone();
    screen.on_hand_over(move |who| {
        here.screen(|_, screen| screen.set_handed_over(here.room().as_str().into()));
        here.about_one(who, async |api, room, who| {
            api.hand_over(&room, &who).await.map(|()| None)
        });
    });
    // What's left of these comes with the news: the room goes, or its star.
    let here = settings.clone();
    window.on_mark_favorite(move |on| here.just(async move |api, room| api.favorite(&room, on).await));
    let here = settings.clone();
    window.on_leave_room(move || here.goes(async |api, room| api.leave_room(&room).await));
    let here = settings.clone();
    window.on_delete_room(move || here.goes(async |api, room| api.delete_room(&room).await));
    let here = settings.clone();
    window.on_save_room_picture(move || {
        let Some(picture) = here.frame.taken() else {
            return;
        };
        here.picture(async move |api, room| send(&api, &room, picture).await);
    });
    let here = settings.clone();
    window.on_remove_room_picture(move || here.picture(async |api, room| api.no_room_picture(&room).await));
    (settings, read)
}

/// The three choices, in the page's order.
const VOICES: [Voices; 3] = [Voices::Everyone, Voices::Streams, Voices::Nobody];

fn place_of(voices: Voices) -> i32 {
    let at = VOICES.iter().position(|one| *one == voices);
    at.unwrap_or_default() as i32
}

fn voices_at(place: i32) -> Voices {
    let at = usize::try_from(place).ok();
    at.and_then(|at| VOICES.get(at)).copied().unwrap_or_default()
}

/// What its owner says it's for, or nothing.
fn described(room: &MyRoom) -> SharedString {
    room.description.as_deref().unwrap_or_default().into()
}

async fn send(api: &Api, room: &str, picture: ToSend) -> Result<(), Problem> {
    api.room_picture(room, picture.bytes.into(), picture.kind, picture.crop)
        .await
}

impl Settings {
    fn later<F: Future<Output = ()> + 'static>(&self, what: impl FnOnce(Self) -> F) {
        slint::spawn_local(what(self.clone())).expect("the window's thread is this one");
    }

    fn screen(&self, change: impl FnOnce(&AppWindow, &RoomSettings)) {
        if let Some(window) = self.window.upgrade() {
            change(&window, &RoomSettings::get(&window));
        }
    }

    /// Asks the API away from the window.
    async fn ask<T: Send + 'static, F>(&self, what: impl FnOnce(Api) -> F) -> Result<T, Problem>
    where
        F: Future<Output = Result<T, Problem>> + Send + 'static,
    {
        let asking = self.work.spawn(what(self.api.clone()));
        asking.await.unwrap_or(Err(Problem::NotReached))
    }

    fn room(&self) -> Code {
        let window = self.window.upgrade();
        window.map(|window| window.get_open().into()).unwrap_or_default()
    }

    /// The open room, while its settings are open too.
    fn open_room(&self) -> Option<MyRoom> {
        let window = self.window.upgrade()?;
        if RoomSettings::get(&window).get_page() == SettingsPage::None {
            return None;
        }
        self.known(&window.get_open())
    }

    fn known(&self, room: &str) -> Option<MyRoom> {
        let now = self.news.borrow();
        now.rooms.iter().find(|mine| mine.code == room).cloned()
    }

    /// One thing about the open room. When it can't be done, a toast says why.
    fn just<F>(&self, what: impl FnOnce(Api, Code) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + Send + 'static,
    {
        let room = self.room();
        self.later(|here| async move {
            if let Err(problem) = here.ask(|api| what(api, room)).await {
                here.toasts.bad(words(problem, NOT_DONE));
            }
        });
    }

    /// The room goes by my own hand, so nothing has to say that it's gone.
    fn goes<F>(&self, what: impl FnOnce(Api, Code) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + Send + 'static,
    {
        let room = self.room();
        self.screen(|_, screen| screen.set_leaving(room.as_str().into()));
        self.later(|here| async move {
            if let Err(problem) = here.ask(|api| what(api, room)).await {
                here.screen(|_, screen| screen.set_leaving("".into()));
                here.toasts.bad(words(problem, NOT_DONE));
            }
        });
    }

    // A new room.

    async fn create(self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let screen = NewRoom::get(&window);
        let (name, asking) = (rules::tidy_line(&screen.get_name()), screen.get_asking());
        let picture = self.frame.taken();
        screen.set_failed("".into());
        let answer = self.ask(async move |api| {
            let room = api.create_room(&name, asking).await?;
            let pictured = match picture {
                Some(picture) => send(&api, &room.code, picture).await,
                None => Ok(()),
            };
            Ok((room.code, pictured))
        });
        let answer = answer.await;
        self.created(answer);
    }

    fn created(&self, answer: Result<(Code, Result<(), Problem>), Problem>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let screen = NewRoom::get(&window);
        screen.set_busy(false);
        match answer {
            Ok((room, pictured)) => {
                window.invoke_close_create();
                if pictured.is_err() {
                    self.toasts
                        .warning("The room was created without its picture. Add it in Room settings.");
                }
                rooms::open_once_listed(&window, &room);
            }
            Err(problem) => screen.set_failed(words(problem, NOT_DONE).into()),
        }
    }

    // General.

    /// From one settings page to the other nothing is read again.
    fn open(&self) {
        let known = self.known(&self.room());
        self.screen(|_, screen| {
            if let Some(room) = known.filter(|_| screen.get_page() == SettingsPage::None) {
                screen.set_saved_name(room.name.as_str().into());
                screen.set_saved_description(described(&room));
                screen.set_saved_asking(room.asking);
                screen.set_saved_voice(place_of(room.voice));
                screen.set_saving(false);
                screen.set_busy_with("".into());
                self.openings.set(self.openings.get() + 1);
                self.starts_empty();
                self.later(Self::read_members);
            }
            screen.set_name(screen.get_saved_name());
            screen.set_description(screen.get_saved_description());
            screen.set_asking(screen.get_saved_asking());
            screen.set_voice(screen.get_saved_voice());
            screen.set_failed("".into());
        });
    }

    /// What someone else changed shows, except over what's being changed here.
    fn follow_room(&self, room: &MyRoom) {
        // An answer doesn't say my role: the news do.
        let owns = self
            .known(&room.code)
            .is_some_and(|known| known.role == Role::Owner);
        self.screen(|_, screen| {
            // A name that was being written is for nothing once it's someone else's to change.
            if screen.get_name() == screen.get_saved_name() || !owns {
                screen.set_name(room.name.as_str().into());
            }
            if screen.get_description() == screen.get_saved_description() {
                screen.set_description(described(room));
            }
            if screen.get_asking() == screen.get_saved_asking() {
                screen.set_asking(room.asking);
            }
            if screen.get_voice() == screen.get_saved_voice() {
                screen.set_voice(place_of(room.voice));
            }
            screen.set_saved_name(room.name.as_str().into());
            screen.set_saved_description(described(room));
            screen.set_saved_asking(room.asking);
            screen.set_saved_voice(place_of(room.voice));
        });
    }

    async fn save(self) {
        let Some(change) = self.change() else { return };
        let (room, opening) = (self.room(), self.openings.get());
        self.screen(|_, screen| {
            screen.set_failed("".into());
        });
        let asked = room.clone();
        let answer = self.ask(async move |api| api.change_room(&asked, &change).await);
        let answer = answer.await;
        let same = self.openings.get() == opening;
        let general = same
            && self.window.upgrade().is_some_and(|window| {
                RoomSettings::get(&window).get_page() == SettingsPage::General && window.get_open() == room
            });
        if let Err(problem) = &answer
            && !general
        {
            // The page that would say it isn't there any more.
            self.toasts.bad(words(problem.clone(), NOT_DONE));
        }
        if self.open_room().is_some_and(|open| open.code == room) {
            match answer {
                answer if same => self.saved(answer),
                // They were closed and opened again: what's written there now is about something else.
                Ok(room) => self.follow_room(&room),
                Err(_) => {}
            }
        }
    }

    /// Only what's different, so what someone else changed stays.
    fn change(&self) -> Option<Change> {
        let window = self.window.upgrade()?;
        let screen = RoomSettings::get(&window);
        let name = rules::tidy_line(&screen.get_name());
        let owns = self.open_room().is_some_and(|room| room.role == Role::Owner);
        let description = rules::tidy_line(&screen.get_description());
        Some(Change {
            // Only the owner's. Anyone else would be told no, and nothing of it saved.
            name: (owns && screen.get_saved_name() != name).then_some(name),
            description: (screen.get_saved_description() != description).then_some(description),
            asking: (screen.get_asking() != screen.get_saved_asking()).then(|| screen.get_asking()),
            voice: (screen.get_voice() != screen.get_saved_voice()).then(|| voices_at(screen.get_voice())),
        })
    }

    fn saved(&self, answer: Result<MyRoom, Problem>) {
        self.screen(|_, screen| {
            screen.set_saving(false);
            match answer {
                Ok(room) => {
                    for set in [RoomSettings::set_name, RoomSettings::set_saved_name] {
                        set(screen, room.name.as_str().into());
                    }
                    for set in [RoomSettings::set_description, RoomSettings::set_saved_description] {
                        set(screen, described(&room));
                    }
                    for set in [RoomSettings::set_asking, RoomSettings::set_saved_asking] {
                        set(screen, room.asking);
                    }
                    for set in [RoomSettings::set_voice, RoomSettings::set_saved_voice] {
                        set(screen, place_of(room.voice));
                    }
                }
                Err(problem) => screen.set_failed(words(problem, NOT_DONE).into()),
            }
        });
    }

    fn picture<F>(&self, what: impl FnOnce(Api, Code) -> F + 'static)
    where
        F: Future<Output = Result<(), Problem>> + Send + 'static,
    {
        let (room, turn) = (self.room(), self.frame.turn());
        self.screen(|window, _| {
            RoomPicture::get(window).set_busy(true);
            RoomPicture::get(window).set_saving(true);
            RoomPicture::get(window).set_failed("".into());
        });
        self.later(|here| async move {
            let answer = here.ask(|api| what(api, room)).await;
            let window = here.window.upgrade();
            let open = window.is_some_and(|window| window.get_room_picture_open());
            if here.frame.turn() != turn || !open {
                // Another dialog is open by now, or something closed this one.
                if let Err(problem) = answer {
                    here.toasts.bad(words(problem, NOT_DONE));
                }
                return;
            }
            here.screen(|window, _| {
                RoomPicture::get(window).set_busy(false);
                RoomPicture::get(window).set_saving(false);
                match answer {
                    Ok(()) => window.invoke_close_room_picture(),
                    Err(problem) => {
                        RoomPicture::get(window).set_failed(words(problem, NOT_DONE).into());
                    }
                }
            });
        });
    }

    // Members.

    fn next_turn(&self) -> u32 {
        self.people.turn.set(self.people.turn.get() + 1);
        self.people.turn.get()
    }

    async fn read_members(self) {
        let (turn, room) = (self.next_turn(), self.room());
        self.screen(|_, screen| screen.set_reading(true));
        let answer = self.ask(async move |api| api.members(&room).await).await;
        self.read(turn, answer);
    }

    fn read(&self, turn: u32, answer: Result<Vec<Member>, Problem>) {
        if turn != self.people.turn.get() {
            return;
        }
        self.screen(|_, screen| screen.set_reading(false));
        match answer {
            Ok(all) => self.has_all(all),
            // Those that were read before stay.
            Err(_) => self.screen(|_, screen| screen.set_members_failed(NO_MEMBERS.into())),
        }
    }

    /// Something about one of them, whose answer is everyone, or nothing when the news say it all.
    fn about_one<F>(&self, who: SharedString, what: impl FnOnce(Api, Code, Code) -> F + 'static)
    where
        F: Future<Output = Result<Option<Vec<Member>>, Problem>> + Send + 'static,
    {
        let (turn, room, opening) = (self.next_turn(), self.room(), self.openings.get());
        self.screen(|_, screen| {
            // An answer to whoever was reading them is dropped.
            screen.set_reading(false);
            screen.set_busy_with(who.clone());
        });
        self.later(|here| async move {
            let asked = room.clone();
            let answer = here.ask(|api| what(api, asked, who.into())).await;
            if let Err(problem) = &answer {
                // Said even when I went somewhere else: I'd think it was done.
                here.toasts.bad(words(problem.clone(), NOT_DONE));
                here.screen(|_, screen| screen.set_handed_over("".into()));
            }
            if here.open_room().is_none_or(|open| open.code != room) {
                return;
            }
            if here.openings.get() == opening {
                here.screen(|_, screen| screen.set_busy_with("".into()));
            }
            match answer {
                Ok(Some(all)) => here.read(turn, Ok(all)),
                Ok(None) => {}
                Err(_) => {
                    // This one took the turn of whoever was reading them.
                    here.later(Self::read_members);
                }
            }
        });
    }

    fn has_all(&self, all: Vec<Member>) {
        *self.people.all.borrow_mut() = all;
        self.screen(|_, screen| screen.set_members_failed("".into()));
        self.show_all();
    }

    /// Nobody of the last room is left in this one.
    fn starts_empty(&self) {
        made_here(&self.people.rows).clear();
        self.has_all(Vec::new());
    }

    fn show_all(&self) {
        let all = self.people.all.borrow();
        let mut faces = self.people.faces.borrow_mut();
        let shown = all.iter().filter_map(|one| one.picture.as_ref());
        faces.read(shown, &self.work, &self.api, &self.people.tell, |one| one);
        let ahead = clock::ahead();
        let me = self.news.borrow().me.as_ref().map(|me| me.code.clone());
        let row = |one: &Member| Row {
            me: Some(&one.code) == me.as_ref(),
            code: one.code.as_str().into(),
            name: one.name.as_str().into(),
            tag: tag(&one.code).into(),
            initials: initials(&one.name).into(),
            picture: faces.get(one.picture.as_ref()),
            owner: one.role == Role::Owner,
            moderator: one.role == Role::Moderator,
            joined: since::until_now(one.since, ahead).into(),
            leaves: false,
        };
        let window = self.window.upgrade();
        let still = window.is_none_or(|window| Scene::get(&window).get_still());
        let rows = and_who_leaves(&self.people.rows, all.iter().map(row).collect(), still);
        arrange(made_here(&self.people.rows), rows, |row| &row.code);
    }

    async fn follow(self, mut read: mpsc::UnboundedReceiver<Read>) {
        let mut news = self.news.clone();
        let (mut link, mut members_news) = (Link::Connecting, 0);
        // "5 minutes ago" is another number by then.
        let (minutes, here) = (Timer::default(), self.clone());
        minutes.start(TimerMode::Repeated, MINUTE, move || {
            if here.open_room().is_some() {
                here.show_all();
            }
        });
        loop {
            let now = news.borrow_and_update().clone();
            if now.link == Link::Live && link != Link::Live {
                self.people.faces.borrow_mut().try_again();
            }
            link = now.link;
            if let Some(room) = self.open_room() {
                self.follow_room(&room);
                if now.members_news != members_news {
                    self.later(Self::read_members);
                }
            }
            members_news = now.members_news;
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Some(one) = read.recv() => {
                    self.people.faces.borrow_mut().came(one);
                    self.show_all();
                }
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        made_up::{self, Answer, until},
        room_picture::tests::file,
        rooms::tests::room,
        signing,
    };
    use i_slint_backend_testing::ElementHandle;
    use slint::Model;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    const PEOPLE: &str = r#"[
        {"code":"CZ7ZYB3S","name":"Hugo Barros","picture":null,"role":"OWNER","since":"2026-01-02T10:00:00Z"},
        {"code":"RAFA0001","name":"Rafa","picture":null,"role":"MEMBER","since":"2026-12-01T10:00:00Z"}]"#;

    fn mine(code: &str, role: Role) -> MyRoom {
        MyRoom { role, ..room(code) }
    }

    pub fn there(window: &AppWindow, name: &str) -> bool {
        ElementHandle::find_by_accessible_label(window, name)
            .next()
            .is_some()
    }

    /// Making a room, changing it, its people, and losing it. Run by `made_up`, with the window alive.
    pub fn a_room_is_made_changed_and_handed_over() {
        let work = tokio::runtime::Runtime::new().unwrap();
        static REFUSES: AtomicBool = AtomicBool::new(true);
        let (api, changes) = made_up::api(|what| match what {
            "GET /api/rooms/NEW/members" => Answer::ok(PEOPLE),
            "PUT /api/rooms/NEW/members/RAFA0001" if !REFUSES.load(SeqCst) => {
                Answer::ok(PEOPLE.replace("MEMBER", "MODERATOR"))
            }
            _ if REFUSES.load(SeqCst) => Answer {
                status: 409,
                body: r#"{"detail":"You own 10 rooms already."}"#.into(),
            },
            "POST /api/rooms" => {
                Answer::ok(r#"{"code":"NEW","name":"Movies","picture":null,"asking":false}"#)
            }
            "PUT /api/rooms/NEW" => Answer::ok(
                r#"{"code":"NEW","name":"Films","picture":null,"description":"A film a week","asking":false,"voice":"nobody"}"#,
            ),
            "PUT /api/rooms/NEW/picture" => Answer::no(503),
            _ => Answer::ok(""),
        });
        let window = AppWindow::new().unwrap();
        window.set_showing(crate::Showing::App);
        window.show().unwrap();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let toasts = signing::toasts(&window);
        let (tell, news) = watch::channel(Now {
            link: Link::Live,
            ..Now::default()
        });
        let entered = Rc::new(RefCell::new(Vec::new()));
        let (into, opens, known) = (entered.clone(), window.as_weak(), news.clone());
        window.on_choose_room(move |code| {
            rooms::open(&opens.unwrap(), &code, &known.borrow().clone());
            into.borrow_mut().push(code.to_string());
        });
        let (settings, read) = settings(&window, work.handle(), &api, news, &toasts);
        let shown = window.as_weak();
        let test = async move {
            slint::spawn_local(settings.clone().follow(read)).unwrap();
            let window = shown.unwrap();
            let (new, screen) = (NewRoom::get(&window), RoomSettings::get(&window));
            let toast = || crate::Toasts::get(&window).get_text().to_string();
            let now = |change: &dyn Fn(&mut Now)| {
                tell.send_modify(|now| change(now));
                rooms::tests::show(&window, &model, &tell.borrow().clone(), &Pictures::default());
            };
            let sent = || -> Vec<(String, String)> {
                let mut changes = changes.lock().unwrap();
                changes.drain(..).map(|one| (one.what, one.body)).collect()
            };

            // A no stays in the dialog, with what was written.
            window.invoke_ask_for_room();
            until("the dialog", || {
                there(
                    &window,
                    "You are its owner. Only the people you invite can enter.",
                )
            })
            .await;
            new.set_name("  Movies ".into());
            new.set_asking(false);
            settings.frame.holds(file());
            new.invoke_create();
            assert!(new.get_busy());
            until("the no", || !new.get_busy()).await;
            assert_eq!(new.get_failed(), "You own 10 rooms already.");
            assert_eq!(new.get_name(), "  Movies ");
            sent();

            // Made. Its picture failed, which only a toast says, and it opens when the news bring it.
            REFUSES.store(false, SeqCst);
            new.invoke_create();
            until("it's made", || !new.get_busy()).await;
            let asked = sent();
            assert_eq!(asked[0].0, "POST /api/rooms");
            assert!(asked[0].1.contains(r#""name":"Movies""#) && asked[0].1.contains(r#""asking":false"#));
            assert_eq!(asked[1].0, "PUT /api/rooms/NEW/picture");
            assert!(toast().contains("without its picture"));
            crate::Toasts::get(&window).invoke_dismiss();
            assert!(entered.borrow().is_empty());
            now(&|now| now.rooms = vec![mine("NEW", Role::Owner), mine("OTHER", Role::Member)]);
            assert_eq!(*entered.borrow(), ["NEW"]);
            assert_eq!(window.get_open(), "NEW");
            assert!(window.get_may_settings() && !window.get_may_leave());

            // General: only what's different is sent, and what someone else changes shows around it.
            window.invoke_go("NEW".into(), SettingsPage::General);
            assert_eq!(screen.get_name(), "NEW");
            until("the members", || screen.get_members().row_count() == 2).await;
            screen.set_name("Films".into());
            assert_eq!(
                voices_at(screen.get_voice()),
                Voices::Streams,
                "as the news have it"
            );
            screen.set_voice(place_of(Voices::Nobody));
            screen.set_description("  A film  a week ".into());
            now(&|now| now.rooms[0].asking = true);
            until("the news", || screen.get_saved_asking()).await;
            assert!(screen.get_asking() && screen.get_name() == "Films");
            // Leaving it like this asks first.
            window.invoke_go("OTHER".into(), SettingsPage::None);
            assert_eq!(screen.get_page(), SettingsPage::General);
            until("the question", || there(&window, "Your changes are lost.")).await;
            screen.invoke_save();
            until("it's saved", || !screen.get_saving()).await;
            assert_eq!(
                sent(),
                [(
                    "PUT /api/rooms/NEW".into(),
                    r#"{"name":"Films","description":"A film a week","voice":"nobody"}"#.into()
                )]
            );
            assert!(!screen.get_changed_it());
            assert_eq!(voices_at(screen.get_voice()), Voices::Nobody);
            assert_eq!(screen.get_description(), "A film a week", "as it's kept");
            // An empty one takes it away, and what someone else writes shows here.
            screen.set_description("".into());
            screen.invoke_save();
            until("it's sent", || !changes.lock().unwrap().is_empty()).await;
            assert_eq!(sent()[0].1, r#"{"description":""}"#);
            until("it's answered", || !screen.get_saving()).await;
            now(&|now| now.rooms[0].description = Some("Races".into()));
            until("another PC of mine wrote it", || {
                screen.get_saved_description() == "Races"
            })
            .await;
            assert!(screen.get_description() == "Races" && !screen.get_changed_it());
            now(&|now| now.rooms[0].voice = Voices::Everyone);
            until("another PC of mine changed it", || screen.get_saved_voice() == 0).await;
            assert!(screen.get_voice() == 0 && !screen.get_changed_it());

            // Members: a role is given, and a no says why and leaves them as they are.
            window.invoke_go("NEW".into(), SettingsPage::Members);
            assert_eq!(screen.get_page(), SettingsPage::Members);
            let rafa = || screen.get_members().row_data(1).unwrap();
            assert!(!rafa().moderator && rafa().tag == "RAFA-0001");
            screen.invoke_give("RAFA0001".into(), true);
            until("a moderator", || {
                rafa().moderator && screen.get_busy_with().is_empty()
            })
            .await;
            REFUSES.store(true, SeqCst);
            screen.invoke_remove("RAFA0001".into());
            until("the no", || toast() == "You own 10 rooms already.").await;
            assert_eq!(screen.get_members().row_count(), 2);
            REFUSES.store(false, SeqCst);

            // Handed over: the page stays, as a moderator has it too. A name that was being written is let go, and never sent.
            screen.set_name("Mine for ever".into());
            screen.set_description("What we watch".into());
            screen.invoke_hand_over("RAFA0001".into());
            now(&|now| now.rooms[0].role = Role::Moderator);
            assert_eq!(
                (screen.get_page(), window.get_open()),
                (SettingsPage::Members, "NEW".into())
            );
            until("the name is as it's saved", || screen.get_name() == "NEW").await;
            until("it's handed over", || screen.get_busy_with().is_empty()).await;
            sent();
            screen.set_name("Mine for ever".into());
            screen.invoke_save();
            until("it's sent", || !changes.lock().unwrap().is_empty()).await;
            assert_eq!(
                sent(),
                [(
                    "PUT /api/rooms/NEW".into(),
                    r#"{"description":"What we watch"}"#.into()
                )]
            );
            until("it's answered", || !screen.get_saving()).await;
            assert!(!window.get_may_settings() && window.get_may_leave());
            assert_eq!(entered.borrow().len(), 1, "it was never left");
            window.invoke_mark_favorite(true);
            window.invoke_leave_room();
            until("both are sent", || changes.lock().unwrap().len() >= 5).await;
            let asked = sent();
            let has = |what: &str| asked.iter().any(|(one, _)| one == what);
            assert!(
                has("PUT /api/rooms/NEW/favorite"),
                "{:?}",
                asked.iter().map(|a| &a.0).collect::<Vec<_>>()
            );
            now(&|now| drop(now.rooms.remove(0)));
            assert_eq!(window.get_open(), "", "out of the list, out of its page");
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }

    /// The settings, with news of a test's own.
    pub fn listen(
        window: &AppWindow,
        work: &Handle,
        api: &Api,
        news: watch::Receiver<Now>,
        toasts: &ToastLine,
    ) {
        let (settings, read) = settings(window, work, api, news, toasts);
        slint::spawn_local(settings.follow(read)).unwrap();
    }

    /// Presses the one with these words, as whoever listens to the screen does, once it's there.
    pub async fn press(window: &AppWindow, name: &str) {
        let last = || ElementHandle::find_by_accessible_label(window, name).last();
        until(name, || {
            last().is_some_and(|one| one.accessible_enabled() != Some(false))
        })
        .await;
        last().unwrap().invoke_accessible_default_action();
    }

    /// The dialogs of a room's settings, and answers that come when I'm somewhere else. Run by `made_up`.
    pub fn what_cannot_be_undone_asks_first_and_a_no_is_always_said() {
        let work = tokio::runtime::Runtime::new().unwrap();
        static REFUSES: AtomicBool = AtomicBool::new(false);
        static WAITS: AtomicBool = AtomicBool::new(false);
        static ALONE: AtomicBool = AtomicBool::new(false);
        let alone = || {
            let all: serde_json::Value = serde_json::from_str(PEOPLE).unwrap();
            Answer::ok(serde_json::to_vec(&all.as_array().unwrap()[..1]).unwrap())
        };
        let (api, changes) = made_up::api(move |what| {
            while !what.starts_with("GET") && WAITS.load(SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            match what {
                "GET /api/rooms/MINE/members" if ALONE.load(SeqCst) => alone(),
                "GET /api/rooms/MINE/members" => Answer::ok(PEOPLE),
                _ if REFUSES.load(SeqCst) => Answer {
                    status: 409,
                    body: r#"{"detail":"Not now."}"#.into(),
                },
                "DELETE /api/rooms/MINE/members/RAFA0001" => alone(),
                "POST /api/rooms" => {
                    Answer::ok(r#"{"code":"NEW","name":"Movies","picture":null,"asking":false}"#)
                }
                _ => Answer::ok(""),
            }
        });
        let window = AppWindow::new().unwrap();
        window.set_showing(crate::Showing::App);
        window.show().unwrap();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let toasts = signing::toasts(&window);
        let (tell, news) = watch::channel(Now {
            link: Link::Live,
            rooms: vec![mine("MINE", Role::Owner), mine("OTHER", Role::Owner)],
            ..Now::default()
        });
        let (opens, known) = (window.as_weak(), news.clone());
        window.on_choose_room(move |code| {
            rooms::open(&opens.unwrap(), &code, &known.borrow().clone());
        });
        let (settings, read) = settings(&window, work.handle(), &api, news, &toasts);
        let shown = window.as_weak();
        let test = async move {
            slint::spawn_local(settings.clone().follow(read)).unwrap();
            let window = shown.unwrap();
            let screen = RoomSettings::get(&window);
            let picture = crate::RoomPicture::get(&window);
            let toast = || crate::Toasts::get(&window).get_text().to_string();
            let show = || rooms::tests::show(&window, &model, &tell.borrow().clone(), &Pictures::default());
            let sent = || -> Vec<String> {
                let mut changes = changes.lock().unwrap();
                changes.drain(..).map(|one| one.what).collect()
            };
            let type_in = |name: &str, words: &str| {
                let mut field = ElementHandle::find_by_accessible_label(&window, name);
                field.next().expect(name).set_accessible_value(words);
            };
            let off = |name: &str| {
                let last = ElementHandle::find_by_accessible_label(&window, name).last();
                last.expect(name).accessible_enabled() == Some(false)
            };
            // They're reached from the room's own page.
            let settings_of = |room: &str, page| {
                window.invoke_go(room.into(), SettingsPage::None);
                window.invoke_go(room.into(), page);
            };
            show();
            settings_of("MINE", SettingsPage::General);

            // The picture: a no stays in its dialog, and then it's saved.
            press(&window, "Change the room's picture").await;
            until("its dialog", || there(&window, "Everyone in the room sees it.")).await;
            settings.frame.holds(file());
            REFUSES.store(true, SeqCst);
            window.invoke_save_room_picture();
            assert!(picture.get_busy());
            until("the no", || !picture.get_busy()).await;
            assert_eq!(picture.get_failed(), "Not now.");
            assert!(there(&window, "Everyone in the room sees it."));
            REFUSES.store(false, SeqCst);
            window.invoke_save_room_picture();
            until("it's closed", || !there(&window, "Everyone in the room sees it.")).await;
            assert_eq!(
                sent(),
                ["PUT /api/rooms/MINE/picture", "PUT /api/rooms/MINE/picture"]
            );

            // An answer for a dialog that's closed never shows in the next one.
            press(&window, "Change the room's picture").await;
            until("its dialog", || there(&window, "Everyone in the room sees it.")).await;
            settings.frame.holds(file());
            REFUSES.store(true, SeqCst);
            WAITS.store(true, SeqCst);
            window.invoke_save_room_picture();
            settings_of("OTHER", SettingsPage::General);
            until("it's closed", || !there(&window, "Everyone in the room sees it.")).await;
            press(&window, "Change the room's picture").await;
            until("the other's", || there(&window, "Everyone in the room sees it.")).await;
            WAITS.store(false, SeqCst);
            until("the no", || toast() == "Not now.").await;
            assert_eq!(picture.get_failed(), "");
            assert_eq!(sent(), ["PUT /api/rooms/MINE/picture"]);
            REFUSES.store(false, SeqCst);
            crate::Toasts::get(&window).invoke_dismiss();

            // Not saved: Cancel stays with what was written, Leave lets it go.
            settings_of("MINE", SettingsPage::General);
            screen.set_name("Films".into());
            window.invoke_go("OTHER".into(), SettingsPage::None);
            until("the question", || there(&window, "Your changes are lost.")).await;
            press(&window, "Cancel").await;
            until("it's closed", || !there(&window, "Your changes are lost.")).await;
            assert_eq!(
                (screen.get_name(), screen.get_page()),
                ("Films".into(), SettingsPage::General)
            );
            window.invoke_go("OTHER".into(), SettingsPage::None);
            until("the question", || there(&window, "Your changes are lost.")).await;
            press(&window, "Leave").await;
            assert_eq!(
                (window.get_open(), screen.get_page()),
                ("OTHER".into(), SettingsPage::None)
            );
            assert!(sent().is_empty());

            // Someone is taken out, and the list is read again when it changes.
            settings_of("MINE", SettingsPage::Members);
            until("the members", || screen.get_members().row_count() == 2).await;
            press(&window, "Remove Rafa").await;
            until("the question", || there(&window, "Remove Rafa from MINE?")).await;
            press(&window, "Remove").await;
            until("they're out", || screen.get_members().row_count() == 1).await;
            assert_eq!(sent(), ["DELETE /api/rooms/MINE/members/RAFA0001"]);
            tell.send_modify(|now| now.members_news += 1);
            until("they're back", || screen.get_members().row_count() == 2).await;

            // A role, from the menu on theirs.
            press(&window, "Rafa's role: Member").await;
            until("the menu", || there(&window, "Transfer ownership")).await;
            press(&window, "Transfer ownership").await;
            until("the question", || there(&window, "Transfer MINE to Rafa?")).await;
            assert!(off("Transfer"));
            type_in("Type MINE to confirm", "MINE");
            // A no is said even when I'm somewhere else by then.
            REFUSES.store(true, SeqCst);
            WAITS.store(true, SeqCst);
            press(&window, "Transfer").await;
            window.invoke_go("OTHER".into(), SettingsPage::None);
            WAITS.store(false, SeqCst);
            until("the no", || toast() == "Not now.").await;
            assert_eq!(sent(), ["POST /api/rooms/MINE/owner"]);
            REFUSES.store(false, SeqCst);
            ALONE.store(true, SeqCst);

            // Deleting waits for the name, exactly.
            settings_of("MINE", SettingsPage::General);
            press(&window, "Delete the room").await;
            until("the question", || there(&window, "Delete MINE?")).await;
            assert!(off("Delete room"));
            type_in("Type MINE to confirm", "mine");
            assert!(off("Delete room"));
            type_in("Type MINE to confirm", "MINE");
            press(&window, "Delete room").await;
            until("it's sent", || !changes.lock().unwrap().is_empty()).await;
            assert_eq!(sent(), ["DELETE /api/rooms/MINE"]);

            // The news of a new room come before its answer, and the window hasn't shown them yet.
            window.invoke_go("OTHER".into(), SettingsPage::None);
            window.invoke_ask_for_room();
            NewRoom::get(&window).set_name("Movies".into());
            tell.send_modify(|now| now.rooms.push(mine("NEW", Role::Owner)));
            NewRoom::get(&window).invoke_create();
            until("it's made", || !NewRoom::get(&window).get_busy()).await;
            assert_eq!(window.get_open(), "OTHER");
            show();
            assert_eq!(window.get_open(), "NEW");
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }

    #[test]
    fn an_answer_to_an_older_question_changes_nothing() {
        let window = rooms::tests::window();
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, _) = made_up::api(|_| Answer::no(404));
        let (_tell, news) = watch::channel(Now::default());
        let (settings, _read) = settings(&window, work.handle(), &api, news, &signing::toasts(&window));
        let screen = RoomSettings::get(&window);
        let people: Vec<Member> = serde_json::from_str(PEOPLE).unwrap();
        let old = settings.next_turn();
        let new = settings.next_turn();
        settings.read(new, Ok(people));
        settings.read(old, Ok(Vec::new()));
        settings.read(old, Err(Problem::NotReached));
        assert_eq!(
            (screen.get_members().row_count(), screen.get_members_failed()),
            (2, "".into())
        );
        settings.read(new, Err(Problem::NotReached));
        assert_eq!(screen.get_members_failed(), NO_MEMBERS);
        assert_eq!(screen.get_members().row_count(), 2, "those read before stay");
    }

    #[test]
    fn a_member_whos_gone_leaves_little_by_little_and_another_rooms_at_once() {
        let window = rooms::tests::window();
        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, _) = made_up::api(|_| Answer::no(404));
        let (_tell, news) = watch::channel(Now::default());
        let (settings, _read) = settings(&window, work.handle(), &api, news, &signing::toasts(&window));
        crate::Scene::get(&window).set_still(false);
        let screen = RoomSettings::get(&window);
        let people: Vec<Member> = serde_json::from_str(PEOPLE).unwrap();
        settings.has_all(people.clone());
        settings.has_all(people[1..].to_vec());
        let rows: Vec<_> = screen.get_members().iter().collect();
        assert_eq!((rows.len(), rows[0].leaves, rows[1].leaves), (2, true, false));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
        assert_eq!(screen.get_members().row_count(), 1);
        settings.starts_empty();
        assert_eq!(screen.get_members().row_count(), 0);
    }
}
