//! What the window wants to see and hear, and which of the tracks people send are asked for because of it.
use livekit::track::TrackSource;
use xove_core::{
    hearing::{Part, Sound},
    quality::{Ask, Quality, SMALL_TRACK, ask},
    room::{Code, Kind},
    view::Which,
};

/// A stream that shows, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub which: Which,
    /// On the stage, or side by side. Otherwise it's a small one.
    pub big: bool,
    /// Its size on the screen, in the screen's points.
    pub shown: [u32; 2],
    pub quality: Quality,
}

/// Only what's in here is downloaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub seen: Vec<Seen>,
    /// How loud each one plays. One at nothing is ready to be heard at once.
    pub heard: Vec<(Sound, f32)>,
}

/// One track that someone sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub track: String,
    pub code: Code,
    pub source: TrackSource,
    pub name: String,
    /// Its pictures are coming.
    pub plays: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// It isn't downloaded.
    No,
    Video([u32; 2]),
    Audio(f32),
}

impl Sent {
    pub fn which(&self) -> Option<Which> {
        let kind = match self.source {
            TrackSource::Screenshare => Kind::Screen,
            TrackSource::Camera => Kind::Camera,
            _ => return None,
        };
        Some(Which::new(&self.code, kind))
    }

    /// What it sounds like, if it's a sound.
    pub fn part(&self) -> Option<Part> {
        match self.source {
            TrackSource::ScreenshareAudio => Some(Part::Screen),
            TrackSource::Microphone => Some(Part::Voice),
            _ => None,
        }
    }

    /// The big one of a screen: what says whether my connection keeps up. A camera has no small one to go to.
    pub fn is_big(&self) -> bool {
        self.source == TrackSource::Screenshare && !self.is_small()
    }

    fn is_small(&self) -> bool {
        self.source == TrackSource::Screenshare && self.name == SMALL_TRACK
    }
}

/// What to do with each track, in their order. `behind`: this stream's big track doesn't arrive whole.
pub fn orders(sent: &[Sent], wanted: &Wanted, behind: impl Fn(&Which) -> bool) -> Vec<Order> {
    let one = |track: &Sent| {
        if let Some(part) = track.part() {
            let sound = Sound::new(&track.code, part);
            let heard = wanted.heard.iter().find(|(one, _)| *one == sound);
            return heard.map_or(Order::No, |(_, volume)| Order::Audio(*volume));
        }
        let Some(which) = track.which() else {
            return Order::No;
        };
        let Some(seen) = wanted.seen.iter().find(|seen| seen.which == which) else {
            return Order::No;
        };
        let Ask { small, size } = ask(seen.big, seen.shown, seen.quality, behind(&which));
        // The other one of the two, when there are two.
        let other = sent
            .iter()
            .find(|other| other.which().as_ref() == Some(&which) && other.is_small() != track.is_small());
        match other {
            None => Order::Video(size),
            Some(_) if track.is_small() == small => Order::Video(size),
            // It goes on until the one that's wanted has a picture, so nothing goes dark between them.
            Some(other) if track.plays && !other.plays => Order::Video(size),
            Some(_) => Order::No,
        }
    };
    sent.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(code: &str, source: TrackSource, name: &str, plays: bool) -> Sent {
        Sent {
            track: format!("{code} {name}"),
            code: code.into(),
            source,
            name: name.into(),
            plays,
        }
    }

    fn seen(which: Which, big: bool) -> Seen {
        Seen {
            which,
            big,
            shown: if big { [1536, 864] } else { [192, 108] },
            quality: Quality::Auto,
        }
    }

    #[test]
    fn only_a_screen_has_a_big_track() {
        assert!(sent("BIA", TrackSource::Screenshare, "screen", true).is_big());
        assert!(!sent("BIA", TrackSource::Screenshare, SMALL_TRACK, true).is_big());
        assert!(!sent("BIA", TrackSource::Camera, "camera", true).is_big());
    }

    const STAGE: Order = Order::Video([1536, 864]);
    const PREVIEW: Order = Order::Video([192, 108]);

    #[test]
    fn only_what_shows_is_downloaded_and_at_its_size() {
        let all = [
            sent("BIA", TrackSource::Screenshare, "screen", false),
            sent("BIA", TrackSource::Camera, "camera", false),
            sent("LEO", TrackSource::Camera, "camera", false),
            sent("ANA", TrackSource::Screenshare, "screen", false),
        ];
        let wanted = Wanted {
            seen: vec![
                seen(Which::new("BIA", Kind::Screen), true),
                seen(Which::new("LEO", Kind::Camera), false),
            ],
            heard: vec![],
        };
        let orders = orders(&all, &wanted, |_| false);
        assert_eq!(orders, [STAGE, Order::No, PREVIEW, Order::No]);
    }

    #[test]
    fn of_two_tracks_of_one_screen_only_the_right_one_comes() {
        let both = |big: bool, small: bool| {
            [
                sent("BIA", TrackSource::Screenshare, "screen", big),
                sent("BIA", TrackSource::Screenshare, SMALL_TRACK, small),
            ]
        };
        let wanted = |big| Wanted {
            seen: vec![seen(Which::new("BIA", Kind::Screen), big)],
            heard: vec![],
        };
        assert_eq!(
            orders(&both(false, false), &wanted(true), |_| false),
            [STAGE, Order::No]
        );
        assert_eq!(
            orders(&both(false, false), &wanted(false), |_| false),
            [Order::No, PREVIEW]
        );
        // From the preview to the stage: the small one goes on until the big one has a picture.
        assert_eq!(
            orders(&both(false, true), &wanted(true), |_| false),
            [STAGE, STAGE]
        );
        assert_eq!(
            orders(&both(true, true), &wanted(true), |_| false),
            [STAGE, Order::No]
        );
        // A connection that's behind.
        let small = Order::Video([1280, 720]);
        assert_eq!(
            orders(&both(false, true), &wanted(true), |which| which.code == "BIA"),
            [Order::No, small]
        );
    }

    #[test]
    fn a_screen_with_one_track_plays_whatever_is_asked() {
        let one = [sent("BIA", TrackSource::Screenshare, "screen", true)];
        let wanted = Wanted {
            seen: vec![seen(Which::new("BIA", Kind::Screen), false)],
            heard: vec![],
        };
        assert_eq!(orders(&one, &wanted, |_| true), [PREVIEW]);
    }

    #[test]
    fn a_sound_comes_only_when_its_wanted_and_as_loud_as_i_set_it() {
        let all = [
            sent("BIA", TrackSource::ScreenshareAudio, "", false),
            sent("BIA", TrackSource::Microphone, "", false),
            sent("LEO", TrackSource::Microphone, "", false),
        ];
        let wanted = Wanted {
            seen: vec![],
            heard: vec![
                (Sound::new("BIA", Part::Screen), 0.5),
                (Sound::new("BIA", Part::Voice), 0.0),
            ],
        };
        let orders = orders(&all, &wanted, |_| false);
        assert_eq!(orders, [Order::Audio(0.5), Order::Audio(0.0), Order::No]);
    }
}
