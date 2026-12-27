//! Everything the app knows right now, in one place.
use crate::{
    event::Event,
    room::{Change, Code, Room},
};
use serde::Deserialize;
use tokio::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Access {
    Member,
    /// Asked to be let in, and waits for the answer.
    Pending,
    Declined,
    /// Not asked, or a word from a newer API: either way, not a member.
    #[serde(other)]
    None,
}

/// Who is signed in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Me {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    #[serde(rename = "status")]
    pub access: Access,
}

/// Where I stand with the room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Seat {
    /// No seat and no place in the queue.
    #[default]
    Out,
    In,
    /// 1 is next.
    Waiting {
        place: u32,
    },
    /// A seat is held for me; `seconds` were left when the API said so.
    Offered {
        seconds: u32,
    },
    /// A word from a newer API.
    #[serde(other)]
    Unknown,
}

/// The connection to the API's events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Connecting,
    /// What is known is what is.
    Live,
    /// Lost, and trying again. What is known is as it was.
    Cut,
    /// Refused: too many Xovês open for this person. Trying again.
    TooMany,
    /// No session, or it ended. Nothing more is asked.
    SignedOut,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub link: Link,
    /// None until the API says, and when signed out.
    pub me: Option<Me>,
    pub seat: Seat,
    /// None until the API says, and for someone who isn't a member.
    pub room: Option<Room>,
    /// I asked to be in the room, here. My seat can also come from another Xovê of mine.
    pub entered: bool,
    /// Why the last thing I asked about my seat failed, safe to show.
    pub seat_problem: Option<String>,
    /// When the next try to connect is. None during a try, and while connected.
    pub again: Option<Instant>,
    /// It connected once, so there's something to show, whatever happens to the connection later.
    pub loaded: bool,
}

/// How far opening Xovê has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// The first try.
    First,
    /// It failed. `again` is when the next try is, or none during it.
    Lost { again: Option<Instant> },
    /// Too many Xovês are open for this person.
    TooMany { again: Option<Instant> },
    /// There's something to show, now and until Xovê is closed.
    Done,
}

impl Now {
    pub fn opening(&self) -> Opening {
        let again = self.again;
        match self.link {
            _ if self.loaded => Opening::Done,
            Link::Live | Link::SignedOut => Opening::Done,
            Link::Connecting => Opening::First,
            Link::Cut => Opening::Lost { again },
            Link::TooMany => Opening::TooMany { again },
        }
    }

    pub fn after(mut self, event: Event) -> Self {
        match event {
            Event::Snapshot(whole) => {
                (self.link, self.loaded) = (Link::Live, true);
                self.me = Some(whole.me);
                self.seat = whole.seat.unwrap_or_default();
                self.room = whole.room;
            }
            Event::Seat(seat) => self.seat = seat,
            Event::Access(access) => {
                if let Some(me) = &mut self.me {
                    me.access = access;
                }
                if access != Access::Member {
                    (self.seat, self.room) = (Seat::Out, None);
                }
            }
            Event::Room(change) => {
                if let (Change::Renamed { code, name, picture }, Some(me)) = (&change, &mut self.me)
                    && *code == me.code
                {
                    (me.name, me.picture) = (name.clone(), picture.clone());
                }
                self.room = self.room.map(|room| room.after(change));
            }
        }
        self
    }

    pub fn signed_out() -> Self {
        Self {
            link: Link::SignedOut,
            ..Self::default()
        }
    }
}
