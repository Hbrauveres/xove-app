//! When the strips of "someone is typing" light: by chance, as the keys of someone who writes. Each strip has a clock of
//! its own, so no two go in step and nothing repeats.
use std::{
    hash::{BuildHasher, RandomState},
    ops::RangeInclusive,
};

/// In thousandths of a second.
const FIRST: RangeInclusive<u64> = 1..=500;
const IN_A_BURST: RangeInclusive<u64> = 110..=260;
const RESTS: RangeInclusive<u64> = 450..=1300;
const FADES: RangeInclusive<u64> = 340..=540;
/// How many presses in a burst.
const PRESSES: RangeInclusive<u64> = 1..=3;
/// How bright one is, in hundredths.
const TOP: RangeInclusive<u64> = 88..=100;

/// One press: how bright, how long it fades, and how long until the next one begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub top: f32,
    pub fades: u64,
    pub next: u64,
}

/// The three of them.
#[derive(Clone, Debug)]
pub struct Strikes {
    random: u64,
    /// How many more presses are in the burst of each.
    left: [u64; 3],
}

impl Default for Strikes {
    fn default() -> Self {
        // Another one each time the app runs. Nothing depends on nobody knowing it.
        Self::new(RandomState::new().hash_one(0))
    }
}

impl Strikes {
    /// The same seed lights them in the same way.
    pub fn new(seed: u64) -> Self {
        Self {
            random: seed,
            left: [0; 3],
        }
    }

    fn any(&mut self, among: RangeInclusive<u64>) -> u64 {
        // SplitMix64.
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.random;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        among.start() + mixed % (among.end() - among.start() + 1)
    }

    /// A strip begins: when its first press is.
    pub fn first(&mut self, strip: usize) -> u64 {
        let presses = self.any(PRESSES);
        if let Some(left) = self.left.get_mut(strip) {
            *left = presses;
        }
        self.any(FIRST)
    }

    pub fn strike(&mut self, strip: usize) -> Press {
        let left = self.left.get(strip).map_or(0, |left| left.saturating_sub(1));
        let (left, next) = if left > 0 {
            (left, self.any(IN_A_BURST))
        } else {
            (self.any(PRESSES), self.any(RESTS))
        };
        if let Some(kept) = self.left.get_mut(strip) {
            *kept = left;
        }
        Press {
            top: self.any(TOP) as f32 / 100.0,
            fades: self.any(FADES),
            next,
        }
    }
}

/// Gives a window its chance. `$strikes` is a [`Strikes`].
#[macro_export]
macro_rules! typing_lights {
    ($window:expr, $strikes:expr) => {{
        let strikes = std::rc::Rc::new(std::cell::RefCell::new($strikes));
        let lights = slint::ComponentHandle::global::<TypingLights>($window);
        let first = strikes.clone();
        lights.on_first(move |strip| first.borrow_mut().first(strip.max(0) as usize) as i64);
        lights.on_strike(move |strip| {
            let press = strikes.borrow_mut().strike(strip.max(0) as usize);
            Strike {
                top: press.top,
                fades: press.fades as i64,
                next: press.next as i64,
            }
        });
        lights.set_given(true);
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When each press of a strip begins, and what it is.
    fn run(seed: u64, presses: usize) -> [Vec<(u64, Press)>; 3] {
        let mut strikes = Strikes::new(seed);
        let mut at = [0, 1, 2].map(|strip| strikes.first(strip));
        let mut all = [Vec::new(), Vec::new(), Vec::new()];
        for _ in 0..presses {
            for strip in 0..3 {
                let press = strikes.strike(strip);
                all[strip].push((at[strip], press));
                at[strip] += press.next;
            }
        }
        all
    }

    #[test]
    fn every_time_and_light_stays_in_its_range() {
        for seed in 0..50 {
            for strip in run(seed, 200) {
                assert!(FIRST.contains(&strip[0].0));
                let mut burst = 1;
                for (_, press) in strip {
                    assert!((0.88..=1.0).contains(&press.top) && FADES.contains(&press.fades));
                    if IN_A_BURST.contains(&press.next) {
                        burst += 1;
                    } else {
                        assert!(RESTS.contains(&press.next), "{}", press.next);
                        burst = 1;
                    }
                    assert!(PRESSES.contains(&burst));
                }
            }
        }
    }

    #[test]
    fn no_two_strips_and_no_two_times_are_alike_and_a_seed_repeats_itself() {
        let [one, other, last] = run(7, 50);
        assert!(one != other && other != last && one != last);
        // Nor does any of them go round and round.
        for around in 1..25 {
            assert!((0..25).any(|at| one[at].1.next != one[at + around].1.next));
        }
        assert_ne!(run(7, 50), run(8, 50));
        assert_eq!(run(7, 50), run(7, 50));
        let [mine, yours] = [Strikes::default(), Strikes::default()];
        assert_ne!(mine.random, yours.random);
    }
}
