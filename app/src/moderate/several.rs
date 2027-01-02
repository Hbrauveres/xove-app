//! Several people at once: whose streams stop, or who goes out of the room. Only those who show as chosen are ever sent.
use super::{Desk, Line, NOT_DONE, role_in};
use crate::{AppWindow, OneOf, Several, join::words, person::initials, rows::arrange};
use slint::{Global, ModelRc, VecModel};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};
use xove_core::{
    api::Problem,
    moderation::{self, Stops},
    people::shares,
    room::Code,
};

#[derive(Default)]
pub(super) struct Asked {
    /// What it's about while it's open.
    open: Cell<Option<What>>,
    chosen: RefCell<HashSet<Code>>,
    people: Rc<VecModel<OneOf>>,
    busy: Cell<bool>,
    /// Counts the times it was opened: an answer to one before changes nothing in this one.
    turn: Cell<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Stop,
    Disconnect,
}

impl What {
    /// Whether there's this to do to someone.
    fn is_for(self, line: &Line) -> bool {
        match self {
            Self::Stop => line.may.stop > 0,
            Self::Disconnect => line.may.disconnect,
        }
    }
}

impl Desk {
    pub(super) fn several(&self, window: &AppWindow) {
        let several = Several::get(window);
        several.set_people(ModelRc::from(self.0.several.people.clone()));
        let here = self.clone();
        several.on_opened(move || here.opens());
        let here = self.clone();
        several.on_closed(move || here.0.several.open.set(None));
        let here = self.clone();
        several.on_turn(move |code| here.turn(&code));
        let here = self.clone();
        several.on_turn_all(move || here.turn_all());
        let here = self.clone();
        several.on_go(move || here.go());
    }

    /// With everyone who is there now chosen. Whoever comes later isn't.
    fn opens(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let asked = &self.0.several;
        let what = if Several::get(&window).get_stops() {
            What::Stop
        } else {
            What::Disconnect
        };
        asked.open.set(Some(what));
        asked.busy.set(false);
        asked.turn.set(asked.turn.get().wrapping_add(1));
        *asked.chosen.borrow_mut() = self.for_it(what).into_iter().map(|line| line.code).collect();
        self.show_several(&window);
    }

    fn for_it(&self, what: What) -> Vec<Line> {
        let said = self.0.said.borrow();
        said.iter().filter(|line| what.is_for(line)).cloned().collect()
    }

    fn turn(&self, code: &str) {
        {
            let mut chosen = self.0.several.chosen.borrow_mut();
            if !chosen.remove(code) {
                chosen.insert(code.into());
            }
        }
        self.show_it();
    }

    fn turn_all(&self) {
        let Some(what) = self.0.several.open.get() else {
            return;
        };
        let all: HashSet<Code> = self.for_it(what).into_iter().map(|line| line.code).collect();
        {
            let mut chosen = self.0.several.chosen.borrow_mut();
            *chosen = if all.is_subset(&chosen) {
                HashSet::new()
            } else {
                all
            };
        }
        self.show_it();
    }

    fn show_it(&self) {
        if let Some(window) = self.0.window.upgrade() {
            self.show_several(&window);
        }
    }

    pub(super) fn show_several(&self, window: &AppWindow) {
        let (several, asked) = (Several::get(window), &self.0.several);
        several.set_may_stop(!self.for_it(What::Stop).is_empty());
        several.set_may_disconnect(!self.for_it(What::Disconnect).is_empty());
        several.set_busy(asked.busy.get());
        let Some(what) = asked.open.get() else { return };
        let lines = self.for_it(what);
        // They all left, or I may no longer. What's on its way closes it by itself.
        if lines.is_empty() {
            if !asked.busy.get() {
                several.set_closes(several.get_closes() + 1);
            }
            return;
        }
        // Someone who goes and comes back wasn't chosen by anyone.
        (asked.chosen.borrow_mut()).retain(|code| lines.iter().any(|line| line.code == *code));
        let chosen = asked.chosen.borrow();
        let (now, rooms) = (self.0.news.borrow(), self.0.rooms.borrow());
        let picture = |code: &str| {
            let known = now.mine().and_then(|room| rooms.get(room)?.members.as_ref());
            let member = known.and_then(|all| all.iter().find(|one| one.code == code));
            member.and_then(|one| one.picture.as_ref())
        };
        self.read_faces(lines.iter().filter_map(|line| picture(&line.code)));
        let faces = self.0.faces.borrow();
        let name = |code: &str| self.name_of(code).unwrap_or_default();
        let row = |line: &Line| {
            let name = name(&line.code);
            OneOf {
                code: line.code.as_str().into(),
                initials: initials(&name).into(),
                name: name.into(),
                picture: faces.get(picture(&line.code)),
                about: shares(&line.shares).unwrap_or_default().into(),
                on: chosen.contains(&line.code),
            }
        };
        let mut rows: Vec<OneOf> = lines.iter().map(row).collect();
        // As they stand beside it: who streams first, then as they came in.
        let inside = now.room.as_ref();
        let place = |code: &str| {
            let streams = inside.and_then(|room| room.streams.iter().position(|one| one.code == code));
            let here = inside.and_then(|room| room.here.iter().position(|one| one.code == code));
            (streams.unwrap_or(usize::MAX), here)
        };
        rows.sort_by_key(|one| place(&one.code));
        arrange(&asked.people, rows, |row| &row.code);
        several.set_chosen(chosen.len() as i32);
        let streams = lines.iter().filter(|line| chosen.contains(&line.code));
        several.set_streams(streams.map(|line| line.shares.len() as i32).sum());
    }

