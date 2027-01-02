//! Keeps my screen, or my camera, in the room: there's one of these for each.
//!
//! It starts it, says it to the API, sends it again after a cut, and notices when it ends.
use super::still::jpeg;
use crate::{join::words, log::Log, streams::Feeds};
use livekit::{ConnectionState, Room};
use std::{
    collections::VecDeque,
    pin::pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};
use xove_core::{
    api::{Api, Problem},
    camera::{NoCamera, SENT},
    log::{CardName, Entry, Pace, Second, Share as Did, What, Why},
    look::Cover,
    now::{Now, Silences},
    press::Press,
    room::{Code, Kind},
    sharing::{Choice, Connection, Ended, Limits, NotShown, Note, Offer, Over, Report, Tie, Way},
    sound::Sound,
    stills::{self, Sends},
    view::Which,
};
use xove_share::{
    Share, Shown, Source,
    camera::{Cameras, Else},
};

pub const NOT_STARTED: &str = "Couldn't start sharing your screen.";
const NOT_CHANGED: &str = "Couldn't change what you share.";
const NO_LONGER: &str = "Your screen could not be sent any more.";
pub const NOT_ON: &str = "Couldn't turn on your camera.";
const NOT_ANOTHER: &str = "Couldn't change your camera.";
const CAMERA_NO_LONGER: &str = "Your camera could not be sent any more.";
const STOPPED: &str = "A moderator stopped your stream";
pub const CLOSED: &str = "What you shared was closed.";
const HALVED: &str = "The graphics card could not keep up. Now sending at 30 fps.";
const ON_THE_PROCESSOR: &str =
    "The graphics card could not send your screen. Now sending at 720p and 30 fps.";

const WITHOUT_SOUND: &str = "The sound could not be recorded. Now sharing without it.";

/// The API may have forgotten a share that still goes, as after it starts again. Its news get this long to come.
const FORGOTTEN: Duration = Duration::from_secs(8);
/// After a try that failed. The room itself may still be coming back.
const AGAIN: Duration = Duration::from_secs(3);
/// This many noes in a row, and it's over.
const NOES: u32 = 3;
/// The others are told that it ended before its track goes, unless the API takes longer than this.
const GOODBYE: Duration = Duration::from_secs(1);

/// For the log.
const ELSEWHERE: &str = "it was pressed in another room, before I was in this one, or before the PC slept";

const BY_SOMEONE: &str = "whoever looks after the room stopped it";

/// Whoever looks into the room from outside sees this much of it, so often.
const COVERS: Duration = Duration::from_secs(15);
/// Its cover is made of a picture this big.
const COVERED: (u32, u32) = (320, 180);

/// A room whose video I'm in. The code is the API's, and a test's token has none.
pub struct Joined<R = Room> {
    pub room: Arc<R>,
    pub code: Option<Code>,
}

impl<R> Clone for Joined<R> {
    fn clone(&self) -> Self {
        Self {
            room: self.room.clone(),
            code: self.code.clone(),
        }
    }
}

#[derive(Debug)]
pub enum Ask {
    /// This, from now on: it starts, or it takes the place of what's shared.
    Share(Press<Shown>, Choice),
    /// This camera, and whether another one may take its place when it isn't there any more.
    Film(Press<Shown>, Else),
    /// Only its sound, of what's shared now. With nothing shared, or something else by now, it does nothing: it never
    /// starts a share.
    Sound(Press<Shown>),
    Stop,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Not,
    Starting,
    Live(Source, Choice, Sound),
}

/// Said to the person, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    Note(String),
    Bad(String),
    /// What I shared was closed.
    Gone,
    /// My share in this room ended, and I may think it goes on. It never starts again by itself.
    Ended(Code),
}

pub struct Sharer {
    pub kind: Kind,
    /// Those of this PC, or a test's own.
    pub cameras: Arc<dyn Cameras>,
    /// What the last press for a camera said of another one in its place.
    pub or: Else,
    pub api: Api,
    pub news: watch::Receiver<Now>,
    pub joined: watch::Receiver<Option<Joined>>,
    pub asks: mpsc::UnboundedReceiver<Ask>,
    pub stand: watch::Sender<Stand>,
    pub say: mpsc::UnboundedSender<Say>,
    pub log: Log,
    /// Whether Home may show small pictures of it.
    pub preview: watch::Receiver<bool>,
    /// Where my own picture goes.
    pub feeds: Feeds,
    /// What was asked while an answer was on its way.
    pub later: VecDeque<Ask>,
}

/// What's being shared, and with whom.
struct Live {
    share: Share,
    offer: Offer,
    choice: Choice,
    code: Option<Code>,
    /// What it was begun or last changed with, and when that's over with nobody pressing Stop.
    tie: Tie<Shown>,
    /// How often whoever looks after the room had stopped mine, and muted it, when this began.
    silenced: Silences,
    /// None during a cut.
    joined: Option<Joined>,
    /// It's in that room.
    sent: bool,
    /// The API was asked to show it, whatever came of it.
    asked: bool,
    told: Option<Told>,
    /// How often in a row it wasn't let in, and when it's tried again.
    noes: u32,
    again: Option<Instant>,
    seconds: u32,
    /// Which of them are in the log.
    pace: Pace,
    /// When its cover was last made, and the one the API has.
    covered: Option<Instant>,
    cover: Arc<Mutex<Option<Cover>>>,
    /// When a small picture of it goes, for Home.
    sends: Arc<Mutex<Sends>>,
}

/// What the API knows, and since when.
struct Told {
    connection: Connection,
    choice: Choice,
    /// Whether Home may show it. None: it isn't known what the API has.
    preview: Option<bool>,
    at: Instant,
}

/// Why it isn't in the room.
enum Not {
    Sent,
    Let(NotShown),
    /// Stop was pressed meanwhile, or it's over. It's the next thing done.
    Wanted,
}

