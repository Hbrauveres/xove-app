//! The API's events, by name: a full picture first, then one per change. The contract is xove-api's docs/events.md.
use crate::{
    admin::Restriction,
    chat::News,
    moderation::{Banned, Missed, TimeOut},
    now::{Access, Me, Seat},
    room::{Change, Code, Kind, Room, known, known_if_any},
    rooms::{Face, MyRoom, Role, Share},
    stills::Wanted,
};
use jiff::Timestamp;
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Everything I may see now: it replaces all that was known.
    Snapshot(Box<Snapshot>),
    /// `room` is the one it happened in. A person's new name happens everywhere.
    Room {
        room: Option<Code>,
        change: Change,
    },
    Seat {
        room: Code,
        seat: Seat,
        /// When I last moved, by the API. None from an API that doesn't say it.
        moved: Option<u64>,
        /// Which of my Xovês did that, by its marks. None for one that doesn't mark what it asks.
        by: Option<String>,
        /// Someone who looks after the room put me out of it.
        disconnected: bool,
        /// They're one of those who look after Xovê.
        by_admin: bool,
    },
    /// A room I'm in, as it is now, or one I just came into.
    MyRoom {
        room: MyRoom,
        /// One of those who look after Xovê gave it to someone else in it.
        by_admin: bool,
    },
    /// How a room of mine looks from outside.
    RoomNow {
        code: Code,
        people: u32,
        live: bool,
        /// It grows with anything that's seen from outside.
        version: u64,
        here: Vec<Face>,
        streams: Vec<Share>,
    },
    /// I'm no longer in this room, or there's no such room any more.
    RoomGone {
        code: Code,
        banned: Option<Banned>,
        /// One of those who look after Xovê deleted it.
        by_admin: bool,
    },
    /// I'm timed out in this room, or no longer.
    TimeOut {
        room: Code,
        time_out: Option<TimeOut>,
    },
    /// Whoever looks after the room ended something of what I send in it. I may turn it on again.
    Silenced {
        room: Code,
        what: Silenced,
        by_admin: bool,
    },
    /// Who is banned from a room I look after, or timed out in it, changed.
    Bans,
    /// Who is in one of my rooms for good, or their roles, changed.
    Members,
    /// Someone stopped being live in one of my rooms: there's more that happened earlier.
    Earlier,
    /// What someone says of themselves changed.
    Profile,
    /// What's written on someone's profile changed.
    Comments,
    /// Something to say to me once.
    Tell(Tell),
    Access(Access),
    /// Something was written in the room, got reactions or was deleted. It's told once, and never again.
    Chat(News),
    /// Whether someone looks at the small pictures of a stream of mine.
    StillWanted(Wanted),
}

/// What someone who looks after a room can end of what I send. Nothing of it is ever turned on for me.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silenced {
    Microphone,
    /// What my screen sounds like. Its picture goes on.
    Sound,
    Stream(Kind),
}

