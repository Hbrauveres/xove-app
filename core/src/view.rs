//! What I look at in a room: one stream on the stage, or many side by side, and the previews of the others.
use crate::room::{Code, Kind, Stream};

/// One live stream: whose it is, and which of the two they can share.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Which {
    pub code: Code,
    pub kind: Kind,
}

impl Which {
    pub fn new(code: &str, kind: Kind) -> Self {
        Self {
            code: code.into(),
            kind,
        }
    }

    /// Their screen for their camera, and the other way round.
    pub fn other(&self) -> Self {
        let kind = match self.kind {
            Kind::Screen => Kind::Camera,
            Kind::Camera => Kind::Screen,
        };
        Self::new(&self.code, kind)
    }

    pub fn is_live(&self, streams: &[Stream]) -> bool {
        streams.iter().any(|stream| Self::from(stream) == *self)
    }
}

impl From<&Stream> for Which {
    fn from(stream: &Stream) -> Self {
        Self::new(&stream.code, stream.kind)
    }
}

/// The streams side by side.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Many {
    on: Vec<Which>,
    /// Every stream there is, so one that starts comes in too.
    all: bool,
    /// The one I hear, once they changed places. None: the first.
    main: Option<Which>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    stage: Option<Which>,
    many: Option<Many>,
    /// The small picture over the stage was folded into its button.
    corner_folded: bool,
}

impl View {
    /// Streams start and end. Whoever has shared for the longest is on the stage when nothing else is.
    #[must_use]
    pub fn after(mut self, streams: &[Stream]) -> Self {
        if let Some(many) = &mut self.many {
            many.on.retain(|which| which.is_live(streams));
            // Back again, it's as anyone else.
            many.main.take_if(|which| !which.is_live(streams));
            if many.all {
                for which in streams.iter().map(Which::from) {
                    if !many.on.contains(&which) {
                        many.on.push(which);
                    }
                }
            }
        }
        self = self.not_many_with_one();
        if self.stage.as_ref().is_none_or(|which| !which.is_live(streams)) {
            // What they still share stays, before anyone else's.
            let theirs = self.stage.as_ref().map(Which::other);
            let theirs = theirs.filter(|which| which.is_live(streams));
            self.stage = theirs.or_else(|| streams.first().map(Which::from));
        }
        self
    }

    /// One that's left alone is on the stage.
    fn not_many_with_one(mut self) -> Self {
        if let Some(many) = self.many.take_if(|many| !many.all && many.on.len() < 2)
            && let Some(last) = many.on.into_iter().next()
        {
            self.stage = Some(last);
        }
        self
    }

    pub fn is_many(&self) -> bool {
        self.many.is_some()
    }

    /// The one the others see me watch, and the one I hear. My own has no sound for me: beside others, it's the first
    /// of theirs.
    pub fn main(&self, me: &str) -> Option<&Which> {
        let main = self.many.as_ref().and_then(|many| many.main.as_ref());
        main.filter(|which| self.big().contains(which))
            .or_else(|| self.big().iter().find(|which| which.code != me))
            .or_else(|| self.big().first())
    }

    /// What plays big, in its order.
    pub fn big(&self) -> &[Which] {
        match &self.many {
            Some(many) => &many.on,
            None => self.stage.as_slice(),
        }
    }

    /// The other thing that the one on the stage shares.
    pub fn other(&self, streams: &[Stream]) -> Option<Which> {
        let stage = self.stage.as_ref().filter(|_| !self.is_many())?;
        Some(stage.other()).filter(|which| which.is_live(streams))
    }

    /// The same one, while it shows, small over the stage.
    pub fn corner(&self, streams: &[Stream]) -> Option<Which> {
        self.other(streams).filter(|_| !self.corner_folded)
    }

