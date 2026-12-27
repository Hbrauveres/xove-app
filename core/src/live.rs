//! Following the API: one connection that brings every change, opened again whenever it's cut.
use crate::{
    api::{Incoming, Problem},
    event::{self, Event},
    now::{Access, Banner, Link, Me, Now, Seat},
    room::Code,
};
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use std::{collections::VecDeque, pin::pin, time::Duration};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{Instant, sleep_until},
};

const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// The API says something at least every 25 seconds: two missed and the connection is dead.
const SILENCE: Duration = Duration::from_secs(60);

/// What following needs from the API. The tests have one of their own.
pub trait Server: Clone + Send + Sync + 'static {
    fn me(&self) -> impl Future<Output = Result<Me, Problem>> + Send;
    fn events(&self) -> impl Future<Output = Result<Incoming, Problem>> + Send;
    /// Asks for a seat, or a place in the queue. `video` is my connection to the video room, when I'm already in it.
    fn enter(&self, video: Option<&str>) -> impl Future<Output = Result<Seat, Problem>> + Send;
    fn accept(&self) -> impl Future<Output = Result<Seat, Problem>> + Send;
    /// Leaves the queue, or turns the offered seat down.
    fn turn_down(&self) -> impl Future<Output = Result<(), Problem>> + Send;
    /// "It's me", when the API asks.
    fn confirm(&self) -> impl Future<Output = Result<(), Problem>> + Send;
    /// Ends the session: here at once, and at the API when what it gives back is done.
    fn sign_out(&self) -> impl Future<Output = ()> + Send + 'static;
    /// The session everything is asked with. It's who I am: never printed or shown.
    fn session(&self) -> Option<String>;
    /// Drops a session the API no longer takes.
    fn forget(&self);
}

enum Ask {
    Enter,
    Accept,
    TurnDown,
    Video(Option<String>),
    TakenOver,
    SessionEnded,
    /// There's a new session. The answer: what the last one knew is forgotten.
    SignedIn(oneshot::Sender<()>),
    ItsMe,
    /// My profile is set up, with this name.
    SetUp(String),
    /// The banner of the one who has this code, as the API has it now.
    MyBanner(Code, Banner),
    /// I asked to join, and the API took it.
    AskedToJoin,
    SignOut,
    /// Answered once what was asked before it is done.
    Settled(oneshot::Sender<()>),
    /// Not to wait until this moment.
    TryNow(Instant),
}

/// What the screens hold: what is known, and what a person can ask for. Following ends when the last one is dropped.
#[derive(Clone)]
pub struct Core {
    now: watch::Receiver<Now>,
    asks: mpsc::UnboundedSender<Ask>,
}

impl Core {
    /// What is known now, and every change after it.
    pub fn now(&self) -> watch::Receiver<Now> {
        self.now.clone()
    }

    /// Asks for a seat, and asks again if the API forgets it. Nothing else takes one.
    pub fn enter(&self) {
        self.ask(Ask::Enter);
    }

    /// Takes the seat held for me.
    pub fn accept(&self) {
        self.ask(Ask::Accept);
    }

    /// Leaves the queue, or lets the seat held for me go.
    pub fn turn_down(&self) {
        self.ask(Ask::TurnDown);
    }

    /// My connection to the video room, or none: it proves I'm still there to an API that restarted.
    pub fn video(&self, connection: Option<String>) {
        self.ask(Ask::Video(connection));
    }

