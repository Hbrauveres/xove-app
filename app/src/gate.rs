//! Getting into a room with a code, and what the API says to me once: who asks to join, and what I was answered.
use crate::{AppWindow, Gate, GateStep, SettingsPage, join::words, person::decoded, pictures::ROOM, rooms};
use slint::{ComponentHandle, Global, Image, Weak};
use tokio::{runtime::Handle, sync::watch};
use xove_core::{
    api::{Api, Problem},
    coming_in::{Door, Opens},
    event::Tell,
    live::Core,
    now::{Link, Now},
    rooms::letters,
    since,
};
use xove_design::ToastLine;

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";
const TOO_MANY: &str = "Too many tries. Wait a minute.";

#[derive(Clone)]
struct Way {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    toasts: ToastLine,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine) {
    let way = way(window, work, api, toasts);
    slint::spawn_local(way.follow(core.now())).expect("the window's thread is this one");
}

fn way(window: &AppWindow, work: &Handle, api: &Api, toasts: &ToastLine) -> Way {
    let way = Way {
        window: window.as_weak(),
        work: work.clone(),
        api: api.clone(),
        toasts: toasts.clone(),
    };
    let gate = Gate::get(window);
    let here = way.clone();
    gate.on_look(move || {
        // Now, and not when the asking starts: a second press comes sooner.
        here.gate(|_, gate| gate.set_looking(true));
        here.later(Way::look);
    });
    let here = way.clone();
    gate.on_go_in(move || {
        here.gate(|_, gate| gate.set_busy(true));
        here.later(Way::go_in);
    });
    let here = way.clone();
    gate.on_ask(move || {
        here.gate(|_, gate| gate.set_busy(true));
        here.later(Way::ask_to_join);
    });
    way
}

fn why(problem: Problem) -> String {
    match problem {
        Problem::TooMany => TOO_MANY.into(),
        problem => words(problem, NOT_DONE),
    }
}

