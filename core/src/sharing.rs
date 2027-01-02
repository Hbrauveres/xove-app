//! Sharing my screen or my camera: what is sent, how often, and when to do it another way. The pictures and the graphics card are in
//! `share`; every rule is here, so it's tested without them.
use crate::{
    api::{Api, PATIENCE, Problem, answered, read},
    camera::{self, NoCamera},
    now::{Link, Now},
    press::Press,
    recording::Heard,
    room::Kind,
};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::{Duration, Instant};

/// The tracks a screen is sent as. Who watches it large takes the first, and previews the other one.
pub const MAIN: &str = "screen";
pub const LOW: &str = "screen-low";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    #[serde(rename = "1080p")]
    Full,
    #[serde(rename = "720p")]
    Half,
}

impl Quality {
    /// The best first.
    pub const ALL: [Self; 2] = [Self::Full, Self::Half];

    /// The API's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "1080p",
            Self::Half => "720p",
        }
    }

    fn size(self) -> (u32, u32) {
        match self {
            Self::Full => (1920, 1080),
            Self::Half => (1280, 720),
        }
    }
}

/// What gives way when the connection is tight: how sharp each picture is, or how many there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Smooth,
    Sharp,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Sharp => "sharp",
        }
    }
}

/// How my screen is sent. It can change while it's live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub quality: Quality,
    pub sixty: bool,
    pub mode: Mode,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            quality: Quality::Full,
            sixty: true,
            mode: Mode::Smooth,
        }
    }
}

/// The most each quality may take of the upload, in bits a second. The site's own settings say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub full: u32,
    pub half: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            full: 12_000_000,
            half: 3_500_000,
        }
    }
}

impl Limits {
    fn of(self, quality: Quality) -> u32 {
        match quality {
            Quality::Full => self.full,
            Quality::Half => self.half,
        }
    }
}

/// What the site lets a screen be shared as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    full: bool,
    half: bool,
    pub limits: Limits,
}

impl Default for Offer {
    fn default() -> Self {
        Self {
            full: true,
            half: true,
            limits: Limits::default(),
        }
    }
}

impl Offer {
    /// From the site's words, such as `1080p:12,720p:3.5`: only what's named is offered. A limit that can't be read is
    /// the usual one, and words that name nothing known offer it all.
    fn read(words: &str) -> Self {
        let mut offer = Self {
            full: false,
            half: false,
            limits: Limits::default(),
        };
        for part in words.split(',') {
            let Some((name, most)) = part.trim().split_once(':') else {
                continue;
            };
            let (offered, limit) = match name.trim() {
                "1080p" => (&mut offer.full, &mut offer.limits.full),
                "720p" => (&mut offer.half, &mut offer.limits.half),
                _ => continue,
            };
            *offered = true;
            let most = most.trim().parse().ok();
            if let Some(most) = most.filter(|most| (0.1..=50.0).contains(most)) {
                *limit = (most * 1e6) as u32;
            }
        }
        if offer.full || offer.half {
            offer
        } else {
            Self::default()
        }
    }

    /// It has one way to go, `camera::SENT`, so only the limit is the site's.
    fn of_a_camera(words: &str) -> Self {
        Self {
            full: false,
            half: true,
            limits: camera::limits(words),
        }
    }

    /// What's offered when the site doesn't answer.
    pub fn usual(kind: Kind) -> Self {
        match kind {
            Kind::Screen => Self::default(),
            Kind::Camera => Self::of_a_camera(""),
        }
    }

    fn has(self, quality: Quality) -> bool {
        match quality {
            Quality::Full => self.full,
            Quality::Half => self.half,
        }
    }

    /// The best first. There's always one.
    pub fn qualities(self) -> impl Iterator<Item = Quality> {
        Quality::ALL.into_iter().filter(move |one| self.has(*one))
    }
}

/// One of the two tracks, as its encoder is asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub limit: u32,
    pub mode: Mode,
}

impl Choice {
    /// The same, in the nearest quality there is.
    pub fn within(self, offer: Offer) -> Self {
        let other = offer.qualities().next().filter(|_| !offer.has(self.quality));
        Self {
            quality: other.unwrap_or(self.quality),
            ..self
        }
    }

    fn fps(self) -> u32 {
        if self.sixty { 60 } else { 30 }
    }

    /// What people who watch it large get.
    pub fn main(self, limits: Limits) -> Copy {
        let (width, height) = self.quality.size();
        Copy {
            width,
            height,
            fps: self.fps(),
            limit: limits.of(self.quality),
            mode: self.mode,
        }
    }

    /// The small one, for previews and for whoever the large one is too much for.
    pub fn low(self, limits: Limits) -> Copy {
        let (width, height) = Quality::Half.size();
        Copy {
            width,
            height,
            fps: 30,
            limit: limits.half,
            mode: self.mode,
        }
    }
}

/// How many pictures a second really go. Smooth never gives any up. Sharp does, when what's shown asks for more than the
/// connection takes, so that each one keeps its bits; a quiet page asks for little, and keeps them all.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    pub fps: u32,
}

impl Rhythm {
    /// After each second: the bits that went, and the bits a second the connection takes, 0 while it isn't known.
    pub fn second(&mut self, copy: Copy, used: u64, target: u32) {
        let (target, limit) = (u64::from(target), u64::from(copy.limit));
        if copy.mode == Mode::Smooth || target == 0 || target * 4 >= limit * 3 {
            self.fps = copy.fps;
        } else if used * 10 >= target * 8 {
            self.fps = (self.fps / 2).max(copy.fps / 4);
        } else if used * 20 < target * 7 {
            // Twice as many would still leave room.
            self.fps = (self.fps * 2).min(copy.fps);
        }
    }
}

