//! My voice in the room: opens the microphone for a press, sends it, and closes it when the press counts no more. Whether
//! I may speak at all is in the core's `voice`.
use super::Joined;
use crate::log::Log;
use livekit::{
    ConnectionState, Room,
    track::{LocalAudioTrack, LocalTrack, TrackSource},
};
use std::{
    pin::pin,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    task::spawn_blocking,
    time::timeout,
};
use xove_core::{
    log::{Entry, Microphone as Did, Why},
    now::Now,
    press::Press,
    room::Code,
    sharing::{Over, Tie},
    voice::{Sending, Speaks, Voices},
};
use xove_share::{Microphone, NotOpen, voice_options};

const NOT_ON: &str = "Couldn't turn on the microphone.";
pub const NONE_THERE: &str = "No microphone was found.";
const BLOCKED: &str = "Windows is blocking the microphone. Allow it in Windows' privacy settings.";
const UNPLUGGED: &str = "The microphone was disconnected.";
const STOPPED: &str = "The microphone was turned off.";
const NOT_LET: &str = "You can't speak in this room now. Your microphone is off.";

/// The API tells the video server that I may speak, and a slow one hears it a moment later.
const LETS_WITHIN: Duration = Duration::from_secs(5);
/// A microphone, as the video server's messages have it.
const MICROPHONE: i32 = 2;

/// After a cut, until one that couldn't be sent is tried again.
const AGAIN: Duration = Duration::from_secs(3);
/// With no network the goodbye never arrives. The microphone is closed by then.
const GOODBYE: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum Ask {
    /// With this microphone from now on, whether it was on or not.
    On(Press<Speaks>),
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Off,
    Starting,
    On,
}

/// Said to the person, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Say {
    Note(&'static str),
    Bad(&'static str),
}

/// The microphone, and the way to who hears it. The tests have one of their own.
pub trait Way: Send + Sync + 'static {
    type Room: Send + Sync + 'static;
    /// Open. It's closed when it's let go of.
    type Mic: Send + 'static;
    type Track: Send + 'static;
    /// These two take as long as Windows takes.
    fn open(&self, press: &Press<Speaks>) -> Result<Self::Mic, NotOpen>;
    /// Whether it's another one now.
    fn follow(&self, mic: &mut Self::Mic, press: &Press<Speaks>) -> Result<bool, NotOpen>;
    fn track(&self, mic: &Self::Mic) -> Self::Track;
    fn send(&self, room: &Self::Room, track: Self::Track) -> impl Future<Output = Result<(), String>> + Send;
    /// All that was sent, if anything was.
    fn take_back(&self, room: &Self::Room) -> impl Future<Output = ()> + Send;
    /// Whether it lets me speak. It takes my voice away, too, when I no longer may.
    fn lets_me(&self, room: &Self::Room) -> bool;
    fn receives(&self, room: &Self::Room) -> bool;
    /// Someone who looks after the room turned it off at the video server.
    fn is_muted(&self, room: &Self::Room) -> bool;
}

pub struct ThisPc;

impl Way for ThisPc {
    type Room = Room;
    type Mic = Microphone;
    type Track = LocalAudioTrack;

    fn open(&self, press: &Press<Speaks>) -> Result<Microphone, NotOpen> {
        Microphone::open(press)
    }

    fn follow(&self, mic: &mut Microphone, press: &Press<Speaks>) -> Result<bool, NotOpen> {
        mic.follow(press)
    }

    fn track(&self, mic: &Microphone) -> LocalAudioTrack {
        mic.track()
    }

    async fn send(&self, room: &Room, track: LocalAudioTrack) -> Result<(), String> {
        let me = room.local_participant();
        let sent = me.publish_track(LocalTrack::Audio(track), voice_options()).await;
        sent.map(drop).map_err(|e| e.to_string())
    }

    async fn take_back(&self, room: &Room) {
        let me = room.local_participant();
        for (track, publication) in me.track_publications() {
            if publication.source() == TrackSource::Microphone {
                let _ = me.unpublish_track(&track).await;
            }
        }
    }

    fn lets_me(&self, room: &Room) -> bool {
        let said = room.local_participant().permission();
        said.is_none_or(|may| {
            let some = &may.can_publish_sources;
            may.can_publish && (some.is_empty() || some.contains(&MICROPHONE))
        })
    }

    fn receives(&self, room: &Room) -> bool {
        // After a cut, the library sends it again by itself, and can be refused.
        let sent = room.local_participant().track_publications();
        room.connection_state() == ConnectionState::Connected
            && sent.values().any(|one| one.source() == TrackSource::Microphone)
    }

    fn is_muted(&self, room: &Room) -> bool {
        // Xovê itself never mutes it: off is closed.
        let sent = room.local_participant().track_publications();
        let mut mine = sent
            .values()
            .filter(|one| one.source() == TrackSource::Microphone);
        mine.any(|one| one.is_muted())
    }
}

