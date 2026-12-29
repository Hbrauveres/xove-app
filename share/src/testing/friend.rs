//! A friend who watches: another connection to the same video server, which decodes what comes.
use super::seen::Seen;
use futures_util::StreamExt;
use livekit::{
    Room, RoomEvent, RoomOptions,
    track::RemoteTrack,
    webrtc::{prelude::*, video_stream::native::NativeVideoStream},
};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// Someone in a room of the video server that `./run test-share` starts.
pub struct Friend {
    pub room: Room,
    /// Unread, but without it the library has nobody to tell.
    _events: UnboundedReceiver<RoomEvent>,
}

/// Each test has its own room, by its letter.
pub async fn join(who: &str, room: &str) -> Friend {
    let address = std::env::var("XOVE_TEST_LIVEKIT_URL").expect("run it with ./run test-share");
    let token = std::env::var(format!("XOVE_TEST_{room}_{who}")).expect("a token for each one");
    let mut options = RoomOptions::default();
    options.auto_subscribe = false;
    options.dynacast = true;
    let (room, _events) = Room::connect(&address, &token, options).await.unwrap();
    Friend { room, _events }
}

impl Friend {
    /// Watches one of the tracks, however long it takes to be there.
    pub async fn watch(&mut self, name: &str) -> NativeVideoStream {
        let find = async {
            loop {
                let people = self.room.remote_participants();
                let mut tracks = people
                    .values()
                    .flat_map(|one| one.track_publications().into_values());
                if let Some(track) = tracks.find(|track| track.name() == name) {
                    track.set_subscribed(true);
                    if let Some(RemoteTrack::Video(video)) = track.track() {
                        return NativeVideoStream::new(video.rtc_track());
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), find).await.unwrap()
    }

    pub fn leave(&self, name: &str) {
        for one in self.room.remote_participants().values() {
            for track in one
                .track_publications()
                .values()
                .filter(|track| track.name() == name)
            {
                track.set_subscribed(false);
            }
        }
    }
}

/// The next picture that comes.
pub async fn next(video: &mut NativeVideoStream) -> Seen {
    let frame = tokio::time::timeout(Duration::from_secs(10), video.next())
        .await
        .expect("a picture in ten seconds")
        .expect("the video ended");
    let picture = frame.buffer.to_i420();
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let (bright, colour, _) = picture.strides();
    let (y, u, v) = picture.data();
    Seen {
        width,
        height,
        rows: (bright as usize, colour as usize),
        y: y.to_vec(),
        u: u.to_vec(),
        v: v.to_vec(),
    }
}
