//! What the log on this PC can say. It's read by whoever helps with a problem, so nothing in it says who someone is, where
//! they are or what they do: no name, code, room, title, program, address, token or folder.
//!
//! That can't happen by mistake: an `Entry` is `Copy`, so it can't hold a text that was made while Xovê runs. What others
//! say, as Windows and the video server do in an error, goes through a `Why`, which keeps only what it knows already.
use crate::{
    camera::NoCamera,
    now::Link,
    recording::Heard,
    room::Kind,
    sharing::{Choice, Ended, LOW, Limits, MAIN, Making, NotShown, Note, Report, Sent, Way},
    sound::Sound,
    status::{Route, Video},
};
use std::fmt::{self, Display, Formatter};

/// What Xovê, Windows and the video server say in an error, as far as it's known here. Xovê's own are in `share/src` and
/// `app/src/streams`, and a test looks for those that aren't in this list.
const WORDS: [&str; 109] = [
    // The card, and the picture on it.
    "the card gave no device",
    "the card gave no context",
    "the card gave no picture to draw on",
    "the card can't draw on this picture",
    "the graphics card was reset again and again",
    "the graphics card didn't come back",
    "it went again",
    "only the processor draws yet",
    "the window is drawn by another graphics card",
    "no counter",
    "nowhere to draw",
    "no picture to draw on",
    "there's no picture yet",
    // Capturing.
    "the screen isn't back yet",
    "it has no size",
    "it gave no picture",
    "it isn't there any more",
    "it isn't shared any more",
    "it isn't whole",
    "a camera is opened in another way",
    "a screen and a camera are shared each by itself",
    "it wasn't pressed for a camera",
    "it was closed",
    "no picture in ",
    "no picture for ",
    "it isn't wanted any more",
    // Encoding.
    "there is no AMD card, or its driver is too old",
    "AMD's encoder didn't open",
    "AMD's encoder refused a picture",
    "AMD's encoder gave an empty frame",
    "AMD's encoder failed",
    "this card has no encoder that Windows knows",
    "the encoder refused the card",
    "the encoder refused this video",
    "the encoder refused these pictures",
    "the encoder stopped answering",
    "the encoder failed",
    "the encoder gave no frame",
    "the encoder gave an empty frame",
    "Windows gave no manager",
    "Windows gave no memory",
    "Windows gave no list",
    "Windows gave nothing",
    // Sending.
    "it has no track",
    "it isn't in the room",
    "not sent",
    "the video server doesn't let me",
    // Its sound.
    "recording isn't offered",
    "this Windows can't record a program",
    "this program can't be recorded without Xovê",
    "that would record Xovê itself",
    "this sound can't be recorded",
    "Windows didn't answer",
    "Windows doesn't say who has a sound",
    "no output says who has a sound",
    "nobody knows whose window it is",
    "this program isn't in the list",
    "too many apps were chosen",
    "what records can't be opened",
    "what records says something else",
    "Xovê says something else",
    "and Windows doesn't let what records end",
    "it didn't start in time",
    "it stopped answering",
    "it was told to stop",
    "it broke off",
    "it broke",
    "it ended",
    // Watching.
    "Windows has no decoder for it",
    "this decoder doesn't use the graphics card",
    "no picture this can show",
    "half a picture",
    "no picture",
    "no texture",
    "no device",
    "not Direct3D 12",
    "nowhere to go",
    "not a size",
    "too big",
    "too long",
    "no manager",
    // The video server, in its library's words.
    "signal failure",
    "internal webrtc failure",
    "connection error",
    "internal error",
    "client error",
    "server error",
    "handshake error",
    "transport connection error",
    "transport closed",
    "access token has invalid characters",
    "failed to parse the url",
    "server sent leave during reconnect",
    "wait_pc_connection timed out",
    "could not establish publisher connection",
    "track publication timed out",
    "track publication cancelled",
    "already published",
    "engine is closed",
    "already closed",
    "Failed to initialize platform audio",
    "Device not found",
    // A crash.
    "the graphics card is gone",
    "the window's thread is this one",
    "called `Option::unwrap()` on a `None` value",
    "called `Result::unwrap()` on an `Err` value",
    "index out of bounds",
    // Windows' connections.
    "timed out",
    "os error",
];

/// After these comes a number that says more, and is never anybody's.
const NUMBERED: [&str; 9] = [
    "no picture in ",
    "no picture for ",
    "AMD's encoder didn't open",
    "AMD's encoder refused a picture",
    "AMD's encoder failed",
    "client error",
    "server error",
    "handshake error",
    "os error",
];

