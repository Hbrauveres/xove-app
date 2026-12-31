//! From a window to a friend's screen, through a real video server. `./run test-share` starts it and says where it is.
use super::WINDOW;
use crate::{
    Mirrored, Place, Share,
    card::{Card, For, Scaler},
    send::lock,
    sources::Source,
    testing::{
        friend::{Video, join, next},
        pressed,
        seen::Seen,
        window::TestWindow,
    },
};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use xove_core::sharing::{Choice, Ended, LOW, Limits, MAIN, Making, Mode, Note, Quality, Report, Way};

/// What comes in this long: the different pictures of the window, and the longest wait between two.
async fn for_a_while(video: &mut Video, time: Duration, window: (u32, u32)) -> (usize, usize, Duration) {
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
async fn until_size(video: &mut Video, size: (usize, usize)) -> Seen {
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
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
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

/// The first whole picture has gone by, and the video server drops a request for another one right after it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn who_starts_to_look_a_moment_late_sees_it_too() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "F").await, join("FRIEND", "F").await);
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
        .await
        .unwrap();
    share.publish(&me.room).await.unwrap();
    let mut asked = 0;
    for late in [20, 60, 120, 200, 300] {
        let track = friend.take(MAIN).await;
        tokio::time::sleep(Duration::from_millis(late)).await;
        let mut video = Video::new(&track);
        let from = Instant::now();
        next(&mut video).await.shows(WINDOW);
        println!(
            "{late} ms late: seen after {:?}, asked again {}",
            from.elapsed(),
            video.asked
        );
        asked += video.asked;
        friend.leave(MAIN);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(asked > 0, "nobody was late enough to say anything about it");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn everything_changes_without_the_track_changing() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "B").await, join("FRIEND", "B").await);
    let share = Share::start(&pressed(window.source()), sharp720(), Limits::default())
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
    share.show(&pressed(other.source())).await.unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let seen = next(&mut video).await;
        // A corner of the first window, and beside this one. Lower down, the first one's number is black here and there.
        if seen.at(100, 100).iter().all(|one| *one < 20) {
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
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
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

/// What Windows itself says of a card that's gone is in `a_card_that_windows_took_away_is_known`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn a_card_that_is_reset_goes_on_in_the_same_track_and_the_same_way() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "H").await, join("FRIEND", "H").await);
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
        .await
        .unwrap();
    let known = share.publish(&me.room).await.unwrap();
    let mut video = friend.watch(MAIN).await;
    until_size(&mut video, (1920, 1080)).await.shows(WINDOW);
    let before = second(&share).await;

    let lose = || {
        let capture = lock(&share.common.capture).clone();
        capture.card().taken.store(true, Ordering::Relaxed);
    };
    for time in 0..3 {
        lose();
        if time == 1 {
            // It wasn't really back: this is the same loss.
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_millis(300)).await;
                lose();
            }
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let notes = share.report().notes;
        assert!(!notes.is_empty(), "nothing came back");
        assert!(
            notes.iter().all(|note| matches!(note, Note::Reset { .. })),
            "{notes:?}"
        );
        // Seconds of it, so it isn't what was on its way.
        let (different, _, longest) = for_a_while(&mut video, Duration::from_secs(2), WINDOW).await;
        println!("{different} different pictures in 2 s after it, at most {longest:?} apart");
        assert!(different >= 90, "{different}");
        let report = second(&share).await;
        assert_eq!((report.making, &report.ended), (before.making, &None));
        assert_eq!(
            (report.main.width, share.connection(&me.room)),
            (1920, Some(known.clone()))
        );
    }
    // Too often: the card may be going because of this.
    lose();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(matches!(share.report().ended, Some(Ended::Failed(_))));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn a_minimised_window_and_another_choice_outlive_the_card() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let other = TestWindow::open(300, 300);
    let Source::Window(id) = window.source() else {
        panic!()
    };
    let (me, mut friend) = (join("ME", "H").await, join("FRIEND", "H").await);
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
        .await
        .unwrap();
    share.publish(&me.room).await.unwrap();
    let mut video = friend.watch(MAIN).await;
    until_size(&mut video, (1920, 1080)).await.shows(WINDOW);
    let lose = || {
        lock(&share.common.capture)
            .card()
            .taken
            .store(true, Ordering::Relaxed)
    };

    TestWindow::minimise(id, true);
    tokio::time::sleep(Duration::from_millis(700)).await;
    lose();
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(share.report().ended, None);
    // What was on its way comes first.
    for_a_while(&mut video, Duration::from_secs(1), WINDOW).await;
    let (different, all, _) = for_a_while(&mut video, Duration::from_secs(2), WINDOW).await;
    println!("minimised: {all} pictures in 2 s");
    assert!(different == 1 && all >= 8, "{different} of {all}");
    TestWindow::minimise(id, false);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (different, ..) = for_a_while(&mut video, Duration::from_secs(1), WINDOW).await;
    assert!(different > 20, "{different}");

    // Something else is chosen just when the card goes.
    lose();
    share.show(&pressed(other.source())).await.unwrap();
    assert_eq!(share.source(), other.source());
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_millis(1500) {
        next(&mut video).await;
    }
    let (different, ..) = for_a_while(&mut video, Duration::from_secs(1), (300, 300)).await;
    assert!(different > 20, "{different}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn the_hardest_picture_stays_within_the_limit() {
    let window = TestWindow::open(640, 360);
    window.be_busy(16);
    let (me, mut friend) = (join("ME", "D").await, join("FRIEND", "D").await);
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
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

/// How long the card takes for my own picture, over a source of 1440p, and what it does to a share at 60.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn my_own_picture_takes_little_from_what_is_sent() {
    let card = Card::open().unwrap();
    let from = card
        .texture((2560, 1440), DXGI_FORMAT_B8G8R8A8_UNORM, For::Drawing)
        .unwrap();
    for to in [(1280, 720), (480, 270)] {
        let onto = card
            .texture(to, DXGI_FORMAT_B8G8R8A8_UNORM, For::Drawing)
            .unwrap();
        let through = card
            .texture(to, DXGI_FORMAT_B8G8R8A8_UNORM, For::Reading)
            .unwrap();
        let scaler = Scaler::new(&card, (2560, 1440), to, false).unwrap();
        // Reading it back is what waits for the card.
        let whole = |times: u32| {
            let begin = Instant::now();
            (0..times).for_each(|_| scaler.draw(&from, &onto).unwrap());
            card.read(&onto, &through, to.1 as usize, |_, _| ()).unwrap();
            begin.elapsed()
        };
        whole(10);
        let each = (whole(220) - whole(20)) / 200;
        println!("1440p to {to:?}: {each:?} of the card each");
        assert!(each < Duration::from_millis(3), "{each:?}");
    }

    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let (me, mut friend) = (join("ME", "G").await, join("FRIEND", "G").await);
    let share = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
        .await
        .unwrap();
    share.publish(&me.room).await.unwrap();
    let mut large = friend.watch(MAIN).await;
    until_size(&mut large, (1920, 1080)).await;
    let alone = second(&share).await;
    let shown = Arc::new(AtomicU32::new(0));
    let (there, counted) = (card.device.clone(), shown.clone());
    let place = move || {
        Some(Place {
            device: there.clone(),
            most: (1280, 720),
        })
    };
    let show = move |picture: anyhow::Result<Mirrored>| {
        assert_eq!(picture.unwrap().size, WINDOW);
        counted.fetch_add(1, Ordering::Relaxed);
    };
    share.mirror(place, show).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    shown.store(0, Ordering::Relaxed);
    let both = second(&share).await;
    let shown = shown.load(Ordering::Relaxed);
    println!("{shown} of my own in a second");
    assert!((20..=31).contains(&shown), "{shown}");
    assert!(
        alone.main.sent >= 55 && both.main.sent >= 55,
        "{alone:?} {both:?}"
    );
}
