//! Asks the video server for what the window wants, and nothing else.
use super::{
    feed::{Decoding, Feeds, decode},
    orders::{Order, Sent, Wanted, orders},
};
use crate::log;
use livekit::{
    ConnectionState, Room, RoomEvent,
    publication::RemoteTrackPublication,
    track::{RemoteTrack, TrackDimension, TrackKind},
};
use std::collections::{HashMap, HashSet};
use tokio::time::Instant;
use xove_core::{
    hearing::Sound,
    log::{Entry, Why},
};

/// What's asked for now, of one connection.
pub struct Tracks {
    feeds: Feeds,
    decoding: HashMap<String, Decoding>,
    /// How big each video was asked for, and how loud each sound was set.
    sizes: HashMap<String, [u32; 2]>,
    volumes: HashMap<String, f32>,
}

impl Drop for Tracks {
    fn drop(&mut self) {
        self.decoding.clear();
        self.feeds.clear();
    }
}

impl Tracks {
    pub fn new(feeds: Feeds) -> Self {
        Self {
            feeds,
            decoding: HashMap::new(),
            sizes: HashMap::new(),
            volumes: HashMap::new(),
        }
    }

    /// Whether what's asked for has to be looked at again.
    pub fn hear(&mut self, event: &RoomEvent) -> bool {
        match event {
            // The same one comes back after the connection was lost, as another object.
            RoomEvent::TrackSubscribed { publication, .. }
            | RoomEvent::TrackUnsubscribed { publication, .. } => {
                self.forget(publication.sid().as_str());
                true
            }
            RoomEvent::TrackPublished { .. }
            | RoomEvent::TrackUnpublished { .. }
            | RoomEvent::TrackMuted { .. }
            | RoomEvent::TrackUnmuted { .. }
            | RoomEvent::ParticipantDisconnected(_)
            | RoomEvent::Reconnected => true,
            RoomEvent::ActiveSpeakersChanged { speakers } => {
                let who = speakers.iter().map(|one| one.identity().to_string());
                self.feeds.speak(who.collect());
                false
            }
            _ => false,
        }
    }

    fn forget(&mut self, track: &str) {
        self.decoding.remove(track);
        self.sizes.remove(track);
        self.volumes.remove(track);
    }

    pub fn follow(&mut self, room: &Room, wanted: &Wanted) {
        let mut all: Vec<(Sent, RemoteTrackPublication)> = Vec::new();
        let mut sounding = HashSet::new();
        for (code, person) in room.remote_participants() {
            for (track, publication) in person.track_publications() {
                let sent = Sent {
                    plays: self.feeds.plays(track.as_str()),
                    track: track.to_string(),
                    code: code.to_string(),
                    source: publication.source(),
                    name: publication.name(),
                };
                if let Some(part) = sent.part()
                    && !publication.is_muted()
                {
                    sounding.insert(Sound::new(&sent.code, part));
                }
                all.push((sent, publication));
            }
        }
        self.feeds.sound(sounding);
        // In one order every time: they come from a map.
        all.sort_by(|(one, _), (other, _)| one.track.cmp(&other.track));
        let (sent, publications): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        if room.connection_state() != ConnectionState::Connected {
            self.feeds.cut();
        }
        let now = Instant::now();
        let orders = orders(&sent, wanted, |which| self.feeds.is_behind(which, now));
        for gone in self.decoding.keys().cloned().collect::<Vec<_>>() {
            if sent.iter().all(|sent| sent.track != gone) {
                self.forget(&gone);
            }
        }
        for ((sent, publication), order) in sent.iter().zip(&publications).zip(&orders) {
            self.obey(sent, publication, *order);
        }
        let live = |which: &xove_core::view::Which| {
            let asked = sent.iter().zip(&orders);
            asked
                .clone()
                .any(|(sent, order)| *order != Order::No && sent.which().as_ref() == Some(which))
        };
        self.feeds.keep(live);
    }

    fn obey(&mut self, sent: &Sent, publication: &RemoteTrackPublication, order: Order) {
        if order == Order::No {
            if publication.is_desired() {
                publication.set_subscribed(false);
            }
            return self.forget(&sent.track);
        }
        if !publication.is_desired() {
            publication.set_subscribed(true);
        }
        // Its news come when it's here.
        let Some(track) = publication.track() else { return };
        match (order, track) {
            (Order::Video(size), RemoteTrack::Video(track)) if publication.kind() == TrackKind::Video => {
                if self.sizes.insert(sent.track.clone(), size) != Some(size) {
                    publication.update_video_dimensions(TrackDimension(size[0], size[1]));
                }
                if !self.decoding.contains_key(&sent.track)
                    && let Some(which) = sent.which()
                {
                    match decode(&self.feeds, which, track, sent.is_big()) {
                        Ok(decoding) => {
                            self.decoding.insert(sent.track.clone(), decoding);
                        }
                        Err(error) => {
                            eprintln!("A video can't be decoded: {error}");
                            log::note(Entry::NotDecoded(Why::of(&error.to_string())));
                        }
                    }
                }
            }
            (Order::Audio(volume), RemoteTrack::Audio(track)) => {
                if self.volumes.insert(sent.track.clone(), volume) != Some(volume) {
                    track.rtc_track().set_volume(f64::from(volume));
                }
            }
            _ => {}
        }
    }
}
