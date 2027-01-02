//! The connection to the video server.
use crate::{
    log,
    sharing::Joined,
    streams::{Ears, Feeds, Tracks, Wanted},
};
use livekit::{ConnectionState, DisconnectReason, Room, RoomEvent, RoomOptions, webrtc::stats::RtcStats};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc::UnboundedReceiver, watch},
    time::{Instant, sleep, timeout},
};
use xove_core::{
    again::{Chance, Waits, chance},
    api::{Api, BANNED, Problem, VideoPass},
    live::Core,
    log::{Call as Logged, Entry},
    now::{Link, Now},
    room::Code,
    status::{Route, Video, without_token},
};

const BETWEEN_LOOKS: Duration = Duration::from_secs(1);

/// Where the address and the token come from.
pub enum Pass {
    /// A test token, which only joins.
    Test { address: String, token: String },
    /// The API, for someone with a seat in this room: a new one each try, because they last two minutes.
    Seat(Api, Core, Code),
}

impl Pass {
    async fn get(&self) -> Result<VideoPass, Problem> {
        match self {
            Self::Test { address, token } => Ok(VideoPass {
                url: address.clone(),
                token: token.clone(),
            }),
            Self::Seat(api, _, room) => api.video_pass(room).await,
        }
    }
}

/// Says whose room it is while it's joined, to whoever sends something there. When this goes, so does the room.
struct Lent<'a>(&'a watch::Sender<Option<Joined>>);

impl<'a> Lent<'a> {
    fn new(to: &'a watch::Sender<Option<Joined>>, room: Arc<Room>, pass: &Pass) -> Self {
        let code = match pass {
            Pass::Test { .. } => None,
            Pass::Seat(_, _, code) => Some(code.clone()),
        };
        to.send_replace(Some(Joined { room, code }));
        Self(to)
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        self.0.send_replace(None);
    }
}

/// What the window wants to see and hear, and where it goes.
#[derive(Clone)]
pub struct Watching {
    pub wanted: watch::Receiver<Wanted>,
    pub feeds: Feeds,
}

/// Joins and stays joined, trying again until `closing`; then leaves, so the video server knows at once.
/// `tell` hears every change, with this connection's id while there is one.
pub async fn stay_connected(
    pass: Pass,
    watching: Watching,
    lend: &watch::Sender<Option<Joined>>,
    closing: impl Future<Output = ()>,
    tell: impl FnMut(Video, Option<String>),
) {
    let news = match &pass {
        Pass::Test { .. } => None,
        Pass::Seat(_, core, room) => Some((core.now(), room.clone())),
    };
    let way = LiveKit {
        pass: &pass,
        watching,
        lend,
    };
    let over = stay(&way, news, closing, tell, chance).await;
    if let Pass::Seat(_, core, room) = &pass {
        match over {
            Ends::Closed => {}
            Ends::TakenOver => core.taken_over(room.clone()),
            Ends::Elsewhere => core.go_out(room.clone()),
            Ends::SignedOut => core.session_ended(),
        }
    }
}

/// Why it isn't tried any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ends {
    Closed,
    TakenOver,
    Elsewhere,
    SignedOut,
}

/// Why a connection is no longer followed.
#[derive(Debug)]
enum Gone {
    Ended(DisconnectReason),
    /// The video server has me in another room, or as somebody else. What I share was for this one.
    Elsewhere,
}

/// A way into the video. The tests have one of their own.
trait Way {
    type Call: Call;
    async fn pass(&self) -> Result<VideoPass, Problem>;
    /// Otherwise why not, with no token in it.
    async fn join(&self, pass: VideoPass) -> Result<Self::Call, String>;
}

/// Being in the video.
trait Call {
    /// Until it ends for good, and why it did.
    async fn follow(&mut self, tell: &mut impl FnMut(Video, Option<String>)) -> Gone;
    async fn close(self);
}

/// Being connected for this long says that the server is well: a new cut is tried again soon.
const WELL: Duration = Duration::from_secs(30);
/// How long a goodbye may take, which with no network never arrives.
const GOODBYE: Duration = Duration::from_secs(2);

