//! A room that's open while I'm not in it: what the API tells of it, asked again each time something there changes.
use super::away;
use slint::SharedString;
use std::collections::HashMap;
use tokio::{runtime::Handle, sync::mpsc};
use xove_core::{
    api::Api,
    look::{Cover, Look, names},
    now::{Link, Now, Seat},
    people::{People, Row},
    rooms::Member,
    room::{Code, Room, Seats, Settings, Stream},
    view::{View, Which},
};

/// Names in what the stage says: past this many, the rest are "others".
const NAMED: usize = 3;

/// What was asked: the room, its version, and on which connection. Its versions start again with the API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub code: Code,
    version: u64,
    connection: u32,
    /// I was in its queue, so what's told counts me too.
    queued: bool,
}

pub enum Answer {
    Look(Asked, Option<Look>),
    /// Everyone who belongs to it.
    Members(away::Asked, Option<Vec<Member>>),
}

pub struct Outside {
    work: Handle,
    api: Api,
    tell: mpsc::UnboundedSender<Answer>,
    connection: u32,
    link: Link,
    asked: Option<Asked>,
    /// The room it's about, and it as a room, once it's known.
    code: Code,
    pub room: Option<Room>,
    /// Its queue, as it is there, counts me.
    counts_me: bool,
    covers: HashMap<Which, Cover>,
    /// The API couldn't tell. All that's known is what it says to every member.
    pub untold: bool,
    /// The last time it was asked there was no answer.
    pub failed: bool,
    pub view: View,
}

impl Outside {
    pub fn new(work: &Handle, api: &Api, tell: mpsc::UnboundedSender<Answer>) -> Self {
        Self {
            work: work.clone(),
            api: api.clone(),
            tell,
            connection: 0,
            link: Link::Connecting,
            asked: None,
            code: Code::new(),
            room: None,
            counts_me: false,
            covers: HashMap::new(),
            untold: false,
            failed: false,
            view: View::default(),
        }
    }

    /// Another room's page is open, or none.
    pub fn open(&mut self, code: &str) {
        if self.code != code {
            self.code = code.into();
            (self.room, self.asked, self.untold, self.failed) = (None, None, false, false);
            self.counts_me = false;
            self.covers.clear();
            self.view = View::default();
        }
    }

    pub fn follow_link(&mut self, link: Link) {
        if link == Link::Live && self.link != link {
            self.connection += 1;
        }
        self.link = link;
    }

    /// I was in it until now: it's as I left it, until the API says more.
    pub fn left(&mut self, code: &str, room: Option<&Room>, me: &str) {
        if self.code != code || self.room.is_some() {
            return;
        }
        self.counts_me = false;
        self.room = room.cloned().map(|mut room| {
            room.watching.clear();
            room.here.retain(|person| person.code != me);
            room.streams.retain(|stream| stream.code != me);
            if let Some(seats) = &mut room.seats {
                seats.taken = seats.taken.saturating_sub(1);
            }
            room
        });
    }

    /// I'm in it now, and hear everything.
    pub fn joined(&mut self) {
        (self.room, self.asked, self.failed) = (None, None, false);
    }

    /// Going into its queue or out of it shows at once in how many wait, before the API tells of the room again.
    pub fn count_me(&mut self, now: &Now) {
        let queued = self.queued(now) && now.leaving.as_ref() != Some(&self.code);
        if queued == self.counts_me {
            return;
        }
        self.counts_me = queued;
        if let Some(seats) = self.room.as_mut().and_then(|room| room.seats.as_mut()) {
            seats.waiting = if queued {
                seats.waiting + 1
            } else {
                seats.waiting.saturating_sub(1)
            };
        }
    }

    /// The API has me in its queue. A seat it holds for me is still a place there.
    fn queued(&self, now: &Now) -> bool {
        now.at.as_ref() == Some(&self.code) && matches!(now.seat, Seat::Waiting { .. } | Seat::Offered { .. })
    }

