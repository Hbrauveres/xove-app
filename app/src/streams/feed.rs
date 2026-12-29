//! Each video that comes has a thread that decodes it, and leaves its newest picture here for the window.
use super::{
    card::Card,
    decoder::{Codec, Decoder, Picture, What},
    screen::Spot,
};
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
    collections::HashMap,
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
use xove_core::{quality::Freezes, room::Code, view::Which};
use xove_share::{Mirrored, Place, Source};

/// After this many failures in a row it waits a little before each new try.
const FAILS: u32 = 3;
const RESTS: Duration = Duration::from_secs(1);
/// The library asks for a whole picture once. The video server drops that when it has just passed one on, as when the
/// first one came before anyone here listened: without asking again, nothing would ever show.
const ASKS_AGAIN: Duration = Duration::from_secs(1);
/// Behind by this many, everything that waits is dropped, and the next whole picture is asked for.
const MOST_WAITING: usize = 60;

/// The newest picture of one stream. The window takes it when it draws, and some are never drawn.
struct Newest {
    /// The track it's from: one stream can come as two.
    track: String,
    picture: Option<Picture>,
    size: [u32; 2],
}

/// Told when there's a new picture, by the thread that decoded it.
type Tell = Box<dyn Fn(&Which) + Send + Sync>;

/// My own screen among them. It comes from this PC, and not from the video server.
#[derive(Default)]
struct Mine {
    which: Option<Which>,
    source: Option<Source>,
    /// Not to be shown. The window can be on the very screen that's shared: its picture would have itself inside, over
    /// and over.
    covered: bool,
}

/// The biggest it's shown on the stage, and in the row below.
const MINE_BIG: (u32, u32) = (1280, 720);
const MINE_SMALL: (u32, u32) = (480, 270);

#[derive(Default)]
struct Inside {
    newest: Mutex<HashMap<Which, Newest>>,
    freezes: Mutex<HashMap<Code, Freezes>>,
    card: Mutex<Option<Card>>,
    tell: Mutex<Option<Tell>>,
    /// Where streams are shown now.
    shown: Mutex<Vec<Spot>>,
    mine: Mutex<Mine>,
    /// A track has its first picture: another one can go.
    plays: Notify,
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

    /// The tracks that have a picture already.
    pub fn plays(&self, track: &str) -> bool {
        open(&self.0.newest).values().any(|newest| newest.track == track)
    }

    pub async fn someone_plays(&self) {
        self.0.plays.notified().await;
    }

    pub fn is_behind(&self, code: &str, now: Instant) -> bool {
        let freezes = open(&self.0.freezes);
        freezes
            .get(code)
            .is_some_and(|one| one.behind_until(now).is_some())
    }

    /// Only these are still there.
    pub fn keep(&self, still: impl Fn(&Which) -> bool) {
        let mine = open(&self.0.mine).which.clone();
        open(&self.0.newest).retain(|which, _| still(which) || mine.as_ref() == Some(which));
        // Someone's bad connection is remembered while they're there.
        let there = open(&self.0.newest);
        open(&self.0.freezes).retain(|code, _| there.keys().any(|which| which.code == *code));
    }

    pub fn clear(&self) {
        self.keep(|_| false);
    }

    pub fn are_shown(&self, spots: Vec<Spot>) {
        *open(&self.0.shown) = spots;
    }

    /// I share as this from now on, or nothing.
    pub fn mine_is(&self, which: Option<Which>) {
        self.mine_shows(None);
        open(&self.0.mine).which = which;
    }

    /// What of this PC it is. None while it changes: nothing is shown then. Of a screen, nothing is either, until
    /// `cover_mine` says that the window isn't on it.
    pub fn mine_shows(&self, source: Option<Source>) {
        let covered = !matches!(source, Some(Source::Window(_)));
        open(&self.0.mine).source = source;
        self.set_covered(covered);
    }

    /// Says nothing about another source than the one that's shared by now.
    pub fn cover_mine(&self, source: Source, covered: bool) {
        if open(&self.0.mine).source == Some(source) {
            self.set_covered(covered);
        }
    }

    fn set_covered(&self, covered: bool) {
        let which = {
            let mut mine = open(&self.0.mine);
            mine.covered = covered;
            mine.which.clone().filter(|_| covered)
        };
        if let Some(which) = which {
            open(&self.0.newest).remove(&which);
        }
    }

    /// Where my own picture goes now. None: it's nowhere, or no card draws the window.
    pub fn mine_wanted(&self) -> Option<Place> {
        let which = {
            let mine = open(&self.0.mine);
            mine.which.clone().filter(|_| !mine.covered)?
        };
        let big = {
            let shown = open(&self.0.shown);
            let places = shown.iter().filter(|spot| spot.which == which);
            places.map(|spot| spot.big).max()?
        };
        let device = open(&self.0.card).as_ref()?.device.clone();
        let most = if big { MINE_BIG } else { MINE_SMALL };
        Some(Place { device, most })
    }

    pub fn mine_came(&self, picture: Mirrored) {
        let which = {
            let mine = open(&self.0.mine);
            mine.which.clone().filter(|_| !mine.covered)
        };
        if let Some(which) = which {
            let size = [picture.size.0, picture.size.1];
            let what = What::Mine(picture);
            self.came(&which, "mine", false, Picture { size, what });
        }
    }

    fn came(&self, which: &Which, track: &str, big: bool, picture: Picture) {
        if big {
            open(&self.0.freezes)
                .entry(which.code.clone())
                .or_default()
                .picture(Instant::now());
        }
        let new = Newest {
            track: track.into(),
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
    if big && let Some(freezes) = open(&feeds.0.freezes).get_mut(&which.code) {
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
        let mut waits: Option<Instant> = None;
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
                if waits.get_or_insert_with(Instant::now).elapsed() >= ASKS_AGAIN {
                    frame.request_keyframe();
                    waits = None;
                }
                continue;
            }
            waits = None;
            let codec = match frame.codec {
                EncodedVideoCodec::H264 => Codec::H264,
                EncodedVideoCodec::VP9 => Codec::Vp9,
                EncodedVideoCodec::AV1 => Codec::Av1,
                _ => continue,
            };
            let size = [frame.width, frame.height];
            let done = decoder_for(&feeds, &mut decoder, codec, size).and_then(|decoder| {
                decoder.decode(frame.payload(), size, |picture| {
                    if !silent.load(Relaxed) {
                        feeds.came(&which, &sid, big, picture);
                    }
                })
            });
            match done {
                Ok(()) => fails = 0,
                Err(error) => {
                    fails += 1;
                    if fails <= FAILS {
                        eprintln!("A video can't be decoded ({codec:?}): {error}");
                    } else {
                        thread::sleep(RESTS);
                    }
                    decoder = None;
                    frame.request_keyframe();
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
}
