//! Xovê's logo made and unmade by the progress itself, square by square: installing, its squares fall in pieces of up to
//! four, the lowest first; uninstalling, they come loose from its top right and the wind takes them, in whole squares that
//! stay in the logo's own grid.
use super::{
    faces::{AROUND, Face, RESTS, STEP, Says, square},
    sheet::{Colour, Sheet, WHITE, mixed, noise},
};
use crate::ambilight::Picture;
use std::collections::HashMap;

/// The logo's middle in the picture, in squares from its left and top, and the picture's own size: what falls begins
/// over it, and the wind goes this far. Whoever shows it cuts it at the window's edges.
pub const MIDDLE: [i32; 2] = [75, 50];
pub const SIZE: [i32; 2] = [151, 72];
/// The pieces begin this far over the logo's middle.
const FALLS_FROM: i32 = 33;
/// Squares a second, and how much faster some are.
const FALLS: f64 = 52.0;
const FALLS_MORE: f64 = 16.0;
/// Squares in the trail, and how long the flash of a landing lasts.
const TRAIL: i32 = 8;
const FLASH: f64 = 0.22;
/// The last one is on its way when this much is done, so it's there at the end.
const LAST: f64 = 0.93;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Builds,
    Dust,
}

struct Cell {
    at: [i32; 2],
    colour: Colour,
    solid: f64,
    /// Which piece it falls in.
    piece: usize,
    /// It comes loose when this much is done, and when that was.
    loose_at: f64,
    loose_since: Option<f64>,
}

struct Piece {
    cells: Vec<usize>,
    /// Its lowest row.
    low: i32,
    chance: f64,
    falls_at: f64,
    since: Option<f64>,
}

impl Piece {
    fn speed(&self) -> f64 {
        FALLS + self.chance * FALLS_MORE
    }
}

/// One logo on its way, and how far each of its squares is.
pub struct Built {
    act: Act,
    cells: Vec<Cell>,
    pieces: Vec<Piece>,
}

impl Built {
    pub fn new(act: Act, plain: bool) -> Self {
        let says = Says {
            face: Face::Xove,
            plain,
        };
        let mut cells = Vec::new();
        for row in -AROUND..=AROUND {
            for column in -AROUND..=AROUND {
                let place = [column, row].map(|cell| f64::from(cell) * STEP);
                let Some((colour, solid)) = square(says, place, RESTS, 1.0).filter(|one| one.1 > 0.12) else {
                    continue;
                };
                let chance = chance_of([column, row]);
                let along = 0.5 - f64::from(column - row) / 50.0 + (chance - 0.5) * 0.34;
                cells.push(Cell {
                    at: [column, row],
                    colour,
                    solid,
                    piece: 0,
                    loose_at: 0.03 + LAST * along.clamp(0.0, 1.0),
                    loose_since: None,
                });
            }
        }
        let pieces = match act {
            Act::Builds => pieces_of(&mut cells),
            Act::Dust => Vec::new(),
        };
        Self { act, cells, pieces }
    }

    /// How it is with this much of it done, from 0 to 1, at this time in seconds. Without moves the squares are only
    /// there or not.
    pub fn draw(&mut self, part: f64, now: f64, still: bool, point: u32) -> Picture {
        let mut sheet = Sheet::new(SIZE, point);
        let part = (part + 0.004).min(1.0);
        match self.act {
            Act::Builds => self.falls(&mut sheet, part, now, still),
            Act::Dust => self.blows(&mut sheet, part, now, still),
        }
        sheet.picture()
    }

    fn falls(&mut self, sheet: &mut Sheet, part: f64, now: f64, still: bool) {
        for cell in &self.cells {
            let piece = &mut self.pieces[cell.piece];
            if part < piece.falls_at {
                continue;
            }
            let [column, row] = cell.at;
            if still {
                put(sheet, [column, row], cell.colour, cell.solid, 0.0);
                continue;
            }
            let since = now - *piece.since.get_or_insert(now);
            let way = piece.low + FALLS_FROM + 2;
            let speed = piece.speed();
            let gone = way.min((since * speed).floor() as i32);
            let landed = since - f64::from(way) / speed;
            let piece = &self.pieces[cell.piece];
            let under_another = piece.cells.iter().any(|other| {
                let [beside, over] = self.cells[*other].at;
                beside == column && over < row
            });
            // A short trail over the piece's highest square in each column. Once it lands, the trail runs into it.
            if !under_another {
                let ran = (landed * speed).max(0.0);
                for back in (1..=TRAIL).take_while(|back| f64::from(*back) <= f64::from(TRAIL) - ran) {
                    let fades = (1.0 - f64::from(back) / 9.0).powf(1.6) * (1.0 - ran / f64::from(TRAIL));
                    let at = [column, row - way + gone - back];
                    put(sheet, at, cell.colour, cell.solid * 0.5 * fades, 0.0);
                }
            }
            let flash = if gone < way {
                0.15
            } else {
                (1.0 - landed / FLASH).max(0.0) * 0.8
            };
            put(sheet, [column, row - way + gone], cell.colour, cell.solid, flash);
        }
    }

