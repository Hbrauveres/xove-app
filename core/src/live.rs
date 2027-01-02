//! Following the API: one connection that brings every change, opened again whenever it's cut.
use crate::{
    again::{Chance, Waits, chance},
    api::{Incoming, Problem},
    chat::{self, Chat, Receipt, Touching, Who, Words},
    event::{self, Event},
    now::{Access, Banner, Link, Me, Now, Seat, SeatProblem},
    profile::Profile,
    room::{Change, Code},
    rules,
    talk::{self, Talk},
    typing::{self, Knows, Typed},
};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use jiff::Timestamp;
use std::{
    collections::{HashSet, VecDeque},
    fmt,
    pin::pin,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{Instant, sleep, sleep_until},
};

/// The API says something at least every 25 seconds: two missed and the connection is dead.
const SILENCE: Duration = Duration::from_secs(60);

/// A stream starts with the full picture. One that opened and doesn't bring it this soon is as good as dead.
const FIRST_PICTURE: Duration = Duration::from_secs(20);

/// What following needs from the API. The tests have one of their own.
pub trait Server: Clone + Send + Sync + 'static {
    fn me(&self) -> impl Future<Output = Result<Me, Problem>> + Send;
    /// `run` is this run of the app: the API ends the stream it had before, which can be dead without the API knowing.
    fn events(&self, run: &str) -> impl Future<Output = Result<Incoming, Problem>> + Send;
    /// Asks for a seat in a room, or a place in its queue, and leaves any other. `video` is my connection to its
    /// video, when I'm already in it.
    fn enter(
        &self,
        room: &str,
        video: Option<&str>,
        mark: &Mark,
    ) -> impl Future<Output = Result<Done<Seat>, Problem>> + Send;
    fn accept(&self, room: &str, mark: &Mark) -> impl Future<Output = Result<Done<Seat>, Problem>> + Send;
    /// Out of a room: the seat, the place in the queue or the offer.
    fn exit(&self, room: &str, mark: &Mark) -> impl Future<Output = Result<Done<()>, Problem>> + Send;
    /// Writes to everyone with a seat in a room. The same `mark` again is the same message.
    fn say(
        &self,
        room: &str,
        text: &Words,
        mark: &str,
        // The code of the message it answers.
        answers: Option<&str>,
    ) -> impl Future<Output = Result<Receipt, Problem>> + Send;
    /// Adds an emoji of mine to a message, or takes it back.
    fn react(
        &self,
        room: &str,
        message: &str,
        emoji: &str,
        on: bool,
    ) -> impl Future<Output = Result<(), Problem>> + Send;
    fn delete_message(&self, room: &str, message: &str) -> impl Future<Output = Result<(), Problem>> + Send;
    /// I'm writing in a room, or I stopped. False from an API that doesn't know of it.
    fn typing(&self, room: &str, on: bool) -> impl Future<Output = Knows> + Send;
    /// "It's me", when the API asks.
    fn confirm(&self) -> impl Future<Output = Result<(), Problem>> + Send;
    /// For how many seconds I talked in a room, since I last said so.
    fn talked(&self, room: &str, seconds: u64) -> impl Future<Output = Result<(), Problem>> + Send;
    /// Ends the session: here at once, and at the API when what it gives back is done. Out of these rooms first: another
    /// Xovê of mine can be open, and would keep my seat. Before that, what I `talked` and wasn't said.
    fn sign_out(
        &self,
        talked: Option<(Code, u64)>,
        rooms: Vec<(Code, Mark)>,
    ) -> impl Future<Output = ()> + Send + 'static;
    /// The session everything is asked with. It's who I am: never printed or shown.
    fn session(&self) -> Option<String>;
    /// Drops a session the API no longer takes.
    fn forget(&self);
}

/// Goes with each call into a room or out of it, so the API never does an old one after a newer choice of mine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// This run of the app: a random word.
    app: Arc<str>,
    number: u64,
    /// When I had last moved, as far as this app knew when I asked for this.
    seen: u64,
}

#[cfg(test)]
impl Mark {
    pub(crate) fn of(app: &str, number: u64, seen: u64) -> Self {
        let app = app.into();
        Self { app, number, seen }
    }
}

impl fmt::Display for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.app, self.number, self.seen)
    }
}

/// How a call into a room or out of it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done<T> {
    /// And when I last moved. None from an API that doesn't know the marks: it does each call as it comes.
    Yes(T, Option<u64>),
    /// I chose something newer, at this moment. Nothing was done.
    Outdated(u64),
}

/// Why it wasn't done, safe to show.
type Answer = oneshot::Sender<Result<(), String>>;

enum Ask {
    Enter(Code),
    Accept(Code),
    GoOut(Code),
    TakeBack(Code),
    Video(Code, Option<String>),
    TakenOver(Code),
    SessionEnded,
    /// There's a new session. The answer: what the last one knew is forgotten.
    SignedIn(oneshot::Sender<()>),
    ItsMe,
    /// The window hasn't been open for days: whoever is there says who they are first.
    BeenAway,
    /// My profile is set up, with this name.
    SetUp(String),
    /// The banner of the one who has this code, as the API has it now.
    MyBanner(Code, Banner),
    MyProfile(Code, Box<Profile>),
    /// I asked to join, and the API took it.
    AskedToJoin,
    /// And the number of the one it answers.
    Say(Code, Words, Option<u64>),
    /// The one with this number, which failed.
    SayAgain(u64),
    /// It failed, and isn't wanted any more.
    Unsay(u64),
    /// This emoji on the one with this number: mine is there, or not.
    React(u64, String, bool, Answer),
    Delete(u64, Answer),
    SignOut,
    /// Answered once what was asked before it is done.
    Settled(oneshot::Sender<()>),
    /// Not to wait until this moment.
    TryNow(Instant),
    /// The PC goes to sleep, or has just woken up.
    Slept,
}

/// What the screens hold: what is known, and what a person can ask for. Following ends when the last one is dropped.
#[derive(Clone)]
pub struct Core {
    now: watch::Receiver<Now>,
    chat: watch::Receiver<Chat>,
    asks: mpsc::UnboundedSender<Ask>,
    typed: mpsc::UnboundedSender<Typed>,
    talk: Talk,
}

impl Core {
    /// What is known now, and every change after it.
    pub fn now(&self) -> watch::Receiver<Now> {
        self.now.clone()
    }

    /// What's written in the room I'm in. A message changes only this.
    pub fn chat(&self) -> watch::Receiver<Chat> {
        self.chat.clone()
    }

    /// Counts for how long I talk: while I'm in `speaking`, who is shown as such, and a room gets my microphone.
    pub fn counts_my_talk(
        &self,
        speaking: watch::Receiver<HashSet<Code>>,
        heard_in: watch::Receiver<Option<Code>>,
    ) -> impl Future<Output = ()> + Send + 'static {
        talk::count(self.talk.clone(), self.now(), speaking, heard_in)
    }

    /// What I talked and wasn't said yet, for when Xovê closes.
    pub fn talk(&self) -> Talk {
        self.talk.clone()
    }

    /// Writes to everyone in the room I'm in. It shows in the chat at once, which then says if it was sent. Why not, when
    /// it can't even be tried. It may answer the message with that number.
    pub fn say(&self, room: Code, typed: &str, answers: Option<u64>) -> Result<(), &'static str> {
        let text = rules::chat(typed)?;
        if self.chat.borrow().room.as_ref() != Some(&room) {
            return Err(chat::NOT_IN_IT);
        }
        let _ = self.typed.send(Typed::Sent);
        self.ask(Ask::Say(room, Words::new(text), answers));
        Ok(())
    }

    /// What I'm writing changed, and there's something in it or not. The others hear only that.
    pub fn typed(&self, something: bool) {
        let typed = if something { Typed::Letters } else { Typed::Nothing };
        let _ = self.typed.send(typed);
    }

    /// Sends the message with this number again. Only one that failed.
    pub fn say_again(&self, number: u64) {
        self.ask(Ask::SayAgain(number));
    }

    /// Takes the message with this number out of the chat. Only one that failed: nobody else ever saw it.
    pub fn unsay(&self, number: u64) {
        self.ask(Ask::Unsay(number));
    }

    /// Puts this emoji of mine on a message, or takes it back. It shows at once, and goes again when the API says no:
    /// then this says why.
    pub async fn react(&self, number: u64, emoji: &str, on: bool) -> Result<(), String> {
        let (tell, told) = oneshot::channel();
        self.ask(Ask::React(number, emoji.into(), on, tell));
        // No answer: it's another room by now.
        told.await.unwrap_or(Ok(()))
    }

    /// Deletes a message for everyone. Why not, when the API says no.
    pub async fn delete(&self, number: u64) -> Result<(), String> {
        let (tell, told) = oneshot::channel();
        self.ask(Ask::Delete(number, tell));
        told.await.unwrap_or(Ok(()))
    }

    /// Goes into this room, out of any other, and asks again if the API forgets it. Nothing else takes a seat.
    pub fn enter(&self, room: Code) {
        self.ask(Ask::Enter(room));
    }

    /// Takes the seat this room holds for me.
    pub fn accept(&self, room: Code) {
        self.ask(Ask::Accept(room));
    }

    /// Out of this room: my seat, my place in its queue, or the seat held for me.
    pub fn go_out(&self, room: Code) {
        self.ask(Ask::GoOut(room));
    }

    /// This room, which I asked to go into, isn't wanted any more. I stay where I was. Too late for one that said no.
    pub fn take_back(&self, room: Code) {
        self.ask(Ask::TakeBack(room));
    }

    /// My connection to a room's video, or none: it proves I'm still there to an API that restarted.
    pub fn video(&self, room: Code, connection: Option<String>) {
        self.ask(Ask::Video(room, connection));
    }

    /// Another Xovê of mine took this room's video: this one steps back until the person enters again.
    pub fn taken_over(&self, room: Code) {
        self.ask(Ask::TakenOver(room));
    }

    /// The API refused the session somewhere else: nothing more is asked with it.
    pub fn session_ended(&self) {
        self.ask(Ask::SessionEnded);
    }

    /// Follows the API with a new session. When it's over, nothing of the last one is left.
    pub async fn signed_in(&self) {
        let (tell, told) = oneshot::channel();
        self.ask(Ask::SignedIn(tell));
        let _ = told.await;
    }

    /// "Continue as …", when the API asks who it is.
    pub fn its_me(&self) {
        self.ask(Ask::ItsMe);
    }

    /// Nobody has had the window open for days. "Is this you?" comes before anything more is heard, as when the API asks:
    /// it can't know by itself, because it counts a Xovê that only runs as someone being here. Not while I'm in a room.
    pub fn been_away(&self) {
        self.ask(Ask::BeenAway);
    }

    /// The API has my profile: it never comes first again.
    pub fn set_up(&self, name: String) {
        self.ask(Ask::SetUp(name));
    }

    /// I changed my banner, and this is what the API answered.
    pub fn my_banner(&self, whose: Code, banner: Banner) {
        self.ask(Ask::MyBanner(whose, banner));
    }

    /// The same, for all that's said of me everywhere: my name, my picture and my banner.
    pub fn my_profile(&self, whose: Code, mine: Profile) {
        self.ask(Ask::MyProfile(whose, Box::new(mine)));
    }

    /// The API has my request. Its event says the same, and may come before or after.
    pub fn asked_to_join(&self) {
        self.ask(Ask::AskedToJoin);
    }

    pub fn sign_out(&self) {
        self.ask(Ask::SignOut);
    }

    /// Waits until the API was told of a sign out asked before this.
    pub async fn settled(&self) {
        let (tell, told) = oneshot::channel();
        self.ask(Ask::Settled(tell));
        let _ = told.await;
    }

    /// Tries to connect at once, instead of at the next try. During a try there's nothing to hurry.
    pub fn try_now(&self) {
        let again = self.now.borrow().again;
        if let Some(again) = again {
            self.ask(Ask::TryNow(again));
        }
    }

    /// The PC goes to sleep, or has just woken up: every connection there was counts as dead, and it connects again.
    /// Without this, a dead one looks open and quiet for up to a minute.
    pub fn slept(&self) {
        self.ask(Ask::Slept);
    }

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }
}

/// The handle, and the work itself, to run beside the window.
pub fn start<S: Server>(server: S) -> (Core, impl Future<Output = ()> + Send) {
    start_with(server, chance)
}

/// The same. `away`: as after `been_away`, from the start.
pub fn start_after<S: Server>(server: S, away: bool) -> (Core, impl Future<Output = ()> + Send) {
    starting(server, chance, away)
}

fn start_with<S: Server>(server: S, chance: Chance) -> (Core, impl Future<Output = ()> + Send) {
    starting(server, chance, false)
}

fn starting<S: Server>(server: S, chance: Chance, away: bool) -> (Core, impl Future<Output = ()> + Send) {
    let (tell, now) = watch::channel(Now::default());
    let (asks, asked) = mpsc::unbounded_channel();
    let (tell_chat, chat) = watch::channel(Chat::default());
    let (to_send, marks) = mpsc::unbounded_channel();
    let (to_touch, touches) = mpsc::unbounded_channel();
    // It's no reason to go on following when nobody else is interested.
    let asks_too = asks.downgrade();
    let ended = move || {
        if let Some(asks) = asks_too.upgrade() {
            let _ = asks.send(Ask::SessionEnded);
        }
    };
    let sending = chat::send_each(server.clone(), tell_chat.clone(), marks, ended.clone());
    let touching = chat::touch_each(server.clone(), tell_chat.clone(), touches, ended);
    let (tell_typed, typed) = mpsc::unbounded_channel();
    let (connections, connection) = watch::channel(0);
    let typing = typing::tell(server.clone(), chat.clone(), connection, typed);
    let forgetting = typing::forget(tell_chat.clone());
    let talk = Talk::default();
    let saying = talk::say_each_minute(server.clone(), talk.clone());
    let follower = Follower {
        server,
        connections,
        talk: talk.clone(),
        app: random_word().into(),
        number: 0,
        moved: None,
        started: 0,
        restarted: false,
        by_another: false,
        seen: 0,
        now: Now::default(),
        tell,
        chat: tell_chat,
        to_send,
        to_touch,
        asked,
        held: VecDeque::new(),
        pressed: false,
        taken_over: None,
        unread: None,
        stands: Stands::Asked,
        back: None,
        exits: Vec::new(),
        late: Vec::new(),
        settles: None,
        doubt: None,
        video: None,
        waits: Waits::new(chance),
        session: None,
        had_none: false,
        away,
    };
    let work = async move {
        tokio::select! {
            () = follower.run() => {}
            () = sending => {}
            () = touching => {}
            () = typing => {}
            () = forgetting => {}
            () = saying => {}
        }
    };
    let core = Core {
        now,
        chat,
        asks,
        typed: tell_typed,
        talk,
    };
    (core, work)
}

/// Nobody else's, ever: 22 letters, digits, `-` and `_`.
/// How long until then, by this PC's clock, which may be put right meanwhile: it's looked at again after a minute.
fn until_or_soon(then: Timestamp) -> Duration {
    let left = then.duration_since(Timestamp::now());
    Duration::try_from(left)
        .unwrap_or_default()
        .min(Duration::from_secs(60))
}

fn random_word() -> String {
    let mut random = [0; 16];
    getrandom::fill(&mut random).expect("Windows gives random numbers");
    BASE64_URL_SAFE_NO_PAD.encode(random)
}

/// Why following stopped.
enum End {
    /// It starts again, and asks who it is first.
    Away,
    /// Also during a call, which isn't tried again over what was open.
    Slept,
    /// Nobody is interested any more.
    Dropped,
    /// Someone signed in, maybe someone else.
    SignedIn(oneshot::Sender<()>),
    SignedOut,
    Failed(Problem),
}

impl From<Problem> for End {
    fn from(problem: Problem) -> Self {
        Self::Failed(problem)
    }
}

struct Follower<S> {
    server: S,
    /// What marks this run's stream and its calls, and the last one's number. Never saved.
    app: Arc<str>,
    number: u64,
    /// The move that brought me where I'm shown, by the API: news of an older one is old. With it nothing has to be
    /// guessed. None: an API that doesn't say it, and `late`, `settles` and `doubt` guess.
    moved: Option<u64>,
    /// Another Xovê of mine made that move.
    by_another: bool,
    /// When the API said it started. After a restart it knows no seat of mine, and that's none lost.
    started: u64,
    /// It restarted, and hasn't given my seat back yet.
    restarted: bool,
    /// The newest move I heard of, also when only a refusal said it. Going in, that's enough to count as newer.
    seen: u64,
    now: Now,
    tell: watch::Sender<Now>,
    chat: watch::Sender<Chat>,
    /// The marks of the messages to send, in order.
    to_send: mpsc::UnboundedSender<String>,
    to_touch: mpsc::UnboundedSender<Touching>,
    /// How many times the API was connected to.
    connections: watch::Sender<u64>,
    talk: Talk,
    asked: mpsc::UnboundedReceiver<Ask>,
    /// Asked during a call, and looked at after it: its answer can be older than what they say.
    held: VecDeque<Ask>,
    /// Something about where I want to be was pressed since the last call began.
    pressed: bool,
    /// Another Xovê of mine took over in this room since the last call began: an answer about it is about that one's seat.
    taken_over: Option<Code>,
    /// The same, until the news of it is read.
    unread: Option<Code>,
    /// How far the room I want has come. It says nothing when I want none.
    stands: Stands,
    /// Where I go back to when the room I want says no or is taken back: only until a moment after its yes.
    back: Option<Back>,
    /// The API may have me in these. Told only when I want none: going into one, it takes me out of the others.
    exits: Vec<Exit>,
    /// Calls it never answered. It can still do them.
    late: Vec<Late>,
    /// Until then, news that I'm not where I want to be can be older than the API's answer.
    settles: Option<Instant>,
    /// What such news say. If nothing newer comes by then they're right: another Xovê of mine moved me.
    doubt: Option<Now>,
    /// My connection to a room's video.
    video: Option<(Code, String)>,
    /// Failed connections in a row.
    waits: Waits,
    /// The one this connection was made with. A no for an older one says nothing about the one there is now.
    session: Option<String>,
    /// The no before this one was for having no session. One the API made for that isn't someone signed in.
    had_none: bool,
    /// Who it is hasn't been said since the window was closed for days.
    away: bool,
}