    /// Asks when there's something new to know.
    pub fn ask(&mut self, now: &Now) {
        let queued = self.queued(now);
        if queued && self.room.is_some() && now.leaving.as_ref() == Some(&self.code) {
            // Whether the answer counts me couldn't be told. It's asked once I'm out.
            return;
        }
        let Some(mine) = now.rooms.iter().find(|room| room.code == self.code) else {
            return;
        };
        let asks = Asked {
            code: self.code.clone(),
            version: mine.version,
            connection: self.connection,
            queued,
        };
        if self.link != Link::Live || self.asked.as_ref() == Some(&asks) {
            return;
        }
        (self.asked, self.failed) = (Some(asks.clone()), false);
        let (api, tell) = (self.api.clone(), self.tell.clone());
        self.work.spawn(async move {
            let look = api.look(&asks.code).await.ok();
            let _ = tell.send(Answer::Look(asks, look));
        });
    }

    /// What wasn't answered is something new to know, if nothing newer was asked meanwhile.
    pub fn ask_again(&mut self) {
        if std::mem::take(&mut self.failed) {
            self.asked = None;
        }
    }

    /// Of several that were asked only the last one counts.
    pub fn answered(&mut self, asked: &Asked, look: Option<Look>) {
        if self.asked.as_ref() != Some(asked) {
            return;
        }
        self.failed = look.is_none();
        self.untold = look.is_none() && self.room.is_none();
        if let Some(look) = look {
            let covers = look.streams.iter().filter_map(|stream| {
                let which = Which::new(&stream.code, stream.kind);
                Some((which, stream.cover.clone()?))
            });
            self.covers = covers.collect();
            self.room = Some(as_room(look));
            self.counts_me = asked.queued;
        }
    }

    /// It closed: nobody is in it, whatever was told of it before.
    pub fn empties(&mut self) {
        if let Some(room) = &mut self.room {
            room.here.clear();
            room.streams.clear();
            room.watching.clear();
            if let Some(seats) = &mut room.seats {
                (seats.taken, seats.waiting) = (0, 0);
            }
        }
    }

    pub fn covers(&self) -> HashMap<Which, Cover> {
        self.covers.clone()
    }

    /// The pictures it shows, for whoever reads them.
    pub fn faces(&self) -> impl Iterator<Item = &String> {
        let room = self.room.iter();
        room.flat_map(|room| {
            let people = room.here.iter().map(|person| &person.picture);
            people.chain(room.streams.iter().map(|stream| &stream.picture))
        })
        .flatten()
    }
}

/// So that everything that shows a room can show it.
fn as_room(look: Look) -> Room {
    let streams = look.streams.into_iter().map(|stream| Stream {
        kind: stream.kind,
        code: stream.code,
        name: stream.name,
        picture: stream.picture,
        since: stream.since,
        settings: Settings {
            quality: String::new(),
            mode: String::new(),
        },
    });
    Room {
        streams: streams.collect(),
        free: look.total.saturating_sub(look.taken),
        places: None,
        seats: Some(Seats {
            total: look.total,
            taken: look.taken,
            waiting: look.waiting,
        }),
        watching: vec![],
        here: look.people,
    }
}

/// Joining it would only put me in its queue. A seat that's held for someone isn't counted as taken, and whoever waits
/// goes first.
pub fn is_full(room: &Room) -> bool {
    room.seats
        .as_ref()
        .is_some_and(|seats| seats.total > 0 && (seats.taken >= seats.total || seats.waiting > 0))
}

/// Its people, as I see them from outside: what they share, and not what they watch, which only those inside hear.
pub fn people(now: &Now, room: Option<&Room>, my_line: &str) -> People {
    let seen = Now {
        room: room.cloned(),
        ..now.clone()
    };
    let mut people = People::of(&seen, None);
    let shares = |row: &mut Row| row.lines.retain(|line| line.starts_with("Sharing"));
    people.live.iter_mut().for_each(shares);
    people.others.iter_mut().for_each(shares);
    people.me.lines = Some(my_line)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .into_iter()
        .collect();
    people
}

/// Who the stage's words are about, and whether they're many: whoever is live, or else everyone.
pub fn who(people: &People) -> (SharedString, bool) {
    let rows = if people.live.is_empty() {
        &people.others
    } else {
        &people.live
    };
    let all: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    (names(&all, NAMED).into(), all.len() > 1)
}
