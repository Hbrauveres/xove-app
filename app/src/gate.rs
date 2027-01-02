//! Getting into a room with a code, and what the API says to me once: who asks to join, and what I was answered.
use crate::{
    Admin, AppWindow, Gate, GateStep, NewRoom, RoomSettings, SettingsPage, clock,
    join::{self, words},
    person::decoded,
    photo::FACE,
    restricted, rooms,
};
use slint::{ComponentHandle, Global, Image, Model, Timer, TimerMode, Weak};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
};
use xove_core::{
    admin::Kept,
    api::{Api, Problem},
    coming_in::{Door, InvitedTo, Opens},
    event::{Silenced, Tell},
    live::Core,
    moderation::{self, Banned, BannedFrom, Missed},
    now::{Link, Now, Opening},
    room::Code,
    rooms::{Role, letters},
    rules,
    sign_in::Sent,
    since::{self, Timestamp},
};
use xove_design::{Picture, ToastLine};

const NOT_DONE: &str = "Couldn't reach Xovê. Try again.";

/// The longest a card waits to ask again, in seconds.
const DAY: u64 = 86400;

struct Came {
    sent: Sent,
    /// Who has it in their request for access. Someone else may sign in instead.
    given: Option<String>,
}

#[derive(Clone)]
struct Way {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    toasts: ToastLine,
    /// Another one for each person: an answer to what someone else asked is dropped.
    whose: Rc<Cell<u32>>,
    /// Another one for each code that's looked up: only the last answer counts.
    looks: Rc<Cell<u32>>,
    /// From a link, until Xovê is open for whoever is signed in. Only the last one counts.
    sent: Rc<RefCell<Option<Came>>>,
    came: Rc<Notify>,
    /// Bans from while Xovê was closed, each with its card to come.
    missed: Rc<RefCell<VecDeque<Missed>>>,
    /// Bans that were said here, until the API knows that they were.
    shown: Rc<RefCell<Vec<Code>>>,
    /// Goes when a restriction ends: whoever waits outside may come in then.
    ends: Rc<Timer>,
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
        whose: Rc::default(),
        looks: Rc::default(),
        sent: Rc::default(),
        came: Rc::default(),
        missed: Rc::default(),
        shown: Rc::default(),
        ends: Rc::default(),
    };
    let gate = Gate::get(window);
    let here = way.clone();
    gate.on_look(move || {
        // Now, and not when the asking starts: a second press comes sooner.
        here.gate(|_, gate| gate.set_looking(true));
        here.later(Way::look);
    });
    let here = way.clone();
    gate.on_sent(move |code, invite| {
        let code = code.into();
        here.sent.replace(Some(Came {
            sent: Sent { code, invite },
            given: None,
        }));
        here.came.notify_one();
    });
    let here = way.clone();
    gate.on_looks_again(move || here.later(Way::asks_again));
    let here = way.clone();
    gate.on_left(move || here.came.notify_one());
    let here = way.clone();
    gate.on_enter_mine(move || {
        let code = here.code();
        let mine = here.gate(|window, _| {
            let mine = window.get_rooms().iter().any(|room| room.code == code.as_str());
            if mine {
                window.invoke_go(code.as_str().into(), SettingsPage::None);
            }
            mine
        });
        // I was removed while the card showed: it says where I stand now.
        if mine == Some(false) {
            here.later(move |here| here.follow_link(Sent { code, invite: false }));
        }
    });
    let here = way.clone();
    gate.on_go_in(move || {
        here.starts();
        here.later(Way::go_in);
    });
    gate.on_message_wrong(|message| rules::message(&message).unwrap_or_default().into());
    let here = way.clone();
    gate.on_ask(move || {
        let message = here.gate(|_, gate| gate.get_message()).unwrap_or_default();
        if let Some(wrong) = rules::message(&message) {
            here.gate(|_, gate| gate.set_failed(wrong.into()));
            return;
        }
        here.starts();
        here.later(Way::ask_to_join);
    });
    way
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

    /// Something on the card is on its way.
    fn starts(&self) {
        self.gate(|_, gate| {
            gate.set_failed("".into());
            gate.set_busy(true);
        });
    }

    /// The card still shows this code, at this step.
    fn still(&self, code: &str, step: GateStep) -> bool {
        self.gate(|window, gate| {
            window.get_open().is_empty() && gate.get_code() == code && gate.get_step() == step
        }) == Some(true)
    }

    /// From the dialog: what the code opens, or why it opens nothing, which stays in the dialog.
    async fn look(self) {
        let last = self.looks_up();
        let code = self.gate(|_, gate| gate.get_written()).unwrap_or_default();
        let asked = code.to_string();
        self.gate(|_, gate| gate.set_not_found("".into()));
        let answer = self.ask(async move |api| seen(api, &asked, true).await).await;
        if !last() {
            return;
        }
        if let Err(Problem::Banned(from)) = answer {
            self.gate(|_, gate| gate.set_looking(false));
            let same = self.clone();
            return self
                .banned(&code, &from, || {
                    last() && same.gate(|_, gate| gate.get_written() == code) == Some(true)
                })
                .await;
        }
        self.gate(|window, gate| {
            // What's written can change meanwhile: then it's asked again.
            gate.set_looking(false);
            if gate.get_written() != code {
                return;
            }
            match answer {
                Err(problem) => {
                    gate.set_not_found_of(code);
                    gate.set_not_found(words(problem, NOT_DONE).into());
                }
                Ok((opens, picture)) => {
                    window.invoke_close_code();
                    gate.set_code(code);
                    self.show(window, opens, picture, false);
                }
            }
        });
    }

    /// Whether it's still the last code looked up, by the same person.
    fn looks_up(&self) -> impl Fn() -> bool + use<> {
        self.looks.set(self.looks.get() + 1);
        let (looks, look) = (self.looks.clone(), self.looks.get());
        let (whose, me) = (self.whose.clone(), self.whose.get());
        move || looks.get() == look && whose.get() == me
    }

    /// From a link, once Xovê is open. It shows the room, also one I'm in, and waits for a press: any site can open one.
    async fn follow_link(self, sent: Sent) {
        let last = self.looks_up();
        self.gate(|window, gate| {
            gate.set_looking(false);
            window.invoke_close_code();
        });
        let asked = sent.code.clone();
        let answer = self
            .ask(async move |api| seen(api, &asked, sent.invite).await)
            .await;
        if !last() {
            return;
        }
        if let Err(Problem::Banned(from)) = answer {
            return self.banned(&sent.code, &from, last).await;
        }
        self.gate(|window, gate| match answer {
            Ok((opens, picture)) => {
                gate.set_code(sent.code.into());
                self.show(window, opens, picture, true);
            }
            // The step comes with the going: what isn't saved may keep me where I am.
            Err(Problem::Refused(why)) => {
                gate.set_busy(false);
                gate.set_failed("".into());
                gate.set_why(why.into());
                window.invoke_go_to_gate(GateStep::Wrong);
            }
            // It can be tried again from where a code is written.
            Err(problem) => {
                window.invoke_ask_for_code();
                gate.set_not_found_of(sent.code.as_str().into());
                gate.set_written(sent.code.into());
                gate.set_not_found(words(problem, NOT_DONE).into());
            }
        });
    }

    /// Whoever isn't a member yet finds an invite's code in their request. A room's waits until they are.
    fn follow_sent(&self, now: &Now) {
        let opening = now.opening();
        let mut kept = self.sent.borrow_mut();
        if opening == Opening::Done && now.link == Link::Live {
            if let Some(kept) = kept.take() {
                self.later(move |here| here.follow_link(kept.sent));
            }
            return;
        }
        let Some(me) = &now.me else { return };
        let given = |kept: &Came| kept.given.as_ref() == Some(&me.code);
        match opening {
            Opening::MayAsk { .. } => {
                if let Some(kept) = kept.as_mut().filter(|kept| kept.sent.invite && !given(kept)) {
                    kept.given = Some(me.code.clone());
                    self.gate(|window, _| join::invited(window, &me.email, &kept.sent.code));
                }
            }
            // It went with their request.
            Opening::Asked => drop(kept.take_if(|kept| given(kept))),
            _ => {}
        }
    }

    async fn go_in(self) {
        let (whose, code) = (self.whose.get(), self.code());
        let asked = code.clone();
        let answer = self
            .ask(async move |api| match api.use_invite(&asked).await {
                Ok(room) => Ok(Ok((room.code, room.name))),
                // An earlier try got there, and only its answer was lost.
                Err(Problem::Refused(why)) => match api.what_opens(&asked).await {
                    Ok(Opens::Invite(InvitedTo {
                        room: Some(room),
                        name,
                        ..
                    })) => Ok(Ok((room, name))),
                    // It was restricted while the card showed.
                    Ok(opens) if opens.restricted(Timestamp::now()).is_some() => Ok(Err(opens)),
                    _ => Err(Problem::Refused(why)),
                },
                Err(problem) => Err(problem),
            })
            .await;
        if self.whose.get() != whose {
            return;
        }
        // I may be somewhere else by now, and stay there.
        let here = self.still(&code, GateStep::Invite);
        if let (Err(Problem::Banned(from)), true) = (&answer, here) {
            let still = self.clone();
            return self
                .banned(&code, from, || still.still(&code, GateStep::Invite))
                .await;
        }
        self.gate(|window, gate| match answer {
            // The card stays busy until the room is in the list, which opens it.
            Ok(Ok((room, _))) if here => rooms::open_once_listed(window, &room),
            Ok(Ok((_, name))) => self.can_enter(&name),
            Ok(Err(opens)) if here => drop(self.keeps_out(window, &opens)),
            Ok(Err(_)) => {}
            Err(problem) if here => refused(gate, problem),
            Err(problem) => self.toasts.bad(words(problem, NOT_DONE)),
        });
    }

    async fn ask_to_join(self) {
        let (whose, code) = (self.whose.get(), self.code());
        let asked = code.clone();
        let message = self
            .gate(|_, gate| gate.get_message().to_string())
            .unwrap_or_default();
        let answer = self
            .ask(async move |api| match api.ask_at(&asked, &message).await {
                // Where I stand says it better: an earlier try may have got there.
                Err(Problem::Refused(why)) => match api.door(&asked).await {
                    Ok(door)
                        if door.waiting
                            || door.room.is_some()
                            || door.again.is_some()
                            || door.restriction.is_some() =>
                    {
                        Ok(door)
                    }
                    Ok(_) => Err(Problem::Refused(why)),
                    Err(problem) => Err(problem),
                },
                answer => answer,
            })
            .await;
        if self.whose.get() != whose {
            return;
        }
        let here = self.still(&code, GateStep::Door);
        if let (Err(Problem::Banned(from)), true) = (&answer, here) {
            let still = self.clone();
            return self
                .banned(&code, from, || still.still(&code, GateStep::Door))
                .await;
        }
        self.gate(|window, gate| match answer {
            Ok(door) if here => self.at_the_door(window, door),
            Ok(_) => {}
            Err(problem) if here => refused(gate, problem),
            Err(problem) => self.toasts.bad(words(problem, NOT_DONE)),
        });
    }

    /// After a cut, or a no: where what I asked stands.
    async fn look_again(self) {
        let (whose, code) = (self.whose.get(), self.code());
        let step = self.gate(|_, gate| gate.get_step()).unwrap_or(GateStep::None);
        let asked = code.clone();
        let answer = self.ask(async move |api| api.door(&asked).await).await;
        if self.whose.get() != whose || !self.still(&code, step) {
            return;
        }
        if let Err(Problem::Banned(from)) = &answer {
            let still = self.clone();
            return self.banned(&code, from, || still.still(&code, step)).await;
        }
        self.gate(|window, gate| match answer {
            Ok(door) => self.at_the_door(window, door),
            // The no itself is already said.
            Err(Problem::Refused(why)) if step == GateStep::Waiting => {
                refused(gate, Problem::Refused(why));
            }
            Err(_) => {}
        });
    }

    /// Its card instead of what was asked for, once its picture has come.
    async fn banned(&self, code: &str, from: &BannedFrom, still: impl Fn() -> bool) {
        let path = from.room.picture.clone();
        let picture = match path {
            Some(path) => {
                self.ask(async move |api| Ok(read_picture(&api, &path).await))
                    .await
            }
            None => Ok(None),
        };
        if still() {
            let picture = picture.ok().flatten().map(Image::from_rgba8_premultiplied);
            self.gate(|window, _| {
                window.invoke_close_code();
                show_banned(
                    window,
                    code,
                    &from.room.name,
                    picture.unwrap_or_default(),
                    &from.why,
                );
            });
        }
    }

    /// The card says that the room takes nobody: whether that's still so.
    async fn asks_again(self) {
        let (whose, code) = (self.whose.get(), self.code());
        if !self.still(&code, GateStep::Restricted) {
            return;
        }
        let asked = code.clone();
        let answer = self.ask(async move |api| seen(api, &asked, true).await).await;
        if self.whose.get() != whose || !self.still(&code, GateStep::Restricted) {
            return;
        }
        self.gate(|window, gate| match answer {
            Ok((opens, picture)) => self.show(window, opens, picture, false),
            Err(Problem::Refused(why)) => refused(gate, Problem::Refused(why)),
            // It says what it said, until it's looked at again.
            Err(_) => {}
        });
    }

    /// The card of a room that takes nobody now, without why: that's for its members. False for any other room.
    fn keeps_out(&self, window: &AppWindow, opens: &Opens) -> bool {
        let when = restricted::time();
        let Some(one) = opens.restricted(when.0) else {
            return false;
        };
        let (Opens::Invite(InvitedTo { name, .. }) | Opens::Door(Door { name, .. })) = opens;
        let gate = Gate::get(window);
        gate.set_name(name.as_str().into());
        gate.set_letters(letters(name).into());
        gate.set_closed(one.kind == Kept::Closed);
        gate.set_why(restricted::until(one, when).into());
        gate.set_failed("".into());
        gate.set_busy(false);
        if let Some(until) = one.until {
            // A little after: both clocks count.
            let left = until.duration_since(when.0).as_secs().max(0) as u64 + 2;
            let here = self.clone();
            (self.ends).start(
                TimerMode::SingleShot,
                Duration::from_secs(left.min(DAY)),
                move || {
                    here.later(Way::asks_again);
                },
            );
        } else {
            self.ends.stop();
        }
        if gate.get_step() != GateStep::Restricted || !window.get_open().is_empty() {
            window.invoke_go_to_gate(GateStep::Restricted);
        }
        true
    }

    /// Xovê opens with what happened while it was closed, one card at a time, over nothing that was asked for here.
    fn says_missed(&self, now: &Now) {
        let free =
            self.gate(|window, gate| window.get_open().is_empty() && gate.get_step() == GateStep::None);
        if now.opening() != Opening::Done || now.link != Link::Live || free != Some(true) {
            return;
        }
        let Some(ban) = self.missed.borrow_mut().pop_front() else {
            return;
        };
        self.later(async move |here: Self| {
            let (whose, path) = (here.whose.get(), ban.room.picture.clone());
            let picture = match path {
                Some(path) => {
                    here.ask(async move |api| Ok(read_picture(&api, &path).await))
                        .await
                }
                None => Ok(None),
            };
            if here.whose.get() != whose {
                return;
            }
            let picture = picture.ok().flatten().map(Image::from_rgba8_premultiplied);
            let shown = here.gate(|window, gate| {
                let free = window.get_open().is_empty() && gate.get_step() == GateStep::None;
                if free {
                    show_banned(
                        window,
                        &ban.code,
                        &ban.room.name,
                        picture.unwrap_or_default(),
                        &ban.why,
                    );
                }
                free
            });
            if shown == Some(true) {
                here.was_shown(&ban.code);
            } else {
                // Something else came first: it's said after that.
                here.missed.borrow_mut().push_front(ban);
            }
        });
    }

    /// Told once: the API says each ban again until it hears this, also on my other PCs.
    fn was_shown(&self, room: &Code) {
        let (whose, room) = (self.whose.get(), room.clone());
        self.shown.borrow_mut().push(room.clone());
        self.later(async move |here: Self| {
            let asked = room.clone();
            let answer = here.ask(async move |api| api.ban_was_shown(&asked).await).await;
            // With no answer it's said again once Xovê is connected. A no won't be a yes then.
            if here.whose.get() == whose && !matches!(answer, Err(Problem::NotReached | Problem::TooMany(_)))
            {
                here.shown.borrow_mut().retain(|one| *one != room);
            }
        });
    }

    /// Who has it now, only the room's people say. `mine`: it was mine until then.
    async fn says_the_owner(self, room: Code, name: String, mine: bool) {
        let whose = self.whose.get();
        let members = self.ask(async move |api| api.members(&room).await).await;
        if self.whose.get() != whose {
            return;
        }
        let members = members.unwrap_or_default();
        let owner = members.iter().find(|one| one.role == Role::Owner);
        let owner = owner.map_or("someone else", |owner| &owner.name);
        self.toasts.warning(if mine {
            format!("A Xovê admin transferred {name} to {owner}. You are now a member")
        } else {
            format!("A Xovê admin made {owner} the owner of {name}")
        });
    }

    /// I look after Xovê, and did it from here: that says it already.
    fn is_by_me(&self, room: &Code) -> bool {
        let mine = self.gate(|window, _| {
            let admin = Admin::get(window);
            let mine = admin.get_by_me() == room.as_str();
            if mine {
                admin.set_by_me("".into());
            }
            mine
        });
        mine == Some(true)
    }

    fn can_enter(&self, name: &str) {
        self.toasts.good(format!("You can now enter {name}."));
    }

    fn told(&self, what: &Tell, news: &Now) {
        match what {
            Tell::Asked { name, who, .. } => self.toasts.note(format!("{who} asks to join {name}.")),
            Tell::Gone { room, name } => {
                let mine = self.gate(|window, _| {
                    let settings = RoomSettings::get(window);
                    let mine = settings.get_leaving() == room.as_str();
                    if mine {
                        settings.set_leaving("".into());
                    }
                    mine
                });
                if mine != Some(true) {
                    self.toasts.note(format!("You are no longer in {name}."));
                }
            }
            Tell::Answered { room, name, let_in } => {
                match (let_in, self.still(room, GateStep::Waiting)) {
                    (true, true) => {
                        self.gate(|window, _| rooms::open_once_listed(window, room));
                    }
                    (false, true) => {
                        // Said now. When I can ask again comes after.
                        self.gate(|window, gate| {
                            gate.set_again("".into());
                            window.invoke_go_to_gate(GateStep::Later);
                        });
                        self.later(Self::look_again);
                    }
                    (true, false) => self.can_enter(name),
                    (false, false) => self
                        .toasts
                        .note(format!("Your request to join {name} was declined.")),
                }
            }
            Tell::Banned { room, name, why, .. } => {
                // Its page says it itself, in its place.
                let says = self.gate(|window, gate| {
                    window.get_open() == room.as_str()
                        || (gate.get_step() == GateStep::Banned && gate.get_code() == room.as_str())
                });
                if says != Some(true) {
                    let why = why.reason.as_ref().map(|why| format!(". Reason: {why}"));
                    let why = why.unwrap_or_default();
                    self.toasts.note(format!("You are banned from {name}{why}"));
                }
                self.was_shown(room);
            }
            // Its card comes when there's nothing else there.
            Tell::BannedBefore(ban) => self.missed.borrow_mut().push_back(ban.clone()),
            Tell::Restricted { room, .. } | Tell::Lifted { room, .. } | Tell::HandedOver { room, .. }
                if self.is_by_me(room) => {}
            Tell::Restricted { name, .. } => {
                (self.toasts).warning(format!("A Xovê admin restricted {name}"));
            }
            Tell::Lifted { name, was, .. } => self.toasts.note(match was.kind {
                Kept::Sharing => format!("{name} can share again"),
                Kept::People => format!("{name} takes new people again"),
                Kept::Closed => format!("{name} is open again"),
                Kept::Other => format!("{name} is no longer restricted"),
            }),
            Tell::HandedOver { room, name, was, now } => {
                let (room, name) = (room.clone(), name.clone());
                match (was, now) {
                    (_, Role::Owner) => {
                        (self.toasts).warning(format!("A Xovê admin made you the owner of {name}"));
                    }
                    (was, _) => {
                        let mine = *was == Role::Owner;
                        self.later(move |here| here.says_the_owner(room, name, mine));
                    }
                }
            }
            Tell::Deleted { room, name, .. } => {
                let quiet = self.gate(|window, gate| {
                    // Or its page says it itself, in its place.
                    i_deleted(window, room)
                        || window.get_open() == room.as_str()
                        || (gate.get_step() == GateStep::Deleted && gate.get_code() == room.as_str())
                });
                if quiet != Some(true) {
                    (self.toasts).warning(format!("A Xovê admin deleted {name}"));
                }
            }
            Tell::Disconnected { by_admin, .. } => {
                self.toasts.note(format!("{} disconnected you", who(*by_admin)));
            }
            Tell::Silenced { what, by_admin } => {
                let did = match what {
                    Silenced::Microphone => "turned off your microphone",
                    Silenced::Sound => "muted your stream",
                    Silenced::Stream(_) => "stopped your stream",
                };
                self.toasts.note(format!("{} {did}", who(*by_admin)));
            }
            Tell::TimedOut { room, until } => {
                let when = moderation::until(*until, Timestamp::now(), clock::ahead());
                let place = news.rooms.iter().find(|one| one.code == *room);
                // Of the one I'm in, everything there says it too.
                let place = place.filter(|_| news.mine() != Some(room));
                let place = place.map(|room| format!(" in {}", room.name)).unwrap_or_default();
                self.toasts
                    .warning(format!("You are timed out{place} until {when}"));
            }
            Tell::Role { room, name, was, now } => {
                // It went to someone else by my own hand.
                let mine = self.gate(|window, _| {
                    let settings = RoomSettings::get(window);
                    let mine = *was == Role::Owner && settings.get_handed_over() == room.as_str();
                    if mine {
                        settings.set_handed_over("".into());
                    }
                    mine
                });
                if mine == Some(true) {
                    return;
                }
                let is = match now {
                    Role::Owner => "now the owner",
                    _ if *was == Role::Owner => "no longer the owner",
                    Role::Moderator => "now a moderator",
                    Role::Member => "no longer a moderator",
                };
                self.toasts.note(format!("You are {is} of {name}"));
            }
        }
    }

    /// Someone else is signed in, or nobody: nothing here is theirs.
    fn forget(&self) {
        self.whose.set(self.whose.get() + 1);
        self.missed.borrow_mut().clear();
        self.shown.borrow_mut().clear();
        self.ends.stop();
        self.gate(|window, gate| {
            window.invoke_close_code();
            gate.set_step(GateStep::None);
            for empties in [
                Gate::set_code,
                Gate::set_written,
                Gate::set_name,
                Gate::set_by,
                Gate::set_message,
                Gate::set_failed,
                Gate::set_not_found,
            ] {
                empties(gate, "".into());
            }
            gate.set_picture(Image::default());
            gate.set_busy(false);
            gate.set_looking(false);
            NewRoom::get(window).set_made("".into());
        });
    }

    async fn follow(self, mut news: watch::Receiver<Now>) {
        let (mut link, mut said, mut who) = (Link::Connecting, 0, None);
        loop {
            let now = news.borrow_and_update().clone();
            let me = now.me.as_ref().map(|me| me.code.clone());
            if who.is_some() && me != who {
                self.forget();
            }
            who = me;
            let last = now.told.last().map_or(0, |(number, _)| *number);
            // Counted from the start again: someone else is signed in.
            said = if last < said { 0 } else { said };
            for (_, what) in now.told.iter().filter(|(number, _)| *number > said) {
                self.told(what, &now);
            }
            said = last;
            let waits = self.gate(|_, gate| gate.get_step() == GateStep::Waiting);
            if now.link == Link::Live && link != Link::Live && waits == Some(true) {
                self.later(Self::look_again);
            }
            if now.link == Link::Live && link != Link::Live {
                for room in self.shown.take() {
                    self.was_shown(&room);
                }
            }
            link = now.link;
            self.follow_sent(&now);
            self.says_missed(&now);
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                () = self.came.notified() => {}
            }
        }
    }
}

