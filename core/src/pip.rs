//! Picture in picture: the stream I was watching goes along, small, when I leave its room's page. Which one it is, and
//! where its box goes: in this window, or in any other place that has a size.
use crate::{
    tiles::{SHAPE, Tile},
    view::Which,
};

/// Whether there's a small picture, and of whom. It comes only when I was watching already.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pip {
    /// Something played on the stage when its page was last seen.
    watched: bool,
    shown: Option<Which>,
    out: Option<Out>,
}

/// Why it's over the other programs, and not inside Xovê.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// I put it there, and it stays until I take it back.
    ByHand,
    /// Another program is in use. It comes back with me.
    Away,
}

/// What happens to it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    Stays,
    /// It leaves the stage, and goes to its corner.
    Leaves(Which),
    /// Back to the stage.
    Returns(Which),
    /// Another one takes its place.
    Changes {
        before: Which,
        now: Which,
    },
    /// It's over, and nothing takes its place.
    Ends(Which),
}

impl Pip {
    /// `on_page`: the page with the stage shows. `plays`: what I watch in the room, wherever I am; only one that `can`
    /// be shown is worth taking along.
    pub fn follow(&mut self, on_page: bool, plays: Option<&Which>, can: bool) -> Turn {
        let before = self.shown.take();
        let watched = std::mem::replace(&mut self.watched, on_page && plays.is_some() && can);
        if on_page && self.out.is_none() {
            return match before {
                Some(before) if plays == Some(&before) => Turn::Returns(before),
                Some(before) => Turn::Ends(before),
                None => Turn::Stays,
            };
        }
        self.shown = plays.filter(|_| watched || before.is_some()).cloned();
        if self.shown.is_none() {
            self.out = None;
        }
        match (before, self.shown.clone()) {
            (None, Some(now)) => Turn::Leaves(now),
            (Some(before), None) => Turn::Ends(before),
            (Some(before), Some(now)) if before != now => Turn::Changes { before, now },
            _ => Turn::Stays,
        }
    }

    pub fn shown(&self) -> Option<&Which> {
        self.shown.as_ref()
    }

    /// Leaving the page now takes something along.
    pub fn comes_along(&self) -> bool {
        self.watched
    }

    /// Closed by hand. It doesn't come again until I've been back in the room.
    pub fn close(&mut self) -> Option<Which> {
        self.out = None;
        self.shown.take()
    }

    pub fn out(&self) -> Option<Out> {
        self.out
    }

    /// Over the other programs, with what I watch. Whether that changes anything.
    pub fn go_out(&mut self, how: Out) -> bool {
        let goes = self.out.is_none() && (self.watched || self.shown.is_some());
        if goes {
            self.out = Some(how);
        }
        goes
    }

    /// Xovê is in use again. What I put out by hand stays there.
    pub fn is_back(&mut self) -> bool {
        self.out.take_if(|out| *out == Out::Away).is_some()
    }

    /// Back inside, or to the stage, however it went out.
    pub fn come_in(&mut self) -> bool {
        self.out.take().is_some()
    }
}

/// The people in the row beside it, each in a place of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beside(Vec<String>);

impl Beside {
    /// Who is in it, of those who share now, in the order they began. When another one is chosen the row stays where it
    /// is: the two change places.
    pub fn follow(&mut self, live: &[&str], before: Option<&str>, shown: &str) -> Vec<String> {
        self.0.retain(|code| live.contains(&code.as_str()));
        for code in live {
            if !self.0.iter().any(|one| one == code) {
                self.0.push((*code).to_owned());
            }
        }
        let place = |code: &str| self.0.iter().position(|one| one == code);
        if let Some((one, other)) = before.and_then(place).zip(place(shown)) {
            self.0.swap(one, other);
        }
        self.0.iter().filter(|code| *code != shown).cloned().collect()
    }
}