/// How far the room I want has come.
#[derive(Clone, Copy, PartialEq)]
enum Stands {
    /// Asked for, and not mine yet.
    Asked,
    /// It was mine, and the API is asked again: it forgot, or I may have been moved.
    Again,
    /// The API has me there.
    Mine,
}

struct Back {
    room: Code,
    /// The API had me there when I left it, and not only before it forgot.
    sure: bool,
    /// None until the room I left it for says yes.
    until: Option<Instant>,
}

struct Exit {
    room: Code,
    /// The move I was shown when I chose to be out of it. Another Xovê of mine can have gone into it since.
    seen: u64,
    /// Chosen knowing that another Xovê of mine took over, before the news of that move: a refusal says which it was.
    took_over: bool,
}

struct Late {
    room: Code,
    /// Into the room, or out of it.
    goes_in: bool,
    until: Instant,
}

impl<S: Server> Follower<S> {
    async fn run(mut self) {
        loop {
            let end = match self.follow().await {
                End::Failed(Problem::TooMany(_)) => self.wait(Link::TooMany).await,
                End::Slept | End::Failed(Problem::NotReached | Problem::Refused(_)) => {
                    self.wait(Link::Cut).await
                }
                end => Some(end),
            };
            match end {
                None | Some(End::Slept | End::Away) => {}
                Some(End::Dropped) => return,
                Some(End::SignedIn(tell)) => self.start_over(tell),
                Some(End::SignedOut) => {
                    // Whoever hears of it finds no session any more.
                    let rooms = self.my_rooms();
                    let goodbye = self.server.sign_out(self.talk.take(), rooms);
                    self.change(|now| *now = Now::signed_out(false));
                    goodbye.await;
                    if !self.wait_for_a_session().await {
                        return;
                    }
                }
                Some(End::Failed(_)) => {
                    let ended = self.server.session();
                    if ended != self.session {
                        // The no was for the session before it.
                        self.had_none = self.session.is_none();
                        continue;
                    }
                    self.server.forget();
                    let ended = ended.is_some() && !self.had_none;
                    self.change(|now| *now = Now::signed_out(ended));
                    if !self.wait_for_a_session().await {
                        return;
                    }
                }
            }
        }
    }

    fn touch(&self, touch: Option<chat::Touch>, tell: Answer) {
        let me = self.now.me.as_ref().map(|me| Who {
            code: me.code.clone(),
            name: me.name.clone(),
        });
        match me.zip(touch) {
            Some((me, touch)) => drop(self.to_touch.send((me, touch, tell))),
            None => drop(tell.send(Err(chat::WENT.into()))),
        }
    }

    /// Where the API may have me because of this Xovê. Not where another one of mine is.
    fn my_rooms(&mut self) -> Vec<(Code, Mark)> {
        let (now, seen) = (Instant::now(), self.moved.unwrap_or_default());
        let late = self.late.iter().filter(|late| late.goes_in && now < late.until);
        let rest = late.map(|late| late.room.clone()).chain(self.now.wants.clone());
        let exits = self.exits.iter().map(|exit| (exit.room.clone(), exit.seen));
        let mut rooms: Vec<_> = rest.map(|room| (room, seen)).chain(exits).collect();
        // The newest of what was known, for one that's there twice.
        rooms.sort_unstable_by(|(a, saw), (b, seen)| a.cmp(b).then(seen.cmp(saw)));
        rooms.dedup_by(|a, b| a.0 == b.0);
        rooms
            .into_iter()
            .map(|(room, seen)| (room, self.mark(seen)))
            .collect()
    }

    fn mark(&mut self, seen: u64) -> Mark {
        self.number += 1;
        Mark {
            app: self.app.clone(),
            number: self.number,
            seen,
        }
    }

    /// Marks a call about what I want now.
    fn mark_now(&mut self) -> Mark {
        self.mark(self.seen)
    }

    /// Until the next try. What ends the following ends the wait too.
    async fn wait(&mut self, link: Link) -> Option<End> {
        let again = Instant::now() + self.waits.after_a_failure();
        self.change(|now| (now.link, now.again) = (link, Some(again)));
        loop {
            tokio::select! {
                () = sleep_until(again) => break,
                ask = self.next_ask() => match ask {
                    Some(Ask::TryNow(when)) if when == again => break,
                    Some(Ask::Slept) => {
                        self.slept();
                        break;
                    }
                    // Kept until the API can be asked.
                    ask => if let Err(end) = self.keep_or_end(ask) {
                        return Some(end);
                    }
                }
            }
        }
        self.change(|now| now.again = None);
        None
    }

    /// False when nobody is interested any more.
    async fn wait_for_a_session(&mut self) -> bool {
        loop {
            match self.next_ask().await {
                None => return false,
                Some(Ask::SignedIn(tell)) => {
                    self.start_over(tell);
                    return true;
                }
                Some(Ask::Settled(tell)) => drop(tell.send(())),
                // Nobody's connection, and the sleep still counts: `version` asks after it.
                Some(Ask::Slept) => self.slept(),
                // Signed out, there's nothing to ask.
                Some(_) => {}
            }
        }
    }

    fn start_over(&mut self, tell: oneshot::Sender<()>) {
        self.talk.forget();
        (self.settles, self.doubt, self.back) = (None, None, None);
        self.exits.clear();
        self.late.clear();
        (self.moved, self.seen, self.unread) = (None, 0, None);
        (self.video, self.had_none, self.away) = (None, false, false);
        self.waits.start_over();
        self.held.clear();
        self.change(|now| *now = Now::default());
        let _ = tell.send(());
    }

    /// One connection, from who I am to the moment it ends.
    async fn follow(&mut self) -> End {
        match self.follow_until_it_ends().await {
            Err(end) => end,
            Ok(never) => never,
        }
    }

    async fn follow_until_it_ends(&mut self) -> Result<End, End> {
        // It also gives the token the API wants back with everything asked of it.
        self.session = self.server.session();
        let server = self.server.clone();
        let me = self.during(server.me()).await??;
        self.had_none = false;
        // The API may have renewed it.
        self.session = self.server.session();
        let asks_who = me.confirm || self.away;
        self.change(|now| {
            now.me = Some(Me {
                confirm: asks_who,
                ..me
            });
            if asks_who {
                (now.link, now.loaded) = (Link::Connecting, false);
            }
        });
        if asks_who {
            // Not in yet: following the events is being here.
            self.wait_for_who().await?;
        }
        let run = self.app.clone();
        let parts = self.during(server.events(&run)).await??;
        let mut messages = pin!(
            tokio_stream::StreamExt::timeout(parts, SILENCE)
                .map(|part| part.unwrap_or(Err(Problem::NotReached)))
                .eventsource()
        );
        let first_picture = Instant::now() + FIRST_PICTURE;
        let mut has_picture = false;
        let mut asked = Waits::new(self.waits.chance());
        let mut ask_again = None;
        loop {
            let doubted = self.settles.filter(|_| self.doubt.is_some());
            let ends = self.now.next_end().map(until_or_soon);
            tokio::select! {
                message = messages.next() => {
                    let Some(Ok(message)) = message else {
                        return Err(Problem::NotReached.into());
                    };
                    let heard = event::read(&message.event, &message.data);
                    if let Some(event) = heard.map_err(|_| Problem::NotReached)? {
                        let event = match event {
                            Event::Chat(news) => {
                                // Nothing else is different, so nothing else looks.
                                self.chat.send_if_modified(|chat| chat.hears(news));
                                continue;
                            }
                            event => event,
                        };
                        if matches!(event, Event::Snapshot(_)) {
                            self.waits.start_over();
                            if !has_picture {
                                self.connections.send_modify(|count| *count += 1);
                            }
                            has_picture = true;
                        }
                        self.hear(event);
                    }
                }
                ask = self.next_ask() => {
                    // Something new is asked at once, whatever the last one waits for.
                    let apart = matches!(
                        ask,
                        Some(
                            Ask::Video(..)
                                | Ask::TryNow(_)
                                | Ask::Say(..)
                                | Ask::SayAgain(_)
                                | Ask::Unsay(_)
                                | Ask::React(..)
                                | Ask::Delete(..)
                        )
                    );
                    if !apart {
                        asked.start_over();
                        ask_again = None;
                    }
                    self.keep_or_end(ask)?;
                }
                () = sleep_until(ask_again.unwrap_or_else(Instant::now)), if ask_again.is_some() => {
                    ask_again = None;
                }
                () = sleep(ends.unwrap_or_default()), if ends.is_some() => {
                    self.change(|now| now.end_what_is_over(Timestamp::now()));
                }
                () = sleep_until(doubted.unwrap_or_else(Instant::now)), if doubted.is_some() => {
                    self.believe();
                }
                // Signs of life alone would keep it open for ever.
                () = sleep_until(first_picture), if !has_picture => return Err(Problem::NotReached.into()),
            }
            if ask_again.is_none() && self.now.link == Link::Live {
                match self.speak().await {
                    Ok(()) => asked.start_over(),
                    Err(End::Failed(Problem::NotReached | Problem::TooMany(_) | Problem::Refused(_))) => {
                        let needs = self.needs_seat();
                        self.change(|now| {
                            let taken = if now.accepting { now.at.clone() } else { needs };
                            let room = taken.or(now.leaving.clone());
                            let why = NO_ANSWER.into();
                            now.seat_problem = room.map(|room| SeatProblem { room, why });
                        });
                        ask_again = Some(Instant::now() + asked.after_a_failure());
                    }
                    Err(end) => return Err(end),
                }
            }
        }
    }

    async fn wait_for_who(&mut self) -> Result<(), End> {
        loop {
            match self.next_ask().await {
                Some(Ask::ItsMe) => break,
                // Nothing is open while the person is asked.
                Some(Ask::Slept) => self.slept(),
                ask => self.keep_or_end(ask)?,
            }
        }
        // The screen stays until there's something else to show.
        let server = self.server.clone();
        self.during(server.confirm()).await??;
        self.away = false;
        Ok(())
    }

    /// Asks the API what it hasn't answered yet. A no is an answer; anything else is asked again later.
    async fn speak(&mut self) -> Result<(), End> {
        loop {
            // While the API still has me there.
            if self.talk.is_of_another(self.now.wants.as_ref()) {
                let (server, talk) = (self.server.clone(), self.talk.clone());
                self.during(talk::say_last(&server, &talk)).await?;
            }
            // Only what's still wanted after every press is asked.
            while let Ok(ask) = self.asked.try_recv() {
                self.keep_or_end(Some(ask))?;
            }
            (self.pressed, self.taken_over) = (false, None);
            let offered = Some(&self.now).filter(|now| now.accepting && now.seat != Seat::In);
            let answered = if let Some(room) = offered.and_then(|now| now.at.clone()) {
                self.accept(room).await
            } else if let Some(room) = self.needs_seat() {
                self.enter(room).await
            } else if let Some(exit) = self.exits.first().filter(|_| self.now.wants.is_none()) {
                self.exit(exit.room.clone(), exit.seen).await
            } else {
                self.change(|now| now.accepting = false);
                return Ok(());
            };
            match answered {
                // What's wanted now is another thing, and doesn't wait.
                Err(End::Failed(Problem::NotReached | Problem::TooMany(_))) if self.pressed => {}
                answered => answered?,
            }
        }
    }

    async fn enter(&mut self, room: Code) -> Result<(), End> {
        let video = self.video.as_ref().filter(|(of, _)| *of == room);
        let video = video.map(|(_, connection)| connection.clone());
        self.exits(&room);
        let (server, mark) = (self.server.clone(), self.mark_now());
        let answer = self.during(server.enter(&room, video.as_deref(), &mark)).await?;
        let Some(answer) = self.clear(&room, true, answer)? else {
            // Another Xovê of mine moved me meanwhile. Still wanted, it's asked for again, knowing that.
            return Ok(());
        };
        match answer {
            Ok(seat) => self.let_in(&room, seat),
            Err(why) => {
                let wanted = self.now.wants.as_ref() == Some(&room);
                self.has_no_place_in(&room);
                if wanted {
                    self.change(|now| now.seat_problem = Some(SeatProblem { room, why }));
                }
            }
        }
        Ok(())
    }

    async fn accept(&mut self, room: Code) -> Result<(), End> {
        let (server, mark) = (self.server.clone(), self.mark_now());
        let answer = self.during(server.accept(&room, &mark)).await?;
        let Some(answer) = self.clear(&room, true, answer)? else {
            return Ok(());
        };
        self.change(|now| now.accepting = false);
        match answer {
            Ok(seat) => self.let_in(&room, seat),
            Err(why) if self.now.wants.as_ref() == Some(&room) => {
                self.change(|now| now.seat_problem = Some(SeatProblem { room, why }));
            }
            Err(_) => {}
        }
        Ok(())
    }

    async fn exit(&mut self, room: Code, seen: u64) -> Result<(), End> {
        let (server, mark) = (self.server.clone(), self.mark(seen));
        let answer = self.during(server.exit(&room, &mark)).await?;
        let answer = self.clear(&room, false, answer)?;
        let refused = self
            .exits
            .iter_mut()
            .find(|exit| answer.is_none() && exit.room == room);
        if let Some(exit) = refused.filter(|exit| exit.took_over) {
            (exit.seen, exit.took_over) = (self.seen, false);
            return Ok(());
        }
        self.exits_no_more(&room);
        self.change(|now| {
            // A no is that it isn't my room any more: out of it all the same. With no answer to give, another Xovê of
            // mine went into a room since, and stays there.
            if answer.is_some() {
                now.stand(&room, Seat::Out);
            }
            now.seat_problem = now.seat_problem.take().filter(|problem| problem.room != room);
        });
        Ok(())
    }

    /// A yes or a no, or none when I chose something newer. Without the marks, a call that wasn't answered can still
    /// be done after newer ones.
    fn clear<T>(
        &mut self,
        room: &Code,
        goes_in: bool,
        answer: Result<Done<T>, Problem>,
    ) -> Result<Option<Result<T, String>>, End> {
        let answer = match answer {
            Ok(Done::Outdated(moved)) if moved > self.seen || !goes_in => {
                self.seen = self.seen.max(moved);
                return Ok(None);
            }
            // It says nothing new, so asking at once would only get it again.
            Ok(Done::Outdated(_)) => Err(Problem::NotReached),
            Ok(Done::Yes(yes, moved)) => {
                self.seen = self.seen.max(moved.unwrap_or_default());
                // Out of a room I wasn't in any more, where I am is still to be told.
                if goes_in || self.now.at.as_ref().is_none_or(|at| at == room) {
                    self.moved = self.moved.max(moved);
                }
                Ok(yes)
            }
            Err(problem) => Err(problem),
        };
        if self.moved.is_some() {
            return Ok(Some(refusable(answer)?));
        }
        let now = Instant::now();
        if matches!(answer, Err(Problem::NotReached)) && self.taken_over.as_ref() != Some(room) {
            // One of each is enough: they'd all do the same.
            self.late
                .retain(|late| now < late.until && (late.room != *room || late.goes_in != goes_in));
            self.late.push(Late {
                room: room.clone(),
                goes_in,
                until: now + LATE,
            });
        }
        // Without an answer too: what was said during the call is only read after it.
        self.settles = Some(now + SETTLES);
        Ok(Some(refusable(answer)?))
    }

    /// The API has me in this room, and in no other.
    fn let_in(&mut self, room: &Code, seat: Seat) {
        // News isn't read during a call, so what's in doubt is older.
        (self.doubt, self.by_another) = (None, false);
        self.unread = self.unread.take().filter(|_| self.taken_over.is_some());
        // After a taking over the answer can be older than what's left to tell.
        if self.taken_over.is_none() {
            self.exits.clear();
        }
        self.change(|now| {
            now.stand(room, seat);
            // Why another one said no is still to be read, on its page. One that didn't answer isn't tried again.
            let stays = |problem: &SeatProblem| problem.room != *room && problem.why != NO_ANSWER;
            now.seat_problem = now.seat_problem.take().filter(stays);
        });
        if self.now.wants.as_ref() == Some(room) {
            self.is_mine();
            if self.taken_over.is_some() {
                // It can be older than the taking over, and I asked for it again since.
                self.stands = Stands::Again;
            }
        } else if self.taken_over.as_ref() != Some(room) {
            // I want something else by now.
            self.exits(room);
            self.stands = match self.stands {
                Stands::Mine => Stands::Again,
                other => other,
            };
        }
    }

