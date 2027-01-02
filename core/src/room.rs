//! The room, as the API describes it, and what each of its events changes.
use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// A person outside the API: their 8-character code.
pub type Code = String;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Screen,
    Camera,
}

impl Kind {
    /// As the API and a person say it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Camera => "camera",
        }
    }
}

/// What a stream is sent with, in the API's words, so one this app doesn't know still shows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Settings {
    pub quality: String,
    pub mode: String,
}

/// One live stream.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Stream {
    pub kind: Kind,
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    pub since: Timestamp,
    pub settings: Settings,
}

/// The room's seats: in total, taken (kept ones too), and how many people wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Seats {
    pub total: u32,
    pub taken: u32,
    pub waiting: u32,
}

/// `code` has `sharer_code`'s `kind` on their stage.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    pub code: Code,
    pub sharer_code: Code,
    pub kind: Kind,
}

/// Someone with a seat, since when.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Person {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    pub since: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Room {
    /// Oldest first.
    #[serde(default, deserialize_with = "known")]
    pub streams: Vec<Stream>,
    /// Stream places left.
    pub free: u32,
    /// How many streams can be live at once. Missing from an older API.
    pub places: Option<u32>,
    /// Missing from an older API.
    pub seats: Option<Seats>,
    /// One each at most.
    #[serde(default, deserialize_with = "known")]
    pub watching: Vec<Watch>,
    /// Who arrived first comes first. The API only tells someone with a seat.
    #[serde(default, deserialize_with = "known")]
    pub here: Vec<Person>,
}

/// The items this app understands: a newer API's new kind is left out, not the whole room.
pub(crate) fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Vec<T>, D::Error> {
    known_if_any(from).map(Option::unwrap_or_default)
}

/// The same, for a list that may be missing for a reason.
pub(crate) fn known_if_any<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    from: D,
) -> Result<Option<Vec<T>>, D::Error> {
    let items = Option::<Vec<Value>>::deserialize(from)?;
    let read = |item| serde_json::from_value(item).ok();
    Ok(items.map(|items| items.into_iter().filter_map(read).collect()))
}

/// One thing that what holds it can do without.
pub(crate) fn if_known<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    from: D,
) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(from)?).ok())
}

/// One change to the room. Each says how something is now, so hearing it twice changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Stream(Stream),
    StreamEnded {
        code: Code,
        kind: Kind,
    },
    Seats(Seats),
    Watches(Watch),
    WatchesNothing(Code),
    Arrived(Person),
    Left(Code),
    Renamed {
        code: Code,
        name: String,
        picture: Option<String>,
    },
}

impl Room {
    /// The order the lists promise, which the API doesn't for every one.
    pub fn in_order(mut self) -> Self {
        self.streams
            .sort_by(|a, b| (a.since, &a.code, a.kind).cmp(&(b.since, &b.code, b.kind)));
        self.watching.sort_by(|a, b| a.code.cmp(&b.code));
        self.here
            .sort_by(|a, b| (a.since, &a.code).cmp(&(b.since, &b.code)));
        self
    }

    pub fn after(mut self, change: Change) -> Self {
        let live = self.streams.len();
        match change {
            Change::Stream(s) => {
                self.streams.retain(|o| (&o.code, o.kind) != (&s.code, s.kind));
                self.streams.push(s);
            }
            Change::StreamEnded { code, kind } => self.streams.retain(|o| (&o.code, o.kind) != (&code, kind)),
            Change::Seats(seats) => self.seats = Some(seats),
            Change::Watches(w) => {
                self.watching.retain(|o| o.code != w.code);
                self.watching.push(w);
            }
            Change::WatchesNothing(code) => self.watching.retain(|o| o.code != code),
            Change::Arrived(p) => {
                self.here.retain(|o| o.code != p.code);
                self.here.push(p);
            }
            Change::Left(code) => self.here.retain(|o| o.code != code),
            Change::Renamed { code, name, picture } => {
                for s in self.streams.iter_mut().filter(|s| s.code == code) {
                    (s.name, s.picture) = (name.clone(), picture.clone());
                }
                for p in self.here.iter_mut().filter(|p| p.code == code) {
                    (p.name, p.picture) = (name.clone(), picture.clone());
                }
            }
        }
        // Every stream takes a place.
        let all = self.free as usize + live;
        self.free = all.saturating_sub(self.streams.len()) as u32;
        self.in_order()
    }

    /// A person's name, when the room shows it.
    pub fn name_of(&self, code: &str) -> Option<&str> {
        let here = self.here.iter().map(|p| (&p.code, &p.name));
        let live = self.streams.iter().map(|s| (&s.code, &s.name));
        here.chain(live)
            .find(|(c, _)| *c == code)
            .map(|(_, name)| name.as_str())
    }
}