/// Why something failed: words that are in this program, and Windows' number for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Why {
    known: [Option<(&'static str, Option<u16>)>; 4],
    code: Option<u32>,
}

impl Why {
    /// In Xovê's own words, which are written in its code.
    pub fn ours(words: &'static str) -> Self {
        Self {
            known: [Some((words, None)), None, None, None],
            code: None,
        }
    }

    /// Of an error's text, whoever wrote it, only what's known. The rest can have anything in it, and is left out.
    pub fn of(text: &str) -> Self {
        let mut found: Vec<(usize, &'static str)> = WORDS
            .iter()
            .filter_map(|words| Some((text.find(words)?, *words)))
            .collect();
        // Of two that begin at the same place, the longer one says more.
        found.sort_by_key(|(at, words)| (*at, std::cmp::Reverse(words.len())));
        let (mut known, mut count, mut from) = ([None; 4], 0, 0);
        for (at, words) in found {
            if at >= from && count < known.len() {
                from = at + words.len();
                let number = NUMBERED.contains(&words).then(|| number(&text[from..])).flatten();
                known[count] = Some((words.trim_end(), number));
                count += 1;
            }
        }
        Self {
            known,
            code: code(text),
        }
    }
}

/// ` (17)`, `: 401 Unauthorized` or ` 10061)`: the number that comes at once.
fn number(after: &str) -> Option<u16> {
    let after = after.trim_start_matches([' ', '(', ':']);
    let long = after
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(after.len());
    let ends = after[long..]
        .chars()
        .next()
        .is_none_or(|next| matches!(next, ')' | ' '));
    ends.then(|| after[..long].parse().ok()).flatten()
}

/// Windows' number for an error, `0x80004005`. Each one begins with 8, C or D.
fn code(text: &str) -> Option<u32> {
    text.match_indices("0x").find_map(|(at, _)| {
        let digits = text.get(at + 2..at + 10)?;
        let alone = |letter: Option<char>| letter.is_none_or(|letter| !letter.is_alphanumeric());
        let code = u32::from_str_radix(digits, 16).ok()?;
        let is_one = matches!(code >> 28, 0x8 | 0xC | 0xD);
        (is_one && alone(text[..at].chars().next_back()) && alone(text[at + 10..].chars().next()))
            .then_some(code)
    })
}

impl Display for Why {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (words, number) in self.known.iter().flatten() {
            if !std::mem::take(&mut first) {
                to.write_str(": ")?;
            }
            to.write_str(words)?;
            if let Some(number) = number {
                write!(to, " {number}")?;
            }
        }
        match (first, self.code) {
            (true, None) => to.write_str("an error with no known words"),
            (true, Some(code)) => write!(to, "0x{code:08X}"),
            (false, Some(code)) => write!(to, " (0x{code:08X})"),
            (false, None) => Ok(()),
        }
    }
}

impl From<&NoCamera> for Why {
    fn from(why: &NoCamera) -> Self {
        match why {
            NoCamera::None => Self::ours("there's no such camera"),
            NoCamera::Taken => Self::ours("another program has the camera"),
            NoCamera::Blocked => Self::ours("Windows' privacy settings block it"),
            NoCamera::Gone => Self::ours("the camera was unplugged"),
            NoCamera::Failed(why) => Self::of(why),
        }
    }
}

impl From<&Ended> for Why {
    fn from(why: &Ended) -> Self {
        match why {
            Ended::Gone => Self::ours("what was shared isn't there any more"),
            Ended::Camera(why) => why.into(),
            Ended::Failed(why) => Self::of(why),
        }
    }
}

/// The API's own words can have a name in them.
impl From<&NotShown> for Why {
    fn from(why: &NotShown) -> Self {
        use crate::api::Problem;
        Self::ours(match why {
            NotShown::Full(_) => "every place is taken",
            NotShown::Stopped(_) => "whoever looks after the room stopped it",
            NotShown::NoSeat(_) => "it has no seat of mine",
            NotShown::Other(Problem::SignedOut) => "I'm signed out",
            NotShown::Other(Problem::TooMany(_)) => "it was asked too often",
            NotShown::Other(Problem::Refused(_) | Problem::Banned(_)) => "it refused",
            NotShown::Other(Problem::NotReached) => "it didn't answer",
        })
    }
}

/// A short text whose letters were looked at one by one before they got here.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Short {
    letters: [u8; Self::MOST],
    long: usize,
}

impl Short {
    const MOST: usize = 64;

    /// What doesn't fit isn't kept in part.
    fn of(text: &str) -> Option<Self> {
        let mut letters = [0; Self::MOST];
        letters.get_mut(..text.len())?.copy_from_slice(text.as_bytes());
        Some(Self {
            letters,
            long: text.len(),
        })
    }
}

impl Display for Short {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        to.write_str(std::str::from_utf8(&self.letters[..self.long]).unwrap_or_default())
    }
}

impl fmt::Debug for Short {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        write!(to, "{self}")
    }
}

