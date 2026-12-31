//! The connection to the video server.
use crate::{
    sharing::Joined,
    streams::{Ears, Feeds, Tracks, Wanted},
};
use livekit::{ConnectionState, DisconnectReason, Room, RoomEvent, RoomOptions, webrtc::stats::RtcStats};
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc::UnboundedReceiver, watch};
use xove_core::{
    api::{Api, Problem, VideoPass},
    live::Core,
    room::Code,
    status::{Route, Video, without_token},
};

const BETWEEN_TRIES: Duration = Duration::from_secs(5);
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
    mut tell: impl FnMut(Video, Option<String>),
) {
    tokio::pin!(closing);
    tell(Video::Connecting, None);
    loop {
        let join = async {
            let VideoPass { url, token } = pass.get().await.map_err(|problem| match problem {
                Problem::SignedOut => None,
                Problem::Refused(why) => Some(why),
                Problem::TooMany(_) | Problem::NotReached => Some(String::new()),
            })?;
            let mut options = RoomOptions::default();
            options.auto_subscribe = false;
            // What nobody watches isn't sent.
            options.dynacast = true;
            // Before the room: what plays on this PC's speakers is chosen when the first connection is made.
            let ears = Ears::open().await;
            let (room, events) = Room::connect(&url, &token, options)
                .await
                .map_err(|e| Some(without_token(&e.to_string(), &token)))?;
            Ok((room, events, ears))
        };
        let joined = tokio::select! {
            joined = join => joined,
            () = &mut closing => return,
        };
        let why = match joined {
            Ok((room, mut events, mut ears)) => {
                let room = Arc::new(room);
                let _lent = Lent::new(lend, room.clone(), &pass);
                tokio::select! {
                    ended = follow(&room, &mut events, watching.clone(), &mut tell) => {
                        if matches!(ended, Over::Elsewhere) {
                            // Nothing more goes there, and it takes a press to be in this room again.
                            let _ = room.close().await;
                            if let Pass::Seat(_, core, room) = &pass {
                                core.go_out(room.clone());
                            }
                            return tell(Video::NotInRoom, None);
                        }
                        if matches!(ended, Over::Ended(DisconnectReason::DuplicateIdentity)) {
                            // Joining again would push the other one out, and it would do the same.
                            if let Pass::Seat(_, core, room) = &pass {
                                core.taken_over(room.clone());
                            }
                            return tell(Video::TakenOver, None);
                        }
                        String::new()
                    }
                    never = ears.stay_where_windows_plays() => match never {},
                    () = &mut closing => {
                        let _ = room.close().await;
                        return;
                    }
                }
            }
            Err(Some(why)) => why,
            Err(None) => {
                if let Pass::Seat(_, core, _) = &pass {
                    core.session_ended();
                }
                return tell(Video::NotInRoom, None);
            }
        };
        tell(Video::NotReached(why), None);
        tokio::select! {
            () = tokio::time::sleep(BETWEEN_TRIES) => {}
            () = &mut closing => return,
        }
    }
}

/// Why it's no longer followed.
enum Over {
    Ended(DisconnectReason),
    /// The video server has me in another room, or as somebody else. What I share was for this one.
    Elsewhere,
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
) -> Over {
    let whose = Whose::of(room);
    let mut last = None;
    // Kept while it reconnects: it often comes back as the same connection, with no news of a join.
    let id = || Some(room.local_participant().sid().to_string());
    let mut tracks = Tracks::new(watching.feeds.clone());
    let mut looks = tokio::time::interval(BETWEEN_LOOKS);
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(RoomEvent::Disconnected { reason }) => return Over::Ended(reason),
                // It can be said by more than one message, and by a new token after a cut.
                Some(_) if Whose::of(room) != whose => return Over::Elsewhere,
                Some(event) => if tracks.hear(&event) {
                    tracks.follow(room, &watching.wanted.borrow_and_update());
                },
                None => return Over::Ended(DisconnectReason::UnknownReason),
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
    use std::pin::pin;
    use tokio::{io::AsyncReadExt, net::TcpListener};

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
        use std::{
            collections::BTreeMap,
            sync::{Arc, Mutex},
        };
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
