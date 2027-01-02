//! Lists on the screen that follow the news without being made again.
use crate::{
    AnyRoom, AskRow, HomeAsk, HomeEvent, InviteRow, Member, PageAccount, PageComment, PageName, PageRoom,
    RailRoom, RoomFace, Sanctioned,
};
use slint::{Model, ModelRc, SharedString, Timer, VecModel};
use std::time::Duration;

/// A little more than `Motion.leave`.
const LEAVES: Duration = Duration::from_millis(150);
/// The same for `PageSizes.sinks`.
const SINKS: Duration = Duration::from_millis(220);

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

/// A row of a list that people leave little by little: the window fades it out, and nothing in it can be pressed.
pub trait Row: Clone + 'static {
    fn key(&self) -> &SharedString;
    fn leaves(&mut self) -> &mut bool;
    /// How long it's on its way out.
    const LASTS: Duration = LEAVES;
}

macro_rules! rows_that_leave {
    ($($row:ty: $key:ident $(for $lasts:expr)?),*) => {$(
        impl Row for $row {
            fn key(&self) -> &SharedString {
                &self.$key
            }
            fn leaves(&mut self) -> &mut bool {
                &mut self.leaves
            }
            $(const LASTS: Duration = $lasts;)?
        }
    )*};
}
rows_that_leave!(AnyRoom: code, HomeAsk: id, HomeEvent: id, Member: code, AskRow: code, InviteRow: id, RailRoom: code, RoomFace: code,
    Sanctioned: code, PageComment: code for SINKS, PageRoom: code, PageAccount: id, PageName: name);

/// These rows, with those that were in the list and aren't any more still where they were, on their way out. They're
/// taken from it once they're out of sight, unless they're back by then. `still`: nothing moves, so they're gone at once.
pub fn and_who_leaves<T: Row>(list: &ModelRc<T>, mut rows: Vec<T>, still: bool) -> Vec<T> {
    if still {
        return rows;
    }
    let mut begin = Vec::new();
    for (at, mut gone) in list.iter().enumerate() {
        if rows.iter().all(|row| row.key() != gone.key()) {
            if !std::mem::replace(gone.leaves(), true) {
                begin.push(gone.key().clone());
            }
            rows.insert(at.min(rows.len()), gone);
        }
    }
    if !begin.is_empty() {
        let list = list.clone();
        Timer::single_shot(T::LASTS, move || {
            let list = made_here(&list);
            for at in (0..list.row_count()).rev() {
                let row = list.row_data(at);
                if row.is_some_and(|mut row| *row.leaves() && begin.contains(row.key())) {
                    list.remove(at);
                }
            }
        });
    }
    rows
}

/// The list these are kept in.
pub fn made_here<T: 'static>(list: &ModelRc<T>) -> &VecModel<T> {
    list.as_any().downcast_ref().expect("every list of rows is one")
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
