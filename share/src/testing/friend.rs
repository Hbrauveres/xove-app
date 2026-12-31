//! A friend who watches: another connection to the same video server, which decodes what comes.
use super::{decode::Decoder, seen::Seen};
use futures_util::StreamExt;
use livekit::{
    Room, RoomEvent, RoomOptions,
    track::{RemoteTrack, RemoteVideoTrack},
    webrtc::{audio_stream::native::NativeAudioStream, video_stream::native::NativeEncodedVideoStream},
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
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
    pub async fn watch(&mut self, name: &str) -> Video {
        Video::new(&self.take(name).await)
    }

    /// Asks for one of the tracks, however long it takes to be there.
    pub async fn take(&mut self, name: &str) -> RemoteVideoTrack {
        match self.track(name).await {
            RemoteTrack::Video(video) => video,
            RemoteTrack::Audio(_) => panic!("{name} is a sound"),
        }
    }

    /// Its samples come here, and nothing plays them: that takes the library's `PlatformAudio`, which no test opens.
    pub async fn listen(&mut self, name: &str) -> NativeAudioStream {
        match self.track(name).await {
            RemoteTrack::Audio(sound) => NativeAudioStream::new(sound.rtc_track(), 48_000, 2),
            RemoteTrack::Video(_) => panic!("{name} is a picture"),
        }
    }

    async fn track(&mut self, name: &str) -> RemoteTrack {
        let find = async {
            loop {
                let people = self.room.remote_participants();
                let mut tracks = people
                    .values()
                    .flat_map(|one| one.track_publications().into_values());
                if let Some(track) = tracks.find(|track| track.name() == name) {
                    track.set_subscribed(true);
                    if let Some(track) = track.track() {
                        return track;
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

/// A track that's watched. It comes still encoded, as the app gets it.
pub struct Video {
    stream: NativeEncodedVideoStream,
    decoder: Decoder,
    ready: VecDeque<Seen>,
    /// How many times it asked again for a whole picture, and since when it waits for one.
    pub asked: u32,
    waits: Option<Instant>,
}

impl Video {
    pub fn new(track: &RemoteVideoTrack) -> Self {
        Self {
            stream: NativeEncodedVideoStream::new(track.rtc_track(), Default::default()),
            decoder: Decoder::open(),
            ready: VecDeque::new(),
            asked: 0,
            waits: None,
        }
    }

    /// None: the video ended.
    pub async fn next(&mut self) -> Option<Seen> {
        loop {
            if let Some(seen) = self.ready.pop_front() {
                return Some(seen);
            }
            let frame = self.stream.next().await?;
            // It needs one that never came. A whole one was asked for once, and as in the app, again each second.
            if frame.after_gap {
                if self.waits.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1) {
                    frame.request_keyframe();
                    self.asked += 1;
                    self.waits = None;
                }
                continue;
            }
            self.waits = None;
            let (time, height) = (frame.timestamp_us, frame.height as usize);
            self.ready
                .extend(self.decoder.decode(frame.payload(), time, height));
        }
    }
}

/// The next picture that comes.
pub async fn next(video: &mut Video) -> Seen {
    tokio::time::timeout(Duration::from_secs(10), video.next())
        .await
        .expect("a picture in ten seconds")
        .expect("the video ended")
}
