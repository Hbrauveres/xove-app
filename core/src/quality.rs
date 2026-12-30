//! Which of a stream's tracks is asked for, and how big. A shared screen may come as two: `screen`, and `screen-low` for
//! whatever is small and for a connection that can't keep up.
use std::{collections::VecDeque, ops::RangeInclusive, time::Duration};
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
/// Where nothing moves, a browser sends the same picture again each second: Chrome's zero-hertz mode and its refresh of a
/// screen, and Firefox's. One that comes about that long after the last is no stop.
const RESENT: RangeInclusive<Duration> = Duration::from_millis(850)..=Duration::from_millis(1250);
/// With no picture for this long, none is on its way. Well over what a browser leaves between two, even with one lost.
const SILENT: Duration = Duration::from_secs(4);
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
    /// It's behind because nothing came, not because it came late.
    silent: bool,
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
        if let Some(usual) = self.usual()
            && is_late(gap, usual)
            && !RESENT.contains(&gap)
        {
            self.still.push_back((at, gap));
        }
        if self.between.len() == USUAL {
            self.between.pop_front();
        }
        self.between.push_back(gap);
        if self.stood(at) > MOST_STILL {
            self.is_behind(at, false);
        }
    }

    /// Between two pictures: one that never comes would never be counted.
    pub fn wait(&mut self, now: Instant) {
        let Some((last, usual)) = self.last.zip(self.usual()) else {
            return;
        };
        let gap = now.saturating_duration_since(last);
        if gap > SILENT && is_late(gap, usual) {
            self.is_behind(now, true);
        }
    }

    fn usual(&self) -> Option<Duration> {
        let count = u32::try_from(self.between.len()).ok()?;
        self.between.iter().sum::<Duration>().checked_div(count)
    }

    /// For how long, of the last moments.
    fn stood(&mut self, at: Instant) -> Duration {
        while self.still.front().is_some_and(|(when, _)| at - *when > WITHIN) {
            self.still.pop_front();
        }
        self.still.iter().map(|(_, gap)| *gap).sum()
    }

    fn is_behind(&mut self, at: Instant, silent: bool) {
        *self = Self {
            until: Some(at + RESTS),
            silent,
            ..Self::default()
        };
    }

    /// The connection is lost: that's why nothing came, and says nothing about the track.
    pub fn cut(&mut self) {
        if self.silent {
            *self = Self::default();
        }
        self.start_over();
    }

    /// Another track, or a new connection: what came before says nothing about it.
    pub fn start_over(&mut self) {
        *self = Self {
            until: self.until,
            silent: self.silent,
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
        freezes.wait(after(3900));
        assert_eq!(freezes.behind_until(after(3900)), None);
        freezes.wait(after(4100));
        assert!(freezes.behind_until(after(4100)).is_some());
        // Tried again, and nothing came of it yet: that isn't another stop.
        freezes.wait(after(40_000));
        assert_eq!(freezes.behind_until(after(40_000)), None);
        // One that sends little is waited for longer.
        let mut slow = Freezes::default();
        let at = play(&mut slow, start, &[2000; 20]);
        slow.wait(at + Duration::from_millis(5900));
        assert_eq!(slow.behind_until(at + Duration::from_millis(5900)), None);
    }

    #[test]
    fn a_page_from_a_browser_that_stops_moving_keeps_the_big_one() {
        // As fast as it moves, then one picture a second, each a little early or late. It's looked at all the time.
        for moving in [17, 33, 200] {
            let (mut freezes, mut at) = (Freezes::default(), Instant::now());
            let still = [1035, 1000, 960, 1080, 1010, 900, 1150, 1000].repeat(5);
            for gap in vec![moving; 60].into_iter().chain(still) {
                for look in (100..gap).step_by(100) {
                    freezes.wait(at + Duration::from_millis(look));
                }
                at += Duration::from_millis(gap);
                freezes.picture(at);
                assert_eq!(freezes.behind_until(at), None, "{moving} ms, then {gap}");
            }
            // It moves again, and then freezes.
            at = play(&mut freezes, at + Duration::from_millis(17), &[17; 60]);
            at = play(&mut freezes, at + Duration::from_millis(17), &[17, 600, 17, 600]);
            assert!(freezes.behind_until(at).is_some());
        }
    }

    #[test]
    fn a_lost_connection_is_no_stop() {
        let (mut freezes, start) = (Freezes::default(), Instant::now());
        let at = play(&mut freezes, start, &[33; 60]);
        // It takes a while to be sure that it's lost.
        let later = at + Duration::from_secs(5);
        freezes.wait(later);
        assert!(freezes.behind_until(later).is_some());
        freezes.cut();
        assert_eq!(freezes.behind_until(later), None);
        let back = later + Duration::from_secs(10);
        freezes.wait(back);
        freezes.picture(back);
        freezes.picture(back + Duration::from_millis(33));
        assert_eq!(freezes.behind_until(back + Duration::from_millis(33)), None);
        // Too much freezing before it was lost still counts.
        let mut gaps = vec![17; 60];
        gaps.extend([600, 17, 600]);
        let at = play(&mut freezes, back + Duration::from_millis(50), &gaps);
        freezes.cut();
        assert!(freezes.behind_until(at).is_some());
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
