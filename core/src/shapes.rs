//! How wide each stream is for its height, for the streams side by side. A shared window that's being resized has
//! another shape in every picture: only one that stays counts, or everything would move all the time.
use crate::{tiles::SHAPE, view::Which};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Another shape counts once it's been the same for this long.
pub const STAYS: Duration = Duration::from_millis(500);
/// Shapes this near are the same one: videos have even sides.
const NEAR: f32 = 0.01;

/// Whether they're the same one.
pub fn are_near(one: f32, other: f32) -> bool {
    (one / other - 1.0).abs() < NEAR
}

struct Shape {
    now: f32,
    next: Option<(f32, Instant)>,
}

#[derive(Default)]
pub struct Shapes(HashMap<Which, Shape>);

impl Shapes {
    pub fn of(&self, which: &Which) -> f32 {
        self.0.get(which).map_or(SHAPE, |shape| shape.now)
    }

    /// A picture of this shape came. The first one counts at the next `settle`.
    pub fn saw(&mut self, which: &Which, shape: f32, at: Instant) {
        let near = |other: f32| are_near(shape, other);
        let is_new = !self.0.contains_key(which);
        let last = self.0.entry(which.clone()).or_insert(Shape {
            now: SHAPE,
            next: None,
        });
        if near(last.now) {
            last.next = None;
        } else if last.next.is_none_or(|(next, _)| !near(next)) {
            let since = if is_new { at.checked_sub(STAYS) } else { None };
            last.next = Some((shape, since.unwrap_or(at)));
        }
    }

    /// One has another shape, which doesn't count yet.
    pub fn waits(&self) -> bool {
        self.0.values().any(|shape| shape.next.is_some())
    }

    /// Takes those that stayed. Whether any did.
    pub fn settle(&mut self, at: Instant) -> bool {
        let mut any = false;
        for shape in self.0.values_mut() {
            if let Some((next, _)) = shape
                .next
                .take_if(|(_, since)| at.saturating_duration_since(*since) >= STAYS)
            {
                shape.now = next;
                any = true;
            }
        }
        any
    }

    pub fn keep(&mut self, is_there: impl Fn(&Which) -> bool) {
        self.0.retain(|which, _| is_there(which));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::tests::which;

    #[test]
    fn the_first_shape_counts_at_once_and_a_usual_one_moves_nothing() {
        let (mut shapes, at) = (Shapes::default(), Instant::now());
        let (bia, leo) = (which("BIA screen"), which("LEO camera"));
        shapes.saw(&bia, SHAPE, at);
        assert!(!shapes.waits());
        shapes.saw(&leo, 0.5, at);
        assert!(shapes.waits());
        assert!(shapes.settle(at));
        assert_eq!((shapes.of(&bia), shapes.of(&leo)), (SHAPE, 0.5));
        shapes.keep(|which| *which == bia);
        assert_eq!(shapes.of(&leo), SHAPE);
    }

    #[test]
    fn a_window_thats_being_resized_counts_once_it_rests() {
        let (mut shapes, start) = (Shapes::default(), Instant::now());
        let bia = which("BIA screen");
        shapes.saw(&bia, SHAPE, start);
        let at = |millis| start + Duration::from_millis(millis);
        for step in 1..=10 {
            let shape = SHAPE - step as f32 * 0.05;
            shapes.saw(&bia, shape, at(step * 100));
            assert!(!shapes.settle(at(step * 100)));
        }
        let last = SHAPE - 0.5;
        shapes.saw(&bia, last, at(1300));
        assert!(!shapes.settle(at(1499)));
        assert!(shapes.settle(at(1500)));
        assert!((shapes.of(&bia) - last).abs() < 0.001);
        shapes.saw(&bia, SHAPE, at(1600));
        shapes.saw(&bia, last, at(1700));
        assert!(!shapes.settle(at(9000)), "it went back");
    }
}