/// What makers call their cards.
#[rustfmt::skip]
const CARDS: [&str; 52] = [
    "AMD", "ATI", "Radeon", "RX", "XT", "XTX", "GRE", "PRO", "Pro", "Vega", "FirePro", "Ryzen", "Graphics",
    "NVIDIA", "GeForce", "RTX", "GTX", "GT", "Ti", "SUPER", "TITAN", "Quadro", "Tesla", "Laptop", "GPU", "Max-Q", "Ada",
    "Generation", "Intel", "Arc", "Iris", "Xe", "UHD", "HD", "Plus", "Qualcomm", "Adreno", "Snapdragon", "Microsoft",
    "Basic", "Render", "Display", "Driver", "Adapter", "Remote", "Hyper-V", "Video", "VMware", "VirtualBox", "Family",
    "Series", "Mobile",
];

/// A graphics card's model. What isn't a maker's word or a model's number is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardName(Option<Short>);

impl CardName {
    pub fn of(said: &str) -> Self {
        let plain = said
            .replace("(R)", "")
            .replace("(TM)", "")
            .replace(['®', '™'], "");
        let is_model = |word: &str| {
            word.len() <= 6
                && word.bytes().any(|letter| letter.is_ascii_digit())
                && word
                    .bytes()
                    .all(|letter| letter.is_ascii_digit() || letter.is_ascii_uppercase())
        };
        let words: Vec<_> = plain
            .split_whitespace()
            .filter(|word| CARDS.contains(word) || is_model(word))
            .collect();
        // A number alone could be anything's.
        let is_a_card = words.iter().any(|word| CARDS.contains(word));
        Self(Short::of(&words.join(" ")).filter(|_| is_a_card))
    }
}

impl Display for CardName {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(name) => name.fmt(to),
            None => to.write_str("a card with no known name"),
        }
    }
}

/// Where in the code it crashed: a file of Xovê's or of a library's with its line, or a place in one of Windows' parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place(Option<Short>);

/// The folders just before `src`. A library's own has its version: `slint-1.19.1`.
const SOURCES: [&str; 9] = [
    "app",
    "core",
    "design",
    "share",
    "alloc",
    "std",
    "livekit",
    "libwebrtc",
    "webrtc-sys",
];
/// How the files of Xovê, of Windows and of the cards' makers begin. Any other program's would say that it's there.
const PARTS: [&str; 17] = [
    "xove.exe",
    "ntdll",
    "kernel",
    "ucrt",
    "vcruntime",
    "msvcp",
    "d3d",
    "dxgi",
    "dcomp",
    "dwm",
    "mf",
    "user32",
    "amd",
    "ati",
    "nv",
    "igd",
    "igc",
];

impl Place {
    /// As `crash.txt` has it.
    pub fn of(said: &str) -> Self {
        let plain = |letter: u8| letter.is_ascii_alphanumeric() || b"/._-".contains(&letter);
        let in_code = |said: &str| {
            let (file, line) = said.rsplit_once(':')?;
            line.parse::<u32>().ok()?;
            let (folder, rest) = file.split_once("/src/")?;
            let has_version = folder.rsplit_once('-').is_some_and(|(_, version)| {
                version.contains('.') && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            });
            let known = SOURCES.contains(&folder) || has_version;
            (known && rest.ends_with(".rs") && file.bytes().all(plain)).then_some(())
        };
        let in_a_part = |said: &str| {
            let (name, at) = said.split_once("+0x")?;
            u64::from_str_radix(at, 16).ok()?;
            let name = name.to_ascii_lowercase();
            (PARTS.iter().any(|part| name.starts_with(part)) && name.bytes().all(plain)).then_some(())
        };
        let known = in_code(said).or_else(|| in_a_part(said));
        Self(known.and_then(|()| Short::of(said)))
    }
}

impl Display for Place {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(place) => place.fmt(to),
            None => to.write_str("a place with no known name"),
        }
    }
}

/// A graphics card of this PC, by its maker's numbers too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: CardName,
    pub maker: u32,
    pub model: u32,
    /// As the maker writes it, in four parts.
    pub driver: Option<[u16; 4]>,
}

/// How much of this PC's sound goes: never which apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hears {
    Nothing,
    All,
    Some,
}

impl From<&Sound> for Hears {
    fn from(sound: &Sound) -> Self {
        match (sound.on, sound.apps.is_all()) {
            (false, _) => Self::Nothing,
            (true, true) => Self::All,
            (true, false) => Self::Some,
        }
    }
}

/// What's shared, without which one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Window,
    Screen,
    Camera,
}

/// A second of a share, in numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Second {
    kind: Kind,
    making: Making,
    captured: u32,
    picture: (u32, u32),
    main: Sent,
    low: Sent,
    sound: Heard,
}

impl From<&Report> for Second {
    fn from(report: &Report) -> Self {
        Self {
            kind: report.kind,
            making: report.making,
            captured: report.captured,
            picture: report.picture,
            main: report.main,
            low: report.low,
            sound: report.sound,
        }
    }
}

