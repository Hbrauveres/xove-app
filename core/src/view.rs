//! What I look at in a room: one stream on the stage, or many side by side, and the previews of the others.
use crate::room::{Code, Kind, Stream};

/// One live stream: whose it is, and which of the two they can share.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Which {
    pub code: Code,
    pub kind: Kind,
}

/// What plays here of a room, as the API is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    /// The one on my stage, that the others see me watch.
    pub main: Which,
    /// The other ones that play side by side with it. These, and what's next, are only counted.
    pub also: Vec<Which>,
    pub full_screen: bool,
    /// It plays in the small picture, over the other programs.
    pub over: bool,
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

/// How many I see big.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sees {
    #[default]
    One,
    /// My multi-view.
    Mine,
    /// Every stream there is, so one that starts comes in too.
    Everyone,
}

/// What the person chose. It's what a step back returns to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Choice {
    sees: Sees,
    stage: Option<Which>,
    /// My multi-view, in its order, with those who aren't live now. Empty: I never chose. Never only one.
    mine: Vec<Which>,
    /// The order of every stream, while I see them all.
    everyone: Vec<Which>,
    /// The one I hear, side by side with others. None: the first.
    main: Option<Which>,
}

/// As far back as it goes.
const STEPS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    now: Choice,
    /// Who is live, the oldest first.
    live: Vec<Which>,
    /// What plays big, in its order.
    big: Vec<Which>,
    /// The small picture over the stage was folded into its button.
    corner_folded: bool,
    past: Vec<Choice>,
    undone: Vec<Choice>,
    /// What the last step back or forward asked for, and what it could show.
    restored: Option<(Choice, Choice)>,
}

/// What a press of the multi-view button would show.
pub struct Next {
    pub big: Vec<Which>,
    /// Nobody is left in the row.
    pub is_all: bool,
}

impl View {
    /// With the multi-view I chose here before. I begin with one stream all the same.
    pub fn with_mine(chosen: Vec<Which>) -> Self {
        let mut mine = Vec::new();
        for which in chosen {
            if !mine.contains(&which) {
                mine.push(which);
            }
        }
        let mut view = Self::default();
        view.now.mine = many_or_none(mine);
        view
    }

    /// My multi-view, to be kept. Empty: I never chose, or chose everyone again.
    pub fn mine(&self) -> &[Which] {
        &self.now.mine
    }

    /// Streams start and end. Whoever has shared for the longest is on the stage when nothing else is.
    #[must_use]
    pub fn after(mut self, streams: &[Stream]) -> Self {
        self.live = streams.iter().map(Which::from).collect();
        self.settle();
        self
    }

    /// What was chosen, as far as there's someone live for it.
    fn settle(&mut self) {
        let (now, live) = (&mut self.now, &self.live);
        let mine: Vec<_> = now
            .mine
            .iter()
            .filter(|one| live.contains(one))
            .cloned()
            .collect();
        if now.sees == Sees::Mine && mine.len() < 2 {
            // One that's left alone is on the stage. The others have their places when they're back.
            now.sees = Sees::One;
            now.stage = mine.first().cloned().or(now.stage.take());
        }
        if now.sees == Sees::Everyone {
            now.everyone.retain(|which| live.contains(which));
            let new: Vec<_> = live
                .iter()
                .filter(|one| !now.everyone.contains(one))
                .cloned()
                .collect();
            now.everyone.extend(new);
        } else {
            now.everyone.clear();
        }
        if now.stage.as_ref().is_none_or(|which| !live.contains(which)) {
            // What they still share stays, before anyone else's.
            let theirs = now.stage.as_ref().map(Which::other);
            let theirs = theirs.filter(|which| live.contains(which));
            now.stage = theirs.or_else(|| live.first().cloned());
        }
        self.big = match now.sees {
            Sees::One => now.stage.iter().cloned().collect(),
            Sees::Mine => mine,
            Sees::Everyone => now.everyone.clone(),
        };
        // Back again, it's as anyone else.
        now.main
            .take_if(|which| now.sees == Sees::One || !self.big.contains(which));
    }

