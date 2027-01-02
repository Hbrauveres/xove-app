//! What's worth a notification in Windows while Xovê is out of sight: someone who goes live, a seat for me, and requests to
//! join. What each says, where a press on it goes, and when it's no longer true. The bell can use the same choices.
use crate::{
    event::Tell,
    now::{Access, Now, Seat},
    room::{Code, Kind},
    rooms::{Action, MyRoom},
    tray::is_signed_out,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, SystemTime},
};

/// Whoever was just live isn't said again for this long: a connection that dropped, other settings, or an API that started
/// again look the same from here.
pub const QUIET: Duration = Duration::from_mins(10);
/// How much of a request's message is said. Windows has room for less than this.
const MESSAGE: usize = 160;

/// Whose streams are said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Live {
    #[default]
    All,
    Picked,
    Off,
}

/// What the person chose to hear of, on this PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub on: bool,
    pub live: Live,
    /// The rooms I picked. None until I pick for the first time, and then all of mine are.
    pub rooms: Option<Vec<Code>>,
    pub seat: bool,
    pub asks: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            on: true,
            live: Live::All,
            rooms: None,
            seat: true,
            asks: true,
        }
    }
}

impl Choices {
    pub fn has_room(&self, room: &str) -> bool {
        self.rooms
            .as_ref()
            .is_none_or(|rooms| rooms.iter().any(|one| one == room))
    }

    /// `all` are my rooms now.
    pub fn pick(&mut self, room: &str, on: bool, all: &[MyRoom]) {
        let rooms = self
            .rooms
            .get_or_insert_with(|| all.iter().map(|room| room.code.clone()).collect());
        rooms.retain(|one| one != room);
        if on {
            rooms.push(room.into());
        }
    }

    pub fn lets(&self, about: &About) -> bool {
        self.on
            && match about {
                About::Live { room, .. } => match self.live {
                    Live::All => true,
                    Live::Picked => self.has_room(&room.code),
                    Live::Off => false,
                },
                About::Seat { .. } => self.seat,
                About::Asked { .. } | About::LetIn { .. } => self.asks,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub code: Code,
    pub name: String,
}

/// Something to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    /// `picture` is where theirs is.
    Live {
        room: Named,
        who: Named,
        picture: Option<String>,
        kind: Kind,
    },
    Seat {
        room: Named,
        seconds: u32,
    },
    /// What they wrote isn't in the news: the API is asked for it.
    Asked {
        room: Named,
        who: Named,
    },
    LetIn {
        room: Named,
    },
}

/// What a press on a notification does, or on one of its buttons. None of them sends anything of mine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// Into the room, with this person on the stage.
    Watch {
        room: Code,
        who: Code,
        kind: Kind,
    },
    /// Takes the seat that's held for me.
    Join {
        room: Code,
    },
    /// Gives it to the next person. Xovê stays closed, as with the two answers below.
    Decline {
        room: Code,
    },
    /// The room's requests.
    Asks {
        room: Code,
    },
    LetIn {
        room: Code,
        who: Code,
    },
    TurnAway {
        room: Code,
        who: Code,
    },
    /// The room's page, from outside.
    Room {
        room: Code,
    },
}

impl About {
    /// A title and a line. `message`: what whoever asks wrote. Windows takes an empty line for nothing to say.
    pub fn words(&self, message: Option<&str>) -> [String; 2] {
        match self {
            Self::Live { room, who, kind, .. } => [
                format!("{} is live", who.name),
                format!("Sharing a {} in {}", kind.word(), room.name),
            ],
            Self::Seat { room, seconds } => [
                format!("A seat is available in {}", room.name),
                format!("Held for you for {seconds} seconds"),
            ],
            Self::Asked { room, who } => [
                format!("{} asks to join {}", who.name, room.name),
                message.and_then(quoted).unwrap_or_else(|| "No message".into()),
            ],
            Self::LetIn { room } => [
                format!("You can join {}", room.name),
                "Your request was accepted".into(),
            ],
        }
    }

