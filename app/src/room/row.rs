//! How a row of small streams is laid out: as many as show, and a pile for the others at each end that needs one. The
//! room's row and any other one ask here.
use crate::{RowAsk, RowLaid};

/// A small one is as tall as this part of its width.
const SHAPE: f32 = 9.0 / 16.0;

/// Whether the one in this place is in the mask: the first is 1, the next is 2, then 4.
fn has(mask: i32, place: usize) -> bool {
    mask.checked_shr(place as u32).is_some_and(|rest| rest & 1 == 1)
}

pub fn mask(all: impl Iterator<Item = bool>) -> i32 {
    all.take(31)
        .enumerate()
        .fold(0, |mask, (place, is)| mask | i32::from(is) << place)
}

/// The pile takes its room from those beside it, so between two piles they are narrower. They're always as tall: as one
/// between a pile and a half would be.
pub fn lay(ask: &RowAsk) -> RowLaid {
    let [count, most] = [ask.count, ask.most.max(1)].map(|many| usize::try_from(many).unwrap_or(0));
    let shows = usize::try_from(ask.shows).ok();
    let new = shows.filter(|_| ask.adds);
    let places = count + usize::from(new.is_some());
    // Which of the streams is in a place of the row, if that isn't the one that opens.
    let stream = |place: usize| match new {
        Some(new) if place == new => None,
        Some(new) if place > new => Some(place - 1),
        _ => Some(place),
    };
    let behind = |place: usize| {
        let is = stream(place).is_some_and(|one| one < count && has(ask.doubles, one));
        if is { ask.behind } else { 0.0 }
    };
    if places <= most {
        let gaps = ask.gap * places.saturating_sub(1) as f32;
        let wide = places as f32 * ask.one + gaps + (0..places).map(behind).sum::<f32>();
        return RowLaid {
            fits: true,
            at: 0,
            before: 0,
            after: 0,
            next: ask.count,
            before_goes: false,
            after_goes: false,
            one: ask.one,
            least: ask.one,
            tall: ask.one * SHAPE,
            wide,
            see_x: 0.0,
            see: wide,
            goes: 0.0,
            picture: ask.one,
        };
    }
    let mut at = usize::try_from(ask.at).unwrap_or(0);
    if let Some(shows) = shows {
        at = at.clamp((shows + 1).saturating_sub(most), shows);
    }
    let at = at.min(places - most);
    let after = places - most - at;
    let pile = ask.pile + 2.0 * ask.peek + ask.gap;
    let gaps = ask.gap * (most - 1) as f32;
    let one = |piles: f32, behinds: f32| ((ask.wide - piles * pile - gaps - behinds) / most as f32).max(0.0);
    let behinds: f32 = (at..at + most).map(behind).sum();
    let piles = f32::from(u8::from(at > 0) + u8::from(after > 0));
    let wide = one(piles, behinds);
    let any = |mut places: std::ops::Range<usize>| {
        places.any(|place| stream(place).is_some_and(|one| has(ask.goes, one)))
    };
    RowLaid {
        fits: false,
        at: at as i32,
        before: at as i32,
        after: after as i32,
        next: stream(at + most).unwrap_or(count) as i32,
        before_goes: any(0..at),
        after_goes: any(at + most..places),
        one: wide,
        least: one(2.0, 0.0),
        tall: one(1.5, 0.0) * SHAPE,
        wide: ask.wide,
        see_x: if at > 0 { pile } else { 0.0 },
        see: most as f32 * wide + gaps + behinds,
        goes: (0..at).map(|place| wide + ask.gap + behind(place)).sum(),
        picture: one(1.0, 0.0),
    }
}

