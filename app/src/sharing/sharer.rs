//! Keeps my screen in the room: starts it, says it to the API, sends it again after a cut, and notices when it ends.
use super::log::Log;
use crate::{join::words, streams::Feeds};
use livekit::Room;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};
use xove_core::{
    api::{Api, Problem},
    look::Cover,
    now::{Link, Now},
    room::{Code, Kind},
    sharing::{Choice, Connection, Ended, Note, Report, Way},
    view::Which,
};
use xove_share::{Share, Source};

pub const NOT_STARTED: &str = "Couldn't start sharing your screen.";
const NOT_CHANGED: &str = "Couldn't change what you share.";
const NO_LONGER: &str = "Your screen could not be sent any more.";
const CLOSED: &str = "What you shared was closed.";
const HALVED: &str = "The graphics card could not keep up. Now sending at 30 fps.";
const ON_THE_PROCESSOR: &str =
    "The graphics card could not send your screen. Now sending at 720p and 30 fps.";

/// The API may have forgotten a share that still goes, as after it starts again. Its news get this long to come.
const FORGOTTEN: Duration = Duration::from_secs(8);
/// How often a share that goes well is written in the log.
const WELL: u32 = 30;

/// Whoever looks into the room from outside sees this much of it, so often.
const COVERS: Duration = Duration::from_secs(15);
/// Its cover is made of a picture this big.
const COVERED: (u32, u32) = (320, 180);

/// A room whose video I'm in. The code is the API's, and a test's token has none.
#[derive(Clone)]
pub struct Joined {
    pub room: Arc<Room>,
    pub code: Option<Code>,
}

#[derive(Clone, Copy, Debug)]
pub enum Ask {
    /// This, from now on: it starts, or it takes the place of what's shared.
    Share(Source, Choice),
    Stop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Not,
    Starting,
    Live(Source, Choice),
}

/// Said to the person, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    Note(String),
    Bad(String),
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
}

/// What's being shared, and with whom.
struct Live {
    share: Share,
    choice: Choice,
    code: Option<Code>,
    /// None during a cut.
    joined: Option<Joined>,
    /// What the API was told, and when.
    told: Option<(Connection, Instant)>,
    seconds: u32,
    /// When its cover was last made, and the one the API has.
    covered: Option<Instant>,
    cover: Arc<Mutex<Option<Cover>>>,
}