    /// What a press on all of it does.
    pub fn does(&self) -> Does {
        match self {
            Self::Live { room, who, kind, .. } => Does::Watch {
                room: room.code.clone(),
                who: who.code.clone(),
                kind: *kind,
            },
            Self::Seat { room, .. } => Does::Join {
                room: room.code.clone(),
            },
            Self::Asked { room, .. } => Does::Asks {
                room: room.code.clone(),
            },
            Self::LetIn { room } => Does::Room {
                room: room.code.clone(),
            },
        }
    }

    /// Its buttons, for a Windows that can show them.
    pub fn buttons(&self) -> Vec<(&'static str, Does)> {
        match self {
            Self::Live { .. } => vec![("Watch", self.does())],
            Self::Seat { room, .. } => {
                let room = room.code.clone();
                vec![("Decline", Does::Decline { room }), ("Join room", self.does())]
            }
            Self::Asked { room, who } => {
                let (room, who) = (room.code.clone(), who.code.clone());
                let no = Does::TurnAway {
                    room: room.clone(),
                    who: who.clone(),
                };
                vec![("Decline", no), ("Let in", Does::LetIn { room, who })]
            }
            Self::LetIn { .. } => vec![("Open room", self.does())],
        }
    }
}

/// What someone wrote, in one line.
fn quoted(message: &str) -> Option<String> {
    let line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(MESSAGE).collect();
    let end = if short.len() < line.len() { "…" } else { "" };
    (!line.is_empty()).then(|| format!("“{}{end}”", short.trim_end()))
}

impl Does {
    /// It can still be done. What can't any more goes away, and a press on it only opens Xovê.
    pub fn holds(&self, now: &Now) -> bool {
        let room = |code: &Code| now.rooms.iter().find(|room| room.code == *code);
        match self {
            Self::Watch { room: code, who, .. } => {
                room(code).is_some_and(|room| room.streams.iter().any(|stream| stream.code == *who))
            }
            Self::Join { room } | Self::Decline { room } => offered(now).is_some_and(|(at, _)| at == room),
            Self::Asks { room: code }
            | Self::LetIn { room: code, .. }
            | Self::TurnAway { room: code, .. } => {
                room(code).is_some_and(|room| room.asks > 0 && room.role.may(Action::Invite))
            }
            Self::Room { room: code } => room(code).is_some(),
        }
    }
}

/// The seat held for me in the room I chose here, and for how long. Another Xovê of mine may wait in another one.
fn offered(now: &Now) -> Option<(&Code, u32)> {
    match (&now.at, now.seat) {
        (Some(at), Seat::Offered { seconds }) if now.wants.as_ref() == Some(at) => Some((at, seconds)),
        _ => None,
    }
}

/// Finds what's new in what the app hears. It hears everything, also while nothing is said, so that what was seen in the
/// window isn't said later.
#[derive(Debug, Default)]
pub struct Hearer {
    /// Whose news these are.
    whose: Option<Code>,
    rooms: HashSet<Code>,
    live: HashSet<Code>,
    /// When each stopped being live.
    ended: HashMap<Code, SystemTime>,
    offered: Option<Code>,
    told: u32,
}

impl Hearer {
    pub fn hear(&mut self, now: &Now, at: SystemTime) -> Vec<About> {
        let Some(me) = now.me.as_ref().filter(|me| me.access == Access::Member) else {
            if is_signed_out(now) {
                *self = Self::default();
            }
            return Vec::new();
        };
        // Until the first full picture nothing is known, and what's in it isn't news.
        if !now.loaded {
            return Vec::new();
        }
        let first = self.whose.as_ref() != Some(&me.code);
        if first {
            *self = Self {
                whose: Some(me.code.clone()),
                ..Self::default()
            };
        }
        let mut says = self.live(now, &me.code, at);
        says.extend(self.told(now));
        if first {
            says.clear();
        }
        // A seat that's held can't wait, whenever it's heard of.
        says.extend(self.seat(now));
        says
    }