    /// Another Xovê of mine took the video room: this one steps back until the person enters again.
    pub fn taken_over(&self) {
        self.ask(Ask::TakenOver);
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

    /// The API has my profile: it never comes first again.
    pub fn set_up(&self, name: String) {
        self.ask(Ask::SetUp(name));
    }

    /// I changed my banner, and this is what the API answered.
    pub fn my_banner(&self, whose: Code, banner: Banner) {
        self.ask(Ask::MyBanner(whose, banner));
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

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }
}

/// The handle, and the work itself, to run beside the window.
pub fn start<S: Server>(server: S) -> (Core, impl Future<Output = ()> + Send) {
    let (tell, now) = watch::channel(Now::default());
    let (asks, asked) = mpsc::unbounded_channel();
    let follower = Follower {
        server,
        tell,
        asked,
        held: VecDeque::new(),
        forgotten: false,
        leaving: false,
        accepting: false,
        video: None,
        tries: 0,
        session: None,
        had_none: false,
    };
    (Core { now, asks }, follower.run())
}

/// 1, 2, 4… seconds, at most 30.
fn wait(tries: u32) -> Duration {
    FIRST_WAIT.saturating_mul(1 << tries.min(5)).min(LONGEST_WAIT)
}

/// Why following stopped.
enum End {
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
    tell: watch::Sender<Now>,
    asked: mpsc::UnboundedReceiver<Ask>,
    /// Asked during a call, and looked at after it.
    held: VecDeque<Ask>,
    /// The API no longer knows of the seat I had. It shows as mine until the API answers, so the video stays.
    forgotten: bool,
    /// I gave my place up, and the API hasn't answered yet.
    leaving: bool,
    /// I took the seat held for me, and the API hasn't answered yet.
    accepting: bool,
    video: Option<String>,
    /// Failed connections in a row.
    tries: u32,
    /// The one this connection was made with. A no for an older one says nothing about the one there is now.
    session: Option<String>,
    /// The no before this one was for having no session. One the API made for that isn't someone signed in.
    had_none: bool,
}

impl<S: Server> Follower<S> {
    async fn run(mut self) {
        loop {
            let end = match self.follow().await {
                End::Failed(Problem::TooMany) => self.wait(Link::TooMany).await,
                End::Failed(Problem::NotReached | Problem::Refused(_)) => self.wait(Link::Cut).await,
                end => Some(end),
            };
            match end {
                None => {}
                Some(End::Dropped) => return,
                Some(End::SignedIn(tell)) => self.start_over(tell),
                Some(End::SignedOut) => {
                    // Whoever hears of it finds no session any more.
                    let goodbye = self.server.sign_out();
                    self.tell.send_replace(Now::signed_out(false));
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
                    self.tell
                        .send_replace(Now::signed_out(ended.is_some() && !self.had_none));
                    if !self.wait_for_a_session().await {
                        return;
                    }
                }
            }
        }
    }

