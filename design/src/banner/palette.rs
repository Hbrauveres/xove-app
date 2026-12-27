//! The colours of a banner that go together, and where they are: rolled by the dice, around the ones that are kept. The
//! same rules and numbers as the web app's, in the same order, so a person looks the same in both.
use super::{
    ASPECT, Spot,
    colour::{from_oklch, to_oklch},
};
use std::hash::{BuildHasher, RandomState};

/// As many as a banner has.
pub const MOST: usize = 3;
/// The kept colour the others are built around is never taken for weaker than this.
const KEPT_LEAST: f64 = 0.1;
/// The places a new colour can take: this many across and down, edges included.
const GRID: [usize; 2] = [31, 11];

/// What the dice leave as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub colour: bool,
    pub strength: bool,
    pub place: bool,
}

/// Always three colours. Only the first `count` are on the banner.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub count: usize,
    pub spots: [Spot; MOST],
    pub kept: [Kept; MOST],
}

/// The colours of someone who never chose any.
pub fn from_code(code: &str) -> Vec<Spot> {
    let mut random = Random::new(code);
    let count = if random.next() < 0.6 { 3 } else { 2 };
    let rolled = Palette::blank(count).rolled(&mut random, Some(hue_of(code)));
    rolled[..count].to_vec()
}

impl Palette {
    fn blank(count: usize) -> Self {
        let none = Spot {
            colour: [0; 3],
            x: 0.0,
            y: 0.0,
            strength: 0.0,
        };
        Self {
            count,
            spots: [none; MOST],
            kept: [Kept::default(); MOST],
        }
    }

    /// Starts with what the banner shows. The ones after them are rolled to match, so choosing more adds colours that
    /// belong. Always the same for the same code, and nothing is kept yet.
    pub fn starting(shown: &[Spot], code: &str) -> Self {
        let shown = &shown[..shown.len().min(MOST)];
        let mut all = Self::blank(MOST);
        for (index, spot) in shown.iter().enumerate() {
            all.spots[index] = *spot;
            all.kept[index] = Kept {
                colour: true,
                strength: true,
                place: true,
            };
        }
        Self {
            count: shown.len().max(1),
            spots: all.rolled(&mut Random::new(code), None),
            kept: [Kept::default(); MOST],
        }
    }

    /// The ones on the banner.
    pub fn shown(&self) -> &[Spot] {
        &self.spots[..self.count]
    }

    pub fn roll(&mut self, random: &mut Random) {
        self.spots = self.rolled(random, None);
    }

    /// Each one that comes to the banner takes its emptiest place, unless its own is kept.
    pub fn show(&mut self, count: usize) {
        let count = count.clamp(1, MOST);
        for index in self.count..count {
            if !self.kept[index].place {
                let [x, y] = emptiest(&self.spots[..index]);
                self.spots[index] = Spot {
                    x,
                    y,
                    ..self.spots[index]
                };
            }
        }
        self.count = count;
    }

    /// Nothing is left for the dice. One colour alone counts as kept with only its colour.
    pub fn all_kept(&self) -> bool {
        let kept = &self.kept[..self.count];
        match kept {
            [one] => one.colour,
            all => all.iter().all(|one| one.colour && one.strength && one.place),
        }
    }

    fn rolled(&self, random: &mut Random, start: Option<f64>) -> [Spot; MOST] {
        let colours = self.colours(random, start);
        let places = self.places(random);
        std::array::from_fn(|index| {
            let (was, kept) = (self.spots[index], self.kept[index]);
            let strength = random.between(50.0, 95.0).round();
            let [x, y] = places[index];
            Spot {
                colour: colours[index],
                x,
                y,
                strength: if kept.strength { was.strength } else { strength },
            }
        })
    }

