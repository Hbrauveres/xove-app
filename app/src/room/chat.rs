//! What people write in the room I'm in: from the core to the window, and back. It's only ever in memory, and no words
//! of it are in a log.
mod emojis;
mod ink;

use super::{Inside, window_shows_a_room};
use crate::{
    AppWindow, Chat as Shown, ChatReaction, ChatRow, Strike, TypingLights, Watching, browser, clock,
    person::initials,
    pictures::Pictures,
    rows::{arrange, arrange_by},
};
use slint::{
    Color, ComponentHandle, Global, Image, Model, ModelRc, SharedString, StyledText, Timer, TimerMode,
    VecModel, Weak,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    Url,
    api::Api,
    chat::{Chat, Message, Sending, Who, same_emoji},
    live::Core,
    now::Now,
    room::Code,
    rooms::{Member, Role},
    rules,
    written::{links, only_emojis},
};
use xove_design::ToastLine;

/// How many of them are drawn at first, and how many more each time I get near the oldest.
const PAGE: usize = 60;
const SECOND: Duration = Duration::from_secs(1);
/// What moves when it opens: the streams, and then the chat. Hiding, it goes first. A little longer than each takes.
const ROOM: Duration = Duration::from_millis(520);
const COMES: Duration = Duration::from_millis(1020);
const ROOM_AFTER: Duration = Duration::from_millis(340);
const GOES: Duration = Duration::from_millis(860);
const NO_BROWSER: &str = "The browser could not be opened.";

/// What it follows: who I am and where, and what's written there.
pub struct Hears {
    pub now: watch::Receiver<Now>,
    pub chat: watch::Receiver<Chat>,
}

impl Hears {
    pub fn of(core: &Core) -> Self {
        Self {
            now: core.now(),
            chat: core.chat(),
        }
    }
}

/// Everything here is on the window's thread.
#[derive(Clone)]
pub struct Desk(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    work: Handle,
    api: Api,
    core: Core,
    now: watch::Receiver<Now>,
    chat: watch::Receiver<Chat>,
    inside: Inside,
    toasts: ToastLine,
    rows: Rc<VecModel<ChatRow>>,
    state: RefCell<State>,
    /// Until one that was written too fast may go again.
    seconds: Timer,
    moves: Timer,
    later: mpsc::UnboundedSender<Later>,
}

#[derive(Default)]
struct State {
    room: Option<Code>,
    /// How many of the last ones are drawn.
    drawn: usize,
    /// The newest one there was: of this room, and when its page was last opened. Those after it arrive.
    newest: u64,
    settled: u64,
    unread: i32,
    answering: Option<u64>,
    /// The same list each time, so a reaction that stays keeps its place.
    reactions: HashMap<u64, Rc<VecModel<ChatReaction>>>,
    /// Of whoever wrote and isn't in the room any more.
    pictures: Pictures,
    inks: HashMap<String, Color>,
    members: Vec<Member>,
    /// The room they were asked of, and the news of them it was asked after.
    members_of: Option<(Code, u32)>,
    used: Vec<String>,
}

pub fn connect(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    core: &Core,
    hears: Hears,
    inside: &Inside,
    toasts: &ToastLine,
) {
    let (desk, mut later) = Desk::new(window, work, api, core, hears, inside, toasts);
    xove_design::typing_lights!(window, xove_design::Strikes::default());
    let following = async move {
        let mut news = desk.0.chat.clone();
        loop {
            desk.draw();
            tokio::select! {
                changed = news.changed() => if changed.is_err() { return },
                Some(one) = later.recv() => desk.hears(one),
            }
        }
    };
    slint::spawn_local(following).expect("the window's thread is this one");
}

