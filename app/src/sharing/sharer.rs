//! Keeps my screen in the room: starts it, says it to the API, sends it again after a cut, and notices when it ends.
use super::log::Log;
use crate::{join::words, streams::Feeds};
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
    look::Cover,
    now::Now,
    press::Press,
    room::{Code, Kind},
    sharing::{Choice, Connection, Ended, NotShown, Note, Offer, Over, Report, Tie, Way},
    sound::Sound,
    view::Which,
};
use xove_share::{Share, Shown, Source};

pub const NOT_STARTED: &str = "Couldn't start sharing your screen.";
const NOT_CHANGED: &str = "Couldn't change what you share.";
const NO_LONGER: &str = "Your screen could not be sent any more.";
const CLOSED: &str = "What you shared was closed.";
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
/// How often a share that goes well is written in the log.
const WELL: u32 = 30;

/// For the log.
const ELSEWHERE: &str = "it was pressed in another room, before I was in this one, or before the PC slept";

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
    Stop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    /// My share in this room ended, and I may think it goes on. It never starts again by itself.
    Ended(Code),
}

pub struct Sharer {
    pub api: Api,
    pub news: watch::Receiver<Now>,
    pub joined: watch::Receiver<Option<Joined>>,
    pub asks: mpsc::UnboundedReceiver<Ask>,
    pub stand: watch::Sender<Stand>,
    pub say: mpsc::UnboundedSender<Say>,
    pub log: Log,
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
    /// When its cover was last made, and the one the API has.
    covered: Option<Instant>,
    cover: Arc<Mutex<Option<Cover>>>,
}