impl Second {
    /// Fewer pictures went than were due.
    pub fn is_behind(&self) -> bool {
        [self.main, self.low]
            .iter()
            .any(|one| one.due > 20 && one.sent * 10 < one.due * 9)
    }
}

impl Display for Second {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        let (width, height) = self.picture;
        write!(
            to,
            "{}{}: {} captured at {width}x{height}",
            self.making.way.name(),
            if self.making.halved { ", halved" } else { "" },
            self.captured,
        )?;
        let tracks: &[_] = match self.kind {
            Kind::Screen => &[(MAIN, self.main), (LOW, self.low)],
            Kind::Camera => &[(crate::camera::CAMERA, self.main)],
        };
        for (name, one) in tracks {
            if !one.watched {
                write!(to, "; {name} not watched")?;
                continue;
            }
            write!(
                to,
                "; {name} {}x{} {}/{} fps, {:.1} of {:.1} Mbit/s, {:.0} ms",
                one.width,
                one.height,
                one.sent,
                one.due,
                one.bits as f64 / 1e6,
                f64::from(one.target) / 1e6,
                one.slowest_ms
            )?;
        }
        match self.kind {
            Kind::Screen => write!(to, "; {}", self.sound.name()),
            Kind::Camera => Ok(()),
        }
    }
}

/// Which seconds of a share are written: the first ones, one now and then, and a few of those that fall behind. One that's
/// behind for an hour would push everything else out of the log.
#[derive(Debug, Default)]
pub struct Pace {
    seconds: u32,
    behind: u32,
}

impl Pace {
    const FIRST: u32 = 5;
    const WELL: u32 = 30;
    const BEHIND: u32 = 3;

    pub fn writes(&mut self, second: &Second) -> bool {
        self.seconds += 1;
        if self.seconds <= Self::FIRST || self.seconds.is_multiple_of(Self::WELL) {
            self.behind = 0;
            return true;
        }
        if !second.is_behind() {
            return false;
        }
        self.behind += 1;
        self.behind <= Self::BEHIND
    }
}

/// My screen or my camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Share {
    NotStarted(Why),
    Started {
        /// Xovê's own.
        version: &'static str,
        card: CardName,
        what: What,
        choice: Choice,
        sound: Hears,
        limits: Limits,
    },
    Second(Second),
    Halved,
    Moved {
        from: Way,
        to: Way,
        why: Why,
    },
    Reset(Why),
    NoSound(Why),
    AppLeftOut(Why),
    NotShownToMe(Why),
    SoundNotChanged(Why),
    SoundNotTakenAway(Why),
    NotSent(Why),
    Refused(Why),
    SentAgain,
    Changed(Choice),
    NotChanged(Why),
    Stopped {
        seconds: u32,
        why: Why,
    },
}

impl From<&Note> for Share {
    fn from(note: &Note) -> Self {
        match note {
            Note::Halved => Self::Halved,
            Note::Moved { from, to, why } => Self::Moved {
                from: *from,
                to: *to,
                why: Why::of(why),
            },
            Note::Reset { why } => Self::Reset(Why::of(why)),
            Note::NoSound { why } => Self::NoSound(Why::of(why)),
            // It begins with the app's name.
            Note::LeftOut { why } => Self::AppLeftOut(Why::of(why)),
        }
    }
}

struct Chosen(Choice);

impl Display for Chosen {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        let Choice { quality, sixty, mode } = self.0;
        let rate = if sixty { 60 } else { 30 };
        write!(to, "{} at {rate} fps, {}", quality.name(), mode.name())
    }
}

impl Display for Share {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStarted(why) => write!(to, "not started: {why}"),
            Self::Started {
                version,
                card,
                what,
                choice,
                sound,
                limits,
            } => {
                let what = match what {
                    What::Window => "a window",
                    What::Screen => "a screen",
                    What::Camera => "a camera",
                };
                let sound = match sound {
                    Hears::Nothing => "without sound",
                    Hears::All => "with sound",
                    Hears::Some => "with the sound of some apps",
                };
                write!(
                    to,
                    "started: Xovê {version}, {card}, {what} {sound}, {}, at most {:.1} and {:.1} Mbit/s",
                    Chosen(*choice),
                    f64::from(limits.full) / 1e6,
                    f64::from(limits.half) / 1e6
                )
            }
            Self::Second(second) => second.fmt(to),
            Self::Halved => to.write_str("it couldn't keep up at 60: 30 pictures a second"),
            Self::Moved { from, to: next, why } => {
                write!(to, "from {} to {}: {why}", from.name(), next.name())
            }
            Self::Reset(why) => write!(
                to,
                "Windows reset the graphics card, and it's sent from it again: {why}"
            ),
            Self::NoSound(why) => write!(to, "its sound can't be shared: {why}"),
            Self::AppLeftOut(why) => write!(to, "an app's sound can't be shared: {why}"),
            Self::NotShownToMe(why) => write!(to, "not shown to me: {why}"),
            Self::SoundNotChanged(why) => write!(to, "its sound wasn't changed: {why}"),
            Self::SoundNotTakenAway(why) => write!(to, "its sound wasn't taken away: {why}"),
            Self::NotSent(why) => write!(to, "not sent: {why}"),
            Self::Refused(why) => write!(to, "the API said no: {why}"),
            Self::SentAgain => to.write_str("sent again, after a cut"),
            Self::Changed(choice) => write!(to, "changed: {}", Chosen(*choice)),
            Self::NotChanged(why) => write!(to, "not changed: {why}"),
            Self::Stopped { seconds, why } => write!(to, "stopped after {seconds} s: {why}"),
        }
    }
}

