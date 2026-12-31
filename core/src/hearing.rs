//! What I hear of each person: the sound of their screen, and their voice. Whoever is on the stage is heard, and the
//! others only when I turn them on. In a room where everyone speaks every voice is heard, whatever is on the stage, and in
//! one with no voice none is. What I choose stays with that person, on the stage and off it.
use crate::{
    room::{Code, Kind, Room},
    view::Which,
    voice::Voices,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Screen,
    Voice,
}

/// One thing to hear, and whose.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sound {
    pub code: Code,
    pub part: Part,
}

impl Sound {
    pub fn new(code: &str, part: Part) -> Self {
        Self {
            code: code.into(),
            part,
        }
    }

    /// What a stream sounds like. A camera has no sound of its own: it's the person's voice.
    pub fn of(which: &Which) -> Self {
        let part = match which.kind {
            Kind::Screen => Part::Screen,
            Kind::Camera => Part::Voice,
        };
        Self::new(&which.code, part)
    }
}

/// What I chose, and nothing for what I never touched.
#[derive(Clone, Copy, Debug, Default)]
struct Chosen {
    volume: Option<f32>,
    muted: Option<bool>,
}

/// How it's heard. `volume` stays while it's muted, to go back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Hearing {
    /// Everything is silent, whatever each one is.
    pub off: bool,
    /// Who may speak in the room I'm in.
    pub voices: Voices,
    chosen: HashMap<Sound, Chosen>,
    /// The last volume of each kind. Someone I never touched has it.
    screen: Option<f32>,
    voice: Option<f32>,
}

impl Hearing {
    /// `heard` is who is on the stage, or first of those side by side.
    pub fn of(&self, sound: &Sound, heard: Option<&str>) -> Heard {
        let mine = self.chosen.get(sound).copied().unwrap_or_default();
        let last = match sound.part {
            Part::Screen => self.screen,
            Part::Voice => self.voice,
        };
        Heard {
            volume: mine.volume.or(last).unwrap_or(1.0),
            muted: mine
                .muted
                .unwrap_or(!self.speaks_to_all(sound) && heard != Some(sound.code.as_str())),
        }
    }

    /// It's a voice, and this room's go to everybody.
    fn speaks_to_all(&self, sound: &Sound) -> bool {
        sound.part == Part::Voice && self.voices == Voices::Everyone
    }

    /// A voice that comes all the same, in a room with none.
    fn is_refused(&self, sound: &Sound) -> bool {
        sound.part == Part::Voice && self.voices == Voices::Nobody
    }

    /// Everything there may be to hear in this room but mine, whether it's wanted or not.
    pub fn sounds(&self, room: &Room, me: &str) -> Vec<Sound> {
        let streams = room.streams.iter().map(|stream| &stream.code);
        let mut sounds: Vec<Sound> = streams
            .flat_map(|code| [Part::Screen, Part::Voice].map(|part| Sound::new(code, part)))
            .collect();
        if self.voices == Voices::Everyone {
            let here = room.here.iter().map(|person| &person.code);
            sounds.extend(here.map(|code| Sound::new(code, Part::Voice)));
        }
        sounds.retain(|sound| sound.code != me);
        sounds.sort_unstable();
        sounds.dedup();
        sounds
    }

    /// How loud it plays right now.
    pub fn plays(&self, sound: &Sound, heard: Option<&str>) -> f32 {
        let Heard { volume, muted } = self.of(sound, heard);
        if muted || self.off || self.is_refused(sound) {
            0.0
        } else {
            volume
        }
    }

    /// Whether it's downloaded. The one on the stage always is, so it's heard at once.
    pub fn needs(&self, sound: &Sound, heard: Option<&str>) -> bool {
        if self.is_refused(sound) {
            return false;
        }
        heard == Some(sound.code.as_str()) || !self.of(sound, heard).muted
    }

    /// Changing how loud it is also turns it on, and nothing at all is off.
    pub fn set_volume(&mut self, sound: Sound, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let chosen = self.chosen.entry(sound.clone()).or_default();
        chosen.muted = Some(volume == 0.0);
        if volume > 0.0 {
            chosen.volume = Some(volume);
            match sound.part {
                Part::Screen => self.screen = Some(volume),
                Part::Voice => self.voice = Some(volume),
            }
        }
    }

    pub fn set_muted(&mut self, sound: Sound, muted: bool) {
        self.chosen.entry(sound).or_default().muted = Some(muted);
    }

    /// All of someone: their screen and their voice.
    pub fn set_person_volume(&mut self, code: &str, volume: f32) {
        let screen = Sound::new(code, Part::Screen);
        let before = self.chosen.get(&screen).and_then(|chosen| chosen.muted);
        for sound in [screen, Sound::new(code, Part::Voice)] {
            self.set_volume(sound, volume);
        }
        self.leave_the_screen(code, before);
    }

    pub fn set_person_muted(&mut self, code: &str, muted: bool) {
        let screen = Sound::new(code, Part::Screen);
        let before = self.chosen.get(&screen).and_then(|chosen| chosen.muted);
        for sound in [screen, Sound::new(code, Part::Voice)] {
            self.set_muted(sound, muted);
        }
        self.leave_the_screen(code, before);
    }