/// What comes from other threads.
pub(crate) enum Later {
    Face(crate::pictures::Read),
    Members(Code, Vec<Member>),
    /// Why something wasn't done.
    Says(&'static str),
}
impl Desk {
    fn new(
        window: &AppWindow,
        work: &Handle,
        api: &Api,
        core: &Core,
        hears: Hears,
        inside: &Inside,
        toasts: &ToastLine,
    ) -> (Self, mpsc::UnboundedReceiver<Later>) {
        let (later, comes) = mpsc::unbounded_channel();
        let desk = Desk(Rc::new(Inner {
            window: window.as_weak(),
            work: work.clone(),
            api: api.clone(),
            core: core.clone(),
            now: hears.now,
            chat: hears.chat,
            inside: inside.clone(),
            toasts: toasts.clone(),
            rows: Rc::default(),
            state: RefCell::default(),
            seconds: Timer::default(),
            moves: Timer::default(),
            later,
        }));
        Shown::get(window).set_rows(ModelRc::from(desk.0.rows.clone()));
        desk.listen(window);
        *inside.0.chat.borrow_mut() = Some(desk.clone());
        (desk, comes)
    }

    fn hears(&self, one: Later) {
        let mut state = self.0.state.borrow_mut();
        match one {
            Later::Face(one) => state.pictures.came(one),
            Later::Members(room, members) if state.room.as_ref() == Some(&room) => state.members = members,
            Later::Members(..) => {}
            Later::Says(words) => self.0.toasts.bad(words),
        }
    }

    fn when<A, B: Default>(
        &self,
        then: impl Fn(&Self, &AppWindow, A) -> B + 'static,
    ) -> impl Fn(A) -> B + 'static {
        let desk = self.clone();
        move |with| {
            desk.0
                .window
                .upgrade()
                .map_or_else(B::default, |window| then(&desk, &window, with))
        }
    }

    fn listen(&self, window: &AppWindow) {
        let shown = Shown::get(window);
        shown.on_set_open(self.when(|desk, window, open| desk.set_open(window, open)));
        let typed = self.when(|desk, window, ()| desk.typed(window));
        shown.on_typed(move || typed(()));
        let send = self.when(|desk, window, ()| desk.send(window));
        shown.on_send(move || send(()));
        shown.on_again(self.when(|desk, _, id: SharedString| {
            if let Some(number) = number(&id) {
                desk.0.core.say_again(number);
            }
        }));
        shown.on_drop(self.when(|desk, _, id: SharedString| {
            if let Some(number) = number(&id) {
                desk.0.core.unsay(number);
            }
        }));
        shown.on_answer(self.when(|desk, window, id: SharedString| {
            desk.0.state.borrow_mut().answering = number(&id);
            desk.draw();
            let shown = Shown::get(window);
            shown.set_writes(shown.get_writes() + 1);
        }));
        let stop = self.when(|desk, _, ()| {
            desk.0.state.borrow_mut().answering = None;
            desk.draw();
        });
        shown.on_stop_answering(move || stop(()));
        let react = self.when(|desk, window, (id, emoji): (SharedString, SharedString)| {
            if let Some(number) = number(&id) {
                desk.react(window, number, &emoji);
            }
        });
        shown.on_react(move |id, emoji| react((id, emoji)));
        shown.on_delete(self.when(|desk, window, id: SharedString| {
            if let Some(number) = number(&id) {
                desk.delete(window, number);
            }
        }));
        shown.on_go_to_answered(self.when(|desk, window, id: SharedString| {
            if let Some(number) = number(&id) {
                desk.go_to_answered(window, number);
            }
        }));
        let older = self.when(|desk, window, ()| {
            let shown = Shown::get(window);
            if shown.get_has_older() {
                desk.0.state.borrow_mut().drawn += PAGE;
                shown.set_older_came(shown.get_older_came() + 1);
                desk.draw();
            }
        });
        shown.on_older(move || older(()));
        shown.on_follow(self.when(|desk, _, link: SharedString| {
            let tell = desk.0.later.clone();
            if let Ok(address) = Url::parse(&link) {
                browser::open(&address, move |_| drop(tell.send(Later::Says(NO_BROWSER))));
            }
        }));
        let copied = self.when(|desk, _, ()| desk.0.toasts.good("Copied"));
        shown.on_copied(move || copied(()));
        shown.on_reads(self.when(|desk, window, newest: bool| {
            if newest {
                desk.0.state.borrow_mut().unread = 0;
                Shown::get(window).set_unread(0);
            }
        }));
        let comes = self.when(|desk, window, ()| {
            {
                let mut state = desk.0.state.borrow_mut();
                // They were there already: none of them arrives.
                state.settled = state.newest;
                state.drawn = PAGE;
            }
            let shown = Shown::get(window);
            shown.set_follows(true);
            shown.set_keyed(SharedString::new());
            desk.draw();
            shown.set_begins(shown.get_begins() + 1);
        });
        shown.on_comes(move || comes(()));
        let back = self.when(|desk, _, ()| {
            // They came while nobody could see it: none of them arrives now.
            let newest = newest(&desk.0.chat.borrow());
            desk.0.state.borrow_mut().settled = newest;
            desk.draw();
        });
        shown.on_comes_back(move || back(()));
        let put = self.when(|desk, window, (from, to, emoji): (i32, i32, SharedString)| {
            let shown = Shown::get(window);
            let (text, caret) = put(&shown.get_text(), from, to, &emoji);
            shown.set_text(text.into());
            emojis::used(&mut desk.0.state.borrow_mut().used, &emoji);
            desk.typed(window);
            caret
        });
        shown.on_put(move |from, to, emoji| put((from, to, emoji)));
        shown.on_search(self.when(|desk, window, words: SharedString| {
            let found = emojis::shown(&words, &desk.0.state.borrow().used);
            let shown = Shown::get(window);
            shown.set_emojis(ModelRc::new(VecModel::from(found.cells)));
            shown.set_emoji_parts(ModelRc::new(VecModel::from(found.parts)));
            shown.set_emoji_rows(found.rows as i32);
        }));
        let window = self.0.window.clone();
        shown.on_beside(move |at, across, down| {
            let Some(window) = window.upgrade() else { return -1 };
            let cells: Vec<_> = Shown::get(&window).get_emojis().iter().collect();
            emojis::beside(&cells, at, across, down)
        });
    }