/// Who did something to me. Never by name.
fn who(admin: bool) -> &'static str {
    if admin { "A Xovê admin" } else { "A moderator" }
}

/// What a code opens, and the picture of its room.
/// `invite`: it may be an invite's.
async fn seen(api: Api, code: &str, invite: bool) -> Result<(Opens, Option<Picture>), Problem> {
    let opens = if invite {
        api.what_opens(code).await?
    } else {
        api.opens_a_room(code).await?
    };
    let path = match &opens {
        Opens::Invite(to) => &to.picture,
        Opens::Door(door) => &door.picture,
    };
    // One that can't be read is no reason to stay out.
    let picture = match path {
        Some(path) => read_picture(&api, path).await,
        None => None,
    };
    Ok((opens, picture))
}

async fn read_picture(api: &Api, path: &str) -> Option<Picture> {
    let bytes = api.picture(path).await.ok()?;
    let made = tokio::task::spawn_blocking(move || decoded(&bytes, Some(FACE[0])));
    made.await.ok().flatten()
}

/// The card of a room I was banned from, in the place of its page or before anything else. `picture` is already read.
pub fn show_banned(window: &AppWindow, room: &str, name: &str, picture: Image, why: &Banned) {
    let why = why.reason.as_ref().map(|why| format!("Reason: {why}"));
    show_lost(
        window,
        GateStep::Banned,
        (room, name, picture),
        &why.unwrap_or_default(),
    );
}