    /// Until the next try. What ends the following ends the wait too.
    async fn wait(&mut self, link: Link) -> Option<End> {
        let again = Instant::now() + wait(self.tries);
        self.change(|now| (now.link, now.again) = (link, Some(again)));
        self.tries += 1;
        loop {
            tokio::select! {
                () = sleep_until(again) => break,
                ask = self.next_ask() => match ask {
                    Some(Ask::TryNow(when)) if when == again => break,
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
                // Signed out, there's nothing to ask.
                Some(_) => {}
            }
        }
    }

    fn start_over(&mut self, tell: oneshot::Sender<()>) {
        (self.forgotten, self.leaving, self.accepting) = (false, false, false);
        (self.video, self.tries, self.had_none) = (None, 0, false);
        self.held.clear();
        self.tell.send_replace(Now::default());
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
        let asks_who = me.confirm;
        self.change(|now| {
            now.me = Some(me);
            if asks_who {
                (now.link, now.loaded) = (Link::Connecting, false);
            }
        });
        if asks_who {
            // Not in yet: following the events is being here.
            self.wait_for_who().await?;
        }
        let parts = self.during(server.events()).await??;
        let mut messages = pin!(
            tokio_stream::StreamExt::timeout(parts, SILENCE)
                .map(|part| part.unwrap_or(Err(Problem::NotReached)))
                .eventsource()
        );
        let mut asked_tries = 0;
        let mut ask_again = None;
        loop {
            tokio::select! {
                message = messages.next() => {
                    let Some(Ok(message)) = message else {
                        return Err(Problem::NotReached.into());
                    };
                    let heard = event::read(&message.event, &message.data);
                    if let Some(event) = heard.map_err(|_| Problem::NotReached)? {
                        if matches!(event, Event::Snapshot(_)) {
                            self.tries = 0;
                        }
                        self.hear(event);
                    }
                }
                ask = self.next_ask() => {
                    // Something new is asked at once, whatever the last one waits for.
                    if !matches!(ask, Some(Ask::Video(_) | Ask::TryNow(_))) {
                        (asked_tries, ask_again) = (0, None);
                    }
                    self.keep_or_end(ask)?;
                }
                () = sleep_until(ask_again.unwrap_or_else(Instant::now)), if ask_again.is_some() => {
                    ask_again = None;
                }
            }
            if ask_again.is_none() && self.tell.borrow().link == Link::Live {
                match self.speak().await {
                    Ok(()) => asked_tries = 0,
                    Err(End::Failed(Problem::NotReached | Problem::TooMany | Problem::Refused(_))) => {
                        self.change(|now| now.seat_problem = Some(NO_ANSWER.into()));
                        ask_again = Some(Instant::now() + wait(asked_tries));
                        asked_tries += 1;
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
                ask => self.keep_or_end(ask)?,
            }
        }
        // The screen stays until there's something else to show.
        let server = self.server.clone();
        Ok(self.during(server.confirm()).await??)
    }

    /// Asks the API what it hasn't answered yet. A no is an answer; anything else is asked again later.
    async fn speak(&mut self) -> Result<(), End> {
        let server = self.server.clone();
        if self.leaving {
            let answer = refusable(self.during(server.turn_down()).await?)?;
            self.leaving = false;
            // It gives up a place or an offer; a seat I already have stays.
            let had = self.tell.borrow().seat;
            self.answered(answer.map(|()| if had == Seat::In { had } else { Seat::Out }));
        }
        if self.accepting && self.tell.borrow().seat != Seat::In {
            let answer = refusable(self.during(server.accept()).await?)?;
            if answer.is_ok() {
                self.change(|now| now.entered = true);
            }
            self.answered(answer);
        }
        self.accepting = false;
        if self.needs_seat() {
            let video = self.video.clone();
            let answer = refusable(self.during(server.enter(video.as_deref())).await?)?;
            self.forgotten = false;
            if answer.is_err() {
                self.change(|now| (now.entered, now.seat) = (false, Seat::Out));
            }
            self.answered(answer);
        }
        Ok(())
    }

    async fn next_ask(&mut self) -> Option<Ask> {
        match self.held.pop_front() {
            Some(ask) => Some(ask),
            None => self.asked.recv().await,
        }
    }

    /// A call's answer. What ends the following doesn't wait for it: with no network that takes a while.
    async fn during<T>(&mut self, call: impl Future<Output = T>) -> Result<T, End> {
        let mut call = pin!(call);
        loop {
            tokio::select! {
                answer = &mut call => return Ok(answer),
                ask = self.asked.recv() => match ask {
                    None | Some(Ask::SessionEnded | Ask::SignedIn(_) | Ask::SignOut) => self.keep_or_end(ask)?,
                    Some(ask) => self.held.push_back(ask),
                }
            }
        }
    }

    fn hear(&mut self, event: Event) {
        let was = self.tell.borrow().clone();
        let seat_said = match &event {
            Event::Snapshot(whole) => Some(whole.seat.unwrap_or_default()),
            Event::Seat(seat) => Some(*seat),
            _ => None,
        };
        if let Some(seat) = seat_said {
            self.forgotten = was.entered && was.seat == Seat::In && seat == Seat::Out;
        }
        let now = was.after(event);
        self.forgotten &= now.me.as_ref().is_some_and(|me| me.access == Access::Member);
        let seat = if self.forgotten { Seat::In } else { now.seat };
        // Where I stand is known again, whatever wasn't answered.
        let seat_problem = now.seat_problem.filter(|_| seat_said.is_none());
        self.change(|then| {
            *then = Now {
                seat,
                seat_problem,
                ..now
            }
        });
    }

    /// With the full picture in hand, and only when the person asked to be in.
    fn needs_seat(&self) -> bool {
        let now = self.tell.borrow();
        now.entered && now.link == Link::Live && (now.seat == Seat::Out || self.forgotten)
    }

    /// An ask that isn't about the seat ends this connection.
    fn keep_or_end(&mut self, ask: Option<Ask>) -> Result<(), End> {
        match ask {
            None => Err(End::Dropped),
            Some(Ask::SessionEnded) => Err(End::Failed(Problem::SignedOut)),
            Some(Ask::SignedIn(tell)) => Err(End::SignedIn(tell)),
            Some(Ask::SignOut) => Err(End::SignedOut),
            Some(ask) => {
                self.keep(ask);
                Ok(())
            }
        }
    }

    /// What an ask changes before the API hears of it. The API is told as soon as it can be.
    fn keep(&mut self, ask: Ask) {
        match ask {
            Ask::Enter | Ask::TurnDown => {
                let entered = matches!(ask, Ask::Enter);
                (self.leaving, self.accepting) = (!entered, false);
                self.change(|now| (now.entered, now.seat_problem) = (entered, None));
            }
            Ask::Accept => (self.accepting, self.leaving) = (true, false),
            Ask::Video(connection) => self.video = connection,
            Ask::TakenOver => self.change(|now| now.entered = false),
            Ask::SetUp(name) => self.change(|now| {
                if let Some(me) = &mut now.me {
                    (me.name, me.set_up) = (name, false);
                }
            }),
            Ask::MyBanner(whose, banner) => self.change(|now| now.with_banner(&whose, banner)),
            Ask::AskedToJoin => self.change(|now| {
                if let Some(me) = &mut now.me
                    && matches!(me.access, Access::None | Access::Declined)
                {
                    me.access = Access::Pending;
                }
            }),
            // For a wait that's already over, or a question already answered.
            Ask::TryNow(_) | Ask::ItsMe => {}
            Ask::Settled(tell) => drop(tell.send(())),
            Ask::SessionEnded | Ask::SignedIn(_) | Ask::SignOut => unreachable!("they end the following"),
        }
    }

    fn answered(&self, answer: Result<Seat, String>) {
        self.change(|now| match answer {
            Ok(seat) => (now.seat, now.seat_problem) = (seat, None),
            Err(why) => now.seat_problem = Some(why),
        });
    }

    /// Whoever looks hears of it only when something is different.
    fn change(&self, change: impl FnOnce(&mut Now)) {
        self.tell.send_if_modified(|now| {
            let before = now.clone();
            change(now);
            *now != before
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

const NO_ANSWER: &str = "The API didn't answer";

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::now::Opening;
    use bytes::Bytes;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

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
        turned_down: VecDeque<Problem>,
        streams: VecDeque<Result<Incoming, Problem>>,
        seats: VecDeque<Result<Seat, Problem>>,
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
                turned_down: VecDeque::new(),
                streams: VecDeque::new(),
                seats: VecDeque::new(),
            })))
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

        fn seat(&self) -> Result<Seat, Problem> {
            let next = self.0.lock().unwrap().seats.pop_front();
            next.unwrap_or(Err(Problem::NotReached))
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
        async fn events(&self) -> Result<Incoming, Problem> {
            self.note("events");
            let next = self.0.lock().unwrap().streams.pop_front();
            next.unwrap_or(Err(Problem::NotReached))
        }
        async fn enter(&self, video: Option<&str>) -> Result<Seat, Problem> {
            self.note(&format!("enter {}", video.unwrap_or("-")));
            // As a real one: time enough for whoever looks to see what the app shows meanwhile.
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.seat()
        }
        async fn accept(&self) -> Result<Seat, Problem> {
            self.note("accept");
            self.seat()
        }
        async fn turn_down(&self) -> Result<(), Problem> {
            self.note("turn down");
            match self.0.lock().unwrap().turned_down.pop_front() {
                Some(problem) => Err(problem),
                None => Ok(()),
            }
        }
        async fn confirm(&self) -> Result<(), Problem> {
            self.note("confirm");
            self.0.lock().unwrap().confirmed.pop_front().map_or(Ok(()), Err)
        }
        fn sign_out(&self) -> impl Future<Output = ()> + Send + 'static {
            self.forget();
            let api = self.clone();
            async move {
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

    /// A full picture with this many seats taken, and my seat.
    pub(crate) fn picture(line: &Line, taken: u32, seat: &str) {
        let room = format!(
            r#"{{"streams":[],"free":6,"seats":{{"total":20,"taken":{taken},"waiting":0}},"watching":[],"here":[]}}"#
        );
        say(
            line,
            "snapshot",
            &format!(r#"{{"me":{ME},"seat":{seat},"room":{room},"admin":null}}"#),
        );
    }

    const IN: &str = r#"{"status":"in"}"#;

    pub(crate) fn following(api: &MadeUp) -> (Core, tokio::task::JoinHandle<()>) {
        let (core, work) = start(api.clone());
        (core, tokio::spawn(work))
    }

    /// Lets this much of the made-up clock pass.
    pub(crate) async fn pass(seconds: u64) {
        tokio::time::sleep(Duration::from_millis(seconds * 1000 + 5)).await;
    }

    fn taken(core: &Core) -> Option<u32> {
        Some(core.now().borrow().room.as_ref()?.seats?.taken)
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
        let _ = line.send(Ok("event: seats.upd".into()));
        let _ = line.send(Ok(
            "ated\ndata: {\"total\":20,\"taken\":2,\"waiting\":0}\n\n".into()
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
            assert_eq!(*core.now().borrow(), Now::signed_out(true));
            assert_eq!(api.when(""), vec![0; if at_stream { 2 } else { 1 }]);
            core.enter();
            pass(300).await;
            assert!(api.asked("enter").is_empty());
        }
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
                core.enter();
            } else {
                api.0.lock().unwrap().me.push_back(Err(Problem::SignedOut));
                drop(line);
            }
            pass(300).await;
            assert_eq!(*core.now().borrow(), Now::signed_out(true));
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
        for (seat, end) in [("null", None), (IN, None), ("null", Some(Problem::TooMany))] {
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
        api.will_refuse(Problem::TooMany);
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
        core.enter();
        pass(0).await;
        assert_eq!(core.now().borrow().seat, Seat::In);
        core.video(Some("PA_1".into()));

        // A cut in which the API remembers me.
        let again = api.will_connect();
        drop(line);
        picture(&again, 1, IN);
        pass(1).await;
        assert_eq!(api.asked("enter"), ["enter -"]);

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
        assert_eq!(api.asked("enter"), ["enter -", "enter PA_1"]);
        assert!(!work.is_finished(), "my seat never looked lost");
        assert_eq!(core.now().borrow().seat, Seat::In);
    }

    #[tokio::test(start_paused = true)]
    async fn an_ask_during_a_cut_waits_for_the_full_picture() {
        let api = MadeUp::new();
        let (core, _work) = following(&api);
        pass(0).await;
        core.enter();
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
        core.turn_down();
        picture(&back, 20, r#"{"status":"waiting","place":2}"#);
        pass(2).await;
        assert_eq!(api.asked("turn down").len(), 1);
        assert_eq!(core.now().borrow().seat, Seat::Out);
        assert_eq!(api.asked("enter").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_is_accepted_or_turned_down() {
        for accept in [true, false] {
            let api = MadeUp::new();
            let line = api.will_connect();
            let (core, _work) = following(&api);
            picture(&line, 20, r#"{"status":"waiting","place":1}"#);
            say(
                &line,
                "seat.updated",
                r#"{"status":"offered","until":"2026-12-26T12:00:00Z","seconds":60}"#,
            );
            pass(0).await;
            assert_eq!(core.now().borrow().seat, Seat::Offered { seconds: 60 });
            if accept {
                api.will_seat(Ok(Seat::In));
                core.accept();
            } else {
                core.turn_down();
            }
            pass(0).await;
            let now = core.now().borrow().clone();
            let seat = if accept { Seat::In } else { Seat::Out };
            assert_eq!((now.seat, now.entered), (seat, accept));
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
        core.enter();
        pass(0).await;
        assert_eq!(core.now().borrow().seat_problem.as_deref(), Some(NO_ANSWER));
        pass(50).await;
        assert_eq!(api.when("enter"), [0, 1, 3]);
        let now = core.now().borrow().clone();
        assert_eq!(
            (now.seat_problem.as_deref(), now.entered),
            (Some("Members only"), false)
        );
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
            &format!(r#"{{"me":{pending},"seat":null,"room":null,"admin":null}}"#),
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
            assert_eq!(*core.now().borrow(), Now::signed_out(true));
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
        core.accept();
        api.will_seat(Err(Problem::Refused("No offer: it ran out".into())));
        picture(&back, 20, offer);
        pass(1).await;
        assert_eq!(api.asked("accept").len(), 1);
        let now = core.now().borrow().clone();
        assert_eq!(now.seat_problem.as_deref(), Some("No offer: it ran out"));
        // The API's word on where I stand settles it.
        say(&back, "seat.updated", r#"{"status":"waiting","place":4}"#);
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
        api.0.lock().unwrap().turned_down.push_back(Problem::NotReached);
        core.turn_down();
        pass(0).await;
        assert_eq!(core.now().borrow().seat, Seat::Waiting { place: 2 });
        pass(1).await;
        assert_eq!(
            (core.now().borrow().seat, api.asked("turn down").len()),
            (Seat::Out, 2)
        );

        // Both during one cut: the last one counts, and nothing is said before the full picture.
        let back = api.will_connect();
        drop(line);
        pass(0).await;
        core.turn_down();
        core.enter();
        pass(2).await;
        // Connected by now, with the picture still to come.
        core.turn_down();
        pass(0).await;
        core.enter();
        pass(0).await;
        assert_eq!((api.asked("turn down").len(), api.asked("enter").len()), (2, 0));
        api.will_seat(Ok(Seat::In));
        picture(&back, 1, "null");
        pass(0).await;
        assert_eq!((api.asked("turn down").len(), api.asked("enter").len()), (2, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn taken_over_it_waits_for_the_person_to_enter_again() {
        let api = MadeUp::new();
        let line = api.will_connect();
        let (core, _work) = following(&api);
        picture(&line, 0, "null");
        api.will_seat(Ok(Seat::In));
        core.enter();
        pass(0).await;
        core.taken_over();
        pass(0).await;
        let now = core.now().borrow().clone();
        assert_eq!((now.seat, now.entered), (Seat::In, false));
        core.enter();
        pass(0).await;
        assert!(core.now().borrow().entered);
        assert_eq!(api.asked("enter").len(), 1, "the seat is still mine");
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
            core.enter();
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
            assert_eq!(
                (now.room, now.entered, now.loaded),
                (None, false, false),
                "{before}"
            );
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
            assert_eq!(*core.now().borrow(), Now::signed_out(false), "{moment}");
            assert_eq!(api.asked("sign out").len(), 1);
            assert_eq!(api.when("").last(), Some(&0), "{moment}: nothing after it");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn with_no_session_at_first_nothing_ended() {
        let api = MadeUp::new();
        api.forget();
        api.will_say_who(Err(Problem::SignedOut));
        let (core, _work) = following(&api);
        pass(0).await;
        assert_eq!(*core.now().borrow(), Now::signed_out(false));

        // Nor when the API's no brings a session of nobody.
        let api = MadeUp::new();
        api.forget();
        api.0.lock().unwrap().gives_session = Some("nobody".into());
        api.will_say_who(Err(Problem::SignedOut));
        api.will_say_who(Err(Problem::SignedOut));
        let (core, _work) = following(&api);
        pass(0).await;
        assert_eq!(*core.now().borrow(), Now::signed_out(false));
        assert_eq!(api.session(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_asked_during_a_call_is_done_after_it() {
        let api = MadeUp::new();
        api.0.lock().unwrap().slow = true;
        let line = api.will_connect();
        let (core, _work) = following(&api);
        pass(1).await;
        core.enter();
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
            &format!(r#"{{"me":{me},"seat":null,"room":null,"admin":null}}"#),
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
}