/// Only one connection of mine at a time: the last one is closed before the next is made.
async fn stay<W: Way>(
    way: &W,
    mut news: Option<(watch::Receiver<Now>, Code)>,
    closing: impl Future<Output = ()>,
    mut tell: impl FnMut(Video, Option<String>),
    chance: Chance,
) -> Ends {
    tokio::pin!(closing);
    let mut waits = Waits::new(chance);
    tell(Video::Connecting, None);
    loop {
        // What happens from here on is about this try.
        let mut sleeps = news.as_ref().map(|(news, _)| (news.clone(), news.borrow().slept));
        let slept = async {
            if let Some((news, before)) = &mut sleeps
                && news.wait_for(|now| now.slept != *before).await.is_ok()
            {
                return;
            }
            std::future::pending().await
        };
        tokio::pin!(slept);
        let join = async {
            if let Some((news, room)) = &mut news {
                // My seat first: without it the API gives no pass.
                let _ = news.wait_for(|now| has_seat(now, room)).await;
            }
            let pass = way.pass().await.map_err(|problem| match problem {
                Problem::SignedOut => None,
                Problem::Refused(why) => Some(why),
                Problem::Banned(_) => Some(BANNED.into()),
                Problem::TooMany(_) | Problem::NotReached => Some(String::new()),
            })?;
            way.join(pass).await.map_err(Some)
        };
        let joined = tokio::select! {
            joined = join => joined,
            () = &mut slept => {
                waits.start_over();
                tell(Video::NotReached(String::new()), None);
                continue;
            }
            () = &mut closing => return Ends::Closed,
        };
        let why = match joined {
            Ok(mut call) => {
                let since = Instant::now();
                tokio::select! {
                    ended = call.follow(&mut tell) => match ended {
                        Gone::Elsewhere => {
                            // Nothing more goes there, and it takes a press to be in this room again.
                            let _ = timeout(GOODBYE, call.close()).await;
                            tell(Video::NotInRoom, None);
                            return Ends::Elsewhere;
                        }
                        Gone::Ended(DisconnectReason::DuplicateIdentity) => {
                            // Joining again would push the other one out, and it would do the same.
                            tell(Video::TakenOver, None);
                            return Ends::TakenOver;
                        }
                        Gone::Ended(reason) => log::note(Entry::Video(Logged::Ended(reason.as_str_name()))),
                    },
                    () = &mut slept => {
                        // It can look alive for a while yet, and nobody hears it.
                        let _ = timeout(GOODBYE, call.close()).await;
                        waits.start_over();
                        tell(Video::NotReached(String::new()), None);
                        continue;
                    }
                    () = &mut closing => {
                        let _ = timeout(GOODBYE, call.close()).await;
                        return Ends::Closed;
                    }
                }
                if since.elapsed() >= WELL {
                    waits.start_over();
                }
                String::new()
            }
            Err(Some(why)) => why,
            Err(None) => {
                tell(Video::NotInRoom, None);
                return Ends::SignedOut;
            }
        };
        tell(Video::NotReached(why), None);
        tokio::select! {
            () = sleep(waits.after_a_failure()) => {}
            () = &mut slept => waits.start_over(),
            () = &mut closing => return Ends::Closed,
        }
    }
}

/// The API has me there now, as far as is known.
fn has_seat(now: &Now, room: &Code) -> bool {
    now.link == Link::Live && !now.unconfirmed && now.seated_in() == Some(room)
}

struct LiveKit<'a> {
    pass: &'a Pass,
    watching: Watching,
    lend: &'a watch::Sender<Option<Joined>>,
}

struct InRoom<'a> {
    room: Arc<Room>,
    events: UnboundedReceiver<RoomEvent>,
    ears: Ears,
    watching: Watching,
    _lent: Lent<'a>,
}

impl<'a> Way for LiveKit<'a> {
    type Call = InRoom<'a>;

    async fn pass(&self) -> Result<VideoPass, Problem> {
        self.pass.get().await
    }

    async fn join(&self, VideoPass { url, token }: VideoPass) -> Result<InRoom<'a>, String> {
        let mut options = RoomOptions::default();
        options.auto_subscribe = false;
        // What nobody watches isn't sent.
        options.dynacast = true;
        // Before the room: what plays on this PC's speakers is chosen when the first connection is made.
        let ears = Ears::open().await;
        let (room, events) = Room::connect(&url, &token, options)
            .await
            .map_err(|e| without_token(&e.to_string(), &token))?;
        let room = Arc::new(room);
        Ok(InRoom {
            _lent: Lent::new(self.lend, room.clone(), self.pass),
            room,
            events,
            ears,
            watching: self.watching.clone(),
        })
    }
}