    /// From a place on the wheel, or around the first colour that's kept.
    fn colours(&self, random: &mut Random, start: Option<f64>) -> [[u8; 3]; MOST] {
        let start = start.unwrap_or_else(|| clear_hue(random));
        let way = random.sign();
        let turned = harmony(random);
        let chroma = random.between(0.12, 0.19);
        let step = random.between(0.04, 0.07) * random.sign();
        let light = random.between(0.58, 0.66);
        let lead = (0..self.count).find(|index| self.kept[*index].colour);
        let Some(lead) = lead else {
            return std::array::from_fn(|index| {
                let Turned(turn, strength, own) = turned[index];
                let light = light + own.unwrap_or(step * index as f64);
                toned(light, chroma * strength, start + way * turn)
            });
        };
        let [light, chroma, hue] = to_oklch(self.spots[lead].colour);
        let base = hue - way * turned[lead].0 - (light - CENTRE) * WARMTH;
        std::array::from_fn(|index| {
            if self.kept[index].colour {
                return self.spots[index].colour;
            }
            let Turned(turn, strength, _) = turned[index];
            let light = light + step * (index as f64 - lead as f64);
            toned(light, chroma.max(KEPT_LEAST) * strength, base + way * turn)
        })
    }

    fn places(&self, random: &mut Random) -> [[f64; 2]; MOST] {
        let own = |index: usize| [self.spots[index].x, self.spots[index].y];
        let mut taken: Vec<_> = (0..MOST)
            .filter(|index| self.kept[*index].place)
            .map(own)
            .collect();
        std::array::from_fn(|index| {
            if self.kept[index].place {
                return own(index);
            }
            let place = free_place(random, &taken);
            taken.push(place);
            place
        })
    }
}

/// Numbers from 0 to 1, always the same ones for the same text.
pub struct Random(u32);

impl Random {
    pub fn new(text: &str) -> Self {
        Self(text.chars().fold(2_166_136_261, |hash, letter| {
            (hash ^ letter as u32).wrapping_mul(16_777_619)
        }))
    }

    /// Others every time.
    pub fn any() -> Self {
        Self(RandomState::new().hash_one(0) as u32)
    }

    fn next(&mut self) -> f64 {
        let mut h = self.0;
        h = (h ^ (h >> 15)).wrapping_mul(2_246_822_507);
        h = (h ^ (h >> 13)).wrapping_mul(3_266_489_909);
        h ^= h >> 16;
        self.0 = h;
        f64::from(h) / 4_294_967_296.0
    }

    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + self.next() * (to - from)
    }

    fn sign(&mut self) -> f64 {
        if self.next() < 0.5 { 1.0 } else { -1.0 }
    }
}

/// A person's own colour, 0 to 360 on the wheel.
fn hue_of(code: &str) -> f64 {
    let hash = code
        .encode_utf16()
        .fold(7_u32, |hash, unit| (hash * 31 + u32::from(unit)) % 9973);
    (f64::from(hash) * 137.508 % 360.0).round()
}

/// How far a colour turns from the first, how strong it is beside the others, and its own light if it has one.
struct Turned(f64, f64, Option<f64>);

fn harmony(random: &mut Random) -> [Turned; 3] {
    // Neighbours, a bridge, a soft opposite, one hue: how often each comes, out of 95.
    let pick = random.next() * 95.0;
    let apart = |span: f64, middle: f64| {
        [
            Turned(0.0, 1.0, None),
            Turned(span / 2.0, middle, None),
            Turned(span, 1.0, None),
        ]
    };
    if pick < 40.0 {
        let step = random.between(20.0, 45.0);
        [0.0, 1.0, 2.0].map(|at| Turned(at * step, 1.0, None))
    } else if pick < 70.0 {
        apart(random.between(90.0, 150.0), 1.0)
    } else if pick < 85.0 {
        apart(random.between(160.0, 180.0), 0.8)
    } else {
        [(0.0, 0.0, -0.1), (10.0, 18.0, 0.0), (20.0, 30.0, 0.12)]
            .map(|(from, to, light)| Turned(random.between(from, to), 1.0, Some(light)))
    }
}

/// The light where a hue is as it is, and how much of a turn lighter ones lean to warm.
const CENTRE: f64 = 0.6;
const WARMTH: f64 = 60.0;

/// Yellows, limes and browns.
fn is_muddy(hue: f64) -> bool {
    hue > 55.0 && hue < 135.0
}

fn clear_hue(random: &mut Random) -> f64 {
    loop {
        let hue = random.next() * 360.0;
        if !is_muddy(hue) {
            return hue;
        }
    }
}

