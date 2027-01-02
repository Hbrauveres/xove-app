//! A logo in squares that says something, and how far a wait is: what moves, worked out with the time and the progress
//! alone. It needs no graphics card, so any small program of ours can show it. `waits_of!` gives it to a window that has
//! `Waits` and `Scene`.
use crate::{
    ambilight::Picture,
    scene::{
        bar::{self, Counts},
        built::{Act, Built},
        faces::{self, Face, RESTS, Says, Stands, TURNS},
    },
};
use std::f64::consts::PI;

/// The logo comes in this many seconds.
const COMES: f64 = 0.6;
/// After a while with nothing drawn it goes on from where it was, instead of jumping.
const LONGEST_STEP: f64 = 0.05;
/// How quickly what's shown follows the real progress, and how far back that has to go to be another wait.
const FOLLOWS: f64 = 7.0;
const BEGUN_AGAIN: f64 = 0.2;
/// The bar is as good as full.
const FULL: f64 = 0.985;

/// What the logo is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Face(Face),
    /// The progress makes it, or takes it away.
    Act(Act),
}

/// What the window wants shown.
#[derive(Clone, Copy, Debug)]
pub struct Waited {
    pub mark: Mark,
    /// Xovê Stage's, which has no red of its own.
    pub plain: bool,
    /// An update's arrows turn.
    pub works: bool,
    /// What the bar counts, and how much of it is done, from 0 to 1. None: there's no bar.
    pub counts: Option<Counts>,
    pub part: f64,
    /// How wide the logo and the bar are, in the screen's points.
    pub logo: f64,
    pub bar: f64,
    /// Windows shows no animations.
    pub still: bool,
}

/// The pictures that are new.
#[derive(Default)]
pub struct WaitDrawn {
    pub logo: Option<Picture>,
    pub bar: Option<Picture>,
    pub number: Option<Picture>,
    /// It asks for another frame.
    pub moves: bool,
    /// All of the bar is lit.
    pub full: bool,
    pub percent: u32,
}

/// Where it all is.
#[derive(Default)]
pub struct Waiting {
    /// The logo that shows, and whose.
    mark: Option<(Mark, bool)>,
    came: f64,
    turn: f64,
    built: Option<Built>,
    /// As much of the progress as shows, while there's a bar.
    shown: Option<f64>,
    last: Option<f64>,
    /// What each picture was drawn from.
    logo_of: Option<(u32, f64, f64)>,
    bar_of: Option<(i32, u32, f64)>,
    number_of: Option<(u32, u32)>,
}

impl Waiting {
    /// Goes on to this time, in seconds from any moment.
    pub fn step(&mut self, now: f64, wanted: &Waited) -> WaitDrawn {
        let by = self.last.replace(now).map_or(0.0, |last| now - last);
        let by = by.clamp(0.0, LONGEST_STEP);
        let point = faces::face_point(wanted.logo);
        if self.mark.replace((wanted.mark, wanted.plain)) != Some((wanted.mark, wanted.plain)) {
            (self.came, self.turn) = (0.0, RESTS);
            (self.built, self.logo_of) = (None, None);
        }
        self.came = if wanted.still {
            1.0
        } else {
            (self.came + by / COMES).min(1.0)
        };
        // At rest they go on to their own place. Both are the same, so it's never more than half a turn away.
        let left = (RESTS - self.turn).rem_euclid(PI);
        let rests = if wanted.works && !wanted.still {
            self.turn += by * TURNS;
            false
        } else if wanted.still || left <= by * TURNS || PI - left < 0.001 {
            self.turn = RESTS;
            true
        } else {
            self.turn += by * TURNS;
            false
        };
        // The logo goes with what the bar showed until now.
        let before = self.shown;
        self.follow(by, wanted);
        let shown = self.shown.unwrap_or_default();
        let shown = before
            .filter(|_| !wanted.still)
            .map_or(shown, |before| before.min(shown));

        let mut new = WaitDrawn {
            moves: !wanted.still && (self.came < 1.0 || !rests || wanted.counts.is_some()),
            logo: self.logo(now, shown, point, wanted),
            ..WaitDrawn::default()
        };
        if let (Some(counts), Some(shown)) = (wanted.counts, self.shown) {
            new.full = wanted.part >= 1.0 && shown > FULL;
            let part = if new.full { 1.0 } else { shown };
            let columns = (wanted.bar / f64::from(point)) as i32;
            let of = (columns, point, part);
            if self.bar_of.replace(of) != Some(of) || !wanted.still {
                let says = Says {
                    face: Face::Xove,
                    plain: wanted.plain,
                };
                new.bar = Some(bar::bar(columns, point, part, now, wanted.still, (counts, says)));
            }
            new.percent = if shown > 0.99 {
                100
            } else {
                (shown * 100.0).round() as u32
            };
            // In squares a point smaller than the logo's.
            let of = (new.percent, (point - 1).max(2));
            if self.number_of.replace(of) != Some(of) {
                new.number = Some(bar::number(of.0, of.1));
            }
        } else {
            (self.bar_of, self.number_of) = (None, None);
        }
        new
    }

