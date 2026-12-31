//! Where streams go when they're side by side: each whole, in its own shape, and all of them as big as they can be.

/// The shape of a stream that isn't known yet, and of the stage.
pub const SHAPE: f32 = 16.0 / 9.0;

/// More than these are put in even rows: every way of cutting them would be too many to try.
const TRIED: usize = 8;
/// How much bigger another way has to be, of their middle size, to win over one more side by side, over rows and over
/// a last row that has no more than the others.
const BESIDE: f32 = 0.03;
const ROWS: f32 = 0.04;
const FALLS: f32 = 0.04;
/// Shapes this near are the same one.
const ALIKE: f32 = 0.02;

/// Left, top, width and height.
pub type Tile = [f32; 4];

/// The biggest of this shape that fits here.
pub fn fit(space: [f32; 2], shape: f32) -> [f32; 2] {
    let wide = space[0].min(space[1] * shape).max(0.0);
    [wide, wide / shape]
}

/// The place streams have, and what's between them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Space {
    pub size: [f32; 2],
    pub gap: f32,
    /// The right foot, which nothing covers: how wide and how tall.
    pub clear: [f32; 2],
}

/// Where each of these shapes goes, in their order. Every way of cutting them into rows or into columns is tried, and
/// the one with the biggest middle size wins: a big one never pays for a tiny one.
pub fn arrange(shapes: &[f32], space: Space) -> Vec<Tile> {
    best(shapes, space).map_or_else(|| vec![[0.0; 4]; shapes.len()], |(_, tiles)| tiles)
}

/// How streams were cut into rows or columns, to keep it while their place changes size.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    groups: Vec<usize>,
    rows: bool,
    /// All of them are above the foot that nothing covers.
    above: bool,
}

/// The one that wins here.
pub fn way(shapes: &[f32], space: Space) -> Option<Way> {
    best(shapes, space).map(|(way, _)| way)
}

/// The same way in another place. None: they don't fit there like that.
pub fn arrange_as(way: &Way, shapes: &[f32], space: Space) -> Option<Vec<Tile>> {
    if way.groups.iter().sum::<usize>() != shapes.len() {
        return None;
    }
    let cut = Cut {
        groups: &way.groups,
        rows: way.rows,
    };
    let foot = if way.above { space.clear[1] } else { 0.0 };
    let tiles = cut.lay(shapes, [space.size[0], space.size[1] - foot], space.gap)?;
    tiles.iter().all(|tile| is_clear(tile, space)).then_some(tiles)
}

fn best(shapes: &[f32], space: Space) -> Option<(Way, Vec<Tile>)> {
    if shapes.is_empty() {
        return None;
    }
    let above = [space.size[0], space.size[1] - space.clear[1]];
    let heights = if space.clear == [0.0; 2] {
        vec![space.size]
    } else {
        vec![space.size, above]
    };
    let mut best: Option<(f32, Way, Vec<Tile>)> = None;
    for groups in cuts(shapes.len()) {
        for rows in [true, false] {
            for (at, size) in heights.iter().enumerate() {
                let Some(tiles) = Cut {
                    groups: &groups,
                    rows,
                }
                .lay(shapes, *size, space.gap) else {
                    continue;
                };
                if !tiles.iter().all(|tile| is_clear(tile, space)) {
                    continue;
                }
                let score = score(&tiles, &groups, rows);
                if best.as_ref().is_none_or(|(last, ..)| score > last + 1e-5) {
                    let way = Way {
                        groups: groups.clone(),
                        rows,
                        above: at == 1,
                    };
                    best = Some((score, way, tiles));
                }
            }
        }
    }
    best.map(|(_, way, tiles)| (way, tiles))
}

fn is_clear([left, top, wide, tall]: &Tile, Space { size, clear, .. }: Space) -> bool {
    left + wide <= size[0] - clear[0] || top + tall <= size[1] - clear[1]
}

fn score(tiles: &[Tile], groups: &[usize], rows: bool) -> f32 {
    let areas = tiles.iter().map(|[_, _, wide, tall]| (wide * tall).max(1.0).ln());
    let middle = areas.sum::<f32>() / tiles.len() as f32;
    let widest = groups.iter().max().copied().unwrap_or_default();
    let beside = if rows { widest } else { groups.len() };
    let falls = groups.windows(2).all(|two| two[1] <= two[0]);
    let more = |is: bool, by: f32| if is { by } else { 0.0 };
    middle + BESIDE * beside as f32 + more(rows, ROWS) + more(falls, FALLS)
}

/// Every way of cutting this many, in order, into groups: how many are in each.
fn cuts(count: usize) -> Vec<Vec<usize>> {
    if count > TRIED {
        let even = |most: usize| {
            let mut left = count;
            std::iter::from_fn(move || {
                let here = left.min(most);
                left -= here;
                (here > 0).then_some(here)
            })
            .collect()
        };
        return (1..=count).map(even).collect();
    }
    let one = |cut: usize| {
        let mut groups = vec![1];
        for at in 0..count - 1 {
            match groups.last_mut() {
                Some(last) if cut >> at & 1 == 0 => *last += 1,
                _ => groups.push(1),
            }
        }
        groups
    };
    (0..1 << (count - 1)).map(one).collect()
}

