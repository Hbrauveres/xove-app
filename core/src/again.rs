//! When something that failed is tried again: a little later each time, for as long as it takes, and never at the same
//! instant as everyone else.
use std::time::Duration;

const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(30);

/// A number from 0 to 1, 1 left out.
pub type Chance = fn() -> f64;

/// Not for secrets: it only keeps friends whose server came back from asking all at once.
pub fn chance() -> f64 {
    // Without one they'd come together, which still works.
    getrandom::u32().map_or(0.0, |number| f64::from(number) / (f64::from(u32::MAX) + 1.0))
}

/// How many tries in a row failed.
#[derive(Clone, Debug)]
pub struct Waits {
    tries: u32,
    chance: Chance,
}

impl Waits {
    pub fn new(chance: Chance) -> Self {
        Self { tries: 0, chance }
    }

    /// The same chance, for other waits.
    pub(crate) fn chance(&self) -> Chance {
        self.chance
    }

    /// How long to wait now: 1, 2, 4… seconds, at most 30, and up to half of it less by chance.
    pub fn after_a_failure(&mut self) -> Duration {
        let whole = FIRST.saturating_mul(1 << self.tries.min(5)).min(LONGEST);
        self.tries += 1;
        whole.mul_f64(1.0 - (self.chance)() / 2.0)
    }

    /// It worked, or everything is different now.
    pub fn start_over(&mut self) {
        self.tries = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_wait_is_longer_up_to_half_a_minute_and_it_never_gives_up() {
        let mut waits = Waits::new(|| 0.0);
        let seconds: Vec<_> = (0..8).map(|_| waits.after_a_failure().as_secs()).collect();
        assert_eq!(seconds, [1, 2, 4, 8, 16, 30, 30, 30]);
        for _ in 0..1000 {
            waits.after_a_failure();
        }
        assert_eq!(waits.after_a_failure().as_secs(), 30);
        waits.start_over();
        assert_eq!(waits.after_a_failure().as_secs(), 1);
    }

    #[test]
    fn friends_cut_at_the_same_instant_come_back_at_different_ones() {
        let first = || Waits::new(chance).after_a_failure();
        let all: Vec<_> = (0..20).map(|_| first()).collect();
        assert!(all.iter().all(|wait| (FIRST / 2..=FIRST).contains(wait)));
        assert!(all.iter().any(|wait| *wait != all[0]));
    }
}