    /// What shows goes after the real progress. One that's done when it's first seen is full from the start.
    fn follow(&mut self, by: f64, wanted: &Waited) {
        let part = wanted.part.clamp(0.0, 1.0);
        self.shown = wanted.counts.map(|_| match self.shown {
            _ if wanted.still => part,
            None if part >= 1.0 => 1.0,
            None => 0.0,
            Some(shown) => {
                let from = if part < shown - BEGUN_AGAIN { 0.0 } else { shown };
                from + (part - from) * (by * FOLLOWS).min(1.0)
            }
        });
    }

    /// The logo, when it isn't as it was.
    fn logo(&mut self, now: f64, shown: f64, point: u32, wanted: &Waited) -> Option<Picture> {
        match wanted.mark {
            Mark::Face(face) => {
                let of = (point, self.came, self.turn);
                if self.logo_of.replace(of) == Some(of) {
                    return None;
                }
                let says = Says {
                    face,
                    plain: wanted.plain,
                };
                Some(faces::face(says, point, Stands::came(self.came, self.turn)))
            }
            Mark::Act(act) => {
                // Another wait begins with another logo.
                let of = (point, shown, f64::from(u8::from(wanted.still)));
                let last = self.logo_of.replace(of);
                if last.is_some_and(|(_, last, _)| shown < last - 0.05) {
                    self.built = None;
                }
                if wanted.still && last == Some(of) {
                    return None;
                }
                let built = self.built.get_or_insert_with(|| Built::new(act, wanted.plain));
                Some(built.draw(shown, now, wanted.still, point))
            }
        }
    }
}

