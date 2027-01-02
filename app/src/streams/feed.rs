//! Each video that comes has a thread that decodes it, and leaves its newest picture here for the window.
use super::{
    card::Card,
    decoder::{Codec, Decoder, Picture, What},
    screen::{At, Spot},
};
use crate::log;
use futures_util::StreamExt;
use livekit::{
    track::RemoteVideoTrack,
    webrtc::{
        video_frame::EncodedVideoCodec,
        video_stream::native::{NativeEncodedVideoStream, NativeEncodedVideoStreamOptions},
        video_track::RtcVideoTrack,
    },
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
    time::Instant,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use xove_core::{
    hearing::Sound,
    log::{Entry, Why},
    quality::Freezes,
    room::{Code, Kind},
    view::Which,
};
use xove_share::{Mirrored, Place, Source};

/// After this many failures in a row it waits a little before each new try.
const FAILS: u32 = 3;
const RESTS: Duration = Duration::from_secs(1);
/// The library asks for a whole picture once, and so does whoever fails to decode one. The video server drops that when
/// it has just passed one on, as when the first one came before anyone here listened: without asking again, nothing
/// would ever show.
const ASKS_AGAIN: Duration = Duration::from_secs(1);
/// Behind by this many, everything that waits is dropped, and the next whole picture is asked for.
const MOST_WAITING: usize = 60;

/// Since when data comes and no picture is made of it.
#[derive(Default)]
struct Nothing(Option<Instant>);

impl Nothing {
    /// Whether it's time to ask for a whole picture again.
    fn is_long(&mut self, now: Instant) -> bool {
        let long = now.saturating_duration_since(*self.0.get_or_insert(now)) >= ASKS_AGAIN;
        if long {
            self.0 = Some(now);
        }
        long
    }

    fn asked(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    fn is_over(&mut self) {
        self.0 = None;
    }
}

/// The newest picture of one stream. The window takes it when it draws, and some are never drawn.
struct Newest {
    /// The track it's from: one stream can come as two.
    track: String,
    /// The big one of the two.
    big: bool,
    picture: Option<Picture>,
    size: [u32; 2],
}

/// Told when there's a new picture, by the thread that decoded it.
type Tell = Box<dyn Fn(&Which) + Send + Sync>;

/// My own screen or camera among them. They come from this PC, and not from the video server.
#[derive(Default)]
struct Mine {
    which: Option<Which>,
    source: Option<Source>,
    /// Not to be shown. The window can be on the very screen that's shared: its picture would have itself inside, over
    /// and over.
    covered: bool,
}

/// The biggest it's shown on the stage, in the small picture of the other pages, and in the row below.
const MINE_BIG: (u32, u32) = (1280, 720);
const MINE_IN_PIP: (u32, u32) = (960, 540);
const MINE_SMALL: (u32, u32) = (480, 270);

#[derive(Default)]
struct Inside {
    newest: Mutex<HashMap<Which, Newest>>,
    freezes: Mutex<HashMap<Which, Freezes>>,
    /// Those with a track that can't be decoded here.
    cant: Mutex<HashSet<Which>>,
    card: Mutex<Option<Card>>,
    tell: Mutex<Option<Tell>>,
    /// Where streams are shown now.
    shown: Mutex<Vec<Spot>>,
    /// My screen and my camera, each by itself.
    mine: Mutex<[Mine; 2]>,
    /// A track has its first picture: another one can go.
    plays: Notify,
    /// Who speaks now, by their codes.
    speaking: watch::Sender<HashSet<Code>>,
    /// The sounds that others send now, whether they come here or not.
    sounding: watch::Sender<HashSet<Sound>>,
}

/// What the room's connection and the window share.
#[derive(Clone, Default)]
pub struct Feeds(Arc<Inside>);

/// A thread that panicked left what was in there whole: every change is one step.
fn open<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Feeds {
    /// The card that draws the window, or none.
    pub fn draw_on(&self, card: Option<Card>) {
        *open(&self.0.card) = card;
    }

    pub fn on_picture(&self, tell: impl Fn(&Which) + Send + Sync + 'static) {
        *open(&self.0.tell) = Some(Box::new(tell));
    }

    /// The newest picture, when the window doesn't have it yet.
    pub fn take(&self, which: &Which) -> Option<Picture> {
        open(&self.0.newest).get_mut(which)?.picture.take()
    }

    pub fn has_new(&self, which: &Which) -> bool {
        open(&self.0.newest)
            .get(which)
            .is_some_and(|newest| newest.picture.is_some())
    }

    /// How big its pictures are as they come. None: there's none yet.
    pub fn size(&self, which: &Which) -> Option<[u32; 2]> {
        open(&self.0.newest).get(which).map(|newest| newest.size)
    }

    fn cant(&self, which: &Which) {
        open(&self.0.cant).insert(which.clone());
    }

    /// Another track of the same one may do, so it counts only while nothing of it came.
    pub fn cant_show(&self, which: &Which) -> bool {
        open(&self.0.cant).contains(which) && self.size(which).is_none()
    }

    /// The tracks that have a picture already.
    pub fn plays(&self, track: &str) -> bool {
        open(&self.0.newest).values().any(|newest| newest.track == track)
    }

    pub async fn someone_plays(&self) {
        self.0.plays.notified().await;
    }

    pub fn is_behind(&self, which: &Which, now: Instant) -> bool {
        // Only the big one's own silence counts: with the small one playing, nothing more comes of it.
        let plays_big = open(&self.0.newest).get(which).is_some_and(|newest| newest.big);
        let mut freezes = open(&self.0.freezes);
        freezes.get_mut(which).is_some_and(|one| {
            if plays_big {
                one.wait(now);
            }
            one.behind_until(now).is_some()
        })
    }

    /// The connection is lost, and no stream is to blame for its silence.
    pub fn cut(&self) {
        open(&self.0.freezes).values_mut().for_each(Freezes::cut);
    }

    /// Only these are still there.
    pub fn keep(&self, still: impl Fn(&Which) -> bool) {
        let mine = open(&self.0.mine).each_ref().map(|mine| mine.which.clone());
        open(&self.0.cant).retain(&still);
        open(&self.0.newest)
            .retain(|which, _| still(which) || mine.iter().flatten().any(|mine| mine == which));
        // A stream that didn't keep up is remembered while it's there.
        let there = open(&self.0.newest);
        open(&self.0.freezes).retain(|which, _| there.contains_key(which));
    }

    pub fn clear(&self) {
        self.keep(|_| false);
        self.speak(HashSet::new());
        self.sound(HashSet::new());
    }

    /// As the video server says it: only of those whose voice comes here, and of me.
    pub fn speak(&self, who: HashSet<Code>) {
        self.0.speaking.send_if_modified(|last| {
            let changed = *last != who;
            *last = who;
            changed
        });
    }

    pub fn speaking(&self) -> watch::Receiver<HashSet<Code>> {
        self.0.speaking.subscribe()
    }

    /// As the video server says it: a microphone that's on, and a screen with its sound.
    pub fn sound(&self, all: HashSet<Sound>) {
        self.0.sounding.send_if_modified(|last| {
            let changed = *last != all;
            *last = all;
            changed
        });
    }

    pub fn sounding(&self) -> watch::Receiver<HashSet<Sound>> {
        self.0.sounding.subscribe()
    }

    pub fn are_shown(&self, spots: Vec<Spot>) {
        *open(&self.0.shown) = spots;
    }

    /// I share this from now on.
    pub fn mine_is(&self, which: Which) {
        let kind = which.kind;
        self.mine_shows(kind, None);
        open(&self.0.mine)[kind as usize].which = Some(which);
    }

    /// It's over.
    pub fn mine_ends(&self, kind: Kind) {
        self.mine_shows(kind, None);
        open(&self.0.mine)[kind as usize].which = None;
    }

    /// What of this PC it is. None while it changes: nothing is shown then. Of a screen, nothing is either, until
    /// `cover_mine` says that the window isn't on it.
    pub fn mine_shows(&self, kind: Kind, source: Option<Source>) {
        let covered = matches!(source, None | Some(Source::Screen(_)));
        open(&self.0.mine)[kind as usize].source = source;
        self.set_covered(kind, covered);
    }

    /// Says nothing about another source than the one that's shared by now.
    pub fn cover_mine(&self, source: Source, covered: bool) {
        if open(&self.0.mine)[Kind::Screen as usize].source == Some(source) {
            self.set_covered(Kind::Screen, covered);
        }
    }

    fn set_covered(&self, kind: Kind, covered: bool) {
        let which = {
            let mine = &mut open(&self.0.mine)[kind as usize];
            mine.covered = covered;
            mine.which.clone().filter(|_| covered)
        };
        if let Some(which) = which {
            open(&self.0.newest).remove(&which);
        }
    }

    /// Where my own picture goes now. None: it's nowhere, or no card draws the window.
    pub fn mine_wanted(&self, kind: Kind) -> Option<Place> {
        let which = {
            let mine = &open(&self.0.mine)[kind as usize];
            mine.which.clone().filter(|_| !mine.covered)?
        };
        let most = {
            let shown = open(&self.0.shown);
            let places = shown.iter().filter(|spot| spot.which == which);
            let most = places.map(|spot| match spot.at {
                At::Stage => MINE_BIG,
                At::Pip => MINE_IN_PIP,
                At::Small | At::PipCorner | At::PipRow => MINE_SMALL,
            });
            most.max()?
        };
        let device = open(&self.0.card).as_ref()?.device.clone();
        Some(Place { device, most })
    }

    pub fn mine_came(&self, kind: Kind, picture: Mirrored) {
        let which = {
            let mine = &open(&self.0.mine)[kind as usize];
            mine.which.clone().filter(|_| !mine.covered)
        };
        if let Some(which) = which {
            let size = [picture.size.0, picture.size.1];
            let what = What::Mine(picture);
            self.came(&which, "mine", false, Picture { size, what });
        }
    }

    fn came(&self, which: &Which, track: &str, big: bool, picture: Picture) {
        self.came_at(which, track, big, picture, Instant::now());
    }

    fn came_at(&self, which: &Which, track: &str, big: bool, picture: Picture, now: Instant) {
        if big {
            open(&self.0.freezes)
                .entry(which.clone())
                .or_default()
                .picture(now);
        }
        let new = Newest {
            track: track.into(),
            big,
            size: picture.size,
            picture: Some(picture),
        };
        let before = open(&self.0.newest).insert(which.clone(), new);
        if before.is_none_or(|before| before.track != track) {
            self.0.plays.notify_one();
        }
        if let Some(tell) = &*open(&self.0.tell) {
            tell(which);
        }
    }
}

/// Decodes one track until it's dropped.
pub struct Decoding {
    _stop: watch::Sender<()>,
    /// Another track of the same stream took its place: its last pictures aren't shown over the new ones.
    quiet: Arc<AtomicBool>,
}

impl Drop for Decoding {
    fn drop(&mut self) {
        self.quiet.store(true, Relaxed);
    }
}

pub fn decode(feeds: &Feeds, which: Which, track: RemoteVideoTrack, big: bool) -> std::io::Result<Decoding> {
    decode_as(feeds, which, track.sid().to_string(), track.rtc_track(), big)
}

/// `sid` is what the video server calls it.
pub(super) fn decode_as(
    feeds: &Feeds,
    which: Which,
    sid: String,
    track: RtcVideoTrack,
    big: bool,
) -> std::io::Result<Decoding> {
    let (stop, mut stopped) = watch::channel(());
    let quiet = Arc::new(AtomicBool::new(false));
    let (feeds, silent, work) = (feeds.clone(), quiet.clone(), Handle::current());
    if big && let Some(freezes) = open(&feeds.0.freezes).get_mut(&which) {
        freezes.start_over();
    }
    // Windows' decoders hold up whoever calls them while the card works.
    thread::Builder::new().name("a video".into()).spawn(move || {
        // SAFETY: this thread's own, before anything on it uses COM. It ends with the thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut options = NativeEncodedVideoStreamOptions::default();
        options.max_pending_frames = Some(MOST_WAITING);
        let mut stream = NativeEncodedVideoStream::new(track, options);
        let mut decoder: Option<(Codec, Decoder)> = None;
        let mut fails = 0;
        let mut nothing = Nothing::default();
        loop {
            let next = work.block_on(async {
                tokio::select! {
                    _ = stopped.changed() => None,
                    next = stream.next() => next,
                }
            });
            let Some(frame) = next else { return };
            // It needs one that never came: a whole one has been asked for.
            if frame.after_gap {
                if nothing.is_long(Instant::now()) {
                    frame.request_keyframe();
                }
                continue;
            }
            let codec = match frame.codec {
                EncodedVideoCodec::H264 => Codec::H264,
                EncodedVideoCodec::VP9 => Codec::Vp9,
                EncodedVideoCodec::AV1 => Codec::Av1,
                _ => {
                    feeds.cant(&which);
                    continue;
                }
            };
            let size = [frame.width, frame.height];
            let mut made = false;
            let done = decoder_for(&feeds, &mut decoder, codec, size).and_then(|decoder| {
                decoder.decode(frame.payload(), size, |picture| {
                    made = true;
                    if !silent.load(Relaxed) {
                        feeds.came(&which, &sid, big, picture);
                    }
                })
            });
            match done {
                Ok(()) => {
                    fails = 0;
                    if made {
                        nothing.is_over();
                    } else if nothing.is_long(Instant::now()) {
                        frame.request_keyframe();
                    }
                }
                Err(error) => {
                    fails += 1;
                    if fails <= FAILS {
                        eprintln!("A video can't be decoded ({codec:?}): {error}");
                        log::note(Entry::NotDecoded(Why::of(&error.to_string())));
                    } else {
                        feeds.cant(&which);
                        thread::sleep(RESTS);
                    }
                    decoder = None;
                    frame.request_keyframe();
                    nothing.asked(Instant::now());
                }
            }
        }
    })?;
    Ok(Decoding { _stop: stop, quiet })
}

fn decoder_for<'a>(
    feeds: &Feeds,
    decoder: &'a mut Option<(Codec, Decoder)>,
    codec: Codec,
    size: [u32; 2],
) -> windows::core::Result<&'a mut Decoder> {
    if decoder.as_ref().is_none_or(|(of, _)| *of != codec) {
        let card = open(&feeds.0.card).clone();
        let made = match &card {
            // A card too old for this kind of video leaves it to the processor.
            Some(_) => Decoder::new(card.as_ref(), codec, size).or_else(|_| Decoder::new(None, codec, size)),
            None => Decoder::new(None, codec, size),
        };
        *decoder = None;
        return Ok(&mut decoder.insert((codec, made?)).1);
    }
    match decoder {
        Some((_, decoder)) => Ok(decoder),
        None => Err(windows::Win32::Foundation::E_FAIL.into()),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use xove_core::room::Kind;

    /// Plays a file of H.264 as if someone was sending it, around and around, until the window's test ends. Each of its
    /// pictures begins with a mark.
    pub fn play(feeds: &Feeds, which: Which, big: bool, size: [u32; 2], whole: Vec<u8>) {
        let feeds = feeds.clone();
        thread::spawn(move || {
            // SAFETY: this thread's own.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let starts: Vec<_> = (0..whole.len() - 5)
                .filter(|at| whole[*at..*at + 5] == [0, 0, 0, 1, 9])
                .chain([whole.len()])
                .collect();
            let mut decoder = None;
            loop {
                for part in starts.windows(2) {
                    let decoded = decoder_for(&feeds, &mut decoder, Codec::H264, size).and_then(|decoder| {
                        decoder.decode(&whole[part[0]..part[1]], size, |picture| {
                            feeds.came(&which, if big { "big" } else { "small" }, big, picture);
                        })
                    });
                    decoded.unwrap();
                    thread::sleep(Duration::from_millis(33));
                }
            }
        });
    }

    /// One picture of 320 by 180, decoded on the graphics card.
    pub fn coloured(feeds: &Feeds, which: &Which) {
        let (feeds, which) = (feeds.clone(), which.clone());
        let decodes = move || {
            // SAFETY: this thread's own.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let (mut decoder, size) = (None, [320, 180]);
            for part in super::super::decoder::tests::sample(Codec::H264) {
                let decoder = decoder_for(&feeds, &mut decoder, Codec::H264, size).unwrap();
                let came = |picture| feeds.came(&which, "colours", true, picture);
                decoder.decode(&part, size, came).unwrap();
            }
        };
        thread::spawn(decodes).join().unwrap();
    }

    /// A grey picture the processor made.
    pub fn grey(feeds: &Feeds, which: &Which, size: [u32; 2]) {
        let [stride, rows] = size.map(|side| side as usize);
        let what = What::InMemory {
            bytes: vec![128; stride * rows * 3 / 2],
            stride,
            rows,
        };
        feeds.came(which, "grey", true, Picture { size, what });
    }

    /// Nothing here opens what's sent as this one.
    pub fn unknown(feeds: &Feeds, which: &Which) {
        feeds.cant(which);
    }

    #[test]
    fn one_that_cant_be_decoded_is_said_until_something_of_it_shows_or_it_ends() {
        let (feeds, bia) = (Feeds::default(), Which::new("BIA", Kind::Screen));
        assert!(!feeds.cant_show(&bia));
        feeds.cant(&bia);
        assert!(feeds.cant_show(&bia));
        feeds.came(&bia, "small", false, picture([1280, 720]));
        assert!(!feeds.cant_show(&bia), "its other track does");
        feeds.clear();
        assert!(!feeds.cant_show(&bia));
    }

    fn picture(size: [u32; 2]) -> Picture {
        Picture {
            size,
            what: What::InMemory {
                bytes: vec![],
                stride: 0,
                rows: 0,
            },
        }
    }

    #[test]
    fn the_window_takes_each_picture_once_and_only_the_newest() {
        let (feeds, told) = (Feeds::default(), Arc::new(AtomicU32::new(0)));
        let count = told.clone();
        feeds.on_picture(move |_| {
            count.fetch_add(1, Relaxed);
        });
        let bia = Which::new("BIA", Kind::Screen);
        assert!(feeds.take(&bia).is_none() && feeds.size(&bia).is_none());
        feeds.came(&bia, "small", false, picture([1280, 720]));
        assert!(feeds.plays("small") && !feeds.plays("big"));
        feeds.came(&bia, "big", true, picture([1920, 1080]));
        assert!(feeds.plays("big") && !feeds.plays("small"));
        assert_eq!(feeds.take(&bia).unwrap().size, [1920, 1080]);
        assert!(feeds.take(&bia).is_none());
        assert_eq!(feeds.size(&bia), Some([1920, 1080]), "it's still what shows");
        assert_eq!(told.load(Relaxed), 2);
        feeds.keep(|which| *which != bia);
        assert!(feeds.size(&bia).is_none() && !feeds.plays("big"));
    }

    #[test]
    fn a_screen_that_stops_is_behind_also_while_its_persons_camera_plays() {
        let feeds = Feeds::default();
        let (screen, camera) = (Which::new("BIA", Kind::Screen), Which::new("BIA", Kind::Camera));
        let start = Instant::now();
        let mut at = start;
        let mut play = |screen_too: bool, times: u32| {
            for _ in 0..times {
                at += Duration::from_millis(33);
                feeds.came_at(&camera, "camera", false, picture([1280, 720]), at);
                if screen_too {
                    feeds.came_at(&screen, "big", true, picture([1920, 1080]), at);
                }
            }
            at
        };
        play(true, 60);
        play(false, 90);
        let now = play(true, 1);
        assert!(feeds.is_behind(&screen, now), "three seconds with nothing");
        assert!(!feeds.is_behind(&camera, now));
    }

    #[test]
    fn a_screen_that_never_comes_again_is_behind_and_one_that_went_to_the_row_isnt() {
        let (feeds, start) = (Feeds::default(), Instant::now());
        let (bia, leo) = (Which::new("BIA", Kind::Screen), Which::new("LEO", Kind::Screen));
        let mut at = start;
        for _ in 0..60 {
            at += Duration::from_millis(33);
            feeds.came_at(&bia, "big", true, picture([1920, 1080]), at);
            feeds.came_at(&leo, "big", true, picture([1920, 1080]), at);
        }
        feeds.came_at(&leo, "small", false, picture([1280, 720]), at);
        assert!(!feeds.is_behind(&bia, at + Duration::from_millis(500)));
        let later = at + Duration::from_secs(5);
        assert!(feeds.is_behind(&bia, later) && !feeds.is_behind(&leo, later));
        // The connection was lost: that's why nothing came.
        feeds.cut();
        assert!(!feeds.is_behind(&bia, later + Duration::from_secs(5)));
    }

    #[test]
    fn a_whole_picture_is_asked_for_each_second_that_nothing_shows() {
        let (mut nothing, start) = (Nothing::default(), Instant::now());
        let after = |millis| start + Duration::from_millis(millis);
        assert!(!nothing.is_long(start) && !nothing.is_long(after(900)));
        assert!(nothing.is_long(after(1000)) && !nothing.is_long(after(1900)));
        assert!(nothing.is_long(after(2000)));
        nothing.is_over();
        assert!(!nothing.is_long(after(9000)), "it showed meanwhile");
        // One that couldn't be decoded has just been asked for.
        nothing.asked(after(9500));
        assert!(!nothing.is_long(after(10_400)) && nothing.is_long(after(10_500)));
    }
}