    fn blows(&mut self, sheet: &mut Sheet, part: f64, now: f64, still: bool) {
        // Where two meet, the brightest shows, and what's still in the logo is over both.
        let mut blown: HashMap<[i32; 2], (Colour, f64, f64)> = HashMap::new();
        for cell in &mut self.cells {
            let [column, row] = cell.at;
            if part < cell.loose_at {
                let soon = if still {
                    0.0
                } else {
                    (1.0 - (cell.loose_at - part) / 0.035).max(0.0)
                };
                put(sheet, cell.at, cell.colour, cell.solid, soon * 0.55);
                continue;
            }
            if still {
                continue;
            }
            let since = now - *cell.loose_since.get_or_insert(now);
            for grain in 0..2 {
                let [far, high] = [
                    noise(f64::from(column + grain * 7), f64::from(row - grain * 5)),
                    noise(f64::from(row + grain * 3), f64::from(column - grain * 11)),
                ];
                let (lives, dims) = if grain == 0 { (0.9, 1.0) } else { (0.5, 0.55) };
                let gone = since / (lives + high * 1.1);
                if gone > 1.0 {
                    continue;
                }
                let across = (4.0 * since + 8.0 * since * since) * (0.35 + 1.1 * far);
                let up = (2.0 * since + 6.0 * since * since) * (0.15 + high);
                let to =
                    [f64::from(column) + across, f64::from(row) - up].map(|at| (at + 0.5).floor() as i32);
                let solid = cell.solid * dims * (1.0 - gone).powf(1.2);
                if blown.get(&to).is_none_or(|was| was.1 < solid) {
                    let bright = 0.45 * (1.0 - since * 4.0).max(0.0);
                    blown.insert(to, (cell.colour, solid, bright));
                }
            }
        }
        for cell in self.cells.iter().filter(|cell| part < cell.loose_at) {
            blown.remove(&cell.at);
        }
        for (at, (colour, solid, bright)) in blown {
            put(sheet, at, colour, solid, bright);
        }
    }
}

fn put(sheet: &mut Sheet, at: [i32; 2], colour: Colour, solid: f64, bright: f64) {
    let at = [at[0] + MIDDLE[0], at[1] + MIDDLE[1]];
    sheet.put(at, mixed(colour, WHITE, bright), solid);
}

fn chance_of([column, row]: [i32; 2]) -> f64 {
    noise(f64::from(column + 3), f64::from(row + 8))
}