pub struct Speaker<W: Way> {
    pub way: Arc<W>,
    pub news: watch::Receiver<Now>,
    pub joined: watch::Receiver<Option<Joined<W::Room>>>,
    pub sending: watch::Receiver<Sending>,
    pub asks: mpsc::UnboundedReceiver<Ask>,
    pub stand: watch::Sender<Stand>,
    /// The room that gets my voice now. None while it's off, or in a cut.
    pub heard_in: watch::Sender<Option<Code>>,
    pub say: mpsc::UnboundedSender<Say>,
    pub log: Log,
    /// What was asked while the last one was on its way. Only the newest counts.
    pub later: Option<Ask>,
}

/// My microphone is on, as I see it. During a cut nothing is open.
struct Live<W: Way> {
    /// What it was turned on with, and when that's over with nobody turning it off.
    tie: Tie<Speaks>,
    /// Who could speak when it was last looked at.
    voices: Voices,
    /// How often mine had been turned off by someone else when it was last turned on.
    offs: u32,
    open: Option<Open<W>>,
    again: Option<Instant>,
}

struct Open<W: Way> {
    mic: W::Mic,
    room: Arc<W::Room>,
}

/// Why it isn't on.
enum Not {
    Open(NotOpen),
    Sent(String),
    /// It was turned off meanwhile, or it's over. What says so is looked at next.
    Wanted,
}