    fn live(&mut self, now: &Now, me: &Code, at: SystemTime) -> Vec<About> {
        let others = |room: &MyRoom| {
            let streams = room.streams.iter().filter(|stream| stream.code != *me);
            streams.map(|stream| stream.code.clone()).collect::<Vec<_>>()
        };
        let live: HashSet<_> = now.rooms.iter().flat_map(others).collect();
        for gone in self.live.difference(&live) {
            self.ended.insert(gone.clone(), at);
        }
        // A clock that was put back says nothing of how long ago it was.
        self.ended
            .retain(|_, ended| at.duration_since(*ended).is_ok_and(|past| past < QUIET));
        let mut says = Vec::new();
        for room in &now.rooms {
            let mut said = HashSet::new();
            for stream in &room.streams {
                let who = &stream.code;
                let known = who == me || self.live.contains(who) || self.ended.contains_key(who);
                // In a room I just came into they were live already.
                if known || !self.rooms.contains(&room.code) || !said.insert(who) {
                    continue;
                }
                // Without a name there's nothing to say.
                let Some(face) = room.here.iter().find(|face| face.code == *who) else {
                    continue;
                };
                says.push(About::Live {
                    room: named(room),
                    who: Named {
                        code: who.clone(),
                        name: face.name.clone(),
                    },
                    picture: face.picture.clone(),
                    kind: stream.kind,
                });
            }
        }
        self.live = live;
        self.rooms = now.rooms.iter().map(|room| room.code.clone()).collect();
        says
    }

    fn told(&mut self, now: &Now) -> Vec<About> {
        let last = self.told;
        self.told = now.told.last().map_or(last, |(number, _)| *number);
        let new = now.told.iter().filter(|(number, _)| *number > last);
        new.filter_map(|(_, what)| match what {
            Tell::Asked {
                room,
                name,
                who,
                code,
            } => Some(About::Asked {
                room: Named {
                    code: room.clone(),
                    name: name.clone(),
                },
                who: Named {
                    code: code.clone(),
                    name: who.clone(),
                },
            }),
            Tell::Answered {
                room,
                name,
                let_in: true,
            } => Some(About::LetIn {
                room: Named {
                    code: room.clone(),
                    name: name.clone(),
                },
            }),
            _ => None,
        })
        .collect()
    }

    fn seat(&mut self, now: &Now) -> Option<About> {
        let offer = offered(now);
        let last = std::mem::replace(&mut self.offered, offer.map(|(room, _)| room.clone()));
        let (code, seconds) = offer.filter(|(room, _)| last.as_ref() != Some(room))?;
        let room = now.rooms.iter().find(|room| room.code == *code)?;
        Some(About::Seat {
            room: named(room),
            seconds,
        })
    }
}