    /// The person changes what's on the stage, or in their multi-view, and can take it back.
    fn step(&mut self, change: impl FnOnce(&mut Choice, &[Which])) {
        let before = self.now.clone();
        change(&mut self.now, &self.big);
        self.settle();
        if self.now != before {
            let after = std::mem::replace(&mut self.now, before);
            let before = self.as_chosen();
            self.now = after;
            self.past.push(before);
            if self.past.len() > STEPS {
                self.past.remove(0);
            }
            self.undone.clear();
        }
    }

    /// Back to before the last step. False: there was nothing to go back to.
    pub fn undo(&mut self) -> bool {
        self.go(true)
    }

    /// The step that was undone, again.
    pub fn redo(&mut self) -> bool {
        self.go(false)
    }

    /// One step back or forward, past those that show nothing with who is live now.
    fn go(&mut self, back: bool) -> bool {
        let (before, whose) = (self.now.clone(), self.stage_of());
        while let Some(chosen) = if back { self.past.pop() } else { self.undone.pop() } {
            let left = self.as_chosen();
            if back {
                self.undone.push(left);
            } else {
                self.past.push(left);
            }
            self.now = chosen.clone();
            self.settle();
            self.restored = Some((chosen, self.now.clone()));
            if self.now != before {
                if self.stage_of() != whose {
                    self.corner_folded = false;
                }
                return true;
            }
        }
        false
    }

    /// What's kept of now. After a step back to someone who isn't live it's still them, for when they are.
    fn as_chosen(&mut self) -> Choice {
        let restored = self.restored.take().filter(|(_, settled)| *settled == self.now);
        restored.map_or_else(|| self.now.clone(), |(chosen, _)| chosen)
    }

    /// Whose stream has the stage.
    fn stage_of(&self) -> Option<Code> {
        self.now.stage.as_ref().map(|which| which.code.clone())
    }

    pub fn is_many(&self) -> bool {
        self.now.sees != Sees::One
    }

    /// The one the others see me watch, and the one I hear. My own has no sound for me: beside others, it's the first
    /// of theirs.
    pub fn main(&self, me: &str) -> Option<&Which> {
        let main = self.now.main.as_ref().filter(|which| which.code != me);
        main.or_else(|| self.big.iter().find(|which| which.code != me))
            .or_else(|| self.big.first())
    }

    /// What plays big, in its order.
    pub fn big(&self) -> &[Which] {
        &self.big
    }