    fn is_mine(&mut self) {
        self.stands = Stands::Mine;
        self.exits.clear();
        self.is_explained();
        self.say_what_i_leave();
        if let Some(Back {
            until: until @ None, ..
        }) = &mut self.back
        {
            *until = Some(Instant::now() + SETTLES);
        }
    }

    /// I'm where I want to be. A call into it that had no answer is taken as the one that did it.
    fn is_explained(&mut self) {
        let wants = self.now.wants.clone();
        self.late
            .retain(|late| !late.goes_in || Some(&late.room) != wants.as_ref());
    }

    /// The room said no, or there's no such room any more.
    fn has_no_place_in(&mut self, room: &Code) {
        self.exits_no_more(room);
        self.back = self.back.take().filter(|back| back.room != *room);
        self.change(|now| {
            now.stand(room, Seat::Out);
            now.seat_problem = now.seat_problem.take().filter(|problem| problem.room != *room);
        });
        if self.now.wants.as_ref() == Some(room) {
            self.go_back();
        }
    }

    /// The room I want isn't the one any more, and I'm where I was before it.
    fn go_back(&mut self) {
        self.heed();
        let in_time = self.can_go_back();
        let back = self.back.take().filter(|_| in_time);
        // Asking for a seat that's mine changes nothing. There's no need when nothing can have moved me.
        let sure = back
            .as_ref()
            .is_some_and(|back| back.sure && self.only_in(&back.room));
        let back = back.map(|back| back.room);
        let sure = sure && self.now.at == back;
        self.stands = if sure { Stands::Mine } else { Stands::Again };
        self.change(|now| (now.wants, now.accepting) = (back, false));
        self.say_what_i_leave();
    }

    /// Another Xovê of mine is the one in use: what this one asked for before says nothing any more.
    fn step_back(&mut self) {
        (self.back, self.doubt) = (None, None);
        self.exits.clear();
        // It may have chosen that very room.
        let at = self.now.at.clone();
        self.late.retain(|late| Some(&late.room) != at.as_ref());
        self.change(|now| {
            (now.wants, now.accepting) = (None, false);
            // Nothing is being tried again.
            now.seat_problem = now.seat_problem.take().filter(|problem| problem.why != NO_ANSWER);
        });
        self.say_what_i_leave();
    }

    fn only_in(&self, room: &Code) -> bool {
        self.exits.iter().all(|exit| exit.room == *room)
    }

    fn exits(&mut self, room: &Code) {
        self.exits.retain(|exit| exit.room != *room);
        self.exits.push(Exit {
            room: room.clone(),
            seen: self.moved.unwrap_or_default(),
            took_over: self.unread.as_ref() == Some(room),
        });
        self.say_what_i_leave();
    }

    fn exits_no_more(&mut self, room: &Code) {
        self.exits.retain(|exit| exit.room != *room);
        self.say_what_i_leave();
    }

    fn is_exiting(&self, room: &Code) -> bool {
        self.exits.iter().any(|exit| exit.room == *room)
    }

    fn say_what_i_leave(&mut self) {
        let leaving = match &self.now.wants {
            None => self.exits.last().map(|exit| exit.room.clone()),
            Some(_) => self
                .now
                .leaving
                .clone()
                .filter(|leaving| self.is_exiting(leaving)),
        };
        self.change(|now| now.leaving = leaving);
    }

    async fn next_ask(&mut self) -> Option<Ask> {
        match self.held.pop_front() {
            Some(ask) => Some(ask),
            None => self.asked.recv().await,
        }
    }

    /// A call's answer. What ends the following doesn't wait for it: with no network that takes a while. Where I want
    /// to be shows at once, and the API is told after its answer to this.
    async fn during<T>(&mut self, call: impl Future<Output = T>) -> Result<T, End> {
        let mut call = pin!(call);
        loop {
            tokio::select! {
                answer = &mut call => return Ok(answer),
                ask = self.asked.recv() => match ask {
                    Some(
                        ask @ (Ask::ItsMe
                        | Ask::SetUp(_)
                        | Ask::MyBanner(..)
                        | Ask::MyProfile(..)
                        | Ask::AskedToJoin
                        | Ask::Settled(_)
                        | Ask::TryNow(_)),
                    ) => self.held.push_back(ask),
                    ask => self.keep_or_end(ask)?,
                }
            }
        }
    }

    fn hear(&mut self, event: Event) {
        if let Event::Room {
            change: Change::Left(code),
            ..
        } = &event
        {
            self.chat.send_if_modified(|chat| chat.stopped_typing(code));
        }
        let was = self.now.clone();
        // The first picture of a connection is how things are, never older than an answer.
        let first = was.link != Link::Live;
        let of_my_place = match &event {
            Event::Snapshot(_) => true,
            Event::Seat { room, seat, .. } => {
                *seat != Seat::Out || was.at.as_ref().is_none_or(|at| at == room)
            }
            _ => false,
        };
        let about = match &event {
            Event::Seat { room, .. } => Some(room.clone()),
            _ => None,
        };
        let (moved, by, started) = match &event {
            Event::Snapshot(whole) => (whole.moved, whole.by.as_deref(), whole.started),
            Event::Seat { moved, by, .. } => (*moved, by.as_deref(), 0),
            _ => (None, None, 0),
        };
        // Older than an answer: where I stand is known better.
        let old = !first && moved.is_some() && moved < self.moved;
        // Another Xovê of mine chose it, and nobody chose anything since.
        let elsewhere = !old && moved.is_some_and(|moved| moved > started) && by != Some(&*self.app);
        let news = self.moved.is_some() && moved > self.moved;
        let newer = elsewhere && news;
        // A call from here did it, after I gave up on it: no newer one had reached the API.
        let late = news && !elsewhere;
        if self.stands == Stands::Mine {
            self.restarted = false;
        }
        if started != 0 {
            self.restarted |= self.started != 0 && self.started != started;
            self.started = started;
        }
        if first {
            // The API can be another one now, or from before the marks.
            self.moved = moved.map(|moved| moved.max(started));
        } else {
            self.moved = self.moved.max(moved);
        }
        self.seen = self.seen.max(self.moved.unwrap_or_default());
        let gone = match &event {
            Event::RoomGone { code, .. } => Some(code.clone()),
            _ => None,
        };
        let put_out = match &event {
            Event::Seat {
                room, disconnected, ..
            } => *disconnected && [&was.at, &was.wants].iter().all(|is| is.as_ref() == Some(room)),
            _ => false,
        };
        self.doubt = self.doubt.take().map(|doubt| doubt.after(event.clone()));
        let mut now = was.clone().after(event);
        if old {
            (now.at, now.seat, now.room) = (was.at, was.seat, was.room);
            self.change(|then| *then = now);
            return;
        }
        if put_out {
            // Somebody chose it, so this doesn't go in again by itself.
            self.change(|then| *then = now);
            self.step_back();
            return;
        }
        if now.wants.as_ref().is_some_and(|room| now.is_closed(room)) && now.at != now.wants {
            // It closed: there's nothing to ask for, also once it's open again.
            self.change(|then| *then = now);
            self.step_back();
            return;
        }
        if let Some(room) = gone {
            now.wants = was.wants;
            self.change(|then| *then = now);
            self.has_no_place_in(&room);
            return;
        }
        if now.wants.is_none() && was.wants.is_some() {
            // Not a member any more.
            self.change(|then| *then = now);
            self.step_back();
            return;
        }
        if first || elsewhere {
            self.unread = None;
        }
        if of_my_place {
            self.by_another = elsewhere;
            // Where I stand is known again, whatever wasn't answered.
            now.seat_problem = now
                .seat_problem
                .filter(|problem| about.as_ref().is_some_and(|about| *about != problem.room));
            if first {
                (self.doubt, self.settles) = (None, None);
            }
            // After a taking over, that's still to be read, and the other one has it.
            let not_mine = [&now.wants, &self.unread];
            if let Some(at) = now.at.as_ref().filter(|_| late && !not_mine.contains(&&now.at)) {
                self.exits(at);
            }
            if elsewhere && self.asking() && now.at.is_some() {
                // What I ask for here still counts, and not where I was.
                self.back = self
                    .back
                    .take()
                    .filter(|back| now.at.as_ref() == Some(&back.room));
            }
            if now.wants.is_none() {
                self.doubt = None;
                if self.is_settling() {
                    self.doubt = Some(now.clone()).filter(|now| now.at.is_some());
                } else if now.at.is_some() && (first || now.at != was.at) {
                    self.is_late(&now);
                }
            } else if first && newer && self.stands == Stands::Mine && now.at == now.wants {
                // It went into this very room while I heard nothing. Joining the video again would take it away from there.
                self.change(|then| *then = now);
                self.step_back();
                return;
            } else if now.at == now.wants {
                self.doubt = None;
                self.is_explained();
                if first {
                    // The ask of a connection that was cut arrived all the same.
                    self.is_mine();
                }
            } else if self.stands != Stands::Mine {
                self.tells_late(now.at.as_ref());
                // Its page still shows the seat I had. What's said here is looked at when this isn't asked any more.
                self.doubt = Some(now.clone());
                if moved.is_none() && !self.is_settling() && now.at != was.at {
                    self.may_be_moved(now.at.as_ref());
                }
            } else if (first || moved.is_some()) && now.at.is_none() && !newer {
                // It restarted, I was away for too long, or the video was. Nobody chose it.
                self.stands = Stands::Again;
            } else if late {
                self.stands = Stands::Again;
            } else if newer || (elsewhere && now.at.is_some()) {
                self.change(|then| *then = now);
                self.step_back();
                return;
            } else if self.is_settling() || (now.at.is_none() && (self.can_be_late() || self.can_go_back())) {
                if !self.is_settling() {
                    // Out of this one is said before into which, or that there's no such room any more.
                    self.settles = Some(Instant::now() + SETTLES);
                }
                self.doubt = Some(now.clone());
                (now.at, now.seat, now.room) = (was.at.clone(), was.seat, was.room.clone());
            } else if self.is_late(&now) {
                self.stands = Stands::Again;
            } else {
                self.change(|then| *then = now);
                self.step_back();
                return;
            }
            if self.asking() && was.seated_in().is_some() && now.at != now.wants {
                // The seat shows as mine until the API answers, so the video stays. What was pressed in it doesn't.
                if !self.restarted {
                    self.now.stay.is_lost();
                }
                (now.at, now.seat, now.room) = (was.at, was.seat, was.room);
            }
        }
        self.change(|then| *then = now);
        self.say_what_i_leave();
    }

    /// I'm there, or out, because the API did a call it never answered. Each explains one move.
    fn is_late(&mut self, now: &Now) -> bool {
        let (moved, goes_in) = (now.at.as_ref().or(now.wants.as_ref()), now.at.is_some());
        if now.wants.is_none() && moved.is_some_and(|at| self.is_exiting(at)) {
            // It's being told already.
            return false;
        }
        self.late.retain(|late| Instant::now() < late.until);
        let one = |late: &Late| Some(&late.room) == moved && late.goes_in == goes_in;
        // Nowhere: it may have taken me into one that let me go at once.
        let any = || self.late.iter().position(|late| late.goes_in && !goes_in);
        let Some(late) = self
            .late
            .iter()
            .position(one)
            .or_else(any)
            .map(|at| self.late.remove(at))
        else {
            return false;
        };
        if goes_in {
            self.exits(&late.room);
        }
        true
    }

    /// I may be there because of a late call. It's told when I want no room, or the one I want says no.
    fn tells_late(&mut self, at: Option<&Code>) {
        self.late.retain(|late| Instant::now() < late.until);
        let late = |at: &&Code| self.late.iter().any(|late| late.goes_in && late.room == **at);
        if let Some(at) = at.filter(late) {
            self.exits(at);
        }
    }

    /// In a room I know nothing of, another Xovê of mine moved me: what I ask for here still counts, and not where I was.
    fn may_be_moved(&mut self, at: Option<&Code>) {
        let back = self.back.as_ref().map(|back| &back.room);
        if at.is_some_and(|at| !self.is_exiting(at) && back != Some(at)) {
            self.back = None;
        }
    }

    fn can_go_back(&self) -> bool {
        let until = self.back.as_ref().map(|back| back.until);
        until.is_some_and(|until| until.is_none_or(|until| Instant::now() < until))
    }

    fn can_be_late(&self) -> bool {
        let now = Instant::now();
        self.late.iter().any(|late| now < late.until)
    }

    fn asking(&self) -> bool {
        self.now.wants.is_some() && self.stands != Stands::Mine
    }

    fn is_settling(&self) -> bool {
        self.settles.is_some_and(|until| Instant::now() < until)
    }

    /// Nothing newer came. The API did a call late, or another Xovê of mine moved me and this one steps back.
    fn believe(&mut self) {
        self.settles = None;
        let Some(moved) = self.doubt.take() else { return };
        if self.asking() {
            self.may_be_moved(moved.at.as_ref());
            self.doubt = Some(moved);
            self.change(|_| {});
            return;
        }
        let late = self.is_late(&moved);
        if late && self.now.wants.is_some() {
            self.stands = Stands::Again;
            self.change(|_| {});
            return;
        }
        self.change(|now| (now.at, now.seat, now.room) = (moved.at, moved.seat, moved.room));
        if self.now.wants.is_some() {
            self.step_back();
        }
    }

    /// What I want is another thing now, so nothing waits to see if this was old news.
    fn heed(&mut self) {
        let Some(moved) = self.doubt.take() else { return };
        self.tells_late(moved.at.as_ref());
        if self.stands == Stands::Mine && moved.at != self.now.wants {
            // The API said yes to it, and this may be older.
            if let Some(room) = self.now.wants.clone() {
                self.exits(&room);
            }
            self.stands = Stands::Again;
        }
        self.change(|now| (now.at, now.seat, now.room) = (moved.at, moved.seat, moved.room));
    }

    /// With the full picture in hand, and only when the person asked to be in.
    fn needs_seat(&self) -> Option<Code> {
        let wants = self.now.wants.clone();
        wants.filter(|_| self.now.link == Link::Live && self.asking())
    }

    /// An ask that isn't about the seat ends this connection.
    fn keep_or_end(&mut self, ask: Option<Ask>) -> Result<(), End> {
        match ask {
            None => Err(End::Dropped),
            Some(Ask::SessionEnded) => Err(End::Failed(Problem::SignedOut)),
            Some(Ask::SignedIn(tell)) => Err(End::SignedIn(tell)),
            Some(Ask::SignOut) => Err(End::SignedOut),
            Some(Ask::Slept) => {
                self.slept();
                Err(End::Slept)
            }
            Some(Ask::BeenAway) if self.now.wants.is_none() && !self.away => {
                self.away = true;
                Err(End::Away)
            }
            Some(ask) => {
                self.keep(ask);
                Ok(())
            }
        }
    }

    /// Whoever hears of it finds the connection lost already, so nothing goes over what there was before.
    fn slept(&mut self) {
        self.waits.start_over();
        self.video = None;
        self.change(|now| {
            now.slept += 1;
            if now.link == Link::Live {
                now.link = Link::Cut;
            }
        });
    }

    /// What an ask changes before the API hears of it. The API is told as soon as it can be.
    fn keep(&mut self, ask: Ask) {
        self.pressed |= matches!(
            ask,
            Ask::Enter(_) | Ask::Accept(_) | Ask::GoOut(_) | Ask::TakeBack(_)
        );
        match ask {
            Ask::Enter(room) => self.choose(room),
            Ask::GoOut(room) => self.go_out(&room),
            Ask::TakeBack(room) => {
                // One that already said no isn't what I want any more, and nothing happens.
                if self.now.wants.as_ref() == Some(&room) {
                    self.leave(&room);
                    self.go_back();
                }
            }
            Ask::Accept(room) => {
                // One that isn't there any more takes nothing.
                if self.now.at.as_ref() == Some(&room) {
                    if self.now.wants.as_ref() != Some(&room) {
                        let new = self.now.wants.is_some() || !self.exits.is_empty();
                        self.stands = if new { Stands::Again } else { Stands::Mine };
                        self.back = None;
                    }
                    self.exits_no_more(&room);
                    self.change(|now| (now.wants, now.accepting) = (Some(room), true));
                }
            }
            Ask::Video(room, Some(connection)) => self.video = Some((room, connection)),
            Ask::Video(room, None) => self.video = self.video.take().filter(|(of, _)| *of != room),
            Ask::TakenOver(room) => {
                self.back = self.back.take().filter(|back| back.room != room);
                if self.now.wants.as_ref() == Some(&room) {
                    self.late.retain(|late| late.room != room);
                    self.step_back();
                    self.unread = Some(room.clone());
                    self.taken_over = Some(room);
                }
                self.change(|_| {});
            }
            Ask::SetUp(name) => self.change(|now| {
                if let Some(me) = &mut now.me {
                    (me.name, me.set_up) = (name, false);
                }
            }),
            Ask::MyBanner(whose, banner) => self.change(|now| now.with_banner(&whose, banner)),
            Ask::MyProfile(whose, mine) => self.change(|now| now.with_profile(&whose, *mine)),
            Ask::AskedToJoin => self.change(|now| {
                if let Some(me) = &mut now.me
                    && matches!(me.access, Access::None | Access::Declined)
                {
                    me.access = Access::Pending;
                }
            }),
            Ask::Unsay(number) => {
                self.chat.send_if_modified(|chat| chat.drop_failed(number));
            }
            Ask::React(number, emoji, on, tell) => {
                let mut touch = None;
                self.chat.send_if_modified(|chat| {
                    touch = chat.react(number, &emoji, on);
                    touch.is_some()
                });
                self.touch(touch, tell);
            }
            Ask::Delete(number, tell) => {
                let touch = self.chat.borrow().delete(number);
                self.touch(touch, tell);
            }
            Ask::Say(room, text, answers) => {
                if let Some(me) = &self.now.me {
                    let mark = random_word();
                    let wrote = self
                        .chat
                        .send_if_modified(|chat| chat.write(me, &room, text, answers, mark.clone()));
                    if wrote {
                        let _ = self.to_send.send(mark);
                    }
                }
            }
            Ask::SayAgain(number) => {
                let mut mark = None;
                self.chat.send_if_modified(|chat| {
                    mark = chat.again(number);
                    mark.is_some()
                });
                if let Some(mark) = mark {
                    let _ = self.to_send.send(mark);
                }
            }
            // For a wait that's already over, or a question already answered.
            Ask::TryNow(_) | Ask::ItsMe | Ask::BeenAway => {}
            Ask::Settled(tell) => drop(tell.send(())),
            Ask::SessionEnded | Ask::SignedIn(_) | Ask::SignOut | Ask::Slept => {
                unreachable!("they end the following")
            }
        }
    }

