//! Which of a stream's tracks is asked for, and how big. A shared screen may come as two: `screen`, and `screen-low` for
//! whatever is small and for a connection that can't keep up.
use std::{collections::VecDeque, time::Duration};
use tokio::time::Instant;

/// The name a sharer gives the small one of a screen's two tracks.
pub const SMALL_TRACK: &str = "screen-low";

/// What I chose for the stage, only for me.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// The best that the connection keeps up with.
    #[default]
    Auto,
    P1080,
    P720,
}

impl Quality {
    fn most(self) -> [u32; 2] {
        match self {
            Self::Auto | Self::P1080 => [1920, 1080],
            Self::P720 => [1280, 720],
        }
    }
}

/// What's asked of the video server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The small one of two tracks. Of one track, only `size` counts.
    pub small: bool,
    /// The server sends the smallest version of it that's at least this big.
    pub size: [u32; 2],
}

/// `shown` is its size on the screen, in the screen's own points. `behind`: the big track doesn't arrive whole.
pub fn ask(big: bool, shown: [u32; 2], quality: Quality, behind: bool) -> Ask {
    let small = !big || quality == Quality::P720 || (quality == Quality::Auto && behind);
    let most = if small {
        Quality::P720.most()
    } else {
        quality.most()
    };
    Ask {
        small,
        size: [shown[0].clamp(1, most[0]), shown[1].clamp(1, most[1])],
    }
}

/// How long the picture may stand still, and within how much time.
const MOST_STILL: Duration = Duration::from_secs(1);
const WITHIN: Duration = Duration::from_secs(6);
/// How long the small track plays before the big one is tried again.
const RESTS: Duration = Duration::from_secs(30);
/// Pictures counted for how often they usually come.
const USUAL: usize = 30;

/// Follows the big track's pictures, and says when too many are late. A screen where nothing moves sends few: a picture
/// is late only against how often the ones before it came.
#[derive(Debug, Default)]
pub struct Freezes {
    last: Option<Instant>,
    between: VecDeque<Duration>,
    still: VecDeque<(Instant, Duration)>,
    until: Option<Instant>,
}

/// As WebRTC counts it.
fn is_late(gap: Duration, usual: Duration) -> bool {
    gap > (usual * 3).max(usual + Duration::from_millis(150))
}

impl Freezes {
    pub fn picture(&mut self, at: Instant) {
        let Some(gap) = self
            .last
            .replace(at)
            .map(|last| at.saturating_duration_since(last))
        else {
            return;
        };
        if let Some(usual) = self.usual() {
            if is_late(gap, usual) {
                self.still.push_back((at, gap));
            }
        }
        if self.between.len() == USUAL {
            self.between.pop_front();
        }
        self.between.push_back(gap);
        self.count(at, Duration::ZERO);
    }

    /// Between two pictures: one that never comes would never be counted.
    pub fn wait(&mut self, now: Instant) {
        let Some((last, usual)) = self.last.zip(self.usual()) else {
            return;
        };
        let gap = now.saturating_duration_since(last);
        if is_late(gap, usual) {
            self.count(now, gap);
        }
    }

    fn usual(&self) -> Option<Duration> {
        let count = u32::try_from(self.between.len()).ok()?;
        self.between.iter().sum::<Duration>().checked_div(count)
    }

    /// `more`: it stands still since then, and still does.
    fn count(&mut self, at: Instant, more: Duration) {
        while self.still.front().is_some_and(|(when, _)| at - *when > WITHIN) {
            self.still.pop_front();
        }
        if self.still.iter().map(|(_, gap)| *gap).sum::<Duration>() + more > MOST_STILL {
            *self = Self {
                until: Some(at + RESTS),
                ..Self::default()
            };
        }
    }

    /// Another track, or a new connection: what came before says nothing about it.
    pub fn start_over(&mut self) {
        *self = Self {
            until: self.until,
            ..Self::default()
        };
    }

