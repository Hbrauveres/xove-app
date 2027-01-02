//! Everything the app knows right now, in one place.
use crate::{
    admin::{Kept, Restriction},
    event::{Event, Silenced, Tell},
    moderation::TimeOut,
    press::Stay,
    profile::Profile,
    room::{Change, Code, Kind, Room, if_known},
    rooms::{MyRoom, Role},
    stills::Wanted,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
    /// One of Xovê's admins.
    #[serde(default)]
    pub admin: bool,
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
    /// None too for what this app can't read: it's drawn from their code then.
    #[serde(default, rename = "bannerColours", deserialize_with = "if_known")]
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
    Bars,
    /// Or a word from a newer API.
    #[default]
    #[serde(other)]
    Spots,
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

#[allow(clippy::trivially_copy_pass_by_ref)]
fn whole<S: serde::Serializer>(strength: &f64, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_u8(strength.round() as u8)
}

/// Where I stand with a room.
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

/// Something about a seat that failed: only that room's page says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatProblem {
    pub room: Code,
    /// Safe to show.
    pub why: String,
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

const MOST_TOLD: usize = 8;

/// Counts: what sends one of them remembers how often it was when it began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Silences {
    pub microphone: u32,
    pub sound: u32,
    screen: u32,
    camera: u32,
}

