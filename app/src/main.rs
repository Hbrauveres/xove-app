//! Xovê for Windows. For now, a window that says which services it reaches.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod video;

use slint::ComponentHandle;
use std::{error::Error, time::Duration};
use xove_core::{addresses::Addresses, api::Api, status};

slint::include_modules!();

/// Also in the terminal that opened it, each time it changes.
fn log(name: &str, line: &str, last: &mut String) {
    if last != line {
        println!("{name}: {line}");
        *last = line.to_owned();
    }
}

const BETWEEN_CHECKS: Duration = Duration::from_secs(5);
/// How long closing the window may wait for the goodbye.
const LEAVING: Duration = Duration::from_secs(1);

fn main() -> Result<(), Box<dyn Error>> {
    let addresses = Addresses::from_settings(|name| std::env::var(name).ok())?;
    let token = std::env::var("XOVE_LIVEKIT_TOKEN")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let api = Api::new(&addresses)?;

    let window = FirstWindow::new()?;
    window.set_api_address(addresses.api.as_str().into());
    window.set_api_status(status::api_line(None).into());
    window.set_video_address(addresses.livekit.as_str().into());

    let work = tokio::runtime::Runtime::new()?;
    let show = window.as_weak();
    work.spawn(async move {
        let mut last = String::new();
        loop {
            let line = status::api_line(Some(api.health().await));
            log("API", line, &mut last);
            let _ = show.upgrade_in_event_loop(move |w| w.set_api_status(line.into()));
            tokio::time::sleep(BETWEEN_CHECKS).await;
        }
    });
    let show = window.as_weak();
    let (close, closing) = tokio::sync::oneshot::channel::<()>();
    let closing = async { closing.await.unwrap_or(()) };
    let mut last = String::new();
    let video = work.spawn(video::stay_connected(
        addresses.livekit.to_string(),
        token,
        closing,
        move |video| {
            let line = status::video_line(&video);
            log("Video server", &line, &mut last);
            let _ = show.upgrade_in_event_loop(move |w| w.set_video_status(line.into()));
        },
    ));

    window.run()?;
    // The video server is told we left, instead of finding out by itself.
    drop(close);
    let _ = work.block_on(async { tokio::time::timeout(LEAVING, video).await });
    work.shutdown_background();
    Ok(())
}