impl Call for InRoom<'_> {
    async fn follow(&mut self, tell: &mut impl FnMut(Video, Option<String>)) -> Gone {
        tokio::select! {
            ended = follow(&self.room, &mut self.events, self.watching.clone(), tell) => ended,
            never = self.ears.stay_where_windows_plays() => match never {},
        }
    }

    async fn close(self) {
        let _ = self.room.close().await;
    }
}

/// Which room this is and who I am in it, as the video server says now.
#[derive(PartialEq)]
struct Whose(String, String);

impl Whose {
    fn of(room: &Room) -> Self {
        Self(room.name(), room.local_participant().identity().0)
    }
}

/// Until the connection ends for good, or is no longer what it was.
async fn follow(
    room: &Room,
    events: &mut UnboundedReceiver<RoomEvent>,
    mut watching: Watching,
    tell: &mut impl FnMut(Video, Option<String>),
) -> Gone {
    let whose = Whose::of(room);
    let mut last = None;
    // Kept while it reconnects: it often comes back as the same connection, with no news of a join.
    let id = || Some(room.local_participant().sid().to_string());
    let mut tracks = Tracks::new(watching.feeds.clone());
    let mut looks = tokio::time::interval(BETWEEN_LOOKS);
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(RoomEvent::Disconnected { reason }) => return Gone::Ended(reason),
                // It can be said by more than one message, and by a new token after a cut.
                Some(_) if Whose::of(room) != whose => return Gone::Elsewhere,
                Some(event) => if tracks.hear(&event) {
                    tracks.follow(room, &watching.wanted.borrow_and_update());
                },
                None => return Gone::Ended(DisconnectReason::UnknownReason),
            },
            Ok(()) = watching.wanted.changed() => {
                tracks.follow(room, &watching.wanted.borrow_and_update());
            }
            // One of two tracks has its first picture: the other one can go.
            () = watching.feeds.someone_plays() => {
                tracks.follow(room, &watching.wanted.borrow_and_update());
            }
            _ = looks.tick() => {
                // Someone's connection gets better or worse with no news of it.
                tracks.follow(room, &watching.wanted.borrow_and_update());
                let now = match room.connection_state() {
                    ConnectionState::Connected => (Video::Connected(route(room).await), id()),
                    ConnectionState::Reconnecting => (Video::NotReached(String::new()), id()),
                    // Its event, with the reason, is on its way.
                    ConnectionState::Disconnected => continue,
                };
                if last.as_ref() != Some(&now) {
                    tell(now.0.clone(), now.1.clone());
                    last = Some(now);
                }
            }
        }
    }
}