    fn choose(&mut self, room: Code) {
        if self.now.is_closed(&room) {
            return;
        }
        // As its page shows it, whatever the news is about to say.
        let there = self.now.at.as_ref() == Some(&room) && self.now.leaving.as_ref() != Some(&room);
        // Another Xovê of mine may be going into it, unheard of yet, and this is the newer choice. The API orders the two
        // when it's asked, and only one that says when I moved does.
        let sure_there = there && self.now.link == Link::Live && self.moved.is_none();
        self.heed();
        if self.now.wants.as_ref() == Some(&room) {
            if !sure_there && self.stands == Stands::Mine {
                self.stands = Stands::Again;
            }
        } else {
            let was = self.now.wants.clone();
            // The news can have me in it before any answer.
            let mine = self.stands != Stands::Asked || self.now.at == was;
            if let Some(was) = was
                .as_ref()
                .filter(|was| self.stands == Stands::Mine || self.now.at.as_ref() == Some(*was))
            {
                self.exits(was);
            }
            let back = match was {
                // It's where I am, and not only where I'd like to be.
                Some(room) if mine => Some(Back {
                    room,
                    sure: self.stands == Stands::Mine,
                    until: None,
                }),
                Some(_) => self.back.take(),
                None => None,
            };
            let returns = back.as_ref().is_some_and(|back| back.room == room);
            let sure = back
                .as_ref()
                .is_some_and(|back| returns && back.sure && self.only_in(&room));
            self.back = back.filter(|back| back.room != room);
            // Where the API already has me there's nothing to ask, unless that may be old news.
            self.stands = match () {
                () if sure_there && (sure || self.exits.is_empty()) && !self.is_settling() => Stands::Mine,
                () if there || returns => Stands::Again,
                () => Stands::Asked,
            };
            if self.now.leaving.as_ref() == Some(&room) && !self.by_another {
                // The seat there now is on its way out, and isn't the one I'll have. Another Xovê's stays.
                self.change(|now| now.stand(&room, Seat::Out));
            }
        }
        self.change(|now| {
            now.leaving = now.leaving.take().filter(|leaving| *leaving != room);
            (now.wants, now.seat_problem, now.accepting) = (Some(room), None, false);
        });
    }

    /// Out of it for good, also when I'm going somewhere else by now.
    fn go_out(&mut self, room: &Code) {
        self.back = self.back.take().filter(|back| back.room != *room);
        let only_asked = self.stands == Stands::Asked && self.now.at.as_ref() != Some(room);
        self.leave(room);
        if self.now.wants.as_ref() == Some(room) && only_asked {
            // I wasn't in it yet, so where I was stays mine.
            self.go_back();
        } else if self.now.wants.as_ref() == Some(room) {
            self.back = None;
            self.change(|now| now.wants = None);
        }
        self.say_what_i_leave();
    }

    /// Its page shows me out of it. The API is told, if it may have me there.
    fn leave(&mut self, room: &Code) {
        self.heed();
        let mine = self.now.wants.as_ref() == Some(room) && self.stands != Stands::Asked;
        if mine || self.now.at.as_ref() == Some(room) {
            self.exits(room);
        }
        if self.is_exiting(room) {
            self.change(|now| now.leaving = Some(room.clone()));
        }
        self.change(|now| (now.accepting, now.seat_problem) = (false, None));
    }

    /// Whoever looks hears of it only when something is different.
    fn change(&mut self, change: impl FnOnce(&mut Now)) {
        // A new start forgets everything but this: what was pressed before it is over.
        let stay = self.now.stay.clone();
        change(&mut self.now);
        self.now.stay = stay;
        self.now.follow_stay();
        self.now.before = self.back.as_ref().map(|back| back.room.clone());
        self.now.unconfirmed = self.asking() && self.now.seated_in().is_some();
        // First, so that whoever hears where I am finds its chat.
        self.chat.send_if_modified(|chat| chat.is_in(self.now.mine()));
        self.tell.send_if_modified(|now| {
            let new = *now != self.now;
            now.clone_from(&self.now);
            new
        });
    }
}

/// A no, in the API's words, apart from not getting an answer.
fn refusable<T>(answer: Result<T, Problem>) -> Result<Result<T, String>, Problem> {
    match answer {
        Ok(yes) => Ok(Ok(yes)),
        Err(Problem::Refused(why)) => Ok(Err(why)),
        Err(problem) => Err(problem),
    }
}

