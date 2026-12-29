//! From a window to a friend's screen, through a real video server. `./run test-share` starts it and says where it is.
use super::{WINDOW, seen::Seen, window::TestWindow};
use crate::Share;
use futures_util::StreamExt;
use livekit::{
    Room, RoomEvent, RoomOptions,
    track::RemoteTrack,
    webrtc::{prelude::*, video_stream::native::NativeVideoStream},
};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedReceiver;
use xove_core::sharing::{Choice, Ended, LOW, Limits, MAIN, Making, Mode, Quality, Report, Way};

struct Friend {
    room: Room,
    /// Unread, but without it the library has nobody to tell.
    _events: UnboundedReceiver<RoomEvent>,
}

/// Each test has its own room.
async fn join(who: &str, room: &str) -> Friend {
    let address = std::env::var("XOVE_TEST_LIVEKIT_URL").expect("run it with ./run test-share");
    let token = std::env::var(format!("XOVE_TEST_{room}_{who}")).expect("a token for each one");
    let mut options = RoomOptions::default();
    options.auto_subscribe = false;
    options.dynacast = true;
    let (room, _events) = Room::connect(&address, &token, options).await.unwrap();
    Friend { room, _events }
}

impl Friend {
    /// Watches one of the tracks, however long it takes to be there.
    async fn watch(&mut self, name: &str) -> NativeVideoStream {
        let find = async {
            loop {
                let people = self.room.remote_participants();
                let mut tracks = people
                    .values()
                    .flat_map(|one| one.track_publications().into_values());
                if let Some(track) = tracks.find(|track| track.name() == name) {
                    track.set_subscribed(true);
                    if let Some(RemoteTrack::Video(video)) = track.track() {
                        return NativeVideoStream::new(video.rtc_track());
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), find).await.unwrap()
    }

    fn leave(&self, name: &str) {
        for one in self.room.remote_participants().values() {
            for track in one
                .track_publications()
                .values()
                .filter(|track| track.name() == name)
            {
                track.set_subscribed(false);
            }
        }
    }
}

async fn next(video: &mut NativeVideoStream) -> Seen {
    let frame = tokio::time::timeout(Duration::from_secs(10), video.next())
        .await
        .expect("a picture in ten seconds")
        .expect("the video ended");
    let picture = frame.buffer.to_i420();
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let (bright, colour, _) = picture.strides();
    let (y, u, v) = picture.data();
    Seen {
        width,
        height,
        rows: (bright as usize, colour as usize),
        y: y.to_vec(),
        u: u.to_vec(),
        v: v.to_vec(),
    }
}

/// What comes in this long: the different pictures of the window, and the longest wait between two.
async fn for_a_while(
    video: &mut NativeVideoStream,
    time: Duration,
    window: (u32, u32),
) -> (usize, usize, Duration) {
    let (begin, mut last, mut longest) = (Instant::now(), Instant::now(), Duration::ZERO);
    let (mut numbers, mut all) = (BTreeSet::new(), 0);
    while begin.elapsed() < time {
        let seen = next(video).await;
        seen.shows(window);
        numbers.insert(seen.number(window));
        longest = longest.max(last.elapsed());
        last = Instant::now();
        all += 1;
    }
    (numbers.len(), all, longest)
}

/// Waits until the video has this size: what was on its way still comes.
async fn until_size(video: &mut NativeVideoStream, size: (usize, usize)) -> Seen {
    for _ in 0..300 {
        let seen = next(video).await;
        if (seen.width, seen.height) == size {
            return seen;
        }
    }
    panic!("it never became {size:?}");
}

/// A whole second of the share, from now.
async fn second(share: &Share) -> Report {
    share.report();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let report = share.report();
    println!("{}", report.line());
    report
}

fn sharp720() -> Choice {
    Choice {
        quality: Quality::Half,
        sixty: false,
        mode: Mode::Sharp,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn a_window_reaches_who_watches_and_nothing_is_made_for_nobody() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "A").await, join("FRIEND", "A").await);
    let share = Share::start(window.source(), Choice::default(), Limits::default())
        .await
        .unwrap();
    let known = share.publish(&me.room).await.unwrap();
    assert!(known.participant.starts_with("PA_") && known.track.starts_with("TR_"));

    let mut large = friend.watch(MAIN).await;
    until_size(&mut large, (1920, 1080)).await;
    let (different, _, longest) = for_a_while(&mut large, Duration::from_secs(4), WINDOW).await;
    println!("{different} different pictures in 4 s, at most {longest:?} apart");
    assert!(different >= 200, "{different}");
    let report = second(&share).await;
    assert!(report.main.watched && report.main.sent >= 55, "{report:?}");
    assert!(!report.low.watched && report.low.sent == 0, "{report:?}");
    assert!(report.main.bits < 14_000_000, "{report:?}");
    assert_eq!((report.notes.len(), report.ended), (0, None));

    // The small one begins when someone takes it, and the large one stops with nobody on it.
    let mut small = friend.watch(LOW).await;
    until_size(&mut small, (1280, 720)).await.shows(WINDOW);
    friend.leave(MAIN);
    drop(large);
    let end = Instant::now() + Duration::from_secs(15);
    let report = loop {
        let report = second(&share).await;
        if report.main.sent == 0 {
            break report;
        }
        assert!(Instant::now() < end, "it's still made for nobody");
    };
    assert!(
        report.low.watched && (20..=31).contains(&report.low.sent),
        "{report:?}"
    );
    // And it comes back.
    let mut large = friend.watch(MAIN).await;
    next(&mut large).await.shows(WINDOW);

    share.unpublish(&me.room).await;
    assert!(me.room.local_participant().track_publications().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn everything_changes_without_the_track_changing() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "B").await, join("FRIEND", "B").await);
    let share = Share::start(window.source(), sharp720(), Limits::default())
        .await
        .unwrap();
    let known = share.publish(&me.room).await.unwrap();
    let mut video = friend.watch(MAIN).await;
    until_size(&mut video, (1280, 720)).await.shows(WINDOW);