/// What the API knows, and since when.
struct Told {
    connection: Connection,
    choice: Choice,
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
                }
                _ = second.tick(), if live.is_some() => live = self.look(live).await,
            }
        }
    }

    async fn does(&mut self, live: Option<Live>, ask: Ask) -> Option<Live> {
        match ask {
            Ask::Share(press, choice) => self.share(live, press, choice).await,
            Ask::Stop => self.stop(live, "asked").await,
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
        match over {
            None => Some(live),
            Some(over) => self.end(live, over).await,
        }
    }

    /// Nobody pressed Stop.
    async fn end(&mut self, live: Live, over: Over) -> Option<Live> {
        let room = live.tie.press().room().cloned();
        let live = self.stop(Some(live), over.why()).await;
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
        let Shown { source, sound } = *press.what();
        self.stand.send_replace(Stand::Starting);
        let started = self.start(press, choice).await;
        match started {
            Ok(live) => {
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

    /// What to say of one that isn't in the room.
    fn not_started(&mut self, why: &str) -> Option<String> {
        self.log.line(&format!("not started: {why}"));
        Some(NOT_STARTED.to_owned())
    }

    /// What the site lets me share. By the time it answers the press may count no more.
    async fn offer(&mut self, press: &Press<Shown>, room: Option<&Code>) -> Result<Offer, Option<String>> {
        let api = self.api.clone();
        let offer = self.unless_stopped(async move { api.share_offer().await }).await;
        let offer = offer.ok_or(None)?;
        if !self.counts(press, room) {
            return Err(self.not_started(ELSEWHERE));
        }
        Ok(offer.unwrap_or_default())
    }

    /// Otherwise why not, when there's something to say.
    async fn start(&mut self, press: Press<Shown>, choice: Choice) -> Result<Live, Option<String>> {
        if !press.holds(&self.news.borrow().stay) {
            return Err(self.not_started(ELSEWHERE));
        }
        // This is the news too: there's nothing to send again.
        let joined = self.joined.borrow_and_update().clone();
        let Some(joined) = joined else {
            return Err(self.not_started("no connection to the video server"));
        };
        let offer = self.offer(&press, joined.code.as_ref()).await?;
        let Shown { source, sound } = *press.what();
        let (choice, limits) = (choice.within(offer), offer.limits);
        let share = match Share::start(&press, choice, limits).await {
            Ok(share) => share,
            Err(e) => return Err(self.not_started(&format!("{e:#}"))),
        };
        // The card took a while too. What's let go of here was seen by nobody.
        if !self.counts(&press, joined.code.as_ref()) {
            return Err(self.not_started(ELSEWHERE));
        }
        // This and `change` are the only two that record.
        share.hear(&press);
        let kind = match source {
            Source::Window(_) => "a window",
            Source::Screen(_) => "a screen",
        };
        self.log.line(&format!(
            "started: Xovê {}, {}, {kind}, {choice:?}, {sound:?}, {limits:?}",
            env!("CARGO_PKG_VERSION"),
            share.card()
        ));
        let mut live = Live {
            share,
            offer,
            choice,
            code: joined.code.clone(),
            tie: Tie::new(press),
            joined: Some(joined),
            sent: false,
            asked: false,
            told: None,
            noes: 0,
            again: None,
            seconds: 0,
            covered: None,
            cover: Arc::default(),
        };
        match self.send(&mut live).await {
            Ok(()) => {
                self.show_me(&live.share, source);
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
                    Not::Sent => Some(NOT_STARTED.into()),
                    Not::Let(why) => Some(words(why.into(), NOT_STARTED)),
                    Not::Wanted => None,
                })
            }
        }
    }

    /// My own picture, for my window. Without it everything else goes on.
    fn show_me(&mut self, share: &Share, source: Source) {
        let me = self
            .news
            .borrow()
            .me
            .as_ref()
            .map(|me| Which::new(&me.code, Kind::Screen));
        let Some(me) = me else { return };
        self.feeds.mine_is(Some(me));
        self.feeds.mine_shows(Some(source));
        let (wants, takes) = (self.feeds.clone(), self.feeds.clone());
        let mirrored = share.mirror(
            move || wants.mine_wanted(),
            move |picture| match picture {
                Ok(picture) => takes.mine_came(picture),
                Err(e) => eprintln!("My own screen can't be shown: {e:#}"),
            },
        );
        if let Err(e) = mirrored {
            self.log.line(&format!("not shown to me: {e:#}"));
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
                self.log.line(&format!("not sent: {e:#}"));
                return Err(Not::Sent);
            }
            live.sent = true;
        }
        let connection = live.share.connection(&joined.room).ok_or(Not::Sent)?;
        let choice = live.choice;
        if let Some(code) = live.code.clone() {
            live.asked = true;
            let (api, from) = (self.api.clone(), connection.clone());
            let answer = self.unless_stopped(async move { api.start_sharing(&code, &from, choice).await });
            answer.await.ok_or(Not::Wanted)?.map_err(|why| {
                self.log.line(&format!("the API said no: {why:?}"));
                Not::Let(why)
            })?;
        }
        live.told = Some(Told {
            connection,
            choice,
            at: Instant::now(),
        });
        (live.noes, live.again) = (0, None);
        // A stream it didn't know has no cover.
        live.covered = None;
        *live.cover.lock().unwrap() = None;
        Ok(())
    }

    /// While it's live: a try that fails is made again, and what's refused again and again is over.
    async fn send_again(&mut self, mut live: Live) -> Option<Live> {
        let why = match self.send(&mut live).await {
            Ok(()) | Err(Not::Wanted) => return Some(live),
            Err(Not::Sent) => Some(NO_LONGER.to_owned()),
            Err(Not::Let(NotShown::Full(why))) => {
                let _ = self.say.send(Say::Bad(why));
                return self.stop(Some(live), "every place was taken").await;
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
        self.stop(Some(live), "it couldn't be sent again").await
    }

    /// Whoever watches sees no gap: the tracks stay.
    async fn change(&mut self, mut live: Live, press: Press<Shown>, choice: Choice) -> Live {
        let Stand::Live(before, _, had) = *self.stand.borrow() else {
            return live;
        };
        if !press.holds(&self.news.borrow().stay) {
            self.log
                .line("not changed: it was pressed before I was in this room");
            return live;
        }
        let Shown { source, mut sound } = *press.what();
        let choice = choice.within(live.offer);
        let mut shown = before;
        if source != before {
            self.feeds.mine_shows(None);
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
                    self.log.line(&format!("not changed: {e:#}"));
                    let _ = self.say.send(Say::Bad(NOT_CHANGED.into()));
                }
            }
            self.feeds.mine_shows(Some(shown));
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
        if let (Some(joined), true) = (&live.joined, live.sent) {
            let sent = self.unless_stopped(live.share.publish_sound(&joined.room)).await;
            if let Some(Err(e)) = sent {
                self.log.line(&format!("the sound wasn't changed: {e:#}"));
                let _ = self.say.send(Say::Bad(NOT_CHANGED.into()));
            }
        }
        if choice != live.choice {
            live.choice = choice;
            self.log.line(&format!("changed: {choice:?}"));
            if let (Some(code), Some(_)) = (live.code.clone(), &live.told) {
                // It only says how it's sent. What's sent has changed already.
                let api = self.api.clone();
                let answer = self.unless_stopped(async move { api.change_sharing(&code, choice).await });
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
        self.log.line("sent again, after a cut");
        (live.sent, live.told, live.noes, live.again) = (false, None, 0, None);
        self.send_again(live).await
    }

    /// Once a second.
    async fn look(&mut self, live: Option<Live>) -> Option<Live> {
        let mut live = self.unless_over(live).await?;
        let report = live.share.report();
        live.seconds += 1;
        self.write(&report, live.seconds);
        for note in &report.notes {
            if let Some(say) = said(note) {
                let _ = self.say.send(Say::Note(say.into()));
            }
        }
        let silent = |note: &Note| matches!(note, Note::NoSound { .. });
        if let (true, Some(joined), true) = (report.notes.iter().any(silent), &live.joined, live.sent) {
            // Whoever watches has no sound to turn up any more. It isn't recorded again until the person shares again.
            let gone = self.unless_stopped(live.share.publish_sound(&joined.room)).await;
            if let Some(Err(e)) = gone {
                self.log.line(&format!("its sound wasn't taken away: {e:#}"));
            }
        }
        self.follow_the_screen(&live.share);
        if let Some(ended) = &report.ended {
            let _ = self.say.send(match ended {
                Ended::Gone => Say::Note(CLOSED.into()),
                Ended::Failed(_) => Say::Bad(NO_LONGER.into()),
            });
            return self.stop(Some(live), &format!("{ended:?}")).await;
        }
        let joined = live.joined.as_ref();
        let connected = joined.is_some_and(|it| it.room.connection_state() == ConnectionState::Connected);
        if let Some(over) = live.tie.received(connected && live.sent, Instant::now()) {
            return self.end(live, over).await;
        }
        if live.again.is_none_or(|at| at <= Instant::now()) && self.is_behind(&live) {
            return self.send_again(live).await;
        }
        self.cover(&mut live).await;
        Some(live)
    }

    /// The same screen, under another number.
    fn follow_the_screen(&self, share: &Share) {
        let now = share.source();
        let stand = *self.stand.borrow();
        if let Stand::Live(before, choice, sound) = stand
            && before != now
        {
            self.feeds.mine_shows(Some(now));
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
        let (api, has) = (self.api.clone(), live.cover.clone());
        // The rest doesn't wait for it. One that didn't get there goes again the next time.
        tokio::spawn(async move {
            if api.cover(&code, Kind::Screen, &cover).await.is_ok() {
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
            && !now.shares_screen()
            && told.at.elapsed() > FORGOTTEN;
        told.connection != connection || told.choice != live.choice || forgotten
    }

    /// The first seconds, what isn't well, and now and then what is.
    fn write(&mut self, report: &Report, seconds: u32) {
        for note in &report.notes {
            self.log.line(&match note {
                Note::Halved => "it couldn't keep up at 60: 30 pictures a second".to_owned(),
                Note::Moved { from, to, why } => format!("from {} to {}: {why}", from.name(), to.name()),
                Note::Reset { why } => format!("Windows reset the graphics card ({why}): sent from it again"),
                Note::NoSound { why } => format!("its sound can't be shared: {why}"),
            });
        }
        let behind = [report.main, report.low]
            .iter()
            .any(|one| one.due > 20 && one.sent * 10 < one.due * 9);
        if seconds <= 5 || behind || seconds.is_multiple_of(WELL) {
            self.log.line(&report.line());
        }
    }

    async fn stop(&mut self, live: Option<Live>, why: &str) -> Option<Live> {
        let live = live?;
        self.stand.send_replace(Stand::Not);
        self.feeds.mine_is(None);
        self.log.line(&format!("stopped after {} s: {why}", live.seconds));
        self.take_away(&live).await;
        None
    }

    /// Nothing more goes from now on. The API is told before the track goes, so the others see it end and not freeze.
    async fn take_away(&self, live: &Live) {
        live.share.hush();
        if let (Some(code), true) = (live.code.clone(), live.asked) {
            let api = self.api.clone();
            // Without an answer, the video server tells the API that the track is gone.
            let told = tokio::spawn(async move { api.stop_sharing(&code).await });
            let _ = tokio::time::timeout(GOODBYE, told).await;
        }
        if let Some(joined) = &live.joined {
            live.share.unpublish(&joined.room).await;
        }
    }
}

/// In one short line, and only what the person would notice.
fn said(note: &Note) -> Option<&'static str> {
    match note {
        Note::Halved => Some(HALVED),
        Note::Moved {
            to: Way::Processor, ..
        } => Some(ON_THE_PROCESSOR),
        Note::NoSound { .. } => Some(WITHOUT_SOUND),
        // Whoever watches saw it stand still for a moment, and that's over.
        Note::Moved { .. } | Note::Reset { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{self, Answer};
    use xove_core::{
        now::{Link, Seat},
        press::{Gate, Stay},
        sharing::{MAIN, Quality},
    };
    use xove_share::testing::{
        friend::{join, next},
        window::TestWindow,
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
        let sound = Sound { on: false };
        Ask::Share(Gate::of_a_test().press(Shown { source, sound }, stay), choice)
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
            api,
            news,
            joined,
            asks: asked,
            stand,
            say,
            log,
            feeds: Feeds::default(),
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
            now.send_modify(|now| *now = in_the_room());
            made.lend.send_replace(None);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(*made.stands.borrow(), Stand::Not);
        drop(made.asks);
        runs.await.unwrap();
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
        assert!(now.borrow().shares_screen());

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
            let sound = Sound { on: false };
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

    #[test]
    fn only_what_shows_is_said() {
        let moved = |to| Note::Moved {
            from: Way::Amd,
            to,
            why: "why".into(),
        };
        assert_eq!(said(&moved(Way::Windows)), None);
        assert_eq!(said(&moved(Way::Processor)), Some(ON_THE_PROCESSOR));
        assert_eq!(said(&Note::Halved), Some(HALVED));
        assert_eq!(said(&Note::NoSound { why: "why".into() }), Some(WITHOUT_SOUND));
        assert_eq!(said(&Note::Reset { why: "why".into() }), None);
    }
}
