//! Where each of my rooms goes on Home: which of its three parts, and its place there. The page only turns these places
//! into pixels, and moves the cards to them.
use crate::ambilight::Picture;
use std::{collections::HashMap, time::Duration};

/// Live now: someone streams in it. Around: it has people, and nobody is live. Offline: it's empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Live,
    Around,
    Offline,
}

/// Its row in its part, its place in that row, and how many share the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub part: Part,
    pub row: usize,
    pub column: usize,
    pub columns: usize,
    /// Its place among all of them, from the top of the page.
    pub order: usize,
}

/// Every room's spot, in the rooms' own order, and how many rows each part has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub spots: Vec<Spot>,
    pub live: usize,
    pub around: usize,
    pub offline: usize,
    /// The live cards have one row with one or two in it, so their pictures can be taller.
    pub tall: bool,
}

/// Three share a row at most, and nobody is left alone under others.
fn live_rows(many: usize) -> Vec<usize> {
    match many {
        0 => vec![],
        1..=3 => vec![many],
        4 => vec![2, 2],
        _ => {
            let mut rows = live_rows(many - 3);
            rows.insert(0, 3);
            rows
        }
    }
}

/// Where rooms with this many people go, and whether someone is live in each.
pub fn plan(rooms: impl IntoIterator<Item = (u32, bool)>) -> Plan {
    let part = |(people, live)| match (people, live) {
        (_, true) => Part::Live,
        (0, false) => Part::Offline,
        _ => Part::Around,
    };
    let parts: Vec<_> = rooms.into_iter().map(part).collect();
    let many = |part| parts.iter().filter(|one| **one == part).count();
    let live = live_rows(many(Part::Live));
    let mut before = [0; 3];
    let spots = parts.iter().map(|part| {
        let at = before[*part as usize];
        before[*part as usize] += 1;
        let (row, column, columns) = match part {
            Part::Live => in_row(&live, at),
            Part::Around => (at, 0, 1),
            Part::Offline => (at / 2, at % 2, 2),
        };
        let above = match part {
            Part::Live => 0,
            Part::Around => many(Part::Live),
            Part::Offline => many(Part::Live) + many(Part::Around),
        };
        Spot {
            part: *part,
            row,
            column,
            columns,
            order: above + at,
        }
    });
    Plan {
        spots: spots.collect(),
        around: many(Part::Around),
        offline: many(Part::Offline).div_ceil(2),
        tall: live.len() == 1 && live[0] < 3,
        live: live.len(),
    }
}

/// As many faces as a card shows (`Sizes.home-faces`).
pub const FACES: usize = 5;
/// And as many streams (`Sizes.home-streams`).
pub const HOME_STREAMS: usize = 4;

/// A card is in its new place after this long, and only then does its room go live there.
pub const MOVED: Duration = Duration::from_millis(680);
/// And this long after that, the ring and the picture behind it are done.
pub const WENT_LIVE: Duration = Duration::from_millis(1800);

/// Who's live in a room, as far as is known: an older API says only that someone is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub live: bool,
    pub streams: Vec<String>,
}

/// What to do with the rooms as they are now.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The room where someone goes live, and which of its streams is the new one, when it was live already.
    pub starts: Option<(String, Option<usize>)>,
    /// While someone's turn goes on in a room that was live already: where their stream is now, if it's still there.
    pub playing: Option<Option<usize>>,
    /// These stay as they were: their turn is still to come.
    pub held: Vec<String>,
}

/// Rooms go live one at a time, so each is seen. Everything else is shown at once.
#[derive(Debug, Default)]
pub struct Turns {
    shown: HashMap<String, Seen>,
    busy: bool,
    /// The stream whose turn it is, and its room.
    playing: Option<(String, String)>,
}

impl Turns {
    /// `at_once`: nothing is played, as when Xovê comes back after a while without news.
    pub fn take(&mut self, rooms: Vec<(String, Seen)>, at_once: bool) -> Taken {
        self.shown
            .retain(|code, _| rooms.iter().any(|(room, _)| room == code));
        let mut taken = Taken::default();
        for (code, now) in rooms {
            // A room seen for the first time is just as it is.
            let new = self.shown.get(&code).filter(|_| !at_once).and_then(|was| {
                let first = now.live && !was.live;
                let known = was.live && !was.streams.is_empty();
                let more = || {
                    now.streams
                        .iter()
                        .position(|stream| !was.streams.contains(stream))
                };
                if first {
                    Some(None)
                } else {
                    more().filter(|_| known).map(Some)
                }
            });
            if new.is_some() && self.busy {
                taken.held.push(code);
                continue;
            }
            if let Some(stream) = new {
                self.busy = true;
                self.playing = stream.map(|at| (code.clone(), now.streams[at].clone()));
                taken.starts = Some((code.clone(), stream));
            }
            self.shown.insert(code, now);
        }
        if let (Some((room, stream)), None) = (&self.playing, &taken.starts) {
            let streams = self.shown.get(room).map(|seen| &seen.streams);
            taken.playing = Some(streams.and_then(|streams| streams.iter().position(|one| one == stream)));
        }
        taken
    }

    /// What was played is over, and the next one can come.
    pub fn done(&mut self) {
        self.busy = false;
        self.playing = None;
    }
}

fn in_row(rows: &[usize], mut at: usize) -> (usize, usize, usize) {
    for (row, columns) in rows.iter().enumerate() {
        if at < *columns {
            return (row, at, *columns);
        }
        at -= columns;
    }
    (rows.len(), 0, 1)
}