    fn go(&self) {
        let asked = &self.0.several;
        let (Some(what), Some(room)) = (asked.open.get(), self.here()) else {
            return;
        };
        let lines = self.for_it(what).into_iter();
        let chosen: Vec<Line> = {
            let chosen = asked.chosen.borrow();
            lines.filter(|line| chosen.contains(&line.code)).collect()
        };
        if chosen.is_empty() || asked.busy.replace(true) {
            return;
        }
        self.show_it();
        let names: Vec<(Code, String)> = chosen
            .iter()
            .map(|line| (line.code.clone(), self.name_of(&line.code).unwrap_or_default()))
            .collect();
        let turn = asked.turn.get();
        let (api, to) = (self.0.api.clone(), room.clone());
        let asking = self.0.work.spawn(async move {
            match what {
                What::Stop => {
                    let streams = chosen.iter().flat_map(|line| {
                        line.shares.iter().map(|kind| Stops {
                            code: line.code.clone(),
                            kind: Some(*kind),
                        })
                    });
                    api.stop_streams(&to, &streams.collect::<Vec<_>>()).await
                }
                What::Disconnect => {
                    let people: Vec<Code> = chosen.into_iter().map(|line| line.code).collect();
                    api.disconnect_all(&to, &people).await
                }
            }
        });
        self.later(async move |here| {
            let answer = asking.await.unwrap_or(Err(Problem::NotReached));
            here.say_several(what, &names, &answer);
            if here.0.rooms.borrow().contains_key(&room) && role_in(&here.0.news.borrow(), &room).is_some() {
                here.read(room);
            }
            let asked = &here.0.several;
            if asked.turn.get() != turn {
                return;
            }
            asked.busy.set(false);
            here.show_it();
            // Nobody answered: who was chosen stays.
            if answer != Err(Problem::NotReached)
                && asked.open.get().is_some()
                && let Some(window) = here.0.window.upgrade()
            {
                let several = Several::get(&window);
                several.set_closes(several.get_closes() + 1);
            }
        });
    }

    fn say_several(
        &self,
        what: What,
        names: &[(Code, String)],
        answer: &Result<moderation::Several, Problem>,
    ) {
        let toasts = &self.0.toasts;
        let moderation::Several { done, refused } = match answer {
            Ok(all) => all,
            Err(problem) => return toasts.bad(words(problem.clone(), NOT_DONE)),
        };
        let name = |code: &Code| {
            let one = names.iter().find(|(one, _)| one == code);
            one.map_or("", |(_, name)| name.as_str())
        };
        match (what, done.as_slice()) {
            // They were gone by then.
            (_, []) if !refused.is_empty() => {}
            (What::Stop, []) => toasts.note("Those streams had already ended"),
            (What::Disconnect, []) => toasts.note("They had already left"),
            (What::Stop, [one]) => toasts.good(format!("{}'s stream was stopped", name(one))),
            (What::Stop, all) => toasts.good(format!("{} streams were stopped", all.len())),
            (What::Disconnect, [one]) => toasts.good(format!("{} was disconnected", name(one))),
            (What::Disconnect, all) => toasts.good(format!("{} people were disconnected", all.len())),
        }
        let not = match what {
            What::Stop => "You can't stop the streams of",
            What::Disconnect => "You can't disconnect",
        };
        match refused.as_slice() {
            [] => {}
            [one] => toasts.bad(format!("{not} {}", name(one))),
            all => toasts.bad(format!("{not} {} of them", all.len())),
        }
    }
}

#[cfg(test)]
pub(super) fn listed(several: &Several) -> Vec<(String, bool)> {
    use slint::Model;
    let people = several.get_people();
    people.iter().map(|one| (one.name.into(), one.on)).collect()
}
