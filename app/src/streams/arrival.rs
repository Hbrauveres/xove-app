//! How far a stream is on its way from still squares to its picture. Only times and parts: the graphics card draws it.
use std::time::Duration;
use xove_design::Nothing;

/// The cover's colours become the picture's own.
const FINER: f32 = 0.5;
/// The first picture's colours are seen in the squares this long before they start to turn.
const HOLDS: f32 = 0.25;
/// The squares become the picture, and the cloth makes room for one that comes where nothing was.
const CLEARS: f32 = 0.9;
const OPENS: f32 = 0.6;
/// One that plays already comes to another place, on the stage or in the row: as quick as a swap, and it's there just after it grew to its place.
const QUICK: f32 = 0.45;
/// From one stream to another.
const SWAPS: f32 = 0.38;
/// One that ended leaves.
const LEAVES: f32 = 0.38;
/// The dark behind the words follows them this much of the way in a second.
const FOLLOWS: f32 = 9.0;
/// Its light comes on once this much of it is there.
const LIT: f32 = 0.25;

/// What it's like around it now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Around {
    /// I only look into the room.
    pub covered: bool,
    /// The words over it, or none.
    pub words: Option<[f32; 2]>,
    /// There's a picture of it.
    pub seen: bool,
    /// Windows shows no animations.
    pub still: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arrival {
    pub far: f32,
    pub live: f32,
    pub open: f32,
    pub hole: f32,
    pub words: [f32; 2],
    pub swap: Option<f32>,
    /// The swap has a stream on only one of its sides.
    pub nothing: Nothing,
    /// How much of it has gone. None: it's staying.
    pub gone: Option<f32>,
    /// It was seen somewhere else before it came here.
    pub plays: bool,
    has_cover: bool,
    seen_for: f32,
    clears: f32,
    begun: bool,
}

impl Arrival {
    /// `opens`: it comes where the cloth was.
    pub fn waiting(has_cover: bool, opens: bool) -> Self {
        Self {
            far: 1.0,
            live: 0.0,
            open: if opens { 0.0 } else { 1.0 },
            hole: 0.0,
            words: [0.0; 2],
            swap: None,
            nothing: Nothing::Never,
            gone: None,
            plays: false,
            has_cover,
            seen_for: 0.0,
            clears: CLEARS,
            begun: false,
        }
    }

    /// It plays already, somewhere else, and comes here: its own squares, which turn at once.
    pub fn quick() -> Self {
        Self {
            far: 0.0,
            seen_for: HOLDS,
            clears: QUICK,
            plays: true,
            ..Self::waiting(true, false)
        }
    }

    /// In the place of another one, which has a picture still.
    pub fn swapping() -> Self {
        Self {
            swap: Some(0.0),
            far: 0.0,
            live: 1.0,
            ..Self::waiting(true, false)
        }
    }

    /// It comes back to the stage from the small picture: in one ripple, over nothing.
    pub fn out_of_nothing() -> Self {
        Self {
            nothing: Nothing::Before,
            ..Self::swapping()
        }
    }

    /// The small picture, once it's back on the stage.
    pub fn into_nothing() -> Self {
        Self {
            nothing: Nothing::After,
            ..Self::swapping()
        }
    }

    /// It ended: its last picture goes.
    pub fn leaving() -> Self {
        Self {
            gone: Some(0.0),
            far: 0.0,
            live: 1.0,
            ..Self::waiting(true, false)
        }
    }

    /// It ended before its first picture: the squares it waits in go.
    pub fn leave(&mut self) {
        self.gone = Some(0.0);
    }

    pub fn has_cover(&mut self, has: bool) {
        self.has_cover = has;
    }

    /// Goes on. Whether it isn't where it will stay.
    pub fn advance(&mut self, by: Duration, around: Around) -> bool {
        let by = by.as_secs_f32();
        let first = !std::mem::replace(&mut self.begun, true);
        let still = around.still;
        if let Some(swap) = &mut self.swap {
            *swap = if still { 1.0 } else { swap.max(0.0) + by / SWAPS };
            return *swap < 1.0;
        }
        if let Some(gone) = &mut self.gone {
            *gone = if still { 1.0 } else { gone.max(0.0) + by / LEAVES };
            return *gone < 1.0;
        }
        let to = around.words.filter(|_| around.covered);
        let along = if still || first {
            1.0
        } else {
            (by * FOLLOWS).min(1.0)
        };
        let hole = if to.is_some() { 1.0 } else { 0.0 };
        self.hole += (hole - self.hole) * along;
        if (hole - self.hole).abs() < 0.003 {
            self.hole = hole;
        }
        let mut follows = self.hole != hole;
        if let Some(to) = to {
            for (side, to) in self.words.iter_mut().zip(to) {
                *side += (to - *side) * along;
                if (to - *side).abs() < 0.5 {
                    *side = to;
                }
                follows |= *side != to;
            }
        }
        if self.open < 1.0 {
            self.open = if still {
                1.0
            } else {
                (self.open + by / OPENS).min(1.0)
            };
        }
        let arrives = around.seen && !around.covered;
        if arrives && still {
            (self.far, self.live) = (0.0, 1.0);
        } else if arrives {
            self.far = (self.far - by / FINER).max(0.0);
            self.seen_for += by;
            let holds = if self.has_cover { HOLDS } else { 0.0 };
            if self.seen_for > holds && self.open > 0.5 {
                self.live = (self.live + by / self.clears).min(1.0);
            }
        }
        !self.is_whole() && (follows || self.open < 1.0 || arrives)
    }