/// A picture without its colours, for a room with nobody in it.
pub fn without_colour(picture: &Picture) -> Picture {
    let mut picture = picture.clone();
    for point in picture.make_mut_slice() {
        let [r, g, b] = [point.r, point.g, point.b].map(f32::from);
        let grey = (0.2126 * r + 0.7152 * g + 0.0722 * b).round() as u8;
        (point.r, point.g, point.b) = (grey, grey, grey);
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Rgba8Pixel;

    #[test]
    fn live_rooms_always_fill_their_rows() {
        for (many, rows) in [
            (0, vec![]),
            (1, vec![1]),
            (2, vec![2]),
            (3, vec![3]),
            (4, vec![2, 2]),
            (5, vec![3, 2]),
            (6, vec![3, 3]),
            (7, vec![3, 2, 2]),
            (8, vec![3, 3, 2]),
        ] {
            assert_eq!(live_rows(many), rows, "{many}");
            let plan = plan(vec![(1, true); many]);
            assert_eq!((plan.live, plan.tall), (rows.len(), (1..3).contains(&many)));
            for (row, columns) in rows.iter().enumerate() {
                let there: Vec<_> = plan.spots.iter().filter(|spot| spot.row == row).collect();
                let places: Vec<_> = there.iter().map(|spot| spot.column).collect();
                assert_eq!(places, (0..*columns).collect::<Vec<_>>());
                assert!(there.iter().all(|spot| spot.columns == *columns));
            }
        }
    }

    #[test]
    fn a_room_goes_to_the_part_that_says_what_happens_in_it() {
        let plan = plan([
            (0, false),
            (2, false),
            (3, true),
            (0, false),
            (1, false),
            (0, false),
        ]);
        let spots: Vec<_> = plan
            .spots
            .iter()
            .map(|spot| (spot.part, spot.row, spot.column))
            .collect();
        assert_eq!(
            spots,
            [
                (Part::Offline, 0, 0),
                (Part::Around, 0, 0),
                (Part::Live, 0, 0),
                (Part::Offline, 0, 1),
                (Part::Around, 1, 0),
                (Part::Offline, 1, 0),
            ]
        );
        assert_eq!((plan.live, plan.around, plan.offline), (1, 2, 2));
    }

    fn seen(code: &str, live: bool, streams: &[&str]) -> (String, Seen) {
        let streams = streams.iter().map(ToString::to_string).collect();
        (code.into(), Seen { live, streams })
    }

    #[test]
    fn two_rooms_go_live_one_after_the_other() {
        let mut turns = Turns::default();
        let quiet = || vec![seen("A", false, &[]), seen("B", false, &[])];
        let both = || vec![seen("A", true, &[]), seen("B", true, &[])];
        assert_eq!(turns.take(quiet(), false), Taken::default());
        let first = turns.take(both(), false);
        assert_eq!(first.starts, Some(("A".into(), None)));
        assert_eq!(first.held, ["B"]);
        // News in the middle of it changes nothing.
        let between = turns.take(both(), false);
        assert_eq!((between.starts, between.held), (None, vec!["B".into()]));
        turns.done();
        let second = turns.take(both(), false);
        assert_eq!((second.starts, second.held), (Some(("B".into(), None)), vec![]));
        turns.done();
        assert_eq!(turns.take(both(), false), Taken::default());
        // Leaving is shown at once.
        assert_eq!(turns.take(quiet(), false), Taken::default());
    }

    #[test]
    fn one_more_stream_in_a_live_room_says_which_one() {
        let mut turns = Turns::default();
        turns.take(vec![seen("A", true, &[])], false);
        let known = vec![seen("A", true, &["Bia"])];
        assert_eq!(
            turns.take(known, false).starts,
            None,
            "I went in: they were live before"
        );
        let more = vec![seen("A", true, &["Leo", "Bia"])];
        assert_eq!(turns.take(more, false).starts, Some(("A".into(), Some(0))));
        let mut place = |streams: &[&str]| turns.take(vec![seen("A", true, streams)], false).playing;
        assert_eq!(
            place(&["Bia", "Leo"]),
            Some(Some(1)),
            "it's followed to its new place"
        );
        assert_eq!(place(&["Leo"]), Some(Some(0)));
        assert_eq!(place(&[]), Some(None), "it stopped");
        turns.done();
        assert_eq!(turns.take(vec![seen("A", true, &[])], false).playing, None);
    }

    #[test]
    fn what_was_live_before_i_looked_plays_nothing() {
        let mut turns = Turns::default();
        let live = |code| vec![seen(code, true, &[])];
        assert_eq!(turns.take(live("A"), false), Taken::default());
        turns.take(vec![seen("A", false, &[])], false);
        assert_eq!(turns.take(live("A"), true), Taken::default(), "at once");
    }

    #[test]
    fn someone_live_counts_before_the_number_of_people_arrives() {
        assert_eq!(plan([(0, true)]).spots[0].part, Part::Live);
    }

    #[test]
    fn a_picture_loses_its_colours_and_keeps_its_shape() {
        let mut picture = Picture::new(2, 1);
        picture.make_mut_slice().copy_from_slice(&[
            Rgba8Pixel {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            Rgba8Pixel {
                r: 40,
                g: 40,
                b: 40,
                a: 128,
            },
        ]);
        let grey = without_colour(&picture);
        let point = |grey, a| Rgba8Pixel {
            r: grey,
            g: grey,
            b: grey,
            a,
        };
        assert_eq!(grey.as_slice(), [point(54, 255), point(40, 128)]);
    }
}