/// What's kept of its box: how wide it would be with the usual shape, in the measure of a small window, and where, as
/// parts of the way there is to the right and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kept {
    pub size: f32,
    pub at: [f32; 2],
}

impl Kept {
    /// At the foot, on the right.
    pub const FIRST: Self = Self {
        size: 360.0,
        at: [0.993, 0.983],
    };
}

/// How wide it can be, and how far from the edges it stays.
const LEAST: f32 = 280.0 / 1.2;
const MOST: f32 = 800.0;
const AWAY: f32 = 10.0;

/// Where it can be. `top` is what's kept free over it: the window's own bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub size: [f32; 2],
    pub top: f32,
    /// How much bigger everything is than in a small window.
    pub part: f32,
    /// The room's bar, which it never rests on. Nothing: there's none.
    pub bar: Tile,
    /// How tall the row of the others beside it is, with what's between them.
    pub row: f32,
}

impl Area {
    fn away(&self) -> f32 {
        AWAY * self.part
    }

    /// How wide one of this shape is for each pixel of one with the usual shape: both cover as much.
    fn by_shape(&self, shape: f32) -> f32 {
        self.part * (shape / SHAPE).sqrt()
    }

    fn wide(&self, wide: f32, shape: f32) -> f32 {
        let by = self.by_shape(shape);
        let room =
            [0, 1].map(|side| self.size[side] - 2.0 * self.away() - if side == 1 { self.top } else { 0.0 });
        let most = (MOST * by).min(room[0]).min(room[1] * shape).max(1.0);
        wide.clamp((LEAST * by).min(most), most)
    }

    /// The first place it can have, and how far to the right and down it can go from there.
    fn way(&self, [wide, tall]: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let first = [self.away(), self.top + self.away()];
        let way = [
            self.size[0] - self.away() - wide - first[0],
            self.size[1] - self.away() - tall - first[1],
        ];
        (first, way.map(|side| side.max(0.0)))
    }

    /// Where it is while nobody holds it.
    pub fn rest(&self, kept: Kept, shape: f32) -> Tile {
        let wide = self.wide(kept.size * self.by_shape(shape), shape);
        let size = [wide, wide / shape];
        let (first, way) = self.way(size);
        let [x, y] = [0, 1].map(|side| first[side] + kept.at[side].clamp(0.0, 1.0) * way[side]);
        self.clear([x, y, size[0], size[1]])
    }

    /// The nearest place to this one that isn't on the room's bar, nor has its row there. In a window with no such place,
    /// this one.
    pub fn clear(&self, at: Tile) -> Tile {
        let [bar_x, bar_y, bar_wide, bar_tall] = self.bar;
        if bar_wide <= 0.0 {
            return at;
        }
        let (away, [x, y, wide, tall]) = (self.away(), at);
        let meets = |[x, y, wide, tall]: Tile| {
            let near = away - 0.5;
            x < bar_x + bar_wide + near
                && x + wide > bar_x - near
                && y < bar_y + bar_tall + near
                && y + tall > bar_y - near
        };
        if !meets(self.with_row(at)) {
            return at;
        }
        let up = bar_y - away - tall;
        let ways = [
            [bar_x - away - wide, y, wide, tall],
            [bar_x + bar_wide + away, y, wide, tall],
            [x, up, wide, tall],
            [x, up - self.row, wide, tall],
        ];
        let far = |to: &Tile| (to[0] - x).abs() + (to[1] - y).abs();
        let nearest = |with_row: bool| {
            let fits = |to: &Tile| {
                let whole = if with_row { self.with_row(*to) } else { *to };
                let inside = self.inside(*to);
                (inside[0] - to[0]).abs() + (inside[1] - to[1]).abs() < 0.5 && !meets(whole)
            };
            ways.into_iter()
                .filter(fits)
                .min_by(|one, other| far(one).total_cmp(&far(other)))
        };
        nearest(true).or_else(|| nearest(false)).unwrap_or(at)
    }

