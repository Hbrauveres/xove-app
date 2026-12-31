//! My microphone, from the window: its button, and which one it is. The rest is in `speaker.rs`.
use super::{
    Joined,
    log::Log,
    speaker::{Ask, NONE_THERE, Say, Speaker, Stand, ThisPc},
};
use crate::{AppWindow, Entry, EntryKind, MicStand, Voice, place};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Global, ModelRc, VecModel};
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, sync::Arc};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    now::Now,
    press::{Gate, Stay},
    voice::{Sending, Speaks, Voices},
};
use xove_design::ToastLine;
use xove_share::{Listed, microphones};

/// Which one I use, on this PC.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// By Windows' name for it. None: the one Windows has for conversations.
    microphone: Option<String>,
}

/// What it follows.
#[derive(Clone)]
pub struct Follows {
    pub news: watch::Receiver<Now>,
    pub joined: watch::Receiver<Option<Joined>>,
    pub sending: watch::Receiver<Sending>,
}

struct Desk {
    /// Only for what `listen` hears pressed.
    gate: Rc<Gate>,
    /// The stay in a room that the button shows.
    shown: RefCell<Stay>,
    asks: mpsc::UnboundedSender<Ask>,
    file: Option<PathBuf>,
}

pub fn connect(
    window: &AppWindow,
    work: &Handle,
    follows: Follows,
    gate: Rc<Gate>,
    toasts: &ToastLine,
    folder: Option<&PathBuf>,
) {
    let (asks, asked) = mpsc::unbounded_channel();
    let (stand, stands) = watch::channel(Stand::default());
    let (say, said) = mpsc::unbounded_channel();
    let Follows {
        news,
        joined,
        sending,
    } = follows.clone();
    work.spawn(
        Speaker {
            way: Arc::new(ThisPc),
            news,
            joined,
            sending,
            asks: asked,
            stand,
            say,
            log: Log::new(folder.map(|folder| folder.join("sharing.txt"))),
            later: None,
        }
        .run(),
    );
    let desk = Rc::new(Desk {
        gate,
        shown: RefCell::default(),
        asks,
        file: folder.map(|folder| folder.join("voice.json")),
    });
    desk.listen(window, work, toasts);
    let showing = desk.show(window, follows, stands);
    slint::spawn_local(showing).expect("the window's thread is this one");
    slint::spawn_local(say_all(said, toasts.clone())).expect("the window's thread is this one");
}

async fn say_all(mut said: mpsc::UnboundedReceiver<Say>, toasts: ToastLine) {
    while let Some(say) = said.recv().await {
        match say {
            Say::Note(words) => toasts.note(words),
            Say::Bad(words) => toasts.bad(words),
        }
    }
}

/// Why the microphone can't be turned on now, or nothing.
fn why_not(now: &Now, sending: Sending, is_joined: bool) -> &'static str {
    let room = Voices::of(now).why_not(sending);
    room.unwrap_or(if is_joined {
        ""
    } else {
        "Waiting for the room's video"
    })
}

impl Desk {
    fn listen(self: &Rc<Self>, window: &AppWindow, work: &Handle, toasts: &ToastLine) {
        let voice = Voice::get(window);
        let desk = self.clone();
        voice.on_speak(move |on| {
            if on {
                desk.turn_on()
            } else {
                drop(desk.asks.send(Ask::Off))
            }
        });
        let (desk, here) = (self.clone(), window.as_weak());
        voice.on_use_microphone(move |id| {
            desk.keep(&id);
            // One that's off stays off.
            if here
                .upgrade()
                .is_some_and(|window| Voice::get(&window).get_mic() != MicStand::Off)
            {
                desk.turn_on();
            }
        });
        let (desk, here, work, toasts) = (self.clone(), window.as_weak(), work.clone(), toasts.clone());
        voice.on_list_microphones(move || {
            let (chosen, here, toasts) = (desk.kept().microphone, here.clone(), toasts.clone());
            let listing = work.spawn_blocking(move || microphones(chosen.as_deref()));
            let listed = async move {
                let (all, now) = listing.await.unwrap_or_default();
                if let Some(window) = here.upgrade() {
                    list(&window, &all, now.as_deref(), &toasts);
                }
            };
            slint::spawn_local(listed).expect("the window's thread is this one");
        });
    }

    fn turn_on(&self) {
        let speaks = Speaks {
            microphone: self.kept().microphone,
        };
        let _ = self
            .asks
            .send(Ask::On(self.gate.press(speaks, &self.shown.borrow())));
    }

    /// The button says how it is now, and why not.
    fn show(
        self: &Rc<Self>,
        window: &AppWindow,
        mut follows: Follows,
        mut stands: watch::Receiver<Stand>,
    ) -> impl Future<Output = ()> + 'static {
        let (desk, here) = (self.clone(), window.as_weak());
        async move {
            loop {
                {
                    let Some(window) = here.upgrade() else { return };
                    let voice = Voice::get(&window);
                    let now = follows.news.borrow_and_update();
                    *desk.shown.borrow_mut() = now.stay.clone();
                    let sending = *follows.sending.borrow_and_update();
                    let is_joined = follows.joined.borrow_and_update().is_some();
                    voice.set_why_not(why_not(&now, sending, is_joined).into());
                    voice.set_mic(match *stands.borrow_and_update() {
                        Stand::Off => MicStand::Off,
                        Stand::Starting => MicStand::Starting,
                        Stand::On => MicStand::On,
                    });
                }
                tokio::select! {
                    Ok(()) = follows.news.changed() => {}
                    Ok(()) = follows.sending.changed() => {}
                    Ok(()) = follows.joined.changed() => {}
                    Ok(()) = stands.changed() => {}
                    else => return,
                }
            }
        }
    }

    fn kept(&self) -> Kept {
        let file = self.file.as_ref().and_then(|file| fs::read(file).ok());
        file.and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn keep(&self, microphone: &str) {
        let kept = Kept {
            microphone: Some(microphone.into()),
        };
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &kept)
        {
            eprintln!("Your microphone wasn't saved: {error}");
        }
    }
}

/// Fills the menu, which opens then.
fn list(window: &AppWindow, all: &[Listed], now: Option<&str>, toasts: &ToastLine) {
    if all.is_empty() {
        toasts.bad(NONE_THERE);
        return;
    }
    let voice = Voice::get(window);
    let row = |one: &Listed| Entry {
        kind: EntryKind::Option,
        id: one.id.as_str().into(),
        text: one.name.as_str().into(),
        on: now == Some(one.id.as_str()),
        ..Default::default()
    };
    let rows: Vec<_> = all.iter().map(row).collect();
    voice.set_microphones(ModelRc::new(VecModel::from(rows)));
    voice.set_listed(voice.get_listed() + 1);
}