/// My microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Microphone {
    On,
    OnAgain,
    NotTurnedOn(Why),
    NotOpen(Why),
    NotSent(Why),
    ClosedInACut,
    Another,
    Lost(Why),
    Off(Why),
}

impl Display for Microphone {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        to.write_str("microphone ")?;
        match self {
            Self::On => to.write_str("on"),
            Self::OnAgain => to.write_str("on again, after a cut"),
            Self::NotTurnedOn(why) => write!(to, "not turned on: {why}"),
            Self::NotOpen(why) => write!(to, "not open: {why}"),
            Self::NotSent(why) => write!(to, "not sent: {why}"),
            Self::ClosedInACut => to.write_str("closed during a cut"),
            Self::Another => to.write_str("changed for another one"),
            Self::Lost(why) => write!(to, "lost: {why}"),
            Self::Off(why) => write!(to, "off: {why}"),
        }
    }
}

/// The connection to the video server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    NotInRoom,
    Connecting,
    Connected(Option<Route>),
    NotReached(Option<Why>),
    TakenOver,
    /// As the video server says it, one of a few.
    Ended(&'static str),
}

impl From<&Video> for Call {
    fn from(video: &Video) -> Self {
        match video {
            Video::NotInRoom => Self::NotInRoom,
            Video::Connecting => Self::Connecting,
            Video::Connected(route) => Self::Connected(*route),
            Video::NotReached(why) => Self::NotReached((!why.is_empty()).then(|| Why::of(why))),
            Video::TakenOver => Self::TakenOver,
        }
    }
}

/// What plays the room on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ears {
    Open,
    /// Windows plays on another output now.
    Moved,
    /// There's nothing to play on.
    Nowhere,
    NotOpen(Why),
}

/// One line of the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    Opened {
        version: &'static str,
        /// By itself, after a crash.
        again: bool,
    },
    Closed,
    Windows {
        version: [u32; 3],
    },
    Card(Card),
    /// What draws the window: a graphics card, or the processor.
    Drawn {
        by_card: bool,
    },
    Crashed {
        code: u32,
        place: Place,
        why: Why,
    },
    Sleeps,
    Wakes,
    Api(Link),
    Video(Call),
    Ears(Ears),
    /// Someone's video can't be opened here.
    NotDecoded(Why),
    /// None can, on the graphics card.
    CardDoesntDecode(Why),
    Share(Kind, Share),
    Microphone(Microphone),
    /// This many entries came faster than they could be written.
    Missed(u32),
}

impl Display for Entry {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Opened {
                version,
                again: false,
            } => write!(to, "Xovê {version} opened"),
            Self::Opened { version, again: true } => write!(to, "Xovê {version} opened again, after a crash"),
            Self::Closed => to.write_str("Xovê closed"),
            Self::Windows {
                version: [major, minor, build],
            } => write!(to, "Windows {major}.{minor}.{build}"),
            Self::Card(card) => {
                write!(
                    to,
                    "graphics card: {} ({:04X}:{:04X})",
                    card.name, card.maker, card.model
                )?;
                match card.driver {
                    Some([a, b, c, d]) => write!(to, ", driver {a}.{b}.{c}.{d}"),
                    None => to.write_str(", driver not known"),
                }
            }
            Self::Drawn { by_card: true } => to.write_str("the window is drawn by the graphics card"),
            Self::Drawn { by_card: false } => to.write_str("the window is drawn by the processor"),
            Self::Crashed { code, place, why } => write!(to, "Xovê crashed: 0x{code:08X} at {place}: {why}"),
            Self::Sleeps => to.write_str("the PC goes to sleep"),
            Self::Wakes => to.write_str("the PC woke up"),
            Self::Api(link) => write!(
                to,
                "API: {}",
                match link {
                    Link::Connecting => "connecting",
                    Link::Live => "connected",
                    Link::Cut => "connection lost, trying again",
                    Link::TooMany => "too many are open, trying again",
                    Link::SignedOut => "signed out",
                }
            ),
            Self::Video(call) => {
                to.write_str("video: ")?;
                match call {
                    Call::NotInRoom => to.write_str("not in a room"),
                    Call::Connecting => to.write_str("connecting"),
                    Call::Connected(None) => to.write_str("connected"),
                    Call::Connected(Some(Route::Udp)) => to.write_str("connected over UDP"),
                    Call::Connected(Some(Route::Tcp)) => to.write_str("connected over TCP"),
                    Call::NotReached(None) => to.write_str("not reached, trying again"),
                    Call::NotReached(Some(why)) => write!(to, "not reached, trying again: {why}"),
                    Call::TakenOver => to.write_str("joined from another Xovê"),
                    Call::Ended(why) => write!(to, "connection ended: {why}"),
                }
            }
            Self::Ears(ears) => {
                to.write_str("sound: ")?;
                match ears {
                    Ears::Open => to.write_str("plays"),
                    Ears::Moved => to.write_str("another output"),
                    Ears::Nowhere => to.write_str("nothing to play on"),
                    Ears::NotOpen(why) => write!(to, "can't play: {why}"),
                }
            }
            Self::NotDecoded(why) => write!(to, "a video can't be decoded: {why}"),
            Self::CardDoesntDecode(why) => write!(to, "the graphics card can't decode videos: {why}"),
            Self::Share(kind, share) => write!(to, "{}: {share}", kind.word()),
            Self::Microphone(microphone) => microphone.fmt(to),
            Self::Missed(count) => write!(to, "{count} lines weren't written"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Problem, apps::Apps};
    use std::{fs, path::Path};