struct Cut<'a> {
    groups: &'a [usize],
    /// The groups are rows, or else columns.
    rows: bool,
}

impl Cut<'_> {
    /// All in one row are as tall, and all in one column as wide.
    fn lay(&self, shapes: &[f32], size: [f32; 2], gap: f32) -> Option<Vec<Tile>> {
        let [along, across] = if self.rows { size } else { [size[1], size[0]] };
        // How long each one is, for how deep its group is.
        let long: Vec<f32> = shapes
            .iter()
            .map(|shape| if self.rows { *shape } else { 1.0 / shape })
            .collect();
        let mut from = 0;
        let groups: Vec<_> = self
            .groups
            .iter()
            .map(|count| {
                let group = from..from + count;
                from += count;
                group
            })
            .collect();
        let gaps = |count: usize| gap * (count - 1) as f32;
        let free = across - gaps(groups.len());
        let most: Vec<f32> = groups
            .iter()
            .map(|group| (along - gaps(group.len())) / long[group.clone()].iter().sum::<f32>())
            .collect();
        if free <= 0.0 || most.iter().any(|most| *most <= 0.0) {
            return None;
        }
        let deepest = level(&most, free);
        let mut deep: Vec<f32> = most.iter().map(|most| most.min(deepest)).collect();
        even(&mut deep, &groups, shapes);

        let mut tiles = Vec::with_capacity(shapes.len());
        let mut top = (across - deep.iter().sum::<f32>() - gaps(groups.len())) / 2.0;
        for (group, deep) in groups.iter().zip(&deep) {
            let whole = long[group.clone()].iter().sum::<f32>() * deep + gaps(group.len());
            let mut left = (along - whole) / 2.0;
            for long in &long[group.clone()] {
                let long = long * deep;
                tiles.push(if self.rows {
                    [left, top, long, *deep]
                } else {
                    [top, left, *deep, long]
                });
                left += long + gap;
            }
            top += deep + gap;
        }
        Some(tiles)
    }
}

/// How deep the groups can be for all of them to fit, when some can't be that deep.
fn level(most: &[f32], free: f32) -> f32 {
    let mut order = most.to_vec();
    order.sort_by(f32::total_cmp);
    let mut left = free;
    for (at, most) in order.iter().enumerate() {
        let each = left / (order.len() - at) as f32;
        if *most >= each {
            return each;
        }
        left -= most;
    }
    order.last().copied().unwrap_or_default()
}