    /// The small track plays until then.
    pub fn behind_until(&self, now: Instant) -> Option<Instant> {
        self.until.filter(|until| now < *until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures this many milliseconds apart, from a moment on. The last one's moment.
    fn play(freezes: &mut Freezes, from: Instant, gaps: &[u64]) -> Instant {
        let mut at = from;
        freezes.picture(at);
        for gap in gaps {
            at += Duration::from_millis(*gap);
            freezes.picture(at);
        }
        at
    }

    #[test]
    fn the_stage_asks_for_the_big_track_and_everything_small_for_the_small_one() {
        let stage = ask(true, [1536, 864], Quality::Auto, false);
        assert_eq!((stage.small, stage.size), (false, [1536, 864]));
        let preview = ask(false, [192, 108], Quality::P1080, false);
        assert_eq!((preview.small, preview.size), (true, [192, 108]));
        assert_eq!(ask(true, [3840, 2160], Quality::Auto, false).size, [1920, 1080]);
        assert_eq!(ask(true, [0, 0], Quality::Auto, false).size, [1, 1]);
    }

    #[test]
    fn what_i_choose_is_what_i_get_and_only_auto_follows_the_connection() {
        assert!(ask(true, [1920, 1080], Quality::P720, false).small);
        assert!(!ask(true, [1920, 1080], Quality::P1080, true).small);
        assert!(ask(true, [1920, 1080], Quality::Auto, true).small);
    }

    #[test]
    fn more_than_a_second_still_within_six_goes_to_the_small_one_for_half_a_minute() {
        let (mut freezes, start) = (Freezes::default(), Instant::now());
        let mut gaps = vec![17; 60];
        gaps.push(600);
        let at = play(&mut freezes, start, &gaps);
        assert_eq!(freezes.behind_until(at), None, "one short stop");
        gaps = vec![17; 60];
        gaps.push(600);
        let at = play(&mut freezes, at + Duration::from_millis(17), &gaps);
        let until = at + Duration::from_secs(30);
        assert_eq!(freezes.behind_until(at), Some(until));
        assert_eq!(freezes.behind_until(until), None);
    }

    #[test]
    fn one_that_stops_for_good_is_counted_without_another_picture() {
        let (mut freezes, start) = (Freezes::default(), Instant::now());
        let at = play(&mut freezes, start, &[33; 60]);
        let after = |millis| at + Duration::from_millis(millis);
        freezes.wait(after(900));
        assert_eq!(freezes.behind_until(after(900)), None);
        freezes.wait(after(1100));
        assert!(freezes.behind_until(after(1100)).is_some());
        // Tried again, and nothing came of it yet: that isn't another stop.
        freezes.wait(after(40_000));
        assert_eq!(freezes.behind_until(after(40_000)), None);
        // One that sends little is waited for longer.
        let mut slow = Freezes::default();
        let at = play(&mut slow, start, &[1000; 20]);
        slow.wait(at + Duration::from_millis(2900));
        assert_eq!(slow.behind_until(at + Duration::from_millis(2900)), None);
    }

    #[test]
    fn stops_far_apart_are_not_counted_together() {
        let (mut freezes, mut at) = (Freezes::default(), Instant::now());
        for _ in 0..4 {
            let mut gaps = vec![17; 400];
            gaps.push(600);
            at = play(&mut freezes, at + Duration::from_millis(17), &gaps);
        }
        assert_eq!(freezes.behind_until(at), None);
    }

    #[test]
    fn a_screen_where_little_moves_is_not_late() {
        let (mut freezes, start) = (Freezes::default(), Instant::now());
        let at = play(&mut freezes, start, &[1000; 20]);
        assert_eq!(freezes.behind_until(at), None);
    }

    #[test]
    fn the_wait_goes_on_when_the_track_changes() {
        let (mut freezes, start) = (Freezes::default(), Instant::now());
        let mut gaps = vec![17; 60];
        gaps.push(1500);
        let at = play(&mut freezes, start, &gaps);
        freezes.start_over();
        assert!(freezes.behind_until(at).is_some());
        // The long gap between two tracks isn't a stop.
        freezes.picture(at + Duration::from_secs(40));
        freezes.picture(at + Duration::from_secs(40) + Duration::from_millis(17));
        assert!(freezes.behind_until(at + Duration::from_secs(41)).is_none());
    }
}
