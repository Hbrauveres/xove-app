//! Where each of my rooms goes on Home: which of its three parts, and its place there. The page only turns these places
//! into pixels, and moves the cards to them.
use crate::ambilight::Picture;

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
        Spot {
            part: *part,
            row,
            column,
            columns,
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