/// The news of what I did come this soon after its answer, or not at all.
const SETTLES: Duration = Duration::from_secs(3);
/// The API can still do a call this long after it was given up on.
const LATE: Duration = Duration::from_secs(60);
const NO_ANSWER: &str = "Xovê didn't answer. Trying again";

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        event::{Snapshot, Tell},
        now::Opening,
        press::Stay,
    };
    use bytes::Bytes;
    use std::{collections::VecDeque, sync::Mutex};

    mod presses;
    mod talks;
    mod types;
    mod writes;

    pub(crate) type Line = mpsc::UnboundedSender<Result<Bytes, Problem>>;

    /// A made-up API: it answers in the order given, and writes down what it was asked and when.
    #[derive(Clone)]
    pub(crate) struct MadeUp(Arc<Mutex<Script>>);

    struct Script {
        born: Instant,
        asked: Vec<(u64, String)>,
        me: VecDeque<Result<Me, Problem>>,
        confirmed: VecDeque<Problem>,
        /// Who I am takes as long as a call may.
        slow: bool,
        /// Comes with the next answer about who I am.
        gives_session: Option<String>,
        session: Option<String>,
        exited: VecDeque<Problem>,
        /// What each ask about a seat takes, at least.
        takes: Duration,
        streams: VecDeque<Result<Incoming, Problem>>,
        /// Which run of the app asked for each.
        runs: Vec<String>,
        seats: VecDeque<Result<Seat, Problem>>,
        /// What each call into a room or out of it says of when I moved. With nothing here, it's from before the marks.
        moves: VecDeque<Done<()>>,
        marks: Vec<Mark>,
        /// The answers to what's written. With nothing here, it's sent.
        said: VecDeque<Result<(), Problem>>,
        /// How long each takes.
        says_in: Duration,
        /// The answers to reactions and deletes, and how long each takes. With nothing here, it's done.
        touched: VecDeque<Result<(), Problem>>,
        touches_in: Duration,
        types: VecDeque<Result<bool, Problem>>,
        /// The answers to how long I talked, and how long each takes. With nothing here, it's counted.
        talks: VecDeque<Result<(), Problem>>,
        talks_in: Duration,
        /// The marks they came with.
        said_as: Vec<String>,
    }

    impl MadeUp {
        pub(crate) fn new() -> Self {
            Self(Arc::new(Mutex::new(Script {
                born: Instant::now(),
                asked: Vec::new(),
                me: VecDeque::new(),
                confirmed: VecDeque::new(),
                slow: false,
                gives_session: None,
                session: Some("first".into()),
                exited: VecDeque::new(),
                takes: Duration::ZERO,
                streams: VecDeque::new(),
                runs: Vec::new(),
                seats: VecDeque::new(),
                moves: VecDeque::new(),
                marks: Vec::new(),
                said: VecDeque::new(),
                says_in: Duration::ZERO,
                touched: VecDeque::new(),
                touches_in: Duration::ZERO,
                types: VecDeque::new(),
                talks: VecDeque::new(),
                talks_in: Duration::ZERO,
                said_as: Vec::new(),
            })))
        }

        async fn touch(&self) -> Result<(), Problem> {
            let (answer, takes) = {
                let mut s = self.0.lock().unwrap();
                (s.touched.pop_front(), s.touches_in)
            };
            tokio::time::sleep(takes).await;
            answer.unwrap_or(Ok(()))
        }

        fn note(&self, what: &str) {
            let mut s = self.0.lock().unwrap();
            let at = s.born.elapsed().as_secs();
            s.asked.push((at, what.into()));
        }

        /// The next connection, and the end that says things on it.
        pub(crate) fn will_connect(&self) -> Line {
            let (line, mut said) = mpsc::unbounded_channel();
            let incoming = futures_util::stream::poll_fn(move |cx| said.poll_recv(cx));
            self.0.lock().unwrap().streams.push_back(Ok(Box::pin(incoming)));
            line
        }

        pub(crate) fn will_say_who(&self, answer: Result<Me, Problem>) {
            self.0.lock().unwrap().me.push_back(answer);
        }

        pub(crate) fn has_session(&self, session: &str) {
            self.0.lock().unwrap().session = Some(session.into());
        }

        fn will_refuse(&self, problem: Problem) {
            self.0.lock().unwrap().streams.push_back(Err(problem));
        }

        fn will_seat(&self, answer: Result<Seat, Problem>) {
            self.0.lock().unwrap().seats.push_back(answer);
        }

        /// What it was asked, without when.
        fn asked(&self, only: &str) -> Vec<String> {
            let s = self.0.lock().unwrap();
            s.asked
                .iter()
                .filter(|(_, w)| w.starts_with(only))
                .map(|(_, w)| w.clone())
                .collect()
        }

        fn when(&self, only: &str) -> Vec<u64> {
            let s = self.0.lock().unwrap();
            s.asked
                .iter()
                .filter(|(_, w)| w.starts_with(only))
                .map(|(at, _)| *at)
                .collect()
        }

        fn takes(&self, takes: Duration) {
            self.0.lock().unwrap().takes = takes;
        }

        async fn takes_its_time(&self) {
            let takes = self.0.lock().unwrap().takes;
            if !takes.is_zero() {
                tokio::time::sleep(takes).await;
            }
        }

        fn seat(&self) -> Result<Seat, Problem> {
            let next = self.0.lock().unwrap().seats.pop_front();
            next.unwrap_or(Err(Problem::NotReached))
        }

        fn will_say(&self, moves: impl IntoIterator<Item = Done<()>>) {
            self.0.lock().unwrap().moves.extend(moves);
        }

        fn moves<T>(
            &self,
            mark: &Mark,
            answer: impl FnOnce() -> Result<T, Problem>,
        ) -> Result<Done<T>, Problem> {
            let next = {
                let mut s = self.0.lock().unwrap();
                s.marks.push(mark.clone());
                s.moves.pop_front()
            };
            match next {
                Some(Done::Outdated(moved)) => Ok(Done::Outdated(moved)),
                Some(Done::Yes((), moved)) => answer().map(|yes| Done::Yes(yes, moved)),
                None => answer().map(|yes| Done::Yes(yes, None)),
            }
        }

        /// What the app said it knew, with each call.
        fn seen(&self) -> Vec<u64> {
            self.0
                .lock()
                .unwrap()
                .marks
                .iter()
                .map(|mark| mark.seen)
                .collect()
        }
    }

    impl Server for MadeUp {
        async fn me(&self) -> Result<Me, Problem> {
            self.note("me");
            let (slow, given) = {
                let mut s = self.0.lock().unwrap();
                (s.slow, s.gives_session.take())
            };
            if slow {
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
            if given.is_some() {
                self.0.lock().unwrap().session = given;
            }
            match self.0.lock().unwrap().me.pop_front() {
                Some(answer) => answer,
                None => Ok(serde_json::from_str(ME).unwrap()),
            }
        }
        async fn events(&self, run: &str) -> Result<Incoming, Problem> {
            self.note("events");
            let next = {
                let mut s = self.0.lock().unwrap();
                s.runs.push(run.into());
                s.streams.pop_front()
            };
            next.unwrap_or(Err(Problem::NotReached))
        }
        async fn enter(&self, room: &str, video: Option<&str>, mark: &Mark) -> Result<Done<Seat>, Problem> {
            self.note(&format!("enter {room} {}", video.unwrap_or("-")));
            // As a real one: time enough for whoever looks to see what the app shows meanwhile.
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.takes_its_time().await;
            self.moves(mark, || self.seat())
        }
        async fn accept(&self, room: &str, mark: &Mark) -> Result<Done<Seat>, Problem> {
            self.note(&format!("accept {room}"));
            self.takes_its_time().await;
            self.moves(mark, || self.seat())
        }
        async fn exit(&self, room: &str, mark: &Mark) -> Result<Done<()>, Problem> {
            self.note(&format!("exit {room}"));
            self.takes_its_time().await;
            let problem = self.0.lock().unwrap().exited.pop_front();
            self.moves(mark, || problem.map_or(Ok(()), Err))
        }
        async fn react(&self, room: &str, message: &str, emoji: &str, on: bool) -> Result<(), Problem> {
            self.note(&format!("react {room} {message} {emoji} {on}"));
            self.touch().await
        }
        async fn typing(&self, room: &str, on: bool) -> Result<bool, Problem> {
            self.note(&format!("typing {room} {on}"));
            self.0.lock().unwrap().types.pop_front().unwrap_or(Ok(true))
        }
        async fn delete_message(&self, room: &str, message: &str) -> Result<(), Problem> {
            self.note(&format!("delete {room} {message}"));
            self.touch().await
        }
        async fn say(
            &self,
            room: &str,
            text: &Words,
            mark: &str,
            answers: Option<&str>,
        ) -> Result<Receipt, Problem> {
            let answers = answers.map_or(String::new(), |message| format!(" to {message}"));
            self.note(&format!("say {room} {}{answers}", text.as_str()));
            let (answer, takes, count) = {
                let mut s = self.0.lock().unwrap();
                s.said_as.push(mark.into());
                (s.said.pop_front(), s.says_in, s.said_as.len())
            };
            tokio::time::sleep(takes).await;
            answer.unwrap_or(Ok(())).map(|()| Receipt {
                message: format!("M{count}"),
                at: "2027-01-01T10:00:00Z".parse().unwrap(),
            })
        }
        async fn talked(&self, room: &str, seconds: u64) -> Result<(), Problem> {
            self.note(&format!("talked {room} {seconds}"));
            let (answer, takes) = {
                let mut s = self.0.lock().unwrap();
                (s.talks.pop_front(), s.talks_in)
            };
            tokio::time::sleep(takes).await;
            answer.unwrap_or(Ok(()))
        }
        async fn confirm(&self) -> Result<(), Problem> {
            self.note("confirm");
            self.0.lock().unwrap().confirmed.pop_front().map_or(Ok(()), Err)
        }
        fn sign_out(
            &self,
            talked: Option<(Code, u64)>,
            rooms: Vec<(Code, Mark)>,
        ) -> impl Future<Output = ()> + Send + 'static {
            self.forget();
            let api = self.clone();
            async move {
                if let Some((room, seconds)) = talked {
                    api.note(&format!("talked {room} {seconds}"));
                }
                rooms
                    .iter()
                    .for_each(|(room, _)| api.note(&format!("exit {room}")));
                tokio::time::sleep(Duration::from_millis(100)).await;
                api.note("sign out");
            }
        }
        fn session(&self) -> Option<String> {
            self.0.lock().unwrap().session.clone()
        }
        fn forget(&self) {
            self.0.lock().unwrap().session = None;
        }
    }

    const ME: &str = r#"{"code":"AAAAAAAA","name":"Ana","picture":null,"status":"MEMBER"}"#;

    fn say(line: &Line, name: &str, data: &str) {
        let _ = line.send(Ok(format!("event: {name}\ndata: {data}\n\n").into()));
    }

    pub(crate) const SOFA: &str = "SOFA";
    const GAMES: &str = "GAMES";

    /// A full picture with this many people in the sofa's room, and where I stand in it.
    pub(crate) fn picture(line: &Line, people: u32, seat: &str) {
        in_room(line, people, if seat == "null" { None } else { Some(SOFA) }, seat);
    }

    fn in_room(line: &Line, people: u32, room: Option<&str>, seat: &str) {
        picture_of(line, people, room, seat, None);
    }

    fn picture_of(line: &Line, people: u32, room: Option<&str>, seat: &str, moved: Option<(u64, u64, &str)>) {
        let moved = moved.map_or(String::new(), |(moved, started, by)| {
            format!(r#","moved":{moved},"by":"{by}","started":{started}"#)
        });
        let view = if seat == IN {
            r#"{"streams":[],"free":6,"watching":[],"here":[]}"#
        } else {
            "null"
        };
        let inside = room.map_or("null".into(), |room| {
            format!(r#"{{"room":"{room}","seat":{seat},"view":{view}}}"#)
        });
        let rooms = [(SOFA, people), (GAMES, 0)]
            .map(|(room, people)| format!(r#"{{"code":"{room}","name":"{room}","people":{people}}}"#));
        let rooms = rooms.join(",");
        say(
            line,
            "snapshot",
            &format!(r#"{{"me":{ME},"rooms":[{rooms}],"inside":{inside},"admin":null{moved}}}"#),
        );
    }

    fn seat(line: &Line, room: &str, status: &str) {
        say(line, "seat.updated", &format!(r#"{{"room":"{room}",{status}}}"#));
    }

    const IN: &str = r#"{"status":"in"}"#;

    pub(crate) fn following(api: &MadeUp) -> (Core, tokio::task::JoinHandle<()>) {
        // Each wait is a whole one, to be told by its seconds.
        let (core, work) = start_with(api.clone(), || 0.0);
        (core, tokio::spawn(work))
    }

    /// Lets this much of the made-up clock pass.
    pub(crate) async fn pass(seconds: u64) {
        tokio::time::sleep(Duration::from_millis(seconds * 1000 + 5)).await;
    }

    fn taken(core: &Core) -> Option<u32> {
        Some(core.now().borrow().rooms.first()?.people)
    }

    /// Which room it's about, and why.
    fn problem(now: &Now) -> Option<(&str, &str)> {
        let problem = now.seat_problem.as_ref()?;
        Some((&problem.room, &problem.why))
    }

    /// All of it but the stay, which counts on.
    fn known(core: &Core) -> Now {
        Now {
            stay: Stay::default(),
            ..core.now().borrow().clone()
        }
    }

    fn link(core: &Core) -> Link {
        core.now().borrow().link
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_picture_then_each_change() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        pass(0).await;
        assert_eq!((link(&core), taken(&core)), (Link::Connecting, None));
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!((link(&core), taken(&core)), (Link::Live, Some(1)));
        // Cut anywhere, a message is still one message.
        let _ = line.send(Ok("event: room.n".into()));
        let _ = line.send(Ok(
            "ow\ndata: {\"code\":\"SOFA\",\"people\":2,\"live\":false}\n\n".into(),
        ));
        pass(0).await;
        assert_eq!(taken(&core), Some(2));
        assert_eq!(api.asked(""), ["me", "events"], "following takes no seat");
    }

    #[tokio::test(start_paused = true)]
    async fn signed_out_nothing_more_is_asked() {
        // No session; or the session is refused at the stream.
        for at_stream in [false, true] {
            let api = MadeUp::new();
            if at_stream {
                api.will_refuse(Problem::SignedOut);
            } else {
                api.0.lock().unwrap().me.push_back(Err(Problem::SignedOut));
            }
            let (core, _work) = following(&api);
            pass(300).await;
            assert_eq!(known(&core), Now::signed_out(true));
            assert_eq!(api.when(""), vec![0; if at_stream { 2 } else { 1 }]);
            core.enter(SOFA.into());
            pass(300).await;
            assert!(api.asked("enter").is_empty());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn each_stream_says_which_run_of_the_app_it_is() {
        let run_of = async || {
            let api = MadeUp::new();
            let first = api.will_connect();
            let (core, _work) = following(&api);
            picture_of(&first, 1, None, IN, Some((0, 5, "")));
            pass(0).await;
            drop(first);
            let back = api.will_connect();
            pass(1).await;
            picture_of(&back, 1, None, IN, Some((0, 5, "")));
            api.will_say([Done::Yes((), Some(20))]);
            api.will_seat(Ok(Seat::In));
            core.enter(SOFA.into());
            pass(0).await;
            let s = api.0.lock().unwrap();
            assert_eq!((s.runs.len(), s.marks.len()), (2, 1));
            assert_eq!(s.runs[0], s.runs[1], "the same after a cut");
            assert_eq!(s.runs[0], *s.marks[0].app, "and the one its calls say");
            s.runs[0].clone()
        };
        let (one, another) = (run_of().await, run_of().await);
        assert_eq!(one.len(), 22);
        assert_ne!(one, another);
    }

    fn moved_to(line: &Line, room: &str, moved: u64) {
        seat(
            line,
            room,
            &format!(r#""status":"in","moved":{moved},"by":"my-other-one""#),
        );
    }

    #[tokio::test(start_paused = true)]
    async fn news_older_than_an_answer_is_ignored_and_newer_news_of_my_other_xove_is_believed() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture_of(&line, 1, None, IN, Some((10, 5, "my-other-one")));
        pass(0).await;
        api.will_say([Done::Yes((), Some(20))]);
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!(api.seen(), [10], "it says what it knew");

        moved_to(&line, "GAMES", 15);
        pass(0).await;
        assert_eq!(core.now().borrow().at.as_deref(), Some(SOFA));
        moved_to(&line, "GAMES", 30);
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.at.as_deref(), now.wants), (Some("GAMES"), None));
        pass(10).await;
        assert_eq!(
            api.asked("enter").len() + api.asked("exit").len(),
            1,
            "nothing is asked again"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn refused_as_too_old_a_room_still_wanted_is_asked_for_again() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture_of(&line, 1, None, IN, Some((0, 5, "")));
        pass(0).await;
        api.will_say([Done::Outdated(30), Done::Yes((), Some(40))]);
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!((api.asked("enter").len(), api.seen()), (2, vec![5, 30]));
        assert_eq!(core.now().borrow().at.as_deref(), Some(SOFA));
    }

    #[tokio::test(start_paused = true)]
    async fn going_out_too_late_leaves_my_other_xove_where_it_is() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture_of(&line, 1, None, IN, Some((0, 5, "")));
        pass(0).await;
        api.will_say([Done::Yes((), Some(20)), Done::Outdated(30)]);
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        api.takes(Duration::from_secs(1));
        core.go_out(SOFA.into());
        pass(0).await;
        moved_to(&line, SOFA, 30);
        pass(10).await;
        assert_eq!((api.asked("exit").len(), api.seen()), (1, vec![5, 20]));
        let now = core.now().borrow().clone();
        assert_eq!(
            (now.at.as_deref(), now.wants, now.leaving),
            (Some(SOFA), None, None)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_ends_midway_forgets_the_room() {
        // Found when connecting again, or by the first thing asked.
        for asking in [false, true] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 1, "null");
            pass(0).await;
            assert_eq!(link(&core), Link::Live);
            if asking {
                api.will_seat(Err(Problem::SignedOut));
                core.enter(SOFA.into());
            } else {
                api.0.lock().unwrap().me.push_back(Err(Problem::SignedOut));
                drop(line);
            }
            pass(300).await;
            assert_eq!(known(&core), Now::signed_out(true));
            assert_eq!(api.asked("me").len(), if asking { 1 } else { 2 });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn it_tries_again_later_each_time_and_starts_over_once_back() {
        let api = MadeUp::new();
        let first = api.will_connect();
        let (core, _work) = following(&api);
        picture(&first, 1, "null");
        pass(0).await;
        drop(first);
        pass(0).await;
        assert_eq!(
            (link(&core), taken(&core)),
            (Link::Cut, Some(1)),
            "the last room stays"
        );
        pass(100).await;
        assert_eq!(api.when("events"), [0, 1, 3, 7, 15, 31, 61, 91]);

        let back = api.will_connect();
        pass(30).await;
        picture(&back, 5, "null");
        pass(0).await;
        assert_eq!((link(&core), taken(&core)), (Link::Live, Some(5)));
        drop(back);
        pass(1).await;
        assert_eq!(
            api.when("events")[8..],
            [121, 131],
            "a second after the cut at 130"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn opened_without_a_connection_it_says_when_it_tries_again() {
        let api = MadeUp::new();
        let (core, _work) = following(&api);
        assert_eq!(core.now().borrow().opening(), Opening::First);
        pass(0).await;
        // Each wait is told as it is, and none is over 30 seconds.
        for seconds in [1, 2, 4, 8, 16, 30, 30] {
            let opening = core.now().borrow().opening();
            let Opening::Lost { again: Some(again) } = opening else {
                panic!("{opening:?} instead of a wait of {seconds}");
            };
            let left = again - Instant::now();
            assert_eq!(left.as_millis().div_ceil(1000), seconds);
            tokio::time::sleep(left + Duration::from_millis(5)).await;
        }
        let line = api.will_connect();
        pass(30).await;
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::Done);
    }

    #[tokio::test(start_paused = true)]
    async fn try_now_tries_once_and_the_waits_keep_growing() {
        let api = MadeUp::new();
        let (core, _work) = following(&api);
        pass(10).await;
        assert_eq!(api.when("events"), [0, 1, 3, 7]);
        // Pressed twice, it's still one try.
        core.try_now();
        core.try_now();
        pass(0).await;
        assert_eq!(api.when("events")[4..], [10]);
        pass(17).await;
        assert_eq!(api.when("events")[5..], [26], "16 seconds after the last");
    }

    #[tokio::test(start_paused = true)]
    async fn during_a_try_there_is_no_next_one() {
        let api = MadeUp::new();
        let (core, _work) = following(&api);
        pass(0).await;
        let line = api.will_connect();
        core.try_now();
        pass(0).await;
        // Connected, and the API hasn't said anything yet.
        assert_eq!(core.now().borrow().opening(), Opening::Lost { again: None });
        core.try_now();
        pass(0).await;
        assert_eq!(api.when("events").len(), 2);
        drop(line);
    }

    #[tokio::test(start_paused = true)]
    async fn once_loaded_no_drop_is_an_opening_again() {
        for (seat, end) in [("null", None), (IN, None), ("null", Some(Problem::TooMany(None)))] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 1, seat);
            pass(0).await;
            if let Some(end) = end {
                api.will_refuse(end);
            }
            drop(line);
            for _ in 0..100 {
                pass(1).await;
                assert_eq!(core.now().borrow().opening(), Opening::Done);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn silence_is_a_cut_and_a_heartbeat_is_not() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 1, "null");
        for _ in 0..10 {
            pass(25).await;
            let _ = line.send(Ok(":\n\n".into()));
        }
        pass(59).await;
        assert_eq!(link(&core), Link::Live);
        pass(1).await;
        assert_eq!(link(&core), Link::Cut);
    }

    #[tokio::test(start_paused = true)]
    async fn too_many_open_says_so_and_keeps_trying() {
        let api = MadeUp::new();
        api.will_refuse(Problem::TooMany(None));
        let line = api.will_connect();
        let (core, _work) = following(&api);
        pass(0).await;
        assert_eq!(link(&core), Link::TooMany);
        let opening = core.now().borrow().opening();
        assert!(matches!(opening, Opening::TooMany { again: Some(_) }));
        picture(&line, 1, "null");
        pass(1).await;
        assert_eq!(link(&core), Link::Live);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreadable_full_picture_is_a_cut() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 1, "null");
        say(&line, "snapshot", "{");
        pass(0).await;
        assert_eq!((link(&core), taken(&core)), (Link::Cut, Some(1)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_seat_is_asked_for_once_and_again_only_when_forgotten() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 0, "null");
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!(core.now().borrow().seat, Seat::In);
        core.video(SOFA.into(), Some("PA_1".into()));

        // A cut in which the API remembers me.
        let again = api.will_connect();
        drop(line);
        picture(&again, 1, IN);
        pass(1).await;
        assert_eq!(api.asked("enter"), ["enter SOFA -"]);

        // It restarted, and doesn't: it's told I'm still in the video room, which nothing makes me leave.
        let mut news = core.now();
        let work = tokio::spawn(async move {
            let _ = news.wait_for(|now| now.seat != Seat::In).await;
        });
        let restarted = api.will_connect();
        drop(again);
        api.will_seat(Ok(Seat::In));
        picture(&restarted, 0, "null");
        pass(1).await;
        assert_eq!(api.asked("enter"), ["enter SOFA -", "enter SOFA PA_1"]);
        assert!(!work.is_finished(), "my seat never looked lost");
        assert_eq!(core.now().borrow().seat, Seat::In);
    }

    #[tokio::test(start_paused = true)]
    async fn an_ask_during_a_cut_waits_for_the_full_picture() {
        let api = MadeUp::new();
        let (core, _work) = following(&api);
        pass(0).await;
        core.enter(SOFA.into());
        let line = api.will_connect();
        pass(1).await;
        assert!(api.asked("enter").is_empty());
        api.will_seat(Ok(Seat::Waiting { place: 3 }));
        picture(&line, 20, "null");
        pass(0).await;
        assert_eq!(core.now().borrow().seat, Seat::Waiting { place: 3 });

        // Turned down while cut: the place is given up as soon as the API is back.
        let back = api.will_connect();
        drop(line);
        pass(0).await;
        core.go_out(SOFA.into());
        picture(&back, 20, r#"{"status":"waiting","place":2}"#);
        pass(2).await;
        assert_eq!(api.asked("exit").len(), 1);
        assert_eq!(core.now().borrow().seat, Seat::Out);
        assert_eq!(api.asked("enter").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_is_accepted_or_exited() {
        for accept in [true, false] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 20, r#"{"status":"waiting","place":1}"#);
            seat(
                &line,
                SOFA,
                r#""status":"offered","until":"2026-12-26T12:00:00Z","seconds":60"#,
            );
            pass(0).await;
            assert_eq!(core.now().borrow().seat, Seat::Offered { seconds: 60 });
            if accept {
                api.will_seat(Ok(Seat::In));
                core.accept(SOFA.into());
            } else {
                core.go_out(SOFA.into());
            }
            pass(0).await;
            let now = core.now().borrow().clone();
            let seat = if accept { Seat::In } else { Seat::Out };
            assert_eq!((now.seat, now.seated_in().is_some()), (seat, accept));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn no_answer_about_the_seat_is_asked_again_and_a_no_is_not() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 0, "null");
        api.will_seat(Err(Problem::NotReached));
        api.will_seat(Err(Problem::NotReached));
        api.will_seat(Err(Problem::Refused("Members only".into())));
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!(problem(&core.now().borrow()), Some((SOFA, NO_ANSWER)));
        pass(50).await;
        assert_eq!(api.when("enter"), [0, 1, 3]);
        let now = core.now().borrow().clone();
        assert_eq!((problem(&now), &now.wants), (Some((SOFA, "Members only")), &None));
    }

    #[tokio::test(start_paused = true)]
    async fn someone_who_is_not_a_member_is_told_so_and_still_followed() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        let pending = ME.replace("MEMBER", "PENDING");
        say(
            &line,
            "snapshot",
            &format!(r#"{{"me":{pending},"rooms":null,"inside":null,"admin":null}}"#),
        );
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.me.unwrap().access, now.room), (Access::Pending, None));
        // Let in: the API says so, then sends the whole picture.
        say(&line, "access.updated", r#"{"status":"MEMBER"}"#);
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(taken(&core), Some(1));
        assert_eq!(api.asked(""), ["me", "events"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_refused_elsewhere_ends_everything() {
        for cut in [false, true] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 1, IN);
            pass(0).await;
            if cut {
                drop(line);
                pass(0).await;
            }
            core.session_ended();
            pass(300).await;
            assert_eq!(known(&core), Now::signed_out(true));
            assert_eq!(api.asked("me").len(), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_accepted_during_a_cut_is_taken_once_back() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        let offer = r#"{"status":"offered","until":"2026-12-26T12:00:00Z","seconds":60}"#;
        picture(&line, 20, offer);
        pass(0).await;
        let back = api.will_connect();
        drop(line);
        pass(0).await;
        core.accept(SOFA.into());
        api.will_seat(Err(Problem::Refused("No offer: it ran out".into())));
        picture(&back, 20, offer);
        pass(1).await;
        assert_eq!(api.asked("accept").len(), 1);
        let now = core.now().borrow().clone();
        assert_eq!(problem(&now), Some((SOFA, "No offer: it ran out")));
        assert!(!now.accepting);
        // The API's word on where I stand settles it.
        seat(&back, SOFA, r#""status":"waiting","place":4"#);
        pass(50).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.seat, now.seat_problem), (Seat::Waiting { place: 4 }, None));
        assert_eq!(api.asked("accept").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn turning_down_is_told_until_answered_and_entering_takes_it_back() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        let waiting = r#"{"status":"waiting","place":2}"#;
        picture(&line, 20, waiting);
        pass(0).await;
        api.0.lock().unwrap().exited.push_back(Problem::NotReached);
        core.go_out(SOFA.into());
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!(
            (now.seat, now.leaving.as_deref()),
            (Seat::Waiting { place: 2 }, Some(SOFA))
        );
        assert_eq!(problem(&now), Some((SOFA, NO_ANSWER)));
        pass(1).await;
        let now = core.now().borrow().clone();
        assert_eq!(
            (now.seat, now.leaving, api.asked("exit").len()),
            (Seat::Out, None, 2)
        );

        // Both during one cut: the last one counts, and nothing is said before the full picture.
        let back = api.will_connect();
        drop(line);
        pass(0).await;
        core.go_out(SOFA.into());
        core.enter(SOFA.into());
        pass(2).await;
        // Connected by now, with the picture still to come.
        core.go_out(SOFA.into());
        pass(0).await;
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!((api.asked("exit").len(), api.asked("enter").len()), (2, 0));
        api.will_seat(Ok(Seat::In));
        picture(&back, 1, "null");
        pass(0).await;
        assert_eq!((api.asked("exit").len(), api.asked("enter").len()), (2, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn taken_over_it_waits_for_the_person_to_enter_again() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 0, "null");
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        core.taken_over(SOFA.into());
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.seat, now.wants), (Seat::In, None));
        // Long after its news.
        pass(5).await;
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        assert_eq!(api.asked("enter").len(), 1, "the seat is still mine");
    }

    /// In the sofa's room, chosen here, with a seat.
    async fn on_the_sofa(api: &MadeUp) -> (Core, Line) {
        let line = api.will_connect();
        let (core, _work) = following(api);
        picture(&line, 0, "null");
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        picture(&line, 1, IN);
        pass(0).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        (core, line)
    }

    #[tokio::test(start_paused = true)]
    async fn choosing_another_room_leaves_the_first_whatever_it_still_says() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        core.video(SOFA.into(), Some("PA_1".into()));
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(0).await;
        // The first one's news, and a picture from before, come after the answer.
        seat(&line, SOFA, r#""status":"out""#);
        picture(&line, 1, IN);
        in_room(&line, 0, Some(GAMES), IN);
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!(now.seated_in().map(String::as_str), Some(GAMES));
        assert!(now.room.is_some());
        assert_eq!(
            api.asked("enter")[1..],
            ["enter GAMES -"],
            "the sofa's connection isn't one to this room"
        );
        assert!(api.asked("exit").is_empty(), "the API does it by itself");
    }

    #[tokio::test(start_paused = true)]
    async fn moved_by_another_xove_of_mine_this_one_steps_back() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        in_room(&line, 0, Some(GAMES), IN);
        pass(100).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.wants, now.at.as_deref()), (None, Some(GAMES)));
        assert_eq!(
            api.asked("enter").len(),
            1,
            "or they would pull me back and forth"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn put_out_of_the_room_by_someone_it_doesnt_go_in_again_by_itself() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        let before = core.now().borrow().stay.clone();
        seat(&line, SOFA, r#""status":"out","moved":9,"disconnected":true"#);
        pass(1).await;
        // The full picture comes right after.
        in_room(&line, 0, None, r#""status":"out""#);
        pass(30).await;
        let now = core.now().borrow().clone();
        assert_eq!((&now.wants, &now.at), (&None, &None));
        assert_eq!(api.asked("enter").len(), 1);
        assert!(matches!(&now.told[..], [(_, Tell::Disconnected { room, by_admin: false })] if room == SOFA));
        assert_ne!(now.stay, before, "nothing pressed in it counts any more");
        // I may come back.
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(1).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
    }

    fn restricted(line: &Line, kind: &str, until: Option<Timestamp>) {
        let until = until.map_or("null".into(), |until| format!("\"{until}\""));
        let restriction = format!(r#"{{"kind":"{kind}","until":{until},"reason":"A film"}}"#);
        let room = format!(r#"{{"code":"SOFA","name":"Sofa","picture":null,"restriction":{restriction}}}"#);
        say(line, "room.updated", &format!(r#"{{"room":{room}}}"#));
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_that_closes_puts_me_out_and_isnt_asked_for_until_its_open() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        restricted(&line, "closed", None);
        seat(
            &line,
            SOFA,
            r#""status":"out","moved":9,"disconnected":true,"byAdmin":true"#,
        );
        pass(30).await;
        let now = core.now().borrow().clone();
        assert_eq!((&now.wants, &now.at), (&None, &None));
        assert!(
            matches!(&now.told[..], [(_, Tell::Restricted { room, .. })] if room == SOFA),
            "told once, and not as if it were only me: {:?}",
            now.told
        );
        core.enter(SOFA.into());
        pass(1).await;
        assert_eq!(
            (core.now().borrow().wants.clone(), api.asked("enter").len()),
            (None, 1)
        );
        // Open again, nothing goes in by itself.
        let room = r#"{"room":{"code":"SOFA","name":"Sofa","picture":null}}"#;
        say(&line, "room.updated", room);
        pass(30).await;
        assert!(matches!(
            core.now().borrow().told.last(),
            Some((_, Tell::Lifted { .. }))
        ));
        assert_eq!(api.asked("enter").len(), 1);
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(1).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
    }

    #[tokio::test(start_paused = true)]
    async fn closed_while_nothing_was_heard_its_not_asked_for_again() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        restricted(&line, "closed", None);
        in_room(&line, 0, None, r#""status":"out""#);
        restricted(&line, "closed", None);
        pass(30).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!(api.asked("enter").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_restriction_thats_over_by_this_pcs_clock_is_over_and_told_once() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        let hour = jiff::SignedDuration::from_hours(1);
        restricted(&line, "sharing", Some(Timestamp::now() + hour));
        pass(1).await;
        assert!(core.now().borrow().no_sharing().is_some());
        restricted(&line, "sharing", Some(Timestamp::now() - hour));
        pass(1).await;
        assert!(core.now().borrow().no_sharing().is_none());
        // And the API's own word of it, later.
        let room = r#"{"room":{"code":"SOFA","name":"Sofa","picture":null}}"#;
        say(&line, "room.updated", room);
        pass(1).await;
        let now = core.now().borrow().clone();
        let lifted = now
            .told
            .iter()
            .filter(|(_, what)| matches!(what, Tell::Lifted { .. }));
        assert_eq!(lifted.count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_time_out_thats_over_by_this_pcs_clock_is_over() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        let times_out = |until: Timestamp| {
            let data = format!(r#"{{"room":"SOFA","until":"{until}","reason":null}}"#);
            say(&line, "time-out.updated", &data);
        };
        let hour = jiff::SignedDuration::from_hours(1);
        times_out(Timestamp::now() + hour);
        pass(1).await;
        assert!(core.now().borrow().timed_out().is_some());
        // A change of it, and the clock is past it.
        times_out(Timestamp::now() - hour);
        pass(1).await;
        assert!(core.now().borrow().timed_out().is_none());
        // And the API's word ends one before its time.
        times_out(Timestamp::now() + hour);
        say(
            &line,
            "time-out.updated",
            r#"{"room":"SOFA","until":null,"reason":null}"#,
        );
        pass(1).await;
        assert!(core.now().borrow().timed_out().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_that_is_gone_is_not_asked_for_again() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        say(&line, "room.gone", r#"{"code":"SOFA"}"#);
        seat(&line, SOFA, r#""status":"out""#);
        pass(100).await;
        let now = core.now().borrow().clone();
        assert_eq!((&now.wants, &now.at, now.seat), (&None, &None, Seat::Out));
        assert_eq!((now.rooms.len(), api.asked("enter").len()), (1, 1));
        assert!(matches!(&now.told[..], [(_, Tell::Gone { room, .. })] if room == SOFA));
        // One that went while nothing was heard is told too.
        let whole = Snapshot {
            me: now.me.clone().unwrap(),
            rooms: Some(vec![]),
            bans: vec![],
            inside: None,
            moved: None,
            by: None,
            started: 0,
        };
        let not_a_member = Snapshot {
            me: whole.me.clone(),
            rooms: None,
            bans: vec![],
            inside: None,
            moved: None,
            by: None,
            started: 0,
        };
        let out = now.clone().after(Event::Snapshot(Box::new(not_a_member)));
        assert_eq!((out.told.len(), out.rooms.len()), (1, 0), "not room by room");
        let now = now.after(Event::Snapshot(Box::new(whole)));
        assert!(matches!(now.told.last(), Some((2, Tell::Gone { room, .. })) if room == GAMES));
    }

    #[tokio::test(start_paused = true)]
    async fn refused_by_another_room_im_still_in_the_first() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.will_seat(Err(Problem::Refused("There's no room here".into())));
        core.enter(GAMES.into());
        pass(100).await;
        let now = core.now().borrow().clone();
        assert_eq!(now.seated_in().map(String::as_str), Some(SOFA));
        assert_eq!(
            problem(&now),
            Some((GAMES, "There's no room here")),
            "not of the sofa's"
        );
        assert_eq!((api.asked("enter").len(), api.asked("exit").len()), (2, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn joining_is_taken_back_at_any_moment() {
        // Before the API is told, while it answers a yes or a no, and while it doesn't.
        for moment in ["cut", "yes", "no", "lost"] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 0, "null");
            pass(0).await;
            let back = api.will_connect();
            match moment {
                "cut" => drop(line),
                "yes" => api.will_seat(Ok(Seat::In)),
                "no" => api.will_seat(Err(Problem::Refused("Members only".into()))),
                _ => api.will_seat(Err(Problem::NotReached)),
            }
            let mut news = core.now();
            let seated = tokio::spawn(async move {
                let _ = news.wait_for(|now| now.seated_in().is_some()).await;
            });
            core.enter(SOFA.into());
            if moment == "lost" {
                pass(0).await;
            } else {
                tokio::task::yield_now().await;
            }
            core.take_back(SOFA.into());
            let mut news = core.now();
            let shown = news.wait_for(|now| now.wants.is_none() || now.leaving == now.wants);
            shown.await.unwrap();
            picture(&back, 0, "null");
            pass(100).await;
            let now = core.now().borrow().clone();
            assert_eq!(
                (&now.wants, &now.at, &now.leaving),
                (&None, &None, &None),
                "{moment}"
            );
            assert_eq!((now.seat, now.seat_problem), (Seat::Out, None), "{moment}");
            assert!(!seated.is_finished(), "{moment}: the video was never asked for");
            assert!(api.asked("enter").len() <= 1, "{moment}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn joining_another_room_taken_back_im_in_the_first() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        for _ in 0..2 {
            api.will_seat(Ok(Seat::In));
        }
        core.enter(GAMES.into());
        tokio::task::yield_now().await;
        core.take_back(GAMES.into());
        pass(100).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        assert_eq!(api.asked("enter").last().unwrap(), "enter SOFA -");
        assert!(api.asked("exit").is_empty(), "the API does it by itself");
    }

    #[tokio::test(start_paused = true)]
    async fn taking_back_a_room_that_says_no_leaves_me_where_i_am() {
        for moment in ["before the no", "right after it", "twice"] {
            let api = MadeUp::new();
            let (core, _line) = on_the_sofa(&api).await;
            api.takes(Duration::from_secs(1));
            api.will_seat(Err(Problem::Refused("Members only".into())));
            // Taken back before the no, the sofa is asked for once more, as it changes nothing.
            api.will_seat(Ok(Seat::In));
            core.enter(GAMES.into());
            if moment == "right after it" {
                pass(3).await;
            } else {
                tokio::task::yield_now().await;
            }
            for _ in 0..if moment == "twice" { 2 } else { 1 } {
                core.take_back(GAMES.into());
            }
            pass(100).await;
            let now = core.now().borrow().clone();
            assert_eq!(now.seated_in().map(String::as_str), Some(SOFA), "{moment}");
            assert_eq!((&now.leaving, now.unconfirmed), (&None, false), "{moment}");
            assert!(api.asked("exit").is_empty(), "{moment}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_i_took_back_doesnt_keep_me_when_the_first_has_no_place_for_me_any_more() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.will_seat(Ok(Seat::In));
        api.will_seat(Err(Problem::Refused("Members only".into())));
        core.enter(GAMES.into());
        tokio::task::yield_now().await;
        core.take_back(GAMES.into());
        pass(100).await;
        let now = core.now().borrow().clone();
        assert_eq!((&now.wants, &now.at, now.seat), (&None, &None, Seat::Out));
        assert_eq!(problem(&now), Some((SOFA, "Members only")));
        assert_eq!(api.asked("exit"), ["exit GAMES"]);
    }

    /// In the games' room, long after its yes, having come from the sofa.
    async fn long_in_games(api: &MadeUp) -> (Core, Line) {
        let (core, line) = on_the_sofa(api).await;
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(0).await;
        in_room(&line, 1, Some(GAMES), IN);
        pass(30).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(GAMES));
        (core, line)
    }

    #[tokio::test(start_paused = true)]
    async fn the_room_before_is_forgotten_a_moment_after_the_next_says_yes() {
        // The API starts again, and doesn't answer about my room: I cancel. Or I'm not one of its people any more.
        for cancels in [true, false] {
            let api = MadeUp::new();
            let (core, line) = long_in_games(&api).await;
            let back = api.will_connect();
            drop(line);
            picture(&back, 0, "null");
            if !cancels {
                api.will_seat(Err(Problem::Refused("There's no room here".into())));
            }
            // For whatever else is asked.
            api.will_seat(if cancels {
                Err(Problem::NotReached)
            } else {
                Ok(Seat::In)
            });
            pass(1).await;
            if cancels {
                api.will_seat(Ok(Seat::In));
                core.take_back(GAMES.into());
            }
            pass(100).await;
            let now = core.now().borrow().clone();
            assert_eq!((now.wants, now.at), (None, None), "cancels: {cancels}");
            assert!(!api.asked("enter").iter().skip(2).any(|ask| ask.contains(SOFA)));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stepped_back_for_another_xove_nothing_of_before_is_gone_back_to() {
        for taken_over in [true, false] {
            for cancelled in [true, false] {
                let api = MadeUp::new();
                let (core, line) = on_the_sofa(&api).await;
                pass(10).await;
                if taken_over {
                    core.taken_over(SOFA.into());
                } else {
                    in_room(&line, 0, Some(GAMES), IN);
                }
                pass(10).await;
                api.takes(Duration::from_secs(1));
                api.will_seat(if cancelled {
                    Ok(Seat::In)
                } else {
                    Err(Problem::Refused("Members only".into()))
                });
                api.will_seat(Ok(Seat::In));
                core.enter("CLUB".into());
                pass(0).await;
                if cancelled {
                    core.take_back("CLUB".into());
                }
                pass(100).await;
                let moment = format!("taken over: {taken_over}, cancelled: {cancelled}");
                assert_eq!(core.now().borrow().wants, None, "{moment}");
                assert_eq!(api.asked("enter").len(), 2, "{moment}: it's the other one's");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn taken_over_while_my_seat_is_asked_for_again_the_other_one_keeps_it() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        let back = api.will_connect();
        drop(line);
        api.will_seat(Err(Problem::NotReached));
        picture(&back, 0, "null");
        pass(1).await;
        assert!(core.now().borrow().unconfirmed);
        core.taken_over(SOFA.into());
        pass(100).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!((api.asked("enter").len(), api.asked("exit").len()), (2, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn taken_over_during_a_call_its_answer_doesnt_put_the_other_one_out() {
        for (accepts, answers) in [(false, true), (false, false), (true, true), (true, false)] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa(&api).await;
            let answer = if answers {
                Ok(Seat::In)
            } else {
                Err(Problem::NotReached)
            };
            if accepts {
                pass(10).await;
                seat(
                    &line,
                    SOFA,
                    r#""status":"offered","until":"2026-12-26T12:00:00Z","seconds":60"#,
                );
                pass(0).await;
                api.takes(Duration::from_secs(5));
                api.will_seat(answer);
                core.accept(SOFA.into());
                pass(1).await;
                core.taken_over(SOFA.into());
                pass(10).await;
                seat(&line, SOFA, r#""status":"in""#);
            } else {
                let back = api.will_connect();
                drop(line);
                api.takes(Duration::from_secs(5));
                api.will_seat(answer);
                picture(&back, 0, "null");
                pass(2).await;
                core.taken_over(SOFA.into());
                pass(10).await;
                picture(&back, 1, IN);
                // It goes out for a moment.
                seat(&back, SOFA, r#""status":"out""#);
                pass(5).await;
                seat(&back, SOFA, r#""status":"in""#);
            }
            pass(100).await;
            let moment = format!("accepts: {accepts}, answers: {answers}");
            assert_eq!(core.now().borrow().wants, None, "{moment}");
            assert!(api.asked("exit").is_empty(), "{moment}: {:?}", api.asked(""));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn taken_over_during_a_call_for_another_room_im_not_left_in_that_one() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.takes(Duration::from_secs(5));
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(1).await;
        core.enter(SOFA.into());
        core.taken_over(SOFA.into());
        pass(100).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!(api.asked("exit"), ["exit GAMES"]);
    }

    #[tokio::test(start_paused = true)]
    async fn asked_for_again_after_being_taken_over_an_older_yes_isnt_enough() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.takes(Duration::from_secs(5));
        api.will_seat(Ok(Seat::In));
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(1).await;
        core.take_back(GAMES.into());
        core.taken_over(SOFA.into());
        pass(1).await;
        core.enter(GAMES.into());
        pass(100).await;
        assert_eq!(api.asked("enter")[1..], ["enter GAMES -", "enter GAMES -"]);
    }

    #[tokio::test(start_paused = true)]
    async fn when_the_room_says_no_what_shows_is_where_another_xove_went() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        for _ in 0..3 {
            api.will_seat(Err(Problem::NotReached));
        }
        api.will_seat(Err(Problem::Refused("Members only".into())));
        core.enter(GAMES.into());
        // The next try is 4 seconds after the third, and the last wait is over.
        pass(6).await;
        in_room(&line, 0, Some("DESK"), IN);
        pass(100).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!(core.now().borrow().at.as_deref(), Some("DESK"));
        assert!(!api.asked("exit").contains(&"exit DESK".to_owned()));
    }

    #[tokio::test(start_paused = true)]
    async fn gone_out_after_being_taken_over_an_older_yes_doesnt_keep_me_in() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.takes(Duration::from_secs(5));
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(1).await;
        core.enter(SOFA.into());
        core.taken_over(SOFA.into());
        pass(1).await;
        core.go_out(SOFA.into());
        pass(100).await;
        assert!(
            api.asked("exit").contains(&"exit SOFA".to_owned()),
            "{:?}",
            api.asked("")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn moved_by_another_xove_after_an_exit_without_an_answer_i_stay_there() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        api.0.lock().unwrap().exited.push_back(Problem::NotReached);
        core.go_out(SOFA.into());
        pass(0).await;
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(10).await;
        let entered = api.asked("enter").len();
        // Out of one is said before into the other.
        seat(&line, SOFA, r#""status":"out""#);
        seat(&line, "DESK", r#""status":"in""#);
        pass(10).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!(api.asked("enter").len(), entered);
    }

    #[tokio::test(start_paused = true)]
    async fn long_after_a_call_without_an_answer_another_xove_can_be_there() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        api.will_seat(Err(Problem::NotReached));
        core.enter(GAMES.into());
        pass(0).await;
        api.will_seat(Ok(Seat::In));
        core.take_back(GAMES.into());
        pass(10).await;
        core.go_out(SOFA.into());
        for _ in 0..5 {
            pass(20).await;
            line.send(Ok(":\n\n".into())).unwrap();
        }
        for _ in 0..2 {
            api.will_seat(Err(Problem::Refused("Members only".into())));
        }
        core.enter("CLUB".into());
        pass(1).await;
        seat(&line, GAMES, r#""status":"in""#);
        pass(0).await;
        core.enter("CLUB".into());
        pass(100).await;
        assert!(
            !api.asked("exit").contains(&"exit GAMES".to_owned()),
            "{:?}",
            api.asked("")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_i_was_only_going_back_to_isnt_told_im_out_of_it() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.takes(Duration::from_secs(5));
        api.will_seat(Ok(Seat::In));
        api.will_seat(Err(Problem::Refused("Members only".into())));
        core.enter(GAMES.into());
        pass(1).await;
        core.enter("CLUB".into());
        // The API has me in the games by now, and in no other.
        pass(5).await;
        core.enter(SOFA.into());
        core.enter(GAMES.into());
        core.go_out(GAMES.into());
        pass(100).await;
        assert_eq!(api.asked("exit"), ["exit GAMES"]);
    }

    #[tokio::test(start_paused = true)]
    async fn news_from_before_a_yes_says_nothing_after_it() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        api.will_seat(Err(Problem::NotReached));
        core.enter(GAMES.into());
        pass(0).await;
        in_room(&line, 0, Some("DESK"), IN);
        api.will_seat(Ok(Seat::In));
        api.will_seat(Err(Problem::Refused("Members only".into())));
        pass(2).await;
        // The connection was cut, so nothing newer came.
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(GAMES));
        core.enter("CLUB".into());
        pass(100).await;
        assert_eq!(core.now().borrow().at.as_deref(), Some(GAMES));
        assert_eq!(core.now().borrow().wants.as_deref(), Some(GAMES));
    }

    #[tokio::test(start_paused = true)]
    async fn where_older_news_has_me_is_asked_for_and_not_taken_for_true() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(0).await;
        // From before the yes, and its connection is cut before anything newer.
        in_room(&line, 0, Some("DESK"), IN);
        pass(0).await;
        let back = api.will_connect();
        drop(line);
        pass(0).await;
        api.will_seat(Err(Problem::Refused("Members only".into())));
        api.will_seat(Ok(Seat::In));
        core.enter("DESK".into());
        core.enter("CLUB".into());
        in_room(&back, 1, Some(GAMES), IN);
        pass(100).await;
        assert_eq!(core.now().borrow().wants.as_deref(), Some("DESK"));
        assert_eq!(api.asked("enter").last().unwrap(), "enter DESK -");
    }

    #[tokio::test(start_paused = true)]
    async fn stepped_back_nothing_says_its_being_tried_again() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        pass(10).await;
        seat(
            &line,
            SOFA,
            r#""status":"offered","until":"2026-12-26T12:00:00Z","seconds":60"#,
        );
        pass(0).await;
        for _ in 0..3 {
            api.will_seat(Err(Problem::NotReached));
        }
        core.accept(SOFA.into());
        // The next try is 4 seconds after the third.
        pass(3).await;
        assert!(core.now().borrow().seat_problem.is_some());
        core.taken_over(SOFA.into());
        pass(0).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!(core.now().borrow().seat_problem, None);
    }

    #[tokio::test(start_paused = true)]
    async fn tries_that_failed_dont_undo_a_real_move_once_im_in() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        for _ in 0..3 {
            api.will_seat(Err(Problem::NotReached));
        }
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(8).await;
        in_room(&line, 1, Some(GAMES), IN);
        pass(10).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(GAMES));
        // My other one goes out of it, and in again.
        let asked = || (api.asked("enter").len(), api.asked("exit").len());
        let before = asked();
        seat(&line, GAMES, r#""status":"out""#);
        pass(5).await;
        seat(&line, GAMES, r#""status":"in""#);
        pass(100).await;
        assert_eq!(core.now().borrow().wants, None);
        assert_eq!(asked(), before);
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_the_news_has_me_in_is_where_i_go_back_to() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        api.will_seat(Err(Problem::NotReached));
        core.enter(GAMES.into());
        pass(0).await;
        in_room(&line, 1, Some(GAMES), IN);
        api.will_seat(Err(Problem::Refused("Members only".into())));
        api.will_seat(Ok(Seat::In));
        pass(0).await;
        core.enter("CLUB".into());
        pass(100).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(GAMES));
    }

    #[tokio::test(start_paused = true)]
    async fn cancelled_after_another_xove_moved_me_it_stays_where_it_went() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        for _ in 0..3 {
            api.will_seat(Err(Problem::NotReached));
        }
        core.enter(GAMES.into());
        // The next try is 4 seconds after the third.
        pass(3).await;
        in_room(&line, 0, Some("DESK"), IN);
        pass(3).await;
        api.will_seat(Ok(Seat::In));
        core.take_back(GAMES.into());
        pass(100).await;
        assert_eq!(core.now().borrow().wants, None);
        assert!(!api.asked("enter").last().unwrap().contains(SOFA));
        assert!(!api.asked("exit").contains(&"exit DESK".to_owned()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_video_that_closes_during_a_call_isnt_sent_with_the_next() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        core.video(SOFA.into(), Some("PA_1".into()));
        api.takes(Duration::from_secs(2));
        api.will_seat(Ok(Seat::In));
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(1).await;
        core.video(SOFA.into(), None);
        core.enter(SOFA.into());
        pass(100).await;
        assert_eq!(api.asked("enter").last().unwrap(), "enter SOFA -");
    }

    /// In the sofa's room, at the API's move 20, with an API that says when I moved.
    async fn on_the_sofa_at_20(api: &MadeUp) -> (Core, Line) {
        let line = api.will_connect();
        let (core, _work) = following(api);
        picture_of(&line, 1, None, IN, Some((0, 5, "")));
        pass(0).await;
        api.will_say([Done::Yes((), Some(20))]);
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        (core, line)
    }

    fn mine(api: &MadeUp) -> String {
        api.0.lock().unwrap().marks[0].app.to_string()
    }

    #[tokio::test(start_paused = true)]
    async fn a_seat_that_ran_out_with_no_choice_of_mine_is_asked_for_again() {
        // The video server was away for longer than the API keeps a seat that nobody uses.
        for whole in [false, true] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa_at_20(&api).await;
            pass(50).await;
            api.will_say([Done::Yes((), Some(20))]);
            api.will_seat(Ok(Seat::In));
            let me = mine(&api);
            if whole {
                picture_of(&line, 0, None, IN, Some((20, 5, &me)));
            } else {
                seat(&line, SOFA, &format!(r#""status":"out","moved":20,"by":"{me}""#));
            }
            pass(0).await;
            assert_eq!(api.asked("enter").len(), 2, "whole picture: {whole}");
            assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn back_after_a_cut_my_other_xove_keeps_the_room_it_took_meanwhile() {
        for (by_another, moved) in [(true, 30), (false, 20)] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa_at_20(&api).await;
            let back = api.will_connect();
            drop(line);
            pass(0).await;
            let by = if by_another {
                "my-other-one".into()
            } else {
                mine(&api)
            };
            picture_of(&back, 1, Some(SOFA), IN, Some((moved, 5, &by)));
            pass(2).await;
            let now = core.now().borrow().clone();
            assert_eq!(now.at.as_deref(), Some(SOFA));
            assert_eq!(
                now.seated_in().is_none(),
                by_another,
                "its video would be taken away"
            );
            assert_eq!(api.asked("enter").len() + api.asked("exit").len(), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn entered_again_where_i_am_the_api_hears_of_it() {
        // My other Xovê can have gone in just before, and the connection that would say so can be dead.
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa_at_20(&api).await;
        api.will_say([Done::Yes((), Some(31))]);
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(1).await;
        assert_eq!(api.asked("enter").len(), 2);
        let now = core.now().borrow().clone();
        assert_eq!(now.seated_in().map(String::as_str), Some(SOFA));
        assert!(!now.unconfirmed);
    }

    #[tokio::test(start_paused = true)]
    async fn after_the_pc_slept_it_connects_again_at_once_and_asks_for_my_seat() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa_at_20(&api).await;
        core.video(SOFA.into(), Some("PA_1".into()));
        pass(0).await;
        // The stream still looks open, and says nothing more.
        let mut news = core.now();
        news.mark_unchanged();
        let back = api.will_connect();
        core.slept();
        news.changed().await.unwrap();
        let now = news.borrow_and_update().clone();
        assert_eq!((now.slept, now.link), (1, Link::Cut), "both in the same news");
        api.will_say([Done::Yes((), Some(20))]);
        api.will_seat(Ok(Seat::Waiting { place: 2 }));
        picture_of(&back, 20, None, IN, Some((20, 5, &mine(&api))));
        pass(1).await;
        assert_eq!(
            api.asked("enter"),
            ["enter SOFA -", "enter SOFA -"],
            "the connection to the video is dead too"
        );
        let now = core.now().borrow().clone();
        assert_eq!((now.link, now.seat), (Link::Live, Seat::Waiting { place: 2 }));
        assert_eq!((now.wants.as_deref(), now.seated_in()), (Some(SOFA), None));
        drop(line);
    }

    #[tokio::test(start_paused = true)]
    async fn asleep_during_a_call_it_leaves_that_connection_too() {
        for pressed in [false, true] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa_at_20(&api).await;
            api.takes(Duration::from_secs(5));
            api.will_seat(Err(Problem::NotReached));
            core.enter(GAMES.into());
            pass(1).await;
            if pressed {
                core.enter(SOFA.into());
            }
            let _back = api.will_connect();
            core.slept();
            pass(2).await;
            assert_eq!(api.asked("events").len(), 2, "pressed: {pressed}");
            drop(line);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn woken_during_a_long_wait_it_doesnt_wait_any_more() {
        let api = MadeUp::new();
        let (core, _work) = following(&api);
        pass(40).await;
        assert_eq!(api.when("events").last(), Some(&31));
        core.slept();
        pass(8).await;
        assert_eq!(
            api.when("events")[6..],
            [40, 41, 43, 47],
            "and the waits start over"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn sleep_never_signs_anyone_out_nor_answers_for_them() {
        // Asked who they are; and signed out.
        for asked in [true, false] {
            let api = MadeUp::new();
            let me = ME.replace("\"status\"", "\"confirm\":true,\"status\"");
            api.will_say_who(if asked {
                Ok(serde_json::from_str(&me).unwrap())
            } else {
                Err(Problem::SignedOut)
            });
            let (core, _work) = following(&api);
            pass(0).await;
            let before = core.now().borrow().opening();
            core.slept();
            pass(100).await;
            let now = core.now().borrow().clone();
            assert_eq!((now.opening(), now.slept), (before, 1), "and it's told");
            assert_eq!(api.asked(""), ["me"]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_that_opens_and_never_says_how_things_are_is_a_cut() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        for _ in 0..3 {
            pass(25).await;
            let _ = line.send(Ok(":\n\n".into()));
        }
        assert_eq!(link(&core), Link::Cut);
        assert!(api.asked("events").len() > 1);
    }

    #[tokio::test(start_paused = true)]
    async fn asked_for_twice_a_room_isnt_mine_yet() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.takes(Duration::from_secs(5));
        for _ in 0..2 {
            api.will_seat(Err(Problem::Refused("Members only".into())));
        }
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(1).await;
        core.enter(GAMES.into());
        core.enter("CLUB".into());
        pass(100).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_that_goes_before_it_answers_leaves_me_where_i_was() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        api.will_seat(Err(Problem::NotReached));
        core.enter(GAMES.into());
        pass(0).await;
        api.will_seat(Ok(Seat::In));
        say(&line, "room.gone", r#"{"code":"GAMES"}"#);
        pass(100).await;
        let now = core.now().borrow().clone();
        assert_eq!(now.seated_in().map(String::as_str), Some(SOFA));
        assert_eq!((now.seat_problem, now.unconfirmed), (None, false));
        assert_eq!(api.asked("enter GAMES").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_done_long_after_i_gave_up_on_it_is_put_right() {
        // Into a room I cancelled while in the sofa, or in none; and out of the sofa I came back to.
        for late in ["in", "in, from nowhere", "out"] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa(&api).await;
            if late != "in" {
                pass(10).await;
                if late == "out" {
                    api.0.lock().unwrap().exited.push_back(Problem::NotReached);
                }
                core.go_out(SOFA.into());
                pass(0).await;
                api.will_seat(if late == "out" {
                    Ok(Seat::In)
                } else {
                    Err(Problem::NotReached)
                });
                core.enter(if late == "out" { SOFA } else { GAMES }.into());
            } else {
                api.will_seat(Err(Problem::NotReached));
                core.enter(GAMES.into());
            }
            pass(0).await;
            if late != "out" {
                api.will_seat(Ok(Seat::In));
                core.take_back(GAMES.into());
            }
            pass(20).await;
            let (entered, exited) = (api.asked("enter").len(), api.asked("exit").len());
            // The API gets to it only now.
            api.will_seat(Ok(Seat::In));
            seat(&line, SOFA, r#""status":"out""#);
            if late != "out" {
                seat(&line, GAMES, r#""status":"in""#);
            }
            pass(100).await;
            let now = core.now().borrow().clone();
            let asked = (
                api.asked("enter").len() - entered,
                api.asked("exit").len() - exited,
            );
            if late == "in, from nowhere" {
                assert_eq!((now.wants, now.at, asked), (None, None, (0, 1)), "{late}");
            } else {
                assert_eq!(now.seated_in().map(String::as_str), Some(SOFA), "{late}");
                assert_eq!(asked, (1, 0), "{late}: once");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn every_press_shows_at_once_while_the_api_still_answers_the_last() {
        let slow = Duration::from_secs(5);
        let offer = r#"{"status":"offered","until":"2026-12-26T12:00:00Z","seconds":60}"#;
        let offered = async || {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 20, offer);
            pass(0).await;
            api.takes(slow);
            (api, core, line)
        };
        // Declined while it's being taken: out of it, and told after the answer.
        let (api, core, _line) = offered().await;
        api.will_seat(Ok(Seat::In));
        core.accept(SOFA.into());
        pass(1).await;
        assert!(core.now().borrow().accepting);
        core.go_out(SOFA.into());
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.accepting, now.leaving.as_deref()), (false, Some(SOFA)));
        assert!(api.asked("exit").is_empty(), "in their order");
        pass(20).await;
        assert_eq!(api.asked("exit"), ["exit SOFA"]);
        assert_eq!(core.now().borrow().seat, Seat::Out);

        // Taken while another room answers.
        let (api, core, _line) = offered().await;
        api.will_seat(Err(Problem::Refused("Members only".into())));
        api.will_seat(Ok(Seat::In));
        core.enter(GAMES.into());
        pass(1).await;
        core.accept(SOFA.into());
        pass(0).await;
        assert!(core.now().borrow().accepting);
        pass(20).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));

        // Out, and in again: not in on the way, as that seat is going.
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        api.takes(slow);
        core.go_out(SOFA.into());
        pass(1).await;
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.wants.as_deref(), &now.leaving), (Some(SOFA), &None));
        assert!(now.seated_in().is_none());
        pass(20).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));

        // Another room while one answers.
        for _ in 0..2 {
            api.will_seat(Ok(Seat::In));
        }
        core.enter(GAMES.into());
        pass(1).await;
        core.enter(SOFA.into());
        pass(0).await;
        assert_eq!(core.now().borrow().wants.as_deref(), Some(SOFA));
        pass(20).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
    }

    #[tokio::test(start_paused = true)]
    async fn a_seat_the_api_lost_is_unconfirmed_until_it_gives_it_back() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        assert!(!core.now().borrow().unconfirmed);
        api.takes(Duration::from_secs(5));
        api.will_seat(Ok(Seat::In));
        let back = api.will_connect();
        drop(line);
        pass(1).await;
        picture(&back, 0, "null");
        pass(1).await;
        let now = core.now().borrow().clone();
        assert!(now.seated_in().is_some() && now.unconfirmed);
        pass(5).await;
        let now = core.now().borrow().clone();
        assert!(now.seated_in().is_some() && !now.unconfirmed);
    }

    /// What I capture belongs to one stay, and whoever holds it may look late: only the last news is there then.
    #[tokio::test(start_paused = true)]
    async fn a_stay_lasts_through_a_cut_and_a_new_role_and_ends_with_the_seat_or_the_person() {
        for (what, lasts) in [
            ("nothing", true),
            ("a cut", true),
            ("another role", true),
            ("another name", true),
            ("out and in", false),
            ("another room and back", false),
            ("taken out and in", false),
            ("signed in again", false),
        ] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa(&api).await;
            let before = core.now().borrow().stay.clone();
            let mut back = None;
            (0..3).for_each(|_| api.will_seat(Ok(Seat::In)));
            match what {
                "a cut" => {
                    back = Some(api.will_connect());
                    drop(line);
                    pass(2).await;
                }
                "another role" => say(
                    &line,
                    "room.updated",
                    r#"{"room":{"code":"SOFA","name":"SOFA","picture":null,"role":"MODERATOR"}}"#,
                ),
                "another name" => say(
                    &line,
                    "person.changed",
                    r#"{"code":"AAAAAAAA","name":"Bia","picture":null}"#,
                ),
                "out and in" => {
                    core.go_out(SOFA.into());
                    core.enter(SOFA.into());
                }
                "another room and back" => {
                    core.enter(GAMES.into());
                    core.enter(SOFA.into());
                }
                "taken out and in" => {
                    pass(5).await;
                    seat(&line, SOFA, r#""status":"out""#);
                    pass(5).await;
                    core.enter(SOFA.into());
                }
                "signed in again" => {
                    back = Some(api.will_connect());
                    core.signed_in().await;
                    core.enter(SOFA.into());
                }
                _ => {}
            }
            if let Some(line) = &back {
                picture(line, 1, IN);
            }
            pass(5).await;
            let now = core.now().borrow().clone();
            assert_eq!(now.seated_in().map(String::as_str), Some(SOFA), "{what}");
            assert_eq!(now.stay == before, lasts, "{what}");
        }
    }

    /// It shows as mine all along, so only the stay tells.
    #[tokio::test(start_paused = true)]
    async fn a_seat_the_api_took_ends_the_stay_and_one_it_forgot_by_restarting_doesnt() {
        for (what, lasts) in [
            ("it restarted", true),
            ("it ran out during a cut", false),
            ("it ran out", false),
        ] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa_at_20(&api).await;
            let before = core.now().borrow().stay.clone();
            let me = mine(&api);
            api.takes(Duration::from_secs(5));
            api.will_say([Done::Yes((), Some(120))]);
            api.will_seat(Ok(Seat::In));
            let back = api.will_connect();
            if what == "it ran out" {
                seat(&line, SOFA, &format!(r#""status":"out","moved":20,"by":"{me}""#));
            } else {
                drop(line);
                let (moved, started) = if lasts { (0, 100) } else { (20, 5) };
                picture_of(&back, 0, None, IN, Some((moved, started, "")));
            }
            pass(2).await;
            let now = core.now().borrow().clone();
            assert!(
                now.unconfirmed && now.seated_in().is_some(),
                "{what}: not answered yet"
            );
            assert_eq!(now.stay == before, lasts, "{what}");
            pass(10).await;
            let now = core.now().borrow().clone();
            assert!(
                !now.unconfirmed && now.seated_in().is_some(),
                "{what}: given back"
            );
            assert_eq!(now.stay == before, lasts, "{what}, and given back");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn back_to_the_first_at_once_whatever_the_old_news_say() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        for room in [GAMES, SOFA] {
            api.will_seat(Ok(Seat::In));
            core.enter(room.into());
        }
        pass(0).await;
        // Of the first time there, of the second room, and then of now.
        picture(&line, 1, IN);
        in_room(&line, 0, Some(GAMES), IN);
        pass(1).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        picture(&line, 1, IN);
        pass(100).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        assert_eq!(api.asked("enter").last().unwrap(), "enter SOFA -");
    }

    #[tokio::test(start_paused = true)]
    async fn out_and_in_again_at_once_whatever_the_old_news_say() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        core.go_out(SOFA.into());
        pass(0).await;
        picture(&line, 1, IN);
        pass(0).await;
        api.will_seat(Ok(Seat::In));
        core.enter(SOFA.into());
        pass(0).await;
        seat(&line, SOFA, r#""status":"out""#);
        picture(&line, 1, IN);
        pass(100).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        assert_eq!(api.asked("enter").len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn moved_right_after_an_answer_is_believed_a_moment_later() {
        let api = MadeUp::new();
        let (core, line) = on_the_sofa(&api).await;
        in_room(&line, 0, Some(GAMES), IN);
        pass(1).await;
        assert_eq!(core.now().borrow().seated_in().map(String::as_str), Some(SOFA));
        pass(3).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.wants, now.at.as_deref()), (None, Some(GAMES)));
    }

    #[tokio::test(start_paused = true)]
    async fn another_xove_that_leaves_or_moves_takes_this_one_out_of_the_queue_too() {
        for status in [r#""status":"waiting","place":2"#, r#""status":"in""#] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa(&api).await;
            seat(&line, SOFA, status);
            pass(10).await;
            seat(&line, SOFA, r#""status":"out""#);
            pass(100).await;
            let now = core.now().borrow().clone();
            assert_eq!((now.wants, now.at), (None, None), "{status}");
            assert_eq!(api.asked("enter").len(), 1, "it would pull the other one back");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn going_out_gives_the_seat_up() {
        let api = MadeUp::new();
        let (core, _line) = on_the_sofa(&api).await;
        core.go_out(SOFA.into());
        pass(100).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.wants, now.at, now.seat), (None, None, Seat::Out));
        assert_eq!((api.asked("exit").len(), api.asked("enter").len()), (1, 1));
    }

    fn who(confirm: bool) -> Result<Me, Problem> {
        let mut me: Me = serde_json::from_str(ME).unwrap();
        me.confirm = confirm;
        Ok(me)
    }

    #[tokio::test(start_paused = true)]
    async fn asked_who_it_is_nothing_is_followed_before_the_answer() {
        let api = MadeUp::new();
        api.will_say_who(who(true));
        api.will_say_who(who(true));
        api.0.lock().unwrap().confirmed.push_back(Problem::NotReached);
        let line = api.will_connect();
        let (core, _work) = following(&api);
        pass(500).await;
        assert_eq!(core.now().borrow().opening(), Opening::WhoIsIt);
        assert_eq!(api.asked(""), ["me"]);
        // An answer the API didn't hear is a lost connection, and it's asked again.
        core.its_me();
        pass(0).await;
        assert!(matches!(
            core.now().borrow().opening(),
            Opening::Lost { again: Some(_) }
        ));
        pass(1).await;
        assert_eq!(core.now().borrow().opening(), Opening::WhoIsIt);
        core.its_me();
        pass(0).await;
        assert_eq!(
            core.now().borrow().opening(),
            Opening::WhoIsIt,
            "until there's something to show"
        );
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::Done);
        assert_eq!(api.asked(""), ["me", "confirm", "me", "confirm", "events"]);
    }

    #[tokio::test(start_paused = true)]
    async fn with_the_window_closed_for_days_it_asks_who_it_is_by_itself() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::Done);
        core.been_away();
        pass(500).await;
        assert_eq!(core.now().borrow().opening(), Opening::WhoIsIt);
        assert_eq!(api.asked("events").len(), 1, "nothing is followed meanwhile");
        // Said twice, it's asked once. A sleep doesn't answer it.
        core.been_away();
        core.slept();
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::WhoIsIt);
        let line = api.will_connect();
        core.its_me();
        pass(0).await;
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::Done);
        assert_eq!(api.asked("confirm").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn who_it_is_is_asked_before_the_first_connection_and_never_in_a_room() {
        let api = MadeUp::new();
        let (core, work) = starting(api.clone(), || 0.0, true);
        let _work = tokio::spawn(work);
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::WhoIsIt);
        assert!(api.asked("events").is_empty());

        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 1, "null");
        pass(0).await;
        core.enter(SOFA.into());
        core.been_away();
        pass(0).await;
        assert_eq!(core.now().borrow().opening(), Opening::Done);
    }

    #[tokio::test(start_paused = true)]
    async fn asked_again_after_a_long_time_away_the_app_waits_too() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 1, "null");
        pass(0).await;
        api.will_say_who(who(true));
        drop(line);
        pass(1).await;
        assert_eq!(core.now().borrow().opening(), Opening::WhoIsIt);
    }

    #[tokio::test(start_paused = true)]
    async fn signed_in_again_it_starts_from_nothing() {
        // After a session that ended, over one that still works, and while the API can't be reached.
        for before in ["ended", "live", "cut"] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 7, IN);
            pass(0).await;
            core.enter(SOFA.into());
            pass(0).await;
            match before {
                "ended" => core.session_ended(),
                "cut" => drop(line),
                _ => {}
            }
            pass(0).await;
            api.has_session("second");
            let line = api.will_connect();
            core.signed_in().await;
            let now = core.now().borrow().clone();
            assert_eq!((now.room, now.wants, now.loaded), (None, None, false), "{before}");
            pass(0).await;
            picture(&line, 2, "null");
            pass(0).await;
            assert_eq!((link(&core), taken(&core)), (Link::Live, Some(2)), "{before}");
            assert!(api.asked("enter").is_empty(), "{before}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_no_for_the_session_before_leaves_the_new_one_alone() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 1, "null");
        pass(0).await;
        api.has_session("second");
        core.session_ended();
        let line = api.will_connect();
        pass(0).await;
        picture(&line, 3, "null");
        pass(0).await;
        assert_eq!((link(&core), taken(&core)), (Link::Live, Some(3)));
        assert_eq!(api.session().as_deref(), Some("second"));
    }

    #[tokio::test(start_paused = true)]
    async fn signing_out_works_at_any_moment_and_says_nothing_ended() {
        for moment in ["live", "cut", "asked who", "during a try"] {
            let api = MadeUp::new();
            api.0.lock().unwrap().slow = moment == "during a try";
            if moment == "asked who" {
                api.will_say_who(who(true));
            }
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 1, "null");
            pass(0).await;
            if moment == "cut" {
                drop(line);
                pass(0).await;
            }
            core.sign_out();
            let mut news = core.now();
            news.wait_for(|now| now.link == Link::SignedOut).await.unwrap();
            assert_eq!(api.session(), None, "{moment}: gone before anyone hears of it");
            assert!(api.asked("sign out").is_empty());
            core.settled().await;
            assert_eq!(api.asked("sign out").len(), 1, "{moment}");
            pass(100).await;
            assert_eq!(known(&core), Now::signed_out(false), "{moment}");
            assert_eq!(api.asked("sign out").len(), 1);
            assert_eq!(api.when("").last(), Some(&0), "{moment}: nothing after it");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn signing_out_leaves_my_own_seat_first_and_never_another_xoves() {
        for (moment, asked) in [
            ("in", vec!["exit SOFA", "sign out"]),
            ("changing", vec!["exit GAMES", "exit SOFA", "sign out"]),
            ("cut", vec!["exit SOFA", "sign out"]),
            ("taken over", vec!["sign out"]),
        ] {
            let api = MadeUp::new();
            let (core, line) = on_the_sofa(&api).await;
            match moment {
                "changing" => {
                    api.takes(Duration::from_secs(5));
                    core.enter(GAMES.into());
                }
                "cut" => drop(line),
                "taken over" => core.taken_over(SOFA.into()),
                _ => {}
            }
            pass(0).await;
            core.sign_out();
            core.settled().await;
            let all = api.asked("");
            assert_eq!(all[all.len() - asked.len()..], asked, "{moment}");
            assert_eq!(api.asked("exit").len(), asked.len() - 1, "{moment}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn while_i_change_rooms_only_one_i_was_in_here_is_still_mine() {
        // Here, or in another Xovê of mine.
        for here in [true, false] {
            let api = MadeUp::new();
            let (core, _line) = on_the_sofa(&api).await;
            if !here {
                core.taken_over(SOFA.into());
                pass(1).await;
            }
            api.takes(Duration::from_secs(5));
            api.will_seat(Ok(Seat::In));
            core.enter(GAMES.into());
            pass(1).await;
            let now = core.now().borrow().clone();
            assert_eq!((now.at.as_deref(), now.seat), (Some(SOFA), Seat::In));
            assert_eq!(now.mine().map(String::as_str), here.then_some(SOFA));
            pass(10).await;
            assert_eq!(core.now().borrow().mine().map(String::as_str), Some(GAMES));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn with_no_session_at_first_nothing_ended() {
        let api = MadeUp::new();
        api.forget();
        api.will_say_who(Err(Problem::SignedOut));
        let (core, _work) = following(&api);
        pass(0).await;
        assert_eq!(known(&core), Now::signed_out(false));

        // Nor when the API's no brings a session of nobody.
        let api = MadeUp::new();
        api.forget();
        api.0.lock().unwrap().gives_session = Some("nobody".into());
        api.will_say_who(Err(Problem::SignedOut));
        api.will_say_who(Err(Problem::SignedOut));
        let (core, _work) = following(&api);
        pass(0).await;
        assert_eq!(known(&core), Now::signed_out(false));
        assert_eq!(api.session(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_asked_during_a_call_is_done_after_it() {
        let api = MadeUp::new();
        api.0.lock().unwrap().slow = true;
        let line = api.will_connect();
        let (core, _work) = following(&api);
        pass(1).await;
        core.enter(SOFA.into());
        core.settled().await;
        api.will_seat(Ok(Seat::In));
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(core.now().borrow().seat, Seat::In);
    }

    #[tokio::test(start_paused = true)]
    async fn it_ends_when_nobody_is_interested() {
        let api = MadeUp::new();
        let _line = api.will_connect();
        let (core, work) = following(&api);
        pass(0).await;
        drop(core);
        pass(0).await;
        assert!(work.is_finished());
    }

    fn whole(line: &Line, status: &str, set_up: bool) {
        let me = format!(
            r#"{{"code":"AAAAAAAA","name":"Ana","picture":null,"status":"{status}","setUp":{set_up}}}"#
        );
        say(
            line,
            "snapshot",
            &format!(r#"{{"me":{me},"rooms":null,"inside":null,"admin":null}}"#),
        );
    }

    #[tokio::test(start_paused = true)]
    async fn someone_new_asks_waits_is_let_in_and_sets_up_their_profile_once() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        let now = async || {
            pass(0).await;
            core.now().borrow().opening()
        };
        whole(&line, "NONE", false);
        assert_eq!(now().await, Opening::MayAsk { declined: false });
        core.asked_to_join();
        assert_eq!(now().await, Opening::Asked);
        say(&line, "access.updated", r#"{"status":"DECLINED"}"#);
        assert_eq!(now().await, Opening::MayAsk { declined: true });
        core.asked_to_join();
        assert_eq!(now().await, Opening::Asked);
        // The room isn't shown for a moment before the profile: that comes with the full picture.
        say(&line, "access.updated", r#"{"status":"MEMBER"}"#);
        assert_eq!(now().await, Opening::Asked);
        whole(&line, "MEMBER", true);
        assert_eq!(now().await, Opening::SetUp);
        // Asked before the answer, and heard after it.
        core.asked_to_join();
        assert_eq!(now().await, Opening::SetUp);
        // A lost connection isn't a step back.
        drop(line);
        assert_eq!(now().await, Opening::SetUp);
        core.set_up("Ana Lu".into());
        assert_eq!(now().await, Opening::Done);
        assert_eq!(core.now().borrow().me.as_ref().unwrap().name, "Ana Lu");
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_banner_stays_when_something_else_of_mine_changes() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        whole(&line, "MEMBER", true);
        pass(0).await;
        let mine = Banner {
            pixels: true,
            ..Banner::default()
        };
        let code: Code = serde_json::from_str("\"AAAAAAAA\"").unwrap();
        core.my_banner(code, mine.clone());
        say(
            &line,
            "person.changed",
            r#"{"code":"AAAAAAAA","name":"Ana","picture":"/api/p2"}"#,
        );
        pass(0).await;
        let me = || core.now().borrow().me.clone().unwrap();
        assert_eq!(
            (me().banner, me().picture.as_deref()),
            (mine.clone(), Some("/api/p2"))
        );
        // An answer that comes once someone else is there isn't theirs.
        let hers: Code = serde_json::from_str("\"BBBBBBBB\"").unwrap();
        core.my_banner(hers, Banner::default());
        pass(0).await;
        assert_eq!(me().banner, mine);
    }

    #[tokio::test(start_paused = true)]
    async fn what_i_saved_on_my_profile_is_how_im_known_from_then_on() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        whole(&line, "MEMBER", true);
        pass(0).await;
        let saved = |name: &str| -> Profile {
            let profile = serde_json::json!({ "code": "AAAAAAAA", "name": name, "picture": "/api/p3", "bannerPixels": true });
            serde_json::from_value(profile).unwrap()
        };
        let me = || core.now().borrow().me.clone().unwrap();
        core.my_profile(serde_json::from_str("\"AAAAAAAA\"").unwrap(), saved("Ana Lu"));
        pass(0).await;
        assert_eq!(
            (me().name.as_str(), me().picture.as_deref()),
            ("Ana Lu", Some("/api/p3"))
        );
        assert!(me().banner.pixels);
        // An answer that comes once someone else is there isn't theirs.
        core.my_profile(serde_json::from_str("\"BBBBBBBB\"").unwrap(), saved("Bea"));
        pass(0).await;
        assert_eq!(me().name, "Ana Lu");
    }
}