    /// The previews, one for each person, with what they share: who came first comes first, so nothing moves under the
    /// mouse when someone starts. What's big has none, nor has the other thing of the one on the stage, which is over it.
    pub fn previews(&self, streams: &[Stream]) -> Vec<Vec<Which>> {
        let mut people: Vec<Vec<Which>> = Vec::new();
        for which in streams.iter().map(Which::from) {
            let is_big = match &self.many {
                Some(many) => many.on.contains(&which),
                None => self.stage.as_ref().is_some_and(|stage| stage.code == which.code),
            };
            if is_big {
                continue;
            }
            match people.iter_mut().find(|theirs| theirs[0].code == which.code) {
                Some(theirs) => theirs.push(which),
                None => people.push(vec![which]),
            }
        }
        // The screen is in front.
        for theirs in &mut people {
            theirs.sort_by_key(|which| which.kind);
        }
        people
    }

    /// Where a big one would be among the previews if it was taken out: before which of those there are now, and
    /// whether it joins one of them, as their other thing.
    pub fn place_in_row(&self, which: &Which, streams: &[Stream]) -> (usize, bool) {
        let now = self.previews(streams);
        if let Some(at) = now.iter().position(|theirs| theirs[0].code == which.code) {
            return (at, true);
        }
        let mut after = self.clone();
        after.take_out(which);
        let before = after
            .previews(streams)
            .into_iter()
            .take_while(|theirs| theirs[0].code != which.code)
            .filter(|theirs| now.iter().any(|one| one[0].code == theirs[0].code))
            .count();
        (before, false)
    }

    /// Puts it on the stage, alone.
    pub fn pick(&mut self, which: Which) {
        // Mine counts as anyone's here.
        if self.main("").is_some_and(|last| last.code != which.code) {
            self.corner_folded = false;
        }
        self.many = None;
        self.stage = Some(which);
    }

    /// Two of those side by side change places, and only that: I still hear the same one.
    pub fn swap(&mut self, one: &Which, other: &Which, me: &str) {
        let main = self.main(me).cloned();
        if let Some(many) = &mut self.many {
            let at = |which| many.on.iter().position(|one| one == which);
            if let (Some(one), Some(other)) = (at(one), at(other)) {
                many.on.swap(one, other);
                many.main = main;
            }
        }
    }

    /// Side by side with what's on the stage, or with those that are side by side already.
    pub fn add(&mut self, which: Which) {
        let stage = self.stage.iter().filter(|stage| **stage != which).cloned();
        let many = self.many.get_or_insert_with(|| Many {
            on: stage.collect(),
            all: false,
            main: None,
        });
        if !many.on.contains(&which) {
            many.on.push(which);
        }
    }

    pub fn take_out(&mut self, which: &Which) {
        if let Some(many) = &mut self.many {
            many.on.retain(|one| one != which);
            many.all = false;
        }
        *self = std::mem::take(self).not_many_with_one();
    }

    /// Every stream there is.
    pub fn show_all(&mut self, streams: &[Stream]) {
        let mut on: Vec<_> = self.big().to_vec();
        on.extend(streams.iter().map(Which::from));
        let mut seen = Vec::new();
        on.retain(|which| {
            let new = !seen.contains(which);
            seen.push(which.clone());
            new
        });
        // Chosen again, I still hear the same one.
        let main = self.many.take().and_then(|many| many.main);
        self.many = Some(Many { on, all: true, main });
    }

    /// Back to one: the one I hear.
    pub fn show_one(&mut self, me: &str) {
        let main = self.main(me).cloned();
        if self.many.take().is_some() && main.is_some() {
            self.stage = main;
        }
    }

    pub fn is_corner_folded(&self) -> bool {
        self.corner_folded
    }

