//! Where streams go when they're side by side: each as big as they all fit.

/// The shape of every tile and of the stage. A stream of another shape is whole inside it.
pub const SHAPE: f32 = 16.0 / 9.0;

const NEARLY: f32 = 0.9;

/// Tiles of one size, in rows, in the middle of their space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tiles {
    count: usize,
    columns: usize,
    space: [f32; 2],
    gap: f32,
    /// How wide and how tall each one is.
    pub tile: [f32; 2],
}

/// The biggest of this shape that fits here.
pub fn fit(space: [f32; 2], shape: f32) -> [f32; 2] {
    let wide = space[0].min(space[1] * shape).max(0.0);
    [wide, wide / shape]
}

impl Tiles {
    /// The biggest tiles there can be, or up to a tenth smaller with more of them beside each other: two are side by
    /// side on a stage where one over the other would be hardly bigger.
    pub fn new(count: usize, space: [f32; 2], gap: f32) -> Self {
        let tile = |columns: usize| {
            let part = |along: usize, whole: f32| (whole - gap * (along - 1) as f32) / along as f32;
            fit(
                [part(columns, space[0]), part(count.div_ceil(columns), space[1])],
                SHAPE,
            )
        };
        let most = (1..=count).map(|columns| tile(columns)[0]).fold(0.0, f32::max);
        let columns = (1..=count)
            .rev()
            .find(|columns| tile(*columns)[0] >= most * NEARLY);
        Self {
            count,
            columns: columns.unwrap_or_default(),
            space,
            gap,
            tile: columns.map(tile).unwrap_or_default(),
        }
    }

    /// The left and the top of one. A last row that isn't full is in the middle too.
    pub fn place(&self, index: usize) -> [f32; 2] {
        if self.columns == 0 {
            return [0.0; 2];
        }
        let (row, column) = (index / self.columns, index % self.columns);
        let rows = self.count.div_ceil(self.columns);
        let here = if row + 1 == rows {
            self.count - row * self.columns
        } else {
            self.columns
        };
        let from = |along: usize, all: usize, side: usize| {
            let whole = self.tile[side] * all as f32 + self.gap * (all - 1) as f32;
            (self.space[side] - whole) / 2.0 + (self.tile[side] + self.gap) * along as f32
        };
        [from(column, here, 0), from(row, rows, 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_as_the_drawings_has_the_drawings_grids() {
        let columns = |count| Tiles::new(count, [1140.0, 700.0], 8.0).columns;
        assert_eq!([1, 2, 3, 4, 5, 6, 9].map(columns), [1, 2, 2, 2, 3, 3, 3]);
        assert_eq!(
            Tiles::new(2, [600.0, 1000.0], 8.0).columns,
            1,
            "one over the other in a tall one"
        );
    }

    #[test]
    fn none_is_over_another_or_out_of_the_stage_and_no_grid_makes_them_much_bigger() {
        for space in [[1140.0, 700.0], [600.0, 1000.0], [2400.0, 500.0], [320.0, 180.0]] {
            for count in 1..=12 {
                let tiles = Tiles::new(count, space, 8.0);
                let [wide, tall] = tiles.tile;
                assert!((wide / tall - SHAPE).abs() < 0.001);
                let all: Vec<_> = (0..count).map(|index| tiles.place(index)).collect();
                for (index, [x, y]) in all.iter().enumerate() {
                    assert!(
                        *x >= -0.01
                            && *y >= -0.01
                            && x + wide <= space[0] + 0.01
                            && y + tall <= space[1] + 0.01
                    );
                    for [left, top] in &all[..index] {
                        assert!((x - left).abs() >= wide + 7.99 || (y - top).abs() >= tall + 7.99);
                    }
                }
                for columns in 1..=count {
                    let rows = count.div_ceil(columns) as f32;
                    let across = (space[0] - 8.0 * (columns as f32 - 1.0)) / columns as f32;
                    let down = (space[1] - 8.0 * (rows - 1.0)) / rows;
                    assert!(
                        across.min(down * SHAPE) * NEARLY <= wide + 0.01,
                        "{count} in {columns} columns"
                    );
                }
            }
        }
    }

    #[test]
    fn a_last_row_that_is_not_full_is_in_the_middle() {
        let tiles = Tiles::new(3, [1000.0, 600.0], 8.0);
        let middle = tiles.place(2)[0] + tiles.tile[0] / 2.0;
        assert!((middle - 500.0).abs() < 0.01);
    }

    #[test]
    fn nothing_and_no_room_are_nothing() {
        assert_eq!(Tiles::new(0, [100.0, 100.0], 8.0).place(0), [0.0; 2]);
        assert_eq!(Tiles::new(2, [0.0, 0.0], 8.0).tile, [0.0; 2]);
    }
}
