//! The people of the room I'm in, as its column lists them: who shares, everyone else, and me.
use crate::{
    now::{Me, Now},
    room::{Code, Kind, Room},
    view::Which,
};
use jiff::Timestamp;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    /// What they do now. With more than one, they show in turns.
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct People {
    /// Who shares, me too, the oldest stream first.
    pub live: Vec<Row>,
    /// Everyone else but me, who came first first.
    pub others: Vec<Row>,
    pub me: Row,
}

impl People {
    /// `mine` is what's on my stage: it's known here before the API says it back.
    pub fn of(now: &Now, mine: Option<&Which>) -> Self {
        let me = now.me.as_ref();
        let my_code = me.map_or("", |me| me.code.as_str());
        let mut all = Self {
            me: Row {
                code: my_code.into(),
                name: me.map(|me| me.name.clone()).unwrap_or_default(),
                picture: me.and_then(|me| me.picture.clone()),
                lines: vec![HANGING_AROUND.into()],
            },
            ..Self::default()
        };
        let Some(room) = &now.room else { return all };
        all.me.lines = lines(room, my_code, mine.map(|which| which.code.as_str()));
        let watched = |code: &str| {
            let watch = room.watching.iter().find(|watch| watch.code == code);
            watch.map(|watch| watch.sharer_code.as_str())
        };
        let row = |code: &str, name: &str, picture: &Option<String>| Row {
            code: code.into(),
            name: name.into(),
            picture: picture.clone(),
            lines: if code == my_code {
                all.me.lines.clone()
            } else {
                lines(room, code, watched(code))
            },
        };
        for stream in &room.streams {
            if all.live.iter().all(|row| row.code != stream.code) {
                all.live.push(row(&stream.code, &stream.name, &stream.picture));
            }
        }
        for person in &room.here {
            if person.code != my_code && all.live.iter().all(|row| row.code != person.code) {
                all.others.push(row(&person.code, &person.name, &person.picture));
            }
        }
        all
    }
}

const HANGING_AROUND: &str = "Hanging around";

/// What someone who shares these does.
pub fn shares(kinds: &[Kind]) -> Option<&'static str> {
    match (kinds.contains(&Kind::Screen), kinds.contains(&Kind::Camera)) {
        (true, true) => Some("Sharing a screen and a camera"),
        (true, false) => Some("Sharing a screen"),
        (false, true) => Some("Sharing a camera"),
        (false, false) => None,
    }
}

fn lines(room: &Room, code: &str, watched: Option<&str>) -> Vec<String> {
    let mut kinds = vec![Kind::Screen, Kind::Camera];
    kinds.retain(|kind| Which::new(code, *kind).is_live(&room.streams));
    let mut lines: Vec<String> = shares(&kinds).map(str::to_owned).into_iter().collect();
    let many = room
        .watching
        .iter()
        .filter(|watch| watch.sharer_code == code && watch.code != code);
    match many.count() {
        0 => {}
        many => lines.push(format!("{many} watching")),
    }
    // Someone who shares and has their own stream on the stage isn't watching anyone.
    let watched = watched.filter(|watched| *watched != code);
    if let Some(name) = watched.and_then(|watched| room.name_of(watched)) {
        lines.push(format!("Watching {name}"));
    }
    if lines.is_empty() {
        lines.push(HANGING_AROUND.into());
    }
    lines
}

/// Someone who has a stream on their stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watcher {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
}

/// Who has this on their stage: me first when I do, then the others, who came first first. My own is only seen by the
/// others. `mine`: it's on my stage, which is known here before the API says it back.
pub fn watchers(room: &Room, which: &Which, me: Option<&Me>, mine: bool) -> Vec<Watcher> {
    let my_code = me.map_or("", |me| me.code.as_str());
    let me = me.filter(|me| mine && which.code != me.code).map(|me| Watcher {
        code: me.code.clone(),
        name: me.name.clone(),
        picture: me.picture.clone(),
    });
    let has_it = |code: &str| {
        let mut all = room.watching.iter();
        code != my_code
            && all.any(|one| one.code == code && one.sharer_code == which.code && one.kind == which.kind)
    };
    let here = room.here.iter().filter(|person| has_it(&person.code));
    let others = here.map(|person| Watcher {
        code: person.code.clone(),
        name: person.name.clone(),
        picture: person.picture.clone(),
    });
    me.into_iter().chain(others).collect()
}

/// The same, up to now.
pub fn live_until_now(since: Timestamp) -> String {
    live_for(since, Timestamp::now())
}