/// The route in use: the chosen pair of addresses, and the protocol of our side of it.
async fn route(room: &Room) -> Option<Route> {
    let stats = room.get_stats().await.ok()?;
    [stats.publisher_stats, stats.subscriber_stats]
        .iter()
        .find_map(|stats| {
            let chosen = stats.iter().find_map(|s| match s {
                RtcStats::Transport(t) if !t.transport.selected_candidate_pair_id.is_empty() => {
                    Some(&t.transport.selected_candidate_pair_id)
                }
                _ => None,
            })?;
            let ours = stats.iter().find_map(|s| match s {
                RtcStats::CandidatePair(p) if &p.rtc.id == chosen => {
                    Some(&p.candidate_pair.local_candidate_id)
                }
                _ => None,
            })?;
            stats.iter().find_map(|s| match s {
                RtcStats::LocalCandidate(c) if &c.rtc.id == ours => {
                    Route::from_protocol(&c.local_candidate.protocol)
                }
                _ => None,
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        pin::pin,
        rc::Rc,
    };
    use tokio::{io::AsyncReadExt, net::TcpListener, sync::oneshot};
    use xove_core::now::Seat;

    /// Cameras from `XOVE_CAMERAS`, such as "a,b", in the room of `XOVE_LIVEKIT_TOKEN`: each is asked for, comes still
    /// encoded, and is decoded on the graphics card. Then only one is wanted, and the others stop.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs a video server, and someone who shares"]
    async fn cameras_come_from_a_real_video_server() {
        use crate::streams::{
            Seen,
            card::{Card, tests::drawing},
            decoder::What,
        };
        use std::{collections::BTreeMap, sync::Mutex};
        use xove_core::{quality::Quality, room::Kind, view::Which};

        let named = crate::setting("XOVE_CAMERAS").expect("XOVE_CAMERAS");
        let all: Vec<_> = named
            .split(',')
            .map(|code| Which::new(code, Kind::Camera))
            .collect();
        let wants = |which: &[Which]| Wanted {
            seen: which
                .iter()
                .map(|which| Seen {
                    which: which.clone(),
                    big: true,
                    shown: [1280, 720],
                    quality: Quality::Auto,
                })
                .collect(),
            ..Wanted::default()
        };
        let drawing = tokio::task::spawn_blocking(drawing).await.unwrap();
        let feeds = Feeds::default();
        feeds.draw_on(drawing.as_ref().and_then(|(device, _)| Card::of(device).ok()));
        let came: Arc<Mutex<BTreeMap<String, u32>>> = Arc::default();
        let counts = came.clone();
        feeds.on_picture(move |which| *counts.lock().unwrap().entry(which.code.clone()).or_default() += 1);
        let (want, wanted) = watch::channel(wants(&all));
        let pass = Pass::Test {
            address: crate::setting("XOVE_LIVEKIT_URL").expect("XOVE_LIVEKIT_URL"),
            token: crate::setting("XOVE_LIVEKIT_TOKEN").expect("XOVE_LIVEKIT_TOKEN"),
        };
        let watching = Watching {
            wanted,
            feeds: feeds.clone(),
        };
        let (close, closing) = tokio::sync::oneshot::channel::<()>();
        let joined = tokio::spawn(async move {
            let (lend, _joined) = watch::channel(None);
            let closed = async {
                let _ = closing.await;
            };
            stay_connected(pass, watching, &lend, closed, |video, _| println!("{video:?}")).await;
        });
        let look = async |seconds: u64| {
            came.lock().unwrap().clear();
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            came.lock().unwrap().clone()
        };
        look(8).await;
        let five = look(5).await;
        for which in &all {
            let (came, size) = (five.get(&which.code), feeds.size(which));
            println!("{}: {came:?} pictures in 5 s, {size:?}", which.code);
            let what = feeds.take(which).expect("the newest one").what;
            assert_eq!(
                matches!(what, What::OnCard(_)),
                drawing.is_some(),
                "where it was decoded"
            );
        }
        want.send(wants(&all[..1])).unwrap();
        look(2).await;
        let one = look(3).await;
        println!("then: {one:?}");
        close.send(()).unwrap();
        joined.await.unwrap();
        assert!(
            all.iter()
                .all(|which| five.get(&which.code).is_some_and(|came| *came > 50))
        );
        assert_eq!(one.keys().collect::<Vec<_>>(), [&all[0].code]);
    }

    /// A made-up video server, and what was asked of it and when. Each connection lasts until it's told how it ends.
    #[derive(Default)]
    struct MadeUp {
        passes: RefCell<VecDeque<Result<(), Problem>>>,
        joins: RefCell<VecDeque<Result<oneshot::Receiver<Gone>, String>>>,
        heard: Rc<RefCell<Vec<(u64, &'static str)>>>,
        given: Cell<u32>,
        began: Option<Instant>,
        /// How many connections there are, and the most there ever were.
        open: Rc<Cell<(u32, u32)>>,
    }

    struct MadeUpCall {
        ends: oneshot::Receiver<Gone>,
        heard: Rc<RefCell<Vec<(u64, &'static str)>>>,
        at: Instant,
        open: Rc<Cell<(u32, u32)>>,
    }

    impl Drop for MadeUpCall {
        fn drop(&mut self) {
            let (open, most) = self.open.get();
            self.open.set((open - 1, most));
        }
    }

    impl MadeUp {
        fn new() -> Self {
            Self {
                began: Some(Instant::now()),
                ..Self::default()
            }
        }

        fn note(&self, what: &'static str) {
            let at = self.began.unwrap().elapsed().as_secs();
            self.heard.borrow_mut().push((at, what));
        }

        /// The next connection works, until this says why it ended.
        fn will_join(&self) -> oneshot::Sender<Gone> {
            let (end, ends) = oneshot::channel();
            self.joins.borrow_mut().push_back(Ok(ends));
            end
        }

        fn heard(&self) -> Vec<(u64, &'static str)> {
            self.heard.borrow().clone()
        }
    }

    impl Way for MadeUp {
        type Call = MadeUpCall;

        async fn pass(&self) -> Result<VideoPass, Problem> {
            self.note("pass");
            self.passes.borrow_mut().pop_front().unwrap_or(Ok(()))?;
            self.given.set(self.given.get() + 1);
            Ok(VideoPass {
                url: String::new(),
                token: self.given.get().to_string(),
            })
        }

        async fn join(&self, pass: VideoPass) -> Result<MadeUpCall, String> {
            assert_eq!(pass.token, self.given.get().to_string(), "always a new one");
            self.note("join");
            let ends = self
                .joins
                .borrow_mut()
                .pop_front()
                .unwrap_or(Err("away".into()))?;
            let (open, most) = self.open.get();
            self.open.set((open + 1, most.max(open + 1)));
            Ok(MadeUpCall {
                ends,
                heard: self.heard.clone(),
                at: self.began.unwrap(),
                open: self.open.clone(),
            })
        }
    }

    impl Call for MadeUpCall {
        async fn follow(&mut self, tell: &mut impl FnMut(Video, Option<String>)) -> Gone {
            tell(Video::Connected(None), Some("PA_1".into()));
            match (&mut self.ends).await {
                Ok(why) => why,
                Err(_) => std::future::pending().await,
            }
        }

        async fn close(self) {
            self.heard
                .borrow_mut()
                .push((self.at.elapsed().as_secs(), "close"));
        }
    }

    const SOFA: &str = "SOFA";

    fn seated() -> Now {
        Now {
            link: Link::Live,
            wants: Some(SOFA.into()),
            at: Some(SOFA.into()),
            seat: Seat::In,
            ..Now::default()
        }
    }

    async fn pass(seconds: u64) {
        sleep(Duration::from_millis(seconds * 1000 + 5)).await;
    }

    /// Stays in the video while `steps` happen, and then leaves. What it said on the way is given back.
    async fn staying(
        server: &MadeUp,
        news: &watch::Receiver<Now>,
        steps: impl Future<Output = ()>,
    ) -> (Ends, Vec<Video>) {
        let said = RefCell::new(Vec::new());
        let news = Some((news.clone(), SOFA.into()));
        let tell = |video, _| said.borrow_mut().push(video);
        let over = stay(server, news, steps, tell, || 0.0).await;
        assert!(server.open.get().1 <= 1, "never two of mine at once");
        assert_eq!(server.open.get().0, 0, "and none is left behind");
        (over, said.into_inner())
    }

    #[tokio::test(start_paused = true)]
    async fn with_the_video_server_away_it_never_gives_up_and_asks_less_and_less() {
        let server = MadeUp::new();
        let (_tell, news) = watch::channel(seated());
        let (over, _) = staying(&server, &news, async {
            pass(130).await;
            let end = server.will_join();
            pass(30).await;
            assert_eq!(server.open.get().0, 1, "back with no press");
            // It lasted for a while, so the next cut is tried again soon.
            pass(60).await;
            let _still = server.will_join();
            end.send(Gone::Ended(DisconnectReason::ServerShutdown)).unwrap();
            pass(1).await;
            assert_eq!(server.open.get().0, 1);
        })
        .await;
        assert_eq!(over, Ends::Closed);
        let joins: Vec<_> = server
            .heard()
            .into_iter()
            .filter(|(_, what)| *what == "join")
            .collect();
        let times: Vec<_> = joins.iter().map(|(at, _)| *at).collect();
        assert_eq!(times[..9], [0, 1, 3, 7, 15, 31, 61, 91, 121]);
        assert_eq!(times.len(), 11);
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_lets_me_in_and_out_at_once_is_not_asked_every_second() {
        let server = MadeUp::new();
        let (_tell, news) = watch::channel(seated());
        for _ in 0..20 {
            server
                .will_join()
                .send(Gone::Ended(DisconnectReason::ServerShutdown))
                .unwrap();
        }
        staying(&server, &news, pass(60)).await;
        let joins = server.heard().iter().filter(|(_, what)| *what == "join").count();
        assert_eq!(joins, 6);
    }

    #[tokio::test(start_paused = true)]
    async fn after_sleep_the_old_connection_goes_then_my_seat_a_new_pass_and_the_next_one() {
        let server = MadeUp::new();
        let (tell, news) = watch::channel(seated());
        let _first = server.will_join();
        let (_, said) = staying(&server, &news, async {
            pass(10).await;
            assert_eq!(server.heard(), [(0, "pass"), (0, "join")]);
            tell.send_modify(|now| (now.slept, now.link) = (1, Link::Cut));
            pass(5).await;
            assert_eq!(server.heard()[2..], [(10, "close")], "the network isn't back yet");
            // The API is back, and forgot my seat.
            tell.send_modify(|now| (now.link, now.unconfirmed) = (Link::Live, true));
            pass(5).await;
            assert_eq!(server.heard().len(), 3, "no pass without a seat");
            let _second = server.will_join();
            tell.send_modify(|now| now.unconfirmed = false);
            pass(1).await;
            assert_eq!(server.heard()[3..], [(20, "pass"), (20, "join")]);
            assert_eq!(server.open.get().0, 1);
        })
        .await;
        assert_eq!(
            said,
            [
                Video::Connecting,
                Video::Connected(None),
                Video::NotReached(String::new()),
                Video::Connected(None)
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn woken_during_a_wait_or_a_try_it_starts_again_at_once() {
        let server = MadeUp::new();
        let (tell, news) = watch::channel(seated());
        staying(&server, &news, async {
            pass(40).await;
            let before = server.heard().len();
            let _call = server.will_join();
            tell.send_modify(|now| now.slept = 1);
            pass(0).await;
            assert_eq!(server.heard()[before..], [(40, "pass"), (40, "join")]);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_no_to_the_pass_is_tried_again_and_an_ended_session_is_not() {
        let server = MadeUp::new();
        let (_tell, news) = watch::channel(seated());
        let no = || Err(Problem::Refused("Enter the room first.".into()));
        server
            .passes
            .borrow_mut()
            .extend([no(), Err(Problem::NotReached), Err(Problem::SignedOut)]);
        let (over, said) = staying(&server, &news, pass(300)).await;
        assert_eq!(over, Ends::SignedOut);
        assert_eq!(server.heard(), [(0, "pass"), (1, "pass"), (3, "pass")]);
        assert_eq!(said.last(), Some(&Video::NotInRoom));
    }

    #[tokio::test(start_paused = true)]
    async fn taken_over_by_another_xove_of_mine_it_never_joins_again() {
        let server = MadeUp::new();
        let (_tell, news) = watch::channel(seated());
        server
            .will_join()
            .send(Gone::Ended(DisconnectReason::DuplicateIdentity))
            .unwrap();
        let (over, said) = staying(&server, &news, pass(300)).await;
        assert_eq!(over, Ends::TakenOver);
        assert_eq!(server.heard().len(), 2);
        assert_eq!(said.last(), Some(&Video::TakenOver));
    }

    #[tokio::test(start_paused = true)]
    async fn taken_to_another_room_it_closes_and_never_joins_again() {
        let server = MadeUp::new();
        let (_tell, news) = watch::channel(seated());
        server.will_join().send(Gone::Elsewhere).unwrap();
        let _another = server.will_join();
        let (over, said) = staying(&server, &news, pass(300)).await;
        assert_eq!(over, Ends::Elsewhere);
        assert_eq!(server.heard(), [(0, "pass"), (0, "join"), (0, "close")]);
        assert_eq!(said.last(), Some(&Video::NotInRoom));
    }

    /// What every encrypted connection starts with.
    const HELLO: u8 = 0x16;

    #[tokio::test]
    async fn a_wss_address_is_reached_encrypted() {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("wss://{}", server.local_addr().unwrap());
        let mut join = pin!(Room::connect(&address, "token", RoomOptions::default()));
        let first = async { server.accept().await.unwrap().0.read_u8().await.unwrap() };
        tokio::select! {
            first = first => assert_eq!(first, HELLO),
            refused = &mut join => panic!("never sent: {}", refused.err().unwrap()),
        }
    }
}