    /// With its row, which is over it, or under it when only there's room there.
    fn with_row(&self, [x, y, wide, tall]: Tile) -> Tile {
        let up = y - self.top - self.away();
        let down = self.size[1] - self.away() - y - tall;
        if up < self.row && down > up {
            [x, y, wide, tall + self.row]
        } else {
            [x, y - self.row, wide, tall + self.row]
        }
    }

    fn inside(&self, [x, y, wide, tall]: Tile) -> Tile {
        let (first, way) = self.way([wide, tall]);
        [
            x.clamp(first[0], first[0] + way[0]),
            y.clamp(first[1], first[1] + way[1]),
            wide,
            tall,
        ]
    }

    /// Its foot no lower than this: what's under the stage stays free.
    pub fn over(&self, [x, y, wide, tall]: Tile, foot: f32) -> Tile {
        self.inside([x, y.min(foot - tall), wide, tall])
    }

    pub fn moved(&self, [x, y, wide, tall]: Tile, by: [f32; 2]) -> Tile {
        self.inside([x + by[0], y + by[1], wide, tall])
    }

    /// Pulled by a corner: -1 is the left or the top one, 1 the right or the bottom one. The opposite corner stays where
    /// it is, until the window's edge pushes it.
    pub fn pulled(&self, [x, y, wide, tall]: Tile, corner: [f32; 2], by: [f32; 2]) -> Tile {
        let shape = wide / tall.max(1.0);
        let asked = (corner[0] * by[0] + corner[1] * by[1] * shape) / 2.0;
        let now = self.wide(wide + asked, shape);
        let size = [now, now / shape];
        let x = if corner[0] < 0.0 { x + wide - size[0] } else { x };
        let y = if corner[1] < 0.0 { y + tall - size[1] } else { y };
        self.inside([x, y, size[0], size[1]])
    }