impl Sharer {
    pub async fn run(mut self) {
        let mut live: Option<Live> = None;
        let mut second = tokio::time::interval(Duration::from_secs(1));
        second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            if let Some(ask) = self.later.pop_front() {
                live = self.does(live, ask).await;
                continue;
            }
            tokio::select! {
                ask = self.asks.recv() => match ask {
                    Some(ask) => live = self.does(live, ask).await,
                    None => return,
                },
                there = self.joined.changed() => match there {
                    Ok(()) => live = self.follow_the_room(live).await,
                    Err(_) => return,
                },
                Ok(()) = self.news.changed() => {
                    live = self.unless_over(live).await;
                    live = self.unless_muted(live).await;
                    if let Some(live) = &mut live {
                        self.still(live).await;
                    }
                }
                Ok(()) = self.preview.changed() => {
                    if let Some(live) = &mut live {
                        self.says_preview(live).await;
                    }
                }
                _ = second.tick(), if live.is_some() => live = self.look(live).await,
            }
        }
    }

    async fn does(&mut self, live: Option<Live>, ask: Ask) -> Option<Live> {
        match ask {
            Ask::Share(press, choice) => self.share(live, press, choice).await,
            Ask::Film(press, or) => {
                self.or = or;
                self.share(live, press, SENT).await
            }
            Ask::Sound(press) => {
                let press = self.last_of_them(press);
                self.sounds(live, press).await
            }
            Ask::Stop => self.stop(live, Why::ours("asked")).await,
        }
    }

    /// Of several quick presses on the sound only the last one counts, when nothing else was asked in between.
    fn last_of_them(&mut self, mut press: Press<Shown>) -> Press<Shown> {
        while let Ok(ask) = self.asks.try_recv() {
            self.later.push_back(ask);
        }
        while let Some(Ask::Sound(_)) = self.later.front() {
            if let Some(Ask::Sound(newer)) = self.later.pop_front() {
                press = newer;
            }
        }
        press
    }

    /// The picture goes on as it is, and so does what's sent of it.
    async fn sounds(&mut self, live: Option<Live>, press: Press<Shown>) -> Option<Live> {
        let mut live = self.unless_over(live).await?;
        let Stand::Live(source, choice, _) = self.stand.borrow().clone() else {
            return Some(live);
        };
        if !press.holds(&self.news.borrow().stay) || press.what().source != source {
            self.writes(Did::SoundNotChanged(Why::ours("that isn't what's shared now")));
            return Some(live);
        }
        live.share.hear(&press);
        let sound = press.what().sound.clone();
        live.tie.is_now(press);
        self.stand.send_replace(Stand::Live(source, choice, sound));
        self.publish_sound(&live).await;
        Some(live)
    }

    /// The room has the sound that's recorded now, or none.
    async fn publish_sound(&mut self, live: &Live) {
        if let (Some(joined), true) = (&live.joined, live.sent) {
            let sent = self.unless_stopped(live.share.publish_sound(&joined.room)).await;
            if let Some(Err(e)) = sent {
                self.writes(Did::SoundNotChanged(Why::of(&format!("{e:#}"))));
                let _ = self.say.send(Say::Bad(NOT_CHANGED.into()));
            }
        }
    }

    /// An answer, or none when Stop is pressed before it comes: that one never waits. Anything else asked meanwhile does.
    async fn unless_stopped<T>(&mut self, answer: impl Future<Output = T>) -> Option<T> {
        let mut answer = pin!(answer);
        loop {
            tokio::select! {
                biased;
                answer = &mut answer => return Some(answer),
                Some(ask) = self.asks.recv() => {
                    let stop = matches!(ask, Ask::Stop);
                    if stop {
                        self.later.clear();
                    }
                    self.later.push_back(ask);
                    if stop {
                        return None;
                    }
                }
            }
        }
    }

    /// The same share, if it may go on. To be asked before anything of it is sent again.
    async fn unless_over(&mut self, live: Option<Live>) -> Option<Live> {
        let live = live?;
        let over = live.tie.ends(&self.news.borrow());
        if let Some(over) = over {
            return self.end(live, over).await;
        }
        let stops = self.news.borrow().silenced.stream(self.kind);
        if stops != live.silenced.stream(self.kind) {
            // It's said already.
            return self.stop(Some(live), Why::ours(BY_SOMEONE)).await;
        }
        Some(live)
    }

    /// Whoever looks after the room turned its sound off: it's recorded no more, and its person may turn it on again.
    async fn unless_muted(&mut self, live: Option<Live>) -> Option<Live> {
        let mut live = live?;
        let mutes = self.news.borrow().silenced.sound;
        let joined = live.joined.as_ref().filter(|_| live.sent);
        let muted = joined.is_some_and(|joined| live.share.is_silenced(&joined.room));
        if self.kind == Kind::Screen && (muted || mutes != live.silenced.sound) {
            live.silenced.sound = mutes;
            live.share.silence();
            self.stand.send_if_modified(|stand| match stand {
                Stand::Live(_, _, sound) => std::mem::take(&mut sound.on),
                _ => false,
            });
            self.publish_sound(&live).await;
        }
        Some(live)
    }

    /// Nobody pressed Stop.
    async fn end(&mut self, live: Live, over: Over) -> Option<Live> {
        let room = live.tie.press().room().cloned();
        let live = self.stop(Some(live), Why::ours(over.why())).await;
        self.say_over(room, over);
        live
    }

    fn say_over(&self, room: Option<Code>, over: Over) {
        if let Some(room) = room.filter(|_| over.is_said()) {
            let _ = self.say.send(Say::Ended(room));
        }
    }

    /// Whether this can still start or change something, in this video.
    fn counts(&self, press: &Press<Shown>, room: Option<&Code>) -> bool {
        press.holds(&self.news.borrow().stay) && press.is_for(room)
    }

    async fn share(&mut self, live: Option<Live>, press: Press<Shown>, choice: Choice) -> Option<Live> {
        if let Some(live) = self.unless_over(live).await {
            return Some(self.change(live, press, choice).await);
        }
        let sound = press.what().sound.clone();
        self.stand.send_replace(Stand::Starting);
        let started = self.start(press, choice).await;
        match started {
            Ok(live) => {
                // Another camera may be on than the one of last time.
                let source = live.share.source();
                self.stand.send_replace(Stand::Live(source, live.choice, sound));
                Some(live)
            }
            Err(why) => {
                self.stand.send_replace(Stand::Not);
                if let Some(why) = why {
                    let _ = self.say.send(Say::Bad(why));
                }
                None
            }
        }
    }

    fn not_started_words(&self) -> &'static str {
        match self.kind {
            Kind::Screen => NOT_STARTED,
            Kind::Camera => NOT_ON,
        }
    }

    fn no_longer_words(&self) -> &'static str {
        match self.kind {
            Kind::Screen => NO_LONGER,
            Kind::Camera => CAMERA_NO_LONGER,
        }
    }

    /// What to say of one that isn't in the room.
    fn not_started(&self, why: Why) -> Option<String> {
        self.writes(Did::NotStarted(why));
        Some(self.not_started_words().to_owned())
    }

    /// What the site lets me share. By the time it answers the press may count no more.
    async fn offer(&mut self, press: &Press<Shown>, room: Option<&Code>) -> Result<Offer, Option<String>> {
        let (api, kind) = (self.api.clone(), self.kind);
        let offer = self
            .unless_stopped(async move { api.share_offer(kind).await })
            .await;
        let offer = offer.ok_or(None)?;
        if !self.counts(press, room) {
            return Err(self.not_started(Why::ours(ELSEWHERE)));
        }
        Ok(offer.unwrap_or_else(|| Offer::usual(kind)))
    }

    /// Otherwise why not, when there's something to say.
    async fn start(&mut self, press: Press<Shown>, choice: Choice) -> Result<Live, Option<String>> {
        if !press.holds(&self.news.borrow().stay) {
            return Err(self.not_started(Why::ours(ELSEWHERE)));
        }
        if matches!(press.what().source, Source::Camera(_)) != (self.kind == Kind::Camera) {
            return Err(self.not_started(Why::ours("that isn't shared here")));
        }
        // This is the news too: there's nothing to send again.
        let joined = self.joined.borrow_and_update().clone();
        let Some(joined) = joined else {
            return Err(self.not_started(Why::ours("no connection to the video server")));
        };
        let offer = self.offer(&press, joined.code.as_ref()).await?;
        let Shown { source, sound } = press.what().clone();
        let (choice, limits) = (choice.within(offer), offer.limits);
        let share = match self.kind {
            Kind::Screen => Share::start(&press, choice, limits)
                .await
                .map_err(|e| self.not_started(Why::of(&format!("{e:#}"))))?,
            Kind::Camera => self.film(&press, limits).await?,
        };
        // The card took a while too. What's let go of here was seen by nobody.
        if !self.counts(&press, joined.code.as_ref()) {
            return Err(self.not_started(Why::ours(ELSEWHERE)));
        }
        // This, `change` and `sounds` are the only three that record.
        share.hear(&press);
        self.writes(Did::Started {
            version: env!("CARGO_PKG_VERSION"),
            card: CardName::of(&share.card()),
            what: match source {
                Source::Window(_) => What::Window,
                Source::Screen(_) => What::Screen,
                Source::Camera(_) => What::Camera,
            },
            choice,
            sound: (&sound).into(),
            limits,
        });
        let mut live = Live {
            share,
            offer,
            choice,
            code: joined.code.clone(),
            tie: Tie::new(press),
            silenced: self.news.borrow().silenced,
            joined: Some(joined),
            sent: false,
            asked: false,
            told: None,
            noes: 0,
            again: None,
            seconds: 0,
            pace: Pace::default(),
            covered: None,
            cover: Arc::default(),
            sends: Arc::new(Mutex::new(Sends::from_now(&self.news.borrow(), self.kind))),
        };
        match self.send(&mut live).await {
            Ok(()) => {
                self.show_me(&live.share);
                Ok(live)
            }
            Err(why) => {
                self.take_away(&live).await;
                let over = live.tie.ends(&self.news.borrow());
                if let Some(over) = over {
                    self.say_over(live.tie.press().room().cloned(), over);
                    return Err(None);
                }
                Err(match why {
                    Not::Sent => Some(self.not_started_words().into()),
                    Not::Let(why) => Some(words(why.into(), self.not_started_words())),
                    Not::Wanted => None,
                })
            }
        }
    }

    /// Turns my camera on. It can take seconds, and going out of the room or a Stop ends that too: then it's closed at once.
    async fn film(&mut self, press: &Press<Shown>, limits: Limits) -> Result<Share, Option<String>> {
        let (mut news, cameras, or) = (self.news.clone(), self.cameras.clone(), self.or);
        let left = async move {
            while press.holds(&news.borrow_and_update().stay) {
                if news.changed().await.is_err() {
                    return;
                }
            }
        };
        let opened = async move {
            tokio::select! {
                biased;
                () = left => None,
                filmed = Share::film(press, cameras, or, limits) => Some(filmed),
            }
        };
        match self.unless_stopped(opened).await.flatten() {
            Some(Ok(share)) => Ok(share),
            Some(Err(why)) => {
                self.writes(Did::NotStarted((&why).into()));
                Err(Some(no_camera(&why, NOT_ON).into()))
            }
            None => {
                self.not_started(Why::ours("it wasn't wanted any more"));
                Err(None)
            }
        }
    }

    /// My own picture, for my window. Without it everything else goes on.
    fn show_me(&mut self, share: &Share) {
        let kind = self.kind;
        let me = self
            .news
            .borrow()
            .me
            .as_ref()
            .map(|me| Which::new(&me.code, kind));
        let Some(me) = me else { return };
        self.feeds.mine_is(me);
        self.feeds.mine_shows(kind, Some(share.source()));
        let (wants, takes) = (self.feeds.clone(), self.feeds.clone());
        let mirrored = share.mirror(
            move || wants.mine_wanted(kind),
            move |picture| match picture {
                Ok(picture) => takes.mine_came(kind, picture),
                Err(e) => eprintln!("My own picture can't be shown: {e:#}"),
            },
        );
        if let Err(e) = mirrored {
            self.writes(Did::NotShownToMe(Why::of(&format!("{e:#}"))));
        }
    }

    /// Puts it in the room it's in now, unless it's there, and tells the API.
    async fn send(&mut self, live: &mut Live) -> Result<(), Not> {
        let joined = live.joined.clone().ok_or(Not::Sent)?;
        // Something waited since this was asked. The news that ends it is the next thing read.
        if !self.counts(live.tie.press(), joined.code.as_ref()) {
            return Err(Not::Wanted);
        }
        if !live.sent {
            // A try before this one may have left one of its two tracks.
            live.share.unpublish(&joined.room).await;
            if let Err(e) = live.share.publish(&joined.room).await {
                self.writes(Did::NotSent(Why::of(&format!("{e:#}"))));
                return Err(Not::Sent);
            }
            live.sent = true;
        }
        let connection = live.share.connection(&joined.room).ok_or(Not::Sent)?;
        let choice = live.choice;
        let preview = *self.preview.borrow();
        // A stream the API still knows may stay as it had it.
        let again = live.asked;
        if let Some(code) = live.code.clone() {
            live.asked = true;
            self.registers(code, connection.clone(), choice, preview).await?;
        }
        live.told = Some(Told {
            connection,
            choice,
            preview: (!again).then_some(preview),
            at: Instant::now(),
        });
        (live.noes, live.again) = (0, None);
        // A stream it didn't know has no cover.
        live.covered = None;
        *live.cover.lock().unwrap() = None;
        // And nobody looks at it yet.
        live.sends.lock().unwrap().stop();
        Ok(())
    }

    /// With each track of it, and again when the API forgot it: it starts as it's asked to there.
    async fn registers(
        &mut self,
        room: Code,
        from: Connection,
        choice: Choice,
        preview: bool,
    ) -> Result<(), Not> {
        let (api, kind) = (self.api.clone(), self.kind);
        let answer =
            self.unless_stopped(async move { api.start_sharing(&room, kind, &from, choice, preview).await });
        answer.await.ok_or(Not::Wanted)?.map_err(|why| {
            self.writes(Did::Refused((&why).into()));
            Not::Let(why)
        })
    }

    /// While it's live: a try that fails is made again, and what's refused again and again is over.
    async fn send_again(&mut self, mut live: Live) -> Option<Live> {
        let why = match self.send(&mut live).await {
            Ok(()) | Err(Not::Wanted) => return Some(live),
            Err(Not::Sent) => Some(self.no_longer_words().to_owned()),
            Err(Not::Let(NotShown::Full(why))) => {
                let _ = self.say.send(Say::Bad(why));
                return self.stop(Some(live), Why::ours("every place was taken")).await;
            }
            // The news of it was lost in a cut.
            Err(Not::Let(NotShown::Stopped(_))) => {
                let _ = self.say.send(Say::Note(STOPPED.into()));
                return self.stop(Some(live), Why::ours(BY_SOMEONE)).await;
            }
            Err(Not::Let(NotShown::Other(Problem::Refused(why)))) => Some(why),
            // It isn't there now, or I'm on my way back in. The others go on seeing what's sent.
            Err(Not::Let(_)) => None,
        };
        live.again = Some(Instant::now() + AGAIN);
        let Some(why) = why else { return Some(live) };
        live.noes += 1;
        if live.noes < NOES {
            return Some(live);
        }
        let _ = self.say.send(Say::Bad(why));
        self.stop(Some(live), Why::ours("it couldn't be sent again"))
            .await
    }

    /// Whoever watches sees no gap: the tracks stay.
    async fn change(&mut self, mut live: Live, press: Press<Shown>, choice: Choice) -> Live {
        let Stand::Live(before, _, had) = self.stand.borrow().clone() else {
            return live;
        };
        if !press.holds(&self.news.borrow().stay) {
            self.writes(Did::NotChanged(Why::ours(
                "it was pressed before I was in this room",
            )));
            return live;
        }
        let Shown { source, mut sound } = press.what().clone();
        let choice = choice.within(live.offer);
        let mut shown = before;
        if source != before {
            self.feeds.mine_shows(self.kind, None);
            // It can wait for the card. Stop doesn't: it's the next thing done, and takes all of it away.
            let Some(done) = self.unless_stopped(live.share.show(&press)).await else {
                return live;
            };
            match done {
                Ok(()) => {
                    shown = source;
                    live.covered = None;
                }
                Err(e) => {
                    self.writes(Did::NotChanged(Why::of(&format!("{e:#}"))));
                    let words = match self.kind {
                        Kind::Screen => NOT_CHANGED,
                        Kind::Camera => e
                            .downcast_ref()
                            .map_or(NOT_ANOTHER, |why| no_camera(why, NOT_ANOTHER)),
                    };
                    let _ = self.say.send(Say::Bad(words.into()));
                }
            }
            self.feeds.mine_shows(self.kind, Some(shown));
            // It took a while. The news that ends it is the next thing read.
            if !press.holds(&self.news.borrow().stay) {
                return live;
            }
        }
        // The same choice counts too: 60 pictures a second are tried again after the card fell behind.
        live.share.change(choice);
        if shown == source {
            live.share.hear(&press);
            live.tie.is_now(press);
        } else {
            // What was asked is another one's sound, not this one's.
            sound = had;
        }
        self.stand.send_replace(Stand::Live(shown, choice, sound));
        self.publish_sound(&live).await;
        if choice != live.choice {
            live.choice = choice;
            self.writes(Did::Changed(choice));
            if let (Some(code), Some(_)) = (live.code.clone(), &live.told) {
                // It only says how it's sent. What's sent has changed already.
                let (api, kind) = (self.api.clone(), self.kind);
                let answer =
                    self.unless_stopped(async move { api.change_sharing(&code, kind, choice).await });
                match (answer.await, &mut live.told) {
                    (Some(Ok(())), Some(told)) => told.choice = choice,
                    _ => live.again = Some(Instant::now() + AGAIN),
                }
            }
        }
        live
    }

    /// The connection ended, or there's a new one.
    async fn follow_the_room(&mut self, live: Option<Live>) -> Option<Live> {
        let mut live = live?;
        let joined = self.joined.borrow_and_update().clone();
        let press = live.tie.press();
        if joined
            .as_ref()
            .is_some_and(|joined| !press.is_for(joined.code.as_ref()))
        {
            return self.end(live, Over::Left).await;
        }
        live = self.unless_over(Some(live)).await?;
        live.joined = joined;
        if live.joined.is_none() {
            return Some(live);
        }
        // The look of each second may have waited for something else.
        if let Some(over) = live.tie.received(false, Instant::now()) {
            return self.end(live, over).await;
        }
        self.writes(Did::SentAgain);
        (live.sent, live.told, live.noes, live.again) = (false, None, 0, None);
        self.send_again(live).await
    }

    /// Once a second.
    async fn look(&mut self, live: Option<Live>) -> Option<Live> {
        let live = self.unless_over(live).await;
        let mut live = self.unless_muted(live).await?;
        let report = live.share.report();
        live.seconds += 1;
        self.write(&report, &mut live.pace);
        for note in &report.notes {
            if let Some(say) = said(note, self.kind) {
                let _ = self.say.send(Say::Note(say.into()));
            }
        }
        let silent = |note: &Note| matches!(note, Note::NoSound { .. });
        if let (true, Some(joined), true) = (report.notes.iter().any(silent), &live.joined, live.sent) {
            // Whoever watches has no sound to turn up any more. It isn't recorded again until the person shares again.
            let gone = self.unless_stopped(live.share.publish_sound(&joined.room)).await;
            if let Some(Err(e)) = gone {
                self.writes(Did::SoundNotTakenAway(Why::of(&format!("{e:#}"))));
            }
        }
        self.follow_the_screen(&live.share);
        if let Some(ended) = &report.ended {
            let _ = self.say.send(match ended {
                Ended::Gone => Say::Gone,
                Ended::Camera(why) => Say::Bad(no_camera(why, CAMERA_NO_LONGER).into()),
                Ended::Failed(_) => Say::Bad(self.no_longer_words().into()),
            });
            return self.stop(Some(live), ended.into()).await;
        }
        let joined = live.joined.as_ref();
        let connected = joined.is_some_and(|it| it.room.connection_state() == ConnectionState::Connected);
        if let Some(over) = live.tie.received(connected && live.sent, Instant::now()) {
            return self.end(live, over).await;
        }
        if live.again.is_none_or(|at| at <= Instant::now()) && self.is_behind(&live) {
            return self.send_again(live).await;
        }
        if live.again.is_none_or(|at| at <= Instant::now()) {
            self.says_preview(&mut live).await;
        }
        self.cover(&mut live).await;
        self.still(&mut live).await;
        Some(live)
    }

    /// Whether Home may show it, when the API has it otherwise. Off, nothing more goes from this moment.
    async fn says_preview(&mut self, live: &mut Live) {
        let on = *self.preview.borrow();
        if !on {
            live.sends.lock().unwrap().stop();
        }
        // One that isn't told yet is told with it.
        let (Some(code), Some(told)) = (live.code.clone(), &mut live.told) else {
            return;
        };
        if told.preview == Some(on) {
            return;
        }
        let (api, kind) = (self.api.clone(), self.kind);
        let answer = self.unless_stopped(async move { api.show_preview(&code, kind, on).await });
        match answer.await {
            // An older API has no pictures to show, and one that forgot this stream hears it with the stream.
            Some(Ok(()) | Err(Problem::Refused(_))) => told.preview = Some(on),
            _ => live.again = Some(Instant::now() + AGAIN),
        }
    }

    /// A small picture of it, when someone has Home open, and never otherwise. It's made of the one that's being sent.
    async fn still(&self, live: &mut Live) {
        let room = live
            .code
            .clone()
            .filter(|_| live.told.is_some() && live.joined.is_some());
        let longest = self.still_goes(&live.sends, room.as_ref());
        let (Some(room), Some(longest)) = (room, longest) else {
            return;
        };
        // Something else that's shared may have no picture yet.
        let Ok(small) = live.share.small((longest, longest)).await else {
            return;
        };
        let (api, sends, kind) = (self.api.clone(), live.sends.clone(), self.kind);
        // The rest doesn't wait for it.
        tokio::spawn(async move {
            let Ok(Some(file)) = tokio::task::spawn_blocking(move || jpeg(&small)).await else {
                return;
            };
            // It was turned off or ended meanwhile.
            if !sends.lock().unwrap().is_wanted(tokio::time::Instant::now()) {
                return;
            }
            let answer = api.send_still(&room, kind, file).await;
            sends.lock().unwrap().came(&answer, tokio::time::Instant::now());
        });
    }

    /// Whether one is to go now from this room, and how long its longer side may be. It counts as gone.
    fn still_goes(&self, sends: &Mutex<Sends>, room: Option<&Code>) -> Option<u32> {
        let (now, mut sends) = (tokio::time::Instant::now(), sends.lock().unwrap());
        sends.hears(&self.news.borrow(), self.kind, room, now);
        if !*self.preview.borrow() {
            sends.stop();
        }
        sends.is_due(now).then(|| {
            sends.goes(now, stills::apart());
            sends.longest
        })
    }

    /// The same screen, under another number. A camera keeps its own.
    fn follow_the_screen(&self, share: &Share) {
        let now = share.source();
        let stand = self.stand.borrow().clone();
        if let Stand::Live(before, choice, sound) = stand
            && before != now
        {
            self.feeds.mine_shows(self.kind, Some(now));
            self.stand.send_replace(Stand::Live(now, choice, sound));
        }
    }

    /// What's seen of it from outside: its colours, never the picture. Only when they changed.
    async fn cover(&self, live: &mut Live) {
        let Some(code) = live.code.clone() else { return };
        if live.joined.is_none()
            || live.told.is_none()
            || live.covered.is_some_and(|at| at.elapsed() < COVERS)
        {
            return;
        }
        live.covered = Some(Instant::now());
        // Without one, it's covered in dark squares. Something else that's shared may have no picture yet.
        let Ok(small) = live.share.small(COVERED).await else {
            live.covered = None;
            return;
        };
        let Some(cover) = Cover::of(&small.points, small.width as usize, small.height as usize) else {
            return;
        };
        if live.cover.lock().unwrap().as_ref() == Some(&cover) {
            return;
        }
        let (api, has, kind) = (self.api.clone(), live.cover.clone(), self.kind);
        // The rest doesn't wait for it. One that didn't get there goes again the next time.
        tokio::spawn(async move {
            if api.cover(&code, kind, &cover).await.is_ok() {
                *has.lock().unwrap() = Some(cover);
            }
        });
    }

    /// It isn't in the room, or the API doesn't know it as it is: another track, other choices, or a share it forgot.
    fn is_behind(&self, live: &Live) -> bool {
        let Some(joined) = &live.joined else { return false };
        let (true, Some(told)) = (live.sent, &live.told) else {
            // In the room it's sent at once; the API hears of it when it has my seat.
            return !live.sent || live.tie.can_be_told(&self.news.borrow());
        };
        let Some(connection) = live.share.connection(&joined.room) else {
            return false;
        };
        let now = self.news.borrow();
        let forgotten = live.code.is_some()
            && live.tie.can_be_told(&now)
            && now.room.is_some()
            && !now.shares(self.kind)
            && told.at.elapsed() > FORGOTTEN;
        told.connection != connection || told.choice != live.choice || forgotten
    }

    /// The first seconds, what isn't well, and now and then what is.
    fn write(&self, report: &Report, pace: &mut Pace) {
        for note in &report.notes {
            self.writes(note.into());
        }
        let second = Second::from(report);
        if pace.writes(&second) {
            self.writes(Did::Second(second));
        }
    }

    fn writes(&self, did: Did) {
        self.log.add(Entry::Share(self.kind, did));
    }

    async fn stop(&mut self, live: Option<Live>, why: Why) -> Option<Live> {
        let live = live?;
        self.stand.send_replace(Stand::Not);
        self.feeds.mine_ends(self.kind);
        self.writes(Did::Stopped {
            seconds: live.seconds,
            why,
        });
        self.take_away(&live).await;
        None
    }

    /// Nothing more goes from now on. The API is told before the track goes, so the others see it end and not freeze.
    async fn take_away(&self, live: &Live) {
        live.sends.lock().unwrap().stop();
        live.share.close();
        live.share.hush();
        if let (Some(code), true) = (live.code.clone(), live.asked) {
            let (api, kind) = (self.api.clone(), self.kind);
            // Without an answer, the video server tells the API that the track is gone.
            let told = tokio::spawn(async move { api.stop_sharing(&code, kind).await });
            let _ = tokio::time::timeout(GOODBYE, told).await;
        }
        if let Some(joined) = &live.joined {
            live.share.unpublish(&joined.room).await;
        }
    }
}