/// What's said once, and is nowhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tell {
    /// Someone asks to join a room I look after.
    Asked {
        room: Code,
        name: String,
        who: String,
        /// Theirs.
        code: Code,
    },
    /// What I asked was answered.
    Answered { room: Code, name: String, let_in: bool },
    /// A room of mine isn't mine any more: it was deleted, or I was removed, or I left it.
    Gone { room: Code, name: String },
    /// The same, because I was banned from it.
    Banned {
        room: Code,
        name: String,
        picture: Option<String>,
        why: Banned,
    },
    /// I was banned from it while no Xovê of mine was open.
    BannedBefore(Missed),
    /// The same as `Gone`, because one of those who look after Xovê deleted it.
    Deleted {
        room: Code,
        name: String,
        picture: Option<String>,
    },
    /// One of those who look after Xovê restricted the whole room, or changed what it's kept from.
    Restricted {
        room: Code,
        name: String,
        restriction: Restriction,
    },
    /// It was lifted, or its time came.
    Lifted {
        room: Code,
        name: String,
        was: Restriction,
    },
    /// One of those who look after Xovê gave the room to someone in it.
    HandedOver {
        room: Code,
        name: String,
        was: Role,
        now: Role,
    },
    /// Someone put me out of the room I was in. I may come back.
    Disconnected { room: Code, by_admin: bool },
    /// Someone ended this of mine, in the room I'm in.
    Silenced { what: Silenced, by_admin: bool },
    /// I can't write, speak or share there until then.
    TimedOut { room: Code, until: Timestamp },
    /// Someone made me something else there.
    Role {
        room: Code,
        name: String,
        was: Role,
        now: Role,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Snapshot {
    pub me: Me,
    /// None for someone who isn't a member.
    #[serde(default, deserialize_with = "known_if_any")]
    pub rooms: Option<Vec<MyRoom>>,
    /// Bans I wasn't told of, the oldest first. They're here until one of my Xovês says that it told me.
    #[serde(default, deserialize_with = "known")]
    pub bans: Vec<Missed>,
    /// The room I went into, or none.
    pub inside: Option<Inside>,
    /// When I last went into or out of a room, by the API's count. None from an API that doesn't say it.
    #[serde(default)]
    pub moved: Option<u64>,
    /// Which of my Xovês did that.
    #[serde(default)]
    pub by: Option<String>,
    /// When the API started: it knows nothing of what I chose before.
    #[serde(default)]
    pub started: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Inside {
    pub room: Code,
    pub seat: Seat,
    /// None until I have a seat.
    pub view: Option<Room>,
}

/// A full picture that can't be read: nothing after it can be trusted.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

/// One message. None for an event this app doesn't know or doesn't use yet, or one with broken data.
pub fn read(name: &str, data: &str) -> Result<Option<Event>, Unreadable> {
    #[derive(Deserialize)]
    struct Who {
        code: Code,
    }
    #[derive(Deserialize)]
    struct Ended {
        code: Code,
        kind: Kind,
        /// Only to me, when it was mine and someone stopped it.
        #[serde(default, rename = "byModerator")]
        by_moderator: bool,
        #[serde(default, rename = "byAdmin")]
        by_admin: bool,
    }
    #[derive(Deserialize)]
    struct Quiet {
        room: Code,
        #[serde(default, rename = "byAdmin")]
        by_admin: bool,
    }
    #[derive(Deserialize)]
    struct Renamed {
        code: Code,
        name: String,
        picture: Option<String>,
    }
    #[derive(Deserialize)]
    struct Of<T> {
        room: T,
    }
    #[derive(Deserialize)]
    struct Outside {
        code: Code,
        people: u32,
        live: bool,
        /// Missing from an older API.
        #[serde(default)]
        version: u64,
        #[serde(default, deserialize_with = "known")]
        here: Vec<Face>,
        #[serde(default, deserialize_with = "known")]
        streams: Vec<Share>,
    }
    #[derive(Deserialize)]
    struct Status {
        status: Access,
    }
    #[derive(Deserialize)]
    struct Asker {
        #[serde(default)]
        code: Code,
        name: String,
    }
    #[derive(Deserialize)]
    struct Asked {
        code: Code,
        name: String,
        asker: Asker,
    }
    #[derive(Deserialize)]
    struct Answered {
        code: Code,
        name: String,
        r#in: bool,
    }
    fn json<T: DeserializeOwned>(data: &str) -> Option<T> {
        serde_json::from_str(data).ok()
    }

    let change = match name {
        "snapshot" => {
            let mut whole: Snapshot = json(data).ok_or(Unreadable)?;
            if let Some(inside) = &mut whole.inside {
                inside.view = inside.view.take().map(Room::in_order);
            }
            return Ok(Some(Event::Snapshot(Box::new(whole))));
        }
        "seat.updated" => {
            #[derive(Deserialize)]
            struct Place {
                room: Code,
                #[serde(default)]
                moved: Option<u64>,
                #[serde(default)]
                by: Option<String>,
                #[serde(default)]
                disconnected: bool,
                #[serde(default, rename = "byAdmin")]
                by_admin: bool,
            }
            let (place, seat) = (json(data), json(data));
            return Ok(place.zip(seat).map(|(place, seat): (Place, _)| Event::Seat {
                room: place.room,
                disconnected: place.disconnected && seat == Seat::Out,
                by_admin: place.by_admin,
                seat,
                moved: place.moved,
                by: place.by,
            }));
        }
        "room.updated" => {
            #[derive(Deserialize)]
            struct Updated {
                room: MyRoom,
                #[serde(default, rename = "byAdmin")]
                by_admin: bool,
            }
            return Ok(json(data).map(|of: Updated| Event::MyRoom {
                room: of.room,
                by_admin: of.by_admin,
            }));
        }
        "room.gone" => {
            #[derive(Deserialize)]
            struct Gone {
                code: Code,
                #[serde(default)]
                banned: Option<Banned>,
                #[serde(default, rename = "byAdmin")]
                by_admin: bool,
            }
            return Ok(json(data).map(|gone: Gone| Event::RoomGone {
                code: gone.code,
                banned: gone.banned,
                by_admin: gone.by_admin,
            }));
        }
        "time-out.updated" => {
            #[derive(Deserialize)]
            struct Mine {
                room: Code,
                until: Option<Timestamp>,
                #[serde(default)]
                reason: Option<String>,
            }
            return Ok(json(data).map(|mine: Mine| Event::TimeOut {
                room: mine.room,
                time_out: mine.until.map(|until| TimeOut {
                    until,
                    reason: mine.reason,
                }),
            }));
        }
        "microphone.off" | "stream.muted" => {
            return Ok(json(data).map(|quiet: Quiet| Event::Silenced {
                room: quiet.room,
                what: if name == "stream.muted" {
                    Silenced::Sound
                } else {
                    Silenced::Microphone
                },
                by_admin: quiet.by_admin,
            }));
        }
        "bans.updated" => return Ok(Some(Event::Bans)),
        "members.changed" => return Ok(Some(Event::Members)),
        "earlier.changed" => return Ok(Some(Event::Earlier)),
        "profile.changed" => return Ok(Some(Event::Profile)),
        "comments.changed" => return Ok(Some(Event::Comments)),
        "room.now" => {
            return Ok(json(data).map(|o: Outside| Event::RoomNow {
                code: o.code,
                people: o.people,
                live: o.live,
                version: o.version,
                here: o.here,
                streams: o.streams,
            }));
        }
        "room.asked" => {
            return Ok(json(data).map(|asked: Asked| {
                Event::Tell(Tell::Asked {
                    room: asked.code,
                    name: asked.name,
                    who: asked.asker.name,
                    code: asked.asker.code,
                })
            }));
        }
        "room.answered" => {
            return Ok(json(data).map(|answered: Answered| {
                Event::Tell(Tell::Answered {
                    room: answered.code,
                    name: answered.name,
                    let_in: answered.r#in,
                })
            }));
        }
        "message.sent" => return Ok(json(data).map(|heard| Event::Chat(News::Sent(heard)))),
        "message.reacted" => return Ok(json(data).map(|now| Event::Chat(News::Reacted(now)))),
        "message.deleted" => return Ok(json(data).map(|gone| Event::Chat(News::Deleted(gone)))),
        "person.typing" => return Ok(json(data).map(|types| Event::Chat(News::Types(types)))),
        "still.wanted" => {
            return Ok(json(data)
                .filter(|wanted: &Wanted| wanted.kind.is_some())
                .map(Event::StillWanted));
        }
        "access.updated" => return Ok(json(data).map(|s: Status| Event::Access(s.status))),
        "stream.updated" => json(data).map(Change::Stream),
        "stream.ended" => match json(data) {
            // The same comes again, as everyone hears it.
            Some(Ended {
                kind,
                by_moderator,
                by_admin,
                ..
            }) if by_moderator || by_admin => {
                return Ok(json(data).map(|of: Of<Code>| Event::Silenced {
                    room: of.room,
                    what: Silenced::Stream(kind),
                    by_admin,
                }));
            }
            ended => ended.map(|Ended { code, kind, .. }| Change::StreamEnded { code, kind }),
        },
        "seats.updated" => json(data).map(Change::Seats),
        "watch.updated" => json(data).map(Change::Watches),
        "watch.cleared" => json(data).map(|w: Who| Change::WatchesNothing(w.code)),
        "person.arrived" => json(data).map(Change::Arrived),
        "person.left" => json(data).map(|w: Who| Change::Left(w.code)),
        "person.changed" => json(data).map(|r: Renamed| Change::Renamed {
            code: r.code,
            name: r.name,
            picture: r.picture,
        }),
        _ => None,
    };
    let room = json(data).map(|of: Of<Code>| of.room);
    if room.is_none() && name != "person.changed" {
        return Ok(None);
    }
    Ok(change.map(|change| Event::Room { room, change }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::{ColoursKind, Link, Now};
    use serde_json::{Value, json};

    /// The full picture as the API sends it to Ana, who has a seat: Bia shares her screen and Ana watches it.
    fn before() -> Value {
        json!({
            "me": { "email": "ana@example.test", "code": "ANA", "name": "Ana", "picture": null, "status": "MEMBER",
                    "admin": false, "banner": null, "confirm": false, "setUp": false },
            "rooms": [mine("SOFA", 2, true), mine("GAMES", 0, false)],
            "inside": { "room": "SOFA", "seat": { "status": "in" }, "view": {
                "streams": [stream("BIA", "Bia", "screen", "10:00:00", "1080p")],
                "free": 5, "places": 6, "seated": true,
                "seats": { "total": 20, "taken": 2, "waiting": 0 },
                "watching": [{ "code": "ANA", "sharerCode": "BIA", "kind": "screen", "mine": true }],
                "here": [here("BIA", "Bia", "09:00:00"), here("ANA", "Ana", "09:30:00.5")],
            } },
            "admin": null,
        })
    }

    fn mine(code: &str, people: u32, live: bool) -> Value {
        json!({ "code": code, "name": code, "picture": null, "role": "OWNER", "favorite": false, "asking": true,
                "people": people, "live": live })
    }

    fn face(code: &str) -> Value {
        json!({ "code": code, "name": code, "picture": null })
    }

    fn stream(code: &str, name: &str, kind: &str, at: &str, quality: &str) -> Value {
        json!({ "kind": kind, "code": code, "name": name, "picture": null, "since": format!("2026-12-26T{at}Z"),
                "settings": { "quality": quality, "mode": "smooth" }, "mine": code == "ANA" })
    }

    fn here(code: &str, name: &str, at: &str) -> Value {
        json!({ "code": code, "name": name, "picture": null, "since": format!("2026-12-26T{at}Z"), "mine": code == "ANA" })
    }

    fn told(now: Now, name: &str, data: &Value) -> Now {
        match read(name, &data.to_string()).unwrap() {
            Some(event) => now.after(event),
            None => now,
        }
    }

    fn picture(whole: &Value) -> Now {
        told(Now::default(), "snapshot", whole)
    }

    /// The picture before, with one thing changed.
    fn with(at: &str, value: Value) -> Value {
        let mut whole = before();
        *whole.pointer_mut(at).unwrap() = value;
        whole
    }

    #[test]
    fn a_full_picture_is_read_whole() {
        let now = picture(&before());
        assert_eq!((now.link, now.seat), (Link::Live, Seat::In));
        assert_eq!((now.me.unwrap().access, now.wants), (Access::Member, None));
        assert_eq!((now.at.as_deref(), now.rooms.len()), (Some("SOFA"), 2));
        let room = now.room.unwrap();
        assert_eq!((room.free, room.places), (5, Some(6)));
        assert_eq!(room.streams[0].settings.quality, "1080p");
        assert_eq!(room.name_of("ANA"), Some("Ana"));
        assert_eq!(room.watching[0].sharer_code, "BIA");
    }

    #[test]
    fn what_i_send_is_ended_only_in_the_room_im_in() {
        let mut now = picture(&before());
        now.wants = Some("SOFA".into());
        now.follow_stay();
        let stopped = json!({ "room": "SOFA", "code": "ANA", "kind": "camera", "byModerator": true });
        let by_admin = json!({ "room": "SOFA", "code": "ANA", "kind": "screen", "byAdmin": true });
        for (name, data, what, admin) in [
            (
                "microphone.off",
                json!({ "room": "SOFA" }),
                Silenced::Microphone,
                false,
            ),
            (
                "stream.muted",
                json!({ "room": "SOFA", "kind": "screen" }),
                Silenced::Sound,
                false,
            ),
            ("stream.ended", stopped, Silenced::Stream(Kind::Camera), false),
            ("stream.ended", by_admin, Silenced::Stream(Kind::Screen), true),
        ] {
            let after = told(now.clone(), name, &data);
            assert_ne!(after.silenced, now.silenced, "{name}");
            let (_, said) = after.told.last().unwrap();
            assert_eq!(
                *said,
                Tell::Silenced {
                    what,
                    by_admin: admin
                }
            );
            assert_eq!(after.room, now.room, "everyone's own news say it");
            assert_eq!(after.stay, now.stay, "the rest goes on");
            // With another Xovê of mine in there, nothing of this one's ends.
            let other = Now {
                wants: None,
                ..now.clone()
            };
            assert_eq!(told(other.clone(), name, &data), other, "{name}");
        }
        let ended = json!({ "room": "SOFA", "code": "BIA", "kind": "screen" });
        let after = told(now.clone(), "stream.ended", &ended);
        assert_eq!((after.silenced, after.told.len()), (now.silenced, now.told.len()));
        assert!(after.room.unwrap().streams.is_empty());
        let bans = told(now.clone(), "bans.updated", &json!({ "room": "SOFA" }));
        assert_ne!(bans.bans_news, now.bans_news);
    }

    #[test]
    fn what_an_admin_does_to_a_room_is_told_once_and_never_who() {
        let room = |role: &str, restriction: Value| {
            let mut room = mine("SOFA", 2, true);
            (room["role"], room["restriction"]) = (role.into(), restriction);
            room
        };
        let quiet = json!({ "kind": "sharing", "until": null, "reason": "A film" });
        let mut now = picture(&before());
        now.rooms[0].role = Role::Owner;
        let updated = |room: Value| json!({ "room": room });
        let now = told(now, "room.updated", &updated(room("OWNER", quiet.clone())));
        let now = told(now, "room.updated", &updated(room("OWNER", quiet)));
        assert_eq!(now.restriction("SOFA").unwrap().reason.as_deref(), Some("A film"));
        assert!(!format!("{:?}", now.told).contains("film"), "why is never logged");
        let now = told(now, "room.updated", &updated(room("OWNER", Value::Null)));
        let handed = json!({ "room": room("MEMBER", Value::Null), "byAdmin": true });
        let now = told(now, "room.updated", &handed);
        // Nothing of mine changed, and it's news all the same.
        let now = told(now, "room.updated", &handed);
        let now = told(now, "room.gone", &json!({ "code": "SOFA", "byAdmin": true }));
        let told: Vec<_> = now.told.iter().map(|(_, what)| what.clone()).collect();
        let owner = |was: Role| move |what: &Tell| matches!(what, Tell::HandedOver { was: is, now: Role::Member, .. } if *is == was);
        assert!(
            matches!(&told[..], [Tell::Restricted { .. }, Tell::Lifted { .. }, gave, other, Tell::Deleted { room, .. }]
                if owner(Role::Owner)(gave) && owner(Role::Member)(other) && room == "SOFA"),
            "{told:?}"
        );
    }

    #[test]
    fn a_ban_from_while_xove_was_closed_is_told_once() {
        let bans = json!([
            { "code": "OLD", "room": { "name": "Old", "picture": null }, "reason": "Ads" },
            { "code": "GAMES", "room": { "name": "Games", "picture": null }, "reason": null },
        ]);
        let with_bans = |rooms: &[&str]| {
            let mut whole = before();
            let mine: Vec<_> = rooms.iter().map(|code| mine(code, 0, false)).collect();
            (whole["bans"], whole["rooms"]) = (bans.clone(), mine.into());
            whole
        };
        // Xovê was open for one of them, and heard nothing for a while.
        let now = told(picture(&before()), "snapshot", &with_bans(&["SOFA"]));
        let said: Vec<_> = now.told.iter().map(|(_, what)| what.clone()).collect();
        assert!(
            matches!(&said[..], [Tell::Banned { room, .. }, Tell::BannedBefore(old)]
                if room == "GAMES" && old.why.reason.as_deref() == Some("Ads")),
            "{said:?}"
        );
        assert!(!format!("{said:?}").contains("Ads"), "why is never logged");
        // It wasn't heard yet that they were told.
        let now = told(now, "snapshot", &with_bans(&["SOFA"]));
        assert_eq!(now.told.len(), 2);
        // In it again, another ban is another thing to say.
        let now = told(now, "room.updated", &json!({ "room": mine("GAMES", 0, false) }));
        let now = told(now, "room.gone", &json!({ "code": "GAMES", "banned": {} }));
        assert_eq!(now.told.len(), 3);
    }

    #[test]
    fn a_restriction_this_app_doesnt_know_or_cant_read_is_no_reason_to_lose_the_room() {
        for (restriction, known) in [
            (json!({ "kind": "quiet", "until": null }), true),
            (json!({ "kind": 3 }), false),
            (json!("closed"), false),
        ] {
            let mut room = mine("SOFA", 2, true);
            room["restriction"] = restriction;
            let now = told(picture(&before()), "room.updated", &json!({ "room": room }));
            assert_eq!(now.restriction("SOFA").is_some(), known);
            assert!(!now.is_closed("SOFA"));
        }
    }

    #[test]
    fn whats_done_to_me_is_told_once() {
        let mut now = picture(&before());
        (now.wants, now.me.as_mut().unwrap().admin) = (Some("SOFA".into()), false);
        let role = |role: &str| {
            let mut room = mine("SOFA", 2, true);
            room["role"] = role.into();
            json!({ "room": room })
        };
        let until = "2027-01-02T12:00:00Z";
        let now = told(now, "room.updated", &role("MODERATOR"));
        let now = told(now, "room.updated", &role("MODERATOR"));
        let now = told(
            now,
            "time-out.updated",
            &json!({ "room": "SOFA", "until": until, "reason": "Loud" }),
        );
        assert_eq!(now.timed_out().unwrap().reason.as_deref(), Some("Loud"));
        let now = told(
            now,
            "time-out.updated",
            &json!({ "room": "SOFA", "until": null, "reason": null }),
        );
        assert_eq!(now.timed_out(), None);
        // A seat isn't lost by whoever puts me out of another room, or is given.
        let now = told(
            now,
            "seat.updated",
            &json!({ "room": "GAMES", "status": "out", "disconnected": true }),
        );
        let now = told(
            now,
            "seat.updated",
            &json!({ "room": "SOFA", "status": "out", "disconnected": true, "byAdmin": true }),
        );
        let now = told(
            now,
            "room.gone",
            &json!({ "code": "GAMES", "banned": { "reason": null } }),
        );
        let now = told(now, "room.gone", &json!({ "code": "SOFA" }));
        let told: Vec<_> = now.told.into_iter().map(|(_, tell)| tell).collect();
        let (sofa, games) = ("SOFA".to_owned(), "GAMES".to_owned());
        assert_eq!(
            told,
            [
                Tell::Role {
                    room: sofa.clone(),
                    name: sofa.clone(),
                    was: Role::Owner,
                    now: Role::Moderator,
                },
                Tell::TimedOut {
                    room: sofa.clone(),
                    until: until.parse().unwrap(),
                },
                Tell::Disconnected {
                    room: sofa.clone(),
                    by_admin: true,
                },
                Tell::Banned {
                    room: games.clone(),
                    name: games,
                    picture: None,
                    why: Banned::default(),
                },
                Tell::Gone {
                    room: sofa.clone(),
                    name: sofa,
                },
            ]
        );
    }

    #[test]
    fn each_event_gives_what_a_new_full_picture_would() {
        let cases = [
            (
                "stream.updated",
                stream("ANA", "Ana", "camera", "11:00:00", "720p"),
                {
                    let mut w = with(
                        "/inside/view/streams",
                        json!([
                            stream("ANA", "Ana", "camera", "11:00:00", "720p"),
                            stream("BIA", "Bia", "screen", "10:00:00", "1080p"),
                        ]),
                    );
                    w["inside"]["view"]["free"] = json!(4);
                    w
                },
            ),
            (
                "stream.updated",
                stream("BIA", "Bia", "screen", "10:00:00", "720p"),
                with(
                    "/inside/view/streams",
                    json!([stream("BIA", "Bia", "screen", "10:00:00", "720p")]),
                ),
            ),
            ("stream.ended", json!({ "code": "BIA", "kind": "screen" }), {
                let mut w = with("/inside/view/streams", json!([]));
                w["inside"]["view"]["free"] = json!(6);
                w
            }),
            (
                "stream.ended",
                json!({ "code": "BIA", "kind": "camera" }),
                before(),
            ),
            (
                "seats.updated",
                json!({ "total": 20, "taken": 3, "waiting": 1 }),
                with(
                    "/inside/view/seats",
                    json!({ "total": 20, "taken": 3, "waiting": 1 }),
                ),
            ),
            (
                "watch.updated",
                json!({ "code": "BIA", "sharerCode": "BIA", "kind": "screen" }),
                with(
                    "/inside/view/watching",
                    json!([
                        { "code": "BIA", "sharerCode": "BIA", "kind": "screen", "mine": false },
                        { "code": "ANA", "sharerCode": "BIA", "kind": "screen", "mine": true },
                    ]),
                ),
            ),
            (
                "watch.updated",
                json!({ "code": "ANA", "sharerCode": "CAI", "kind": "camera" }),
                with(
                    "/inside/view/watching",
                    json!([{ "code": "ANA", "sharerCode": "CAI", "kind": "camera", "mine": true }]),
                ),
            ),
            (
                "watch.cleared",
                json!({ "code": "ANA" }),
                with("/inside/view/watching", json!([])),
            ),
            (
                "person.arrived",
                json!({ "code": "CAI", "name": "Caio", "picture": null, "since": "2026-12-26T09:10:00Z" }),
                with(
                    "/inside/view/here",
                    json!([
                        here("CAI", "Caio", "09:10:00"),
                        here("ANA", "Ana", "09:30:00.5"),
                        here("BIA", "Bia", "09:00:00"),
                    ]),
                ),
            ),
            (
                "person.left",
                json!({ "code": "BIA" }),
                with("/inside/view/here", json!([here("ANA", "Ana", "09:30:00.5")])),
            ),
            (
                "person.changed",
                json!({ "code": "BIA", "name": "Beatriz", "picture": null }),
                {
                    let mut w = with(
                        "/inside/view/here",
                        json!([
                            here("BIA", "Beatriz", "09:00:00"),
                            here("ANA", "Ana", "09:30:00.5"),
                        ]),
                    );
                    w["inside"]["view"]["streams"][0]["name"] = json!("Beatriz");
                    w
                },
            ),
            (
                "person.changed",
                json!({ "code": "ANA", "name": "Aninha", "picture": "/p?v=2" }),
                {
                    let mut w = before();
                    for at in ["/me", "/inside/view/here/1"] {
                        w.pointer_mut(at).unwrap()["name"] = json!("Aninha");
                        w.pointer_mut(at).unwrap()["picture"] = json!("/p?v=2");
                    }
                    w
                },
            ),
            (
                "seat.updated",
                json!({ "status": "waiting", "place": 2 }),
                with("/inside/seat", json!({ "status": "waiting", "place": 2 })),
            ),
            (
                "seat.updated",
                json!({ "status": "out" }),
                with("/inside", Value::Null),
            ),
            // Of a room I'm not in any more.
            (
                "seat.updated",
                json!({ "room": "GAMES", "status": "out" }),
                before(),
            ),
            ("person.left", json!({ "room": "GAMES", "code": "BIA" }), before()),
            (
                "room.now",
                json!({ "code": "GAMES", "people": 3, "live": true }),
                with("/rooms/1", mine("GAMES", 3, true)),
            ),
            (
                "room.now",
                json!({ "code": "GAMES", "people": 3, "live": true, "version": 7 }),
                {
                    let mut room = mine("GAMES", 3, true);
                    room["version"] = json!(7);
                    with("/rooms/1", room)
                },
            ),
            // Who's in it and what's live. A kind from a newer API is left out, and not the rest.
            (
                "room.now",
                json!({ "code": "GAMES", "people": 1, "live": true, "version": 8,
                        "here": [face("BIA")], "streams": [{ "code": "BIA", "kind": "screen" }, { "code": "BIA", "kind": "smell" }] }),
                {
                    let mut room = mine("GAMES", 1, true);
                    room["version"] = json!(8);
                    room["here"] = json!([face("BIA")]);
                    room["streams"] = json!([{ "code": "BIA", "kind": "screen" }]);
                    with("/rooms/1", room)
                },
            ),
            // Whether Home may show it. An older API doesn't say, and it may.
            (
                "room.now",
                json!({ "code": "GAMES", "people": 1, "live": true,
                        "streams": [{ "code": "BIA", "kind": "screen", "preview": true }, { "code": "ANA", "kind": "screen", "preview": false }] }),
                {
                    let mut room = mine("GAMES", 1, true);
                    room["streams"] = json!([{ "code": "BIA", "kind": "screen" }, { "code": "ANA", "kind": "screen", "preview": false }]);
                    with("/rooms/1", room)
                },
            ),
            ("room.updated", json!({ "room": mine("GAMES", 1, false) }), {
                with("/rooms/1", mine("GAMES", 1, false))
            }),
            ("room.updated", json!({ "room": mine("NEW", 0, false) }), {
                let mut w = before();
                w["rooms"].as_array_mut().unwrap().push(mine("NEW", 0, false));
                w
            }),
            (
                "room.gone",
                json!({ "code": "GAMES" }),
                with("/rooms", json!([mine("SOFA", 2, true)])),
            ),
            ("room.gone", json!({ "code": "SOFA" }), {
                let mut w = with("/rooms", json!([mine("GAMES", 0, false)]));
                w["inside"] = Value::Null;
                w
            }),
            ("access.updated", json!({ "status": "NONE" }), {
                let mut w = with("/me/status", json!("NONE"));
                (w["rooms"], w["inside"]) = (Value::Null, Value::Null);
                w
            }),
        ];
        for (name, mut data, whole) in cases {
            // As the API sends what happens inside a room.
            let inside = !name.starts_with("room.") && !["person.changed", "access.updated"].contains(&name);
            if inside && data["room"].is_null() {
                data["room"] = json!("SOFA");
            }
            // It only says when to read the members again.
            let told = |now: Now| Now {
                members_news: picture(&before()).members_news,
                profile_news: picture(&before()).profile_news,
                comments_news: picture(&before()).comments_news,
                earlier_news: picture(&before()).earlier_news,
                // What's said once is no part of the picture.
                told: Vec::new(),
                ..told(now, name, &data)
            };
            let once = told(picture(&before()));
            assert_eq!(once, picture(&whole), "{name} {data}");
            assert_eq!(told(once.clone()), once, "twice: {name} {data}");
        }
    }

    #[test]
    fn the_members_are_worth_reading_again_after_a_change_and_after_a_cut() {
        let was = picture(&before());
        let changed = told(was.clone(), "members.changed", &json!({ "code": "SOFA" }));
        assert_ne!(changed.members_news, was.members_news);
        // One of them has another name.
        let bia = json!({ "code": "BIA", "name": "Beatriz", "picture": null });
        assert_ne!(
            told(was.clone(), "person.changed", &bia).members_news,
            was.members_news
        );
        let Ok(Some(whole)) = read("snapshot", &before().to_string()) else {
            panic!("no picture");
        };
        assert_ne!(changed.clone().after(whole).members_news, changed.members_news);
    }

    #[test]
    fn what_happened_earlier_is_worth_reading_again_after_whatever_changes_it() {
        let was = picture(&before());
        for (name, data) in [
            ("earlier.changed", json!({ "code": "SOFA" })),
            ("members.changed", json!({ "code": "SOFA" })),
            ("room.gone", json!({ "code": "GAMES" })),
            (
                "person.changed",
                json!({ "code": "BIA", "name": "Beatriz", "picture": null }),
            ),
            ("snapshot", before()),
        ] {
            assert_ne!(
                told(was.clone(), name, &data).earlier_news,
                was.earlier_news,
                "{name}"
            );
        }
        for (name, data) in [
            ("profile.changed", json!({ "code": "BIA", "name": "Bia" })),
            ("room.now", json!({ "code": "GAMES", "people": 3, "live": true })),
        ] {
            assert_eq!(
                told(was.clone(), name, &data).earlier_news,
                was.earlier_news,
                "{name}"
            );
        }
    }

    #[test]
    fn a_profile_is_worth_reading_again_after_a_change_and_after_a_cut() {
        let was = picture(&before());
        let changed = told(
            was.clone(),
            "profile.changed",
            &json!({ "code": "BIA", "name": "Bia" }),
        );
        assert_ne!(changed.profile_news, was.profile_news);
        let Ok(Some(whole)) = read("snapshot", &before().to_string()) else {
            panic!("no picture");
        };
        assert_ne!(changed.clone().after(whole).profile_news, changed.profile_news);
    }

    #[test]
    fn comments_are_worth_reading_again_after_a_change_and_after_a_cut() {
        let was = picture(&before());
        let changed = told(was.clone(), "comments.changed", &json!({ "code": "BIA" }));
        assert_ne!(changed.comments_news, was.comments_news);
        assert_eq!(changed.profile_news, was.profile_news);
        let Ok(Some(whole)) = read("snapshot", &before().to_string()) else {
            panic!("no picture");
        };
        assert_ne!(changed.clone().after(whole).comments_news, changed.comments_news);
    }

    #[test]
    fn what_is_said_once_is_kept_with_its_number() {
        let who = json!({ "code": "BIA", "name": "Bia", "picture": null });
        let mut now = told(
            picture(&before()),
            "room.asked",
            &json!({ "code": "SOFA", "name": "Sofa", "asker": who }),
        );
        for _ in 0..12 {
            now = told(
                now,
                "room.answered",
                &json!({ "code": "GAMES", "name": "Games", "in": true }),
            );
        }
        assert_eq!(now.told.len(), 8, "the oldest go");
        let (number, last) = now.told.last().unwrap();
        assert_eq!(*number, 13);
        let answered = Tell::Answered {
            room: "GAMES".into(),
            name: "Games".into(),
            let_in: true,
        };
        assert_eq!(*last, answered);
    }

    #[test]
    fn reactions_and_a_deleted_message_are_read() {
        let data = json!({ "room": "SOFA", "message": "M1",
                           "reactions": [{ "emoji": "🔥", "people": [{ "code": "BIA", "name": "Bia" }] }] });
        let Ok(Some(Event::Chat(News::Reacted(now)))) = read("message.reacted", &data.to_string()) else {
            panic!("not read");
        };
        assert_eq!((&*now.message, &*now.reactions[0].emoji), ("M1", "🔥"));
        assert_eq!(&*now.reactions[0].people[0].name, "Bia");
        let Ok(Some(Event::Chat(News::Deleted(gone)))) = read("message.deleted", &data.to_string()) else {
            panic!("not read");
        };
        assert_eq!((&*gone.room, &*gone.message), ("SOFA", "M1"));
        for name in ["message.reacted", "message.deleted"] {
            assert_eq!(read(name, r#"{"room":"SOFA"}"#), Ok(None));
            assert_eq!(told(picture(&before()), name, &data), picture(&before()));
        }
    }

    #[test]
    fn who_types_is_read_and_changes_nothing_here() {
        let data = json!({ "room": "SOFA", "code": "BIA", "name": "Bia", "on": true });
        let Ok(Some(Event::Chat(News::Types(types)))) = read("person.typing", &data.to_string()) else {
            panic!("not read");
        };
        assert_eq!((&*types.room, &*types.who.name, types.on), ("SOFA", "Bia", true));
        assert_eq!(read("person.typing", r#"{"room":"SOFA","on":true}"#), Ok(None));
        assert_eq!(
            told(picture(&before()), "person.typing", &data),
            picture(&before())
        );
    }

    #[test]
    fn a_message_is_read_and_changes_nothing_here() {
        let mut data = json!({ "room": "SOFA", "message": "M1", "code": "BIA", "name": "Bia", "picture": null,
                               "text": "a <b>\nc", "at": "2026-12-26T10:00:00Z" });
        let Ok(Some(Event::Chat(News::Sent(theirs)))) = read("message.sent", &data.to_string()) else {
            panic!("not read");
        };
        assert_eq!((theirs.text.as_str(), &theirs.mark), ("a <b>\nc", &None));
        data["mark"] = json!("my-own-mark");
        let Ok(Some(Event::Chat(News::Sent(mine)))) = read("message.sent", &data.to_string()) else {
            panic!("not read");
        };
        assert_eq!(mine.mark.as_deref(), Some("my-own-mark"));
        assert_eq!(
            told(picture(&before()), "message.sent", &data),
            picture(&before())
        );
        assert!(mine.answers.is_none());
        data["answers"] = json!({ "message": "M0", "code": "LEO", "name": "Leo", "text": "how it began" });
        let Ok(Some(Event::Chat(News::Sent(answer)))) = read("message.sent", &data.to_string()) else {
            panic!("not read");
        };
        let quoted = answer.answers.unwrap();
        assert_eq!(
            (&*quoted.message, &*quoted.code, quoted.gone),
            ("M0", "LEO", false)
        );
        data["text"] = Value::Null;
        assert_eq!(read("message.sent", &data.to_string()), Ok(None));
    }

    #[test]
    fn what_it_does_not_know_changes_nothing() {
        let was = picture(&before());
        for (name, data) in [
            ("room.exploded", r#"{"code":"BIA"}"#),
            ("comment.added", r#"{"code":"ANA"}"#),
            ("person.left", "{}"),
            ("person.left", r#"{"code":"BIA"}"#),
            ("room.updated", r#"{"room":{"code":"NEW"}}"#),
            ("person.left", "not json"),
            ("stream.updated", r#"{"kind":"hologram","code":"BIA"}"#),
            (
                "person.arrived",
                r#"{"code":"CAI","name":"Caio","since":"yesterday"}"#,
            ),
            ("seat.updated", "[]"),
        ] {
            assert_eq!(read(name, data), Ok(None), "{name} {data}");
        }
        let extra = json!({ "room": "SOFA", "code": "BIA", "mood": "good" });
        assert_eq!(told(was, "person.left", &extra).room.unwrap().here.len(), 1);
    }

    #[test]
    fn a_picture_from_another_version_is_still_read() {
        // Older: some lists aren't there. Newer: a kind of stream, a word for my access and one for my seat.
        let older = json!({ "me": before()["me"], "rooms": [{ "code": "SOFA", "name": "Sofá" }],
                             "inside": { "room": "SOFA", "seat": { "status": "in" }, "view": { "streams": [], "free": 6 } } });
        let room = picture(&older).room.unwrap();
        assert_eq!((room.seats, room.places, room.here.len()), (None, None, 0));

        let mut newer = before();
        newer["inside"]["view"]["streams"][0]["kind"] = json!("hologram");
        newer["me"]["status"] = json!("GUEST");
        newer["inside"]["seat"] = json!({ "status": "standing" });
        let now = picture(&newer);
        assert_eq!((now.seat, now.me.unwrap().access), (Seat::Unknown, Access::None));
        assert_eq!(now.room.unwrap().streams, []);
    }

    #[test]
    fn a_banner_of_a_newer_kind_is_no_reason_to_lose_the_picture() {
        let dot = json!({ "colour": "#102030", "x": 1, "y": 2, "strength": 3 });
        let banner = |colours: Value| {
            let mut whole = before();
            whole["me"]["bannerColours"] = colours;
            picture(&whole).me.unwrap().banner.colours
        };
        // The same colours, in a way this app doesn't know.
        let known = banner(json!({ "type": "waves", "colours": [dot] })).unwrap();
        assert_eq!((known.kind, known.colours.len()), (ColoursKind::Spots, 1));
        // Something else altogether: as without any.
        assert_eq!(banner(json!({ "type": "gradient", "from": "#102030" })), None);
        assert_eq!(banner(Value::Null), None);
    }

    #[test]
    fn a_room_that_cant_be_read_doesnt_take_the_others_with_it() {
        let whole = with("/rooms/1", json!({ "code": "GAMES" }));
        let now = picture(&whole);
        assert_eq!(
            now.rooms.iter().map(|room| &room.code).collect::<Vec<_>>(),
            ["SOFA"]
        );
    }

    #[test]
    fn a_picture_that_is_broken_says_so() {
        for broken in ["", "{}", r#"{"me":{"name":"Ana"},"rooms":[],"inside":null}"#] {
            assert_eq!(read("snapshot", broken), Err(Unreadable), "{broken}");
        }
    }
}
