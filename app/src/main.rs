//! Xovê for Windows. For now, its window says what the app knows, in plain text.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod frame;
mod one;
mod place;
mod video;
mod window;

use slint::{ComponentHandle, Weak};
use std::{error::Error, path::Path, time::Duration};
use tokio::sync::watch;
use video::Pass;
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
    let addresses = Addresses::from_settings(setting)?;
    // Each server's Xovê is a program of its own: two of them can be open side by side.
    let host = addresses.api.host_str().unwrap_or("Xovê");
    let name = addresses
        .api
        .port()
        .map_or(host.to_owned(), |port| format!("{host}:{port}"));
    let mut only = match one::first(&name) {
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
    let api = Api::new(&addresses)?;
    if let Some(session) = setting("XOVE_SESSION") {
        api.use_test_session(&session)?;
    }
    let (core, following) = live::start(api.clone());

    window::draw_with_direct3d()?;
    let window = AppWindow::new()?;
    window.set_api_address(addresses.api.as_str().into());
    window.set_video_status(status::video_line(&Video::NotInRoom).into());
    let asks = core.clone();
    window.on_enter(move || asks.enter());
    let asks = core.clone();
    window.on_accept(move || asks.accept());
    let asks = core.clone();
    window.on_turn_down(move || asks.turn_down());

    let work = tokio::runtime::Runtime::new()?;
    work.spawn(following);
    work.spawn(show_now(core.now(), window.as_weak()));
    let (close, closing) = watch::channel(false);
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

    let place = setting("LOCALAPPDATA").map(|local| place::file(Path::new(&local), &name));
    window::open(&window, place)?;
    let shown = window.as_weak();
    if let Some(only) = &mut only {
        only.listen(move || {
            let _ = shown.upgrade_in_event_loop(|window| window::come_forward(&window));
        });
    }
    slint::run_event_loop()?;
    // From here on, opening Xovê opens a new one.
    drop(only);
    // The video server is told we left, instead of finding out by itself.
    let _ = close.send(true);
    let _ = work.block_on(async { tokio::time::timeout(LEAVING, video).await });
    work.shutdown_background();
    Ok(())
}

async fn closed(mut closing: watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

async fn show_now(mut news: watch::Receiver<Now>, window: Weak<AppWindow>) {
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
async fn video_with_seat(api: Api, core: Core, closing: watch::Receiver<bool>, window: Weak<AppWindow>) {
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
