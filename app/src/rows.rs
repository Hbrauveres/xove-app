//! Lists on the screen that follow the news without being made again.
use slint::{Model, SharedString, VecModel};

/// Makes the list these rows, touching only what's different: a row that stays keeps its place on the screen, and the
/// keyboard.
pub fn arrange<T: Clone + PartialEq + 'static>(
    model: &VecModel<T>,
    rows: Vec<T>,
    code: impl Fn(&T) -> &SharedString,
) {
    arrange_by(model, rows, code, T::eq);
}

/// The same, for rows with lists in them: to Slint two lists are never equal, so `same` says when two rows are.
pub fn arrange_by<T: Clone + 'static>(
    model: &VecModel<T>,
    rows: Vec<T>,
    code: impl Fn(&T) -> &SharedString,
    same: impl Fn(&T, &T) -> bool,
) {
    let place = |there: T| rows.iter().position(|row| code(row) == code(&there));
    let stay = in_a_row(&model.iter().map(place).collect::<Vec<_>>());
    for at in (0..model.row_count()).rev().filter(|at| !stay.contains(at)) {
        model.remove(at);
    }
    for (at, row) in rows.into_iter().enumerate() {
        match model.row_data(at) {
            Some(there) if code(&there) == code(&row) => {
                if !same(&there, &row) {
                    model.set_row_data(at, row);
                }
            }
            _ => model.insert(at, row),
        }
    }
}

/// Which ones are already in order among themselves: as many as can be. None is one that goes.
fn in_a_row(places: &[Option<usize>]) -> Vec<usize> {
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (at, place) in places.iter().enumerate() {
        let before = runs
            .iter()
            .filter(|run| run.last().is_none_or(|last| places[*last] < *place));
        let mut run = before.max_by_key(|run| run.len()).cloned().unwrap_or_default();
        if place.is_some() {
            run.push(at);
        }
        runs.push(run);
    }
    runs.into_iter().max_by_key(Vec::len).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_room_that_moved_leaves_its_place() {
        for (places, stay) in [
            (vec![Some(0), Some(1), Some(2)], vec![0, 1, 2]),
            (vec![None, Some(0), Some(1)], vec![1, 2]),
            (vec![Some(2), Some(0), Some(1)], vec![1, 2]),
            (vec![Some(1), Some(2), Some(0)], vec![0, 1]),
            (vec![None], vec![]),
            (vec![], vec![]),
        ] {
            assert_eq!(in_a_row(&places), stay, "{places:?}");
        }
    }
}