    /// What's kept of it there. Where there's no way to go, it's as it `was`.
    pub fn kept(&self, at: Tile, was: Kept) -> Kept {
        let [x, y, wide, tall] = self.clear(at);
        let (first, way) = self.way([wide, tall]);
        let part = |at: f32, side: usize| {
            if way[side] > 0.0 {
                ((at - first[side]) / way[side]).clamp(0.0, 1.0)
            } else {
                was.at[side]
            }
        };
        Kept {
            size: wide / self.by_shape(wide / tall.max(1.0)),
            at: [part(x, 0), part(y, 1)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::Kind;

    fn screen(code: &str) -> Which {
        Which::new(code, Kind::Screen)
    }

    #[test]
    fn it_comes_only_when_i_was_watching_and_goes_back_with_me() {
        let (mut pip, bia) = (Pip::default(), screen("BIA"));
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Stays, "I never saw it");
        assert_eq!(pip.follow(true, None, true), Turn::Stays);
        assert!(!pip.comes_along());
        assert_eq!(pip.follow(false, None, true), Turn::Stays);
        assert_eq!(
            pip.follow(false, Some(&bia), true),
            Turn::Stays,
            "it began while I was away"
        );
        pip.follow(true, Some(&bia), true);
        assert!(pip.comes_along());
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Leaves(bia.clone()));
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Stays);
        assert_eq!(pip.shown(), Some(&bia));
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Returns(bia));
        assert_eq!(pip.shown(), None);
    }

    #[test]
    fn choosing_one_in_the_row_changes_the_two_and_nobody_else() {
        let mut row = Beside::default();
        let all = ["BIA", "LEO", "RAFA", "NINA"];
        assert_eq!(row.follow(&all, None, "BIA"), ["LEO", "RAFA", "NINA"]);
        assert_eq!(row.follow(&all, Some("BIA"), "RAFA"), ["LEO", "BIA", "NINA"]);
        assert_eq!(row.follow(&all, None, "RAFA"), ["LEO", "BIA", "NINA"]);
        // One goes, and one comes.
        let all = ["BIA", "RAFA", "NINA", "GIL"];
        assert_eq!(row.follow(&all, None, "RAFA"), ["BIA", "NINA", "GIL"]);
        // The one it showed is over.
        let all = ["BIA", "NINA", "GIL"];
        assert_eq!(row.follow(&all, Some("RAFA"), "BIA"), ["NINA", "GIL"]);
    }

    #[test]
    fn one_that_cant_be_shown_isnt_taken_along() {
        let (mut pip, bia) = (Pip::default(), screen("BIA"));
        pip.follow(true, Some(&bia), false);
        assert_eq!(pip.follow(false, Some(&bia), false), Turn::Stays);
    }

    #[test]
    fn when_it_ends_the_next_one_takes_its_place_and_with_none_its_over() {
        let (mut pip, bia, leo) = (Pip::default(), screen("BIA"), screen("LEO"));
        pip.follow(true, Some(&bia), true);
        pip.follow(false, Some(&bia), true);
        let changes = Turn::Changes {
            before: bia.clone(),
            now: leo.clone(),
        };
        assert_eq!(pip.follow(false, Some(&leo), true), changes);
        assert_eq!(pip.follow(false, None, true), Turn::Ends(leo.clone()));
        assert_eq!(
            pip.follow(false, Some(&bia), true),
            Turn::Stays,
            "not again by itself"
        );
        // It ended as I went back.
        pip.follow(true, Some(&bia), true);
        pip.follow(false, Some(&bia), true);
        assert_eq!(pip.follow(true, Some(&leo), true), Turn::Ends(bia));
    }

    #[test]
    fn closed_it_stays_away_until_ive_been_in_the_room() {
        let (mut pip, bia) = (Pip::default(), screen("BIA"));
        pip.follow(true, Some(&bia), true);
        pip.follow(false, Some(&bia), true);
        assert_eq!(pip.close(), Some(bia.clone()));
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Stays);
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Stays);
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Leaves(bia));
    }

    /// On the stage's page with Bia's screen, which I watch.
    fn watching() -> (Pip, Which) {
        let (mut pip, bia) = (Pip::default(), screen("BIA"));
        pip.follow(true, Some(&bia), true);
        (pip, bia)
    }

    #[test]
    fn put_out_by_hand_it_stays_out_on_any_page_until_i_take_it_back() {
        let (mut pip, bia) = watching();
        assert!(pip.go_out(Out::ByHand));
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Leaves(bia.clone()));
        for on_page in [true, false, true] {
            assert_eq!(pip.follow(on_page, Some(&bia), true), Turn::Stays);
            assert_eq!(pip.shown(), Some(&bia));
        }
        assert!(
            !pip.go_out(Out::Away) && !pip.is_back(),
            "another program changes nothing"
        );
        assert_eq!(pip.out(), Some(Out::ByHand));
        assert!(pip.come_in());
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Returns(bia));
    }

    #[test]
    fn with_another_program_it_goes_out_and_comes_back_with_me() {
        let (mut pip, bia) = watching();
        assert!(pip.go_out(Out::Away));
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Leaves(bia.clone()));
        assert!(pip.is_back());
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Returns(bia.clone()));
        // From another page it's the same one, and stays inside.
        pip.follow(false, Some(&bia), true);
        assert!(pip.go_out(Out::Away));
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Stays);
        assert!(pip.is_back());
        assert_eq!(pip.follow(false, Some(&bia), true), Turn::Stays);
        assert_eq!((pip.shown(), pip.out()), (Some(&bia), None));
    }

    #[test]
    fn out_it_shows_what_the_room_chooses_and_ends_with_it() {
        let (mut pip, bia) = watching();
        let leo = screen("LEO");
        pip.go_out(Out::ByHand);
        pip.follow(true, Some(&bia), true);
        let changes = Turn::Changes {
            before: bia.clone(),
            now: leo.clone(),
        };
        assert_eq!(pip.follow(true, Some(&leo), true), changes);
        assert_eq!(pip.follow(true, None, true), Turn::Ends(leo));
        assert_eq!(pip.out(), None);
        assert_eq!(
            pip.follow(true, Some(&bia), true),
            Turn::Stays,
            "that's for the stage"
        );
    }

    #[test]
    fn nothing_goes_out_when_i_watch_nothing_nor_again_once_its_closed() {
        let mut nothing = Pip::default();
        nothing.follow(true, None, true);
        assert!(!nothing.go_out(Out::Away) && !nothing.go_out(Out::ByHand));
        let (mut pip, bia) = watching();
        pip.go_out(Out::Away);
        pip.follow(true, Some(&bia), true);
        assert_eq!(pip.close(), Some(bia.clone()));
        assert_eq!(pip.follow(true, Some(&bia), true), Turn::Stays);
        assert_eq!((pip.shown(), pip.out()), (None, None));
    }

    #[test]
    fn its_foot_stays_over_what_is_under_the_stage() {
        let there = [1466.0, 812.0, 432.0, 243.0];
        assert_eq!(BIG.over(there, 929.0), [1466.0, 686.0, 432.0, 243.0]);
        assert_eq!(BIG.over(there, 1070.0)[1], 812.0);
        assert!(BIG.over(there, 100.0)[1] > BIG.top, "never over the edge");
    }

    const BIG: Area = Area {
        size: [1920.0, 1080.0],
        top: 36.0,
        part: 1.2,
        bar: [0.0; 4],
        row: 0.0,
    };
    const SMALL: Area = Area {
        size: [1280.0, 720.0],
        top: 36.0,
        part: 1.0,
        bar: [0.0; 4],
        row: 0.0,
    };

    #[test]
    fn it_never_rests_on_the_rooms_bar_and_goes_the_shortest_way() {
        let home = Area {
            bar: [536.0, 992.0, 628.0, 58.0],
            ..BIG
        };
        let wide = [432.0, 243.0];
        let to = |x: f32, y: f32| home.clear([x, y, wide[0], wide[1]]);
        let is = |x: f32, y: f32| [x, y, wide[0], wide[1]];
        assert_eq!(to(1466.0, 812.0), is(1466.0, 812.0), "it's clear there");
        assert_eq!(to(700.0, 825.0), is(700.0, 737.0), "up");
        assert_eq!(to(1120.0, 825.0), is(1176.0, 825.0), "to the right");
        assert_eq!(to(110.0, 825.0), is(92.0, 825.0), "to the left");
        // What was kept from before, or from another window, isn't there either.
        for across in 0..=20 {
            for down in 0..=20 {
                for (area, bar) in [
                    (home, home.bar),
                    (SMALL, [320.0, 646.0, 530.0, 49.0]),
                    (SMALL, [90.0, 646.0, 1000.0, 49.0]),
                ] {
                    for row in [0.0, 80.0, 140.0] {
                        let area = Area { bar, row, ..area };
                        let kept = Kept {
                            size: 360.0,
                            at: [across as f32 / 20.0, down as f32 / 20.0],
                        };
                        let there = area.rest(kept, SHAPE);
                        let [x, y, wide, tall] = area.with_row(there);
                        let apart = x + wide <= bar[0]
                            || x >= bar[0] + bar[2]
                            || y + tall <= bar[1]
                            || y >= bar[1] + bar[3];
                        assert!(apart, "{kept:?} with {row} of row in {area:?}: {there:?}");
                        let again = area.rest(area.kept(there, kept), SHAPE);
                        assert!(near(again, there), "it stays: {there:?} and {again:?}");
                    }
                }
            }
        }
        // As big as the window there's no other place.
        let tiny = Area {
            size: [300.0, 200.0],
            bar: [20.0, 140.0, 260.0, 49.0],
            ..SMALL
        };
        assert_eq!(tiny.clear([10.0, 46.0, 250.0, 140.0]), [10.0, 46.0, 250.0, 140.0]);
    }

    fn near(one: Tile, other: Tile) -> bool {
        one.iter()
            .zip(other)
            .all(|(one, other)| (one - other).abs() < 1.0)
    }

    #[test]
    fn at_first_its_where_the_drawing_has_it() {
        let first = BIG.rest(Kept::FIRST, SHAPE);
        assert!(near(first, [1466.0, 812.0, 432.0, 243.0]), "{first:?}");
        let small = SMALL.rest(Kept::FIRST, SHAPE);
        assert!(
            (small[2] - 360.0).abs() < 0.1 && small[0] + small[2] <= 1270.0,
            "{small:?}"
        );
    }

    #[test]
    fn it_never_leaves_the_window_nor_goes_under_its_bar() {
        let first = BIG.rest(Kept::FIRST, SHAPE);
        assert!(near(
            BIG.moved(first, [-9000.0, -9000.0]),
            [12.0, 48.0, 432.0, 243.0]
        ));
        assert!(near(
            BIG.moved(first, [900.0, 900.0]),
            [1476.0, 825.0, 432.0, 243.0]
        ));
        // A window that gets small takes it along, and it gets as small as it must.
        let tiny = Area {
            size: [240.0, 200.0],
            ..SMALL
        };
        let [x, y, wide, tall] = tiny.rest(Kept::FIRST, SHAPE);
        assert!(x >= 10.0 && y >= 46.0 && x + wide <= 230.1 && y + tall <= 190.1);
        assert!((wide / tall - SHAPE).abs() < 0.01);
    }

    #[test]
    fn it_gets_no_smaller_and_no_bigger_than_the_drawings_and_keeps_its_shape() {
        let at = [600.0, 400.0, 432.0, 243.0];
        let least = BIG.pulled(at, [1.0, 1.0], [-900.0, -900.0]);
        assert!(near(least, [600.0, 400.0, 280.0, 157.5]), "{least:?}");
        let most = BIG.pulled(at, [1.0, 1.0], [2000.0, 2000.0]);
        assert!(
            (most[2] - 960.0).abs() < 0.1 && (most[3] - 540.0).abs() < 0.1,
            "{most:?}"
        );
        // The other corner stays.
        let top = BIG.pulled(at, [-1.0, -1.0], [-32.0, -18.0]);
        assert!(near(top, [568.0, 382.0, 464.0, 261.0]), "{top:?}");
        // At the edge it's pushed the other way, so it can grow there too.
        let pushed = BIG.pulled([1476.0, 825.0, 432.0, 243.0], [1.0, 1.0], [32.0, 18.0]);
        assert!(near(pushed, [1444.0, 807.0, 464.0, 261.0]), "{pushed:?}");
    }

    #[test]
    fn whats_kept_puts_it_back_in_any_window() {
        for shape in [SHAPE, 9.0 / 16.0, 21.0 / 9.0, 1.0] {
            let there = BIG.moved(BIG.rest(Kept::FIRST, shape), [-300.0, -200.0]);
            let kept = BIG.kept(there, Kept::FIRST);
            assert!(near(BIG.rest(kept, shape), there), "{shape}");
            assert!((kept.size - 360.0).abs() < 0.1);
            let [x, y, wide, tall] = SMALL.rest(kept, shape);
            assert!(x >= 10.0 && y >= 46.0 && x + wide <= 1270.1 && y + tall <= 710.1);
        }
        // One on its side covers as much as another.
        let [_, _, wide, tall] = BIG.rest(Kept::FIRST, 9.0 / 16.0);
        assert!((wide * tall - 432.0 * 243.0).abs() < 1.0 && tall > wide);
        // With no way to go, where it was is remembered.
        let full = Area {
            size: [100.0, 1000.0],
            ..SMALL
        };
        let there = full.rest(Kept::FIRST, SHAPE);
        assert_eq!(full.kept(there, Kept::FIRST).at[0], Kept::FIRST.at[0]);
    }
}