    /// The picture is all there: it doesn't need squares any more.
    pub fn is_whole(&self) -> bool {
        if self.leaves() {
            return false;
        }
        match self.swap {
            Some(swap) => swap >= 1.0,
            None => self.live >= 1.0 && self.hole == 0.0 && self.open >= 1.0,
        }
    }

    /// It isn't staying.
    pub fn leaves(&self) -> bool {
        self.gone.is_some() || self.nothing == Nothing::After
    }

    pub fn is_gone(&self) -> bool {
        let gone = if self.nothing == Nothing::After {
            self.swap
        } else {
            self.gone
        };
        gone.is_some_and(|gone| gone >= 1.0)
    }

    /// There's enough of it for its light. Out of nothing, half of the way.
    pub fn is_lit(&self) -> bool {
        let there = self.nothing != Nothing::Before || self.swap.is_none_or(|swap| swap > 0.5);
        self.live > LIT && there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(10);

    fn goes_on(arrival: &mut Arrival, frames: u32, around: Around) -> bool {
        (0..frames).fold(false, |_, _| arrival.advance(FRAME, around))
    }

    #[test]
    fn covered_it_stays_still_and_never_turns() {
        let mut one = Arrival::waiting(true, false);
        let around = Around {
            covered: true,
            words: Some([300.0, 100.0]),
            seen: true,
            still: false,
        };
        one.advance(FRAME, around);
        assert_eq!((one.hole, one.words), (1.0, [300.0, 100.0]), "there at once");
        assert!(!goes_on(&mut one, 500, around), "nothing moves");
        assert_eq!((one.far, one.live), (1.0, 0.0));
    }

    #[test]
    fn joined_it_waits_for_a_picture_and_then_clears_in_less_than_a_second() {
        let mut one = Arrival::waiting(true, false);
        let waits = Around::default();
        assert!(!goes_on(&mut one, 300, waits));
        assert_eq!(one.live, 0.0);
        let seen = Around { seen: true, ..waits };
        goes_on(&mut one, 24, seen);
        assert!(one.far < 0.6 && one.live == 0.0 && !one.is_lit());
        goes_on(&mut one, 40, seen);
        assert!(one.is_lit() && !one.is_whole());
        goes_on(&mut one, 60, seen);
        assert!(one.is_whole());
    }

    #[test]
    fn without_a_cover_or_movement_theres_nothing_to_wait_for() {
        let seen = Around {
            seen: true,
            ..Around::default()
        };
        let mut dark = Arrival::waiting(false, false);
        goes_on(&mut dark, 5, seen);
        assert!(dark.live > 0.0);
        let mut still = Arrival::waiting(true, true);
        assert!(!still.advance(FRAME, Around { still: true, ..seen }) && still.is_whole());
        let mut swaps = Arrival::swapping();
        assert!(!swaps.advance(FRAME, Around { still: true, ..seen }) && swaps.is_whole());
    }

    #[test]
    fn one_that_plays_already_is_in_squares_at_first_and_whole_in_less_than_half_a_second() {
        let seen = Around {
            seen: true,
            ..Around::default()
        };
        let mut one = Arrival::quick();
        assert!(one.advance(FRAME, seen));
        assert!(one.live > 0.0 && one.live < 0.1 && one.far == 0.0 && one.open == 1.0 && one.plays);
        assert!(goes_on(&mut one, 40, seen) && !one.is_whole());
        goes_on(&mut one, 6, seen);
        assert!(one.is_whole());
        let mut still = Arrival::quick();
        assert!(!still.advance(FRAME, Around { still: true, ..seen }) && still.is_whole());
    }

    #[test]
    fn one_that_ended_is_gone_in_less_than_half_a_second_and_never_whole() {
        let mut one = Arrival::leaving();
        assert!(goes_on(&mut one, 37, Around::default()));
        assert!(!one.is_whole() && !one.is_gone());
        assert!(!goes_on(&mut one, 2, Around::default()));
        assert!(one.is_gone() && !one.is_whole());
    }

    #[test]
    fn back_on_the_stage_the_small_one_is_gone_when_the_big_one_is_whole() {
        let (mut small, mut big) = (Arrival::into_nothing(), Arrival::out_of_nothing());
        assert!(small.leaves() && !big.leaves());
        assert!(!big.is_lit(), "there's nothing of it yet");
        for one in [&mut small, &mut big] {
            assert!(goes_on(one, 37, Around::default()));
            assert!(!one.is_whole() && !one.is_gone());
            assert!(!goes_on(one, 2, Around::default()));
        }
        assert!(small.is_gone() && !small.is_whole());
        assert!(big.is_whole() && !big.is_gone() && big.is_lit());
        let still = Around {
            still: true,
            ..Around::default()
        };
        let (mut small, mut big) = (Arrival::into_nothing(), Arrival::out_of_nothing());
        assert!(!small.advance(FRAME, still) && small.is_gone());
        assert!(!big.advance(FRAME, still) && big.is_whole());
    }

    #[test]
    fn a_swap_takes_less_than_half_a_second_and_the_words_dark_goes_when_i_join() {
        let mut swaps = Arrival::swapping();
        assert!(goes_on(&mut swaps, 37, Around::default()));
        assert!(!goes_on(&mut swaps, 2, Around::default()));
        let mut one = Arrival::waiting(true, false);
        let looks = Around {
            covered: true,
            words: Some([300.0, 100.0]),
            ..Around::default()
        };
        one.advance(FRAME, looks);
        assert!(one.advance(FRAME, Around::default()), "it closes");
        assert!(one.hole > 0.8);
        assert!(!goes_on(&mut one, 100, Around::default()) && one.hole == 0.0);
    }
}