/// Keeps the upload within its limit whatever is shown: an encoder that can make a frame no smaller goes far over it, and
/// then pictures wait until what went is paid for.
#[derive(Debug, Default)]
pub struct Budget {
    owed: f64,
    at: Duration,
}

impl Budget {
    /// How much may go at once, in seconds of the limit: a whole picture after a quiet moment is no reason to wait.
    const AHEAD: f64 = 0.5;

    pub fn sent(&mut self, bits: u64) {
        self.owed += bits as f64;
    }

    /// Whether another may go. `limit` is in bits a second.
    pub fn allows(&mut self, now: Duration, limit: u32) -> bool {
        let passed = now.saturating_sub(self.at).as_secs_f64();
        self.at = now;
        self.owed = (self.owed - passed * f64::from(limit)).max(0.0);
        self.owed <= Self::AHEAD * f64::from(limit)
    }
}

/// A still picture is sent again this often. Viewers count a gap over 150 ms more than usual as frozen, and after a second
/// of that take the small track: at 60 a second, what was usual is nearly nothing.
pub const REPEAT: Duration = Duration::from_millis(125);
/// Waiting for the exact moment costs a picture now and then, because the next one may come just after it.
const NEARLY: Duration = Duration::from_millis(2);

/// When the next picture goes. Times are since the share began.
#[derive(Debug, Default)]
pub struct Pace {
    due: Duration,
    sent: Option<Duration>,
    seen: u64,
}

impl Pace {
    /// Whether to send now. `picture` is the number of the newest one; none has come yet at 0.
    pub fn sends(&mut self, now: Duration, picture: u64, fps: u32) -> bool {
        if picture == 0 {
            return false;
        }
        let every = Duration::from_secs(1) / fps.max(1);
        let new = picture != self.seen;
        if new && now + NEARLY >= self.due {
            // Late by a little it catches up; by a lot, it doesn't send them all at once.
            self.due = (self.due + every).max(now + every / 2);
        } else if self.sent.is_some_and(|sent| now - sent < REPEAT.max(every)) {
            return false;
        }
        (self.seen, self.sent) = (picture, Some(now));
        true
    }
}

/// Where a picture of this size goes inside another: as large as it fits, in its own shape, on even points as the video
/// needs. Left, top, width and height.
pub fn fit((width, height): (u32, u32), (into_width, into_height): (u32, u32)) -> (u32, u32, u32, u32) {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (f64::from(into_width) / w).min(f64::from(into_height) / h);
    let even = |length: f64, most: u32| (((length * scale / 2.0).round() as u32) * 2).clamp(2, most);
    let (w, h) = (even(w, into_width), even(h, into_height));
    (((into_width - w) / 2) & !1, ((into_height - h) / 2) & !1, w, h)
}

/// Who does the encoding, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    /// The card, through AMD's own interface.
    Amd,
    /// The card, through Windows' interface for any of them.
    Windows,
    /// No card that can: the processor, with less to do.
    Processor,
}

impl Way {
    pub const ALL: [Self; 3] = [Self::Amd, Self::Windows, Self::Processor];

    pub fn name(self) -> &'static str {
        match self {
            Self::Amd => "AMD's interface",
            Self::Windows => "Windows' interface",
            Self::Processor => "the processor",
        }
    }

    pub fn next(self) -> Option<Self> {
        let at = Self::ALL.iter().position(|way| *way == self)?;
        Self::ALL.get(at + 1).copied()
    }

    /// What this one can carry. The processor has the person's game to run too.
    pub fn carries(self, copy: Copy, limits: Limits) -> Copy {
        if self != Self::Processor {
            return copy;
        }
        let (width, height) = Quality::Half.size();
        Copy {
            width: copy.width.min(width),
            height: copy.height.min(height),
            fps: copy.fps.min(30),
            limit: copy.limit.min(limits.half),
            ..copy
        }
    }
}

/// Seconds in a row that an encoder may be behind.
const BEHIND: u32 = 5;
/// Below this many pictures a second, sending fewer says nothing about the encoder.
const FEW: u32 = 20;

/// Whether the encoder keeps up, a second at a time.
#[derive(Debug, Default)]
pub struct Health {
    behind: u32,
}

impl Health {
    /// `asked` pictures were due in the last second, and `sent` came out. True when it's time for another way.
    pub fn gave_up(&mut self, asked: u32, sent: u32) -> bool {
        let behind = asked > FEW && sent * 4 < asked * 3;
        self.behind = if behind { self.behind + 1 } else { 0 };
        self.behind >= BEHIND
    }
}

/// How a share is being made now. What can't keep up gives way one step at a time, and what gave way isn't tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Making {
    pub way: Way,
    /// 30 pictures a second, whatever was chosen.
    pub halved: bool,
}

impl Default for Making {
    fn default() -> Self {
        Self {
            way: Way::Amd,
            halved: false,
        }
    }
}

impl Making {
    /// It works, but too slowly, whichever of the two copies it was. Fewer pictures come first: another way may be no faster.
    pub fn slower(self, choice: Choice, limits: Limits) -> Option<Self> {
        // Both are made the same way, and only the large one has pictures to give up.
        if self.of(choice.main(limits), limits).fps > 30 {
            Some(Self { halved: true, ..self })
        } else {
            self.another()
        }
    }

    /// It didn't open, or it stopped.
    pub fn another(self) -> Option<Self> {
        self.way.next().map(|way| Self { way, ..self })
    }

    /// What's really made of a copy.
    pub fn of(self, copy: Copy, limits: Limits) -> Copy {
        let copy = self.way.carries(copy, limits);
        Copy {
            fps: if self.halved { copy.fps.min(30) } else { copy.fps },
            ..copy
        }
    }
}