    /// What may never be in the log. Each goes into every way in, in the words that an error would have around it.
    const PRIVATE: [&str; 16] = [
        // Made up, and in pieces so that no scanner takes it for a real one.
        concat!(
            "eyJ",
            "hbGciOiJIUzI1NiJ9.",
            "eyJ",
            "zdWIiOiJBTkEifQ.",
            "c2lnbmF0dXJl"
        ),
        "wss://calls.example.com/rtc?access_token=abc123",
        "192.168.0.17:7880",
        "Ana Souza",
        "ana@example.com",
        "K7Q2PX9M",
        "K7Q2-PX9M",
        "Movie night",
        "Bank statement - Notepad",
        "chat.exe",
        "secret-game.exe",
        r"C:\Users\Ana\AppData\Local\Xove\session",
        r"C:\Users\Ana",
        "DESKTOP-ANA01",
        "see you at 8, bring the cake",
        "{0.0.0.00000000}.{5e3a1c2b-ana}",
    ];

    /// How Windows, the video server and Xovê put things into their errors.
    fn said(what: &str) -> Vec<String> {
        vec![
            what.to_owned(),
            format!("{what}: it didn't start in time"),
            format!("the encoder refused the card: {what} (0x80070005)"),
            format!("engine: signal failure: failed to parse the url: {what}"),
            format!("signal failure: client error: 401 Unauthorized - {what}"),
            format!("client error: {what}"),
            format!("os error {what}"),
            format!("request error: NotAllowed - {what}"),
            format!("The system cannot find {what}. (os error 2)"),
            format!("0x{what}"),
            format!("0x80004005{what}"),
            format!("{what}/src/made.rs:12"),
            format!("{what}+0x1234"),
            format!("AMD Radeon {what} 7900"),
        ]
    }

    /// Everything that takes a text from somewhere else.
    fn entries(text: &str) -> Vec<Entry> {
        let (why, card) = (Why::of(text), CardName::of(text));
        let all = || text.to_owned();
        let share = |share| Entry::Share(Kind::Screen, share);
        let notes = [
            Note::Moved {
                from: Way::Amd,
                to: Way::Windows,
                why: all(),
            },
            Note::Reset { why: all() },
            Note::NoSound { why: all() },
            Note::LeftOut { why: all() },
        ];
        let ends = [Ended::Failed(all()), Ended::Camera(NoCamera::Failed(all()))];
        let noes = [
            NotShown::Full(all()),
            NotShown::NoSeat(all()),
            NotShown::Other(Problem::Refused(all())),
        ];
        let mut entries: Vec<Entry> = notes.iter().map(|note| share(note.into())).collect();
        entries.extend(ends.iter().map(|end| {
            let why = end.into();
            share(Share::Stopped { seconds: 1, why })
        }));
        entries.extend(noes.iter().map(|no| share(Share::Refused(no.into()))));
        entries.extend([
            Entry::Video((&Video::NotReached(all())).into()),
            Entry::Microphone(Microphone::NotOpen(why)),
            Entry::Ears(Ears::NotOpen(why)),
            Entry::NotDecoded(why),
            Entry::Crashed {
                code: 0xE058_4F56,
                place: Place::of(text),
                why,
            },
            Entry::Card(Card {
                name: card,
                maker: 0x1002,
                model: 0x744C,
                driver: None,
            }),
        ]);
        entries
    }