    /// Something else of the room changed: who I am in it, a face, or a page.
    pub fn news(&self) {
        self.draw();
    }

    fn set_open(&self, window: &AppWindow, open: bool) {
        let shown = Shown::get(window);
        if shown.get_open() == open {
            return;
        }
        let (after, all) = if open {
            (Duration::ZERO, COMES)
        } else {
            (ROOM_AFTER, GOES)
        };
        if self.0.inside.glide_for_chat(window, after, ROOM) {
            shown.set_moves(true);
            let weak = window.as_weak();
            self.0.moves.start(TimerMode::SingleShot, all, move || {
                if let Some(window) = weak.upgrade() {
                    Shown::get(&window).set_moves(false);
                }
            });
        }
        shown.set_open(open);
        Watching::get(window).invoke_kept();
    }

    /// What's in the box is looked at, and the others hear that there's something or not.
    fn typed(&self, window: &AppWindow) {
        self.weigh(window);
        let some = !Shown::get(window).get_text().trim().is_empty();
        self.0.core.typed(some);
    }

    fn weigh(&self, window: &AppWindow) {
        let shown = Shown::get(window);
        let text = shown.get_text();
        shown.set_left(rules::CHAT_MAX as i32 - rules::seen(text.trim()) as i32);
        shown.set_ready(rules::chat(&text).is_ok());
    }

    fn send(&self, window: &AppWindow) {
        let shown = Shown::get(window);
        let text = shown.get_text();
        if text.trim().is_empty() {
            return;
        }
        let Some(room) = self.0.state.borrow().room.clone() else {
            return;
        };
        let answering = self.0.state.borrow().answering;
        match self.0.core.say(room, &text, answering) {
            Ok(()) => {
                shown.set_text(SharedString::new());
                self.weigh(window);
                self.0.state.borrow_mut().answering = None;
                shown.set_wrote(shown.get_wrote() + 1);
                self.draw();
            }
            Err(why) => self.0.toasts.bad(why),
        }
    }