/// By my own hand, as its owner or as an admin. Both stay as they are: nothing else is ever told of that room.
pub fn i_deleted(window: &AppWindow, room: &str) -> bool {
    RoomSettings::get(window).get_leaving() == room || Admin::get(window).get_by_me() == room
}

/// The card of a room that an admin of Xovê deleted, in the place of its page.
pub fn show_deleted(window: &AppWindow, room: &str, name: &str, picture: Image) {
    show_lost(window, GateStep::Deleted, (room, name, picture), "");
}

fn show_lost(window: &AppWindow, step: GateStep, (room, name, picture): (&str, &str, Image), why: &str) {
    let gate = Gate::get(window);
    gate.set_code(room.into());
    gate.set_name(name.into());
    gate.set_letters(letters(name).into());
    gate.set_picture(picture);
    gate.set_message("".into());
    gate.set_failed("".into());
    gate.set_busy(false);
    gate.set_why(why.into());
    // What isn't saved there can't be any more.
    RoomSettings::get(window).set_page(SettingsPage::None);
    window.invoke_go_to_gate(step);
}

impl Way {
    /// `asks`: also before opening a room I'm in.
    fn show(&self, window: &AppWindow, opens: Opens, picture: Option<Picture>, asks: bool) {
        let gate = Gate::get(window);
        gate.set_picture(picture.map(Image::from_rgba8_premultiplied).unwrap_or_default());
        gate.set_message("".into());
        let (Opens::Invite(InvitedTo { room, name, .. }) | Opens::Door(Door { room, name, .. })) = &opens;
        gate.set_failed("".into());
        gate.set_busy(false);
        if let Some(room) = room.as_ref().filter(|_| asks) {
            // I'm looking at it already.
            if window.get_open() != room.as_str() {
                gate.set_code(room.as_str().into());
                gate.set_name(name.as_str().into());
                gate.set_letters(letters(name).into());
                window.invoke_go_to_gate(GateStep::Mine);
            }
            return;
        }
        if self.keeps_out(window, &opens) {
            return;
        }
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
                self.at_the_door(window, door);
            }
        }
    }

    fn at_the_door(&self, window: &AppWindow, door: Door) {
        let opens = Opens::Door(door);
        if self.keeps_out(window, &opens) {
            return;
        }
        let Opens::Door(door) = opens else { return };
        let gate = Gate::get(window);
        gate.set_failed("".into());
        if let Some(room) = &door.room {
            rooms::open_once_listed(window, room);
            return;
        }
        gate.set_busy(false);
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
}