    /// Where everyone speaks, turning someone on is about their voice: a screen off the stage doesn't start to sound.
    fn leave_the_screen(&mut self, code: &str, before: Option<bool>) {
        if self.voices != Voices::Everyone {
            return;
        }
        let screen = self.chosen.entry(Sound::new(code, Part::Screen)).or_default();
        if screen.muted == Some(false) && before != Some(false) {
            screen.muted = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::which;

    fn screen(code: &str) -> Sound {
        Sound::new(code, Part::Screen)
    }

    #[test]
    fn whoever_is_on_the_stage_is_heard_and_nobody_else() {
        let hearing = Hearing::default();
        for part in [Part::Screen, Part::Voice] {
            let [bia, leo] = ["BIA", "LEO"].map(|code| Sound::new(code, part));
            assert_eq!(hearing.plays(&bia, Some("BIA")), 1.0);
            assert_eq!(hearing.plays(&leo, Some("BIA")), 0.0);
            assert!(!hearing.needs(&leo, Some("BIA")), "it isn't even downloaded");
        }
    }

    #[test]
    fn what_i_choose_stays_with_the_person_on_the_stage_and_off_it() {
        let mut hearing = Hearing::default();
        hearing.set_muted(screen("LEO"), false);
        hearing.set_volume(screen("LEO"), 0.5);
        assert_eq!(hearing.plays(&screen("LEO"), Some("BIA")), 0.5);
        assert_eq!(hearing.plays(&screen("LEO"), Some("LEO")), 0.5);
        hearing.set_muted(screen("LEO"), true);
        assert_eq!(hearing.plays(&screen("LEO"), Some("LEO")), 0.0);
        assert!(
            hearing.needs(&screen("LEO"), Some("LEO")),
            "ready to be heard again"
        );
        assert_eq!(
            hearing.of(&screen("LEO"), None).volume,
            0.5,
            "it comes back as it was"
        );
    }

    #[test]
    fn someone_new_is_as_loud_as_the_last_one_i_changed() {
        let mut hearing = Hearing::default();
        hearing.set_volume(screen("LEO"), 0.3);
        assert_eq!(hearing.plays(&screen("ANA"), Some("ANA")), 0.3);
        assert_eq!(hearing.plays(&Sound::new("ANA", Part::Voice), Some("ANA")), 1.0);
    }

    #[test]
    fn down_to_nothing_is_muted_and_up_again_is_not() {
        let mut hearing = Hearing::default();
        hearing.set_volume(screen("BIA"), 0.6);
        hearing.set_volume(screen("BIA"), 0.0);
        let heard = Heard {
            volume: 0.6,
            muted: true,
        };
        assert_eq!(hearing.of(&screen("BIA"), Some("BIA")), heard);
        hearing.set_volume(screen("BIA"), 0.2);
        assert_eq!(hearing.plays(&screen("BIA"), None), 0.2);
        hearing.set_volume(screen("BIA"), f32::NAN);
        assert_eq!(hearing.plays(&screen("BIA"), None), 0.0);
    }

    #[test]
    fn with_the_sound_off_nothing_plays_and_every_choice_is_kept() {
        let mut hearing = Hearing::default();
        hearing.set_volume(screen("BIA"), 0.4);
        hearing.off = true;
        assert_eq!(hearing.plays(&screen("BIA"), Some("BIA")), 0.0);
        hearing.off = false;
        assert_eq!(hearing.plays(&screen("BIA"), Some("BIA")), 0.4);
    }

    fn voice(code: &str) -> Sound {
        Sound::new(code, Part::Voice)
    }

    #[test]
    fn where_everyone_speaks_every_voice_is_heard_and_a_screen_only_on_the_stage() {
        let mut hearing = Hearing {
            voices: Voices::Everyone,
            ..Hearing::default()
        };
        for heard in [None, Some("LEO")] {
            assert_eq!(hearing.plays(&voice("BIA"), heard), 1.0);
            assert!(hearing.needs(&voice("BIA"), heard));
            assert!(!hearing.needs(&screen("BIA"), heard));
        }
        // One I muted isn't even downloaded, and back on it's only their voice.
        hearing.set_person_muted("BIA", true);
        assert!(!hearing.needs(&voice("BIA"), None));
        hearing.set_person_muted("BIA", false);
        hearing.set_person_volume("BIA", 0.5);
        assert_eq!(hearing.plays(&voice("BIA"), None), 0.5);
        assert!(!hearing.needs(&screen("BIA"), None));
        assert_eq!(hearing.plays(&screen("BIA"), Some("BIA")), 0.5);
        // The headphones silence them, ready to come back.
        hearing.off = true;
        assert_eq!(hearing.plays(&voice("BIA"), None), 0.0);
        assert!(hearing.needs(&voice("BIA"), None));
    }

    #[test]
    fn where_nobody_speaks_no_voice_is_heard_even_if_one_comes() {
        let mut hearing = Hearing {
            voices: Voices::Nobody,
            ..Hearing::default()
        };
        hearing.set_muted(voice("BIA"), false);
        assert!(!hearing.needs(&voice("BIA"), Some("BIA")));
        assert_eq!(hearing.plays(&voice("BIA"), Some("BIA")), 0.0);
        assert_eq!(hearing.plays(&screen("BIA"), Some("BIA")), 1.0);
    }

    #[test]
    fn a_camera_sounds_as_its_persons_voice() {
        assert_eq!(Sound::of(&which("BIA camera")).part, Part::Voice);
        assert_eq!(Sound::of(&which("BIA screen")).part, Part::Screen);
    }
}