    /// The other thing that the one on the stage shares.
    pub fn other(&self, streams: &[Stream]) -> Option<Which> {
        let stage = self.now.stage.as_ref().filter(|_| !self.is_many())?;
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
            let is_big = if self.is_many() {
                self.big.contains(&which)
            } else {
                self.big.iter().any(|stage| stage.code == which.code)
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

    /// Puts it on the stage, alone. My multi-view stays as it is.
    pub fn pick(&mut self, which: Which) {
        // Mine counts as anyone's here.
        if self.main("").is_some_and(|last| last.code != which.code) {
            self.corner_folded = false;
        }
        self.step(|now, _| (now.sees, now.stage) = (Sees::One, Some(which)));
    }

    /// Two of those side by side change places, and only that: I still hear the same one.
    pub fn swap(&mut self, one: &Which, other: &Which, me: &str) {
        let main = self.main(me).cloned();
        self.step(|now, big| {
            if ![one, other].iter().all(|which| big.contains(which)) {
                return;
            }
            let all = match now.sees {
                Sees::One => return,
                Sees::Mine => &mut now.mine,
                Sees::Everyone => &mut now.everyone,
            };
            let at = |which| all.iter().position(|one| one == which);
            if let (Some(one), Some(other)) = (at(one), at(other)) {
                all.swap(one, other);
                now.main = main;
            }
        });
    }

    /// Into my multi-view, last, and all of it shows. Beside one that isn't in it, those two are a new one.
    pub fn add(&mut self, which: Which) {
        if !self.is_in_row(&which) {
            return;
        }
        self.step(|now, _| {
            if now.sees == Sees::One && now.stage.as_ref().is_none_or(|stage| !now.mine.contains(stage)) {
                now.mine = now.stage.iter().cloned().collect();
            }
            now.shows_mine_with(which);
        });
    }

    /// Dropped on the stage. On one that's alone, it's those two and nobody else, also when they were together with others
    /// before.
    pub fn drop_on(&mut self, which: Which) {
        if !self.is_in_row(&which) {
            return;
        }
        self.step(|now, _| {
            if now.sees == Sees::One {
                now.mine = now.stage.iter().cloned().collect();
            }
            now.shows_mine_with(which);
        });
    }

    fn is_in_row(&self, which: &Which) -> bool {
        self.live.contains(which) && !self.big.contains(which)
    }

    /// Out of my multi-view, which doesn't show now. What's on the stage stays.
    pub fn forget(&mut self, which: &Which) {
        self.step(|now, _| {
            now.mine.retain(|one| one != which);
            now.mine = many_or_none(std::mem::take(&mut now.mine));
        });
    }

    pub fn take_out(&mut self, which: &Which) {
        if !self.is_many() || !self.big.contains(which) {
            return;
        }
        self.step(|now, big| {
            if now.sees == Sees::Everyone {
                now.mine = with_those_away(big, &now.mine);
            }
            now.mine.retain(|one| one != which);
            now.mine = many_or_none(std::mem::take(&mut now.mine));
            let mut left = big.iter().filter(|one| *one != which);
            now.sees = Sees::Mine;
            if let (Some(last), None) = (left.next(), left.next()) {
                (now.sees, now.stage) = (Sees::One, Some(last.clone()));
            }
        });
    }

    /// The multi-view button: mine, or everyone when there aren't two of mine. Pressed again, everyone, and mine is
    /// forgotten.
    pub fn show_many(&mut self) {
        if self.live.len() < 2 || (self.is_many() && self.big.len() == self.live.len()) {
            return;
        }
        let live = self.live.clone();
        self.step(|now, big| {
            let mine = now.mine.iter().filter(|which| live.contains(which)).count();
            if now.sees == Sees::One {
                // I still hear the one I watched.
                now.main = now.stage.clone();
                if mine >= 2 {
                    now.sees = Sees::Mine;
                    return;
                }
            } else {
                now.mine.clear();
            }
            (now.sees, now.everyone) = (Sees::Everyone, big.to_vec());
        });
    }

    /// What that button would show. None: it would change nothing.
    pub fn next(&self) -> Option<Next> {
        let mut after = Self {
            now: self.now.clone(),
            live: self.live.clone(),
            big: self.big.clone(),
            ..Self::default()
        };
        after.show_many();
        (after.now != self.now).then_some(Next {
            is_all: after.big.len() == after.live.len(),
            big: after.big,
        })
    }

    /// Whether adding one puts it beside those I chose before.
    pub fn adds_to_mine(&self) -> bool {
        self.is_many()
            || self
                .now
                .stage
                .as_ref()
                .is_some_and(|stage| self.now.mine.contains(stage))
    }

    /// Back to one: the one I hear.
    pub fn show_one(&mut self, me: &str) {
        let main = self.main(me).cloned();
        if self.is_many() && main.is_some() {
            self.step(|now, _| (now.sees, now.stage) = (Sees::One, main));
        }
    }

    pub fn is_corner_folded(&self) -> bool {
        self.corner_folded
    }

    pub fn fold_corner(&mut self, folded: bool) {
        self.corner_folded = folded;
    }
}

impl Choice {
    fn shows_mine_with(&mut self, which: Which) {
        if self.sees == Sees::One {
            (self.sees, self.main) = (Sees::Mine, self.stage.clone());
        }
        if !self.mine.contains(&which) {
            self.mine.push(which);
        }
    }
}

/// The streams of now, in their order, and those of mine who aren't live, each after the one it was after.
fn with_those_away(live: &[Which], mine: &[Which]) -> Vec<Which> {
    let mut all = live.to_vec();
    for (at, which) in mine.iter().enumerate() {
        if !all.contains(which) {
            let after = mine[..at]
                .last()
                .and_then(|last| all.iter().position(|one| one == last));
            all.insert(after.map_or(0, |last| last + 1), which.clone());
        }
    }
    all
}

/// One alone isn't a multi-view.
fn many_or_none(mine: Vec<Which>) -> Vec<Which> {
    if mine.len() < 2 { Vec::new() } else { mine }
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
        view.show_many();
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
        view.show_many();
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
        view.show_many();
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
        view.show_many();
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
        view.show_many();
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
    fn everyone_asked_for_again_changes_nothing() {
        let live = streams("BIA screen,LEO camera,ANA screen");
        let mut view = View::default().after(&live);
        view.show_many();
        view.swap(&which("BIA screen"), &which("LEO camera"), "ME");
        let before = view.clone();
        view.show_many();
        assert_eq!(view, before);
    }

    #[test]
    fn everyone_stays_everyone_while_they_all_stop_and_start_again() {
        let mut view = View::default().after(&streams("BIA screen,LEO camera"));
        view.show_many();
        let view = view.after(&[]);
        assert!(view.is_many() && view.big().is_empty());
        assert_eq!(all(view.after(&streams("LEO camera")).big()), "LEO camera");
    }

    const FIVE: &str = "BIA screen,LEO screen,RAFA screen,GIL screen,NINA camera";

    /// Bia is alone on the stage, and these are my multi-view.
    fn mine(chosen: &str) -> View {
        let chosen = streams(chosen).iter().map(Which::from).collect();
        View::with_mine(chosen).after(&streams(FIVE))
    }

    #[test]
    fn the_button_goes_back_to_mine_in_its_order_and_then_to_everyone() {
        let mut view = mine("NINA camera,BIA screen,RAFA screen");
        assert_eq!((view.is_many(), all(view.big())), (false, "BIA screen".into()));
        view.show_many();
        assert_eq!(all(view.big()), "NINA camera,BIA screen,RAFA screen");
        assert_eq!(
            view.main("ME"),
            Some(&which("BIA screen")),
            "I hear who I watched"
        );
        view.pick(which("RAFA screen"));
        view.pick(which("GIL screen"));
        view.show_many();
        assert_eq!(
            all(view.big()),
            "NINA camera,BIA screen,RAFA screen",
            "through others too"
        );
        view.show_many();
        assert_eq!(
            all(view.big()),
            "NINA camera,BIA screen,RAFA screen,LEO screen,GIL screen"
        );
        assert_eq!(view.mine(), [], "it's everyone from now on");
        view.show_one("ME");
        view.show_many();
        assert_eq!(view.big().len(), 5);
    }

    #[test]
    fn whoever_stops_has_their_place_when_theyre_back() {
        let view = mine("BIA screen,NINA camera,RAFA screen");
        let mut view = view.after(&streams("BIA screen,LEO screen,RAFA screen"));
        view.show_many();
        assert_eq!(all(view.big()), "BIA screen,RAFA screen");
        // What I do meanwhile doesn't take it.
        view.swap(&which("BIA screen"), &which("RAFA screen"), "ME");
        view.add(which("LEO screen"));
        let view = view.after(&streams(FIVE));
        assert_eq!(all(view.big()), "RAFA screen,NINA camera,BIA screen,LEO screen");
        let view = view.after(&streams("GIL screen,NINA camera"));
        assert_eq!((view.is_many(), all(view.big())), (false, "NINA camera".into()));
        assert_eq!(view.mine().len(), 4, "they may be back");
    }

    #[test]
    fn without_two_of_mine_the_button_shows_everyone_and_mine_is_kept() {
        let view = mine("BIA screen,RAFA screen");
        let mut view = view.after(&streams("BIA screen,LEO screen"));
        view.show_many();
        assert_eq!(all(view.big()), "BIA screen,LEO screen");
        let mut view = view.after(&streams("BIA screen,LEO screen,RAFA screen"));
        assert_eq!(view.big().len(), 3);
        view.show_one("ME");
        view.show_many();
        assert_eq!(all(view.big()), "BIA screen,RAFA screen");
    }

    #[test]
    fn one_taken_out_of_everyone_takes_nobody_away_who_isnt_live() {
        let view = mine("BIA screen,RAFA screen,NINA camera");
        let mut view = view.after(&streams("BIA screen,LEO screen,GIL screen"));
        view.show_many();
        view.take_out(&which("LEO screen"));
        assert_eq!(all(view.big()), "BIA screen,GIL screen");
        assert_eq!(all(view.mine()), "BIA screen,RAFA screen,NINA camera,GIL screen");
        let view = mine("RAFA screen,BIA screen");
        let mut view = view.after(&streams("BIA screen,LEO screen"));
        view.show_many();
        view.take_out(&which("LEO screen"));
        assert_eq!(all(view.big()), "BIA screen");
        assert_eq!(all(view.mine()), "RAFA screen,BIA screen");
    }

    #[test]
    fn a_step_to_someone_whos_away_isnt_lost_and_one_that_shows_nothing_is_passed() {
        let mut view = mine("BIA screen,RAFA screen");
        view.show_many();
        view.pick(which("LEO screen"));
        let mut view = view.after(&streams("BIA screen,LEO screen,GIL screen"));
        assert!(view.undo());
        assert_eq!(all(view.big()), "BIA screen", "Rafa is away");
        assert!(view.redo());
        let mut view = view.after(&streams(FIVE));
        assert!(view.undo());
        assert_eq!(all(view.big()), "BIA screen,RAFA screen");
        // Leo is picked and stops: going back from him shows what's there already.
        let mut view = View::default().after(&streams("BIA screen,GIL screen,LEO screen"));
        view.pick(which("GIL screen"));
        view.pick(which("BIA screen"));
        view.pick(which("LEO screen"));
        let mut view = view.after(&streams("BIA screen,GIL screen"));
        assert_eq!(all(view.big()), "BIA screen");
        assert!(view.undo());
        assert_eq!(all(view.big()), "GIL screen");
    }

    #[test]
    fn a_step_back_to_another_person_shows_both_of_theirs() {
        let mut view = View::default().after(&streams("LEO screen,LEO camera,BIA screen,BIA camera"));
        view.pick(which("BIA screen"));
        view.fold_corner(true);
        view.undo();
        assert!(!view.is_corner_folded());
    }

    #[test]
    fn it_goes_twenty_steps_back() {
        let mut view = mine("");
        for at in 0..30 {
            view.pick(which(["LEO screen", "GIL screen"][at % 2]));
        }
        assert_eq!((0..30).filter(|_| view.undo()).count(), STEPS);
    }

    #[test]
    fn dropped_on_one_thats_alone_its_only_those_two() {
        for (dropped, now) in [
            ("RAFA screen", "BIA screen,RAFA screen"),
            ("LEO screen", "BIA screen,LEO screen"),
        ] {
            let mut view = mine("NINA camera,BIA screen,RAFA screen");
            view.drop_on(which(dropped));
            assert_eq!(all(view.big()), now);
            assert_eq!(all(view.mine()), now, "a new one");
            view.drop_on(which("GIL screen"));
            assert_eq!(
                all(view.big()),
                format!("{now},GIL screen"),
                "on many, it's one more"
            );
            view.undo();
            view.undo();
            assert_eq!(all(view.mine()), "NINA camera,BIA screen,RAFA screen");
            assert_eq!(all(view.big()), "BIA screen");
        }
    }

    #[test]
    fn its_button_adds_to_mine_or_begins_a_new_one_beside_a_stranger() {
        let mut view = mine("BIA screen,RAFA screen");
        assert!(view.adds_to_mine());
        view.add(which("LEO screen"));
        assert_eq!(all(view.big()), "BIA screen,RAFA screen,LEO screen");
        view.pick(which("GIL screen"));
        assert!(!view.adds_to_mine());
        view.add(which("LEO screen"));
        assert_eq!(all(view.big()), "GIL screen,LEO screen");
        view.add(which("LEO screen"));
        view.drop_on(which("GIL screen"));
        assert_eq!(all(view.mine()), "GIL screen,LEO screen", "they're there already");
    }

    #[test]
    fn the_mark_takes_one_out_of_mine_and_the_stage_stays() {
        let mut view = mine("BIA screen,RAFA screen,NINA camera");
        view.forget(&which("RAFA screen"));
        assert_eq!((all(view.big()), view.mine().len()), ("BIA screen".into(), 2));
        view.forget(&which("NINA camera"));
        assert_eq!((all(view.big()), view.mine()), ("BIA screen".into(), &[][..]));
        view.undo();
        assert_eq!(all(view.mine()), "BIA screen,NINA camera");
    }

    #[test]
    fn one_taken_out_is_out_of_mine_too_and_everyone_becomes_mine() {
        let mut view = mine("BIA screen,RAFA screen,NINA camera");
        view.show_many();
        view.take_out(&which("BIA screen"));
        assert_eq!(all(view.mine()), "RAFA screen,NINA camera");
        view.take_out(&which("RAFA screen"));
        assert_eq!((view.is_many(), all(view.big())), (false, "NINA camera".into()));
        assert_eq!(view.mine(), []);
        view.show_many();
        view.take_out(&which("LEO screen"));
        assert_eq!(all(view.mine()), "NINA camera,BIA screen,RAFA screen,GIL screen");
    }

    #[test]
    fn a_new_step_ends_what_could_be_done_again_and_news_are_no_step() {
        let mut view = mine("BIA screen,RAFA screen,NINA camera");
        view.undo();
        view.redo();
        assert_eq!(all(view.big()), "BIA screen", "nothing to go back to");
        view.show_many();
        view.pick(which("RAFA screen"));
        view.pick(which("RAFA screen"));
        let mut view = view
            .after(&streams("BIA screen,LEO screen,RAFA screen"))
            .after(&streams(FIVE));
        view.undo();
        assert_eq!(view.big().len(), 3, "one step, the click");
        view.redo();
        assert_eq!(all(view.big()), "RAFA screen");
        view.undo();
        view.pick(which("LEO screen"));
        view.redo();
        assert_eq!(all(view.big()), "LEO screen");
        // Whoever was there and has stopped isn't.
        let mut view = view.after(&streams("BIA screen,LEO screen,NINA camera"));
        view.undo();
        assert_eq!(all(view.big()), "BIA screen,NINA camera");
    }

    #[test]
    fn what_the_button_says_is_what_it_does() {
        let mut view = mine("NINA camera,BIA screen,RAFA screen");
        for is_all in [false, true] {
            let next = view.next().unwrap();
            assert_eq!((next.is_all, view.past.len()), (is_all, usize::from(is_all)));
            view.show_many();
            assert_eq!(next.big, view.big());
        }
        assert!(view.next().is_none(), "everyone is there");
        let alone = View::default().after(&streams("BIA screen"));
        assert!(alone.next().is_none(), "there's only one");
    }

    #[test]
    fn a_kept_one_that_makes_no_sense_is_none() {
        assert_eq!(View::with_mine(vec![which("BIA screen"); 3]).mine(), []);
        let twice = ["BIA screen", "LEO screen", "BIA screen"].map(which).to_vec();
        assert_eq!(all(View::with_mine(twice).mine()), "BIA screen,LEO screen");
    }

    /// Everything a person can press, in any order, back to the start and forward again. Then with some of them gone.
    #[test]
    fn whatever_is_done_can_be_undone_and_done_again() {
        let five = streams(FIVE);
        let mut dice = 7_u64;
        let mut up_to = move |most: usize| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice % most as u64) as usize
        };
        for _ in 0..2000 {
            let mut view = mine(["", "BIA screen,GIL screen,LEO screen"][up_to(2)]);
            let mut looks = vec![view.now.clone()];
            for _ in 0..12 {
                let one = Which::from(&five[up_to(5)]);
                let other = Which::from(&five[up_to(5)]);
                let is_said = view.next();
                match up_to(8) {
                    0 => view.pick(one),
                    1 => view.add(one),
                    2 => view.drop_on(one),
                    3 => view.forget(&one),
                    4 => view.take_out(&one),
                    5 => view.swap(&one, &other, "ME"),
                    6 => view.show_one("ME"),
                    _ => {
                        view.show_many();
                        let was = looks.last().unwrap();
                        assert_eq!(is_said.is_some(), view.now != *was);
                        assert!(is_said.is_none_or(|next| next.big == view.big()));
                    }
                }
                if view.now != *looks.last().unwrap() {
                    looks.push(view.now.clone());
                }
                assert_ne!(view.mine().len(), 1);
                assert_eq!(view.is_many(), view.big().len() > 1);
                assert!(view.big().iter().all(|which| view.live.contains(which)));
            }
            let last = looks.len() - 1;
            for look in looks[..last].iter().rev() {
                view.undo();
                assert_eq!(view.now, *look);
            }
            for look in &looks[1..] {
                view.redo();
                assert_eq!(view.now, *look);
            }
            // With any of them live, it's still something that can be shown.
            let some: Vec<_> = five.iter().filter(|_| up_to(2) == 0).cloned().collect();
            view = view.after(&some);
            for _ in 0..14 {
                view.undo();
                assert_eq!(view.big().is_empty(), some.is_empty());
                assert!(view.big().iter().all(|which| which.is_live(&some)));
            }
        }
    }
}