    #[test]
    fn nothing_private_gets_in_whoever_says_it() {
        for private in PRIVATE {
            for text in said(private) {
                for entry in entries(&text) {
                    let line = entry.to_string();
                    // Nor a part of it, such as the name inside a folder.
                    for part in private.split([' ', '\\', '/', '?', '=', '@', ':', '.', '-']) {
                        let is_ours = part.len() < 3 || ["the", "you", "see"].contains(&part);
                        assert!(
                            is_ours || !line.contains(part),
                            "{part:?} of {text:?} is in {line:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_entry_cant_hold_a_text_made_while_it_runs() {
        fn owns_nothing<T: Copy + Send + 'static>() {}
        owns_nothing::<Entry>();
    }

    #[test]
    fn which_apps_are_off_isnt_said() {
        let some: Apps = serde_json::from_str(r#"{"others":true,"but":{"chat.exe":"Chat"}}"#).unwrap();
        let sound = |on, apps| Hears::from(&Sound { on, apps });
        assert!(!some.is_all());
        assert_eq!(sound(true, some.clone()), Hears::Some);
        assert_eq!(sound(false, some), Hears::Nothing);
        assert_eq!(sound(true, Apps::default()), Hears::All);
    }

    #[test]
    fn what_an_error_is_about_stays() {
        for (text, stays) in [
            (
                "the encoder refused the card: Falha não especificada (0x80004005)",
                "the encoder refused the card (0x80004005)",
            ),
            ("AMD's encoder didn't open (17)", "AMD's encoder didn't open 17"),
            (
                "the encoder failed (HRESULT(0xC00D36B2))",
                "the encoder failed (0xC00D36B2)",
            ),
            (
                "the graphics card was reset again and again (0x887a0005): it went again (0x887a0006)",
                "the graphics card was reset again and again: it went again (0x887A0005)",
            ),
            (
                "engine: signal failure: client error: 401 Unauthorized - no",
                "signal failure: client error 401",
            ),
            (
                "engine: signal failure: transport connection error: No connection (os error 10061)",
                "signal failure: transport connection error: os error 10061",
            ),
            ("chat.exe: it didn't start in time", "it didn't start in time"),
            ("no picture for 10 s", "no picture for 10"),
            ("0x887A0007", "0x887A0007"),
            ("something else", "an error with no known words"),
            ("", "an error with no known words"),
        ] {
            assert_eq!(Why::of(text).to_string(), stays);
        }
    }

    #[test]
    fn a_number_is_windows_own_or_isnt_kept() {
        for not_one in [
            "0x12345678",
            "0x8000400",
            "0x800040055",
            "a0x80004005",
            "0x8000400é",
            "0x",
            "é0x80004005é",
        ] {
            assert_eq!(code(not_one), None, "{not_one}");
        }
        assert_eq!(code("0x1, then 0xD0000001."), Some(0xD000_0001));
        for (after, is) in [
            (" (17)", Some(17)),
            (": 401 No", Some(401)),
            (" 99999999", None),
            (" 12ab", None),
            (": 192.168.0.1:80", None),
            ("", None),
        ] {
            assert_eq!(number(after), is, "{after}");
        }
    }

    #[test]
    fn a_card_is_known_by_its_model() {
        for (said, is) in [
            ("AMD Radeon RX 7900 XTX", "AMD Radeon RX 7900 XTX"),
            (
                "NVIDIA GeForce RTX 4070 Ti SUPER",
                "NVIDIA GeForce RTX 4070 Ti SUPER",
            ),
            (
                "NVIDIA GeForce RTX 3060 Laptop GPU",
                "NVIDIA GeForce RTX 3060 Laptop GPU",
            ),
            ("Intel(R) Arc(TM) A770 Graphics", "Intel Arc A770 Graphics"),
            ("Intel(R) UHD Graphics 630", "Intel UHD Graphics 630"),
            ("AMD Radeon(TM) 780M Graphics", "AMD Radeon 780M Graphics"),
            ("Microsoft Basic Render Driver", "Microsoft Basic Render Driver"),
            ("Ana's Virtual Screen 2", "a card with no known name"),
            ("", "a card with no known name"),
        ] {
            assert_eq!(CardName::of(said).to_string(), is);
        }
    }

    #[test]
    fn a_place_is_xoves_a_librarys_or_windows() {
        for known in [
            "app/src/main.rs:12",
            "app/src/sharing/mod.rs:1034",
            "slint-1.19.1/src/a/b.rs:7",
            "livekit/src/room/mod.rs:3",
            "xove.exe+0x1A2B",
            "amdxx64.dll+0x10",
            "nvwgf2umx.dll+0xFF",
        ] {
            assert_eq!(Place::of(known).to_string(), known);
        }
        for other in [
            "Ana/src/made.rs:1",
            "ana-pc/src/made.rs:1",
            "app/src/Ana Souza.rs:1",
            "app/src/main.rs",
            "overlay-of-a-game.dll+0x10",
            "xove.exe+0xAna",
            "out/made.rs:3",
            "",
        ] {
            assert_eq!(
                Place::of(other).to_string(),
                "a place with no known name",
                "{other}"
            );
        }
    }

    #[test]
    fn a_share_that_fell_back_can_be_read() {
        let card = CardName::of("AMD Radeon RX 7900 XTX");
        let share = |share| Entry::Share(Kind::Screen, share);
        let moved = Note::Moved {
            from: Way::Amd,
            to: Way::Windows,
            why: "AMD's encoder failed (17)".into(),
        };
        let lines = [
            (
                Entry::Opened {
                    version: "1.2.3",
                    again: false,
                },
                "Xovê 1.2.3 opened",
            ),
            (
                Entry::Windows {
                    version: [10, 0, 26100],
                },
                "Windows 10.0.26100",
            ),
            (
                Entry::Card(Card {
                    name: card,
                    maker: 0x1002,
                    model: 0x744C,
                    driver: Some([32, 0, 21025, 1024]),
                }),
                "graphics card: AMD Radeon RX 7900 XTX (1002:744C), driver 32.0.21025.1024",
            ),
            (
                Entry::Video(Call::Connected(Some(Route::Udp))),
                "video: connected over UDP",
            ),
            (
                share(Share::Started {
                    version: "1.2.3",
                    card,
                    what: What::Window,
                    choice: Choice::default(),
                    sound: Hears::All,
                    limits: Limits::default(),
                }),
                "screen: started: Xovê 1.2.3, AMD Radeon RX 7900 XTX, a window with sound, 1080p at 60 fps, smooth, \
                 at most 12.0 and 3.5 Mbit/s",
            ),
            (
                share(Share::Second(second(60, 58))),
                "screen: AMD's interface: 144 captured at 2560x1440; screen 0x0 58/60 fps, 0.0 of 0.0 Mbit/s, 0 ms; \
                 screen-low not watched; its sound goes",
            ),
            (
                share((&moved).into()),
                "screen: from AMD's interface to Windows' interface: AMD's encoder failed 17",
            ),
            (Entry::Sleeps, "the PC goes to sleep"),
            (
                share(Share::Stopped {
                    seconds: 75,
                    why: Why::ours("the PC slept"),
                }),
                "screen: stopped after 75 s: the PC slept",
            ),
        ];
        for (entry, reads) in lines {
            assert_eq!(entry.to_string(), reads);
        }
    }

    fn second(due: u32, sent: u32) -> Second {
        Second {
            kind: Kind::Screen,
            making: Making::default(),
            captured: 144,
            picture: (2560, 1440),
            main: Sent {
                watched: true,
                due,
                sent,
                ..Sent::default()
            },
            low: Sent::default(),
            sound: Heard::Goes,
        }
    }

    #[test]
    fn a_share_thats_behind_for_an_hour_writes_little() {
        let count = |second: &Second| {
            let mut pace = Pace::default();
            (0..3600).filter(|_| pace.writes(second)).count()
        };
        assert_eq!(count(&second(60, 60)), 5 + 120);
        assert_eq!(count(&second(60, 30)), 5 + 120 * 4);
        let mut pace = Pace::default();
        (0..10).for_each(|_| _ = pace.writes(&second(60, 60)));
        assert!(!pace.writes(&second(60, 60)) && pace.writes(&second(60, 30)));
    }

    /// Without it, the reason of a new error would silently be missing from the log.
    #[test]
    fn every_error_of_ours_is_known() {
        fn files(folder: &Path, all: &mut Vec<(String, String)>) {
            for one in fs::read_dir(folder).unwrap() {
                let path = one.unwrap().path();
                let name = path.to_string_lossy().replace('\\', "/");
                if name.ends_with("/tests") || name.ends_with("/testing") {
                    continue;
                }
                if path.is_dir() {
                    files(&path, all);
                } else if name.ends_with(".rs") {
                    let code = fs::read_to_string(&path).unwrap();
                    let code = code.split("#[cfg(test)]\nmod ").next().unwrap().to_owned();
                    all.push((name, code));
                }
            }
        }
        let top = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut all = Vec::new();
        files(&top.join("share/src"), &mut all);
        files(&top.join("app/src/streams"), &mut all);
        let (mut seen, mut missing) = (0, Vec::new());
        for (name, code) in &all {
            for way in [
                "bail!(",
                ".context(",
                "anyhow!(",
                "wrong(",
                "Error::new(E_INVALIDARG, ",
            ] {
                for (at, _) in code.match_indices(way) {
                    let Some(words) = code[at + way.len()..].trim_start().strip_prefix('"') else {
                        continue;
                    };
                    let words = words.split('"').next().unwrap();
                    seen += 1;
                    if Why::of(words) == Why::default() {
                        missing.push(format!("{name}: {words}"));
                    }
                }
            }
        }
        assert!(seen > 60, "it reads the code: {seen}");
        assert!(missing.is_empty(), "not in WORDS: {missing:#?}");
    }
}
