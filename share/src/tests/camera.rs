//! A camera that was made up, from its light going on to a friend who sees it. No real one is opened.
use super::wait;
use crate::{
    CameraId, Share, Source,
    camera::{Allowed, Cameras, Else, Eye},
    capture::Capture,
    card::{Card, For},
    send::lock,
    testing::{
        camera::{MadeUp, SEEN},
        friend::{join, next},
        pressed,
        window::{CORNERS, TestWindow},
    },
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use xove_core::{
    camera::{CAMERA, NoCamera},
    room::Kind,
    sharing::{Choice, Ended, Limits, MAIN, Offer},
};

const FIRST: Source = Source::Camera(CameraId(1));

fn allowed(id: u64) -> Allowed {
    Allowed::by(&pressed(Source::Camera(CameraId(id)))).unwrap()
}

fn open(cameras: &Arc<MadeUp>, id: u64, or: Else) -> Result<Arc<Eye>, NoCamera> {
    Eye::open(allowed(id), cameras.clone(), or, || true)
}

#[test]
fn only_a_press_for_a_camera_opens_one_and_letting_go_of_it_closes_it() {
    let screen = Source::Screen(crate::ScreenId(1));
    assert!(Allowed::by(&pressed(screen)).is_none());
    let cameras = MadeUp::with(&["Desk", "Door"]);
    assert_eq!(cameras.list().unwrap().len(), 2);
    assert_eq!((cameras.opened(), cameras.on()), (0, 0), "a list opens none");
    let eye = open(&cameras, 2, Else::First).unwrap();
    assert_eq!((eye.id(), cameras.on()), (CameraId(2), 1));
    drop(eye);
    assert_eq!(cameras.on(), 0, "at once");
}

#[test]
fn one_from_another_time_gives_its_place_and_one_chosen_now_doesnt() {
    let cameras = MadeUp::with(&["Desk"]);
    assert_eq!(open(&cameras, 9, Else::First).unwrap().id(), CameraId(1));
    assert_eq!(open(&cameras, 9, Else::No).err(), Some(NoCamera::None));
    cameras.has(&[]);
    assert_eq!(open(&cameras, 1, Else::First).err(), Some(NoCamera::None));
    assert_eq!(cameras.on(), 0);
}

#[test]
fn one_that_says_no_is_closed_soon_and_the_next_press_tries_again() {
    let cameras = MadeUp::with(&["Desk"]);
    for why in [NoCamera::Taken, NoCamera::Blocked] {
        *lock(&cameras.refuses) = Some(why.clone());
        let began = Instant::now();
        assert_eq!(open(&cameras, 1, Else::First).err(), Some(why));
        assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert_eq!(cameras.on(), 0, "nothing stays open");
    }
    *lock(&cameras.refuses) = None;
    let eye = open(&cameras, 1, Else::First).unwrap();
    assert_eq!((cameras.on(), eye.over()), (1, None));
}

#[test]
fn one_that_gives_nothing_is_closed_when_its_no_longer_wanted() {
    let cameras = MadeUp::with(&["Desk"]);
    *lock(&cameras.silent) = true;
    let its = cameras.clone();
    // As when the person leaves the room while it starts.
    let opened = Eye::open(allowed(1), cameras.clone(), Else::First, || its.on() == 0);
    assert!(matches!(opened.err(), Some(NoCamera::Failed(_))));
    assert_eq!(cameras.on(), 0);
}

#[test]
fn one_thats_pulled_out_says_so() {
    let cameras = MadeUp::with(&["Desk"]);
    let eye = open(&cameras, 1, Else::First).unwrap();
    *lock(&cameras.breaks) = Some(NoCamera::Gone);
    wait("it's over", || eye.over() == Some(NoCamera::Gone));
    wait("its light is off", || cameras.on() == 0);
}

/// On whatever draws here, with a card or without one.
#[test]
fn its_pictures_are_on_the_card_in_their_colours_and_outlive_it() {
    let Ok(card) = Card::open() else {
        println!("nothing draws here");
        return;
    };
    let cameras = MadeUp::with(&["Desk"]);
    let eye = open(&cameras, 1, Else::First).unwrap();
    let first = Capture::of_camera(Arc::new(card), eye.clone()).unwrap();
    assert!(first.count() > 0, "the one there was comes along");
    assert_eq!(first.source(), FIRST);
    // The card goes, and another one takes its place: the camera stays on.
    let second = Capture::of_camera(Arc::new(Card::open().unwrap()), eye).unwrap();
    drop(first);
    let count = second.count();
    wait("the next ones", || second.count() > count + 2);
    assert_eq!(cameras.opened(), 1);
    let card = second.card();
    let picture = second.picture();
    let picture = picture.as_ref().unwrap();
    assert_eq!(picture.size, SEEN);
    let through = card
        .texture(SEEN, DXGI_FORMAT_B8G8R8A8_UNORM, For::Reading)
        .unwrap();
    let (width, height) = (SEEN.0 as usize, SEEN.1 as usize);
    card.read(&picture.texture, &through, height, |bytes, pitch| {
        for (at, [red, green, blue]) in CORNERS.into_iter().enumerate() {
            let (x, y) = (at % 2 * (width - 1), at / 2 * (height - 1));
            assert_eq!(bytes[y * pitch + x * 4..][..4], [blue, green, red, 255], "{at}");
        }
    })
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card and a video server"]
async fn a_camera_reaches_who_watches_and_can_become_another_one() {
    let cameras = MadeUp::with(&["Desk", "Door"]);
    let (me, mut friend) = (join("ME", "J").await, join("FRIEND", "J").await);
    let limits = Offer::usual(Kind::Camera).limits;
    let camera = Share::film(&pressed(FIRST), cameras.clone(), Else::First, limits)
        .await
        .unwrap();
    camera.publish(&me.room).await.unwrap();
    let sent = me.room.local_participant().track_publications();
    let ones: Vec<_> = sent.values().filter(|one| one.name() == CAMERA).collect();
    assert_eq!(ones.len(), 1);
    // What the web app looks for.
    assert_eq!(ones[0].source(), livekit::track::TrackSource::Camera);

    let mut video = friend.watch(CAMERA).await;
    let seen = next(&mut video).await;
    assert_eq!((seen.width, seen.height), (1280, 720));
    seen.shows(SEEN);
    camera.report();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let report = camera.report();
    println!("{}", report.line());
    assert_eq!(report.kind, Kind::Camera);
    assert!((20..=31).contains(&report.main.sent), "{report:?}");
    assert!(report.main.bits < 5_000_000, "{report:?}");

    // Another one, in the same track. One that isn't there changes nothing.
    assert!(camera.show(&pressed(Source::Camera(CameraId(9)))).await.is_err());
    assert_eq!((camera.source(), cameras.on()), (FIRST, 1));
    let door = Source::Camera(CameraId(2));
    camera.show(&pressed(door)).await.unwrap();
    assert_eq!((camera.source(), cameras.on()), (door, 1), "the first is off");
    next(&mut video).await.shows(SEEN);
    let screen = Source::Screen(crate::ScreenId(1));
    assert!(camera.show(&pressed(screen)).await.is_err());

    camera.close();
    assert_eq!(cameras.on(), 0, "at once");
    camera.unpublish(&me.room).await;
    assert!(me.room.local_participant().track_publications().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card, a desk and a video server"]
async fn a_camera_ends_and_the_screen_beside_it_goes_on() {
    let window = TestWindow::open(480, 270);
    let cameras = MadeUp::with(&["Desk"]);
    let (me, mut friend) = (join("ME", "K").await, join("FRIEND", "K").await);
    let limits = Offer::usual(Kind::Camera).limits;
    let camera = Share::film(&pressed(FIRST), cameras.clone(), Else::First, limits)
        .await
        .unwrap();
    let screen = Share::start(&pressed(window.source()), Choice::default(), Limits::default())
        .await
        .unwrap();
    let on = camera.publish(&me.room).await.unwrap();
    let shown = screen.publish(&me.room).await.unwrap();
    assert_ne!(on.track, shown.track);
    next(&mut friend.watch(CAMERA).await).await.shows(SEEN);
    camera.close();
    assert_eq!(cameras.on(), 0, "at once");
    camera.unpublish(&me.room).await;
    let mut large = friend.watch(MAIN).await;
    next(&mut large).await.shows((480, 270));
    let names = || {
        let sent = me.room.local_participant().track_publications();
        sent.into_values().map(|one| one.name()).collect::<Vec<_>>()
    };
    assert!(!names().contains(&CAMERA.to_owned()) && names().contains(&MAIN.to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics card"]
async fn a_camera_that_goes_ends_its_share_and_says_why() {
    let cameras = MadeUp::with(&["Desk"]);
    let share = Share::film(&pressed(FIRST), cameras.clone(), Else::First, Limits::default())
        .await
        .unwrap();
    *lock(&cameras.breaks) = Some(NoCamera::Taken);
    let end = Instant::now() + Duration::from_secs(5);
    while share.report().ended.is_none() {
        assert!(Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(share.report().ended, Some(Ended::Camera(NoCamera::Taken)));
    drop(share);
    assert_eq!(cameras.on(), 0);
}

/// The real one, for whoever is at the PC to run: its light goes on for three seconds, and off. No picture is kept.
#[test]
#[ignore = "opens this PC's own camera: only by hand, with XOVE_TEST_REAL_CAMERA=yes"]
fn the_real_camera_opens_gives_pictures_and_closes() {
    // `./run test-share` runs every other one that's ignored.
    if std::env::var("XOVE_TEST_REAL_CAMERA").as_deref() != Ok("yes") {
        println!("not asked for");
        return;
    }
    let cameras = Arc::new(crate::WindowsCameras);
    let all = cameras.list().unwrap();
    println!("{} there", all.len());
    let began = Instant::now();
    let eye = Eye::open(allowed(0), cameras, Else::First, || true).unwrap();
    println!("its first picture came after {:?}", began.elapsed());
    let capture = Capture::of_camera(Arc::new(Card::open().unwrap()), eye.clone()).unwrap();
    let before = capture.count();
    std::thread::sleep(Duration::from_secs(3));
    let size = capture.picture().as_ref().map(|picture| picture.size);
    println!("{} pictures in 3 s, {size:?}", capture.count() - before);
    assert!(capture.count() - before > 20 && eye.over().is_none());
    let began = Instant::now();
    eye.close();
    println!("closed in {:?}: is its light off?", began.elapsed());
}