/// The API's no ends it here; anything else can be tried again.
fn refused(gate: &Gate, problem: Problem) {
    gate.set_busy(false);
    if let Problem::Refused(why) = problem {
        gate.set_why(why.into());
        gate.set_failed("".into());
        gate.set_step(GateStep::Wrong);
    } else {
        gate.set_failed(words(problem, NOT_DONE).into());
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        Invites, RoomSettings,
        made_up::{self, Answer, Asked, pause, until},
        pictures::Pictures,
        room_settings::tests::{press, there},
        rooms::tests::{room, show},
        signing,
    };
    use i_slint_backend_testing::ElementHandle;
    use slint::{ModelRc, VecModel};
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
                assert_ne!(code, "", "Home is no room");
                rooms::open(&opens.unwrap(), &code, &known.borrow().clone());
            });
            let goes = window.as_weak();
            window.on_go_home(move || goes.unwrap().set_open("".into()));
            let toasts = signing::toasts(&window);
            crate::asks::listen(&window, work.handle(), &api, news.clone(), &toasts);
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
            show(&self.window, &self.model, &now, &Pictures::default());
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
            until("the dialog", || there(window, "Room code")).await;
            let mut boxes = ElementHandle::find_by_accessible_label(window, "Room code");
            boxes.next().unwrap().set_accessible_value(code);
            press(window, "Continue").await;
            // A no stays in the dialog. With a yes it fades, and takes no more presses.
            until("an answer", || {
                let gate = Gate::get(window);
                !gate.get_looking() && (!gate.get_not_found().is_empty() || !there(window, "Room code"))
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
                ("N0TH1NG0", "This code doesn't open a room."),
            ] {
                xove.enter(code).await;
                assert_eq!(gate.get_not_found(), why);
                assert_eq!(gate.get_step(), GateStep::None);
            }

            // An invite: used by someone else at the last moment, and then not.
            xove.enter("https://xove.app/i/1NV1-TE00").await;
            until("the card", || there(window, "Ana invited you to this room.")).await;
            USED.store(true, SeqCst);
            press(window, "Open room").await;
            until("the no", || there(window, "Someone already used this invite.")).await;
            assert_eq!(gate.get_step(), GateStep::Wrong);
            press(window, "Back to Home").await;
            assert_eq!(gate.get_step(), GateStep::None);
            USED.store(false, SeqCst);
            xove.enter("1NV1TE00").await;
            // Home's cards have the same button.
            until("the card", || there(window, "Ana invited you to this room.")).await;
            press(window, "Open room").await;
            until("it's used", || NewRoom::get(window).get_made() == "MOVIES").await;
            assert!(gate.get_busy(), "nothing to press meanwhile");
            assert_eq!(window.get_open(), "", "not in the list yet");
            xove.now(|now| now.rooms.push(room("MOVIES")));
            assert_eq!(
                (window.get_open(), gate.get_step()),
                ("MOVIES".into(), GateStep::None)
            );
            xove.sent();

            // A room's link: asked, declined, and let in.
            xove.enter("GAMES000").await;
            assert_eq!((window.get_open(), gate.get_step()), ("".into(), GateStep::Door));
            until("the card", || there(window, "Message (optional)")).await;
            gate.set_message(" Hi, it's Hugo ".into());
            press(window, "Ask to join").await;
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
            until("when I can ask again", || gate.get_again().contains("days")).await;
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

    /// Answers that come when something has changed. Run by `made_up`, with the window alive.
    pub fn a_late_answer_changes_nothing_that_is_not_its_own() {
        static WAITS: AtomicBool = AtomicBool::new(false);
        static ASKED: AtomicBool = AtomicBool::new(false);
        static OFFLINE: AtomicBool = AtomicBool::new(false);
        let xove = Xove::new(vec![room("HOME")], |what| {
            while WAITS.load(SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            match what {
                "GET /api/invites/1NV1TE00" => Answer::ok(
                    r#"{"name":"Movies","picture":null,"by":"Ana","endsAt":"2027-01-01T00:00:00Z","room":null}"#,
                ),
                "POST /api/invites/1NV1TE00/use" => {
                    Answer::ok(r#"{"code":"MOVIES","name":"Movies","picture":null}"#)
                }
                "GET /api/doors/GAMES000" => Answer::ok(format!(
                    r#"{{"name":"Games","picture":null,"room":null,"waiting":{},"again":null}}"#,
                    ASKED.load(SeqCst)
                )),
                "POST /api/doors/GAMES000/ask" if OFFLINE.load(SeqCst) => Answer::no(503),
                "POST /api/doors/GAMES000/ask" => {
                    ASKED.store(true, SeqCst);
                    Answer {
                        status: 409,
                        body: r#"{"detail":"You already asked. Someone will answer."}"#.into(),
                    }
                }
                _ => Answer::no(404),
            }
        });
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);
            let person = |code: &str| {
                serde_json::from_value(serde_json::json!({
                    "code": code, "name": code, "picture": null, "status": "MEMBER",
                }))
                .unwrap()
            };
            xove.now(|now| now.me = person("ANA"));

            // Written over while it's looked up: the dialog is free again, and nothing opens.
            window.invoke_ask_for_code();
            gate.set_written("1NV1TE00".into());
            WAITS.store(true, SeqCst);
            press(window, "Continue").await;
            gate.set_written("1NV1TE0".into());
            WAITS.store(false, SeqCst);
            until("it's free", || !gate.get_looking()).await;
            assert_eq!(gate.get_step(), GateStep::None);
            press(window, "Cancel").await;
            until("it closed", || !there(window, "Room code")).await;

            // I'm in another room by the time I'm let in: I stay there.
            xove.enter("1NV1TE00").await;
            until("the card", || there(window, "Ana invited you to this room.")).await;
            WAITS.store(true, SeqCst);
            press(window, "Open room").await;
            window.invoke_go("HOME".into(), SettingsPage::None);
            WAITS.store(false, SeqCst);
            until("it's said", || xove.toast() == "You can now enter Movies.").await;
            xove.now(|now| now.rooms.push(room("MOVIES")));
            assert_eq!(window.get_open(), "HOME");

            // A failure goes with the next try, and one that got there the first time is no mistake.
            xove.enter("GAMES000").await;
            until("the card", || there(window, "Message (optional)")).await;
            gate.set_message("a".repeat(501).into());
            press(window, "Ask to join").await;
            assert_eq!(gate.get_failed(), rules::MESSAGE_LONG);
            gate.set_message("Hi".into());
            OFFLINE.store(true, SeqCst);
            press(window, "Ask to join").await;
            until("it failed", || !gate.get_busy() && gate.get_failed() == NOT_DONE).await;
            OFFLINE.store(false, SeqCst);
            press(window, "Ask to join").await;
            until("it's asked", || gate.get_step() == GateStep::Waiting).await;
            assert_eq!(gate.get_failed(), "");

            // Nothing of mine is left for whoever signs in after me.
            xove.now(|now| *now = Now::default());
            until("it's empty", || gate.get_step() == GateStep::None).await;
            assert_eq!((gate.get_code(), gate.get_message()), ("".into(), "".into()));
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }

    /// Links, for whoever is signed in and whoever isn't yet. Run by `made_up`, with the window alive.
    pub fn a_link_shows_its_room_and_waits_for_a_press() {
        static OFFLINE: AtomicBool = AtomicBool::new(false);
        static REMOVED: AtomicBool = AtomicBool::new(false);
        let xove = Xove::new(vec![], |what| match what {
            _ if OFFLINE.load(SeqCst) => Answer::no(503),
            "GET /api/invites/1NV1TE00" => Answer::ok(
                r#"{"name":"Movies","picture":null,"by":"Ana","endsAt":"2027-01-01T00:00:00Z","room":null}"#,
            ),
            // A room's link never spends a try at an invite.
            "GET /api/invites/H0ME0000" => Answer::no(429),
            "GET /api/doors/H0ME0000" => Answer::ok(
                r#"{"name":"Home room","picture":null,"room":"H0ME0000","waiting":false,"again":null}"#,
            ),
            "GET /api/doors/0THER000" if REMOVED.load(SeqCst) => {
                Answer::ok(r#"{"name":"Other","picture":null,"room":null,"waiting":false,"again":null}"#)
            }
            "GET /api/doors/0THER000" => Answer::ok(
                r#"{"name":"Other","picture":null,"room":"0THER000","waiting":false,"again":null}"#,
            ),
            "GET /api/doors/BUSY0000" => Answer::no(429),
            "GET /api/invites/0LD00000" => Answer {
                status: 410,
                body: r#"{"detail":"This invite has ended."}"#.into(),
            },
            _ => Answer::no(404),
        });
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);
            let joining = crate::Joining::get(window);
            let person = |code: &str, status: &str| {
                serde_json::from_value(serde_json::json!({
                    "code": code, "name": code, "picture": null, "status": status, "email": code,
                }))
                .unwrap()
            };

            // Signed out: it waits, and only the last one counts.
            xove.now(|now| {
                *now = Now {
                    link: Link::SignedOut,
                    ..Now::default()
                }
            });
            gate.invoke_sent("0LD00000".into(), true);
            gate.invoke_sent("1NV1TE00".into(), true);
            made_up::pause().await;
            assert!(gate.get_step() == GateStep::None && xove.sent().is_empty());

            // Not a member yet: it's in their request.
            xove.now(|now| {
                *now = Now {
                    link: Link::Live,
                    me: person("NEW", "NONE"),
                    ..Now::default()
                };
            });
            until("their request has it", || joining.get_invite() == "1NV1TE00").await;
            assert_eq!(joining.get_whose(), "NEW");

            // It was the wrong account. The other one's card, once, and nothing goes in by itself.
            xove.now(|now| {
                now.me = person("ANA", "MEMBER");
                now.rooms = vec![room("H0ME0000")];
            });
            until("the card", || gate.get_step() == GateStep::Invite).await;
            press(window, "Back to Home").await;
            xove.now(|now| now.rooms.push(room("OTHER")));
            made_up::pause().await;
            assert_eq!(gate.get_step(), GateStep::None, "once");

            // Also a room I'm in waits for a press.
            gate.invoke_sent("H0ME0000".into(), false);
            until("the card", || there(window, "You are a member of this room.")).await;
            assert_eq!(window.get_open(), "");
            press(window, "Open room").await;
            until("I'm in", || window.get_open() == "H0ME0000").await;
            assert!(xove.sent().is_empty(), "nothing was used or asked");

            // Removed while the card shows: nothing waits to open by itself.
            gate.invoke_sent("0THER000".into(), false);
            until("the card", || gate.get_step() == GateStep::Mine).await;
            REMOVED.store(true, SeqCst);
            press(window, "Open room").await;
            until("where I stand", || gate.get_step() == GateStep::Door).await;
            assert_eq!(crate::NewRoom::get(window).get_made(), "");

            // What isn't saved keeps me where I am, and nothing of the card is left behind.
            window.invoke_go("H0ME0000".into(), SettingsPage::None);
            window.invoke_go("H0ME0000".into(), SettingsPage::General);
            RoomSettings::get(window).set_name("Not saved".into());
            gate.invoke_sent("0LD00000".into(), true);
            until("it asks", || there(window, "Leave without saving?")).await;
            assert_eq!(gate.get_step(), GateStep::None);
            press(window, "Cancel").await;
            made_up::pause().await;
            assert_eq!(
                (window.get_open(), gate.get_step()),
                ("H0ME0000".into(), GateStep::None)
            );
            let settings = RoomSettings::get(window);
            settings.set_name(settings.get_saved_name());

            // A press on its way when another link comes, which can't be looked up: the first is still said.
            gate.invoke_sent("1NV1TE00".into(), true);
            until("the card", || gate.get_step() == GateStep::Invite).await;
            press(window, "Open room").await;
            gate.invoke_sent("BUSY0000".into(), false);
            until("both were answered", || {
                !gate.get_busy() && gate.get_not_found() == join::TOO_MANY
            })
            .await;
            window.invoke_close_code();
            // While it fades it's still there, and takes no presses.
            until("it closed", || !there(window, "Room code")).await;

            // From a room, one that can't be used says why. Without the API, it can be tried again.
            gate.invoke_sent("0LD00000".into(), true);
            until("the no", || there(window, "This invite has ended.")).await;
            assert_eq!((window.get_open(), gate.get_step()), ("".into(), GateStep::Wrong));
            OFFLINE.store(true, SeqCst);
            gate.invoke_sent("1NV1TE00".into(), true);
            // The dialog from before can still be on its way out.
            until("the dialog, about this one", || {
                there(window, "Continue") && gate.get_written() == "1NV1TE00"
            })
            .await;
            assert_eq!(gate.get_not_found(), NOT_DONE);
            OFFLINE.store(false, SeqCst);
            press(window, "Continue").await;
            until("the card", || gate.get_step() == GateStep::Invite).await;
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }

    /// Run by `made_up`, with the window alive.
    pub fn whoever_asks_is_answered_from_home() {
        static ANSWERED: AtomicBool = AtomicBool::new(false);
        const LEO: &str =
            r#"{"code":"LEO","name":"Leo","picture":null,"message":null,"at":"2026-12-28T10:00:00Z"}"#;
        const LIA: &str =
            r#"{"code":"LIA","name":"Lia","picture":null,"message":null,"at":"2026-12-27T10:00:00Z"}"#;
        let waited_at = |code: &str| MyRoom {
            role: Role::Owner,
            asks: 1,
            ..room(code)
        };
        let xove = Xove::new(
            vec![waited_at("SOFA0000"), waited_at("GAMES000")],
            |what| match what {
                "GET /api/rooms/SOFA0000/asks" if ANSWERED.load(SeqCst) => Answer::ok("[]"),
                "GET /api/rooms/SOFA0000/asks" => Answer::ok(format!("[{LEO}]")),
                "GET /api/rooms/GAMES000/asks" => Answer::ok(format!("[{LIA}]")),
                "POST /api/rooms/SOFA0000/asks/LEO/let-in" => {
                    ANSWERED.store(true, SeqCst);
                    Answer::ok("[]")
                }
                "POST /api/rooms/GAMES000/asks/LIA/turn-away" => Answer {
                    status: 409,
                    body: r#"{"detail":"Someone already answered."}"#.into(),
                },
                _ => Answer::no(404),
            },
        );
        let test = async move {
            let window = &xove.window;
            let names = || -> Vec<String> {
                let asks = window.get_home_asks();
                asks.iter().map(|ask| ask.name.into()).collect()
            };
            // Whoever waits for longer is first, whatever the room.
            until("both", || names() == ["Lia", "Leo"]).await;
            assert!(there(window, "Leo asks to join SOFA0000"));
            // While a room takes nobody new, who waits at it can only be declined.
            let shut = || -> Vec<bool> { window.get_home_asks().iter().map(|ask| ask.shut).collect() };
            xove.now(|now| {
                now.rooms[0].restriction = Some(crate::restricted::tests::kept("people", None, None));
            });
            until("only hers can be let in", || shut() == [false, true]).await;
            xove.now(|now| now.rooms[0].restriction = None);
            until("both again", || shut() == [false, false]).await;

            // Two presses are one answer, and nobody else moves.
            window.invoke_let_in("SOFA0000/LEO".into());
            window.invoke_let_in("SOFA0000/LEO".into());
            until("one is left", || names() == ["Lia"]).await;
            let sent = xove.sent();
            assert_eq!(sent.len(), 1, "{sent:?}");
            assert_eq!(sent[0].0, "POST /api/rooms/SOFA0000/asks/LEO/let-in");

            // One that fails is said, and whoever waits still does.
            window.invoke_decline("GAMES000/LIA".into());
            until("the no", || xove.toast() == "Someone already answered.").await;
            assert_eq!(names(), ["Lia"]);

            // A room that isn't mine any more has nobody for me to answer.
            xove.now(|now| {
                now.rooms.pop();
            });
            until("nobody", || names().is_empty()).await;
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
            // It really is: pasted where a code goes, it's a whole code.
            window.invoke_ask_for_code();
            until("the dialog", || there(window, "Room code")).await;
            let (key, v) = (slint::platform::Key::Control, "v");
            let text: slint::SharedString = key.into();
            for event in [
                slint::platform::WindowEvent::KeyPressed { text: text.clone() },
                slint::platform::WindowEvent::KeyPressed { text: v.into() },
                slint::platform::WindowEvent::KeyReleased { text: v.into() },
                slint::platform::WindowEvent::KeyReleased { text },
            ] {
                window.window().dispatch_event(event);
            }
            until("it's pasted", || Gate::get(window).get_written() == "K7Q2PX9M").await;
            press(window, "Cancel").await;
            until("it closed", || !there(window, "Room code")).await;
            press(window, "SOFA0000, room menu").await;
            press(window, "Invite people").await;
            press(window, "Manage invites").await;

            // The page, among the others that a Moderator has.
            until("the lists", || screen.get_asks().row_count() == 1).await;
            assert_eq!(RoomSettings::get(window).get_page(), SettingsPage::Invites);
            assert!(there(window, "General") && there(window, "Bans and time-outs"));
            let unused: Vec<_> = screen.get_unused().iter().collect();
            assert_eq!(unused.len(), 2);
            assert!(unused[0].link.ends_with("/i/K7Q2-PX9M") && unused[0].code == "K7Q2-PX9M");
            assert!(unused[1].link.is_empty(), "someone else's can't be copied");
            assert_eq!(screen.get_used().row_data(0).unwrap().used_by, "Rui");
            assert!(screen.get_room_link().ends_with("/r/SOFA-0000"));

            // A no is said; a yes takes them off the list.
            screen.invoke_revoke("2".into());
            until("the no", || xove.toast() == "Someone already used this invite.").await;
            press(
                window,
                &format!("Let in {}", screen.get_asks().row_data(0).unwrap().name),
            )
            .await;
            until("nobody waits", || screen.get_asks().row_count() == 0).await;
            ANSWERED.store(false, SeqCst);

            // Someone else asks: it's said, and the list has them.
            crate::Toasts::get(window).invoke_dismiss();
            xove.now(|now| now.rooms[0].asks = 2);
            xove.told(Tell::Asked {
                room: "SOFA0000".into(),
                name: "Sofá".into(),
                who: "Leo".into(),
                code: "LEO00000".into(),
            });
            until("the toast", || xove.toast() == "Leo asks to join Sofá.").await;
            until("the list", || screen.get_asks().row_count() == 1).await;

            // A room that goes is said, unless it's me who asked for it.
            xove.now(|now| now.rooms.push(room("GAMES000")));
            xove.now(|now| {
                *now = std::mem::take(now).after(Event::RoomGone {
                    code: "GAMES000".into(),
                    banned: None,
                    by_admin: false,
                })
            });
            until("it's said", || xove.toast() == "You are no longer in GAMES000.").await;
            crate::Toasts::get(window).invoke_dismiss();
            until("no toast", || xove.toast().is_empty()).await;
            xove.now(|now| now.rooms.push(room("GAMES000")));
            RoomSettings::get(window).set_leaving("GAMES000".into());
            xove.now(|now| {
                *now = std::mem::take(now).after(Event::RoomGone {
                    code: "GAMES000".into(),
                    banned: None,
                    by_admin: false,
                })
            });
            until("I left it", || RoomSettings::get(window).get_leaving().is_empty()).await;
            assert_eq!(xove.toast(), "");

            // How many wait shows on the room's menu, and beside Invites.
            assert!(there(window, "2"));
            window.invoke_go("SOFA0000".into(), SettingsPage::None);
            press(window, "SOFA0000, room menu").await;
            until("the count", || {
                let mut rows = ElementHandle::find_by_accessible_label(window, "Room settings");
                rows.any(|row| {
                    row.accessible_description()
                        .is_some_and(|says| says == "2 waiting")
                })
            })
            .await;
            press(window, "Room settings").await;
            until("the page", || {
                RoomSettings::get(window).get_page() == SettingsPage::General
            })
            .await;
            press(window, "Invites").await;
            until("the invites", || there(window, "Create invite")).await;

            // Nothing of this room is left for another.
            window.invoke_go("OTHER".into(), SettingsPage::None);
            window.invoke_go("OTHER".into(), SettingsPage::Invites);
            assert_eq!((screen.get_asks().row_count(), screen.get_link()), (0, "".into()));
            assert!(!there(window, "No one is waiting."), "it is not known yet");
            until("it says so", || !screen.get_not_read().is_empty()).await;
            let _ = slint::quit_event_loop();
        };
        made_up::run(test);
    }

    /// Run by `made_up`, with the window alive.
    pub fn what_was_done_to_me_is_said_where_i_am() {
        use crate::room::tests::now as room_of;
        use xove_core::room::Kind;
        let xove = Xove::new(vec![room("SOFA0000"), room("GAMES000")], |_| Answer::no(404));
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);
            let banned = |code: &str, why: Option<&str>| {
                let gone = Event::RoomGone {
                    code: code.into(),
                    banned: Some(Banned {
                        reason: why.map(str::to_owned),
                    }),
                    by_admin: false,
                };
                xove.now(|now| *now = std::mem::take(now).after(gone));
            };
            xove.now(|now| now.me = room_of("", &[]).me);
            // Somewhere else, the page stays.
            window.invoke_go("SOFA0000".into(), SettingsPage::None);
            banned("GAMES000", Some("Ads"));
            let says = "You are banned from GAMES000. Reason: Ads";
            until("it's said", || xove.toast() == says).await;
            assert_eq!(window.get_open(), "SOFA0000");
            crate::Toasts::get(window).invoke_dismiss();
            until("no toast", || xove.toast().is_empty()).await;
            banned("SOFA0000", None);
            until("the card", || there(window, "You are banned from SOFA0000")).await;
            assert!(window.get_open().is_empty() && gate.get_why().is_empty());
            assert_eq!(xove.toast(), "", "the card says it");
            press(window, "Back to Home").await;
            until("Home", || gate.get_step() == GateStep::None).await;

            let role = |was, now| Tell::Role {
                room: "MOVIES00".into(),
                name: "Movies".into(),
                was,
                now,
            };
            let out = |by_admin| Tell::Disconnected {
                room: "MOVIES00".into(),
                by_admin,
            };
            let (owner, moderator, member) = (Role::Owner, Role::Moderator, Role::Member);
            let ended = |what, by_admin| Tell::Silenced { what, by_admin };
            for (what, says) in [
                (
                    ended(Silenced::Microphone, false),
                    "A moderator turned off your microphone",
                ),
                (ended(Silenced::Sound, false), "A moderator muted your stream"),
                (
                    ended(Silenced::Stream(Kind::Screen), false),
                    "A moderator stopped your stream",
                ),
                (
                    ended(Silenced::Stream(Kind::Camera), true),
                    "A Xovê admin stopped your stream",
                ),
                (out(false), "A moderator disconnected you"),
                (out(true), "A Xovê admin disconnected you"),
                (role(member, moderator), "You are now a moderator of Movies"),
                (role(moderator, member), "You are no longer a moderator of Movies"),
                (role(moderator, owner), "You are now the owner of Movies"),
                (role(owner, moderator), "You are no longer the owner of Movies"),
            ] {
                xove.told(what);
                until(says, || xove.toast() == says).await;
                crate::Toasts::get(window).invoke_dismiss();
                until("no toast", || xove.toast().is_empty()).await;
            }
            // I gave it away here.
            let settings = RoomSettings::get(window);
            settings.set_handed_over("MOVIES00".into());
            xove.told(role(owner, moderator));
            until("I know", || settings.get_handed_over().is_empty()).await;
            assert_eq!(xove.toast(), "");
        };
        made_up::run(test);
    }

    /// Run by `made_up`, with the window alive.
    pub fn a_restricted_room_lets_nobody_in_and_never_says_why() {
        static KEPT: AtomicBool = AtomicBool::new(true);
        let now = Timestamp::now().as_second();
        let soon = Timestamp::from_second(now + 3 * 86400).unwrap();
        let door = move |kind: &str, name: &str| {
            let kept = if KEPT.load(SeqCst) {
                format!(r#"{{"kind":"{kind}","until":"{soon}","reason":"A stolen film"}}"#)
            } else {
                "null".into()
            };
            Answer::ok(format!(
                r#"{{"name":"{name}","picture":null,"room":null,"waiting":false,"again":null,"restriction":{kept}}}"#
            ))
        };
        let xove = Xove::new(vec![], move |what| match what {
            "GET /api/doors/GAMES000" => door("people", "Games"),
            "GET /api/doors/M0V1ES00" => door("closed", "Movies"),
            "GET /api/doors/BAND0000" => door("sharing", "Band"),
            _ => Answer::no(404),
        });
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);
            xove.enter("GAMES000").await;
            until("the card", || there(window, "Games isn't taking new people")).await;
            assert!(gate.get_why().starts_with("Until "), "{}", gate.get_why());
            assert!(!gate.get_why().contains("film"), "why is for its members");
            assert!(!there(window, "Ask to join"));
            press(window, "Back to Home").await;
            until("Home", || gate.get_step() == GateStep::None).await;
            xove.enter("M0V1ES00").await;
            until("the card", || there(window, "Movies is closed")).await;
            // It takes people again, and is looked at again.
            KEPT.store(false, SeqCst);
            window.set_in_use(false);
            pause().await;
            assert_eq!(gate.get_step(), GateStep::Restricted);
            window.set_in_use(true);
            until("its door", || gate.get_step() == GateStep::Door).await;
            window.invoke_go_to_gate(GateStep::None);
            until("Home", || gate.get_step() == GateStep::None).await;
            // Only what's done in it is restricted.
            KEPT.store(true, SeqCst);
            xove.enter("BAND0000").await;
            until("its door", || gate.get_step() == GateStep::Door).await;
            // Restricted while its door showed.
            gate.set_code("GAMES000".into());
            press(window, "Ask to join").await;
            until("the card", || gate.get_step() == GateStep::Restricted).await;
        };
        made_up::run(test);
    }

    /// Run by `made_up`, with the window alive.
    pub fn what_an_admin_did_to_a_room_is_said_and_never_twice() {
        use crate::restricted::tests::kept;
        let xove = Xove::new(vec![room("SOFA0000"), room("GAMES000")], |what| match what {
            "GET /api/rooms/MOVIES00/members" => Answer::ok(
                r#"[{"code":"LEO","name":"Leo","picture":null,"role":"OWNER","since":"2026-10-01T10:00:00Z"}]"#,
            ),
            _ => Answer::no(404),
        });
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);
            xove.now(|now| now.me = crate::room::tests::now("", &[]).me);
            let says = async |what: Tell, says: &str| {
                xove.told(what);
                until(says, || xove.toast() == says).await;
                crate::Toasts::get(window).invoke_dismiss();
                until("no toast", || xove.toast().is_empty()).await;
            };
            let (room, name) = (Code::from("MOVIES00"), "Movies".to_owned());
            let restricted = || Tell::Restricted {
                room: room.clone(),
                name: name.clone(),
                restriction: kept("closed", None, Some("A film")),
            };
            let lifted = |kind| Tell::Lifted {
                room: room.clone(),
                name: name.clone(),
                was: kept(kind, None, None),
            };
            let handed = |was, now| Tell::HandedOver {
                room: room.clone(),
                name: name.clone(),
                was,
                now,
            };
            says(restricted(), "A Xovê admin restricted Movies").await;
            says(lifted("sharing"), "Movies can share again").await;
            says(lifted("people"), "Movies takes new people again").await;
            says(lifted("closed"), "Movies is open again").await;
            let (owner, member) = (Role::Owner, Role::Member);
            says(
                handed(member, member),
                "A Xovê admin made Leo the owner of Movies",
            )
            .await;
            let gone = "A Xovê admin transferred Movies to Leo. You are now a member";
            says(handed(owner, member), gone).await;
            says(handed(member, owner), "A Xovê admin made you the owner of Movies").await;
            // I did it from here, and was told so then.
            let admin = Admin::get(window);
            admin.set_by_me("MOVIES00".into());
            xove.told(restricted());
            until("I know", || admin.get_by_me().is_empty()).await;
            assert_eq!(xove.toast(), "");

            let deleted = |code: &str| {
                let gone = Event::RoomGone {
                    code: code.into(),
                    banned: None,
                    by_admin: true,
                };
                xove.now(|now| *now = std::mem::take(now).after(gone));
            };
            window.invoke_go("SOFA0000".into(), SettingsPage::None);
            deleted("GAMES000");
            until("it's said", || xove.toast() == "A Xovê admin deleted GAMES000").await;
            assert_eq!(window.get_open(), "SOFA0000");
            crate::Toasts::get(window).invoke_dismiss();
            until("no toast", || xove.toast().is_empty()).await;
            deleted("SOFA0000");
            until("the card", || there(window, "SOFA0000 was deleted")).await;
            assert!(there(window, "By a Xovê admin") && window.get_open().is_empty());
            assert_eq!(xove.toast(), "", "the card says it");
            press(window, "Back to Home").await;
            until("Home", || gate.get_step() == GateStep::None).await;
        };
        made_up::run(test);
    }

    /// Run by `made_up`, with the window alive.
    pub fn bans_from_while_xove_was_closed_are_said_one_at_a_time_and_once() {
        static CUT: AtomicBool = AtomicBool::new(true);
        let xove = Xove::new(vec![], |what| match what {
            "PUT /api/me/bans/OLD00000/shown" if CUT.load(SeqCst) => Answer::no(503),
            what if what.starts_with("PUT") => Answer::no(204),
            _ => Answer::no(404),
        });
        let test = async move {
            let window = &xove.window;
            let gate = Gate::get(window);
            let missed = |code: &str, name: &str, why: Option<&str>| {
                Tell::BannedBefore(
                    serde_json::from_value(serde_json::json!({
                        "code": code, "room": { "name": name, "picture": null }, "reason": why,
                    }))
                    .unwrap(),
                )
            };
            xove.now(|now| {
                now.loaded = true;
                now.me = crate::room::tests::now("", &[]).me;
                for what in [
                    missed("OLD00000", "Old", Some("Ads")),
                    missed("GAMES000", "Games", None),
                ] {
                    *now = std::mem::take(now).after(Event::Tell(what));
                }
            });
            until("the first", || there(window, "You are banned from Old")).await;
            assert_eq!(gate.get_why(), "Reason: Ads");
            let tried = || xove.changes.lock().unwrap().len();
            until("it's told", || tried() == 1).await;
            press(window, "Back to Home").await;
            until("the second", || there(window, "You are banned from Games")).await;
            until("it's told", || tried() == 2).await;
            press(window, "Back to Home").await;
            until("Home", || gate.get_step() == GateStep::None).await;
            pause().await;
            assert_eq!(gate.get_step(), GateStep::None, "and that's all");
            // The first wasn't heard: it's told again once Xovê is back.
            CUT.store(false, SeqCst);
            xove.sent();
            xove.now(|now| now.link = Link::Cut);
            pause().await;
            xove.now(|now| now.link = Link::Live);
            until("again", || tried() == 1).await;
            assert_eq!(xove.sent()[0].0, "PUT /api/me/bans/OLD00000/shown");
        };
        made_up::run(test);
    }
}