/// Why my camera isn't on, in one short line. `otherwise` is for what says nothing to a person.
fn no_camera(why: &NoCamera, otherwise: &'static str) -> &'static str {
    match why {
        NoCamera::None => "No camera was found.",
        NoCamera::Taken => "Your camera is in use by another program.",
        NoCamera::Blocked => "Your camera is blocked in Windows' privacy settings.",
        NoCamera::Gone => "Your camera was disconnected.",
        NoCamera::Failed(_) => otherwise,
    }
}

/// In one short line, and only what the person would notice.
fn said(note: &Note, kind: Kind) -> Option<&'static str> {
    match note {
        // It went at this size and pace already.
        Note::Moved { .. } if kind == Kind::Camera => None,
        Note::Halved => Some(HALVED),
        Note::Moved {
            to: Way::Processor, ..
        } => Some(ON_THE_PROCESSOR),
        Note::NoSound { .. } => Some(WITHOUT_SOUND),
        // The others go on. Which one it is would be one more thing to read, and is in the log.
        Note::LeftOut { .. } => None,
        // Whoever watches saw it stand still for a moment, and that's over.
        Note::Moved { .. } | Note::Reset { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{self, Answer};
    use xove_core::{
        camera::CAMERA,
        now::{Link, Seat},
        press::{Gate, Stay},
        sharing::{MAIN, Quality},
    };
    use xove_share::{
        CameraId,
        testing::{
            camera::{MadeUp, SEEN},
            friend::{join, next},
            window::TestWindow,
        },
    };

    const ROOM: &str = "K7Q2PX9M";
    fn in_the_room() -> Now {
        let me = serde_json::json!({"code": "MEMEMEME", "name": "Hugo", "status": "MEMBER", "setUp": true});
        let room = serde_json::json!({
            "streams": [{
                "kind": "screen", "code": "MEMEMEME", "name": "Hugo", "since": "2026-12-29T00:00:00Z",
                "settings": Choice::default(),
            }],
            "free": 5,
        });
        let mut now = Now {
            link: Link::Live,
            me: Some(serde_json::from_value(me).unwrap()),
            wants: Some(ROOM.into()),
            at: Some(ROOM.into()),
            seat: Seat::In,
            room: Some(serde_json::from_value(room).unwrap()),
            ..Now::default()
        };
        now.follow_stay();
        now
    }

    /// Pressed there. These are about the picture, and record nothing.
    fn share(source: Source, choice: Choice, stay: &Stay) -> Ask {
        let sound = Sound::off();
        Ask::Share(Gate::of_a_test().press(Shown { source, sound }, stay), choice)
    }

    /// Pressed there: the sound of my first screen, on or off.
    fn heard(on: bool, screen: isize) -> Ask {
        let source = Source::Screen(xove_share::ScreenId(screen));
        let sound = Sound {
            on,
            ..Sound::default()
        };
        Ask::Sound(Gate::of_a_test().press(Shown { source, sound }, &in_the_room().stay))
    }

    #[tokio::test]
    async fn a_sound_by_itself_starts_nothing() {
        let (api, asked) = made_up::api(|_| Answer::ok("{}"));
        let (_now, news) = watch::channel(in_the_room());
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sharing.txt");
        let (mut sharer, made) = sharer(api, news, Log::new(Some(file.clone())));
        assert!(sharer.does(None, heard(true, 1)).await.is_none());
        assert_eq!(*made.stands.borrow(), Stand::Not);
        assert!(!made.stands.has_changed().unwrap() && asked.lock().unwrap().is_empty());
        crate::log::written();
        assert!(!file.exists(), "nor is it said that it was asked for");
    }

    #[tokio::test]
    async fn of_quick_presses_on_the_sound_only_the_last_counts() {
        let (api, _) = made_up::api(|_| Answer::ok("{}"));
        let (_now, news) = watch::channel(in_the_room());
        let (mut sharer, made) = sharer(api, news, Log::new(None));
        for on in [true, false, true] {
            made.asks.send(heard(on, 1)).unwrap();
        }
        made.asks.send(Ask::Stop).unwrap();
        made.asks.send(heard(true, 2)).unwrap();
        let Ask::Sound(first) = heard(false, 1) else {
            unreachable!()
        };
        assert!(sharer.last_of_them(first).what().sound.on);
        // What was asked in between keeps its place, and so does what came after it.
        assert!(matches!(sharer.later.pop_front(), Some(Ask::Stop)));
        assert!(matches!(sharer.later.pop_front(), Some(Ask::Sound(_))));
        assert!(sharer.later.is_empty());
    }

    struct Made {
        asks: mpsc::UnboundedSender<Ask>,
        lend: watch::Sender<Option<Joined>>,
        stands: watch::Receiver<Stand>,
        said: mpsc::UnboundedReceiver<Say>,
    }

    fn sharer(api: Api, news: watch::Receiver<Now>, log: Log) -> (Sharer, Made) {
        let (lend, joined) = watch::channel(None);
        let (asks, asked) = mpsc::unbounded_channel();
        let (stand, stands) = watch::channel(Stand::Not);
        let (say, said) = mpsc::unbounded_channel();
        let sharer = Sharer {
            kind: Kind::Screen,
            cameras: MadeUp::with(&[]),
            or: Else::First,
            api,
            news,
            joined,
            asks: asked,
            stand,
            say,
            log,
            feeds: Feeds::default(),
            preview: watch::channel(true).1,
            later: VecDeque::new(),
        };
        let made = Made {
            asks,
            lend,
            stands,
            said,
        };
        (sharer, made)
    }

    #[tokio::test]
    async fn nothing_is_shared_or_recorded_because_the_site_says_so() {
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        // It says that I'm in a room, and that my screen is shared there.
        let (now, news) = watch::channel(in_the_room());
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sharing.txt");
        let (sharer, made) = sharer(api, news, Log::new(Some(file.clone())));
        let runs = tokio::spawn(sharer.run());
        for _ in 0..20 {
            // And that someone who looks after it muted it, and stopped it.
            now.send_modify(|now| {
                *now = in_the_room();
                now.silenced.sound += 1;
            });
            made.lend.send_replace(None);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(*made.stands.borrow(), Stand::Not);
        drop(made.asks);
        runs.await.unwrap();
        crate::log::written();
        assert!(!file.exists() && heard.lock().unwrap().is_empty());
    }

    async fn soon(what: &str, is_so: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !is_so() {
            assert!(Instant::now() < end, "never: {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// The whole way: from the window's asks to a friend who watches, with an API that only writes down what it hears.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a graphics card, a desk and a video server"]
    async fn a_share_lasts_through_changes_and_cuts_and_ends_when_its_told() {
        let window = TestWindow::open(480, 270);
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        let count = |what: &str| {
            let heard = heard.lock().unwrap();
            heard
                .iter()
                .filter(|asked| asked.what == format!("POST /api/rooms/{ROOM}/{what}"))
                .count()
        };
        let (now, news) = watch::channel(in_the_room());
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sharing.txt");
        let (sharer, made) = sharer(api, news, Log::new(Some(file.clone())));
        tokio::spawn(sharer.run());
        let Made {
            asks,
            lend,
            stands,
            mut said,
        } = made;
        let is_live = || matches!(*stands.borrow(), Stand::Live(..));

        let stay = now.borrow().stay.clone();
        // With no video there's nowhere to send it.
        asks.send(share(window.source(), Choice::default(), &stay))
            .unwrap();
        assert_eq!(said.recv().await, Some(Say::Bad(NOT_STARTED.into())));

        let mut friend = join("FRIEND", "E").await;
        let joins = async || {
            let me = join("ME", "E").await;
            Joined {
                room: Arc::new(me.room),
                code: Some(ROOM.into()),
            }
        };
        let first = joins().await;
        lend.send_replace(Some(first.clone()));
        asks.send(share(window.source(), Choice::default(), &stay))
            .unwrap();
        soon("it's live", is_live).await;
        assert_eq!(count("streams"), 1);
        let covers = || {
            let what = format!("PUT /api/rooms/{ROOM}/streams/screen/cover");
            heard
                .lock()
                .unwrap()
                .iter()
                .filter(|asked| asked.what == what)
                .count()
        };
        soon("its cover is there", || covers() == 1).await;
        let mut video = friend.watch(MAIN).await;
        next(&mut video).await.shows((480, 270));
        assert!(now.borrow().shares(Kind::Screen));

        let less = Choice {
            quality: Quality::Half,
            sixty: false,
            ..Choice::default()
        };
        asks.send(share(window.source(), less, &stay)).unwrap();
        soon("the API hears of the change", || {
            count("streams/screen/settings") == 1
        })
        .await;
        while next(&mut video).await.width != 1280 {}

        // The connection ends, and another one takes its place.
        lend.send_replace(None);
        first.room.close().await.unwrap();
        drop(video);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(is_live());
        lend.send_replace(Some(joins().await));
        soon("the API hears of the new track", || count("streams") == 2).await;
        let mut video = friend.watch(MAIN).await;
        let seen = next(&mut video).await;
        assert_eq!(seen.width, 1280);
        seen.shows((480, 270));

        // It started again, and knows of no streams.
        now.send_modify(|now| now.room.as_mut().unwrap().streams.clear());
        soon("the API is told again", || count("streams") == 3).await;

        asks.send(Ask::Stop).unwrap();
        soon("it stopped", || *stands.borrow() == Stand::Not).await;
        soon("the API hears of it", || count("streams/screen/stop") == 1).await;
        soon("the tracks are gone", || {
            let people = friend.room.remote_participants();
            people.values().all(|one| one.track_publications().is_empty())
        })
        .await;

        // Leaving the room ends it too.
        asks.send(share(window.source(), less, &stay)).unwrap();
        soon("it's live", is_live).await;
        now.send_modify(|now| {
            (now.wants, now.at, now.seat) = (None, None, Seat::Out);
            now.follow_stay();
        });
        soon("it stopped", || *stands.borrow() == Stand::Not).await;
        assert!(said.try_recv().is_err());

        crate::log::written();
        let log = std::fs::read_to_string(file).unwrap();
        for part in [
            "not started: no connection",
            "started: Xovê",
            "sent again",
            "stopped after",
        ] {
            assert!(log.contains(part), "{part}: {log}");
        }
        for name in [ROOM, "PA_", "TR_", "Xovê's test"] {
            assert!(!log.contains(name), "{name}: {log}");
        }
    }

    /// The same, with an API that's slow, away, or says no.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a graphics card, a desk and a video server"]
    async fn stop_never_waits_and_a_room_with_no_place_left_ends_a_share() {
        #[derive(Clone, Copy, PartialEq)]
        enum Is {
            Well,
            Away,
            Full,
            Slow,
        }
        const FULL: &str = "The room already has 6 streams.";
        let window = TestWindow::open(480, 270);
        let is = Arc::new(std::sync::Mutex::new(Is::Well));
        let now_is = is.clone();
        let (api, heard) = made_up::api(move |_| {
            let is = *is.lock().unwrap();
            match is {
                Is::Well => Answer::ok("{}"),
                Is::Away => Answer::no(503),
                Is::Full => Answer {
                    status: 409,
                    body: format!(r#"{{"detail":"{FULL}","reason":"full"}}"#).into(),
                },
                Is::Slow => {
                    std::thread::sleep(Duration::from_secs(6));
                    Answer::ok("{}")
                }
            }
        });
        let set = |to| *now_is.lock().unwrap() = to;
        let starts = || {
            let heard = heard.lock().unwrap();
            let start = format!("POST /api/rooms/{ROOM}/streams");
            heard.iter().filter(|asked| asked.what == start).count()
        };
        let (_now, news) = watch::channel(in_the_room());
        let stay = news.borrow().stay.clone();
        let (sharer, mut made) = sharer(api, news, Log::new(None));
        tokio::spawn(sharer.run());
        let share = || share(window.source(), Choice::default(), &stay);
        let mut friend = join("FRIEND", "F").await;
        let joins = async || {
            let me = join("ME", "F").await;
            Joined {
                room: Arc::new(me.room),
                code: Some(ROOM.into()),
            }
        };
        let is_live = || matches!(*made.stands.borrow(), Stand::Live(..));
        let cut = async |before: &Joined| {
            made.lend.send_replace(None);
            before.room.close().await.unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
            let again = joins().await;
            made.lend.send_replace(Some(again.clone()));
            again
        };

        let first = joins().await;
        made.lend.send_replace(Some(first.clone()));
        made.asks.send(share()).unwrap();
        soon("it's live", is_live).await;

        // Away after a cut: the friend sees it all the same, and the API hears of it when it's back.
        set(Is::Away);
        let before = starts();
        let second = cut(&first).await;
        let mut video = friend.watch(MAIN).await;
        next(&mut video).await.shows((480, 270));
        soon("it's tried again", || starts() >= before + 2).await;
        assert!(is_live());
        set(Is::Well);
        let before = starts();
        soon("it's told", || starts() == before + 1).await;
        tokio::time::sleep(AGAIN + Duration::from_secs(1)).await;
        assert_eq!(starts(), before + 1, "once");
        assert!(is_live());

        // Slow: nothing more goes, and soon the tracks are gone too.
        set(Is::Slow);
        let from = Instant::now();
        made.asks.send(Ask::Stop).unwrap();
        soon("the tracks are gone", || {
            let people = friend.room.remote_participants();
            people.values().all(|one| one.track_publications().is_empty())
        })
        .await;
        assert!(from.elapsed() < Duration::from_secs(3), "{:?}", from.elapsed());
        assert_eq!(*made.stands.borrow(), Stand::Not);

        // Stop while it's being told that it began.
        made.asks.send(share()).unwrap();
        soon("it starts", || *made.stands.borrow() == Stand::Starting).await;
        let from = Instant::now();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        made.asks.send(Ask::Stop).unwrap();
        soon("it stopped", || *made.stands.borrow() == Stand::Not).await;
        assert!(from.elapsed() < Duration::from_secs(5), "{:?}", from.elapsed());
        assert!(made.said.try_recv().is_err(), "nobody asks why");

        // Someone took the last place during the cut.
        set(Is::Well);
        made.asks.send(share()).unwrap();
        soon("it's live", is_live).await;
        set(Is::Full);
        cut(&second).await;
        let says = tokio::time::timeout(Duration::from_secs(15), made.said.recv()).await;
        assert_eq!(says.unwrap(), Some(Say::Bad(FULL.into())));
        soon("it stopped", || *made.stands.borrow() == Stand::Not).await;
    }

    #[tokio::test]
    async fn what_was_pressed_before_this_stay_starts_nothing() {
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        let (now, news) = watch::channel(in_the_room());
        let before = news.borrow().stay.clone();
        // Out, and in again: nobody looked in between.
        now.send_modify(|now| {
            now.seat = Seat::Out;
            now.follow_stay();
            now.seat = Seat::In;
            now.follow_stay();
        });
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sharing.txt");
        let (sharer, mut made) = sharer(api, news, Log::new(Some(file.clone())));
        let runs = tokio::spawn(sharer.run());
        let window = Source::Window(xove_share::WindowId(1));
        for stay in [before, Stay::default()] {
            made.asks.send(share(window, Choice::default(), &stay)).unwrap();
            assert_eq!(made.said.recv().await, Some(Say::Bad(NOT_STARTED.into())));
        }
        drop(made.asks);
        runs.await.unwrap();
        assert_eq!(*made.stands.borrow(), Stand::Not);
        crate::log::written();
        let log = std::fs::read_to_string(file).unwrap();
        assert_eq!(log.matches("pressed in another room").count(), 2, "{log}");
        assert!(heard.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn what_was_pressed_is_looked_at_again_once_the_site_answers() {
        type Change = fn(&mut Now);
        let changes: [(&str, Change, bool); 4] = [
            ("nothing", |_| {}, true),
            ("a cut", |now| now.link = Link::Cut, true),
            ("out", |now| now.seat = Seat::Out, false),
            ("sleep", |now| now.slept += 1, false),
        ];
        for (what, change, counts) in changes {
            let (now, news) = watch::channel(in_the_room());
            // While it's asked.
            let (api, _) = made_up::api(move |_| {
                now.send_modify(|now| {
                    change(now);
                    now.follow_stay();
                });
                Answer::ok("{}")
            });
            let sound = Sound::off();
            let source = Source::Window(xove_share::WindowId(1));
            let press = Gate::of_a_test().press(Shown { source, sound }, &news.borrow().stay);
            let (mut sharer, _made) = sharer(api, news, Log::new(None));
            let offer = sharer.offer(&press, Some(&ROOM.to_owned())).await;
            assert_eq!(offer.is_ok(), counts, "{what}");
        }
    }

    #[tokio::test]
    async fn a_stop_is_heard_before_the_answer_and_a_new_choice_after_it() {
        let (api, _heard) = made_up::api(|_| Answer::ok("{}"));
        let (_now, news) = watch::channel(in_the_room());
        let (mut sharer, made) = sharer(api, news, Log::new(None));
        let share = || {
            let window = Source::Window(xove_share::WindowId(1));
            share(window, Choice::default(), &Stay::default())
        };

        let (tell, told) = tokio::sync::oneshot::channel();
        made.asks.send(share()).unwrap();
        let answer = async {
            tokio::task::yield_now().await;
            tell.send(7).unwrap();
        };
        let (answer, ()) = tokio::join!(sharer.unless_stopped(told), answer);
        assert_eq!(answer.unwrap(), Ok(7));
        assert!(matches!(sharer.later.pop_front(), Some(Ask::Share(..))));

        made.asks.send(share()).unwrap();
        made.asks.send(Ask::Stop).unwrap();
        assert_eq!(sharer.unless_stopped(std::future::pending::<()>()).await, None);
        assert!(matches!(sharer.later.pop_front(), Some(Ask::Stop)));
        assert!(sharer.later.is_empty(), "what was asked before it is off");
    }

    /// Pressed there: this camera of a test's.
    fn filmed(id: u64, stay: &Stay) -> Press<Shown> {
        let source = Source::Camera(CameraId(id));
        let sound = Sound::off();
        Gate::of_a_test().press(Shown { source, sound }, stay)
    }

    fn camera_sharer(api: Api, news: watch::Receiver<Now>, log: Log) -> (Sharer, Made, Arc<MadeUp>) {
        let cameras = MadeUp::with(&["Desk", "Door"]);
        let (mut sharer, made) = sharer(api, news, log);
        (sharer.kind, sharer.cameras) = (Kind::Camera, cameras.clone());
        (sharer, made, cameras)
    }

    #[tokio::test]
    async fn a_camera_that_cant_be_had_says_why_and_stays_closed() {
        let (api, _) = made_up::api(|_| Answer::ok("{}"));
        let (_now, news) = watch::channel(in_the_room());
        let press = filmed(1, &news.borrow().stay);
        let (mut sharer, _made, cameras) = camera_sharer(api, news, Log::new(None));
        for (why, words) in [
            (NoCamera::Taken, "Your camera is in use by another program."),
            (
                NoCamera::Blocked,
                "Your camera is blocked in Windows' privacy settings.",
            ),
            (NoCamera::Failed("0x1".into()), NOT_ON),
        ] {
            *cameras.refuses.lock().unwrap() = Some(why);
            let said = sharer.film(&press, Limits::default()).await.err();
            assert_eq!(said, Some(Some(words.into())));
            assert_eq!(cameras.on(), 0, "{words}");
        }
        *cameras.refuses.lock().unwrap() = None;
        cameras.has(&[]);
        let said = sharer.film(&press, Limits::default()).await.err();
        assert_eq!(said, Some(Some("No camera was found.".into())));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn going_out_or_stop_while_it_starts_closes_it_and_says_nothing() {
        type Leaves = fn(&watch::Sender<Now>, &mpsc::UnboundedSender<Ask>);
        let ways: [(&str, Leaves); 3] = [
            ("out", |now, _| {
                now.send_modify(|now| {
                    now.seat = Seat::Out;
                    now.follow_stay();
                });
            }),
            ("sleep", |now, _| {
                now.send_modify(|now| {
                    now.slept += 1;
                    now.follow_stay();
                });
            }),
            ("stop", |_, asks| asks.send(Ask::Stop).unwrap()),
        ];
        for (what, leaves) in ways {
            let (api, _) = made_up::api(|_| Answer::ok("{}"));
            let (now, news) = watch::channel(in_the_room());
            let press = filmed(1, &news.borrow().stay);
            let (mut sharer, made, cameras) = camera_sharer(api, news, Log::new(None));
            *cameras.silent.lock().unwrap() = true;
            let films = tokio::spawn(async move { sharer.film(&press, Limits::default()).await.err() });
            soon("its light is on", || cameras.on() == 1).await;
            leaves(&now, &made.asks);
            assert_eq!(films.await.unwrap(), Some(None), "{what}");
            soon("its light is off", || cameras.on() == 0).await;
        }
    }

    #[tokio::test]
    async fn the_news_never_turn_a_camera_on() {
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        let mut there = in_the_room();
        there.room.as_mut().unwrap().streams[0].kind = Kind::Camera;
        assert!(there.shares(Kind::Camera) && !there.shares(Kind::Screen));
        let (now, news) = watch::channel(there.clone());
        let (sharer, made, cameras) = camera_sharer(api, news, Log::new(None));
        let runs = tokio::spawn(sharer.run());
        for _ in 0..20 {
            now.send_modify(|now| now.clone_from(&there));
            made.lend.send_replace(None);
            tokio::task::yield_now().await;
        }
        // Everything said before it is done when it ends.
        drop(made.asks);
        runs.await.unwrap();
        assert_eq!(*made.stands.borrow(), Stand::Not);
        assert_eq!(cameras.opened(), 0);
        assert!(heard.lock().unwrap().is_empty());
    }

    /// From the button to a friend who watches, with a camera that was made up.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a graphics card and a video server"]
    async fn my_camera_goes_to_the_room_and_never_comes_back_by_itself() {
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        let asked = |what: &str| {
            let heard = heard.lock().unwrap();
            heard.iter().filter(|asked| asked.what == what).count()
        };
        let streams = format!("POST /api/rooms/{ROOM}/streams");
        let (now, news) = watch::channel(in_the_room());
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("camera.txt");
        let (sharer, mut made, cameras) = camera_sharer(api, news, Log::new(Some(file.clone())));
        let runs = tokio::spawn(sharer.run());
        let press = |id| Ask::Film(filmed(id, &now.borrow().stay), Else::First);
        let mut friend = join("FRIEND", "L").await;
        let room = Arc::new(join("ME", "L").await.room);
        let code = Some(ROOM.into());
        let joined = Joined {
            room: room.clone(),
            code,
        };
        made.lend.send_replace(Some(joined));

        // Discord has it. The next press tries again.
        *cameras.refuses.lock().unwrap() = Some(NoCamera::Taken);
        made.asks.send(press(1)).unwrap();
        let taken = "Your camera is in use by another program.";
        assert_eq!(made.said.recv().await, Some(Say::Bad(taken.into())));
        assert_eq!((asked(&streams), cameras.on()), (0, 0));
        *cameras.refuses.lock().unwrap() = None;

        // One that was pointed out is that one or none.
        let gone = filmed(7, &now.borrow().stay);
        made.asks.send(Ask::Film(gone, Else::No)).unwrap();
        assert_eq!(
            made.said.recv().await,
            Some(Say::Bad("No camera was found.".into()))
        );
        assert_eq!((asked(&streams), cameras.on()), (0, 0));

        // The one of last time, gone since, gives its place to the first.
        made.asks.send(press(7)).unwrap();
        let is_live =
            |id| matches!(*made.stands.borrow(), Stand::Live(Source::Camera(on), ..) if on == CameraId(id));
        soon("it's live", || is_live(1)).await;
        assert_eq!(asked(&streams), 1);
        let body = {
            let heard = heard.lock().unwrap();
            let start = heard.iter().find(|asked| asked.what == streams).unwrap();
            start.body.clone()
        };
        assert!(
            body.contains(r#""kind":"camera""#) && body.contains(r#""quality":"720p""#),
            "{body}"
        );
        let mut video = friend.watch(CAMERA).await;
        next(&mut video).await.shows(SEEN);
        let cover = format!("PUT /api/rooms/{ROOM}/streams/camera/cover");
        soon("its cover is there", || asked(&cover) == 1).await;

        made.asks.send(press(2)).unwrap();
        soon("the other one is on", || is_live(2)).await;
        soon("the first is off", || cameras.on() == 1).await;
        next(&mut video).await.shows(SEEN);

        // Another program takes it.
        *cameras.breaks.lock().unwrap() = Some(NoCamera::Taken);
        assert_eq!(made.said.recv().await, Some(Say::Bad(taken.into())));
        soon("it's off", || *made.stands.borrow() == Stand::Not).await;
        assert_eq!(cameras.on(), 0);
        *cameras.breaks.lock().unwrap() = None;

        made.asks.send(press(1)).unwrap();
        soon("it's live", || is_live(1)).await;
        now.send_modify(|now| {
            now.slept += 1;
            now.follow_stay();
        });
        assert_eq!(made.said.recv().await, Some(Say::Ended(ROOM.into())));
        soon("it's off", || *made.stands.borrow() == Stand::Not).await;
        assert_eq!(cameras.on(), 0);
        let (opened, stops) = (cameras.opened(), format!("{streams}/camera/stop"));
        soon("the API heard of each", || asked(&stops) == 2).await;
        for _ in 0..20 {
            now.send_modify(Now::follow_stay);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(cameras.opened(), opened, "it never starts again by itself");

        crate::log::written();
        let log = std::fs::read_to_string(file).unwrap();
        for name in [ROOM, "PA_", "TR_", "Desk", "Door"] {
            assert!(!log.contains(name), "{name}: {log}");
        }
        assert!(log.contains("another program has the camera"), "{log}");
        // Out in order: a room that's let go of while everything ends takes the test's program with it now and then.
        drop(made.asks);
        runs.await.unwrap();
        room.close().await.unwrap();
        friend.room.close().await.unwrap();
    }

    /// The API started again: it knows none of it, and a stream it hears of for the first time may be seen on Home.
    #[tokio::test]
    async fn one_with_its_preview_off_says_so_each_time_its_registered_and_sends_no_picture() {
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        let (now, news) = watch::channel(in_the_room());
        let (mut sharer, _made) = sharer(api, news, Log::new(None));
        let (turn, preview) = watch::channel(false);
        sharer.preview = preview;
        let room = Code::from(ROOM);
        let asks = |seconds: u64| {
            let wanted = serde_json::json!({ "room": ROOM, "kind": "screen", "seconds": seconds });
            let wanted = stills::Wanted {
                number: now.borrow().still_wanted.len() as u32 + 1,
                ..serde_json::from_value(wanted).unwrap()
            };
            now.send_modify(|now| _ = now.still_wanted.insert(Kind::Screen, wanted));
        };
        for again in ["first", "after the API started again"] {
            let from = Connection {
                participant: "PA".into(),
                track: "TR".into(),
            };
            let on = *sharer.preview.borrow();
            let registers = sharer.registers(room.clone(), from, Choice::default(), on);
            assert!(registers.await.is_ok());
            let said = heard.lock().unwrap().pop().unwrap();
            assert_eq!(said.what, format!("POST /api/rooms/{ROOM}/streams"), "{again}");
            assert!(said.body.contains(r#""preview":false"#), "{again}: {}", said.body);
            // Whatever the API asks.
            let sends = Mutex::new(Sends::default());
            asks(30);
            assert_eq!(sharer.still_goes(&sends, Some(&room)), None, "{again}");
        }
        // On again, the next time someone looks one goes: one, and not at once the next.
        turn.send_replace(true);
        let sends = Mutex::new(Sends::default());
        assert_eq!(sharer.still_goes(&sends, Some(&room)), Some(stills::LONGEST));
        assert_eq!(sharer.still_goes(&sends, Some(&room)), None);
    }

    /// From a friend who opens Home to the picture of a camera that was made up.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a graphics card and a video server"]
    async fn a_picture_goes_only_when_someone_looks_and_it_is_on() {
        let (api, heard) = made_up::api(|_| Answer::ok("{}"));
        let asked = |what: &str| {
            let heard = heard.lock().unwrap();
            heard.iter().filter(|asked| asked.what == what).count()
        };
        let (now, news) = watch::channel(in_the_room());
        let (mut sharer, made, _cameras) = camera_sharer(api, news, Log::new(None));
        let (turn, preview) = watch::channel(true);
        sharer.preview = preview;
        let runs = tokio::spawn(sharer.run());
        let room = Arc::new(join("ME", "H").await.room);
        made.lend.send_replace(Some(Joined {
            room: room.clone(),
            code: Some(ROOM.into()),
        }));
        let press = Ask::Film(filmed(1, &now.borrow().stay), Else::First);
        made.asks.send(press).unwrap();
        soon("it's live", || matches!(*made.stands.borrow(), Stand::Live(..))).await;
        let of = |what: &str| format!("PUT /api/rooms/{ROOM}/streams/camera/{what}");
        let (still, says) = (of("still"), of("preview"));
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(asked(&still), 0, "nobody looks");
        let mut number = 0;
        let mut looks = || {
            number += 1;
            let wanted = stills::Wanted {
                room: ROOM.into(),
                kind: Some(Kind::Camera),
                seconds: 30,
                number,
            };
            now.send_modify(|now| _ = now.still_wanted.insert(Kind::Camera, wanted));
        };
        looks();
        soon("one goes", || asked(&still) == 1).await;
        turn.send_replace(false);
        soon("the API hears it", || asked(&says) == 1).await;
        looks();
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(asked(&still), 1, "it's off");
        turn.send_replace(true);
        soon("and again", || asked(&says) == 2).await;
        looks();
        soon("another goes", || asked(&still) == 2).await;
        drop(made.asks);
        runs.await.unwrap();
        room.close().await.unwrap();
    }

    #[test]
    fn only_what_shows_is_said() {
        let moved = |to| Note::Moved {
            from: Way::Amd,
            to,
            why: "why".into(),
        };
        assert_eq!(said(&moved(Way::Windows), Kind::Screen), None);
        assert_eq!(said(&moved(Way::Processor), Kind::Screen), Some(ON_THE_PROCESSOR));
        assert_eq!(said(&Note::Halved, Kind::Screen), Some(HALVED));
        assert_eq!(
            said(&Note::NoSound { why: "why".into() }, Kind::Screen),
            Some(WITHOUT_SOUND)
        );
        assert_eq!(said(&Note::Reset { why: "why".into() }, Kind::Screen), None);
        assert_eq!(said(&Note::LeftOut { why: "why".into() }, Kind::Screen), None);
    }
}