/// Cuts the logo in pieces of up to four squares that touch, and says when each falls.
fn pieces_of(cells: &mut [Cell]) -> Vec<Piece> {
    let places: HashMap<[i32; 2], usize> = cells
        .iter()
        .enumerate()
        .map(|(one, cell)| (cell.at, one))
        .collect();
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by_key(|one| {
        let [column, row] = cells[*one].at;
        (-row, column)
    });
    let mut taken = vec![false; cells.len()];
    let mut pieces: Vec<Vec<usize>> = Vec::new();
    for first in order {
        if taken[first] {
            continue;
        }
        taken[first] = true;
        let mut piece = vec![first];
        let [column, row] = cells[first].at;
        while piece.len() < 4 {
            let beside: Vec<usize> = piece
                .iter()
                .flat_map(|one| {
                    let [column, row] = cells[*one].at;
                    [[column + 1, row], [column - 1, row], [column, row - 1]]
                })
                .filter_map(|at| places.get(&at).copied().filter(|one| !taken[*one]))
                .collect();
            if beside.is_empty() {
                break;
            }
            let chance = noise(f64::from(piece.len() as i32 + column), f64::from(row));
            let next = beside[(chance * beside.len() as f64) as usize];
            taken[next] = true;
            piece.push(next);
        }
        pieces.push(piece);
    }
    let mut pieces: Vec<Piece> = pieces
        .into_iter()
        .map(|of| Piece {
            low: of.iter().map(|one| cells[*one].at[1]).max().unwrap_or_default(),
            chance: chance_of(cells[of[0]].at),
            cells: of,
            falls_at: 0.0,
            since: None,
        })
        .collect();
    let height = |piece: &Piece| f64::from(piece.low) + piece.chance * 3.0;
    pieces.sort_by(|one, other| height(other).total_cmp(&height(one)));
    let many = pieces.len() as f64;
    for (order, piece) in pieces.iter_mut().enumerate() {
        piece.falls_at = LAST * order as f64 / many;
        for one in &piece.cells {
            cells[*one].piece = order;
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::faces::{Stands, face};

    /// How solid each square of the picture is.
    fn solid(picture: &Picture, point: u32) -> HashMap<[i32; 2], u8> {
        let mut all = HashMap::new();
        for row in 0..SIZE[1] {
            for column in 0..SIZE[0] {
                let at = row as u32 * point * picture.width() + column as u32 * point;
                let solid = picture.as_slice()[at as usize].a;
                if solid > 0 {
                    all.insert([column - MIDDLE[0], row - MIDDLE[1]], solid);
                }
            }
        }
        all
    }

    /// Done little by little in this many seconds, as it's shown: the picture at each step.
    fn done(act: Act, seconds: f64, still: bool) -> Vec<Picture> {
        let mut built = Built::new(act, false);
        let steps = (seconds * 60.0) as u32;
        (0..=steps + 120)
            .map(|step| {
                let part = (f64::from(step) / f64::from(steps)).min(1.0);
                built.draw(part, f64::from(step) / 60.0, still, 2)
            })
            .collect()
    }

    fn whole() -> HashMap<[i32; 2], u8> {
        let picture = face(Says::default(), 2, Stands::WHOLE);
        let mut all = HashMap::new();
        for row in 0..35 {
            for column in 0..35 {
                let solid = picture.as_slice()[(row * 2 * 70 + column * 2) as usize].a;
                // The faintest squares of its edge aren't worth a piece of their own.
                if f64::from(solid) > 0.12 * 255.0 {
                    all.insert([column - AROUND, row - AROUND], solid);
                }
            }
        }
        all
    }

    #[test]
    fn built_to_the_end_its_the_logo_itself() {
        for still in [false, true] {
            let pictures = done(Act::Builds, 4.0, still);
            assert!(solid(&pictures[0], 2).len() < whole().len() / 4);
            assert_eq!(solid(pictures.last().unwrap(), 2), whole());
        }
    }

    #[test]
    fn as_dust_the_logo_is_whole_first_and_nothing_last() {
        for still in [false, true] {
            let pictures = done(Act::Dust, 4.0, still);
            assert_eq!(solid(&pictures[0], 2), whole());
            assert!(solid(pictures.last().unwrap(), 2).is_empty());
        }
    }

    #[test]
    fn the_lowest_pieces_fall_first_and_none_has_more_than_four_squares() {
        let built = Built::new(Act::Builds, false);
        let many: usize = built.pieces.iter().map(|piece| piece.cells.len()).sum();
        assert_eq!(many, built.cells.len(), "each square is in one piece");
        assert!(
            built
                .pieces
                .iter()
                .all(|piece| (1..=4).contains(&piece.cells.len()))
        );
        for pair in built.pieces.windows(2) {
            assert!(pair[0].falls_at < pair[1].falls_at);
            assert!(pair[1].low <= pair[0].low + 3);
        }
        assert!(built.pieces[0].low >= 11 && built.pieces.last().unwrap().low <= -9);
    }

    #[test]
    fn it_comes_loose_from_its_top_right() {
        let mut built = Built::new(Act::Dust, false);
        let half = solid(&built.draw(0.5, 0.0, true, 2), 2);
        assert!(!half.contains_key(&[11, -11]) && half.contains_key(&[-11, 11]));
    }

    #[test]
    fn what_the_wind_takes_goes_up_and_to_the_right() {
        let mut built = Built::new(Act::Dust, false);
        built.draw(0.5, 0.0, false, 2);
        let blown = solid(&built.draw(0.5, 0.6, false, 2), 2);
        assert!(blown.keys().any(|[column, _]| *column > 14));
        assert!(blown.keys().all(|[column, row]| *column >= -13 && *row <= 13));
    }

    #[test]
    fn a_piece_that_lands_flashes_and_then_is_its_own_colour() {
        let mut built = Built::new(Act::Builds, false);
        // One of the red corner's, where a flash can be told from its own white.
        let red = built
            .cells
            .iter()
            .find(|cell| cell.colour[1] < 100.0 && cell.solid == 1.0)
            .unwrap();
        let (at, piece) = (red.at, &built.pieces[red.piece]);
        let (falls_at, lands) = (
            piece.falls_at,
            f64::from(piece.low + FALLS_FROM + 2) / piece.speed(),
        );
        // What's before it is down already, so nothing falls past it.
        built.draw(falls_at - 0.01, 0.0, false, 2);
        let mut green = |now: f64| {
            let picture = built.draw(falls_at, now + 5.0, false, 2);
            let of = |one: usize| (at[one] + MIDDLE[one]) as u32 * 2;
            picture.as_slice()[(of(1) * picture.width() + of(0)) as usize].g
        };
        green(0.0);
        let [landed, later] = [lands + 0.02, lands + 1.0].map(&mut green);
        assert_eq!(later, 79);
        assert!(landed > 180, "{landed}");
    }
}