    fn react(&self, window: &AppWindow, number: u64, emoji: &str) {
        let Some(me) = self.me() else { return };
        let (mine, at) = {
            let chat = self.0.chat.borrow();
            let Some(one) = chat.messages.iter().find(|one| one.number == number) else {
                return;
            };
            let all = one.reactions(&me);
            let at = all.iter().position(|one| same_emoji(&one.emoji, emoji));
            let has = |at: usize| all[at].people.iter().any(|one| one.code == me.code);
            (at.is_some_and(has), at.unwrap_or(all.len()))
        };
        let desk = self.clone();
        let asked = emoji.to_owned();
        let _ = slint::spawn_local(async move {
            if let Err(why) = desk.0.core.react(number, &asked, !mine).await {
                desk.0.toasts.bad(why);
            }
        });
        if !mine {
            emojis::used(&mut self.0.state.borrow_mut().used, emoji);
            let shown = Shown::get(window);
            shown.set_reacted(id(number));
            shown.set_reacted_at(at as i32);
            shown.set_reacted_turn(shown.get_reacted_turn() + 1);
        }
    }

    fn delete(&self, window: &AppWindow, number: u64) {
        Shown::get(window).set_deleting(true);
        let desk = self.clone();
        let _ = slint::spawn_local(async move {
            let answer = desk.0.core.delete(number).await;
            if let Some(window) = desk.0.window.upgrade() {
                let shown = Shown::get(&window);
                shown.set_deleting(false);
                shown.set_deleted(shown.get_deleted() + 1);
            }
            if let Err(why) = answer {
                desk.0.toasts.bad(why);
            }
        });
    }

    fn go_to_answered(&self, window: &AppWindow, number: u64) {
        let there = {
            let chat = self.0.chat.borrow();
            let one = chat.messages.iter().find(|one| one.number == number);
            let quoted = one.and_then(|one| one.answers.as_ref());
            quoted.and_then(|quoted| {
                let at = chat.messages.iter().position(|one| one.is_of(quoted))?;
                Some((chat.messages[at].number, chat.messages.len() - at))
            })
        };
        let Some((to, from_the_last)) = there else { return };
        let shown = Shown::get(window);
        let drawn = self.0.state.borrow().drawn;
        if from_the_last > drawn {
            self.0.state.borrow_mut().drawn = from_the_last + PAGE / 2;
            shown.set_older_came(shown.get_older_came() + 1);
            self.draw();
        }
        shown.set_goes_to(id(to));
    }

    fn me(&self) -> Option<Who> {
        self.0.now.borrow().me.as_ref().map(|me| Who {
            code: me.code.clone(),
            name: me.name.clone(),
        })
    }

    /// The newest of them are on the screen.
    fn is_read(&self, window: &AppWindow, room: &Code) -> bool {
        let shown = Shown::get(window);
        window_shows_a_room(window)
            && window.get_open() == room.as_str()
            && shown.get_open()
            && shown.get_follows()
            && !Watching::get(window).get_filled()
    }

