//! The connection to the video server.
use livekit::{ConnectionState, Room, RoomOptions, webrtc::stats::RtcStats};
use std::time::Duration;
use xove_core::status::{Route, Video, without_token};

const BETWEEN_TRIES: Duration = Duration::from_secs(5);
const BETWEEN_LOOKS: Duration = Duration::from_secs(1);

/// Joins and stays joined, trying again until `closing`; then leaves, so the video server knows at once.
/// `tell` hears every change.
pub async fn stay_connected(
    address: String,
    token: String,
    closing: impl Future<Output = ()>,
    mut tell: impl FnMut(Video),
) {
    if token.is_empty() {
        return tell(Video::NoToken);
    }
    tokio::pin!(closing);
    tell(Video::Connecting);
    loop {
        let mut options = RoomOptions::default();
        options.auto_subscribe = false;
        let joined = tokio::select! {
            joined = Room::connect(&address, &token, options) => joined,
            () = &mut closing => return,
        };
        let why = match joined {
            Ok((room, _)) => {
                tokio::select! {
                    () = follow(&room, &mut tell) => String::new(),
                    () = &mut closing => {
                        let _ = room.close().await;
                        return;
                    }
                }
            }
            Err(e) => without_token(&e.to_string(), &token),
        };
        tell(Video::NotReached(why));
        tokio::select! {
            () = tokio::time::sleep(BETWEEN_TRIES) => {}
            () = &mut closing => return,
        }
    }
}

/// Until the connection ends for good.
async fn follow(room: &Room, tell: &mut impl FnMut(Video)) {
    let mut last = None;
    loop {
        let now = match room.connection_state() {
            ConnectionState::Connected => Video::Connected(route(room).await),
            ConnectionState::Reconnecting => Video::NotReached(String::new()),
            ConnectionState::Disconnected => return,
        };
        if last.as_ref() != Some(&now) {
            tell(now.clone());
            last = Some(now);
        }
        tokio::time::sleep(BETWEEN_LOOKS).await;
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