fn named(room: &MyRoom) -> Named {
    Named {
        code: room.code.clone(),
        name: room.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::Link;
    use serde_json::json;
    use std::time::UNIX_EPOCH;

    fn minute(minute: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_mins(1_000_000 + minute)
    }

    /// `streams`: such as "LEO screen,RAFA camera".
    fn room(code: &str, streams: &str) -> MyRoom {
        let streams: Vec<_> = streams
            .split(',')
            .filter_map(|one| one.split_once(' '))
            .map(|(code, kind)| json!({ "code": code, "kind": kind }))
            .collect();
        let here = ["ME", "LEO", "RAFA"].map(
            |code| json!({ "code": code, "name": format!("Name {code}"), "picture": format!("/{code}") }),
        );
        serde_json::from_value(json!({
            "code": code, "name": format!("Room {code}"), "picture": null, "role": "OWNER", "people": 3,
            "here": here, "streams": streams,
        }))
        .unwrap()
    }

    fn now(rooms: Vec<MyRoom>) -> Now {
        let me = json!({ "code": "ME", "name": "Hugo", "picture": null, "status": "MEMBER" });
        Now {
            me: Some(serde_json::from_value(me).unwrap()),
            link: Link::Live,
            loaded: true,
            rooms,
            ..Now::default()
        }
    }

    fn titles(all: &[About]) -> Vec<[String; 2]> {
        all.iter().map(|about| about.words(None)).collect()
    }

    #[test]
    fn whoever_goes_live_is_said_once_and_is_quiet_for_a_while_after() {
        let mut hearer = Hearer::default();
        let mut hears = |streams: &str, at| titles(&hearer.hear(&now(vec![room("A", streams)]), minute(at)));
        assert!(hears("RAFA screen", 0).is_empty(), "they were live already");
        let leo = [[
            "Name LEO is live".to_owned(),
            "Sharing a camera in Room A".to_owned(),
        ]];
        assert_eq!(hears("RAFA screen,LEO camera", 1), leo);
        assert!(hears("RAFA screen,LEO camera,LEO screen", 2).is_empty());
        assert!(hears("RAFA screen", 3).is_empty());
        // The connection dropped, or the API started again.
        assert!(hears("RAFA screen,LEO screen", 12).is_empty());
        assert!(hears("RAFA screen", 20).is_empty());
        assert_eq!(hears("RAFA screen,LEO camera", 30), leo);
        assert!(hears("RAFA screen,LEO camera,ME screen", 31).is_empty(), "me");
    }

    #[test]
    fn in_a_room_i_just_came_into_nobody_went_live_now() {
        let mut hearer = Hearer::default();
        hearer.hear(&now(vec![room("A", "")]), minute(0));
        assert!(
            hearer
                .hear(&now(vec![room("A", ""), room("B", "LEO screen")]), minute(1))
                .is_empty()
        );
        let both = now(vec![
            room("A", "RAFA screen,RAFA camera"),
            room("B", "LEO screen"),
        ]);
        let says = hearer.hear(&both, minute(2));
        assert_eq!(says.len(), 1, "once for both of theirs");
        let does = says[0].does();
        let watch = Does::Watch {
            room: "A".into(),
            who: "RAFA".into(),
            kind: Kind::Screen,
        };
        assert_eq!(does, watch);
        assert!(does.holds(&both));
        assert!(!does.holds(&now(vec![room("A", "LEO screen")])), "it's over");
    }

    #[test]
    fn a_seat_is_said_once_for_each_time_its_held() {
        let mut hearer = Hearer::default();
        let waits = |seat| Now {
            wants: Some("A".into()),
            at: Some("A".into()),
            seat,
            ..now(vec![room("A", "")])
        };
        let held = |seconds| waits(Seat::Offered { seconds });
        assert!(
            hearer
                .hear(&waits(Seat::Waiting { place: 1 }), minute(0))
                .is_empty()
        );
        let says = hearer.hear(&held(60), minute(0));
        let words = ["A seat is available in Room A", "Held for you for 60 seconds"];
        assert_eq!(titles(&says), [words.map(String::from)]);
        assert!(hearer.hear(&held(40), minute(0)).is_empty(), "connected again");
        assert!(says[0].does().holds(&held(40)));
        let late = waits(Seat::Waiting { place: 3 });
        assert!(!says[0].does().holds(&late));
        hearer.hear(&late, minute(1));
        assert_eq!(hearer.hear(&held(60), minute(5)).len(), 1);
        // Opened again after a crash, it's still said.
        assert_eq!(Hearer::default().hear(&held(50), minute(5)).len(), 1);
        let elsewhere = Now {
            wants: None,
            ..held(60)
        };
        assert!(
            Hearer::default().hear(&elsewhere, minute(5)).is_empty(),
            "another Xovê of mine waits there"
        );
    }

    #[test]
    fn requests_are_said_as_they_come_and_a_no_to_mine_isnt() {
        let mut hearer = Hearer::default();
        let asked = |who: &str| Tell::Asked {
            room: "A".into(),
            name: "Sofá".into(),
            who: who.into(),
            code: who.to_uppercase(),
        };
        let answered = |let_in| Tell::Answered {
            room: "B".into(),
            name: "Racing".into(),
            let_in,
        };
        let mut all = now(vec![room("A", "")]);
        all.told = vec![(1, asked("Leo"))];
        assert!(hearer.hear(&all, minute(0)).is_empty(), "said before");
        all.told
            .extend([(2, asked("Nina")), (3, answered(false)), (4, answered(true))]);
        let says = hearer.hear(&all, minute(0));
        let words = [
            ["Nina asks to join Sofá", "No message"],
            ["You can join Racing", "Your request was accepted"],
        ];
        assert_eq!(titles(&says), words.map(|words| words.map(String::from)));
        assert!(hearer.hear(&all, minute(0)).is_empty());
        let wrote = |message: &str| says[0].words(Some(message))[1].clone();
        assert_eq!(
            wrote(" It’s Nina,\n from the gym. "),
            "“It’s Nina, from the gym.”"
        );
        assert_eq!(wrote(" \n"), "No message");
        assert_eq!(wrote(&"é".repeat(500)).chars().count(), MESSAGE + 3);
        let names = |about: &About| {
            let buttons = about.buttons();
            buttons.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(names(&says[0]), ["Decline", "Let in"]);
        assert_eq!(names(&says[1]), ["Open room"]);
        // Answered by someone else, or no longer mine to answer.
        assert!(!says[0].does().holds(&all));
        all.rooms[0].asks = 1;
        assert!(says[0].does().holds(&all));
        all.rooms[0].role = crate::rooms::Role::Member;
        assert!(!says[0].does().holds(&all));
    }

    #[test]
    fn whoever_signs_in_next_starts_with_nothing_known() {
        let mut hearer = Hearer::default();
        hearer.hear(&now(vec![room("A", "")]), minute(0));
        hearer.hear(&Now::signed_out(false), minute(1));
        assert!(
            hearer
                .hear(&now(vec![room("A", "LEO screen")]), minute(2))
                .is_empty()
        );
    }

    #[test]
    fn each_kind_can_be_turned_off_and_rooms_can_be_picked() {
        let rooms = [room("A", ""), room("B", "")];
        let live = |room: &str| About::Live {
            room: named(&self::room(room, "")),
            who: Named {
                code: "LEO".into(),
                name: "Leo".into(),
            },
            picture: None,
            kind: Kind::Screen,
        };
        let let_in = About::LetIn {
            room: named(&rooms[0]),
        };
        let seat = About::Seat {
            room: named(&rooms[0]),
            seconds: 60,
        };
        let mut choices = Choices::default();
        assert!(
            [live("A"), let_in.clone(), seat.clone()]
                .iter()
                .all(|one| choices.lets(one))
        );
        choices.live = Live::Picked;
        assert!(choices.lets(&live("B")), "all of them until one is turned off");
        choices.pick("B", false, &rooms);
        assert_eq!(
            [choices.lets(&live("A")), choices.lets(&live("B"))],
            [true, false]
        );
        choices.pick("B", true, &rooms);
        assert!(choices.lets(&live("B")));
        assert!(!choices.lets(&live("NEW")), "one I came into later");
        choices.live = Live::Off;
        assert!(!choices.lets(&live("A")));
        choices.seat = false;
        assert!(!choices.lets(&seat) && choices.lets(&let_in));
        choices.asks = false;
        assert!(!choices.lets(&let_in));
        let off = Choices {
            on: false,
            ..Choices::default()
        };
        assert!(!off.lets(&seat));
        let written = serde_json::to_string(&choices).unwrap();
        assert_eq!(serde_json::from_str::<Choices>(&written).unwrap(), choices);
        assert_eq!(serde_json::from_str::<Choices>("{}").unwrap(), Choices::default());
    }
}