/// Where the picture of this stream is in the row, or that of the pile it waits in: left, top, width and height.
pub fn place(ask: &RowAsk, stream: usize) -> [f32; 4] {
    let laid = lay(ask);
    let [first, most] = [laid.at, ask.most].map(|place| usize::try_from(place).unwrap_or(0));
    if !laid.fits && stream < first {
        return [2.0 * ask.peek, 0.0, ask.pile, laid.tall];
    }
    if !laid.fits && stream >= first + most {
        let left = laid.wide - ask.pile - 2.0 * ask.peek;
        return [left, 0.0, ask.pile, laid.tall];
    }
    let before = (first..stream).map(|one| {
        let behind = if has(ask.doubles, one) { ask.behind } else { 0.0 };
        laid.one + ask.gap + behind
    });
    [laid.see_x + before.sum::<f32>(), 0.0, laid.one, laid.tall]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drawing's own numbers, at 1920 × 1080.
    fn drawn(count: i32, at: i32) -> RowAsk {
        RowAsk {
            count,
            most: 5,
            at,
            one: 177.0,
            wide: 937.0,
            gap: 13.0,
            pile: 46.0,
            peek: 6.0,
            behind: 6.0,
            doubles: 0,
            goes: 0,
            shows: -1,
            adds: false,
        }
    }

    fn near(one: f32, other: f32) -> bool {
        (one - other).abs() < 0.01
    }

    #[test]
    fn up_to_five_there_is_no_pile_and_each_is_as_big_as_ever() {
        for count in 0..=5 {
            let laid = lay(&drawn(count, 3));
            assert!(laid.fits && laid.at == 0 && (laid.before, laid.after) == (0, 0));
            assert_eq!(laid.one, 177.0);
            let wide = (count * 177 + (count - 1).max(0) * 13) as f32;
            assert_eq!((laid.wide, laid.see), (wide, wide), "{count}");
        }
    }

    #[test]
    fn each_end_has_a_pile_only_with_someone_to_wait_there_and_the_row_is_always_full() {
        for count in [6, 7, 9, 20] {
            for at in -1..=count {
                let ask = drawn(count, at);
                let laid = lay(&ask);
                assert_eq!(laid.before + laid.after + 5, count);
                assert_eq!(laid.at, at.clamp(0, count - 5));
                let piles = [laid.before, laid.after].map(|many| if many > 0 { 71.0 } else { 0.0 });
                assert!(near(laid.see_x, piles[0]));
                assert!(near(laid.see + piles[0] + piles[1], 937.0), "{count} at {at}");
                assert!(near(laid.goes, laid.at as f32 * (laid.one + 13.0)));
            }
        }
        // As drawn: 162.8 at an end, 148.6 between two piles, and always 87.6 tall.
        let sizes = |at| lay(&drawn(9, at));
        assert!(near(sizes(0).one, 162.8) && near(sizes(4).one, 162.8) && near(sizes(2).one, 148.6));
        assert!([0, 1, 4].iter().all(|at| near(sizes(*at).tall, 87.581_25)));
        assert!([0, 1, 4].iter().all(|at| near(sizes(*at).picture, 162.8)));
        assert!(near(sizes(0).least, 148.6));
    }

    #[test]
    fn one_with_another_behind_takes_its_room_from_all_that_show() {
        let ask = RowAsk {
            doubles: 0b1_0000_0101,
            ..drawn(9, 2)
        };
        let laid = lay(&ask);
        assert!(near(laid.one, 148.6 - 6.0 / 5.0), "only the third one shows");
        assert!(near(laid.see, 937.0 - 2.0 * 71.0));
        assert!(near(laid.goes, 2.0 * (laid.one + 13.0) + 6.0));
    }

    #[test]
    fn a_place_that_opens_shows_with_the_least_movement_and_nobody_is_counted_for_it() {
        let opens = |at, shows| {
            lay(&RowAsk {
                shows,
                adds: true,
                ..drawn(8, at)
            })
        };
        assert_eq!(opens(0, 2).at, 0, "it's there already");
        assert_eq!(opens(0, 7).at, 3);
        assert_eq!(opens(3, 1).at, 1);
        for (at, shows) in [(0, 2), (0, 7), (3, 1), (3, 8)] {
            let laid = opens(at, shows);
            assert_eq!(laid.before + laid.after + 4, 8, "four streams beside it");
            assert_eq!(laid.next, laid.before + 4);
        }
        // Together with one that's there, nothing opens.
        let joins = lay(&RowAsk {
            shows: 6,
            ..drawn(8, 0)
        });
        assert_eq!((joins.at, joins.before, joins.after), (2, 2, 1));
        // Five and the place are more than fit.
        let sixth = lay(&RowAsk {
            shows: 5,
            adds: true,
            ..drawn(5, 0)
        });
        assert!(!sixth.fits && (sixth.before, sixth.after) == (1, 0));
    }

    #[test]
    fn a_pile_says_whether_some_of_it_goes_to_the_stage() {
        let of = |goes| {
            let laid = lay(&RowAsk { goes, ..drawn(9, 2) });
            (laid.before_goes, laid.after_goes)
        };
        assert_eq!(of(0b0_0001_1100), (false, false));
        assert_eq!(of(0b0_0000_0010), (true, false));
        assert_eq!(of(0b1_0000_0000), (false, true));
    }

    #[test]
    fn a_stream_is_in_its_place_or_in_the_pile_it_waits_in() {
        let ask = drawn(9, 2);
        let laid = lay(&ask);
        assert_eq!(place(&ask, 0), [12.0, 0.0, 46.0, laid.tall]);
        assert_eq!(place(&ask, 8), [937.0 - 58.0, 0.0, 46.0, laid.tall]);
        let [left, _, wide, _] = place(&ask, 3);
        assert!(near(left, 71.0 + laid.one + 13.0) && wide == laid.one);
        let few = RowAsk {
            doubles: 1,
            ..drawn(3, 0)
        };
        assert_eq!(place(&few, 1)[0], 177.0 + 13.0 + 6.0);
    }

    #[test]
    fn the_first_is_one_the_next_is_two_and_too_many_are_left_out() {
        assert_eq!(mask([true, false, true].into_iter()), 5);
        assert_eq!(mask(std::iter::repeat_n(true, 40)), i32::MAX);
        assert!(has(5, 2) && !has(5, 1) && !has(-1, 40));
    }
}