impl<W: Way> Speaker<W> {
    pub async fn run(mut self) {
        let mut live: Option<Live<W>> = None;
        let mut second = tokio::time::interval(Duration::from_secs(1));
        second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let mut looks = false;
            let ask = match self.later.take() {
                Some(ask) => Some(ask),
                None => tokio::select! {
                    ask = self.asks.recv() => match ask {
                        Some(ask) => Some(ask),
                        None => {
                            self.stop(live, "Xovê closes").await;
                            return;
                        }
                    },
                    Ok(()) = self.news.changed() => None,
                    Ok(()) = self.sending.changed() => None,
                    Ok(()) = self.joined.changed() => None,
                    _ = second.tick(), if live.is_some() => {
                        looks = true;
                        None
                    }
                },
            };
            live = match ask {
                Some(Ask::On(press)) => self.speak(live, press).await,
                Some(Ask::Off) => self.stop(live, "asked").await,
                None => self.follow(live, looks).await,
            };
            self.says_where(live.as_ref());
        }
    }

    fn says_where(&self, live: Option<&Live<W>>) {
        let open = live.and_then(|live| live.open.as_ref());
        let joined = self.joined.borrow();
        let room = open
            .zip(joined.as_ref())
            .filter(|(open, joined)| Arc::ptr_eq(&open.room, &joined.room) && self.way.receives(&open.room))
            .and_then(|(_, joined)| joined.code.clone());
        self.is_heard_in(room);
    }

    fn is_heard_in(&self, room: Option<Code>) {
        self.heard_in.send_if_modified(|last| {
            let changed = *last != room;
            *last = room;
            changed
        });
    }

    fn may_speak(&self) -> bool {
        let voices = Voices::of(&self.news.borrow());
        voices.why_not(*self.sending.borrow()).is_none()
    }

    /// Whether what this was pressed for can still go on in this room's video.
    fn counts(&self, tie: &Tie<Speaks>, joined: &Joined<W::Room>) -> bool {
        let still = self.joined.borrow();
        let same = still
            .as_ref()
            .is_some_and(|now| Arc::ptr_eq(&now.room, &joined.room));
        let press = tie.press();
        same && press.holds_for_a_voice(&self.news.borrow().stay)
            && press.is_for(joined.code.as_ref())
            && self.may_speak()
    }

    async fn speak(&mut self, live: Option<Live<W>>, press: Press<Speaks>) -> Option<Live<W>> {
        if let Some(mut live) = self.follow(live, false).await {
            // It's on already: with another microphone, perhaps.
            if press.holds_for_a_voice(&self.news.borrow().stay) {
                live.tie.is_now(press);
                live.offs = self.news.borrow().silenced.microphone;
            }
            return self.follow_the_microphone(live).await;
        }
        self.stand.send_replace(Stand::Starting);
        let live = Live {
            tie: Tie::new(press),
            voices: Voices::of(&self.news.borrow()),
            offs: self.news.borrow().silenced.microphone,
            open: None,
            again: None,
        };
        let (live, opened) = self.open(live).await;
        let why = match opened {
            Ok(()) => {
                self.writes(Did::On);
                self.stand.send_replace(Stand::On);
                return live;
            }
            Err(Not::Wanted) => {
                self.writes(Did::NotTurnedOn(Why::ours("it doesn't count here any more")));
                // Whoever turned it off knows. Anything else shows in the button.
                self.stand.send_replace(Stand::Off);
                return None;
            }
            Err(Not::Open(why)) => self.not_open(why),
            Err(Not::Sent(why)) => {
                self.writes(Did::NotSent(Why::of(&why)));
                NOT_ON
            }
        };
        self.stand.send_replace(Stand::Off);
        let _ = self.say.send(Say::Bad(why));
        None
    }

    fn not_open(&mut self, why: NotOpen) -> &'static str {
        self.writes(Did::NotOpen(words(&why)));
        match why {
            NotOpen::NoneThere => NONE_THERE,
            NotOpen::Blocked => BLOCKED,
            NotOpen::Failed(_) => NOT_ON,
        }
    }

    /// Opens the microphone, for this press, and sends it to the room I'm in. When it doesn't get there it's closed again.
    /// No live comes back when Windows' part broke.
    async fn open(&mut self, live: Live<W>) -> (Option<Live<W>>, Result<(), Not>) {
        let joined = self.joined.borrow().clone();
        let Some(joined) = joined.filter(|joined| self.counts(&live.tie, joined)) else {
            return (Some(live), Err(Not::Wanted));
        };
        if let Err(why) = self.until_im_let(&live.tie, &joined).await {
            return (Some(live), Err(why));
        }
        let way = self.way.clone();
        let opening = spawn_blocking(move || {
            let opened = way.open(live.tie.press());
            (live, opened)
        });
        let Ok((mut live, opened)) = opening.await else {
            return (None, Err(Not::Open(NotOpen::Failed("it broke".into()))));
        };
        let mic = match opened {
            Ok(mic) => mic,
            Err(why) => return (Some(live), Err(Not::Open(why))),
        };
        // Windows took a while.
        if !self.counts(&live.tie, &joined) {
            close(mic).await;
            return (Some(live), Err(Not::Wanted));
        }
        let (way, room) = (self.way.clone(), joined.room.clone());
        let mut sending = pin!(way.send(&room, way.track(&mic)));
        let sent = tokio::select! {
            biased;
            sent = &mut sending => Some(sent),
            () = self.until_it_counts_no_more(&live.tie, &joined) => None,
        };
        let why = match &sent {
            Some(Ok(())) if self.counts(&live.tie, &joined) => {
                live.open = Some(Open {
                    mic,
                    room: room.clone(),
                });
                return (Some(live), Ok(()));
            }
            Some(Err(why)) => Not::Sent(why.clone()),
            _ => Not::Wanted,
        };
        // Closed first: what's still on its way there is silent.
        close(mic).await;
        let _ = timeout(GOODBYE, async {
            if sent.is_none() {
                let _ = sending.await;
            }
            way.take_back(&room).await;
        })
        .await;
        (Some(live), Err(why))
    }

    /// Before the microphone is opened, so it's never open for nothing.
    async fn until_im_let(&mut self, tie: &Tie<Speaks>, joined: &Joined<W::Room>) -> Result<(), Not> {
        let way = self.way.clone();
        let lets = timeout(LETS_WITHIN, async {
            while !way.lets_me(&joined.room) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        tokio::select! {
            biased;
            lets = lets => lets.map_err(|_| Not::Sent("the video server doesn't let me".into())),
            () = self.until_it_counts_no_more(tie, joined) => Err(Not::Wanted),
        }
    }

    /// It's turned off, or something ends it.
    async fn until_it_counts_no_more(&mut self, tie: &Tie<Speaks>, joined: &Joined<W::Room>) {
        while self.counts(tie, joined) {
            tokio::select! {
                Some(ask) = self.asks.recv() => {
                    let off = matches!(ask, Ask::Off);
                    self.later = Some(ask);
                    if off {
                        return;
                    }
                }
                Ok(()) = self.news.changed() => {}
                Ok(()) = self.sending.changed() => {}
                Ok(()) = self.joined.changed() => {}
                else => return,
            }
        }
    }

    /// The news, what I stream or the connection changed, or a second went by.
    async fn follow(&mut self, live: Option<Live<W>>, looks: bool) -> Option<Live<W>> {
        let mut live = live?;
        let over = live.tie.ends(&self.news.borrow());
        if let Some(over) = over {
            return self.end(live, over).await;
        }
        // It's closed here too: only its person opens it again.
        let muted = live
            .open
            .as_ref()
            .is_some_and(|open| self.way.is_muted(&open.room));
        if muted || self.news.borrow().silenced.microphone != live.offs {
            return self.stop(Some(live), "someone who looks after the room").await;
        }
        let voices = Voices::of(&self.news.borrow());
        if !self.may_speak() {
            if voices != live.voices {
                let _ = self.say.send(Say::Note(voices.closed()));
            }
            return self.stop(Some(live), "I may not speak here now").await;
        }
        live.voices = voices;
        let joined = self.joined.borrow().clone();
        let elsewhere = |joined: &Joined<W::Room>| !live.tie.press().is_for(joined.code.as_ref());
        if joined.as_ref().is_some_and(elsewhere) {
            return self.end(live, Over::Left).await;
        }
        let same = |open: &Open<W>| {
            let now = joined.as_ref();
            now.is_some_and(|joined| Arc::ptr_eq(&joined.room, &open.room))
        };
        if live.open.as_ref().is_some_and(|open| !same(open)) {
            self.writes(Did::ClosedInACut);
            self.close(live.open.take()).await;
        }
        let refused = |open: &Open<W>| !self.way.lets_me(&open.room);
        if live.open.as_ref().is_some_and(refused) {
            let _ = self.say.send(Say::Note(NOT_LET));
            return self.stop(Some(live), "the video server doesn't let me").await;
        }
        if joined.is_some() && live.open.is_none() && live.again.is_none_or(|at| at <= now()) {
            // Before it's opened again: the look of each second may have waited for something else.
            if let Some(over) = live.tie.received(false, now()) {
                return self.end(live, over).await;
            }
            live = self.open_again(live).await?;
        }
        if !looks {
            return Some(live);
        }
        let open = live.open.as_ref();
        let received = open.is_some_and(|open| self.way.receives(&open.room));
        if let Some(over) = live.tie.received(received, now()) {
            return self.end(live, over).await;
        }
        self.follow_the_microphone(live).await
    }

    async fn open_again(&mut self, live: Live<W>) -> Option<Live<W>> {
        let (live, opened) = self.open(live).await;
        match opened {
            Ok(()) => {
                self.writes(Did::OnAgain);
                live
            }
            Err(Not::Wanted) => live,
            Err(Not::Sent(why)) => {
                self.writes(Did::NotSent(Why::of(&why)));
                live.map(|live| Live {
                    again: Some(now() + AGAIN),
                    ..live
                })
            }
            Err(Not::Open(why)) => {
                let why = self.not_open(why);
                let _ = self.say.send(Say::Bad(why));
                self.stand.send_replace(Stand::Off);
                None
            }
        }
    }

    /// The one I chose, or the one Windows has now.
    async fn follow_the_microphone(&mut self, mut live: Live<W>) -> Option<Live<W>> {
        let Some(mut open) = live.open.take() else {
            return Some(live);
        };
        let way = self.way.clone();
        let following = spawn_blocking(move || {
            let followed = way.follow(&mut open.mic, live.tie.press());
            live.open = Some(open);
            (live, followed)
        });
        let Ok((live, followed)) = following.await else {
            self.stand.send_replace(Stand::Off);
            let _ = self.say.send(Say::Bad(STOPPED));
            return None;
        };
        match followed {
            Ok(false) => Some(live),
            Ok(true) => {
                self.writes(Did::Another);
                Some(live)
            }
            Err(why) => {
                self.writes(Did::Lost(words(&why)));
                let gone = why == NotOpen::NoneThere;
                let _ = self.say.send(Say::Bad(if gone { UNPLUGGED } else { STOPPED }));
                self.stop(Some(live), "it's gone").await
            }
        }
    }

    /// Nobody turned it off.
    async fn end(&mut self, live: Live<W>, over: Over) -> Option<Live<W>> {
        if over.is_said() {
            let _ = self.say.send(Say::Note(STOPPED));
        }
        self.stop(Some(live), over.why()).await
    }

    async fn stop(&mut self, live: Option<Live<W>>, why: &'static str) -> Option<Live<W>> {
        let live = live?;
        self.stand.send_replace(Stand::Off);
        self.writes(Did::Off(Why::ours(why)));
        self.close(live.open).await;
        None
    }

    fn writes(&self, did: Did) {
        self.log.add(Entry::Microphone(did));
    }

    async fn close(&self, open: Option<Open<W>>) {
        // At once: closing it takes a moment.
        self.is_heard_in(None);
        let Some(Open { mic, room }) = open else { return };
        close(mic).await;
        let _ = timeout(GOODBYE, self.way.take_back(&room)).await;
    }
}

/// For the log.
fn words(why: &NotOpen) -> Why {
    match why {
        NotOpen::NoneThere => Why::ours("there's none"),
        NotOpen::Blocked => Why::ours("Windows' privacy settings block it"),
        NotOpen::Failed(why) => Why::of(why),
    }
}

/// By the clock a test can hold.
fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

/// Windows can take a moment.
async fn close<M: Send + 'static>(mic: M) {
    let _ = spawn_blocking(move || drop(mic)).await;
}

#[cfg(test)]
mod tests;
