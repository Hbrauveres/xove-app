//! Where the streams on the stage are. The window asks for it while it draws, and the videos come at that size.
use std::cell::{Cell, RefCell};
use xove_core::tiles::{SHAPE, Space, Tile, Way, arrange, arrange_as, fit, way};

#[derive(Default)]
pub struct Grid {
    /// Of those on the stage. None: I only look at one, and nobody told me its shape.
    shapes: RefCell<Option<Vec<f32>>>,
    /// The last answer: everything on the stage asks the same.
    last: RefCell<Option<(Space, Vec<Tile>)>>,
    turn: Cell<i32>,
    /// While the window's edge is held they stay in the rows they're in, only bigger or smaller.
    kept: RefCell<Option<Way>>,
    held: Cell<bool>,
}

impl Grid {
    /// The new turn, when they aren't as they were.
    pub fn set(&self, shapes: Option<Vec<f32>>) -> Option<i32> {
        if *self.shapes.borrow() == shapes {
            return None;
        }
        *self.shapes.borrow_mut() = shapes;
        *self.kept.borrow_mut() = None;
        Some(self.again())
    }

    fn again(&self) -> i32 {
        *self.last.borrow_mut() = None;
        self.turn.set(self.turn.get().wrapping_add(1));
        self.turn.get()
    }

    /// The new turn, when they were let go and take the best places again.
    pub fn hold(&self, held: bool) -> Option<i32> {
        if held == self.held.replace(held) {
            return None;
        }
        *self.kept.borrow_mut() = None;
        if !held {
            return Some(self.again());
        }
        // As they are now.
        if let (Some((space, _)), Some(shapes)) = (&*self.last.borrow(), &*self.shapes.borrow()) {
            *self.kept.borrow_mut() = way(shapes, *space);
        }
        None
    }

    pub fn tile(&self, place: usize, space: Space) -> Tile {
        let mut last = self.last.borrow_mut();
        if last.as_ref().is_none_or(|(of, _)| *of != space) {
            *last = Some((space, self.lay(space)));
        }
        let tiles = last
            .as_ref()
            .map(|(_, tiles)| tiles.as_slice())
            .unwrap_or_default();
        tiles.get(place).or(tiles.first()).copied().unwrap_or_default()
    }

    /// How far to the right they go.
    pub fn end(&self, space: Space) -> f32 {
        let first = self.tile(0, space);
        let last = self.last.borrow();
        let tiles = last.as_ref().map(|(_, tiles)| tiles.as_slice());
        let all = tiles.unwrap_or_default().iter().chain([&first]);
        all.map(|[left, _, wide, _]| left + wide).fold(0.0, f32::max)
    }

    /// All of them, in another measure than the window's.
    pub fn lay(&self, space: Space) -> Vec<Tile> {
        if let Some(shapes) = &*self.shapes.borrow() {
            let kept = self.kept.borrow();
            let as_they_are = kept.as_ref().and_then(|way| arrange_as(way, shapes, space));
            return as_they_are.unwrap_or_else(|| arrange(shapes, space));
        }
        let [wide, tall] = fit(space.size, SHAPE);
        let [left, top] = [space.size[0] - wide, space.size[1] - tall].map(|free| free / 2.0);
        vec![[left, top, wide, tall]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_in_the_middle_and_many_have_their_own_shapes() {
        let grid = Grid::default();
        let space = Space {
            size: [1600.0, 1000.0],
            gap: 0.0,
        };
        assert_eq!(grid.tile(0, space), [0.0, 50.0, 1600.0, 900.0]);
        assert_eq!(grid.set(None), None);
        assert_eq!(grid.set(Some(vec![1.0])), Some(1));
        assert_eq!(grid.tile(0, space), [300.0, 0.0, 1000.0, 1000.0]);
        assert_eq!(grid.end(space), 1300.0);
        assert_eq!(grid.set(Some(vec![1.0])), None, "nothing is new");
    }

    #[test]
    fn they_keep_their_rows_until_the_edge_is_let_go() {
        let grid = Grid::default();
        grid.set(Some(vec![SHAPE; 3]));
        let space = |size| Space {
            size,
            gap: 8.0,
        };
        let (wide, tall) = (space([1600.0, 500.0]), space([700.0, 900.0]));
        let tops = |space| [0, 1, 2].map(|place| grid.tile(place, space)[1].round());
        let one_row = |tops: [f32; 3]| tops.iter().all(|top| *top == tops[0]);
        assert!(one_row(tops(wide)));
        assert_eq!(grid.hold(true), None);
        assert!(one_row(tops(tall)));
        assert_eq!(grid.hold(false), Some(2));
        assert!(!one_row(tops(tall)));
    }
}
