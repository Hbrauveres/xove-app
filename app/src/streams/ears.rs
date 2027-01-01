//! This PC's speakers, or the headphones that take their place while a room is heard.
use crate::log;
use livekit::{AudioError, PlatformAudio};
use std::{convert::Infallible, time::Duration};
use tokio::{task::spawn_blocking, time::sleep};
use windows::Win32::{
    Foundation::ERROR_NOT_FOUND,
    Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications, eRender},
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    },
};

use xove_core::log::{Ears as Said, Entry, Why};

const BETWEEN_LOOKS: Duration = Duration::from_secs(1);

/// Where Windows plays a conversation, by its own name for it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Output {
    /// There's nothing to play on.
    Nowhere,
    On(String),
    /// Windows didn't say.
    Unknown,
}

/// What the sound was opened on. WebRTC chooses it once, and stays silent when that one is unplugged.
struct Playing(Output);

impl Playing {
    /// Whether the sound has to be opened again. Never with nothing to play on: WebRTC wouldn't recover from it.
    fn moves_to(&mut self, now: Output) -> bool {
        match now {
            Output::Unknown => false,
            // Its sound has ended, even if the same one comes back.
            Output::Nowhere => {
                self.0 = now;
                false
            }
            Output::On(_) => {
                let moves = self.0 != now;
                self.0 = now;
                moves
            }
        }
    }
}

/// The sound is heard for as long as this is kept.
pub struct Ears {
    open: Option<PlatformAudio>,
    on: Playing,
}

impl Ears {
    /// With nothing to play on, the room is only watched until there is.
    pub async fn open() -> Self {
        let now = output().await;
        let open = match now {
            Output::Nowhere => {
                log::note(Entry::Ears(Said::Nowhere));
                None
            }
            _ => open_after(None, Said::Open).await,
        };
        Self {
            open,
            on: Playing(now),
        }
    }

    /// Goes where Windows' sound goes, until it's dropped.
    pub async fn stay_where_windows_plays(&mut self) -> Infallible {
        loop {
            sleep(BETWEEN_LOOKS).await;
            let now = output().await;
            if now == Output::Nowhere && self.on.0 != now {
                log::note(Entry::Ears(Said::Nowhere));
            }
            if self.on.moves_to(now) {
                self.open = open_after(self.open.take(), Said::Moved).await;
            }
        }
    }
}

/// Only when it plays again does WebRTC ask Windows which one to play on. My microphone may be open meanwhile, with the
/// same WebRTC, and stays as it is.
async fn open_after(last: Option<PlatformAudio>, said: Said) -> Option<PlatformAudio> {
    let opening = spawn_blocking(move || {
        let open = last.map_or_else(PlatformAudio::new, Ok)?;
        open.play_again();
        Ok::<_, AudioError>(open)
    });
    let made = opening.await.ok()?;
    log::note(Entry::Ears(match &made {
        Ok(_) => said,
        Err(error) => Said::NotOpen(Why::of(&error.to_string())),
    }));
    made.inspect_err(|error| eprintln!("The sound didn't open: {error}"))
        .ok()
}

async fn output() -> Output {
    spawn_blocking(chosen_by_windows).await.unwrap_or(Output::Unknown)
}

/// Only asks for its name: nothing is opened.
fn chosen_by_windows() -> Output {
    // SAFETY: no pointer is given.
    let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let named = name_of_the_output();
    if started.is_ok() {
        // SAFETY: it ends the start above, on the same thread, and what was made in between is gone.
        unsafe { CoUninitialize() };
    }
    match named {
        Ok(name) => Output::On(name),
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Output::Nowhere,
        Err(_) => Output::Unknown,
    }
}

fn name_of_the_output() -> windows::core::Result<String> {
    // SAFETY: COM is started on this thread by whoever calls this. The name is Windows' own, ends in a zero, and is
    // freed once, after it's copied.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        // The one WebRTC opens.
        let name = all.GetDefaultAudioEndpoint(eRender, eCommunications)?.GetId()?;
        let copied = String::from_utf16_lossy(name.as_wide());
        CoTaskMemFree(Some(name.as_ptr().cast()));
        Ok(copied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_opened_again_only_when_theres_another_place_for_it() {
        let on = |name: &str| Output::On(name.into());
        let mut playing = Playing(on("speakers"));
        for (now, moves, why) in [
            (on("speakers"), false, "nothing changed"),
            (on("headphones"), true, "plugged in"),
            (Output::Unknown, false, "Windows didn't say"),
            (on("headphones"), false, "and nothing had changed"),
            (on("speakers"), true, "unplugged"),
            (Output::Nowhere, false, "nothing to play on"),
            (Output::Unknown, false, "still nothing known"),
            (
                on("speakers"),
                true,
                "the same one came back, and its sound had ended",
            ),
        ] {
            assert_eq!(playing.moves_to(now), moves, "{why}");
        }
        let mut late = Playing(Output::Nowhere);
        assert!(late.moves_to(on("headphones")), "the first there is");
    }
}