/// How long to wait before each try to have the card again, or an encoder on it: a new driver takes some seconds to be
/// there.
pub const TRIES: [Duration; 6] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// What a share is tied to: the press that began it, with its room, its person and a PC that stays awake, and someone who
/// can receive it. It's the one place that says when a share is over with nobody pressing Stop.
#[derive(Debug)]
pub struct Tie<T> {
    press: Press<T>,
    /// Since when nothing of it leaves this PC.
    cut: Option<Instant>,
}

/// Why a share is over with nobody pressing Stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// I went out of the room, signed out, or another Xovê of mine is the one in use.
    Left,
    /// I still want to be in the room, and may think I'm still seen there: it's said.
    Slept,
    NoSeat,
    Cut,
    /// Whoever timed me out did it, and that's said already.
    TimedOut,
    /// Nobody can share in the room for now, and that's said already.
    Restricted,
}

impl Over {
    pub fn is_said(self) -> bool {
        !matches!(self, Self::Left | Self::TimedOut | Self::Restricted)
    }

    /// For the log.
    pub fn why(self) -> &'static str {
        match self {
            Self::Left => "the room was left",
            Self::Slept => "the PC slept",
            Self::NoSeat => "the seat was lost",
            Self::TimedOut => "a time-out",
            Self::Restricted => "nobody can share in the room",
            Self::Cut => "nobody could receive it for too long",
        }
    }
}

impl<T> Tie<T> {
    /// A share goes on after a cut shorter than this. The API keeps the seat of someone it can't see for as long: after
    /// that the person is out of the room for everyone.
    const LONGEST_CUT: Duration = Duration::from_secs(60);

    pub fn new(press: Press<T>) -> Self {
        Self { press, cut: None }
    }

    pub fn press(&self) -> &Press<T> {
        &self.press
    }

    /// It was changed with this one.
    pub fn is_now(&mut self, press: Press<T>) {
        self.press = press;
    }

    /// Whether the news end it. A cut doesn't: my seat shows as mine until the API says otherwise.
    pub fn ends(&self, now: &Now) -> Option<Over> {
        self.press.ended(now)
    }

    /// Looked at once a second: whether the video server receives it.
    pub fn received(&mut self, yes: bool, at: Instant) -> Option<Over> {
        if yes {
            self.cut = None;
            return None;
        }
        let since = *self.cut.get_or_insert(at);
        (at.duration_since(since) >= Self::LONGEST_CUT).then_some(Over::Cut)
    }

    /// Whether the API can be told of it now. After it restarts it knows no seat of mine until I'm back in.
    pub fn can_be_told(&self, now: &Now) -> bool {
        self.press.room().is_none() || (now.link == Link::Live && !now.unconfirmed)
    }
}

/// Why the API doesn't show a share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotShown {
    /// Every place is taken, in its words. Asking again doesn't help.
    Full(String),
    /// It has no seat of mine, as after it restarts: that comes first.
    NoSeat(String),
    /// Whoever looks after the room stopped this very one. It's over, and the person may share again.
    Stopped(String),
    Other(Problem),
}

impl From<NotShown> for Problem {
    fn from(why: NotShown) -> Self {
        match why {
            NotShown::Full(words) | NotShown::NoSeat(words) | NotShown::Stopped(words) => {
                Self::Refused(words)
            }
            NotShown::Other(problem) => problem,
        }
    }
}

/// Having the graphics card again after Windows took it away. It gives it back at once, or after some tries. A card that
/// goes again and again may be going because of what it's asked to do here, and each time the person's whole screen blinks.
///
/// Every time is since the share began.
#[derive(Debug, Default)]
pub struct Comeback {
    /// When each loss began, of the last while.
    losses: Vec<Duration>,
    /// Of the last loss.
    tries: usize,
    /// Since when it's there again, after that one.
    back: Option<Duration>,
}

/// Why it isn't tried any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GivesUp {
    Often,
    NotBack,
}

impl Comeback {
    const MOST: usize = 3;
    const WITHIN: Duration = Duration::from_secs(10 * 60);
    /// One that goes sooner than this wasn't really back: it's the same loss, and one more try that failed.
    const STAYS: Duration = Duration::from_secs(3);
    /// For this long the screens may still be missing from Windows' list, or have other numbers, and an encoder may not open.
    const SETTLES: Duration = Duration::from_secs(10);

    /// It's lost, or the last try failed. How long to wait before the next one.
    pub fn lost(&mut self, now: Duration) -> Result<Duration, GivesUp> {
        let same = self.tries > 0
            && self
                .back
                .is_none_or(|back| now.saturating_sub(back) < Self::STAYS);
        self.back = None;
        if !same {
            self.tries = 0;
            self.losses.retain(|at| now.saturating_sub(*at) < Self::WITHIN);
            self.losses.push(now);
            if self.losses.len() > Self::MOST {
                return Err(GivesUp::Often);
            }
        }
        self.tries += 1;
        TRIES.get(self.tries - 1).copied().ok_or(GivesUp::NotBack)
    }

    pub fn is_back(&mut self, now: Duration) {
        self.back = Some(now);
    }

    /// Whether what's missing or fails now may only be the card, on its way back.
    pub fn settles(&self, now: Duration) -> bool {
        self.tries > 0
            && self
                .back
                .is_none_or(|back| now.saturating_sub(back) < Self::SETTLES)
    }
}

/// An encoder that fails just after the card came back is opened again in the same way, for some seconds, before another
/// way is tried.
#[derive(Debug, Default)]
pub struct Reopens {
    /// The return it's about.
    of: Option<Duration>,
    tries: usize,
}