/// How long it has been live: "38:05", and "1:02:05" from an hour on.
pub fn live_for(since: Timestamp, now: Timestamp) -> String {
    // This PC's clock can be behind the API's.
    let seconds = now.duration_since(since).as_secs().max(0);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{event, view::tests::which};

    /// Ana, me, watches Bia's screen. Leo shares a camera and watches Bia too. Rafa only is there.
    fn now() -> Now {
        let person = |code: &str, name: &str, minute: u32| {
            format!(
                r#"{{"code":"{code}","name":"{name}","picture":null,"since":"2026-12-29T09:0{minute}:00Z"}}"#
            )
        };
        let stream = |code: &str, name: &str, kind: &str, minute: u32| {
            format!(
                r#"{{"kind":"{kind}","code":"{code}","name":"{name}","picture":null,"since":"2026-12-29T10:0{minute}:00Z",
                "settings":{{"quality":"1080p","mode":"smooth"}}}}"#
            )
        };
        let whole = format!(
            r#"{{"me":{{"code":"ANA","name":"Ana","picture":null,"status":"MEMBER"}},"rooms":[],
            "inside":{{"room":"SOFA","seat":{{"status":"in"}},"view":{{"free":3,"streams":[{},{},{}],
            "watching":[{{"code":"ANA","sharerCode":"BIA","kind":"screen"}},{{"code":"LEO","sharerCode":"BIA","kind":"screen"}}],
            "here":[{},{},{},{}]}}}}}}"#,
            stream("BIA", "Bia", "screen", 0),
            stream("LEO", "Leo", "camera", 1),
            stream("BIA", "Bia", "camera", 2),
            person("RAFA", "Rafa", 0),
            person("ANA", "Ana", 1),
            person("LEO", "Leo", 2),
            person("BIA", "Bia", 3),
        );
        Now::default().after(event::read("snapshot", &whole).unwrap().unwrap())
    }

    #[test]
    fn who_shares_comes_first_and_everyone_is_there_once() {
        let people = People::of(&now(), Some(&which("BIA screen")));
        let codes = |rows: &[Row]| rows.iter().map(|row| row.code.clone()).collect::<Vec<_>>();
        assert_eq!(codes(&people.live), ["BIA", "LEO"]);
        assert_eq!(codes(&people.others), ["RAFA"]);
        assert_eq!(people.me.name, "Ana");
    }

    /// Who has this on their stage. I'm Ana.
    fn codes(room: &Room, what: &str, mine: bool) -> Vec<String> {
        let me = now().me.unwrap();
        let all = watchers(room, &which(what), Some(&me), mine);
        all.into_iter().map(|one| one.code).collect()
    }

    #[test]
    fn i_am_among_who_shares_too() {
        let mut now = now();
        let room = now.room.as_mut().unwrap();
        let mut mine = room.streams[0].clone();
        (mine.code, mine.name) = ("ANA".into(), "Ana".into());
        room.streams.push(mine);
        let people = People::of(&now, Some(&which("ANA screen")));
        assert_eq!(people.live.last(), Some(&people.me));
        assert_eq!((people.live.len(), people.others.len()), (3, 1));
        assert_eq!(people.me.lines, ["Sharing a screen"]);
        let room = now.room.unwrap();
        assert_eq!(
            codes(&room, "ANA screen", true),
            Vec::<String>::new(),
            "not by me"
        );
    }

    #[test]
    fn each_says_what_they_do_now() {
        let people = People::of(&now(), Some(&which("LEO camera")));
        assert_eq!(
            people.live[0].lines,
            ["Sharing a screen and a camera", "2 watching"]
        );
        assert_eq!(people.live[1].lines, ["Sharing a camera", "Watching Bia"]);
        assert_eq!(people.others[0].lines, ["Hanging around"]);
        assert_eq!(people.me.lines, ["Watching Leo"], "before the API says it back");
        assert_eq!(People::of(&now(), None).me.lines, ["Hanging around"]);
    }

    #[test]
    fn i_count_once_among_who_watches() {
        let now = now();
        let room = now.room.unwrap();
        assert_eq!(codes(&room, "BIA screen", true), ["ANA", "LEO"], "me first");
        assert_eq!(codes(&room, "BIA screen", false), ["LEO"]);
        assert_eq!(codes(&room, "LEO camera", true), ["ANA"]);
        let nobody = watchers(&room, &which("BIA screen"), None, false);
        assert_eq!(nobody.len(), 2, "before it's known who I am");
    }

    #[test]
    fn how_long_reads_as_a_clock() {
        let at = |time: &str| format!("2026-12-29T{time}Z").parse::<Timestamp>().unwrap();
        let since = at("10:00:00");
        for (now, reads) in [
            (at("10:00:07"), "00:07"),
            (at("10:38:05"), "38:05"),
            (at("11:02:05"), "1:02:05"),
            (at("09:59:58"), "00:00"),
        ] {
            assert_eq!(live_for(since, now), reads);
        }
    }

    #[test]
    fn with_no_room_there_is_only_me() {
        let now = Now { room: None, ..now() };
        let people = People::of(&now, None);
        assert!(people.live.is_empty() && people.others.is_empty());
        assert_eq!(people.me.lines, ["Hanging around"]);
    }
}
