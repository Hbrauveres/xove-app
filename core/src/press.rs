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
use crate::{now::Now, room::Code, sharing::Over};
use std::sync::atomic::{AtomicBool, Ordering};

/// One stay in one room, of one person, with the PC awake. Going out of it and back in is another one, and so is a seat
/// that was lost and given back, signing in again, and a time-out: during one there's no stay in any room. A cut isn't, nor an API that restarted and gives the seat back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stay {
    /// News can be missed in between, and this still tells.
    number: u64,
    /// How many of them ended because I left or signed out.
    left: u64,
    slept: u32,
    /// How many of them ended because I may send nothing for a while.
    timed_out: u64,
    me: Option<Code>,
    room: Option<Code>,
}

impl Stay {
    /// The one there is now, after this.
    pub(crate) fn then(mut self, now: &Now) -> Self {
        let silent = now.timed_out().is_some();
        let (me, room) = (
            now.me.as_ref().map(|me| &me.code),
            now.seated_in().filter(|_| !silent),
        );
        self.slept = now.slept;
        let same_person = self.me.as_ref() == me;
        if same_person && self.room.as_ref() == room {
            return self;
        }
        self.number += 1;
        if !same_person || (self.room.is_some() && now.wants != self.room) {
            self.left += 1;
        } else if silent {
            self.timed_out += 1;
        }
        (self.me, self.room) = (me.cloned(), room.cloned());
        self
    }

    /// The API took my seat, though it shows as mine until it answers whether I can have it again.
    pub(crate) fn is_lost(&mut self) {
        self.number += 1;
    }

    /// Why what was pressed in this one is over.
    pub(crate) fn ended(&self, now: &Now) -> Option<Over> {
        if *self == now.stay {
            None
        } else if self.left != now.stay.left || self.room != now.wants {
            Some(Over::Left)
        } else if self.slept != now.stay.slept {
            Some(Over::Slept)
        } else if self.timed_out != now.stay.timed_out {
            Some(Over::TimedOut)
        } else {
            Some(Over::NoSeat)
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

    /// Whether it still counts: I'm the same person, I haven't been out of that room since, and the PC hasn't slept.
    pub fn holds(&self, now: &Stay) -> bool {
        self.stay == *now
    }

    pub(crate) fn ended(&self, now: &Now) -> Option<Over> {
        self.stay.ended(now)
    }

    /// Where it was pressed.
    pub fn room(&self) -> Option<&Code> {
        self.stay.room.as_ref()
    }

    /// Whether this video is of the room it was pressed in. A test token's has no code.
    pub fn is_for(&self, room: Option<&Code>) -> bool {
        room.is_none() || room == self.stay.room.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::Seat;

    fn there(me: &str, room: &str) -> Now {
        let me = serde_json::json!({ "code": me, "name": me, "status": "MEMBER" });
        let mut now = Now {
            me: Some(serde_json::from_value(me).unwrap()),
            ..Now::default()
        };
        now.goes(room);
        now
    }

    impl Now {
        fn goes(&mut self, room: &str) {
            (self.wants, self.at, self.seat) = (Some(room.into()), Some(room.into()), Seat::In);
            self.follow_stay();
        }
    }

    #[test]
    fn a_press_counts_for_one_person_in_one_stay_in_one_room() {
        let first = there("ANA", "SOFA");
        let press = Gate::of_a_test().press("my screen", &first.stay);
        assert_eq!(*press.what(), "my screen");
        let bia = there("BIA", "SOFA").me;
        type Change<'a> = &'a dyn Fn(&mut Now);
        let changes: [(&str, Change, Over); 6] = [
            ("another room", &|now| now.goes("GAMES"), Over::Left),
            ("another person", &|now| now.me = bia.clone(), Over::Left),
            ("nobody", &|now| now.me = None, Over::Left),
            ("out", &|now| now.wants = None, Over::Left),
            (
                "the queue",
                &|now| now.seat = Seat::Waiting { place: 2 },
                Over::NoSeat,
            ),
            ("sleep", &|now| now.slept += 1, Over::Slept),
        ];
        for (what, change, over) in changes {
            let mut now = first.clone();
            now.follow_stay();
            assert!(press.holds(&now.stay), "nothing changed");
            change(&mut now);
            now.follow_stay();
            assert!(!press.holds(&now.stay), "{what}");
            assert_eq!(press.ended(&now), Some(over), "{what}");
            // Nobody looked in between.
            now.me = first.me.clone();
            now.goes("SOFA");
            assert!(!press.holds(&now.stay), "{what}, and back");
            assert_eq!(press.ended(&now), Some(over), "{what}, and back");
        }
        let (sofa, games) = ("SOFA".to_owned(), "GAMES".to_owned());
        assert!(press.is_for(Some(&sofa)) && press.is_for(None));
        assert!(!press.is_for(Some(&games)));
    }

    #[test]
    fn a_time_out_ends_what_was_pressed_and_nothing_pressed_in_it_counts() {
        let sofa = "SOFA".to_owned();
        let mut now = there("ANA", "SOFA");
        let room = serde_json::json!({ "code": "SOFA", "name": "Sofa", "picture": null });
        now.rooms = vec![serde_json::from_value(room).unwrap()];
        let gate = Gate::of_a_test();
        let press = gate.press("my screen", &now.stay);
        let times_out = |now: &mut Now, until: Option<&str>| {
            now.rooms[0].time_out = until.map(|until| crate::moderation::TimeOut {
                until: until.parse().unwrap(),
                reason: None,
            });
            now.follow_stay();
        };
        times_out(&mut now, Some("2027-01-02T12:00:00Z"));
        assert_eq!(press.ended(&now), Some(Over::TimedOut));
        let during = gate.press("my screen", &now.stay);
        assert!(!during.is_for(Some(&sofa)), "there's no room it's for");
        times_out(&mut now, None);
        assert_eq!(press.ended(&now), Some(Over::TimedOut), "it doesn't come back");
        assert!(!during.holds(&now.stay));
        assert!(gate.press("my screen", &now.stay).is_for(Some(&sofa)));
        // Left during one: nothing to say either.
        let press = gate.press("my screen", &now.stay);
        times_out(&mut now, Some("2027-01-02T12:00:00Z"));
        now.wants = None;
        now.follow_stay();
        assert!(!press.ended(&now).unwrap().is_said());
    }

    #[test]
    fn theres_one_gate() {
        assert!(Gate::only().is_some());
        assert!(Gate::only().is_none());
    }
}