    share.change(Choice::default());
    until_size(&mut video, (1920, 1080)).await.shows(WINDOW);
    let (different, _, longest) = for_a_while(&mut video, Duration::from_secs(3), WINDOW).await;
    println!("after the change: {different} different pictures in 3 s, at most {longest:?} apart");
    assert!(different >= 150, "{different}");

    // Another window, of another shape.
    let mut other = TestWindow::open(300, 300);
    share.show(other.source()).await.unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let seen = next(&mut video).await;
        if seen.at(300, 540)[1] < 20 {
            break seen.shows((300, 300));
        }
        assert!(Instant::now() < end, "the other window never came");
    }

    // Still, it's sent again often enough not to look frozen.
    other.stay_still(true);
    tokio::time::sleep(Duration::from_millis(500)).await;
    while tokio::time::timeout(Duration::from_millis(5), video.next())
        .await
        .is_ok()
    {}
    let (_, all, longest) = for_a_while(&mut video, Duration::from_secs(3), (300, 300)).await;
    println!("still: {all} pictures in 3 s, at most {longest:?} apart");
    assert!(
        all >= 18 && longest < Duration::from_millis(400),
        "{all}, {longest:?}"
    );

    let sid = me
        .room
        .local_participant()
        .track_publications()
        .into_values()
        .find(|one| one.name() == MAIN);
    assert_eq!(sid.unwrap().sid().to_string(), known.track);
    other.close();
    let gone = second(&share).await;
    assert_eq!(gone.ended, Some(Ended::Gone));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn when_one_way_stops_the_next_goes_on_in_the_same_track() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "C").await, join("FRIEND", "C").await);
    let share = Share::start(window.source(), Choice::default(), Limits::default())
        .await
        .unwrap();
    share.publish(&me.room).await.unwrap();
    let mut video = friend.watch(MAIN).await;
    until_size(&mut video, (1920, 1080)).await.shows(WINDOW);

    for (way, size, least) in [
        (Way::Windows, (1920, 1080), 50),
        (Way::Processor, (1280, 720), 25),
    ] {
        let from = second(&share).await.making;
        share
            .common
            .give_way(from, from.another(), || "said by the test".into());
        until_size(&mut video, size).await.shows(WINDOW);
        for_a_while(&mut video, Duration::from_secs(1), WINDOW).await;
        share.report();
        for_a_while(&mut video, Duration::from_secs(1), WINDOW).await;
        let report = share.report();
        println!("{}", report.line());
        assert_eq!(report.making, Making { way, halved: false });
        assert!(report.main.sent >= least, "{report:?}");
    }
    let last = share.report().making;
    share
        .common
        .give_way(last, last.another(), || "said by the test".into());
    assert_eq!(
        share.report().ended,
        Some(Ended::Failed("said by the test".into()))
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn the_hardest_picture_stays_within_the_limit() {
    let window = TestWindow::open(640, 360);
    window.be_busy(16);
    let (me, mut friend) = (join("ME", "D").await, join("FRIEND", "D").await);
    let share = Share::start(window.source(), Choice::default(), Limits::default())
        .await
        .unwrap();
    share.publish(&me.room).await.unwrap();
    let (_large, _small) = (friend.watch(MAIN).await, friend.watch(LOW).await);
    for way in [Way::Amd, Way::Windows] {
        // The connection is given a while to find out how much it takes. Then no encoder can make this one small enough.
        for (side, seconds) in [(16, 18), (1, 5)] {
            window.be_busy(side);
            let (mut bits, mut target) = (Vec::new(), 0);
            for _ in 0..seconds {
                let report = second(&share).await;
                assert_eq!(report.making, Making { way, halved: false });
                bits.push(report.main.bits + report.low.bits);
                target = target.max(report.main.target);
            }
            assert!(side == 1 || target >= 11_500_000, "it only took {target}");
            let mean = bits.iter().sum::<u64>() / seconds;
            assert!(mean < 17_000_000, "{bits:?}");
        }
        let from = share.report().making;
        share
            .common
            .give_way(from, from.another(), || "said by the test".into());
    }
}
