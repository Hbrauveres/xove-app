//! The line of toasts: one in front at a time, the others piled behind it, waiting their turn.
use crate::ToastKind;
use slint::{Model, Timer, VecModel};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::Duration,
};

const QUICK: Duration = Duration::from_secs(3);
/// A warning and bad news take longer to read.
const TO_READ: Duration = Duration::from_secs(6);
/// For the one that left to finish leaving. Longer than `Motion.pile`, in `tokens.slint`.
const LEAVES: Duration = Duration::from_millis(320);

/// A toast in the pile.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: i32,
    pub text: String,
    pub kind: ToastKind,
    /// 0 is the one in front, 1 the next; -1 has left the line, and is on its way out.
    pub place: i32,
}

/// Puts the pile in a window.
type Draw = Box<dyn Fn(&[Card])>;

/// One for each window. A copy is the same line.
#[derive(Clone)]
pub struct ToastLine(Rc<Inner>);

struct Inner {
    /// The first one is in front. `place` is given when they're drawn.
    line: RefCell<VecDeque<Card>>,
    leaving: RefCell<Vec<Card>>,
    last_id: Cell<i32>,
    timer: Timer,
    /// Someone is on it. It may still be so for the next one, under the same mouse.
    held: Cell<bool>,
    draw: Draw,
}

impl ToastLine {
    /// `draw` puts the pile in the window, whenever it changes. It comes from the back to the front.
    pub fn new(draw: impl Fn(&[Card]) + 'static) -> Self {
        Self(Rc::new(Inner {
            line: RefCell::default(),
            leaving: RefCell::default(),
            last_id: Cell::default(),
            timer: Timer::default(),
            held: Cell::default(),
            draw: Box::new(draw),
        }))
    }

    /// Says something that is neither good nor bad.
    pub fn note(&self, text: impl Into<String>) {
        self.add(text.into(), ToastKind::Note);
    }

    pub fn good(&self, text: impl Into<String>) {
        self.add(text.into(), ToastKind::Good);
    }

    /// It went on, but there's something to know.
    pub fn warning(&self, text: impl Into<String>) {
        self.add(text.into(), ToastKind::Warning);
    }

    pub fn bad(&self, text: impl Into<String>) {
        self.add(text.into(), ToastKind::Bad);
    }

    /// The one in front leaves, and the next takes its place.
    pub fn dismiss(&self) {
        let Some(gone) = self.0.line.borrow_mut().pop_front() else {
            return;
        };
        let id = gone.id;
        self.0.leaving.borrow_mut().push(Card { place: -1, ..gone });
        // Whoever was on the last one isn't on what comes later: it would never leave.
        if self.0.line.borrow().is_empty() {
            self.0.held.set(false);
        }
        self.start();
        self.draw();

        let inner = Rc::downgrade(&self.0);
        Timer::single_shot(LEAVES, move || {
            if let Some(inner) = inner.upgrade() {
                inner.leaving.borrow_mut().retain(|card| card.id != id);
                ToastLine(inner).draw();
            }
        });
    }

    /// While someone is on it, it stays. When they leave it, its time starts again.
    pub fn hold(&self, on: bool) {
        self.0.held.set(on);
        self.start();
    }

    fn add(&self, text: String, kind: ToastKind) {
        let first = {
            let mut line = self.0.line.borrow_mut();
            // The same thing twice in a row is said once, and has its whole time again.
            let again = line
                .back()
                .is_some_and(|last| last.text == text && last.kind == kind);
            if text.is_empty() {
                return;
            }
            if again {
                let shows = line.len() == 1;
                drop(line);
                if shows {
                    self.start();
                }
                return;
            }
            let id = self.0.last_id.get() + 1;
            self.0.last_id.set(id);
            let place = 0;
            line.push_back(Card {
                id,
                text,
                kind,
                place,
            });
            line.len() == 1
        };
        if first {
            self.start();
        }
        self.draw();
    }

    /// Its time, from the beginning, unless someone is on it.
    fn start(&self) {
        self.0.timer.stop();
        if self.0.held.get() {
            return;
        }
        let Some(kind) = self.0.line.borrow().front().map(|toast| toast.kind) else {
            return;
        };
        let line = Rc::downgrade(&self.0);
        let time = match kind {
            ToastKind::Note | ToastKind::Good => QUICK,
            ToastKind::Warning | ToastKind::Bad => TO_READ,
        };
        self.0.timer.start(slint::TimerMode::SingleShot, time, move || {
            if let Some(line) = line.upgrade() {
                ToastLine(line).dismiss();
            }
        });
    }

    fn draw(&self) {
        let pile: Vec<Card> = {
            let (line, leaving) = (self.0.line.borrow(), self.0.leaving.borrow());
            let waiting = (0..).zip(line.iter()).map(|(place, card)| Card {
                place,
                ..card.clone()
            });
            let mut pile: Vec<Card> = waiting.collect();
            pile.reverse();
            pile.extend(leaving.iter().rev().cloned());
            pile
        };
        (self.0.draw)(&pile);
    }
}

/// Changes only what changed in the window's list, so each toast on screen stays the same one and can move.
pub fn follow<T: Clone + 'static>(
    shown: &VecModel<T>,
    pile: &[Card],
    id: impl Fn(&T) -> i32,
    make: impl Fn(&Card) -> T,
) {
    for row in (0..shown.row_count()).rev() {
        let gone = |old: T| pile.iter().all(|card| card.id != id(&old));
        if shown.row_data(row).is_some_and(gone) {
            shown.remove(row);
        }
    }
    for (row, card) in pile.iter().enumerate() {
        if shown.row_data(row).is_some_and(|old| id(&old) == card.id) {
            shown.set_row_data(row, make(card));
        } else {
            shown.insert(row, make(card));
        }
    }
}
