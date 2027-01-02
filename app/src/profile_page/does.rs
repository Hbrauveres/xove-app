//! What someone did on Xovê, for their page. The API says it only to who may see it. With nothing to show, or no answer,
//! the page is as it is without it, and doesn't say why.
use super::*;
use crate::{Achievements, PageAchievement, PageNumber, clock::ahead};
use slint::Model;
use std::{fmt::Write, time::Instant};
use xove_core::statistics::{self, Achievement, Statistics, What};

/// How long what moves in it waits for the page's wave, which would hide it.
const WAVE: Duration = Duration::from_millis(420);

pub(super) struct Did {
    opened: Instant,
    statistics: Option<Statistics>,
    /// The order they had when they came: what's earned while the page is open lights where it is.
    order: Vec<What>,
    /// It may still come. The next page thinks what was so for the last one, so that the comments rarely move.
    may: bool,
}

impl Default for Did {
    fn default() -> Self {
        Self {
            opened: Instant::now(),
            statistics: None,
            order: Vec::new(),
            may: true,
        }
    }
}

impl Did {
    /// Another page.
    fn begins(&mut self) {
        *self = Self {
            may: self.may,
            ..Self::default()
        };
    }

    fn came(&mut self, mut new: Statistics) {
        if self.statistics.is_none() {
            statistics::earned_first(&mut new.achievements);
            self.order = new.achievements.iter().map(|one| one.what).collect();
        }
        let place = |one: &Achievement| self.order.iter().position(|what| *what == one.what);
        new.achievements
            .sort_by_key(|one| place(one).unwrap_or(usize::MAX));
        self.statistics = Some(new);
        self.may = true;
    }
}

impl Desk {
    pub(super) fn counts(&self, window: &AppWindow) {
        let page = ProfilePage::get(window);
        page.set_achievements(rows());
        page.set_closest(rows());
        page.set_does_runs(rows());
        page.on_short(|number| statistics::short(number.max(0).unsigned_abs().into()).into());
        Achievements::get(window).on_frame(|part| frame(part).into());
    }

    /// Another page comes: nothing of the last one's is there.
    pub(super) fn forget_what_they_did(&self) {
        self.0.did.borrow_mut().begins();
        self.page(|_, page| {
            page.set_does_moves(false);
            made_here(&page.get_does_runs()).clear();
        });
        self.draw_what_they_did();
    }

