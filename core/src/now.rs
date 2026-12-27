//! Everything the app knows right now, in one place.
use crate::{
    event::Event,
    room::{Change, Code, Room},
};
use serde::{Deserialize, Serialize};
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
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    #[serde(rename = "status")]
    pub access: Access,
    #[serde(default)]
    pub email: String,
    #[serde(flatten)]
    pub banner: Banner,
    /// "Is this you?" comes before going in.
    #[serde(default)]
    pub confirm: bool,
    /// A member who hasn't set up their profile yet.
    #[serde(default)]
    pub set_up: bool,
}

/// What someone's banner shows. Without a picture or colours of their own, it's drawn from their code.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Banner {
    #[serde(default, rename = "banner")]
    pub picture: Option<String>,
    #[serde(default, rename = "bannerColours")]
    pub colours: Option<Colours>,
    /// `colours`, when they show instead of a picture that's kept.
    #[serde(default, rename = "bannerShows")]
    pub shows: Option<String>,
    /// Shown in pixels in the desktop app. An older API doesn't know it: then it's off.
    #[serde(default, rename = "bannerPixels")]
    pub pixels: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Colours {
    #[serde(rename = "type", default)]
    pub kind: ColoursKind,
    pub colours: Vec<Dot>,
}

/// Both are drawn the same: `bars` is from a web app of before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColoursKind {
    #[default]
    Spots,
    Bars,
}

/// One colour and its place, all out of 100.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dot {
    pub colour: String,
    pub x: f64,
    pub y: f64,
    /// The API keeps whole ones.
    #[serde(serialize_with = "whole")]
    pub strength: f64,
}

impl Banner {
    /// The picture's address, when that's what shows.
    pub fn shown_picture(&self) -> Option<&str> {
        let colours = self.colours.is_some() && self.shows.as_deref() == Some("colours");
        self.picture.as_deref().filter(|_| !colours)
    }
}

/// Where I stand with the room.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn whole<S: serde::Serializer>(strength: &f64, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_u8(strength.round() as u8)
}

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

#[derive(Clone, Debug, Default, PartialEq)]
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
    /// Signed out because the API no longer takes the session, not because the person asked.
    pub session_ended: bool,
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
    /// Nobody is signed in.
    SignedOut,
    /// Someone is, and says it's them before going in.
    WhoIsIt,
    /// They aren't a member, and can ask to be. `declined`: they asked, and an admin said no.
    MayAsk { declined: bool },
    /// They asked, and wait for an admin.
    Asked,
    /// They're a member, and their profile comes first, once.
    SetUp,
    /// There's something to show, until they sign out.
    Done,
}

impl Now {
    pub fn opening(&self) -> Opening {
        let again = self.again;
        match self.link {
            Link::SignedOut => Opening::SignedOut,
            _ if self.loaded => self.first_steps(),
            Link::Live => self.first_steps(),
            Link::Connecting if self.asks_who() => Opening::WhoIsIt,
            Link::Connecting => Opening::First,
            Link::Cut => Opening::Lost { again },
            Link::TooMany => Opening::TooMany { again },
        }
    }

    /// What comes before the app, for whoever is new.
    fn first_steps(&self) -> Opening {
        match &self.me {
            Some(me) if me.access == Access::Member && me.set_up => Opening::SetUp,
            Some(me) if me.access == Access::Pending => Opening::Asked,
            Some(me) if me.access != Access::Member => Opening::MayAsk {
                declined: me.access == Access::Declined,
            },
            _ => Opening::Done,
        }
    }

    /// Waiting for the person to say it's them.
    pub fn asks_who(&self) -> bool {
        self.link == Link::Connecting && self.me.as_ref().is_some_and(|me| me.confirm)
    }

    pub fn after(mut self, event: Event) -> Self {
        match event {
            Event::Snapshot(whole) => {
                (self.link, self.loaded) = (Link::Live, true);
                // Events come only after they've said so.
                self.me = Some(Me {
                    confirm: false,
                    ..whole.me
                });
                self.seat = whole.seat.unwrap_or_default();
                self.room = whole.room;
            }
            Event::Seat(seat) => self.seat = seat,
            Event::Access(access) => {
                // Let in, a full picture comes right after: only that says whether the profile comes first.
                if let Some(me) = &mut self.me
                    && (access != Access::Member || me.access == Access::Member)
                {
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

    /// The banner as the API has it after I changed it. Nothing comes to say so.
    pub fn with_banner(&mut self, whose: &Code, banner: Banner) {
        if let Some(me) = self.me.as_mut().filter(|me| me.code == *whose) {
            me.banner = banner;
        }
    }

    pub fn signed_out(session_ended: bool) -> Self {
        Self {
            link: Link::SignedOut,
            session_ended,
            ..Self::default()
        }
    }
}