impl Silences {
    pub fn stream(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Screen => self.screen,
            Kind::Camera => self.camera,
        }
    }

    fn again(&mut self, what: Silenced) {
        let count = match what {
            Silenced::Microphone => &mut self.microphone,
            Silenced::Sound => &mut self.sound,
            Silenced::Stream(Kind::Screen) => &mut self.screen,
            Silenced::Stream(Kind::Camera) => &mut self.camera,
        };
        *count += 1;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub link: Link,
    /// None until the API says, and when signed out.
    pub me: Option<Me>,
    /// The rooms I'm a member of, in the order I came into them.
    pub rooms: Vec<MyRoom>,
    /// Goes up when who is in one of my rooms may have changed: whoever shows them reads them again.
    pub members_news: u32,
    /// The same, when who is banned from a room I look after, or timed out in it, may have changed.
    pub bans_news: u32,
    /// How often each thing I send was ended by whoever looks after the room I'm in. Whoever sends it ends it here too.
    pub silenced: Silences,
    /// The same, when someone's profile may have changed.
    pub profile_news: u32,
    /// The same, when what's written on someone's profile may have changed.
    pub comments_news: u32,
    /// The same, when what happened earlier in my rooms may have changed.
    pub earlier_news: u32,
    /// The last things said to me once, each with its number: whoever says them remembers the last one it said.
    pub told: Vec<(u32, Tell)>,
    /// The rooms whose ban was told here. The API says each again until it hears that it was.
    pub banned_from: Vec<Code>,
    /// The room I chose here, and want to be in.
    pub wants: Option<Code>,
    /// The room I was in here when I chose that one. It's still mine until the API lets me into the other.
    pub before: Option<Code>,
    /// The room the API has me in, which another Xovê of mine may have chosen. `seat` and `room` are about it.
    pub at: Option<Code>,
    pub seat: Seat,
    /// What goes on in it. Only with a seat.
    pub room: Option<Room>,
    /// Why the last thing I asked about my seat failed.
    pub seat_problem: Option<SeatProblem>,
    /// The room I asked to go out of. Until the API answers, my seat or my place there is still mine for it.
    pub leaving: Option<Code>,
    /// I took the seat held for me, and the API hasn't answered yet.
    pub accepting: bool,
    /// My seat shows as mine, but the API hasn't given it back yet: it lost it, or I may have been moved.
    pub unconfirmed: bool,
    /// When the next try to connect is. None during a try, and while connected.
    pub again: Option<Instant>,
    /// Goes up when the PC goes to sleep and when it wakes up: no connection from before is worth anything.
    pub slept: u32,
    /// It connected once, so there's something to show, whatever happens to the connection later.
    pub loaded: bool,
    /// Signed out because the API no longer takes the session, not because the person asked.
    pub session_ended: bool,
    /// The last time the API asked for small pictures of my screen, or of my camera.
    pub still_wanted: HashMap<Kind, Wanted>,
    /// Who I am and the room I'm seated in, and whether that's still since the same moment. A share belongs to it.
    pub stay: Stay,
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
                // None: I'm not a member any more, and that's what is said.
                let still = whole.rooms.is_some();
                let before = std::mem::replace(&mut self.rooms, whole.rooms.unwrap_or_default());
                let missed = if still { whole.bans } else { vec![] };
                // Gone while nothing was heard. Someone else's rooms were never here: a sign out forgets them.
                for room in before.into_iter().filter(|_| still) {
                    match self.rooms.iter().find(|mine| mine.code == room.code) {
                        Some(mine) => {
                            let (role, restriction) = (mine.role, mine.restriction.clone());
                            self.tell_restriction(&room, restriction);
                            self.tell_role(room, role, false);
                        }
                        None => match missed.iter().find(|ban| ban.code == room.code) {
                            Some(ban) => {
                                self.banned_from.push(room.code.clone());
                                self.tell(Tell::Banned {
                                    room: room.code,
                                    name: room.name,
                                    picture: room.picture,
                                    why: ban.why.clone(),
                                });
                            }
                            None => self.tell(Tell::Gone {
                                room: room.code,
                                name: room.name,
                            }),
                        },
                    }
                }
                let mine = &self.rooms;
                self.banned_from
                    .retain(|code| !mine.iter().any(|room| room.code == *code));
                for ban in missed {
                    if !self.banned_from.contains(&ban.code) {
                        self.banned_from.push(ban.code.clone());
                        self.tell(Tell::BannedBefore(ban));
                    }
                }
                self.members_news += 1;
                self.profile_news += 1;
                self.comments_news += 1;
                self.earlier_news += 1;
                self.go_out();
                if let Some(inside) = whole.inside {
                    self.stand(&inside.room, inside.seat);
                    self.room = inside.view;
                }
            }
            Event::Seat {
                room,
                seat,
                disconnected,
                by_admin,
                ..
            } => {
                // Another Xovê of mine was in it: that one says so. A room that closes says it for everyone.
                let closes = by_admin && self.is_closed(&room);
                if disconnected
                    && !closes
                    && self.at.as_ref() == Some(&room)
                    && self.wants.as_ref() == Some(&room)
                {
                    self.tell(Tell::Disconnected {
                        room: room.clone(),
                        by_admin,
                    });
                }
                self.stand(&room, seat);
            }
            Event::TimeOut { room, time_out } => {
                if let Some(mine) = self.rooms.iter_mut().find(|mine| mine.code == room) {
                    mine.time_out.clone_from(&time_out);
                    if let Some(TimeOut { until, .. }) = time_out {
                        self.tell(Tell::TimedOut { room, until });
                    }
                }
            }
            // Another Xovê of mine sends it when I'm not in there: that one hears it too.
            Event::Silenced { room, what, by_admin } => {
                if self.seated_in() == Some(&room) {
                    self.silenced.again(what);
                    self.tell(Tell::Silenced { what, by_admin });
                }
            }
            Event::Bans => self.bans_news += 1,
            // The chat keeps it: nothing else shows it.
            Event::Chat(_) => {}
            Event::StillWanted(wanted) => {
                if let Some(kind) = wanted.kind {
                    let number = self.still_wanted.get(&kind).map_or(1, |before| before.number + 1);
                    self.still_wanted.insert(kind, Wanted { number, ..wanted });
                }
            }
            Event::MyRoom { room, by_admin } => {
                match self.rooms.iter_mut().find(|mine| mine.code == room.code) {
                    Some(mine) => {
                        let (role, restriction) = (room.role, room.restriction.clone());
                        let before = std::mem::replace(mine, room);
                        self.tell_restriction(&before, restriction);
                        self.tell_role(before, role, by_admin);
                    }
                    None => {
                        self.banned_from.retain(|code| *code != room.code);
                        self.rooms.push(room);
                    }
                }
            }
            Event::RoomNow {
                code,
                people,
                live,
                version,
                here,
                streams,
            } => {
                if let Some(mine) = self.rooms.iter_mut().find(|mine| mine.code == code) {
                    (mine.people, mine.live, mine.version) = (people, live, version);
                    (mine.here, mine.streams) = (here, streams);
                }
            }
            Event::Members => {
                self.members_news += 1;
                self.earlier_news += 1;
            }
            Event::Earlier => self.earlier_news += 1,
            Event::Profile => self.profile_news += 1,
            Event::Comments => self.comments_news += 1,
            Event::Tell(what) => self.tell(what),
            Event::RoomGone {
                code,
                banned,
                by_admin,
            } => {
                self.earlier_news += 1;
                if let Some(at) = self.rooms.iter().position(|mine| mine.code == code) {
                    let MyRoom { name, picture, .. } = self.rooms.remove(at);
                    let room = code.clone();
                    if banned.is_some() {
                        self.banned_from.push(room.clone());
                    }
                    self.tell(match banned {
                        Some(why) => Tell::Banned {
                            room,
                            name,
                            picture,
                            why,
                        },
                        None if by_admin => Tell::Deleted { room, name, picture },
                        None => Tell::Gone { room, name },
                    });
                }
                self.stand(&code, Seat::Out);
                self.wants = self.wants.filter(|wanted| *wanted != code);
            }
            Event::Access(access) => {
                // Let in, a full picture comes right after: only that says whether the profile comes first.
                if let Some(me) = &mut self.me
                    && (access != Access::Member || me.access == Access::Member)
                {
                    me.access = access;
                }
                if access != Access::Member {
                    (self.rooms, self.wants) = (Vec::new(), None);
                    self.go_out();
                }
            }
            // The room I left still has things to say for a moment.
            Event::Room { room: Some(room), .. } if self.at.as_ref() != Some(&room) => {}
            Event::Room { change, .. } => {
                if let (Change::Renamed { code, name, picture }, Some(me)) = (&change, &mut self.me)
                    && *code == me.code
                {
                    (me.name, me.picture) = (name.clone(), picture.clone());
                }
                if matches!(change, Change::Renamed { .. }) {
                    // It may be one of those whose list is open.
                    self.members_news += 1;
                    self.earlier_news += 1;
                }
                self.room = self.room.map(|room| room.after(change));
            }
        }
        self
    }

    /// What the room is kept from changed. Another reason or another end is news too.
    fn tell_restriction(&mut self, before: &MyRoom, now: Option<Restriction>) {
        let (room, name) = (before.code.clone(), before.name.clone());
        match (&before.restriction, now) {
            (was, now) if *was == now => {}
            (_, Some(restriction)) => self.tell(Tell::Restricted {
                room,
                name,
                restriction,
            }),
            (Some(was), None) => {
                let was = was.clone();
                self.tell(Tell::Lifted { room, name, was });
            }
            (None, None) => {}
        }
    }

    fn tell_role(&mut self, before: MyRoom, now: Role, by_admin: bool) {
        if by_admin {
            self.tell(Tell::HandedOver {
                room: before.code,
                name: before.name,
                was: before.role,
                now,
            });
        } else if before.role != now {
            self.tell(Tell::Role {
                room: before.code,
                name: before.name,
                was: before.role,
                now,
            });
        }
    }

    /// Said once, by whoever reads it.
    fn tell(&mut self, what: Tell) {
        let number = self.told.last().map_or(1, |(number, _)| number + 1);
        self.told.push((number, what));
        if self.told.len() > MOST_TOLD {
            self.told.remove(0);
        }
    }

    /// Where I stand in this room, by the API. No news of a room I'm not in.
    pub(crate) fn stand(&mut self, room: &Code, seat: Seat) {
        let here = self.at.as_ref() == Some(room);
        if seat != Seat::Out {
            if !here {
                self.room = None;
            }
            (self.at, self.seat) = (Some(room.clone()), seat);
        } else if here {
            self.go_out();
        }
    }

    pub(crate) fn go_out(&mut self) {
        (self.at, self.seat, self.room) = (None, Seat::Out, None);
    }

    /// The room I chose here and have a seat in: its video is on.
    pub fn seated_in(&self) -> Option<&Code> {
        self.wants
            .as_ref()
            .filter(|room| self.at.as_ref() == Some(room) && self.seat == Seat::In)
            .filter(|room| self.leaving.as_ref() != Some(room))
    }

    /// I'm in the room I chose here, and can only see and hear.
    pub fn timed_out(&self) -> Option<&TimeOut> {
        let here = self.seated_in()?;
        let mine = self.rooms.iter().find(|room| room.code == *here);
        mine.and_then(|room| room.time_out.as_ref())
    }

    /// What a room of mine is kept from as a whole.
    pub fn restriction(&self, room: &str) -> Option<&Restriction> {
        let mine = self.rooms.iter().find(|mine| mine.code == *room);
        mine.and_then(|room| room.restriction.as_ref())
    }

    /// Nobody can be in it.
    pub fn is_closed(&self, room: &str) -> bool {
        self.restriction(room).is_some_and(|one| one.kind == Kept::Closed)
    }

    /// Nobody can share in the room I'm in.
    pub fn no_sharing(&self) -> Option<&Restriction> {
        self.restriction(self.seated_in()?)
            .filter(|one| one.kind == Kept::Sharing)
    }

    /// When the first of my time-outs, or of my rooms' restrictions, ends.
    pub(crate) fn next_end(&self) -> Option<Timestamp> {
        let time_outs = self.rooms.iter().filter_map(|room| room.time_out.as_ref());
        let restrictions = self.rooms.iter().filter_map(|room| room.restriction.as_ref());
        let ends = restrictions.filter_map(|restriction| restriction.until);
        time_outs.map(|time_out| time_out.until).chain(ends).min()
    }

    /// The ones that are over by then. The API says nothing when a time-out runs out, and a restriction's end can come late.
    pub(crate) fn end_what_is_over(&mut self, by: Timestamp) {
        let mut over = Vec::new();
        for room in &mut self.rooms {
            room.time_out = room.time_out.take().filter(|time_out| time_out.until > by);
            if room.restriction.as_ref().is_some_and(|one| !one.lasts(by)) {
                over.push(room.clone());
                room.restriction = None;
            }
        }
        for room in over {
            self.tell_restriction(&room, None);
        }
    }

    /// To be called after any change to who I am or where.
    pub fn follow_stay(&mut self) {
        let before = std::mem::take(&mut self.stay);
        self.stay = before.then(self);
    }

    /// The room I have a seat in here. While I change to another one it's still the last one, until the API lets me in.
    pub fn mine(&self) -> Option<&Code> {
        let at = self.at.as_ref().filter(|_| self.seat == Seat::In);
        // Another Xovê of mine may be in the one I'm in.
        at.filter(|_| self.wants.is_some() && [&self.wants, &self.before].contains(&&self.at))
    }

    /// The banner as the API has it after I changed it. Nothing comes to say so.
    pub fn with_banner(&mut self, whose: &Code, banner: Banner) {
        if let Some(me) = self.me.as_mut().filter(|me| me.code == *whose) {
            me.banner = banner;
        }
    }

    /// The same, for everything that's saved at once.
    pub fn with_profile(&mut self, whose: &Code, mine: Profile) {
        if let Some(me) = self.me.as_mut().filter(|me| me.code == *whose) {
            (me.name, me.picture, me.banner) = (mine.name, mine.picture, mine.banner);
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
