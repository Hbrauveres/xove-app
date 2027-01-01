//! What needs a real graphics card, a desk to put a window on, or a video server, isn't run by `./run test`:
//! `./run test-share` does. Everything captured here is a window of the test's own.
mod camera;
mod desk;
mod room;
mod sound;

use crate::{
    capture::Capture,
    card::{Card, For, Scaler},
    encode::{self, Frame},
    sources::{Chosen, Photographer, ScreenId, Source, WindowId, icon, screen_name, screens, windows},
    testing::{
        decode::Decoder,
        looking,
        window::{CORNERS, TestWindow},
    },
};
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    Win32::Graphics::{
        Direct3D::D3D_FEATURE_LEVEL_11_0,
        Direct3D11::D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        Direct3D11on12::D3D11On12CreateDevice,
        Direct3D12::*,
        Dxgi::{Common::DXGI_FORMAT_NV12, IDXGIDevice},
    },
    core::Interface,
};
use xove_core::sharing::{Copy, Listed, Mode, Way};

const WINDOW: (u32, u32) = (480, 270);

fn wait(what: &str, mut until: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !until() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn copy(width: u32, height: u32, fps: u32, limit: u32) -> Copy {
    Copy {
        width,
        height,
        fps,
        limit,
        mode: Mode::Smooth,
    }
}

/// Encodes a window for a while, and gives back every frame with how long it took.
fn encoded(way: Way, copy: Copy, size: (u32, u32), pictures: u32) -> Vec<(Frame, Duration)> {
    let window = TestWindow::open(size.0 as i32, size.1 as i32);
    let card = Arc::new(Card::open().unwrap());
    let capture = Capture::start(card.clone(), window.source()).unwrap();
    wait("a picture", || capture.count() > 0);
    let onto: Vec<_> = (0..8)
        .map(|_| {
            card.texture((copy.width, copy.height), DXGI_FORMAT_NV12, For::Encoding)
                .unwrap()
        })
        .collect();
    let scaler = Scaler::new(&card, size, (copy.width, copy.height), true).unwrap();
    let mut encoder = encode::open(way, &card, copy).unwrap();
    let (begin, mut frames, mut given) = (Instant::now(), Vec::new(), 0);
    let end = begin + Duration::from_secs(15);
    while frames.len() < pictures as usize {
        assert!(
            Instant::now() < end,
            "only {} of {given} frames came",
            frames.len()
        );
        while let Some(frame) = encoder.take().unwrap() {
            let took = begin
                .elapsed()
                .saturating_sub(Duration::from_micros(frame.time_us as u64));
            frames.push((frame, took));
        }
        let due = begin.elapsed() >= Duration::from_secs(1) / copy.fps * given;
        if given < pictures + 4 && due && encoder.ready().unwrap() {
            let to = &onto[given as usize % onto.len()];
            scaler
                .draw(&capture.picture().as_ref().unwrap().texture, to)
                .unwrap();
            // In the middle someone arrives, and asks for a whole one.
            let whole = given == 0 || given == pictures / 2;
            if encoder
                .send(to, begin.elapsed().as_micros() as i64, whole)
                .unwrap()
            {
                given += 1;
            }
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    frames
}

/// Encodes with one way and reads it back: the window's own pictures, in their colours, whole when asked for.
fn plays_back(way: Way, copy: Copy, size: (u32, u32)) {
    let pictures = 90;
    let frames = encoded(way, copy, size, pictures);
    assert!(frames[0].0.whole, "the first can't be seen alone");
    let whole: Vec<_> = (0..frames.len()).filter(|i| frames[*i].0.whole).collect();
    assert!(
        whole.iter().any(|i| i.abs_diff(pictures as usize / 2) <= 1),
        "none was whole when asked: {whole:?}"
    );

    // From the start, and again as someone who came in the middle.
    let middle = *whole.last().unwrap();
    for (from, least) in [(0, 60), (middle, 25)] {
        let mut decoder = Decoder::open();
        let seen: Vec<_> = frames[from..]
            .iter()
            .flat_map(|(frame, _)| decoder.decode(&frame.bytes, frame.time_us, copy.height as usize))
            .collect();
        assert!(
            seen.len() + 4 >= frames.len() - from,
            "{} of {}",
            seen.len(),
            frames.len() - from
        );
        for one in &seen {
            one.shows(size);
        }
        let numbers: Vec<_> = seen.iter().map(|one| one.number(size)).collect();
        assert!(numbers.is_sorted(), "out of order: {numbers:?}");
        let different = numbers.iter().collect::<BTreeSet<_>>().len();
        assert!(
            different >= least * copy.fps as usize / 60,
            "only {different} different ones"
        );
    }
    let mut took: Vec<_> = frames.iter().map(|(_, took)| took.as_secs_f32() * 1e3).collect();
    took.sort_by(f32::total_cmp);
    println!(
        "{} {}x{} at {}: half in {:.1} ms, all but 5% in {:.1} ms, {:.1} Mbit/s",
        way.name(),
        copy.width,
        copy.height,
        copy.fps,
        took[took.len() / 2],
        took[took.len() * 19 / 20],
        frames.iter().map(|(frame, _)| frame.bytes.len()).sum::<usize>() as f64 * 8e-6 * f64::from(copy.fps)
            / frames.len() as f64
    );
}

#[test]
#[ignore = "needs an AMD card"]
fn amds_interface_plays_back() {
    plays_back(Way::Amd, copy(1920, 1080, 60, 12_000_000), WINDOW);
    plays_back(Way::Amd, copy(1280, 720, 30, 3_500_000), (300, 300));
}

#[test]
#[ignore = "needs a graphics card"]
fn windows_interface_plays_back() {
    plays_back(Way::Windows, copy(1920, 1080, 60, 12_000_000), WINDOW);
    plays_back(Way::Windows, copy(1280, 720, 30, 3_500_000), (300, 300));
}

#[test]
#[ignore = "needs a graphics card"]
fn the_processor_plays_back() {
    plays_back(Way::Processor, copy(1280, 720, 30, 3_500_000), WINDOW);
}

#[test]
#[ignore = "needs a graphics card and a desk"]
fn a_window_is_followed_while_it_changes_size_and_until_it_closes() {
    let mut window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let card = Arc::new(Card::open().unwrap());
    let capture = Capture::start(card, window.source()).unwrap();
    let size = || capture.picture().as_ref().map(|picture| picture.size);
    wait("the first picture", || size() == Some(WINDOW));
    for (width, height) in [(300, 400), (640, 200), (480, 270)] {
        window.resize(width, height);
        wait("the new size", || size() == Some((width as u32, height as u32)));
    }
    // Still, it says nothing: what's sent again is up to the pace.
    window.stay_still(true);
    std::thread::sleep(Duration::from_millis(200));
    let count = capture.count();
    std::thread::sleep(Duration::from_millis(300));
    assert!(capture.count() - count <= 1);
    assert!(!capture.gone(false).0);
    // Hidden for a moment is nothing. For longer, it's closed as far as anyone can see.
    let settle = || std::thread::sleep(Duration::from_millis(200));
    window.hide(true);
    settle();
    assert!(!capture.gone(false).0 && !capture.gone(false).0);
    window.hide(false);
    settle();
    assert!(!capture.gone(false).0);
    window.hide(true);
    settle();
    assert_eq!(
        [
            capture.gone(false).0,
            capture.gone(false).0,
            capture.gone(false).0
        ],
        [false, false, true]
    );
    window.hide(false);
    settle();
    assert!(!capture.gone(false).0);
    window.close();
    wait("it's gone", || capture.gone(false).0);
}

#[test]
#[ignore = "needs a graphics card and a desk"]
fn a_small_picture_of_a_window_has_its_colours_and_shape() {
    let window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let small = Photographer::new(&looking())
        .unwrap()
        .picture(window.source(), (320, 180))
        .unwrap();
    assert_eq!((small.width, small.height), (320, 180));
    assert_eq!(small.points.len(), 320 * 180 * 4);
    for (i, colour) in CORNERS.into_iter().enumerate() {
        let (x, y) = (80 + i % 2 * 160, 30 + i / 2 * 120);
        let at = (y * 320 + x) * 4;
        let seen = &small.points[at..at + 4];
        let far = seen
            .iter()
            .zip(colour)
            .map(|(one, other)| one.abs_diff(other))
            .max();
        assert!(far <= Some(6), "{seen:?} and not {colour:?}");
        assert_eq!(seen[3], 255);
    }
}

#[test]
fn a_screen_is_found_by_its_name() {
    // A PC with no monitor of its own may have a screen that says nothing.
    let known = |id| Some((id, screen_name(id)?));
    let all = screens().into_iter().filter_map(|screen| known(screen.id));
    let (all, names): (Vec<_>, Vec<_>) = all.unzip();
    assert_eq!(
        names.iter().collect::<BTreeSet<_>>().len(),
        all.len(),
        "{names:?}"
    );
    for id in all {
        // The monitor itself, and not the place it has among the others.
        assert!(!screen_name(id).unwrap().contains(r"\\.\DISPLAY"), "{names:?}");
        let chosen = Chosen::new(Source::Screen(id));
        assert_eq!(
            (chosen.now(), chosen.listed()),
            (Some(Source::Screen(id)), Listed::There)
        );
    }
    // One that can't be told from others is never another one.
    let gone = Chosen::new(Source::Screen(ScreenId(1)));
    assert_eq!((gone.now(), gone.listed()), (None, Listed::Missing));
}

#[test]
fn a_screen_whose_number_is_another_ones_now_is_never_that_one() {
    let known = |id| Some((id, screen_name(id)?));
    let Some((other, name)) = screens().into_iter().find_map(|screen| known(screen.id)) else {
        return;
    };
    // The number is a real screen's, and it was given to it after this one was chosen.
    let unplugged = Chosen::called(Source::Screen(other), "a monitor that isn't here");
    assert_eq!((unplugged.now(), unplugged.listed()), (None, Listed::Missing));
    let moved = Chosen::called(Source::Screen(ScreenId(1)), &name);
    assert_eq!(
        (moved.now(), moved.listed()),
        (Some(Source::Screen(other)), Listed::Renumbered)
    );
}

/// In a program of its own, by itself: all of a program's Direct3D 12 is one device, and these take it away.
fn alone_in(name: &str, test: impl FnOnce()) {
    const HERE: &str = "XOVE_TEST_ALONE";
    if std::env::var(HERE).is_ok() {
        return test();
    }
    // This very test, started again by itself: nothing is trusted because of its path.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let ended = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--include-ignored", "--nocapture"])
        .env(HERE, "1")
        .output()
        .unwrap();
    print!("{}", String::from_utf8_lossy(&ended.stdout));
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(ended.status.success(), "{}: {said}", ended.status);
}

/// A card of this program's own that can be taken from it, as Windows does when it resets one. The real one stays as it is.
fn card_to_lose() -> (Card, ID3D12Device5) {
    let real = Card::open().unwrap();
    // SAFETY: plain calls, whose answers are checked, on what lives through each.
    unsafe {
        let adapter = real.device.cast::<IDXGIDevice>().unwrap().GetAdapter().unwrap();
        let mut under = None::<ID3D12Device5>;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut under).unwrap();
        let under = under.unwrap();
        let queue: ID3D12CommandQueue = under
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
            .unwrap();
        let (mut device, mut context) = (None, None);
        let bgra = D3D11_CREATE_DEVICE_BGRA_SUPPORT.0;
        let queues = [Some(queue.cast().unwrap())];
        D3D11On12CreateDevice(
            &under,
            bgra,
            None,
            Some(&queues),
            0,
            Some(&mut device),
            Some(&mut context),
            None,
        )
        .unwrap();
        let card = Card {
            device: device.unwrap(),
            context: context.unwrap(),
            ..real
        };
        (card, under)
    }
}

#[test]
fn a_card_that_windows_took_away_is_known() {
    alone_in("tests::a_card_that_windows_took_away_is_known", || {
        if Card::open().is_err() {
            println!("no graphics card here");
            return;
        }
        let (card, under) = card_to_lose();
        assert_eq!(card.lost(), None);
        // SAFETY: only this test's own device goes.
        unsafe { under.RemoveDevice() };
        assert!(card.lost().is_some());
        assert_eq!(Card::open().unwrap().lost(), None, "another one is there at once");
    });
}

#[test]
fn what_is_not_there_is_an_error() {
    let gone = Source::Window(crate::sources::WindowId(0x7fff_fff0));
    if let Ok(card) = Card::open() {
        assert!(Capture::start(Arc::new(card), gone).is_err());
    }
}

#[test]
fn the_list_never_has_our_own_windows() {
    let own = std::process::id();
    let list = windows(None);
    assert!(list.iter().all(|window| window.id.process() != Some(own)));
    assert!(
        list.iter()
            .all(|window| !window.title.trim().is_empty() && !window.program.is_empty())
    );
    let sizes = screens().into_iter().map(|screen| screen.size);
    assert!(sizes.into_iter().all(|(width, height)| width > 0 && height > 0));
}

#[test]
#[ignore = "needs a desk"]
fn a_window_has_an_icon_or_none() {
    let mut window = TestWindow::open(WINDOW.0 as i32, WINDOW.1 as i32);
    let icon_of = |window: &TestWindow| icon(window.id);
    let seen = icon_of(&window).expect("Windows' own for programs, which the test window asks for");
    assert_eq!(seen.points.len() as u32, seen.width * seen.height * 4);
    let (clear, solid) = (
        seen.points.chunks(4).any(|p| p[3] == 0),
        seen.points.chunks(4).any(|p| p[3] == 255),
    );
    assert!(clear && solid, "it has a shape");
    window.close();
    assert_eq!(icon_of(&window), None);
}

/// What the other program is told to open, and what it opened.
const OTHERS: &str = "XOVE_TEST_OTHERS";

/// Not a test: it's the other program of the one below, with windows of its own until its input ends. Each line closes
/// one of them.
#[test]
#[ignore = "it's the other program of the next one"]
fn other_program() {
    let Ok(titles) = std::env::var(OTHERS) else { return };
    let mut windows: Vec<_> = titles
        .split('|')
        .map(|title| {
            let window = TestWindow::open_as(160, 90, title, true);
            window.stay_still(true);
            Some(window)
        })
        .collect();
    for line in std::io::stdin().lines() {
        let at: usize = line.unwrap().trim().parse().unwrap();
        windows[at].take().unwrap().close();
    }
    windows.iter_mut().flatten().for_each(TestWindow::close);
}

#[test]
#[ignore = "needs a graphics card and a desk"]
fn many_windows_of_another_program_are_listed_as_they_come_and_go() {
    const MANY: usize = 30;
    let long = "A name that goes on and on ".repeat(12).trim().to_owned();
    let mut titles: Vec<_> = (0..MANY).map(|at| format!("Xovê's test {at}")).collect();
    titles[1].clone_from(&long);
    // This very test, started again by itself: nothing is trusted because of its path.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let mut other = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "tests::other_program", "--ignored"])
        .env(OTHERS, titles.join("|"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let process = other.id();
    // Only its own: nothing else on this PC is looked at.
    let its = |even: Option<WindowId>| {
        let mut all = windows(even);
        all.retain(|window| window.id.process() == Some(process));
        all
    };
    wait("all of them", || its(None).len() == MANY);
    let begin = Instant::now();
    let all = its(None);
    println!("listed in {:?}", begin.elapsed());
    let named = |title: &str| all.iter().find(|one| one.title == title).map(|one| one.id);
    let (first, longest) = (named(&titles[0]).unwrap(), named(&long).expect("its whole name"));
    assert_eq!(Some(all[0].id), named(&titles[MANY - 1]), "the one on top first");

    let photographer = Photographer::new(&looking()).unwrap();
    let most = (480, 270);
    let begin = Instant::now();
    for window in &all {
        let small = photographer.picture(Source::Window(window.id), most).unwrap();
        assert_eq!(small.points.len() as u32, small.width * small.height * 4);
    }
    println!("{MANY} pictures in {:?}", begin.elapsed());

    let there = |id: WindowId, even: Option<WindowId>| its(even).iter().any(|one| one.id == id);
    TestWindow::minimise(first, true);
    wait("it isn't offered", || !there(first, None));
    assert!(there(first, Some(first)), "unless it's the one that's shared");
    let begin = Instant::now();
    let picture = photographer.picture(Source::Window(first), most);
    println!("minimised: a picture {}, {:?}", picture.is_ok(), begin.elapsed());
    assert!(begin.elapsed() < Duration::from_secs(2));
    TestWindow::minimise(first, false);
    wait("it's offered again", || there(first, None));

    let mut input = other.stdin.take().unwrap();
    writeln!(input, "1").unwrap();
    wait("it's gone", || !there(longest, Some(longest)));
    assert!(photographer.picture(Source::Window(longest), most).is_err());
    assert_eq!(its(None).len(), MANY - 1);
    drop(input);
    wait("it ended", || other.try_wait().unwrap().is_some());
}
