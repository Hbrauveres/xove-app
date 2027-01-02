//! The funny line under a wait's bar, as games have. They're only for waits: every other text says what happens, and no
//! line may sound like something is happening to the PC. A screen reader never says them.
use std::{
    hash::{BuildHasher, RandomState},
    time::Duration,
};

/// How long one stays, and less when its reply is next. What takes them from one to the other comes on top of it.
const STAYS: Duration = Duration::from_millis(2800);
const REPLIED: Duration = Duration::from_millis(1900);

/// One line, or one with its reply, which comes right after it in the same place.
type Joke = &'static [&'static str];

/// While Xovê is installed or updated.
pub const WAITING: &[Joke] = &[
    &["Teaching the pixels to stand in line"],
    &["Asking if everyone can see the screen"],
    &["Checking the microphone", "It was muted"],
    &["Pretending not to see your tabs"],
    &["Saving you a seat on the sofa"],
    &["Blaming the ping"],
    &["Looking for a lost pixel", "Found it"],
    &["Waiting for “just one more match”"],
    &["Convincing Windows this is a good idea"],
    &["Finding the camera’s good side"],
    &["Counting the pixels", "Lost count"],
    &["Making popcorn"],
    &["Untangling the cables"],
    &["Telling the red eye to take a break"],
];
/// While it's uninstalled.
pub const LEAVING: &[Joke] = &[
    &["Packing up the pixels"],
    &["Giving your seat back"],
    &["Rolling up the cables"],
    &["Letting the red eye sleep"],
];

/// In an order of chance. None comes again until all were shown, in one wait or in more of them.
pub struct Lines {
    /// Each line, and whether it's a reply.
    all: Vec<(&'static str, bool)>,
    at: usize,
}

impl Lines {
    pub fn new(of: &[Joke]) -> Self {
        let chance = RandomState::new();
        Self::in_order(of, |joke| chance.hash_one(joke))
    }

    fn in_order(of: &[Joke], chance: impl Fn(usize) -> u64) -> Self {
        let mut order: Vec<usize> = (0..of.len()).collect();
        order.sort_by_key(|joke| chance(*joke));
        let all: Vec<_> = order
            .into_iter()
            .flat_map(|joke| of[joke].iter().enumerate())
            .map(|(place, line)| (*line, place > 0))
            .collect();
        // The first one is next.
        let at = all.len() - 1;
        Self { all, at }
    }

    /// The first line of a wait, which is never a reply.
    pub fn begin(&mut self) -> &'static str {
        self.at = self.after();
        while self.all[self.at].1 {
            self.at = self.after();
        }
        self.all[self.at].0
    }

    pub fn another(&mut self) -> &'static str {
        self.at = self.after();
        self.all[self.at].0
    }

    /// How long this one stays.
    pub fn stays(&self) -> Duration {
        if self.all[self.after()].1 { REPLIED } else { STAYS }
    }

    fn after(&self) -> usize {
        (self.at + 1) % self.all.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Another order for each number.
    fn lines(order: u64) -> Lines {
        Lines::in_order(WAITING, |joke| {
            ((joke as u64 + 1) * (order + 3)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        })
    }

    #[test]
    fn none_comes_twice_until_all_were_shown() {
        for order in 0..50 {
            let mut lines = lines(order);
            let many: usize = WAITING.iter().map(|joke| joke.len()).sum();
            let first = lines.begin();
            let all: HashSet<_> = [first]
                .into_iter()
                .chain((1..many).map(|_| lines.another()))
                .collect();
            assert_eq!(all.len(), many);
            assert_eq!(lines.another(), first, "and then from the start");
        }
    }

    #[test]
    fn a_reply_comes_right_after_its_line_and_sooner() {
        for order in 0..50 {
            let mut lines = lines(order);
            let mut last = (lines.begin(), lines.stays());
            for _ in 0..40 {
                let now = (lines.another(), lines.stays());
                let joke = WAITING.iter().find(|joke| joke.contains(&last.0)).unwrap();
                let replied = joke.len() == 2 && joke[0] == last.0;
                assert_eq!(replied, joke.get(1) == Some(&now.0), "{} {}", last.0, now.0);
                assert_eq!(last.1, if replied { REPLIED } else { STAYS });
                last = now;
            }
        }
    }

    #[test]
    fn a_wait_never_begins_on_a_reply() {
        for order in 0..50 {
            let mut lines = lines(order);
            for shown in 0..40 {
                let first = lines.begin();
                assert!(WAITING.iter().any(|joke| joke[0] == first));
                (0..shown % 4).for_each(|_| _ = lines.another());
            }
        }
    }

    #[test]
    fn leaving_has_its_own() {
        let mut lines = Lines::new(LEAVING);
        let first = lines.begin();
        assert!(LEAVING.iter().any(|joke| joke[0] == first));
        assert!(WAITING.iter().flat_map(|joke| *joke).all(|line| *line != first));
    }

    #[test]
    fn each_order_is_another_one() {
        let first: HashSet<_> = (0..50).map(|order| lines(order).begin()).collect();
        assert!(first.len() > 5);
    }
}