    pub(super) fn ask_what_they_did(&self) {
        let Some(code) = self.whose() else { return };
        let turn = self.0.counted.get().wrapping_add(1);
        self.0.counted.set(turn);
        let (api, asked) = (self.0.api.clone(), code.clone());
        let asking = self.0.work.spawn(async move { api.statistics(&asked).await });
        let here = self.clone();
        let answer = async move {
            let answer = asking.await.unwrap_or(Err(Problem::NotReached));
            if turn != here.0.counted.get() || here.whose().as_ref() != Some(&code) {
                return;
            }
            {
                let mut did = here.0.did.borrow_mut();
                match answer {
                    Ok(Some(new)) => did.came(new),
                    Ok(None) => {
                        did.statistics = None;
                        did.may = false;
                    }
                    // What's there is still good enough to read.
                    Err(_) if did.statistics.is_some() => {}
                    Err(_) => did.may = false,
                }
            }
            here.page(|_, page| page.set_does_moves(true));
            here.draw_what_they_did();
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    pub(super) fn draw_what_they_did(&self) {
        let did = self.0.did.borrow();
        self.page(|window, page| {
            page.set_may_do(did.may);
            let Some(now) = &did.statistics else {
                page.set_does(false);
                return;
            };
            let count = |count: u64| i32::try_from(count).unwrap_or(i32::MAX);
            let time = |seconds: u64| {
                let (count_of, unit) = statistics::time(seconds);
                PageNumber {
                    count: count(count_of),
                    unit: unit.into(),
                }
            };
            let many = |many: u64| PageNumber {
                count: count(many),
                unit: SharedString::default(),
            };
            page.set_streamed(time(now.streamed_seconds));
            page.set_watched(time(now.watched_seconds));
            page.set_streams(many(now.streams));
            page.set_messages(many(now.messages));
            let all: Vec<_> = now.achievements.iter().map(shown).collect();
            page.set_earned(count(all.iter().filter(|one| one.earned).count() as u64));
            arrange(made_here(&page.get_achievements()), all, |one| &one.name);
            let near = statistics::closest(&now.achievements);
            let near = near.into_iter().map(shown).collect();
            arrange(made_here(&page.get_closest()), near, |one| &one.name);
            if !page.get_does() {
                let wave = if rooms::is_plain(window) {
                    Duration::ZERO
                } else {
                    WAVE.saturating_sub(did.opened.elapsed())
                };
                page.set_does_later(wave.as_secs_f32());
                if page.get_does_runs().row_count() == 0 {
                    made_here(&page.get_does_runs()).push(0);
                }
                page.set_does(true);
            }
        });
    }
}

fn shown(one: &Achievement) -> PageAchievement {
    let (name, rule) = one.what.says();
    let place = What::ALL.iter().position(|what| *what == one.what);
    let part = one.part();
    PageAchievement {
        what: place.unwrap_or_default() as i32,
        name: name.into(),
        rule: rule.into(),
        earned: one.earned_at.is_some(),
        earned_on: one.earned_on(ahead()).unwrap_or_default().into(),
        // What either happened or didn't has nothing to count.
        progress: if one.earned_at.is_none() && one.goal > 1 {
            one.progress().into()
        } else {
            SharedString::default()
        },
        part: part.unwrap_or_default(),
    }
}

/// An achievement's frame, on a grid of 80: clockwise from its small gap at the foot, as far as this much of it.
fn frame(part: f32) -> String {
    const CURVE: f32 = 13.0;
    const TURN: f32 = CURVE * std::f32::consts::FRAC_PI_2;
    /// Each side: where it starts, where it goes, and how long it is. A curve follows each but the last.
    const SIDES: [([f32; 2], [f32; 2], f32); 5] = [
        ([46.0, 77.0], [-1.0, 0.0], 30.0),
        ([3.0, 64.0], [0.0, -1.0], 48.0),
        ([16.0, 3.0], [1.0, 0.0], 48.0),
        ([77.0, 16.0], [0.0, 1.0], 48.0),
        ([64.0, 77.0], [-1.0, 0.0], 6.0),
    ];
    let whole: f32 = SIDES.iter().map(|side| side.2).sum::<f32>() + 4.0 * TURN;
    let mut left = part.clamp(0.0, 1.0) * whole;
    let mut lines = "M46 77".to_owned();
    for (at, ([x, y], [right, down], long)) in SIDES.into_iter().enumerate() {
        let goes = left.min(long);
        let end = [x + right * goes, y + down * goes];
        let _ = write!(lines, "L{:.2} {:.2}", end[0], end[1]);
        left -= goes;
        if left <= 0.0 || at == SIDES.len() - 1 {
            break;
        }
        // It always turns to the right.
        let angle = (left / TURN).min(1.0) * std::f32::consts::FRAC_PI_2;
        let (along, aside) = (CURVE * angle.sin(), CURVE * (1.0 - angle.cos()));
        let (x, y) = (
            end[0] + right * along - down * aside,
            end[1] + down * along + right * aside,
        );
        let _ = write!(lines, "A{CURVE} {CURVE} 0 0 1 {x:.2} {y:.2}");
        left -= TURN;
        if left <= 0.0 {
            break;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_fills_clockwise_from_its_gap_to_its_gap() {
        assert!(frame(1.0).ends_with("L58.00 77.00"), "{}", frame(1.0));
        assert_eq!(frame(0.05).matches('A').count(), 0);
        for (part, ends) in [(0.25, "L3.00 "), (0.5, " 3.00"), (0.75, "L77.00 ")] {
            let lines = frame(part);
            let last = &lines[lines.rfind(['L', 'A']).unwrap()..];
            assert!(last.contains(ends), "{part}: {lines}");
        }
    }

    #[test]
    fn what_is_earned_while_it_shows_keeps_its_place() {
        let of = |what, earned: bool| Achievement {
            what,
            goal: 10,
            have: 5,
            earned_at: earned.then(|| Timestamp::from_second(1_800_000_000).unwrap()),
        };
        let said = |host: bool| Statistics {
            achievements: vec![
                of(What::NightOwl, false),
                of(What::Host, host),
                of(What::Regular, true),
            ],
            ..Statistics::default()
        };
        let order = |did: &Did| -> Vec<_> {
            let all = &did.statistics.as_ref().unwrap().achievements;
            all.iter().map(|one| one.what).collect()
        };
        let mut did = Did::default();
        did.came(said(false));
        assert_eq!(order(&did), [What::Regular, What::NightOwl, What::Host]);
        did.came(said(true));
        assert_eq!(order(&did), [What::Regular, What::NightOwl, What::Host]);
        did.begins();
        did.came(said(true));
        assert_eq!(
            order(&did),
            [What::Host, What::Regular, What::NightOwl],
            "another page"
        );
    }
}
