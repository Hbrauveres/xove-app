//! How far something is, in the logo's own squares: a bar of four rows, and the number in digits of 5 by 7.
use super::{
    faces::Says,
    sheet::{BLUE, Colour, RED, Sheet, WHITE, mixed, noise},
};
use crate::ambilight::Picture;

pub const ROWS: i32 = 4;
/// As wide as "100%" from the start, so nothing moves.
pub const NUMBER: [i32; 2] = [23, 7];

const EMPTY: Colour = [46.0, 46.0, 53.0];
/// Its front is this many squares deep, and not a straight line.
const FRONT: f64 = 7.0;
/// The light that goes along it, in squares a second, and how far it is past an end before it comes again.
const PASSES: f64 = 34.0;
const PASSES_AGAIN: f64 = 50.0;

const DIGITS: [[u8; 7]; 11] = [
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
    [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110],
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
    [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011],
];
const PERCENT: usize = 10;

/// What a bar counts, which gives it its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Counts {
    /// Only this one is blue.
    #[default]
    Update,
    Install,
    Uninstall,
}

impl Counts {
    fn colour(self, says: Says) -> Colour {
        match self {
            Self::Update => BLUE,
            Self::Install if says.plain => WHITE,
            Self::Install | Self::Uninstall => RED,
        }
    }
}

/// The bar with this much done, from 0 to 1, at this time in seconds. Its front lights up square by square, and a light
/// passes along it, so a slow moment doesn't look stuck. Without moves there's no such light.
pub fn bar(columns: i32, point: u32, part: f64, now: f64, still: bool, tone: (Counts, Says)) -> Picture {
    let mut sheet = Sheet::new([columns, ROWS], point);
    let full = tone.0.colour(tone.1);
    let front = part * (f64::from(columns) + FRONT + 2.0);
    let passes = (now * PASSES) % (f64::from(columns) + PASSES_AGAIN) - 20.0;
    for column in 0..columns {
        for row in 0..ROWS {
            let (x, y) = (f64::from(column), f64::from(row));
            let past = front - x - noise(x, y) * FRONT;
            let on = (past / 2.0).clamp(0.0, 1.0);
            let new = on * (1.0 - past / 7.0).max(0.0);
            let light = if still {
                0.0
            } else {
                (1.0 - (x - passes - y * 0.6).abs() / 7.0).max(0.0) * 0.45
            };
            let bright = mixed(full, WHITE, (new * 0.85 + light).min(1.0));
            let shade = 0.86 + 0.14 * noise(y + 9.0, x);
            let colour = mixed(EMPTY, bright.map(|part| part * shade), on);
            sheet.put([column, row], colour, 1.0);
        }
    }
    sheet.picture()
}

/// "7%", in the middle of its place.
pub fn number(percent: u32, point: u32) -> Picture {
    let mut sheet = Sheet::new(NUMBER, point);
    let digits = percent.min(100).to_string();
    let signs: Vec<usize> = digits
        .bytes()
        .map(|digit| usize::from(digit - b'0'))
        .chain([PERCENT])
        .collect();
    let wide = signs.len() as i32 * 6 - 1;
    let left = (NUMBER[0] - wide) / 2;
    for (sign, at) in signs.iter().zip(0..) {
        for (lines, row) in DIGITS[*sign].iter().zip(0..) {
            for column in (0..5).filter(|column| lines >> (4 - column) & 1 == 1) {
                sheet.put([left + at * 6 + column, row], WHITE, 0.92);
            }
        }
    }
    sheet.picture()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPDATE: (Counts, Says) = (
        Counts::Update,
        Says {
            face: super::super::faces::Face::Update,
            plain: false,
        },
    );

    fn squares(picture: &Picture, point: u32) -> Vec<Vec<[u8; 4]>> {
        (0..picture.height() / point)
            .map(|row| {
                (0..picture.width() / point)
                    .map(|column| {
                        let at = row * point * picture.width() + column * point;
                        let one = picture.as_slice()[at as usize];
                        [one.r, one.g, one.b, one.a]
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_digits_read_as_they_should() {
        let read = |percent| {
            squares(&number(percent, 2), 2)
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|one| if one[3] > 0 { '#' } else { '.' })
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read(7),
            [
                "......#####.##.........",
                "..........#.##..#......",
                ".........#.....#.......",
                "........#.....#........",
                ".......#.....#.........",
                ".......#....#..##......",
                ".......#.......##......",
            ]
        );
        assert_eq!(
            read(100),
            [
                "..#....###...###..##...",
                ".##...#...#.#...#.##..#",
                "..#...#...#.#...#....#.",
                "..#...#...#.#...#...#..",
                "..#...#...#.#...#..#...",
                "..#...#...#.#...#.#..##",
                ".###...###...###.....##",
            ]
        );
        assert_eq!(read(250), read(100), "never more than all of it");
    }

    #[test]
    fn an_empty_bar_can_be_seen_and_a_full_one_is_all_in_its_colour() {
        let [empty, full] = [0.0, 1.0].map(|part| squares(&bar(76, 2, part, 0.0, true, UPDATE), 2));
        assert!(empty.iter().flatten().all(|one| *one == [46, 46, 53, 255]));
        assert!(
            full.iter()
                .flatten()
                .all(|[r, g, b, _]| b > g && g > r && *b > 200)
        );
    }

    #[test]
    fn it_fills_from_the_left_and_never_goes_back() {
        let lit = |part: f64| {
            let all = squares(&bar(76, 2, part, 0.0, true, UPDATE), 2);
            let lit = |column: usize| all.iter().filter(|row| row[column][2] > 100).count();
            (0..76).map(lit).collect::<Vec<_>>()
        };
        let mut last = lit(0.0);
        for step in 1..=50 {
            let now = lit(f64::from(step) / 50.0);
            assert!(now.iter().zip(&last).all(|(now, last)| now >= last));
            last = now;
        }
        let half = lit(0.5);
        assert!(half[..30].iter().all(|many| *many == 4) && half[44..].iter().all(|many| *many == 0));
    }

    #[test]
    fn a_light_passes_along_it_unless_nothing_may_move() {
        let at = |now, still| bar(76, 2, 1.0, now, still, UPDATE);
        assert_ne!(at(1.0, false).as_bytes(), at(1.5, false).as_bytes());
        assert_eq!(at(1.0, true).as_bytes(), at(1.5, true).as_bytes());
    }

    #[test]
    fn only_the_update_is_blue_and_xove_stage_installs_in_white() {
        let colour = |counts, plain| {
            let says = Says {
                plain,
                ..Says::default()
            };
            let [r, g, b, _] = squares(&bar(40, 2, 1.0, 0.0, true, (counts, says)), 2)[0][0];
            if b > r {
                "blue"
            } else if g == r {
                "white"
            } else {
                "red"
            }
        };
        for (counts, plain, is) in [
            (Counts::Update, false, "blue"),
            (Counts::Update, true, "blue"),
            (Counts::Install, false, "red"),
            (Counts::Install, true, "white"),
            (Counts::Uninstall, false, "red"),
            (Counts::Uninstall, true, "red"),
        ] {
            assert_eq!(colour(counts, plain), is, "{counts:?}");
        }
    }
}
