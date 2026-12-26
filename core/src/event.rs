//! The API's events, by name: a full picture first, then one per change. The contract is xove-api's docs/events.md.
use crate::{
    now::{Access, Me, Seat},
    room::{Change, Code, Kind, Room},
};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Everything I may see now: it replaces all that was known.
    Snapshot(Box<Snapshot>),
    Room(Change),
    Seat(Seat),
    Access(Access),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Snapshot {
    pub me: Me,
    /// None with no seat and no place, or for someone who isn't a member.
    pub seat: Option<Seat>,
    /// None for someone who isn't a member.
    pub room: Option<Room>,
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
    }
    #[derive(Deserialize)]
    struct Renamed {
        code: Code,
        name: String,
        picture: Option<String>,
    }
    #[derive(Deserialize)]
    struct Status {
        status: Access,
    }
    fn json<T: DeserializeOwned>(data: &str) -> Option<T> {
        serde_json::from_str(data).ok()
    }

    let change = match name {
        "snapshot" => {
            let mut whole: Snapshot = json(data).ok_or(Unreadable)?;
            whole.room = whole.room.map(Room::in_order);
            return Ok(Some(Event::Snapshot(Box::new(whole))));
        }
        "seat.updated" => return Ok(json(data).map(Event::Seat)),
        "access.updated" => return Ok(json(data).map(|s: Status| Event::Access(s.status))),
        "stream.updated" => json(data).map(Change::Stream),
        "stream.ended" => json(data).map(|e: Ended| Change::StreamEnded {
            code: e.code,
            kind: e.kind,
        }),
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
    Ok(change.map(Event::Room))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::{Link, Now};
    use serde_json::{Value, json};

    /// The full picture as the API sends it to Ana, who has a seat: Bia shares her screen and Ana watches it.
    fn before() -> Value {
        json!({
            "me": { "email": "ana@example.test", "code": "ANA", "name": "Ana", "picture": null, "status": "MEMBER",
                    "admin": false, "banner": null, "confirm": false, "setUp": false },
            "seat": { "status": "in" },
            "room": {
                "streams": [stream("BIA", "Bia", "screen", "10:00:00", "1080p")],
                "free": 5, "places": 6, "seated": true,
                "seats": { "total": 20, "taken": 2, "waiting": 0 },
                "watching": [{ "code": "ANA", "sharerCode": "BIA", "kind": "screen", "mine": true }],
                "here": [here("BIA", "Bia", "09:00:00"), here("ANA", "Ana", "09:30:00.5")],
            },
            "admin": null,
        })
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
        assert_eq!((now.me.unwrap().access, now.entered), (Access::Member, false));
        let room = now.room.unwrap();
        assert_eq!((room.free, room.places), (5, Some(6)));
        assert_eq!(room.streams[0].settings.quality, "1080p");
        assert_eq!(room.name_of("ANA"), Some("Ana"));
        assert_eq!(room.watching[0].sharer_code, "BIA");
    }

    #[test]
    fn each_event_gives_what_a_new_full_picture_would() {
        let cases = [
            (
                "stream.updated",
                stream("ANA", "Ana", "camera", "11:00:00", "720p"),
                {
                    let mut w = with(
                        "/room/streams",
                        json!([
                            stream("ANA", "Ana", "camera", "11:00:00", "720p"),
                            stream("BIA", "Bia", "screen", "10:00:00", "1080p"),
                        ]),
                    );
                    w["room"]["free"] = json!(4);
                    w
                },
            ),
            (
                "stream.updated",
                stream("BIA", "Bia", "screen", "10:00:00", "720p"),
                with(
                    "/room/streams",
                    json!([stream("BIA", "Bia", "screen", "10:00:00", "720p")]),
                ),
            ),
            ("stream.ended", json!({ "code": "BIA", "kind": "screen" }), {
                let mut w = with("/room/streams", json!([]));
                w["room"]["free"] = json!(6);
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
                with("/room/seats", json!({ "total": 20, "taken": 3, "waiting": 1 })),
            ),
            (
                "watch.updated",
                json!({ "code": "BIA", "sharerCode": "BIA", "kind": "screen" }),
                with(
                    "/room/watching",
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
                    "/room/watching",
                    json!([{ "code": "ANA", "sharerCode": "CAI", "kind": "camera", "mine": true }]),
                ),
            ),
            (
                "watch.cleared",
                json!({ "code": "ANA" }),
                with("/room/watching", json!([])),
            ),
            (
                "person.arrived",
                json!({ "code": "CAI", "name": "Caio", "picture": null, "since": "2026-12-26T09:10:00Z" }),
                with(
                    "/room/here",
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
                with("/room/here", json!([here("ANA", "Ana", "09:30:00.5")])),
            ),
            (
                "person.changed",
                json!({ "code": "BIA", "name": "Beatriz", "picture": null }),
                {
                    let mut w = with(
                        "/room/here",
                        json!([
                            here("BIA", "Beatriz", "09:00:00"),
                            here("ANA", "Ana", "09:30:00.5"),
                        ]),
                    );
                    w["room"]["streams"][0]["name"] = json!("Beatriz");
                    w
                },
            ),
            (
                "person.changed",
                json!({ "code": "ANA", "name": "Aninha", "picture": "/p?v=2" }),
                {
                    let mut w = before();
                    for at in ["/me", "/room/here/1"] {
                        w.pointer_mut(at).unwrap()["name"] = json!("Aninha");
                        w.pointer_mut(at).unwrap()["picture"] = json!("/p?v=2");
                    }
                    w
                },
            ),
            (
                "seat.updated",
                json!({ "status": "waiting", "place": 2 }),
                with("/seat", json!({ "status": "waiting", "place": 2 })),
            ),
            // Who is here comes off with the full picture the API sends right after.
            (
                "seat.updated",
                json!({ "status": "out" }),
                with("/seat", Value::Null),
            ),
            ("access.updated", json!({ "status": "NONE" }), {
                let mut w = with("/me/status", json!("NONE"));
                (w["seat"], w["room"]) = (Value::Null, Value::Null);
                w
            }),
        ];
        for (name, data, whole) in cases {
            let once = told(picture(&before()), name, &data);
            assert_eq!(once, picture(&whole), "{name} {data}");
            assert_eq!(told(once.clone(), name, &data), once, "twice: {name} {data}");
        }
    }

    #[test]
    fn what_it_does_not_know_changes_nothing() {
        let was = picture(&before());
        for (name, data) in [
            ("room.exploded", r#"{"code":"BIA"}"#),
            ("comment.added", r#"{"code":"ANA"}"#),
            ("person.left", "{}"),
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
        let extra = json!({ "code": "BIA", "mood": "good" });
        assert_eq!(told(was, "person.left", &extra).room.unwrap().here.len(), 1);
    }

    #[test]
    fn a_picture_from_another_version_is_still_read() {
        // Older: some lists aren't there. Newer: a kind of stream, a word for my access and one for my seat.
        let older = json!({ "me": before()["me"], "seat": null, "room": { "streams": [], "free": 6 } });
        let room = picture(&older).room.unwrap();
        assert_eq!((room.seats, room.places, room.here.len()), (None, None, 0));

        let mut newer = before();
        newer["room"]["streams"][0]["kind"] = json!("hologram");
        newer["me"]["status"] = json!("GUEST");
        newer["seat"] = json!({ "status": "standing" });
        let now = picture(&newer);
        assert_eq!((now.seat, now.me.unwrap().access), (Seat::Unknown, Access::None));
        assert_eq!(now.room.unwrap().streams, []);
    }

    #[test]
    fn a_picture_that_is_broken_says_so() {
        for broken in ["", "{}", r#"{"me":{"name":"Ana"},"seat":null,"room":null}"#] {
            assert_eq!(read("snapshot", broken), Err(Unreadable), "{broken}");
        }
    }
}
