//! The one way to a capture: a press in Xovê's own window. Whatever captures, a screen or its sound today and a camera or
//! a voice later, asks for a [`Press`], and only the window's [`Gate`] makes one. No link, no word this program was opened
//! with, no news of the API and nothing from the video server can.
//!
//! A press can't be made without the gate:
//! ```compile_fail,E0451
//! use xove_core::{now::Now, press::Press};
//! let press = Press { what: "my screen", stay: Now::default().stay };
//! ```
//! nor the gate itself:
//! ```compile_fail,E0423
//! let gate = xove_core::press::Gate(());
//! ```
//! nor one press out of another:
//! ```compile_fail,E0599
//! fn again(press: &xove_core::press::Press<u8>) -> xove_core::press::Press<u8> { press.clone() }
//! ```
use crate::room::Code;
use std::sync::atomic::{AtomicBool, Ordering};

/// One stay in one room, of one person. Going out of it and back in is another one, and so is signing in again. A
/// connection that comes back to the same seat is still the same one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stay {
    number: u64,
    me: Option<Code>,
    room: Option<Code>,
}

impl Stay {
    /// The one after this, unless nothing changed. News can be missed in between, and the number still tells.
    pub(crate) fn then(self, me: Option<&Code>, room: Option<&Code>) -> Self {
        if (self.me.as_ref(), self.room.as_ref()) == (me, room) {
            return self;
        }
        Self {
            number: self.number + 1,
            me: me.cloned(),
            room: room.cloned(),
        }
    }
}

/// Makes presses. There's one in the program, and the window keeps it.
pub struct Gate(());

impl Gate {
    /// None when someone has it already.
    pub fn only() -> Option<Self> {
        static TAKEN: AtomicBool = AtomicBool::new(false);
        (!TAKEN.swap(true, Ordering::Relaxed)).then_some(Self(()))
    }

    /// A test has a window of its own, beside those of the others.
    #[cfg(any(test, feature = "testing"))]
    pub fn of_a_test() -> Self {
        Self(())
    }

    /// Only for what a person has just pressed: this, in the stay where it was shown to them.
    pub fn press<T>(&self, what: T, stay: &Stay) -> Press<T> {
        Press {
            what,
            stay: stay.clone(),
        }
    }
}

/// The person at this PC pressed to capture this, in this stay. It can't be copied.
#[derive(Debug)]
pub struct Press<T> {
    what: T,
    stay: Stay,
}

impl<T> Press<T> {
    pub fn what(&self) -> &T {
        &self.what
    }

    /// Whether it still counts: I'm the same person, and haven't been out of that room since.
    pub fn holds(&self, now: &Stay) -> bool {
        self.stay == *now
    }

    /// Whether this video is of the room it was pressed in. A test token's has no code.
    pub fn is_for(&self, room: Option<&Code>) -> bool {
        room.is_none() || room == self.stay.room.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_counts_for_one_person_in_one_stay_in_one_room() {
        let code = |name: &str| Some(name.to_owned());
        let (ana, bia, sofa, games) = (code("ANA"), code("BIA"), code("SOFA"), code("GAMES"));
        let there = Stay::default().then(ana.as_ref(), sofa.as_ref());
        let press = Gate::of_a_test().press("my screen", &there);
        assert_eq!(*press.what(), "my screen");
        let then = |me: &Option<Code>, room: &Option<Code>| there.clone().then(me.as_ref(), room.as_ref());
        assert!(press.holds(&then(&ana, &sofa)), "nothing changed");
        assert!(!press.holds(&then(&ana, &games)), "another room");
        assert!(!press.holds(&then(&bia, &sofa)), "another person");
        for (me, room) in [(&ana, &None), (&None, &None), (&ana, &games), (&bia, &sofa)] {
            let back = then(me, room).then(ana.as_ref(), sofa.as_ref());
            assert!(!press.holds(&back), "{me:?} {room:?}, and back");
        }
        assert!(press.is_for(sofa.as_ref()) && press.is_for(None));
        assert!(!press.is_for(games.as_ref()));
    }

    #[test]
    fn theres_one_gate() {
        assert!(Gate::only().is_some());
        assert!(Gate::only().is_none());
    }
}
