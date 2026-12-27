//! Xovê for Windows. For now, its window says what the app knows, in plain text.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod crash;
mod frame;
mod one;
mod opening;
mod place;
mod video;
mod watch;
mod window;

use one::First;
use slint::{ComponentHandle, Weak};
use std::{
    cell::Cell,
    error::Error,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};
use video::Pass;
use watch::Stage;
use window::Opens;
use xove_core::{
    addresses::Addresses,
    api::Api,
    live::{self, Core},
    now::{Link, Now, Seat},
    status::{self, Video},
};

slint::include_modules!();

/// Also in the terminal that opened it, each time it changes.
fn log(name: &str, line: &str, last: &mut String) {
    if last != line {
        println!("{name}: {}", line.replace('\n', "; "));
        *last = line.to_owned();
    }
}

/// How long closing the window may wait for the goodbye.
const LEAVING: Duration = Duration::from_secs(1);

fn setting(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?.trim().to_owned();
    (!value.is_empty()).then_some(value)
}

fn main() -> Result<(), Box<dyn Error>> {
    watch::end_with_any_error();
    // The hidden copy only goes on after a crash.
    let ended = match watch::whose() {
        Some(watched) => match watch::wait(watched) {
            Some(ended) => Some(ended),
            None => return Ok(()),
        },
        None => None,
    };
    let addresses = Addresses::from_settings(setting)?;
    // Each server's Xovê is a program of its own: two of them can be open side by side.
    let host = addresses.api.host_str().unwrap_or("Xovê");
    let name = addresses
        .api
        .port()
        .map_or(host.to_owned(), |port| format!("{host}:{port}"));
    let folder = setting("LOCALAPPDATA").map(|local| place::folder(Path::new(&local), &name));
    if let (Some(ended), Some(folder)) = (&ended, &folder)
        && let Err(error) = ended.crash.write(&folder.join("crash.txt"))
    {
        eprintln!("The crash wasn't saved: {error}");
    }
    // It's in the file, and that's all.
    if ended.as_ref().is_some_and(|ended| ended.was_closed) {
        return Ok(());
    }
    let only = match one::first(&name) {
        Ok(Some(only)) => Some(only),
        Ok(None) => {
            println!("Xovê is already open: it's in front now.");
            return Ok(());
        }
        // Two windows are better than none.
        Err(error) => {
            eprintln!("Can't tell if Xovê is already open: {error}");
            None
        }
    };
    let place = folder.map(|folder| folder.join("window.json"));
    let how = match &ended {
        None => Opens::AsUsual,
        Some(ended) if ended.was_minimized => Opens::Minimized,
        Some(ended) if ended.was_in_front => Opens::InFront,
        Some(_) => Opens::Behind,
    };
    if ended.as_ref().is_some_and(|ended| ended.again) {
        return crash_screen(only, place, how);
    }
    // After a crash it opens again by itself, and says nothing: it's in the file.
    let restarted = ended.is_some();
    let api = Api::new(&addresses)?;
    if let Some(session) = setting("XOVE_SESSION") {
        api.use_test_session(&session)?;
    }
    if let Err(error) = watch::start(restarted) {
        eprintln!("Nobody watches for a crash: {error}");
    }
    watch::crash_on_purpose(if restarted { Stage::Restarted } else { Stage::First });
    // To the person it's a crash too: the window is gone. The screen's driver can cause it.
    app(&addresses, api, only, place, how).or_else(|error| watch::failed(&*error))
}

/// After a second crash in a row: a window that says so and waits, and nothing else.
fn crash_screen(only: Option<First>, place: Option<PathBuf>, how: Opens) -> Result<(), Box<dyn Error>> {
    window::draw_with_direct3d(how)?;
    let window = AppWindow::new()?;
    window.set_showing(Showing::Crashed);
    let again = Rc::new(Cell::new(false));
    let asked = again.clone();
    window.on_reopen(move || {
        asked.set(true);
        let _ = slint::quit_event_loop();
    });
    watch::crash_on_purpose(Stage::CrashScreen);
    show(&window, only, place, how)?;
    if again.get() {
        watch::reopen()?;
    }
    Ok(())
}

/// The window, until it's closed. From then on, opening Xovê opens a new one.
fn show(
    window: &AppWindow,
    mut only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
) -> Result<(), Box<dyn Error>> {
    window::open(window, place, how)?;
    let shown = window.as_weak();
    if let Some(only) = &mut only {
        only.listen(move || {
            let _ = shown.upgrade_in_event_loop(|window| window::come_forward(&window));
        });
    }
    Ok(slint::run_event_loop()?)
}

fn app(
    addresses: &Addresses,
    api: Api,
    only: Option<First>,
    place: Option<PathBuf>,
    how: Opens,
) -> Result<(), Box<dyn Error>> {
    let (core, following) = live::start(api.clone());

    window::draw_with_direct3d(how)?;
    let window = AppWindow::new()?;
    window.set_api_address(addresses.api.as_str().into());
    window.set_video_status(status::video_line(&Video::NotInRoom).into());
    let asks = core.clone();
    window.on_enter(move || asks.enter());
    let asks = core.clone();
    window.on_accept(move || asks.accept());
    let asks = core.clone();
    window.on_turn_down(move || asks.turn_down());

    let asks = core.clone();
    window.on_try_now(move || asks.try_now());

    let work = tokio::runtime::Runtime::new()?;
    work.spawn(following);
    work.spawn(show_now(core.now(), window.as_weak()));
    let shown = window.as_weak();
    work.spawn(opening::follow(core.now(), move |showing, seconds| {
        let _ = shown.upgrade_in_event_loop(move |window| {
            window.set_seconds(seconds.map_or(-1, |seconds| seconds as i32));
            window.set_showing(showing);
        });
    }));
    let (close, closing) = tokio::sync::watch::channel(false);
    let video = match setting("XOVE_LIVEKIT_TOKEN") {
        Some(token) => {
            window.set_video_address(addresses.livekit.as_str().into());
            let address = addresses.livekit.to_string();
            let mut show = show_video(window.as_weak());
            // Not mine as far as the API knows, so the core isn't told of it.
            let tell = move |video, _| show(video);
            work.spawn(video::stay_connected(
                Pass::Test { address, token },
                closed(closing),
                tell,
            ))
        }
        None => work.spawn(video_with_seat(api, core, closing, window.as_weak())),
    };

    show(&window, only, place, how)?;
    watch::closed();
    // The video server is told we left, instead of finding out by itself.
    let _ = close.send(true);
    let _ = work.block_on(async { tokio::time::timeout(LEAVING, video).await });
    work.shutdown_background();
    Ok(())
}