    fn draw(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        // Closed to the tray, nothing is made for a window that isn't there. `comes_back` makes it all at once.
        if window.get_put_away() {
            self.0.seconds.stop();
            return;
        }
        let shown = Shown::get(&window);
        let chat = self.0.chat.borrow().clone();
        let Some(me) = self.me() else {
            shown.set_of(SharedString::new());
            return;
        };
        let mut state = self.0.state.borrow_mut();
        let state = &mut *state;
        if state.room != chat.room {
            *state = State {
                room: chat.room.clone(),
                drawn: PAGE,
                newest: newest(&chat),
                settled: newest(&chat),
                used: std::mem::take(&mut state.used),
                pictures: std::mem::take(&mut state.pictures),
                inks: std::mem::take(&mut state.inks),
                ..State::default()
            };
            shown.set_text(SharedString::new());
            self.weigh(&window);
            shown.set_follows(true);
            shown.set_unread(0);
            shown.set_keyed(SharedString::new());
            shown.set_older_came(0);
            self.0.rows.set_vec(Vec::new());
            shown.set_begins(shown.get_begins() + 1);
        }
        let Some(room) = &chat.room else {
            shown.set_of(SharedString::new());
            return;
        };
        // What came since the last look.
        let new = chat.messages.iter().filter(|one| one.number > state.newest);
        let new = new.filter(|one| one.from != me.code).count();
        state.newest = state.newest.max(newest(&chat));
        if self.is_read(&window, room) {
            state.unread = 0;
        } else {
            state.unread += new as i32;
        }
        shown.set_unread(state.unread);

        let skips = chat.messages.len().saturating_sub(state.drawn);
        let drawn: Vec<&Message> = chat.messages.iter().skip(skips).collect();
        self.read_faces(state, &chat);
        self.ask_who_is_in_it(state, room);
        let rows = self.rows(state, &chat, &drawn, &me);
        shown.set_has_older(skips > 0);
        arrange_by(&self.0.rows, rows, |row| &row.id, same);
        shown.set_of(room.as_str().into());
        self.say_who_types(&shown, &chat, &me);
        self.say_what_i_answer(&shown, state, &chat, &me);

        let waits = chat.messages.iter().any(|one| seconds_left(one) > 0);
        if waits && !self.0.seconds.running() {
            let desk = self.clone();
            self.0
                .seconds
                .start(TimerMode::Repeated, SECOND, move || desk.draw());
        } else if !waits {
            self.0.seconds.stop();
        }
    }

    fn say_who_types(&self, shown: &Shown, chat: &Chat, me: &Who) {
        let all: Vec<_> = chat.typing().filter(|who| who.code != me.code).collect();
        shown.set_is_typing(!all.is_empty());
        // With nobody, its last words stay while it goes.
        if let Some(first) = all.first() {
            shown.set_types(first.name.as_str().into());
            shown.set_types_too(all.get(1).map_or("", |who| who.name.as_str()).into());
            shown.set_typing(all.len() as i32);
        }
    }

    fn say_what_i_answer(&self, shown: &Shown, state: &mut State, chat: &Chat, me: &Who) {
        let one = state
            .answering
            .and_then(|number| chat.messages.iter().find(|one| one.number == number))
            .filter(|one| one.is_there());
        let Some(one) = one else {
            // It was deleted meanwhile, or I'm done.
            state.answering = None;
            shown.set_answering(SharedString::new());
            return;
        };
        let name = if one.from == me.code {
            "yourself"
        } else {
            &one.name
        };
        shown.set_answering_name(name.into());
        shown.set_answering_text(one.text.as_str().replace('\n', " ").into());
        shown.set_answering(id(one.number));
    }

    fn read_faces(&self, state: &mut State, chat: &Chat) {
        let known = self.0.inside.0.pictures.borrow();
        let has = |path: &&String| known.get(Some(path)).size().width > 0;
        let missing = chat.messages.iter().filter_map(|one| one.picture.as_ref());
        // Who is in the room has theirs read already.
        let now = self.0.now.borrow();
        let here = now.room.as_ref().map_or(&[][..], |room| &room.here);
        let missing =
            missing.filter(|path| !has(path) && here.iter().all(|one| one.picture.as_ref() != Some(path)));
        state
            .pictures
            .read(missing, &self.0.work, &self.0.api, &self.0.later, Later::Face);
    }

    /// A moderator may delete what members wrote, and only the room's list says who is one.
    fn ask_who_is_in_it(&self, state: &mut State, room: &Code) {
        let now = self.0.now.borrow();
        if role(&now, room) != Role::Moderator {
            return;
        }
        let asks = (room.clone(), now.members_news);
        if state.members_of.as_ref() == Some(&asks) {
            return;
        }
        state.members_of = Some(asks);
        let (api, tell, room) = (self.0.api.clone(), self.0.later.clone(), room.clone());
        self.0.work.spawn(async move {
            if let Ok(members) = api.members(&room).await {
                let _ = tell.send(Later::Members(room, members));
            }
        });
    }

