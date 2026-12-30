//! Following the API: one connection that brings every change, opened again whenever it's cut.
use crate::{
    api::{Incoming, Problem},
    event::{self, Event},
    now::{Access, Banner, Link, Me, Now, Seat, SeatProblem},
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
    /// Asks for a seat in a room, or a place in its queue, and leaves any other. `video` is my connection to its
    /// video, when I'm already in it.
    fn enter(&self, room: &str, video: Option<&str>) -> impl Future<Output = Result<Seat, Problem>> + Send;
    fn accept(&self, room: &str) -> impl Future<Output = Result<Seat, Problem>> + Send;
    /// Out of a room: the seat, the place in the queue or the offer.
    fn exit(&self, room: &str) -> impl Future<Output = Result<(), Problem>> + Send;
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

impl Ask {
    /// How it looks while the API still answers something else.
    fn shows(&self, now: &mut Now) {
        let is = |one: &Option<Code>, room: &Code| one.as_ref() == Some(room);
        match self {
            Self::Enter(room) => {
                if is(&now.leaving, room) {
                    // On my way out of it: the seat there now isn't the one I'll have.
                    now.stand(room, Seat::Out);
                    now.leaving = None;
                }
                (now.wants, now.seat_problem, now.accepting) = (Some(room.clone()), None, false);
            }
            Self::Accept(room) if is(&now.at, room) && !is(&now.leaving, room) => now.accepting = true,
            Self::GoOut(room) if is(&now.at, room) || is(&now.wants, room) => {
                now.leaving = Some(room.clone());
                now.wants = now.wants.take().filter(|wanted| wanted != room);
                (now.accepting, now.seat_problem) = (false, None);
            }
            // Where I was shows as mine again only when it is.
            Self::TakeBack(room) if is(&now.wants, room) => {
                (now.leaving, now.seat_problem) = (Some(room.clone()), None);
            }
            _ => {}
        }
    }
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
        now: Now::default(),
        tell,
        asked,
        held: VecDeque::new(),
        asking: false,
        sent: false,
        before: Vec::new(),
        unseen: false,
        let_in: Vec::new(),
        going_back: false,
        leaves: Vec::new(),
        settles: None,
        doubt: None,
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
    /// What is known. The screens hear of it with what was asked meanwhile already on it.
    now: Now,
    tell: watch::Sender<Now>,
    asked: mpsc::UnboundedReceiver<Ask>,
    /// Asked during a call, and looked at after it.
    held: VecDeque<Ask>,
    /// The room I want hasn't been asked for yet, or the API forgot I was in it.
    asking: bool,
    /// It was asked for, so the API may have me there whatever became of its answer.
    sent: bool,
    /// Where I was when I chose another room, the last one last. Refused by that one, or taking it back, I'm still here.
    before: Vec<Before>,
    /// What's asked next was pressed before the last answer: whoever pressed it still saw me where I was.
    unseen: bool,
    /// The rooms that let this Xovê in, or may have. In any other, another Xovê of mine went.
    let_in: Vec<Code>,
    /// The room I want is the one I was in, and the API may have moved me out of it.
    going_back: bool,
    /// The rooms to go out of, that the API hasn't answered about. `Now::leaving` is the last of them.
    leaves: Vec<Code>,
    /// Until then, news that I'm not where I want to be can be older than the API's answer.
    settles: Option<Instant>,
    /// What such news say. If nothing newer comes by then they're right: another Xovê of mine moved me.
    doubt: Option<Now>,
    /// My connection to a room's video.
    video: Option<(Code, String)>,
    /// Failed connections in a row.
    tries: u32,
    /// The one this connection was made with. A no for an older one says nothing about the one there is now.
    session: Option<String>,
    /// The no before this one was for having no session. One the API made for that isn't someone signed in.
    had_none: bool,
}

struct Before {
    room: Code,
    /// The API never had a reason to move me out of it.
    sure: bool,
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
        (self.asking, self.sent, self.going_back) = (false, false, false);
        (self.unseen, self.settles, self.doubt) = (false, None, None);
        self.let_in.clear();
        self.before.clear();
        self.leaves.clear();
        (self.video, self.tries, self.had_none) = (None, 0, false);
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
            let doubted = self.settles.filter(|_| self.doubt.is_some());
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
                    if !matches!(ask, Some(Ask::Video(..) | Ask::TryNow(_))) {
                        (asked_tries, ask_again) = (0, None);
                    }
                    self.keep_or_end(ask)?;
                    self.unseen &= self.has_more_asks();
                }
                () = sleep_until(ask_again.unwrap_or_else(Instant::now)), if ask_again.is_some() => {
                    ask_again = None;
                }
                () = sleep_until(doubted.unwrap_or_else(Instant::now)), if doubted.is_some() => {
                    self.believe();
                }
            }
            // Only what's still wanted after every press is asked.
            if ask_again.is_none() && self.now.link == Link::Live && !self.has_more_asks() {
                match self.speak().await {
                    Ok(()) => asked_tries = 0,
                    Err(End::Failed(Problem::NotReached | Problem::TooMany | Problem::Refused(_))) => {
                        let asked = self.needs_seat();
                        self.change(|now| {
                            let taken = if now.accepting { now.at.clone() } else { asked };
                            let room = taken.or(now.leaving.clone());
                            let why = NO_ANSWER.into();
                            now.seat_problem = room.map(|room| SeatProblem { room, why });
                        });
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
        self.leave().await?;
        if !self.has_more_asks() {
            self.take_the_offer().await?;
        }
        while let Some(room) = self.needs_seat().filter(|_| !self.has_more_asks()) {
            let server = self.server.clone();
            let video = self.video.as_ref().filter(|(of, _)| *of == room);
            let video = video.map(|(_, connection)| connection.clone());
            self.sent = true;
            let answer = self.during(server.enter(&room, video.as_deref())).await?;
            if !matches!(answer, Err(Problem::Refused(_))) {
                // It let me in, or may have, which moves me out of any other.
                self.before.iter_mut().for_each(|before| before.sure = false);
                self.let_in.push(room.clone());
            }
            let answer = refusable(answer)?;
            (self.asking, self.settles) = (false, Some(Instant::now() + SETTLES));
            self.going_back = false;
            if answer.is_ok() {
                // Only this one, now.
                self.let_in = vec![room.clone()];
            } else {
                self.sent = false;
                self.let_in.retain(|there| *there != room);
                self.change(|now| now.stand(&room, Seat::Out));
                self.stay_where_i_was();
            }
            self.answered(&room, answer);
        }
        Ok(())
    }

    /// The room I chose said no.
    fn stay_where_i_was(&mut self) {
        // Another Xovê of mine may have moved me since, and that stays.
        let still = |before: &Before| !before.sure || self.now.at.as_ref() == Some(&before.room);
        let last = self.before.pop().filter(still).or_else(|| self.let_in_here());
        // Only the API knows whether I'm still there. Asking for a seat that's mine changes nothing.
        self.going_back = last.as_ref().is_some_and(|before| !before.sure);
        self.asking = self.going_back;
        if last.is_none() {
            self.before.clear();
        }
        self.change(|now| now.wants = last.map(|before| before.room));
    }

    /// The room the API has me in because this Xovê asked, unless I'm on my way out of it.
    fn let_in_here(&self) -> Option<Before> {
        let here = self.now.at.clone().filter(|at| self.let_in.contains(at));
        // Right after an answer, the news may be older than it.
        let here = here.or_else(|| self.let_in.last().filter(|_| self.is_settling()).cloned());
        Some(Before {
            room: here?,
            sure: false,
        })
    }

    async fn take_the_offer(&mut self) -> Result<(), End> {
        let taken = Some(&self.now).filter(|now| now.accepting && now.seat != Seat::In);
        if let Some(room) = taken.and_then(|now| now.at.clone()) {
            let server = self.server.clone();
            let answer = refusable(self.during(server.accept(&room)).await?)?;
            if answer.is_ok() {
                (self.asking, self.sent, self.let_in) = (false, true, vec![room.clone()]);
                self.before.clear();
                self.settles = Some(Instant::now() + SETTLES);
                self.change(|now| now.wants = Some(room.clone()));
            }
            self.answered(&room, answer);
        }
        self.change(|now| now.accepting = false);
        Ok(())
    }

    async fn leave(&mut self) -> Result<(), End> {
        while let Some(room) = self.leaves.first().cloned() {
            let server = self.server.clone();
            // A no is that it isn't my room any more: out of it all the same.
            let _ = refusable(self.during(server.exit(&room)).await?)?;
            self.settles = Some(Instant::now() + SETTLES);
            self.leaves_no_more(&room);
            self.change(|now| now.stand(&room, Seat::Out));
        }
        Ok(())
    }

    fn leaves(&mut self, room: Code) {
        self.leaves_no_more(&room);
        self.let_in.retain(|there| *there != room);
        self.leaves.push(room);
        self.say_what_i_leave();
    }

    /// Nothing is left to tell the API about going out of it.
    fn leaves_no_more(&mut self, room: &Code) {
        self.leaves.retain(|leaves| leaves != room);
        self.say_what_i_leave();
    }

    fn say_what_i_leave(&mut self) {
        let last = self.leaves.last().cloned();
        self.change(|now| now.leaving = last);
    }

    fn has_more_asks(&self) -> bool {
        !self.held.is_empty() || !self.asked.is_empty()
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
                answer = &mut call => {
                    self.unseen = self.has_more_asks();
                    return Ok(answer);
                }
                ask = self.asked.recv() => match ask {
                    None | Some(Ask::SessionEnded | Ask::SignedIn(_) | Ask::SignOut) => self.keep_or_end(ask)?,
                    Some(ask) => {
                        // It shows at once, and the API is told after its answer to this.
                        self.held.push_back(ask);
                        self.show();
                    }
                }
            }
        }
    }

    fn hear(&mut self, event: Event) {
        let was = self.now.clone();
        // The first picture of a connection is how things are, never older than an answer.
        let first = was.link != Link::Live;
        let of_my_place = match &event {
            Event::Snapshot(_) => true,
            Event::Seat { room, seat } => *seat != Seat::Out || was.at.as_ref().is_none_or(|at| at == room),
            _ => false,
        };
        let about = match &event {
            Event::Seat { room, .. } => Some(room.clone()),
            _ => None,
        };
        self.doubt = self.doubt.take().map(|doubt| doubt.after(event.clone()));
        let mut now = was.clone().after(event);
        if of_my_place {
            // Where I stand is known again, whatever wasn't answered.
            now.seat_problem = now
                .seat_problem
                .filter(|problem| about.as_ref().is_some_and(|about| *about != problem.room));
            self.lost(&was, &now);
            if first {
                (self.doubt, self.settles) = (None, None);
            }
            if now.at == now.wants {
                self.doubt = None;
                // The ask of a connection that was cut arrived all the same.
                self.asking &= !first;
            } else if now.wants.is_some() && !self.asking {
                if first && now.at.is_none() {
                    // It restarted, or I was away for too long.
                    (self.asking, self.going_back) = (true, true);
                } else if self.is_settling() {
                    self.doubt = Some(now.clone());
                    (now.at, now.seat, now.room) = (was.at.clone(), was.seat, was.room.clone());
                } else {
                    now.wants = None;
                }
            }
            if self.asking && was.seated_in().is_some() && now.at.is_none() && now.wants.is_some() {
                // The seat shows as mine until the API answers, so the video stays.
                (now.at, now.seat, now.room) = (was.at, was.seat, was.room);
            }
        }
        if now.wants.is_none() {
            // Moved, or no longer one of its people.
            (self.asking, self.doubt) = (false, None);
        }
        self.change(|then| *then = now);
    }

    /// I'm no longer where I was when I chose another room. That one may have let me in, or the API started again.
    fn lost(&mut self, was: &Now, now: &Now) {
        for before in &mut self.before {
            before.sure &= was.at.as_ref() != Some(&before.room) || now.at == was.at;
        }
    }

    fn is_settling(&self) -> bool {
        self.settles.is_some_and(|until| Instant::now() < until)
    }

    /// Nothing newer came: another Xovê of mine moved me, and this one steps back.
    fn believe(&mut self) {
        self.settles = None;
        if let Some(moved) = self.doubt.take() {
            self.change(|now| {
                (now.at, now.seat, now.room) = (moved.at, moved.seat, moved.room);
                now.wants = None;
            });
        }
    }

    /// With the full picture in hand, and only when the person asked to be in.
    fn needs_seat(&self) -> Option<Code> {
        let now = &self.now;
        now.wants
            .clone()
            .filter(|_| now.link == Link::Live && self.asking)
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
        if let Ask::GoOut(room) = &ask {
            // Out of it for good, also when another room let me in meanwhile.
            self.before.retain(|before| before.room != *room);
        }
        match ask {
            Ask::Enter(room) => self.choose(room),
            Ask::GoOut(room) if self.now.at.as_ref() == Some(&room) => {
                self.doubt = None;
                if self.now.wants.as_ref() == Some(&room) {
                    (self.asking, self.going_back) = (false, false);
                }
                self.change(|now| {
                    now.wants = now.wants.take().filter(|wanted| *wanted != room);
                    (now.accepting, now.seat_problem) = (false, None);
                });
                // One asked for after it may have let me in, without an answer: out means out of that one too.
                let since = self
                    .let_in
                    .iter()
                    .rposition(|there| *there == room)
                    .map_or(0, |at| at + 1);
                let after = self.let_in[since..].to_vec();
                self.leaves(room);
                after.into_iter().for_each(|there| self.leaves(there));
            }
            // The news doesn't have me there, and an answer did: the API is told, or it could keep me.
            Ask::GoOut(room) if self.now.wants.as_ref() != Some(&room) && self.let_in.contains(&room) => {
                self.leaves(room)
            }
            Ask::GoOut(room) | Ask::TakeBack(room) => self.choose_no_more(&room),
            Ask::Accept(room) => {
                // One that isn't there any more takes nothing.
                if self.now.at.as_ref() == Some(&room) {
                    self.leaves_no_more(&room);
                    if self.now.wants.as_ref() != Some(&room) {
                        self.abandon();
                        self.change(|now| now.wants = Some(room));
                    }
                    // Right after an answer the offer may be old news: refused, the room is asked for after it.
                    (self.asking, self.going_back) = (self.is_settling(), false);
                    self.change(|now| now.accepting = true);
                }
            }
            Ask::Video(room, Some(connection)) => self.video = Some((room, connection)),
            Ask::Video(room, None) => self.video = self.video.take().filter(|(of, _)| *of != room),
            Ask::TakenOver(room) => {
                self.doubt = None;
                self.change(|now| now.wants = now.wants.take().filter(|wanted| *wanted != room))
            }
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
        // It isn't held any more.
        self.show();
    }

    fn choose(&mut self, room: Code) {
        self.doubt = None;
        if self.now.wants.as_ref() != Some(&room) {
            let mut going_back = false;
            if self.now.wants.is_none() {
                self.before.clear();
            } else if self.now.at == self.now.wants || self.going_back {
                let (sure, was) = (!self.going_back && !self.asking, self.now.wants.clone());
                if !self.unseen && !self.going_back {
                    self.before.clear();
                }
                self.before.extend(was.map(|room| Before { room, sure }));
            }
            if let Some(place) = self.before.iter().position(|before| before.room == room) {
                self.before.truncate(place);
                going_back = true;
            }
            self.abandon();
            (self.sent, self.going_back) = (false, going_back);
        }
        // Where the API already has me there's nothing to ask, unless that may be old news.
        self.asking |=
            self.now.at.as_ref() != Some(&room) || self.is_settling() || self.leaves.contains(&room);
        // Not told yet to let me go, the API may still have me there.
        if self.leaves.contains(&room) {
            self.sent = true;
            self.let_in.push(room.clone());
        }
        self.leaves_no_more(&room);
        self.change(|now| (now.wants, now.seat_problem, now.accepting) = (Some(room), None, false));
    }

    /// The API hasn't answered about the room I wanted, and I want another. It may have let me in all the same.
    fn abandon(&mut self) {
        // Where the news has me already is where I was, and not lost.
        if self.asking && self.sent && !self.going_back && self.now.at != self.now.wants {
            self.before.iter_mut().for_each(|before| before.sure = false);
            if let Some(room) = self.now.wants.clone() {
                self.leaves(room);
            }
        }
    }

    /// Taking back a room I asked to go into: out of it, if it may have me, and back where I was. One that already said no
    /// isn't what I want any more, and nothing happens.
    fn choose_no_more(&mut self, room: &Code) {
        if self.now.wants.as_ref() != Some(room) {
            return;
        }
        self.doubt = None;
        let may_have_me = self.sent || self.now.at.as_ref() == Some(room) || self.let_in.contains(room);
        self.before.retain(|before| before.room != *room);
        self.let_in.retain(|there| there != room);
        let elsewhere = self.let_in_here().filter(|here| here.room != *room);
        let before = self.before.pop().or(elsewhere);
        let sure = before.as_ref().is_some_and(|before| before.sure) && !may_have_me;
        let back = before.map(|before| before.room);
        self.asking = back.is_some() && (!sure || self.now.at != back || self.is_settling());
        self.going_back = self.asking;
        self.sent = false;
        self.change(|now| (now.wants, now.seat_problem, now.accepting) = (back, None, false));
        if may_have_me {
            self.leaves(room.clone());
        }
    }

    fn answered(&mut self, room: &Code, answer: Result<Seat, String>) {
        self.change(|now| match answer {
            Ok(seat) => {
                now.stand(room, seat);
                // Why another one said no is still to be read, on its page.
                now.seat_problem = now.seat_problem.take().filter(|problem| problem.room != *room);
            }
            Err(why) => {
                let room = room.clone();
                now.seat_problem = Some(SeatProblem { room, why });
            }
        });
    }

    fn change(&mut self, change: impl FnOnce(&mut Now)) {
        change(&mut self.now);
        self.show();
    }

    /// What is known, with what was asked meanwhile on it. Whoever looks hears of it only when something is different.
    fn show(&self) {
        let mut shown = self.now.clone();
        if shown.link != Link::SignedOut {
            self.held.iter().for_each(|ask| ask.shows(&mut shown));
        }
        shown.unconfirmed = self.asking && shown.seated_in().is_some();
        self.tell.send_if_modified(|now| {
            let new = *now != shown;
            *now = shown;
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
const NO_ANSWER: &str = "Xovê didn't answer. Trying again";

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        event::{Snapshot, Tell},
        now::Opening,
    };
    use bytes::Bytes;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    mod presses;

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
                exited: VecDeque::new(),
                takes: Duration::ZERO,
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
        async fn enter(&self, room: &str, video: Option<&str>) -> Result<Seat, Problem> {
            self.note(&format!("enter {room} {}", video.unwrap_or("-")));
            // As a real one: time enough for whoever looks to see what the app shows meanwhile.
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.takes_its_time().await;
            self.seat()
        }
        async fn accept(&self, room: &str) -> Result<Seat, Problem> {
            self.note(&format!("accept {room}"));
            self.takes_its_time().await;
            self.seat()
        }
        async fn exit(&self, room: &str) -> Result<(), Problem> {
            self.note(&format!("exit {room}"));
            self.takes_its_time().await;
            match self.0.lock().unwrap().exited.pop_front() {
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

    pub(crate) const SOFA: &str = "SOFA";
    const GAMES: &str = "GAMES";

    /// A full picture with this many people in the sofa's room, and where I stand in it.
    pub(crate) fn picture(line: &Line, people: u32, seat: &str) {
        in_room(line, people, if seat == "null" { None } else { Some(SOFA) }, seat);
    }

    fn in_room(line: &Line, people: u32, room: Option<&str>, seat: &str) {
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
            &format!(r#"{{"me":{ME},"rooms":[{rooms}],"inside":{inside},"admin":null}}"#),
        );
    }

    fn seat(line: &Line, room: &str, status: &str) {
        say(line, "seat.updated", &format!(r#"{{"room":"{room}",{status}}}"#));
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
        Some(core.now().borrow().rooms.first()?.people)
    }

    /// Which room it's about, and why.
    fn problem(now: &Now) -> Option<(&str, &str)> {
        let problem = now.seat_problem.as_ref()?;
        Some((&problem.room, &problem.why))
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
            assert_eq!(*core.now().borrow(), Now::signed_out(true));
            assert_eq!(api.when(""), vec![0; if at_stream { 2 } else { 1 }]);
            core.enter(SOFA.into());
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
                core.enter(SOFA.into());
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
            inside: None,
        };
        let not_a_member = Snapshot {
            me: whole.me.clone(),
            rooms: None,
            inside: None,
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
        assert_eq!(api.asked("exit"), ["exit GAMES"]);
    }

    #[tokio::test(start_paused = true)]
    async fn taking_back_a_room_that_says_no_leaves_me_where_i_am() {
        for moment in ["before the no", "right after it", "twice"] {
            let api = MadeUp::new();
            let (core, _line) = on_the_sofa(&api).await;
            api.takes(Duration::from_secs(1));
            api.will_seat(Err(Problem::Refused("Members only".into())));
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
}