impl Reopens {
    /// It failed. How long to wait before the same way is tried again; none when it's time for another.
    pub fn failed(&mut self, card: &Comeback, now: Duration) -> Option<Duration> {
        if card.back.is_none() || !card.settles(now) {
            return None;
        }
        if self.of != card.back {
            *self = Self {
                of: card.back,
                tries: 0,
            };
        }
        self.tries += 1;
        TRIES.get(self.tries - 1).copied()
    }
}

/// What Windows' list says of the screen that's shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    There,
    /// Under another number, so it has to be captured again.
    Renumbered,
    Missing,
}

/// Whether the screen that's shared was unplugged. Asked once a second.
#[derive(Debug, Default)]
pub struct Unplugged(u32);

impl Unplugged {
    /// How often in a row it may have another number: each time it's captured again, and that failed.
    const MOST: u32 = 8;

    pub fn is(&mut self, listed: Listed, card_settles: bool) -> bool {
        if listed == Listed::There || card_settles {
            self.0 = 0;
            return false;
        }
        self.0 += 1;
        listed == Listed::Missing || self.0 >= Self::MOST
    }
}

/// Something that changed by itself while sharing. The person is told, in a line; the log has the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Halved,
    Moved {
        from: Way,
        to: Way,
        why: String,
    },
    /// Windows took the graphics card away, and it's sent from it again, in the same way.
    Reset {
        why: String,
    },
    /// Its sound can't be recorded, or not any more. The picture goes on.
    NoSound {
        why: String,
    },
    /// One app's sound can't be recorded. The others' go on: it's only for the log.
    LeftOut {
        why: String,
    },
}

/// Why a share ended by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The window was closed, or the screen unplugged.
    Gone,
    /// The camera gives no more pictures.
    Camera(NoCamera),
    /// Nothing could encode it.
    Failed(String),
}

/// One of the two tracks in the last second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sent {
    pub watched: bool,
    pub width: u32,
    pub height: u32,
    /// Pictures that were due and that went.
    pub due: u32,
    pub sent: u32,
    pub bits: u64,
    /// What the connection takes, in bits a second; 0 until it's known.
    pub target: u32,
    /// From the picture to its frame, for the slowest one.
    pub slowest_ms: f32,
}

/// The last second of a share.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// A camera has one track, `main`, and no sound.
    pub kind: Kind,
    pub making: Making,
    pub captured: u32,
    pub picture: (u32, u32),
    pub main: Sent,
    pub low: Sent,
    /// How recording its sound goes.
    pub sound: Heard,
    pub notes: Vec<Note>,
    pub ended: Option<Ended>,
}

impl Report {
    /// In numbers only, as the log has it.
    pub fn line(&self) -> String {
        crate::log::Second::from(self).to_string()
    }
}

/// My connection to a room's video and the track my screen or my camera is there: what the API knows it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub participant: String,
    pub track: String,
}

impl Api {
    /// Which qualities there are, and how much of the upload each may take. None without an answer: a share never waits
    /// for it.
    pub async fn share_offer(&self, kind: Kind) -> Option<Offer> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Site {
            screen_qualities: Option<String>,
            camera_qualities: Option<String>,
        }
        let ask = async {
            let call = self.request(Method::GET, "/config.json")?.timeout(PATIENCE / 3);
            read::<Site>(answered(call.send().await).await?).await
        };
        let said = ask.await.ok()?;
        Some(match kind {
            Kind::Screen => said
                .screen_qualities
                .map_or_else(Offer::default, |words| Offer::read(&words)),
            Kind::Camera => Offer::of_a_camera(&said.camera_qualities.unwrap_or_default()),
        })
    }

    /// The room sees my screen or my camera from now on. Said again for the same share, it changes nothing. One the API
    /// doesn't know starts with its preview on Home, unless this says otherwise.
    pub async fn start_sharing(
        &self,
        room: &str,
        kind: Kind,
        from: &Connection,
        choice: Choice,
        preview: bool,
    ) -> Result<(), NotShown> {
        #[derive(Deserialize)]
        struct No {
            detail: String,
            reason: Option<String>,
        }
        let mut body = json!({
            "kind": kind.word(), "participantSid": from.participant, "trackSid": from.track,
            "quality": choice.quality.name(), "mode": choice.mode.name(),
        });
        if !preview {
            body["preview"] = false.into();
        }
        let path = format!("/api/rooms/{room}/streams");
        let answer = self.send(Method::POST, &path, |call| call.json(&body)).await;
        match answer.map_err(NotShown::Other)? {
            Ok(no) if no.status() == StatusCode::CONFLICT => {
                let No { detail, reason } = read(no).await.map_err(NotShown::Other)?;
                Err(match reason.as_deref() {
                    Some("full") => NotShown::Full(detail),
                    Some("stopped") => NotShown::Stopped(detail),
                    _ => NotShown::NoSeat(detail),
                })
            }
            answer => answered(answer).await.map(drop).map_err(NotShown::Other),
        }
    }

    pub async fn change_sharing(&self, room: &str, kind: Kind, choice: Choice) -> Result<(), Problem> {
        let body = json!({ "quality": choice.quality.name(), "mode": choice.mode.name() });
        let path = format!("/api/rooms/{room}/streams/{}/settings", kind.word());
        self.change(Method::POST, &path, |call| call.json(&body))
            .await
            .map(drop)
    }

    pub async fn stop_sharing(&self, room: &str, kind: Kind) -> Result<(), Problem> {
        let path = format!("/api/rooms/{room}/streams/{}/stop", kind.word());
        self.change(Method::POST, &path, |call| call).await.map(drop)
    }
}