    fn rows(&self, state: &mut State, chat: &Chat, drawn: &[&Message], me: &Who) -> Vec<ChatRow> {
        let known = self.0.inside.0.pictures.borrow();
        let now = self.0.now.borrow();
        let mine = chat.room.as_ref().map_or(Role::Member, |room| role(&now, room));
        let ahead = clock::ahead();
        state
            .reactions
            .retain(|number, _| chat.messages.iter().any(|one| one.number == *number));
        let mut rows: Vec<ChatRow> = Vec::with_capacity(drawn.len());
        let mut last: Option<(&Message, String, bool)> = None;
        for one in drawn {
            let at = one.clock(ahead);
            let failed = match &one.sending {
                Sending::Failed { why, .. } => format!("Not sent: {why}"),
                _ => String::new(),
            };
            let more = last.as_ref().is_some_and(|(before, when, _)| {
                before.from == one.from
                    && *when == at
                    && !before.deleted
                    && !matches!(before.sending, Sending::Failed { .. })
                    && one.answers.is_none()
            });
            let after_reactions = more && last.as_ref().is_some_and(|(.., reactions)| *reactions);
            let face = face(&known, state, one.picture.as_ref());
            let ink = ink_of(state, &one.from, one.picture.as_ref(), &face);
            let model = state.reactions.entry(one.number).or_default().clone();
            arrange(&model, reactions(one, me), |one| &one.emoji);
            let has_reactions = model.row_count() > 0;
            let text = one.text.as_str();
            let styled = styled(text);
            let quoted = one.answers.as_ref();
            let quoted_ink = quoted.map(|quoted| {
                let theirs = chat.messages.iter().rev().find(|one| one.from == quoted.code);
                let picture = theirs.and_then(|one| one.picture.clone());
                let face = self::face(&known, state, picture.as_ref());
                ink_of(state, &quoted.code, picture.as_ref(), &face)
            });
            rows.push(ChatRow {
                id: id(one.number),
                code: one.from.as_str().into(),
                more,
                after_reactions,
                name: one.name.as_str().into(),
                ink,
                face,
                initials: initials(&one.name).into(),
                at: at.as_str().into(),
                text: text.into(),
                linked: styled.is_some(),
                links: styled.unwrap_or_default(),
                big: only_emojis(text),
                going: one.sending == Sending::Going,
                deleted: one.deleted,
                failed: failed.as_str().into(),
                again_in: seconds_left(one),
                there: one.is_there(),
                may_delete: one.is_there() && may_delete(state, mine, one, me),
                answers: quoted.is_some(),
                answers_name: quoted.map_or("", |quoted| quoted.name.as_str()).into(),
                answers_ink: quoted_ink.unwrap_or_default(),
                answers_text: quoted
                    .map_or("", |quoted| {
                        if quoted.gone {
                            "Message deleted"
                        } else {
                            quoted.text.as_str()
                        }
                    })
                    .into(),
                answers_there: quoted.is_some_and(|quoted| chat.messages.iter().any(|one| one.is_of(quoted))),
                reactions: ModelRc::from(model),
                arrives: one.number > state.settled,
            });
            last = Some((one, at, has_reactions));
        }
        rows
    }
}

/// This app's number of a message, as the window has it.
fn id(number: u64) -> SharedString {
    number.to_string().into()
}

fn number(id: &str) -> Option<u64> {
    id.parse().ok()
}

fn newest(chat: &Chat) -> u64 {
    chat.messages
        .iter()
        .map(|one| one.number)
        .max()
        .unwrap_or_default()
}

fn role(now: &Now, room: &Code) -> Role {
    let mine = now.rooms.iter().find(|one| one.code == *room);
    mine.map_or(Role::Member, |one| one.role)
}