    pub fn fold_corner(&mut self, folded: bool) {
        self.corner_folded = folded;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::room::Settings;

    /// "BIA screen, LEO camera": who shares what, the oldest first.
    pub fn streams(all: &str) -> Vec<Stream> {
        let one = |(place, one): (usize, &str)| {
            let (code, kind) = one.trim().split_once(' ').unwrap();
            Stream {
                kind: if kind == "screen" {
                    Kind::Screen
                } else {
                    Kind::Camera
                },
                code: code.into(),
                name: code.into(),
                picture: None,
                since: format!("2026-12-29T10:{place:02}:00Z").parse().unwrap(),
                settings: Settings {
                    quality: "1080p".into(),
                    mode: "smooth".into(),
                },
            }
        };
        all.split(',')
            .filter(|one| !one.is_empty())
            .enumerate()
            .map(one)
            .collect()
    }

    pub fn which(one: &str) -> Which {
        Which::from(&streams(one)[0])
    }

    fn all(of: &[Which]) -> String {
        let one = |which: &Which| format!("{} {}", which.code, format!("{:?}", which.kind).to_lowercase());
        of.iter().map(one).collect::<Vec<_>>().join(",")
    }

    #[test]
    fn whoever_shares_the_longest_is_on_the_stage_until_i_pick() {
        let live = streams("BIA screen,LEO camera");
        let mut view = View::default().after(&live);
        assert_eq!(all(view.big()), "BIA screen");
        view.pick(which("LEO camera"));
        assert_eq!(all(view.clone().after(&live).big()), "LEO camera");
        // It ends: back to the one who shares the longest.
        assert_eq!(
            all(view.clone().after(&streams("BIA screen")).big()),
            "BIA screen"
        );
        assert_eq!(view.after(&[]).big(), []);
    }

    #[test]
    fn someone_whose_screen_ends_stays_with_their_camera() {
        let mut view = View::default().after(&streams("BIA screen,LEO screen,LEO camera"));
        view.pick(which("LEO screen"));
        let view = view.after(&streams("BIA screen,LEO camera"));
        assert_eq!(all(view.big()), "LEO camera");
    }

    #[test]
    fn the_camera_beside_a_screen_is_over_it_until_its_folded() {
        let live = streams("BIA screen,BIA camera,LEO screen,LEO camera");
        let mut view = View::default().after(&live);
        assert_eq!(view.corner(&live), Some(which("BIA camera")));
        view.pick(which("BIA camera"));
        assert_eq!(
            view.corner(&live),
            Some(which("BIA screen")),
            "they changed places"
        );
        view.fold_corner(true);
        view.pick(which("BIA screen"));
        assert_eq!(view.corner(&live), None);
        assert_eq!(view.other(&live), Some(which("BIA camera")), "its button knows");
        view.fold_corner(false);
        assert_eq!(view.corner(&live), Some(which("BIA camera")));
        view.fold_corner(true);
        view.pick(which("LEO screen"));
        assert_eq!(
            view.corner(&live),
            Some(which("LEO camera")),
            "it was about the other one's"
        );
        view.show_all(&live);
        assert_eq!(view.corner(&live), None);
    }

    #[test]
    fn the_previews_keep_their_places_and_never_show_whoever_is_on_the_stage() {
        let live = streams("BIA camera,LEO screen,BIA screen,ANA screen");
        let mut view = View::default().after(&live);
        let places =
            |view: &View| -> Vec<String> { view.previews(&live).iter().map(|one| all(one)).collect() };
        assert_eq!(
            places(&view),
            ["LEO screen", "ANA screen"],
            "her screen is over the stage"
        );
        view.pick(which("LEO screen"));
        assert_eq!(places(&view), ["BIA screen,BIA camera", "ANA screen"]);
        view.add(which("BIA screen"));
        assert_eq!(
            places(&view),
            ["BIA camera", "ANA screen"],
            "what's side by side has none"
        );
    }

    #[test]
    fn a_picked_one_is_alone_on_the_stage() {
        let live = streams("BIA screen,LEO camera,ANA screen");
        let mut view = View::default().after(&live);
        view.add(which("LEO camera"));
        view.pick(which("ANA screen"));
        assert_eq!((view.is_many(), all(view.big())), (false, "ANA screen".into()));
    }

    #[test]
    fn two_change_places_and_i_hear_the_same_one() {
        let live = streams("BIA screen,LEO camera,ANA screen");
        let mut view = View::default().after(&live);
        view.show_all(&live);
        view.swap(&which("BIA screen"), &which("ANA screen"), "ME");
        assert_eq!(all(view.big()), "ANA screen,LEO camera,BIA screen");
        assert_eq!(view.main("ME"), Some(&which("BIA screen")));
        view.swap(&which("LEO camera"), &which("ANA screen"), "ME");
        assert_eq!(view.main("ME"), Some(&which("BIA screen")));
        let mut without = view.clone().after(&streams("LEO camera,ANA screen"));
        assert_eq!(
            without.main("ME"),
            Some(&which("LEO camera")),
            "the first, once it ended"
        );
        let back = without.clone().after(&live);
        assert_eq!(back.main("ME"), Some(&which("LEO camera")), "also when it's back");
        without.swap(&which("LEO camera"), &which("BIA screen"), "ME");
        assert_eq!(all(without.big()), "LEO camera,ANA screen", "who isn't there");
        view.show_one("ME");
        assert_eq!(all(view.big()), "BIA screen");
    }

    #[test]
    fn beside_my_own_i_hear_the_first_of_the_others() {
        let live = streams("ME screen,BIA screen,LEO camera");
        let mut view = View::default().after(&live);
        assert_eq!(view.main("ME"), Some(&which("ME screen")), "alone on the stage");
        view.show_all(&live);
        assert_eq!(view.main("ME"), Some(&which("BIA screen")));
        view.swap(&which("BIA screen"), &which("LEO camera"), "ME");
        assert_eq!(view.main("ME"), Some(&which("BIA screen")), "still the same one");
        view.show_one("ME");
        assert_eq!(all(view.big()), "BIA screen", "the one I hear");
    }

    #[test]
    fn one_taken_out_has_its_place_in_the_row_before_it_goes_there() {
        let live = streams("BIA screen,LEO camera,ANA screen,BIA camera,GIL screen");
        let mut view = View::default().after(&live);
        view.show_all(&live);
        let place = |view: &View, one: &str| view.place_in_row(&which(one), &live);
        assert_eq!(place(&view, "ANA screen"), (0, false), "the row is empty");
        view.take_out(&which("ANA screen"));
        assert_eq!(
            place(&view, "LEO camera"),
            (0, false),
            "before Ana, who came later"
        );
        assert_eq!(place(&view, "GIL screen"), (1, false));
        view.take_out(&which("BIA camera"));
        assert_eq!(
            place(&view, "BIA screen"),
            (1, true),
            "with her camera, after Ana"
        );
    }

    #[test]
    fn a_preview_comes_beside_what_is_on_the_stage_and_one_left_is_on_the_stage_again() {
        let live = streams("BIA screen,LEO camera,ANA screen");
        let mut view = View::default().after(&live);
        view.add(which("LEO camera"));
        view.add(which("ANA screen"));
        view.add(which("ANA screen"));
        assert_eq!(all(view.big()), "BIA screen,LEO camera,ANA screen");
        view.take_out(&which("BIA screen"));
        assert!(view.is_many());
        view.take_out(&which("ANA screen"));
        assert_eq!((view.is_many(), all(view.big())), (false, "LEO camera".into()));
    }

    #[test]
    fn every_stream_means_also_the_ones_that_start_until_one_is_taken_out() {
        let mut view = View::default().after(&streams("BIA screen,LEO camera"));
        view.pick(which("LEO camera"));
        view.show_all(&streams("BIA screen,LEO camera"));
        assert_eq!(
            all(view.big()),
            "LEO camera,BIA screen",
            "what I watched is first"
        );
        let more = streams("BIA screen,LEO camera,ANA screen");
        let mut view = view.after(&more);
        assert_eq!(view.big().len(), 3);
        view.take_out(&which("ANA screen"));
        let mut view = view.after(&streams("BIA screen,LEO camera,ANA screen,RAFA screen"));
        assert_eq!(all(view.big()), "LEO camera,BIA screen");
        view.show_one("ME");
        assert_eq!((view.is_many(), all(view.big())), (false, "LEO camera".into()));
    }

    #[test]
    fn every_stream_chosen_again_changes_nothing() {
        let live = streams("BIA screen,LEO camera,ANA screen");
        let mut view = View::default().after(&live);
        view.show_all(&live);
        view.swap(&which("BIA screen"), &which("LEO camera"), "ME");
        let before = view.clone();
        view.show_all(&live);
        assert_eq!(view, before);
    }

    #[test]
    fn side_by_side_stays_while_everyone_stops_and_starts_again() {
        let mut view = View::default().after(&streams("BIA screen"));
        view.show_all(&streams("BIA screen"));
        let view = view.after(&[]);
        assert!(view.is_many() && view.big().is_empty());
        assert_eq!(all(view.after(&streams("LEO camera")).big()), "LEO camera");
    }
}