/// Lighter leans warm, and the muddy ones are only ever light.
fn toned(light: f64, chroma: f64, hue: f64) -> [u8; 3] {
    let light = light.clamp(0.45, 0.8);
    let hue = (hue + (light - CENTRE) * WARMTH).rem_euclid(360.0);
    from_oklch([if is_muddy(hue) { light.max(0.8) } else { light }, chroma, hue])
}

/// The editor has the person's face there, over the banner's lower edge.
fn under_face([x, y]: [f64; 2]) -> bool {
    x > 38.0 && x < 62.0 && y > 66.0
}

/// How far one place is from another, with the banner's height as 1.
fn gap(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]) / 100.0 * ASPECT).hypot((a[1] - b[1]) / 100.0)
}

/// Anywhere, a little apart from the others and not under the face. After enough tries, the last one.
fn free_place(random: &mut Random, taken: &[[f64; 2]]) -> [f64; 2] {
    let mut anywhere = || [random.between(6.0, 94.0), random.between(8.0, 92.0)];
    let mut place = anywhere();
    for _ in 1..60 {
        if !under_face(place) && taken.iter().all(|other| gap(place, *other) >= 0.45) {
            return place;
        }
        place = anywhere();
    }
    if under_face(place) {
        [place[0], 66.0]
    } else {
        place
    }
}