/// Mine, and of those under me. Who left the room counts as a member, as for the API.
fn may_delete(state: &State, mine: Role, one: &Message, me: &Who) -> bool {
    let theirs = || state.members.iter().find(|member| member.code == one.from);
    one.from == me.code
        || match mine {
            Role::Owner => true,
            Role::Moderator => {
                !state.members.is_empty() && theirs().is_none_or(|member| member.role == Role::Member)
            }
            Role::Member => false,
        }
}

fn face(known: &Pictures, state: &State, path: Option<&String>) -> Image {
    let one = known.get(path);
    if one.size().width > 0 {
        one
    } else {
        state.pictures.get(path)
    }
}

/// The colour of their name. It's worked out once for each picture.
fn ink_of(state: &mut State, code: &str, path: Option<&String>, face: &Image) -> Color {
    let Some(path) = path else {
        return ink::of_code(code);
    };
    if let Some(ink) = state.inks.get(path) {
        return *ink;
    }
    let Some(picture) = face.to_rgba8().filter(|picture| picture.width() > 0) else {
        return ink::plain();
    };
    let ink = ink::of_picture(&picture);
    state.inks.insert(path.clone(), ink);
    ink
}

fn reactions(one: &Message, me: &Who) -> Vec<ChatReaction> {
    let all = one.reactions(me).into_iter();
    all.map(|one| {
        let mine = one.people.iter().any(|who| who.code == me.code);
        let others = one.people.iter().filter(|who| who.code != me.code);
        let names = mine.then_some("You").into_iter();
        let names: Vec<_> = names.chain(others.map(|who| who.name.as_str())).collect();
        ChatReaction {
            emoji: one.emoji.as_str().into(),
            many: one.people.len() as i32,
            mine,
            who: names.join(", ").into(),
        }
    })
    .collect()
}

/// How many whole seconds until one that was written too fast may go again.
fn seconds_left(one: &Message) -> i32 {
    match &one.sending {
        Sending::Failed {
            again: Some(again), ..
        } => {
            let left = again.saturating_duration_since(tokio::time::Instant::now());
            left.as_secs_f32().ceil() as i32
        }
        _ => 0,
    }
}

/// Two rows look the same. To Slint two texts with links never are, and they come from the words.
fn same(one: &ChatRow, other: &ChatRow) -> bool {
    let other = ChatRow {
        links: one.links.clone(),
        ..other.clone()
    };
    *one == other
}

/// The words with their links, when they have any. All that isn't a link is only what it says.
fn styled(text: &str) -> Option<StyledText> {
    let links = links(text);
    if links.is_empty() {
        return None;
    }
    let (mut marked, mut from) = (String::new(), 0);
    for link in &links {
        marked += &plain(&text[from..link.at.start]);
        let opens: String = link.opens.as_str().replace('<', "%3C").replace('>', "%3E");
        marked += &format!("[{}](<{opens}>)", plain(&text[link.at.clone()]));
        from = link.at.end;
    }
    marked += &plain(&text[from..]);
    StyledText::from_markdown(&marked).ok()
}

/// Words that mean nothing else where marks do.
fn plain(text: &str) -> String {
    let mut all = String::with_capacity(text.len() * 2);
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            all += "\\\n";
        }
        if line.is_empty() && at > 0 {
            all.push('\u{a0}');
        }
        for c in line.chars() {
            if c.is_ascii_punctuation() {
                all.push('\\');
            }
            all.push(c);
        }
    }
    all
}

/// The text with something in place of what's between two places of it, and where that ends.
fn put(text: &str, from: i32, to: i32, what: &str) -> (String, i32) {
    let place = |at: i32| {
        let at = usize::try_from(at).unwrap_or(0).min(text.len());
        (0..=at).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0)
    };
    let (from, to) = (place(from), place(to.max(from)));
    let all = [&text[..from], what, &text[to..]].concat();
    (all, (from + what.len()) as i32)
}

#[cfg(test)]
pub mod drawn;
#[cfg(test)]
pub(crate) mod tests;