async fn closed(mut closing: tokio::sync::watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

async fn show_now(mut news: tokio::sync::watch::Receiver<Now>, window: Weak<AppWindow>) {
    let mut last: [String; 5] = Default::default();
    loop {
        let now = news.borrow_and_update().clone();
        let lines = [
            ("API", status::link_line(now.link).to_owned()),
            ("Signed in", status::me_line(&now)),
            ("Seat", status::seat_line(&now)),
            ("Here", status::people_line(&now)),
            ("Live", status::streams_line(&now)),
        ];
        for ((name, line), last) in lines.iter().zip(&mut last) {
            log(name, line, last);
        }
        let _ = window.upgrade_in_event_loop(move |w| {
            let [api, me, seat, people, streams] = lines.map(|(_, line)| line.into());
            w.set_api_status(api);
            w.set_me(me);
            w.set_seat(seat);
            w.set_people(people);
            w.set_streams(streams);
            let offered = matches!(now.seat, Seat::Offered { .. });
            w.set_can_enter(now.link != Link::SignedOut && !now.entered);
            w.set_can_accept(offered);
            w.set_can_turn_down(offered || matches!(now.seat, Seat::Waiting { .. }));
        });
        if news.changed().await.is_err() {
            return;
        }
    }
}

/// In the video room while I have a seat I asked for here; out of it otherwise.
async fn video_with_seat(
    api: Api,
    core: Core,
    closing: tokio::sync::watch::Receiver<bool>,
    window: Weak<AppWindow>,
) {
    let seated = |now: &Now| now.entered && now.seat == Seat::In;
    let mut news = core.now();
    let mut show = show_video(window);
    loop {
        tokio::select! {
            seat = news.wait_for(seated) => if seat.is_err() { return },
            () = closed(closing.clone()) => return,
        }
        let mut until = news.clone();
        let left = async {
            tokio::select! {
                _ = until.wait_for(|now| !seated(now)) => {}
                () = closed(closing.clone()) => {}
            }
        };
        let mut last = Video::Connecting;
        let tell = |video: Video, connection| {
            core.video(connection);
            last = video.clone();
            show(video);
        };
        video::stay_connected(Pass::Seat(api.clone(), core.clone()), left, tell).await;
        if last != Video::TakenOver {
            core.video(None);
            show(Video::NotInRoom);
        }
        // It ended by itself: the core has been told why, and says when it's over.
        tokio::select! {
            gone = news.wait_for(|now| !seated(now)) => if gone.is_err() { return },
            () = closed(closing.clone()) => return,
        }
    }
}

fn show_video(window: Weak<AppWindow>) -> impl FnMut(Video) {
    let mut last = String::new();
    move |video| {
        let line = status::video_line(&video);
        log("Video server", &line, &mut last);
        let _ = window.upgrade_in_event_loop(move |w| w.set_video_status(line.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_backend_testing::{
        ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference,
    };

    fn says(window: &AppWindow, words: &str) -> bool {
        ElementHandle::find_by_accessible_label(window, words)
            .next()
            .is_some()
    }

    #[test]
    fn a_first_try_that_works_never_says_the_connection_was_lost() {
        i_slint_backend_testing::init_no_event_loop();
        // While one screen fades into the other is when it could be seen.
        set_motion_preference(MotionPreference::NoPreference);
        let window = AppWindow::new().unwrap();
        window.show().unwrap();
        mock_elapsed_time(Duration::from_millis(100));
        assert!(says(&window, "Xovê") && !says(&window, "Connection lost"));
        window.set_showing(Showing::App);
        for _ in 0..20 {
            mock_elapsed_time(Duration::from_millis(20));
            assert!(!says(&window, "Connection lost") && !says(&window, "Try now"));
        }
    }

    #[test]
    fn each_reason_has_its_own_words() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        window.show().unwrap();
        for (showing, seconds, words) in [
            (
                Showing::NoConnection,
                8,
                ["Connection lost", "Retrying in 8 s.", "Try now"],
            ),
            (
                Showing::NoConnection,
                -1,
                ["Connection lost", "Connecting", "Try now"],
            ),
            (
                Showing::TooMany,
                3,
                [
                    "Too many open",
                    "Close Xovê on another device. Retrying in 3 s.",
                    "Try now",
                ],
            ),
            (
                Showing::Crashed,
                -1,
                ["Something went wrong", "Xovê closed unexpectedly.", "Reopen Xovê"],
            ),
        ] {
            window.set_seconds(seconds);
            window.set_showing(showing);
            (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
            for words in words {
                assert!(says(&window, words), "{showing:?}: {words}");
            }
        }
    }
}