impl Way {
    fn gate<T>(&self, change: impl FnOnce(&AppWindow, &Gate) -> T) -> Option<T> {
        let window = self.window.upgrade()?;
        Some(change(&window, &Gate::get(&window)))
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

    fn code(&self) -> String {
        self.gate(|_, gate| gate.get_code().into()).unwrap_or_default()
    }

    /// From the dialog: what the code opens, or why it opens nothing, which stays in the dialog.
    async fn look(self) {
        let code = self.gate(|_, gate| gate.get_written()).unwrap_or_default();
        let asked = code.to_string();
        self.gate(|_, gate| gate.set_not_found("".into()));
        let answer = self
            .ask(async move |api| {
                let opens = api.what_opens(&asked).await?;
                let path = match &opens {
                    Opens::Invite(to) => &to.picture,
                    Opens::Door(door) => &door.picture,
                };
                // A picture that can't be read is no reason to stay out.
                let bytes = match path {
                    Some(path) => api.picture(path).await.ok(),
                    None => None,
                };
                let made = tokio::task::spawn_blocking(move || decoded(&bytes?, Some(ROOM)));
                Ok((opens, made.await.ok().flatten()))
            })
            .await;
        self.gate(|window, gate| {
            // They closed the dialog, or wrote another one.
            if !gate.get_looking() || gate.get_written() != code {
                return;
            }
            gate.set_looking(false);
            match answer {
                Err(problem) => gate.set_not_found(why(problem).into()),
                Ok((opens, picture)) => {
                    window.invoke_close_code();
                    gate.set_code(code);
                    gate.set_picture(picture.map(Image::from_rgba8_premultiplied).unwrap_or_default());
                    gate.set_message("".into());
                    show(window, opens);
                }
            }
        });
    }

    async fn go_in(self) {
        let code = self.code();
        let asked = code.clone();
        let answer = self.ask(async move |api| api.use_invite(&asked).await).await;
        self.gate(|window, gate| {
            gate.set_busy(false);
            match answer {
                Ok(room) => rooms::open_once_listed(window, &room.code),
                Err(problem) if gate.get_code() == code && gate.get_step() == GateStep::Invite => {
                    refused(gate, problem);
                }
                // I'm somewhere else by now.
                Err(problem) => self.toasts.bad(why(problem)),
            }
        });
    }

    async fn ask_to_join(self) {
        let code = self.code();
        let asked = code.clone();
        let message = self
            .gate(|_, gate| gate.get_message().to_string())
            .unwrap_or_default();
        let answer = self
            .ask(async move |api| api.ask_at(&asked, &message).await)
            .await;
        self.gate(|window, gate| {
            gate.set_busy(false);
            let here = gate.get_code() == code && gate.get_step() == GateStep::Door;
            match answer {
                Ok(door) if here => at_the_door(window, &door),
                Ok(_) => {}
                Err(problem) if here => refused(gate, problem),
                Err(problem) => self.toasts.bad(why(problem)),
            }
        });
    }

    /// After a cut, or an answer: where what I asked stands.
    async fn look_again(self) {
        let code = self.code();
        let asked = code.clone();
        let answer = self.ask(async move |api| api.door(&asked).await).await;
        self.gate(|window, gate| {
            if gate.get_code() != code || gate.get_step() != GateStep::Waiting {
                return;
            }
            match answer {
                Ok(door) => at_the_door(window, &door),
                Err(Problem::Refused(why)) => refused(gate, Problem::Refused(why)),
                Err(_) => {}
            }
        });
    }

    fn told(&self, what: &Tell) {
        match what {
            Tell::Asked { name, who, .. } => self.toasts.note(format!("{who} asks to join {name}.")),
            Tell::Answered { room, name, let_in } => {
                let waits =
                    self.gate(|_, gate| gate.get_step() == GateStep::Waiting && gate.get_code() == *room);
                match (let_in, waits == Some(true)) {
                    (true, true) => {
                        self.gate(|window, _| rooms::open_once_listed(window, room));
                    }
                    (false, true) => self.later(Self::look_again),
                    (true, false) => self.toasts.good(format!("You can now enter {name}.")),
                    (false, false) => self
                        .toasts
                        .note(format!("Your request to join {name} was declined.")),
                }
            }
        }
    }

    async fn follow(self, mut news: watch::Receiver<Now>) {
        let (mut link, mut said) = (Link::Connecting, 0);
        loop {
            let now = news.borrow_and_update().clone();
            let last = now.told.last().map_or(0, |(number, _)| *number);
            // Counted from the start again: someone else is signed in.
            said = if last < said { 0 } else { said };
            for (_, what) in now.told.iter().filter(|(number, _)| *number > said) {
                self.told(what);
            }
            said = last;
            let waits = self.gate(|_, gate| gate.get_step() == GateStep::Waiting);
            if now.link == Link::Live && link != Link::Live && waits == Some(true) {
                self.later(Self::look_again);
            }
            link = now.link;
            if news.changed().await.is_err() {
                return;
            }
        }
    }
}

fn show(window: &AppWindow, opens: Opens) {
    let gate = Gate::get(window);
    gate.set_failed("".into());
    gate.set_busy(false);
    match opens {
        Opens::Invite(to) => {
            if let Some(room) = to.room {
                window.invoke_go(room.into(), SettingsPage::None);
                return;
            }
            gate.set_name(to.name.as_str().into());
            gate.set_letters(letters(&to.name).into());
            gate.set_by(to.by.unwrap_or_default().into());
            window.invoke_go_to_gate(GateStep::Invite);
        }
        Opens::Door(door) => {
            gate.set_name(door.name.as_str().into());
            gate.set_letters(letters(&door.name).into());
            at_the_door(window, &door);
        }
    }
}

fn at_the_door(window: &AppWindow, door: &Door) {
    let gate = Gate::get(window);
    if let Some(room) = &door.room {
        rooms::open_once_listed(window, room);
        return;
    }
    let step = match door.again {
        _ if door.waiting => GateStep::Waiting,
        Some(again) => {
            gate.set_again(since::left_from_now(again).into());
            GateStep::Later
        }
        None => GateStep::Door,
    };
    window.invoke_go_to_gate(step);
}

/// The API's no ends it here; anything else can be tried again.
fn refused(gate: &Gate, problem: Problem) {
    if let Problem::Refused(why) = problem {
        gate.set_why(why.into());
        gate.set_step(GateStep::Wrong);
    } else {
        gate.set_failed(why(problem).into());
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        Invites, RoomSettings,
        made_up::{self, Answer, Asked, until},
        pictures::Pictures,
        room_settings::tests::{press, there},
        rooms::tests::room,
        signing,
    };
    use i_slint_backend_testing::ElementHandle;
    use slint::{Model, ModelRc, VecModel};
    use std::{
        rc::Rc,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering::SeqCst},
        },
    };
    use xove_core::{
        event::Event,
        rooms::{MyRoom, Role},
    };

    /// The window with everything about coming in, on an API of its own.
    struct Xove {
        window: AppWindow,
        model: Rc<VecModel<crate::RailRoom>>,
        tell: watch::Sender<Now>,
        changes: Arc<Mutex<Vec<Asked>>>,
        _work: tokio::runtime::Runtime,
    }

    impl Xove {
        fn new(rooms: Vec<MyRoom>, answer: impl Fn(&str) -> Answer + Send + Sync + 'static) -> Self {
            let work = tokio::runtime::Runtime::new().unwrap();
            let (api, changes) = made_up::api(answer);
            let window = AppWindow::new().unwrap();
            crate::codes::connect(&window);
            window.set_showing(crate::Showing::App);
            window.show().unwrap();
            window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
            let model = Rc::new(VecModel::default());
            window.set_rooms(ModelRc::from(model.clone()));
            let (tell, news) = watch::channel(Now {
                link: Link::Live,
                rooms,
                ..Now::default()
            });
            let (opens, known) = (window.as_weak(), news.clone());
            window.on_choose_room(move |code| {
                rooms::open(&opens.unwrap(), &code, &known.borrow().clone());
            });
            let toasts = signing::toasts(&window);
            crate::invites::tests::listen(&window, work.handle(), &api, news.clone(), &toasts);
            slint::spawn_local(way(&window, work.handle(), &api, &toasts).follow(news)).unwrap();
            let it = Self {
                window,
                model,
                tell,
                changes,
                _work: work,
            };
            it.now(|_| {});
            it
        }

        fn now(&self, change: impl FnOnce(&mut Now)) {
            self.tell.send_modify(change);
            let now = self.tell.borrow().clone();
            rooms::show(&self.window, &self.model, &now, &Pictures::default());
        }

        fn told(&self, what: Tell) {
            self.now(|now| *now = std::mem::take(now).after(Event::Tell(what)));
        }

        fn toast(&self) -> String {
            crate::Toasts::get(&self.window).get_text().into()
        }

        fn sent(&self) -> Vec<(String, String)> {
            let mut changes = self.changes.lock().unwrap();
            changes.drain(..).map(|one| (one.what, one.body)).collect()
        }

        async fn enter(&self, code: &str) {
            let window = &self.window;
            window.invoke_ask_for_code();
            until("the dialog", || there(window, "Invite code")).await;
            let mut boxes = ElementHandle::find_by_accessible_label(window, "Invite code");
            boxes.next().unwrap().set_accessible_value(code);
            press(window, "Continue").await;
            // A no stays in the dialog. With a yes it fades, and takes no more presses.
            until("an answer", || {
                let gate = Gate::get(window);
                !gate.get_looking() && (!gate.get_not_found().is_empty() || !there(window, "Invite code"))
            })
            .await;
        }
    }

    /// Run by `made_up`, with the window alive.
    pub fn a_code_shows_its_room_and_an_answer_is_heard() {
        static USED: AtomicBool = AtomicBool::new(false);
        static NO: AtomicBool = AtomicBool::new(false);
        let gone = |why: &str| Answer {
            status: 410,
            body: format!(r#"{{"detail":"{why}"}}"#).into(),
        };
        let door = |waiting: bool, again: &str| {
            let body = format!(
                r#"{{"name":"Games","picture":null,"room":null,"waiting":{waiting},"again":{again}}}"#
            );
            Answer::ok(body)
        };
        let xove = Xove::new(vec![room("HOME")], move |what| match what {
            "GET /api/invites/1NV1TE00" => Answer::ok(
                r#"{"name":"Movies","picture":null,"by":"Ana","endsAt":"2027-01-01T00:00:00Z","room":null}"#,
            ),
            "POST /api/invites/1NV1TE00/use" if USED.load(SeqCst) => {
                gone("Someone already used this invite.")
            }
            "POST /api/invites/1NV1TE00/use" => {
                Answer::ok(r#"{"code":"MOVIES","name":"Movies","picture":null}"#)
            }
            "GET /api/invites/0LD00000" => gone("This invite has ended."),
            "GET /api/doors/GAMES000" if NO.load(SeqCst) => door(false, r#""2099-01-01T00:00:00Z""#),
            "GET /api/doors/GAMES000" => door(false, "null"),
            "POST /api/doors/GAMES000/ask" => door(true, "null"),
            _ => Answer {
                status: 404,
                body: r#"{"detail":"This link doesn't open a room."}"#.into(),
            },
        });
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);

            // What opens nothing says why, and stays in the dialog.
            for (code, why) in [
                ("0LD00000", "This invite has ended."),
                ("N0TH1NG0", "This link doesn't open a room."),
            ] {
                xove.enter(code).await;
                assert_eq!(gate.get_not_found(), why);
                assert_eq!(gate.get_step(), GateStep::None);
            }

            // An invite: used by someone else at the last moment, and then not.
            xove.enter("https://xove.app/i/1NV1-TE00").await;
            until("the card", || there(window, "Ana invited you to this room.")).await;
            USED.store(true, SeqCst);
            press(window, "Enter room").await;
            until("the no", || there(window, "Someone already used this invite.")).await;
            assert_eq!(gate.get_step(), GateStep::Wrong);
            press(window, "Back to Home").await;
            assert_eq!(gate.get_step(), GateStep::None);
            USED.store(false, SeqCst);
            xove.enter("1NV1TE00").await;
            // Home's cards have the same button.
            until("the card", || there(window, "Ana invited you to this room.")).await;
            press(window, "Enter room").await;
            until("it's used", || !gate.get_busy()).await;
            assert_eq!(window.get_open(), "", "not in the list yet");
            xove.now(|now| now.rooms.push(room("MOVIES")));
            assert_eq!(
                (window.get_open(), gate.get_step()),
                ("MOVIES".into(), GateStep::None)
            );
            xove.sent();

            // A room's link: asked, turned away, and let in.
            xove.enter("GAMES000").await;
            assert_eq!((window.get_open(), gate.get_step()), ("".into(), GateStep::Door));
            until("the card", || there(window, "Message (optional)")).await;
            gate.set_message(" Hi, it's Hugo ".into());
            press(window, "Request access").await;
            until("it's asked", || gate.get_step() == GateStep::Waiting).await;
            assert_eq!(
                xove.sent(),
                [(
                    "POST /api/doors/GAMES000/ask".into(),
                    r#"{"message":"Hi, it's Hugo"}"#.into()
                )]
            );
            NO.store(true, SeqCst);
            let answered = |let_in| Tell::Answered {
                room: "GAMES000".into(),
                name: "Games".into(),
                let_in,
            };
            xove.told(answered(false));
            until("the no", || gate.get_step() == GateStep::Later).await;
            assert!(gate.get_again().contains("days"));
            gate.set_step(GateStep::Waiting);
            xove.told(answered(true));
            xove.now(|now| now.rooms.push(room("GAMES000")));
            until("I'm in", || window.get_open() == "GAMES000").await;

            // Somewhere else by then, a toast says it.
            xove.told(answered(true));
            until("the toast", || xove.toast() == "You can now enter Games.").await;
            assert_eq!(window.get_open(), "GAMES000");
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }

    /// Run by `made_up`, with the window alive.
    pub fn people_are_invited_and_answered() {
        static ANSWERED: AtomicBool = AtomicBool::new(false);
        const MINE: &str = r#"{"id":"1","code":"K7Q2PX9M","state":"OPEN","by":{"code":"ME","name":"Hugo","picture":null},
            "madeAt":"2026-12-28T10:00:00Z","endsAt":"2099-01-01T00:00:00Z","usedBy":null,"usedAt":null}"#;
        const HERS: &str = r#"{"id":"2","code":null,"state":"OPEN","by":{"code":"ANA","name":"Ana","picture":null},
            "madeAt":"2026-12-28T10:00:00Z","endsAt":"2099-01-01T00:00:00Z","usedBy":null,"usedAt":null}"#;
        const USED: &str = r#"{"id":"3","code":null,"state":"USED","by":null,"madeAt":"2026-12-28T10:00:00Z",
            "endsAt":"2099-01-01T00:00:00Z","usedBy":{"code":"RUI","name":"Rui","picture":null},"usedAt":"2026-12-28T10:00:00Z"}"#;
        const GONE: &str = r#"{"id":"4","code":null,"state":"REVOKED","by":null,"madeAt":"2026-12-28T10:00:00Z",
            "endsAt":"2099-01-01T00:00:00Z","usedBy":null,"usedAt":null}"#;
        const LEO: &str =
            r#"[{"code":"LEO","name":"Leo","picture":null,"message":"Hi","at":"2026-12-28T10:00:00Z"}]"#;
        let mine = MyRoom {
            role: Role::Moderator,
            asks: 1,
            ..room("SOFA0000")
        };
        let xove = Xove::new(vec![mine, room("OTHER")], |what| match what {
            "POST /api/rooms/SOFA0000/invites" => Answer::ok(MINE),
            "GET /api/rooms/SOFA0000/invites" => Answer::ok(format!("[{MINE},{HERS},{USED},{GONE}]")),
            "GET /api/rooms/SOFA0000/asks" if ANSWERED.load(SeqCst) => Answer::ok("[]"),
            "GET /api/rooms/SOFA0000/asks" => Answer::ok(LEO),
            "POST /api/rooms/SOFA0000/asks/LEO/let-in" => {
                ANSWERED.store(true, SeqCst);
                Answer::ok("[]")
            }
            "DELETE /api/rooms/SOFA0000/invites/2" => Answer {
                status: 409,
                body: r#"{"detail":"Someone already used this invite."}"#.into(),
            },
            _ => Answer::no(404),
        });
        let test = async move {
            let window = &xove.window;
            let screen = Invites::get(window);
            window.invoke_go("SOFA0000".into(), SettingsPage::None);

            // One press from the room's menu: made, and copied.
            press(window, "SOFA0000, room menu").await;
            press(window, "Invite people").await;
            press(window, "Create and copy a link").await;
            until("it's copied", || there(window, "Copied")).await;
            assert!(screen.get_link().ends_with("/i/K7Q2-PX9M"));
            assert_eq!(
                xove.sent(),
                [(
                    "POST /api/rooms/SOFA0000/invites".into(),
                    r#"{"lasts":"DAY"}"#.into()
                )]
            );
            press(window, "Manage invites").await;

            // The page: a Moderator has only this one.
            until("the lists", || screen.get_asks().row_count() == 1).await;
            assert_eq!(RoomSettings::get(window).get_page(), SettingsPage::Invites);
            assert!(!there(window, "General"));
            let unused: Vec<_> = screen.get_unused().iter().collect();
            assert_eq!(unused.len(), 2);
            assert!(unused[0].link.ends_with("/i/K7Q2-PX9M") && unused[0].code == "K7Q2-PX9M");
            assert!(unused[1].link.is_empty(), "someone else's can't be copied");
            assert_eq!(screen.get_used().row_data(0).unwrap().used_by, "Rui");
            assert!(screen.get_room_link().ends_with("/r/SOFA-0000"));

            // A no is said; a yes takes them off the list.
            screen.invoke_revoke("2".into());
            until("the no", || xove.toast() == "Someone already used this invite.").await;
            press(window, "Let in").await;
            until("nobody waits", || screen.get_asks().row_count() == 0).await;
            ANSWERED.store(false, SeqCst);

            // Someone else asks: it's said, and the list has them.
            xove.now(|now| now.rooms[0].asks = 2);
            xove.told(Tell::Asked {
                room: "SOFA0000".into(),
                name: "Sofá".into(),
                who: "Leo".into(),
            });
            until("the toast", || xove.toast() == "Leo asks to join Sofá.").await;
            until("the list", || screen.get_asks().row_count() == 1).await;

            // Nothing of this room is left for another.
            window.invoke_go("OTHER".into(), SettingsPage::None);
            window.invoke_go("OTHER".into(), SettingsPage::Invites);
            assert_eq!((screen.get_asks().row_count(), screen.get_link()), (0, "".into()));
            until("it says so", || !screen.get_not_read().is_empty()).await;
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }
}