impl Sharer {
    pub async fn run(mut self) {
        let mut live: Option<Live> = None;
        let mut second = tokio::time::interval(Duration::from_secs(1));
        second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                ask = self.asks.recv() => match ask {
                    Some(Ask::Share(source, choice)) => live = self.share(live, source, choice).await,
                    Some(Ask::Stop) => live = self.stop(live, "asked").await,
                    None => return,
                },
                there = self.joined.changed() => match there {
                    Ok(()) => live = self.follow_the_room(live).await,
                    Err(_) => return,
                },
                Ok(()) = self.news.changed() => {
                    let left = live.as_ref().is_some_and(|live| self.left(live));
                    if left {
                        live = self.stop(live, "the room was left").await;
                    }
                }
                _ = second.tick(), if live.is_some() => live = self.look(live).await,
            }
        }
    }

    fn left(&self, live: &Live) -> bool {
        live.code.is_some() && self.news.borrow().seated_in() != live.code.as_ref()
    }

    async fn share(&mut self, live: Option<Live>, source: Source, choice: Choice) -> Option<Live> {
        if let Some(live) = live {
            return Some(self.change(live, source, choice).await);
        }
        self.stand.send_replace(Stand::Starting);
        let started = self.start(source, choice).await;
        match started {
            Ok(live) => {
                self.stand.send_replace(Stand::Live(source, choice));
                Some(live)
            }
            Err(why) => {
                self.stand.send_replace(Stand::Not);
                let _ = self.say.send(Say::Bad(why));
                None
            }
        }
    }

    async fn start(&mut self, source: Source, choice: Choice) -> Result<Live, String> {
        let not = |log: &mut Log, why: String| {
            log.line(&format!("not started: {why}"));
            NOT_STARTED.to_owned()
        };
        // This is the news too: there's nothing to send again.
        let joined = self.joined.borrow_and_update().clone();
        let Some(joined) = joined else {
            return Err(not(&mut self.log, "no connection to the video server".into()));
        };
        let limits = self.api.share_limits().await;
        let share = match Share::start(source, choice, limits).await {
            Ok(share) => share,
            Err(e) => return Err(not(&mut self.log, format!("{e:#}"))),
        };
        let kind = match source {
            Source::Window(_) => "a window",
            Source::Screen(_) => "a screen",
        };
        self.log.line(&format!(
            "started: Xovê {}, {}, {kind}, {choice:?}, {limits:?}",
            env!("CARGO_PKG_VERSION"),
            share.card()
        ));
        let mut live = Live {
            share,
            choice,
            code: joined.code.clone(),
            joined: Some(joined),
            told: None,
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
                Err(why)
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

    /// Puts it in the room it's in now, and tells the API.
    async fn send(&mut self, live: &mut Live) -> Result<(), String> {
        let Some(joined) = live.joined.clone() else {
            return Err(NOT_STARTED.into());
        };
        let connection = live.share.publish(&joined.room).await.map_err(|e| {
            self.log.line(&format!("not sent: {e:#}"));
            NOT_STARTED.to_owned()
        })?;
        self.tell(live, connection).await.map_err(|problem| {
            self.log.line(&format!("the API said no: {problem:?}"));
            words(problem, NOT_STARTED)
        })
    }

    async fn tell(&self, live: &mut Live, connection: Connection) -> Result<(), Problem> {
        if let Some(code) = &live.code {
            self.api.start_sharing(code, &connection, live.choice).await?;
        }
        live.told = Some((connection, Instant::now()));
        // A stream it didn't know has no cover.
        live.covered = None;
        *live.cover.lock().unwrap() = None;
        Ok(())
    }

    /// Whoever watches sees no gap: the tracks stay.
    async fn change(&mut self, mut live: Live, source: Source, choice: Choice) -> Live {
        let Stand::Live(before, _) = *self.stand.borrow() else {
            return live;
        };
        let mut shown = before;
        if source != before {
            self.feeds.mine_shows(None);
            match live.share.show(source).await {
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
        }
        if choice != live.choice {
            live.share.change(choice);
            live.choice = choice;
            self.log.line(&format!("changed: {choice:?}"));
            if let Some(code) = &live.code {
                // It only says how it's sent. What's sent has changed already.
                let _ = self.api.change_sharing(code, choice).await;
            }
        }
        self.stand.send_replace(Stand::Live(shown, choice));
        live
    }

    /// The connection ended, or there's a new one.
    async fn follow_the_room(&mut self, live: Option<Live>) -> Option<Live> {
        let mut live = live?;
        let joined = self.joined.borrow_and_update().clone();
        if joined.as_ref().is_some_and(|joined| joined.code != live.code) || self.left(&live) {
            return self.stop(Some(live), "the room was left").await;
        }
        live.joined = joined;
        if live.joined.is_some() {
            self.log.line("sent again, after a cut");
            if let Err(why) = self.send(&mut live).await {
                let _ = self.say.send(Say::Bad(why));
                return self.stop(Some(live), "it couldn't be sent again").await;
            }
        }
        Some(live)
    }

    /// Once a second.
    async fn look(&mut self, live: Option<Live>) -> Option<Live> {
        let mut live = live?;
        let report = live.share.report();
        live.seconds += 1;
        self.write(&report, live.seconds);
        for note in &report.notes {
            if let Some(say) = said(note) {
                let _ = self.say.send(Say::Note(say.into()));
            }
        }
        if let Some(ended) = &report.ended {
            let _ = self.say.send(match ended {
                Ended::Gone => Say::Note(CLOSED.into()),
                Ended::Failed(_) => Say::Bad(NO_LONGER.into()),
            });
            return self.stop(Some(live), &format!("{ended:?}")).await;
        }
        if let Some(connection) = self.to_tell(&live) {
            // A no here is heard again in a while, or the person has left.
            let _ = self.tell(&mut live, connection).await;
        }
        self.cover(&mut live).await;
        Some(live)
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
        // Without one, it's covered in dark squares.
        let Ok(small) = live.share.small(COVERED).await else {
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

    /// What the API doesn't know: another track, or a share it forgot.
    fn to_tell(&self, live: &Live) -> Option<Connection> {
        let connection = live.share.connection(&live.joined.as_ref()?.room)?;
        let (told, at) = live.told.as_ref()?;
        let now = self.news.borrow();
        let forgotten = live.code.is_some()
            && now.link == Link::Live
            && now.room.is_some()
            && !now.shares_screen()
            && at.elapsed() > FORGOTTEN;
        (*told != connection || forgotten).then_some(connection)
    }

    /// The first seconds, what isn't well, and now and then what is.
    fn write(&mut self, report: &Report, seconds: u32) {
        for note in &report.notes {
            self.log.line(&match note {
                Note::Halved => "it couldn't keep up at 60: 30 pictures a second".to_owned(),
                Note::Moved { from, to, why } => format!("from {} to {}: {why}", from.name(), to.name()),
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

    /// The API first, so the others see it end and not freeze.
    async fn take_away(&self, live: &Live) {
        if let (Some(code), Some(_)) = (&live.code, &live.told) {
            // Without an answer, the video server tells the API that the track is gone.
            let _ = self.api.stop_sharing(code).await;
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
        Note::Moved { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{self, Answer};
    use xove_core::{
        now::Seat,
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
        Now {
            link: Link::Live,
            me: Some(serde_json::from_value(me).unwrap()),
            wants: Some(ROOM.into()),
            at: Some(ROOM.into()),
            seat: Seat::In,
            room: Some(serde_json::from_value(room).unwrap()),
            ..Now::default()
        }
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
        let (lend, joined) = watch::channel(None);
        let (asks, asked) = mpsc::unbounded_channel();
        let (stand, stands) = watch::channel(Stand::Not);
        let (say, mut said) = mpsc::unbounded_channel();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sharing.txt");
        let log = Log::new(Some(file.clone()));
        let feeds = Feeds::default();
        tokio::spawn(
            Sharer {
                api,
                news,
                joined,
                asks: asked,
                stand,
                say,
                log,
                feeds: feeds.clone(),
            }
            .run(),
        );
        let is_live = || matches!(*stands.borrow(), Stand::Live(..));

        // With no video there's nowhere to send it.
        asks.send(Ask::Share(window.source(), Choice::default())).unwrap();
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
        asks.send(Ask::Share(window.source(), Choice::default())).unwrap();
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
        asks.send(Ask::Share(window.source(), less)).unwrap();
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
        asks.send(Ask::Share(window.source(), less)).unwrap();
        soon("it's live", is_live).await;
        now.send_modify(|now| (now.wants, now.at, now.seat) = (None, None, Seat::Out));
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
    }
}
