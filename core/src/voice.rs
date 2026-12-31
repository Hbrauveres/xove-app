//! Who may speak in a room, which its owner decides, and what my own microphone may do because of it.
use crate::now::Now;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Voices {
    /// Whoever is in the room, heard by everybody in it.
    Everyone,
    Nobody,
    /// Whoever streams, heard by who watches them. An older API says nothing, and a newer one may have another word.
    #[default]
    #[serde(other)]
    Streams,
}

/// What I stream now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sending {
    pub screen: bool,
    pub camera: bool,
}

impl Sending {
    pub fn any(self) -> bool {
        self.screen || self.camera
    }
}

/// What a press on the microphone is for: my voice, with this microphone. None: the one Windows has for conversations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Speaks {
    pub microphone: Option<String>,
}

impl Voices {
    /// Of the room I'm in.
    pub fn of(now: &Now) -> Self {
        let here = now.seated_in();
        let mine = now.rooms.iter().find(|room| Some(&room.code) == here);
        mine.map_or_else(Self::default, |room| room.voice)
    }

    /// Why I can't speak, or nothing when I can.
    pub fn why_not(self, sending: Sending) -> Option<&'static str> {
        match self {
            Self::Everyone => None,
            Self::Streams if sending.any() => None,
            Self::Streams => Some("Your voice goes with your screen or camera"),
            Self::Nobody => Some("This room has no voice"),
        }
    }

    /// Said when the owner's choice closes a microphone that was on.
    pub fn closed(self) -> &'static str {
        match self {
            Self::Nobody => "Voice was turned off in this room. Your microphone is off.",
            _ => "Only who's streaming can speak in this room now. Your microphone is off.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{now::Seat, rooms::MyRoom};
    use serde_json::json;

    fn room(code: &str, voice: Option<&str>) -> MyRoom {
        let mut data = json!({ "code": code, "name": code, "picture": null });
        if let Some(voice) = voice {
            data["voice"] = voice.into();
        }
        serde_json::from_value(data).unwrap()
    }

    #[test]
    fn a_room_says_who_may_speak_and_one_that_doesnt_has_the_voices_of_who_streams() {
        for (said, voices) in [
            (Some("everyone"), Voices::Everyone),
            (Some("streams"), Voices::Streams),
            (Some("nobody"), Voices::Nobody),
            (Some("moderators"), Voices::Streams),
            (None, Voices::Streams),
        ] {
            assert_eq!(room("SOFA", said).voice, voices, "{said:?}");
        }
        assert_eq!(serde_json::to_value(Voices::Everyone).unwrap(), "everyone");
    }

    #[test]
    fn i_speak_where_i_am_when_that_room_lets_me() {
        let mut now = Now {
            rooms: vec![room("SOFA", Some("everyone")), room("GAMES", Some("nobody"))],
            ..Now::default()
        };
        assert_eq!(Voices::of(&now), Voices::Streams, "in none");
        for (code, voices) in [("SOFA", Voices::Everyone), ("GAMES", Voices::Nobody)] {
            (now.wants, now.at, now.seat) = (Some(code.into()), Some(code.into()), Seat::In);
            assert_eq!(Voices::of(&now), voices);
        }
        let screen = Sending {
            screen: true,
            ..Sending::default()
        };
        let camera = Sending {
            camera: true,
            ..Sending::default()
        };
        for (voices, sending, may) in [
            (Voices::Everyone, Sending::default(), true),
            (Voices::Streams, Sending::default(), false),
            (Voices::Streams, screen, true),
            (Voices::Streams, camera, true),
            (Voices::Nobody, screen, false),
        ] {
            assert_eq!(voices.why_not(sending).is_none(), may, "{voices:?} {sending:?}");
        }
    }
}
