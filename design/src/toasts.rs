//! The line of toasts: one on screen at a time, the others waiting their turn.
use slint::Timer;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::Duration,
};

const GOOD: Duration = Duration::from_secs(3);
/// Bad news takes longer to read.
const BAD: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Toast {
    text: String,
    bad: bool,
}

/// What a window draws: the toast that's on, and how many wait behind it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnScreen {
    /// Empty when there's none.
    pub text: String,
    pub bad: bool,
    pub waiting: usize,
}

/// One for each window. A copy is the same line.
#[derive(Clone)]
pub struct ToastLine(Rc<Inner>);

struct Inner {
    /// The first one is on screen.
    line: RefCell<VecDeque<Toast>>,
    timer: Timer,
    /// Someone is on it. It may still be so for the next one, under the same mouse.
    held: Cell<bool>,
    draw: Box<dyn Fn(OnScreen)>,
}

impl ToastLine {
    /// `draw` puts what's on screen in the window, whenever that changes.
    pub fn new(draw: impl Fn(OnScreen) + 'static) -> Self {
        Self(Rc::new(Inner {
            line: RefCell::default(),
            timer: Timer::default(),
            held: Cell::default(),
            draw: Box::new(draw),
        }))
    }

    pub fn good(&self, text: impl Into<String>) {
        self.add(text.into(), false);
    }

    pub fn bad(&self, text: impl Into<String>) {
        self.add(text.into(), true);
    }

    /// The one on screen leaves, and the next takes its place.
    pub fn dismiss(&self) {
        self.0.line.borrow_mut().pop_front();
        if self.0.line.borrow().is_empty() {
            self.0.held.set(false);
        }
        self.start();
        self.draw();
    }

    /// While someone is on it, it stays. When they leave it, its time starts again.
    pub fn hold(&self, on: bool) {
        self.0.held.set(on);
        self.start();
    }

    fn add(&self, text: String, bad: bool) {
        let toast = Toast { text, bad };
        let first = {
            let mut line = self.0.line.borrow_mut();
            // The same thing twice in a row is said once.
            if toast.text.is_empty() || line.back() == Some(&toast) {
                return;
            }
            line.push_back(toast);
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
        let Some(bad) = self.0.line.borrow().front().map(|toast| toast.bad) else {
            return;
        };
        let line = Rc::downgrade(&self.0);
        self.0.timer.start(
            slint::TimerMode::SingleShot,
            if bad { BAD } else { GOOD },
            move || {
                if let Some(line) = line.upgrade() {
                    ToastLine(line).dismiss();
                }
            },
        );
    }

    fn draw(&self) {
        let on_screen = {
            let line = self.0.line.borrow();
            line.front().map_or_else(OnScreen::default, |toast| OnScreen {
                text: toast.text.clone(),
                bad: toast.bad,
                waiting: line.len() - 1,
            })
        };
        (self.0.draw)(on_screen);
    }
}