impl Now {
    /// Whether the room shows this of mine.
    pub fn shares(&self, kind: Kind) -> bool {
        let me = self.me.as_ref().map(|me| &me.code);
        let streams = self.room.iter().flat_map(|room| &room.streams);
        streams
            .into_iter()
            .any(|one| Some(&one.code) == me && one.kind == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::tests::api, now::Seat, press::Gate};

    const YES: (&str, &str) = ("200 OK", "{}");

    #[test]
    fn a_choice_becomes_two_copies() {
        let limits = Limits::default();
        let main = Choice::default().main(limits);
        assert_eq!(
            (main.width, main.height, main.fps, main.limit),
            (1920, 1080, 60, 12_000_000)
        );
        let low = Choice::default().low(limits);
        assert_eq!(
            (low.width, low.height, low.fps, low.limit),
            (1280, 720, 30, 3_500_000)
        );
        let half = Choice {
            quality: Quality::Half,
            sixty: false,
            mode: Mode::Sharp,
        }
        .main(limits);
        assert_eq!(
            (half.width, half.fps, half.limit, half.mode),
            (1280, 30, 3_500_000, Mode::Sharp)
        );
    }

    #[test]
    fn the_sites_limits_are_read_and_nonsense_is_not() {
        assert_eq!(
            Offer::read("1080p:8, 720p:2.5").limits,
            Limits {
                full: 8_000_000,
                half: 2_500_000
            }
        );
        for words in ["", "1080p", "1080p:lots,720p:-3", "4k:40", "1080p:9000,720p:NaN"] {
            assert_eq!(Offer::read(words), Offer::default(), "{words}");
        }
    }

    #[test]
    fn only_what_the_site_lists_is_offered_and_the_nearest_takes_its_place() {
        let offers = |words| Offer::read(words).qualities().collect::<Vec<_>>();
        assert_eq!(offers("720p:3, 1080p:9"), Quality::ALL);
        for (words, only, gone) in [
            ("720p:3", Quality::Half, Quality::Full),
            ("1080p:9,480p:1", Quality::Full, Quality::Half),
            ("720p:lots", Quality::Half, Quality::Full),
        ] {
            assert_eq!(offers(words), [only], "{words}");
            let wanted = |quality| Choice {
                quality,
                sixty: false,
                mode: Mode::Sharp,
            };
            for quality in [only, gone] {
                assert_eq!(
                    wanted(quality).within(Offer::read(words)),
                    wanted(only),
                    "{words}"
                );
            }
        }
        // The small track is always there, with the usual limit.
        assert_eq!(Offer::read("1080p:9").limits.half, Limits::default().half);
    }

    #[test]
    fn sharp_gives_up_pictures_and_smooth_never_does() {
        let sharp = Choice {
            mode: Mode::Sharp,
            ..Choice::default()
        }
        .main(Limits::default());
        let mut rhythm = Rhythm { fps: 60 };
        let mut after = |used: u64, target: u32| {
            rhythm.second(sharp, used * 100_000, target * 100_000);
            rhythm.fps
        };
        // A game on a poor connection, which gets better.
        assert_eq!(
            [after(39, 40), after(39, 40), after(39, 40), after(100, 100)],
            [30, 15, 15, 60]
        );
        // A page of text on the same one, and a game that turns into one.
        assert_eq!(
            [after(5, 30), after(29, 30), after(20, 30), after(8, 30)],
            [60, 30, 30, 60]
        );
        assert_eq!(after(0, 0), 60);
        let mut rhythm = Rhythm { fps: 60 };
        rhythm.second(Choice::default().main(Limits::default()), 1_000_000, 1_000_000);
        assert_eq!(rhythm.fps, 60);
    }

    #[test]
    fn what_goes_over_the_limit_waits_and_what_doesnt_never_does() {
        let mut fine = Budget::default();
        for picture in 0..600 {
            assert!(
                fine.allows(Duration::from_millis(picture * 1000 / 60), 12_000_000),
                "{picture}"
            );
            // One a second is whole, and three times as large.
            fine.sent(if picture % 60 == 0 { 600_000 } else { 190_000 });
        }
        let (mut over, mut went) = (Budget::default(), 0);
        for picture in 0..600 {
            if over.allows(Duration::from_millis(picture * 1000 / 60), 12_000_000) {
                over.sent(1_300_000);
                went += 1_300_000;
            }
        }
        assert!(went <= 12_000_000 * 10 + 8_000_000, "{went} in ten seconds");
        assert!(went >= 12_000_000 * 9, "{went} in ten seconds");
    }

    /// How many go in a second, from pictures that come this often.
    fn sent_in_a_second(comes_every: f64, fps: u32) -> usize {
        let mut pace = Pace::default();
        // The encoder looks twice in each millisecond.
        (0..4000)
            .map(|half| f64::from(half) / 2.0)
            .filter(|at| {
                pace.sends(
                    Duration::from_secs_f64(at / 1000.0),
                    1 + (at / comes_every) as u64,
                    fps,
                )
            })
            .filter(|at| *at >= 1000.0)
            .count()
    }

    #[test]
    fn it_sends_as_many_as_asked_from_any_screen() {
        for hertz in [60.0, 75.0, 144.0, 165.0, 240.0] {
            for fps in [30, 60] {
                let sent = sent_in_a_second(1000.0 / hertz, fps);
                assert!(sent.abs_diff(fps as usize) <= 1, "{hertz} Hz at {fps}: {sent}");
            }
        }
        assert_eq!(sent_in_a_second(25.0, 60), 40);
    }

    #[test]
    fn a_still_picture_is_sent_again_often_enough_not_to_look_frozen() {
        assert_eq!(sent_in_a_second(1e9, 60), 8);
        let mut pace = Pace::default();
        assert!(!pace.sends(Duration::from_secs(1), 0, 60));
        assert!(pace.sends(Duration::from_secs(1), 1, 60));
        // After a long stop it doesn't make up for what it missed.
        let again = (0..20).filter(|ms| pace.sends(Duration::from_millis(9000 + ms), 2 + ms, 60));
        assert!(again.count() <= 2);
    }

    #[test]
    fn a_picture_keeps_its_shape() {
        let full = (1920, 1080);
        assert_eq!(fit((2560, 1440), full), (0, 0, 1920, 1080));
        assert_eq!(fit((1000, 1000), full), (420, 0, 1080, 1080));
        assert_eq!(fit((3440, 1440), full), (0, 138, 1920, 804));
        assert_eq!(fit((640, 360), (1280, 720)), (0, 0, 1280, 720));
        // Thinner than a point, or with no size at all while it opens.
        for odd in [(1, 4000), (4000, 1), (0, 0), (1921, 1081)] {
            let (x, y, w, h) = fit(odd, full);
            assert!(x + w <= 1920 && y + h <= 1080 && w >= 2 && h >= 2, "{odd:?}");
            assert!([x, y, w, h].iter().all(|side| side % 2 == 0), "{odd:?}");
        }
    }

    #[test]
    fn an_encoder_has_five_seconds_to_keep_up() {
        let mut health = Health::default();
        assert!(!(0..4).any(|_| health.gave_up(60, 30)));
        assert!(!health.gave_up(60, 58));
        assert!(!(0..4).any(|_| health.gave_up(60, 30)));
        assert!(health.gave_up(60, 44));
        // A still picture asks for little, and says nothing.
        assert!(!(0..20).any(|_| Health::default().gave_up(8, 0)));
    }

    #[test]
    fn each_way_has_one_after_it_and_the_processor_does_less() {
        let limits = Limits::default();
        let main = Choice::default().main(limits);
        assert_eq!(Way::Amd.next(), Some(Way::Windows));
        assert_eq!(Way::Windows.next(), Some(Way::Processor));
        assert_eq!(Way::Processor.next(), None);
        assert_eq!(Way::Amd.carries(main, limits), main);
        let less = Way::Processor.carries(main, limits);
        assert_eq!(
            (less.width, less.height, less.fps, less.limit),
            (1280, 720, 30, 3_500_000)
        );
        // The site may allow less.
        let half = 2_000_000;
        assert_eq!(
            Way::Processor.carries(main, Limits { half, ..limits }).limit,
            half
        );
    }

    #[test]
    fn a_slow_card_does_less_before_it_does_it_another_way() {
        let (choice, limits) = (Choice::default(), Limits::default());
        let main = choice.main(limits);
        let start = Making::default();
        let half = start.slower(choice, limits).unwrap();
        assert_eq!((half.way, half.of(main, limits).fps), (Way::Amd, 30));
        let other = half.slower(choice, limits).unwrap();
        let made = other.of(main, limits);
        assert_eq!((other.way, made.fps, made.height), (Way::Windows, 30, 1080));
        let last = other.slower(choice, limits).unwrap();
        assert_eq!((last.way, last.of(main, limits).height), (Way::Processor, 720));
        assert_eq!(last.slower(choice, limits), None);
        // One that doesn't open says nothing about how fast the next one is.
        assert_eq!(start.another().unwrap().of(main, limits).fps, 60);
        let thirty = Choice {
            sixty: false,
            ..choice
        };
        assert_eq!(start.slower(thirty, limits).unwrap().way, Way::Windows);
    }

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    #[test]
    fn a_card_that_goes_again_and_again_isnt_opened_for_ever() {
        let goes = |card: &mut Comeback, second: u64| {
            let wait = card.lost(ms(second * 1000));
            card.is_back(ms(second * 1000));
            wait
        };
        let mut card = Comeback::default();
        assert_eq!([0, 60, 120].map(|at| goes(&mut card, at)), [Ok(ms(0)); 3]);
        assert_eq!(goes(&mut card, 180), Err(GivesUp::Often));
        // Now and then, for as long as it's shared.
        let mut card = Comeback::default();
        assert!((0..50).all(|time| goes(&mut card, time * 300) == Ok(ms(0))));
    }

    #[test]
    fn a_card_that_goes_at_once_wasnt_back() {
        let mut card = Comeback::default();
        let mut now = ms(5000);
        // Each time it's there, and gone within moments: one loss, and every wait is used.
        for wait in TRIES {
            assert_eq!(card.lost(now), Ok(wait));
            now += wait;
            card.is_back(now);
            now += ms(20);
        }
        assert_eq!(card.lost(now), Err(GivesUp::NotBack));
        assert_eq!(card.losses, [ms(5000)]);
        // One that stays was back, and the next loss begins again.
        let mut card = Comeback::default();
        for at in [0, 100, 5000] {
            assert!(card.lost(ms(at)).is_ok());
            card.is_back(ms(at));
        }
        assert_eq!((card.losses.len(), card.tries), (2, 1));
    }

    #[test]
    fn a_card_that_doesnt_open_is_tried_for_some_seconds() {
        let (mut card, mut now) = (Comeback::default(), ms(700));
        while let Ok(wait) = card.lost(now) {
            now += wait;
        }
        assert_eq!(now, ms(700 + 7750));
        assert_eq!((card.losses.len(), card.settles(now)), (1, true));
    }

    #[test]
    fn an_encoder_that_fails_just_after_a_return_is_opened_again() {
        let (mut card, mut opens) = (Comeback::default(), Reopens::default());
        assert_eq!(opens.failed(&card, ms(100)), None, "the card never went");
        card.lost(ms(1000)).unwrap();
        card.is_back(ms(1000));
        let mut now = ms(1010);
        for wait in TRIES {
            assert_eq!(opens.failed(&card, now), Some(wait));
            now += wait;
        }
        assert_eq!(opens.failed(&card, now), None);
        // Another return has its own tries, and long after it there are none.
        card.lost(ms(60_000)).unwrap();
        card.is_back(ms(60_000));
        assert_eq!(opens.failed(&card, ms(60_100)), Some(ms(0)));
        assert_eq!(opens.failed(&card, ms(90_000)), None);
    }

    #[test]
    fn a_screen_that_misses_while_the_card_is_away_wasnt_unplugged() {
        let (mut card, mut gone) = (Comeback::default(), Unplugged::default());
        assert!(gone.is(Listed::Missing, card.settles(ms(500))));
        let mut gone = Unplugged::default();
        card.lost(ms(1000)).unwrap();
        assert!(
            !gone.is(Listed::Missing, card.settles(ms(6000))),
            "it isn't back yet"
        );
        card.is_back(ms(6000));
        assert!(!gone.is(Listed::Missing, card.settles(ms(15_000))));
        assert!(gone.is(Listed::Missing, card.settles(ms(16_000))));
        // One with another number is only captured again, unless that never works.
        let mut gone = Unplugged::default();
        let times = |gone: &mut Unplugged, count| (0..count).any(|_| gone.is(Listed::Renumbered, false));
        assert!(!times(&mut gone, 7) && !gone.is(Listed::There, false));
        assert!(!times(&mut gone, 7) && times(&mut gone, 1));
    }

    #[test]
    fn the_log_has_a_line_for_a_second() {
        let main = Sent {
            watched: true,
            width: 1920,
            height: 1080,
            due: 60,
            sent: 59,
            bits: 11_800_000,
            target: 12_000_000,
            slowest_ms: 6.4,
        };
        let report = Report {
            kind: Kind::Screen,
            making: Making::default(),
            captured: 144,
            picture: (2560, 1440),
            main,
            low: Sent::default(),
            sound: Heard::Goes,
            notes: Vec::new(),
            ended: None,
        };
        assert_eq!(
            report.line(),
            "AMD's interface: 144 captured at 2560x1440; screen 1920x1080 59/60 fps, 11.8 of 12.0 Mbit/s, 6 ms; \
             screen-low not watched; its sound goes"
        );
        let camera = Report {
            kind: Kind::Camera,
            ..report
        };
        assert_eq!(
            camera.line(),
            "AMD's interface: 144 captured at 2560x1440; camera 1920x1080 59/60 fps, 11.8 of 12.0 Mbit/s, 6 ms"
        );
    }

    #[tokio::test]
    async fn the_api_hears_of_a_share_its_change_and_its_end() {
        let (api, asked) = api(vec![YES, YES, YES]).await;
        let from = Connection {
            participant: "PA_1".into(),
            track: "TR_1".into(),
        };
        api.start_sharing("K7Q2PX9M", Kind::Screen, &from, Choice::default(), true)
            .await
            .unwrap();
        let sharp = Choice {
            quality: Quality::Half,
            sixty: false,
            mode: Mode::Sharp,
        };
        api.change_sharing("K7Q2PX9M", Kind::Screen, sharp).await.unwrap();
        api.stop_sharing("K7Q2PX9M", Kind::Screen).await.unwrap();
        let asked = asked.await.unwrap();
        assert!(
            asked[0].starts_with("post /api/rooms/k7q2px9m/streams "),
            "{}",
            asked[0]
        );
        for part in [
            r#""kind":"screen""#,
            r#""participantsid":"pa_1""#,
            r#""tracksid":"tr_1""#,
            r#""quality":"1080p""#,
        ] {
            assert!(asked[0].contains(part), "{part}: {}", asked[0]);
        }
        assert!(!asked[0].contains("preview"), "it's on by itself");
        assert!(asked[1].starts_with("post /api/rooms/k7q2px9m/streams/screen/settings "));
        assert!(asked[1].contains(r#""quality":"720p""#) && asked[1].contains(r#""mode":"sharp""#));
        assert!(asked[2].starts_with("post /api/rooms/k7q2px9m/streams/screen/stop "));
    }

    #[tokio::test]
    async fn the_noes_to_a_share_are_told_apart() {
        let from = Connection {
            participant: "PA_1".into(),
            track: "TR_1".into(),
        };
        let full = r#"{"detail":"The room already has 6 streams.","reason":"full"}"#;
        let stopped = r#"{"detail":"Someone stopped this stream.","reason":"stopped"}"#;
        let (api, _) = api(vec![
            ("409 Conflict", full),
            ("409 Conflict", stopped),
            ("409 Conflict", r#"{"detail":"Enter the room first."}"#),
            ("502 Bad Gateway", ""),
            ("404 Not Found", r#"{"detail":"No room"}"#),
        ])
        .await;
        for why in [
            NotShown::Full("The room already has 6 streams.".into()),
            NotShown::Stopped("Someone stopped this stream.".into()),
            NotShown::NoSeat("Enter the room first.".into()),
            NotShown::Other(Problem::NotReached),
            NotShown::Other(Problem::Refused("No room".into())),
        ] {
            let said = api
                .start_sharing("K7Q2PX9M", Kind::Screen, &from, Choice::default(), true)
                .await;
            assert_eq!(said, Err(why));
        }
    }

    /// In this room, with a seat.
    fn seated() -> Now {
        let mut now = Now {
            link: Link::Live,
            wants: Some("SOFA".into()),
            at: Some("SOFA".into()),
            seat: Seat::In,
            ..Now::default()
        };
        now.follow_stay();
        now
    }

    fn tied(now: &Now) -> Tie<()> {
        Tie::new(Gate::of_a_test().press((), &now.stay))
    }

    #[test]
    fn a_share_lasts_through_a_cut_and_never_through_sleep_or_the_queue() {
        let tie = tied(&seated());
        let ends = |change: &dyn Fn(&mut Now)| {
            let mut now = seated();
            change(&mut now);
            now.follow_stay();
            tie.ends(&now)
        };
        assert_eq!(ends(&|_| {}), None);
        assert_eq!(ends(&|now| now.link = Link::Cut), None);
        // The API restarted, and hasn't answered yet.
        assert_eq!(ends(&|now| now.unconfirmed = true), None);
        assert_eq!(ends(&|now| now.slept = 1), Some(Over::Slept));
        assert_eq!(
            ends(&|now| now.seat = Seat::Waiting { place: 2 }),
            Some(Over::NoSeat)
        );
        assert_eq!(ends(&|now| now.go_out()), Some(Over::NoSeat));
        // By choice, or by another Xovê of mine: that's no news to the person, also right after sleep.
        assert_eq!(ends(&|now| now.wants = None), Some(Over::Left));
        assert_eq!(
            ends(&|now| (now.wants, now.slept) = (Some("GAMES".into()), 1)),
            Some(Over::Left)
        );
        assert!(!Over::Left.is_said());
        assert!(
            [Over::Slept, Over::NoSeat, Over::Cut]
                .into_iter()
                .all(Over::is_said)
        );

        // One that starts after the PC woke up is a new choice.
        let mut woken = seated();
        woken.slept = 1;
        woken.follow_stay();
        assert_eq!(tied(&woken).ends(&woken), None);
        assert_eq!(
            tied(&Now::default()).ends(&Now::default()),
            None,
            "a test's token"
        );
    }

    #[test]
    fn a_share_that_nobody_can_receive_ends_after_a_minute() {
        let mut tie = tied(&seated());
        let start = Instant::now();
        let mut at = |yes, seconds| tie.received(yes, start + Duration::from_secs(seconds));
        assert_eq!(at(false, 0), None);
        assert_eq!(at(false, 59), None);
        // Back in time, and cut again: each cut counts by itself.
        assert_eq!(at(true, 59), None);
        assert_eq!(at(false, 70), None);
        assert_eq!(at(false, 129), None);
        assert_eq!(at(false, 130), Some(Over::Cut));
    }

    #[test]
    fn the_api_is_told_of_a_share_only_once_im_back_in_the_room() {
        let tie = tied(&seated());
        assert!(tie.can_be_told(&seated()));
        for (link, unconfirmed) in [(Link::Cut, false), (Link::Live, true)] {
            let now = Now {
                link,
                unconfirmed,
                ..seated()
            };
            assert!(!tie.can_be_told(&now));
        }
    }

    #[tokio::test]
    async fn a_camera_is_told_to_the_api_as_one_and_has_a_limit_of_its_own() {
        let site = (
            "200 OK",
            r#"{"screenQualities":"1080p:9","cameraQualities":"720p:2"}"#,
        );
        let (api, asked) = api(vec![site, YES, YES, YES]).await;
        let from = Connection {
            participant: "PA_1".into(),
            track: "TR_1".into(),
        };
        let offer = api.share_offer(Kind::Camera).await.unwrap();
        let choice = camera::SENT;
        assert_eq!(choice.within(offer), choice);
        assert_eq!(choice.main(offer.limits).limit, 2_000_000);
        assert_eq!(choice.main(Offer::usual(Kind::Camera).limits).limit, 4_000_000);
        let (room, kind) = ("K7Q2PX9M", Kind::Camera);
        api.start_sharing(room, kind, &from, choice, false).await.unwrap();
        api.change_sharing(room, kind, choice).await.unwrap();
        api.stop_sharing(room, kind).await.unwrap();
        let asked = asked.await.unwrap();
        assert!(asked[1].contains(r#""kind":"camera""#) && asked[1].contains(r#""quality":"720p""#));
        assert!(
            asked[1].contains(r#""preview":false"#),
            "its colours are all Home shows"
        );
        assert!(asked[2].starts_with("post /api/rooms/k7q2px9m/streams/camera/settings "));
        assert!(asked[3].starts_with("post /api/rooms/k7q2px9m/streams/camera/stop "));
    }

    #[tokio::test]
    async fn the_sites_limits_are_asked_for_and_never_needed() {
        let (site, _) = api(vec![(
            "200 OK",
            r#"{"streamPlaces":6,"screenQualities":"1080p:9,720p:3"}"#,
        )])
        .await;
        assert_eq!(
            site.share_offer(Kind::Screen).await.unwrap().limits,
            Limits {
                full: 9_000_000,
                half: 3_000_000
            }
        );
        let (broken, _) = api(vec![("404 Not Found", "")]).await;
        assert_eq!(broken.share_offer(Kind::Screen).await, None);
    }

    #[test]
    fn a_choice_is_kept_and_a_file_of_before_still_reads() {
        let sharp = Choice {
            quality: Quality::Half,
            sixty: false,
            mode: Mode::Sharp,
        };
        let kept = serde_json::to_string(&sharp).unwrap();
        assert_eq!(serde_json::from_str::<Choice>(&kept).unwrap(), sharp);
        assert_eq!(serde_json::from_str::<Choice>("{}").unwrap(), Choice::default());
    }
}