/// Gives a window with `Waits` and `Scene` its logo that says something, its bar and its lines: this crate's own, or the
/// app's.
#[macro_export]
macro_rules! waits_of {
    ($window:expr) => {{
        use slint::{ComponentHandle as _, Global as _};
        let (waiting, lines) = (
            std::rc::Rc::new(std::cell::RefCell::new($crate::Waiting::default())),
            std::rc::Rc::new(std::cell::RefCell::new((
                $crate::Lines::new($crate::WAITING),
                $crate::Lines::new($crate::LEAVING),
            ))),
        );
        let waits = Waits::get($window);
        let begins = waiting.clone();
        waits.on_begins(move || {
            begins.take();
        });
        let weak = $window.as_weak();
        waits.on_step(move |now| {
            let Some(window) = weak.upgrade() else { return };
            let (waits, still) = (Waits::get(&window), Scene::get(&window).get_still());
            let wanted = $crate::Waited {
                mark: match waits.get_says() {
                    MarkSays::Nothing => $crate::Mark::Face($crate::Face::Xove),
                    MarkSays::Update => $crate::Mark::Face($crate::Face::Update),
                    MarkSays::Done => $crate::Mark::Face($crate::Face::Done),
                    MarkSays::Asks => $crate::Mark::Face($crate::Face::Asks),
                    MarkSays::Failed => $crate::Mark::Face($crate::Face::Failed),
                    MarkSays::Builds => $crate::Mark::Act($crate::Act::Builds),
                    MarkSays::Dust => $crate::Mark::Act($crate::Act::Dust),
                },
                plain: waits.get_plain(),
                works: waits.get_works(),
                counts: match waits.get_counts() {
                    WaitCounts::Nothing => None,
                    WaitCounts::Update => Some($crate::Counts::Update),
                    WaitCounts::Install => Some($crate::Counts::Install),
                    WaitCounts::Uninstall => Some($crate::Counts::Uninstall),
                },
                part: f64::from(waits.get_part()),
                logo: f64::from(waits.get_logo_points()),
                bar: f64::from(waits.get_bar_points()),
                still,
            };
            let new = waiting.borrow_mut().step(now as f64 / 1000.0, &wanted);
            if let Some(logo) = new.logo {
                waits.set_logo(slint::Image::from_rgba8_premultiplied(logo));
            }
            if let Some(bar) = new.bar {
                waits.set_bar(slint::Image::from_rgba8_premultiplied(bar));
            }
            if let Some(number) = new.number {
                waits.set_number(slint::Image::from_rgba8_premultiplied(number));
            }
            waits.set_percent(new.percent as i32);
            waits.set_full(new.full);
            waits.set_moves(new.moves);
        });
        let weak = $window.as_weak();
        waits.on_says_next(move |first| {
            let Some(window) = weak.upgrade() else { return };
            let waits = Waits::get(&window);
            let mut lines = lines.borrow_mut();
            let lines = if waits.get_counts() == WaitCounts::Uninstall {
                &mut lines.1
            } else {
                &mut lines.0
            };
            let line = if first { lines.begin() } else { lines.another() };
            waits.set_line(line.into());
            waits.set_line_stays(lines.stays().as_millis() as i64);
        });
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn wanted(face: Face) -> Waited {
        Waited {
            mark: Mark::Face(face),
            plain: false,
            works: false,
            counts: None,
            part: 0.0,
            logo: 104.0,
            bar: 304.0,
            still: false,
        }
    }

    fn updates(part: f64) -> Waited {
        Waited {
            works: true,
            counts: Some(Counts::Update),
            part,
            ..wanted(Face::Update)
        }
    }

    /// From one moment to another, as often as a screen draws. The last answer, and how many frames had a new logo.
    fn run(waiting: &mut Waiting, from: &mut f64, seconds: f64, wanted: &Waited) -> (WaitDrawn, usize) {
        let (mut last, mut logos) = (WaitDrawn::default(), 0);
        for _ in 0..(seconds * 60.0).round() as u32 {
            *from += FRAME;
            last = waiting.step(*from, wanted);
            logos += usize::from(last.logo.is_some());
        }
        (last, logos)
    }

    #[test]
    fn a_logo_comes_in_six_tenths_of_a_second_and_then_asks_for_nothing() {
        for face in [Face::Update, Face::Done, Face::Asks, Face::Failed] {
            let (mut waiting, mut now) = (Waiting::default(), 0.0);
            waiting.step(now, &wanted(face));
            assert!(run(&mut waiting, &mut now, 0.5, &wanted(face)).0.moves);
            assert!(
                !run(&mut waiting, &mut now, 0.15, &wanted(face)).0.moves,
                "{face:?}"
            );
            let (last, logos) = run(&mut waiting, &mut now, 2.0, &wanted(face));
            assert!(!last.moves && logos == 0, "a still one isn't drawn again");
        }
    }

    #[test]
    fn with_no_moves_its_there_at_once() {
        let still = Waited {
            still: true,
            ..wanted(Face::Failed)
        };
        let new = Waiting::default().step(0.0, &still);
        let whole = faces::face(
            Says {
                face: Face::Failed,
                plain: false,
            },
            4,
            Stands::WHOLE,
        );
        assert_eq!(new.logo.unwrap().as_bytes(), whole.as_bytes());
        assert!(!new.moves);
        let bar = Waited {
            still: true,
            ..updates(0.4)
        };
        let mut waiting = Waiting::default();
        let new = waiting.step(0.0, &bar);
        assert!(new.bar.is_some() && new.percent == 40 && !new.moves);
        let again = waiting.step(1.0, &bar);
        assert!(again.bar.is_none() && again.logo.is_none() && again.number.is_none());
    }

    #[test]
    fn the_arrows_turn_while_it_works_and_stop_at_their_own_place() {
        let (mut waiting, mut now) = (Waiting::default(), 0.0);
        let rest = wanted(Face::Update);
        run(&mut waiting, &mut now, 1.0, &rest);
        assert_eq!(waiting.turn, RESTS);
        run(&mut waiting, &mut now, 0.5, &updates(0.0));
        let turned = waiting.turn;
        assert!((turned - RESTS - 0.5 * TURNS).abs() < 0.1);
        // On the way it was going, and never back. Half a turn at most, as both arrows are the same.
        let mut last = turned;
        for _ in 0..80 {
            now += FRAME;
            waiting.step(now, &rest);
            assert!(waiting.turn >= last || waiting.turn == RESTS);
            last = waiting.turn;
        }
        assert_eq!(waiting.turn, RESTS);
        assert!(!waiting.step(now, &rest).moves);
    }

    #[test]
    fn from_too_old_to_updating_the_logo_stays() {
        let (mut waiting, mut now) = (Waiting::default(), 0.0);
        run(&mut waiting, &mut now, 1.0, &wanted(Face::Update));
        waiting.step(now, &updates(0.0));
        assert_eq!(waiting.came, 1.0);
        waiting.step(now, &wanted(Face::Failed));
        assert_eq!(waiting.came, 0.0, "but another one comes again");
    }

    #[test]
    fn the_bar_goes_after_the_progress_and_is_full_at_the_end() {
        let (mut waiting, mut now) = (Waiting::default(), 0.0);
        assert_eq!(waiting.step(now, &updates(0.0)).percent, 0);
        let mut last = 0;
        for step in 1..=100 {
            let (new, _) = run(&mut waiting, &mut now, 0.05, &updates(f64::from(step) / 100.0));
            assert!(
                new.percent >= last && new.percent <= step,
                "{} {step}",
                new.percent
            );
            last = new.percent;
        }
        let (new, _) = run(&mut waiting, &mut now, 0.6, &updates(1.0));
        assert!(new.full && new.percent == 100);
        // Tried again after it failed, it's from the start.
        waiting.step(now, &wanted(Face::Failed));
        assert_eq!(waiting.step(now, &updates(0.0)).percent, 0);
    }

    #[test]
    fn done_when_its_first_seen_its_already_full() {
        let new = Waiting::default().step(0.0, &updates(1.0));
        assert!(new.full && new.percent == 100);
    }

    #[test]
    fn its_squares_are_whole_points_at_every_size() {
        for (logo, bar, [square, small]) in [
            (104.0, 304.0, [4, 3]),
            (69.33, 202.67, [3, 2]),
            (156.0, 456.0, [6, 5]),
        ] {
            let new = Waiting::default().step(
                0.0,
                &Waited {
                    logo,
                    bar,
                    ..updates(0.5)
                },
            );
            assert_eq!(new.logo.unwrap().width(), 35 * square);
            let bar_ = new.bar.unwrap();
            assert_eq!(bar_.height(), 4 * square);
            assert!(bar_.width() % square == 0 && f64::from(bar_.width()) <= bar);
            assert!(f64::from(bar_.width() + square) > bar);
            assert_eq!(new.number.unwrap().height(), 7 * small);
        }
    }

    #[test]
    fn a_logo_is_built_by_the_progress_and_another_try_begins_again() {
        let builds = |part| Waited {
            mark: Mark::Act(Act::Builds),
            counts: Some(Counts::Install),
            part,
            ..wanted(Face::Xove)
        };
        let solid = |new: WaitDrawn| {
            let logo = new.logo.unwrap();
            logo.as_slice().iter().filter(|point| point.a > 0).count()
        };
        let (mut waiting, mut now) = (Waiting::default(), 0.0);
        let begun = solid(run(&mut waiting, &mut now, 1.0, &builds(0.0)).0);
        let half = solid(run(&mut waiting, &mut now, 3.0, &builds(0.5)).0);
        let whole = solid(run(&mut waiting, &mut now, 3.0, &builds(1.0)).0);
        assert!(begun * 10 < half && half < whole);
        let again = solid(run(&mut waiting, &mut now, 1.0, &builds(0.0)).0);
        assert_eq!(again, begun);
    }
}