/// Two streams of one shape are as big as each other: a bigger one would say that it matters more.
fn even(deep: &mut [f32], groups: &[std::ops::Range<usize>], shapes: &[f32]) {
    let alike = |one: f32, other: f32| (one / other - 1.0).abs() < ALIKE;
    // A smaller group can make another one smaller, and that one the next.
    for _ in 0..groups.len() {
        for one in 0..groups.len() {
            for other in 0..groups.len() {
                let shared = groups[one]
                    .clone()
                    .any(|a| groups[other].clone().any(|b| alike(shapes[a], shapes[b])));
                if shared {
                    deep[one] = deep[one].min(deep[other]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TALL: f32 = 9.0 / 16.0;
    const WIDE: f32 = 21.0 / 9.0;

    fn space(size: [f32; 2]) -> Space {
        Space {
            size,
            gap: 8.0,
            clear: [0.0; 2],
        }
    }

    /// How many are level with each other, from the top.
    fn rows(tiles: &[Tile]) -> Vec<usize> {
        let mut middles: Vec<(f32, usize)> = Vec::new();
        for [_, top, _, tall] in tiles {
            let middle = top + tall / 2.0;
            match middles.iter_mut().find(|(at, _)| (*at - middle).abs() < 1.0) {
                Some((_, count)) => *count += 1,
                None => middles.push((middle, 1)),
            }
        }
        middles.iter().map(|(_, count)| *count).collect()
    }

    #[test]
    fn a_stage_as_the_drawings_has_the_drawings_grids() {
        let grid = |count| rows(&arrange(&vec![SHAPE; count], space([1246.0, 860.0])));
        assert_eq!(grid(1), [1]);
        assert_eq!(grid(2), [1, 1], "one over the other is much bigger");
        assert_eq!(grid(3), [2, 1]);
        assert_eq!(grid(4), [2, 2]);
        assert_eq!(grid(5), [2, 2, 1]);
        assert_eq!(grid(6), [2, 2, 2]);
    }

    #[test]
    fn one_way_can_be_kept_in_another_place() {
        let shapes = [SHAPE; 3];
        let [wide, tall] = [space([1600.0, 500.0]), space([700.0, 900.0])];
        let kept = way(&shapes, wide).unwrap();
        assert_ne!(way(&shapes, tall), Some(kept.clone()), "another one wins there");
        assert_eq!(arrange_as(&kept, &shapes, wide), Some(arrange(&shapes, wide)));
        let there = arrange_as(&kept, &shapes, tall).unwrap();
        assert_eq!(rows(&there), [3], "and it's still one row");
        assert_eq!(arrange_as(&kept, &[SHAPE; 2], tall), None);
    }

    #[test]
    fn no_even_grid_would_make_them_much_bigger() {
        let mut worst = 1.0_f32;
        let sizes = (3..=25)
            .step_by(2)
            .flat_map(|wide| (3..=14).step_by(2).map(move |tall| [wide, tall]));
        for size in sizes.map(|size| size.map(|side| side as f32 * 100.0)) {
            for count in 1..=12_usize {
                let wide = |across: usize| {
                    let down = count.div_ceil(across) as f32;
                    let across = across as f32;
                    let here = [
                        (size[0] - 8.0 * (across - 1.0)) / across,
                        (size[1] - 8.0 * (down - 1.0)) / down,
                    ];
                    fit(here, SHAPE)[0]
                };
                let best = (1..=count).map(wide).fold(0.0, f32::max);
                let ours = arrange(&vec![SHAPE; count], space(size));
                for [_, _, wide, _] in ours {
                    worst = worst.min(wide / best);
                }
            }
        }
        assert!(worst > 0.97, "{worst}");
    }

    #[test]
    fn narrow_ones_are_a_pile_and_wide_ones_a_row() {
        let all = |count, size| rows(&arrange(&vec![SHAPE; count], space(size)));
        assert_eq!(all(3, [570.0, 1000.0]), [1, 1, 1]);
        assert_eq!(all(4, [570.0, 1000.0]), [1, 1, 1, 1]);
        assert_eq!(all(3, [2400.0, 500.0]), [3]);
    }

    #[test]
    fn each_has_its_own_shape_and_none_is_over_another_or_out_of_the_place() {
        let mixed = [
            SHAPE, TALL, WIDE, SHAPE, 1.0, TALL, SHAPE, WIDE, SHAPE, 1.0, SHAPE,
        ];
        for size in [[1140.0, 700.0], [600.0, 1000.0], [2400.0, 500.0], [320.0, 180.0]] {
            for count in 1..=mixed.len() {
                let tiles = arrange(&mixed[..count], space(size));
                assert_eq!(tiles.len(), count);
                for (at, [left, top, wide, tall]) in tiles.iter().enumerate() {
                    assert!((wide / tall / mixed[at] - 1.0).abs() < 0.001);
                    assert!(*left >= -0.1 && *top >= -0.1);
                    assert!(left + wide <= size[0] + 0.1 && top + tall <= size[1] + 0.1);
                    for [x, y, w, h] in &tiles[..at] {
                        let beside = left + 0.1 >= x + w + 8.0 || x + 0.1 >= left + wide + 8.0;
                        let under = top + 0.1 >= y + h + 8.0 || y + 0.1 >= top + tall + 8.0;
                        assert!(beside || under, "{count} in {size:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn those_of_one_shape_are_as_big_as_each_other() {
        for shapes in [
            &[SHAPE, SHAPE, SHAPE][..],
            &[SHAPE, TALL, SHAPE],
            &[WIDE, SHAPE, SHAPE, TALL, SHAPE],
        ] {
            let tiles = arrange(shapes, space([1246.0, 860.0]));
            let size = |at: usize| tiles[at][2];
            let first = shapes.iter().position(|shape| *shape == SHAPE).unwrap();
            for at in 0..shapes.len() {
                if shapes[at] == SHAPE {
                    assert!((size(at) - size(first)).abs() < 0.1, "{shapes:?}");
                }
            }
        }
    }

    #[test]
    fn a_tall_one_is_as_tall_as_the_place_with_the_wide_one_beside_it() {
        let [[_, _, wide, _], [left, _, _, tall]] = arrange(&[SHAPE, TALL], space([1246.0, 860.0]))[..]
        else {
            panic!("both are there");
        };
        assert!((tall - 860.0).abs() < 0.1);
        assert!((left - wide - 8.0).abs() < 0.1);
    }

    #[test]
    fn nothing_covers_the_right_foot() {
        let place = Space {
            clear: [128.0, 46.0],
            ..space([1246.0, 860.0])
        };
        for count in 1..=12_usize {
            for [left, top, wide, tall] in arrange(&vec![SHAPE; count], place) {
                assert!(
                    left + wide <= 1246.0 - 128.0 || top + tall <= 860.0 - 46.0,
                    "{count}"
                );
            }
        }
    }

    #[test]
    fn nothing_and_no_room_are_nothing() {
        assert!(arrange(&[], space([100.0, 100.0])).is_empty());
        assert_eq!(arrange(&[SHAPE; 2], space([0.0, 0.0])), [[0.0; 4]; 2]);
    }
}