/// The place farthest from the nearest of these colours. The middle, without any.
fn emptiest(spots: &[Spot]) -> [f64; 2] {
    let mut best = ([50.0; 2], -1.0);
    if spots.is_empty() {
        return best.0;
    }
    let along = |at: usize, all: usize| at as f64 / (all - 1) as f64 * 100.0;
    for row in 0..GRID[1] {
        for column in 0..GRID[0] {
            let place = [along(column, GRID[0]), along(row, GRID[1])];
            let nearest = spots.iter().map(|spot| gap(place, [spot.x, spot.y]));
            let nearest = nearest.fold(f64::INFINITY, f64::min);
            if !under_face(place) && nearest > best.1 {
                best = (place, nearest);
            }
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::banner::colour::{colour, written};

    const NONE: Kept = Kept {
        colour: false,
        strength: false,
        place: false,
    };

    fn spot(text: &str, strength: f64, x: f64, y: f64) -> Spot {
        Spot {
            colour: colour(text).unwrap(),
            x,
            y,
            strength,
        }
    }

    fn start(count: usize, kept: [Kept; 3]) -> Palette {
        Palette {
            count,
            spots: [
                spot("#7b3fd6", 70.0, 20.0, 30.0),
                spot("#e0744a", 80.0, 70.0, 30.0),
                spot("#c23d78", 55.0, 45.0, 60.0),
            ],
            kept,
        }
    }

    type Web = [(&'static str, f64, f64, f64); 3];

    #[track_caller]
    fn same(mine: &[Spot], web: Web) {
        for (mine, (text, strength, x, y)) in mine.iter().zip(web) {
            assert_eq!((written(mine.colour).as_str(), mine.strength), (text, strength));
            assert!((mine.x - x).abs() < 1e-9 && (mine.y - y).abs() < 1e-9, "{text}");
        }
    }

    /// What the web app's dice give with the same numbers.
    #[test]
    fn the_dice_roll_what_the_webs_do() {
        let rolled = |from: Palette, seed: &str| from.rolled(&mut Random::new(seed), None);
        same(
            &rolled(start(3, [NONE; 3]), "one"),
            [
                ("#c85c78", 65.0, 58.990385165438056, 20.96678353380412),
                ("#a979d4", 71.0, 70.17562766186893, 85.59032702818513),
                ("#52a5f2", 81.0, 21.51151955500245, 90.58397139236331),
            ],
        );
        same(
            &rolled(start(3, [NONE; 3]), "two"),
            [
                ("#8168c2", 69.0, 36.14971435442567, 63.902597206644714),
                ("#9e457f", 76.0, 12.428624561056495, 67.7485359814018),
                ("#993624", 88.0, 21.326853478327394, 19.804856039583683),
            ],
        );
        same(
            &rolled(start(3, [NONE; 3]), "three"),
            [
                ("#01a475", 66.0, 49.44785295985639, 34.741921924985945),
                ("#e4b837", 93.0, 31.231223786249757, 8.048866995610297),
                ("#b24154", 70.0, 17.649999625980854, 49.7856216058135),
            ],
        );
    }

    #[test]
    fn whats_kept_stays_and_the_rest_is_built_around_it_as_on_the_web() {
        let colour = Kept { colour: true, ..NONE };
        let strength = Kept {
            strength: true,
            ..NONE
        };
        let place = Kept { place: true, ..NONE };
        let mut one = start(3, [colour, strength, place]);
        one.roll(&mut Random::new("locks"));
        same(
            &one.spots,
            [
                ("#7b3fd6", 81.0, 10.81078258343041, 88.63488634303212),
                ("#0088ad", 80.0, 63.73154555261135, 70.46158957853913),
                ("#01a85c", 92.0, 45.0, 60.0),
            ],
        );
        // Around the second: the third isn't on the banner, and its colour is kept all the same.
        let mut two = start(2, [NONE, colour, colour]);
        two.roll(&mut Random::new("second"));
        same(
            &two.spots,
            [
                ("#ccc342", 94.0, 11.644643064588308, 34.16374685242772),
                ("#e0744a", 67.0, 28.89068608917296, 32.82043592631817),
                ("#c23d78", 56.0, 90.71266815438867, 36.83462436404079),
            ],
        );
    }

    #[test]
    fn no_roll_is_muddy_or_under_the_face() {
        let mut random = Random::new("all");
        let mut palette = start(3, [NONE; 3]);
        for _ in 0..1000 {
            palette.roll(&mut random);
            for spot in palette.spots {
                let [light, _, hue] = to_oklch(spot.colour);
                assert!(!(60.0..130.0).contains(&hue) || light > 0.76, "{spot:?}");
                assert!(!under_face([spot.x, spot.y]), "{spot:?}");
            }
        }
    }

    #[test]
    fn it_starts_with_whats_shown_and_one_more_that_matches() {
        let shown = [
            spot("#7b3fd6", 70.0, 20.0, 30.0),
            spot("#e0744a", 80.0, 70.0, 40.0),
        ];
        let palette = Palette::starting(&shown, "K7Q4M2XP");
        assert_eq!((palette.count, palette.kept), (2, [NONE; 3]));
        assert_eq!(palette.shown(), shown);
        same(
            &palette.spots[2..],
            [
                ("#a10031", 54.0, 55.45635674893856, 54.87627886608243),
                ("", 0.0, 0.0, 0.0),
                ("", 0.0, 0.0, 0.0),
            ],
        );
        assert_eq!(Palette::starting(&[], "K7Q4M2XP").count, 1);
    }

    #[test]
    fn one_more_colour_takes_the_emptiest_place_unless_its_own_is_kept() {
        let at = |places: &[[f64; 2]]| {
            let spots: Vec<_> = places.iter().map(|[x, y]| spot("#000000", 0.0, *x, *y)).collect();
            emptiest(&spots)
        };
        // As on the web.
        assert_eq!(at(&[]), [50.0, 50.0]);
        assert_eq!(at(&[[20.0, 30.0]]), [100.0, 100.0]);
        assert_eq!(at(&[[10.0, 50.0], [30.0, 50.0]]), [100.0, 0.0]);
        assert_eq!(at(&[[0.0, 0.0], [100.0, 0.0]]), [50.0, 60.0]);

        let mut palette = start(1, [NONE; 3]);
        palette.show(3);
        let [first, second, third] = palette.spots;
        assert_eq!((first.x, second.x, second.y), (20.0, 100.0, 100.0));
        assert!(third.x != 45.0 && [third.x, third.y] != [second.x, second.y]);
        let mut held = start(1, [NONE, Kept { place: true, ..NONE }, NONE]);
        held.show(2);
        assert_eq!((held.spots[1].x, held.spots[1].y), (70.0, 30.0));
        held.show(1);
        assert_eq!(held.spots[1].x, 70.0, "fewer colours stay where they were");
    }

    #[test]
    fn with_all_of_it_kept_theres_nothing_to_roll() {
        let all = Kept {
            colour: true,
            strength: true,
            place: true,
        };
        assert!(!start(2, [all, NONE, NONE]).all_kept());
        assert!(start(2, [all, all, NONE]).all_kept());
        assert!(start(1, [Kept { colour: true, ..NONE }, NONE, NONE]).all_kept());
    }
}
