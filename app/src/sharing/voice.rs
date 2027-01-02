//! My microphone, from the window: its button, and which one it is. The rest is in `speaker.rs`.
pub use super::speaker::{Ask, Stand};
use super::{
    Joined,
    speaker::{NONE_THERE, Say, Speaker, ThisPc},
};
use crate::{
    AppWindow, Entry, EntryKind, MicStand, Voice,
    log::{self, Log},
    moderate, place,
};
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
    room::Code,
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
    asks: mpsc::UnboundedSender<Ask>,
    file: Option<PathBuf>,
}

/// The stay in a room that a window's button shows. Each window has its own: what's pressed is what was seen there.
type Shown = Rc<RefCell<Stay>>;

/// For the other window: the same desk, and what it follows.
pub struct Buttons {
    desk: Rc<Desk>,
    work: Handle,
    follows: Follows,
    stands: watch::Receiver<Stand>,
}

impl Buttons {
    pub fn stands(&self) -> watch::Receiver<Stand> {
        self.stands.clone()
    }

    /// They're in this window too, with the same behind them.
    pub fn are_also_in<W>(&self, window: &W)
    where
        W: ComponentHandle + 'static,
        for<'a> Voice<'a>: Global<'a, W>,
    {
        let shown = Shown::default();
        self.desk.listen(window, &self.work, None, &shown);
        let showing = show(window, self.follows.clone(), self.stands.clone(), shown);
        slint::spawn_local(showing).expect("the window's thread is this one");
    }
}

pub fn connect(
    window: &AppWindow,
    work: &Handle,
    follows: Follows,
    gate: Rc<Gate>,
    toasts: &ToastLine,
    folder: Option<&PathBuf>,
    heard_in: watch::Sender<Option<Code>>,
) -> Buttons {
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
            heard_in,
            say,
            log: Log::new(folder.map(|folder| folder.join(log::SHARING))),
            later: None,
        }
        .run(),
    );
    let desk = Rc::new(Desk {
        gate,
        asks,
        file: folder.map(|folder| folder.join("voice.json")),
    });
    let shown = Shown::default();
    desk.listen(window, work, Some(toasts), &shown);
    let showing = show(window, follows.clone(), stands.clone(), shown);
    slint::spawn_local(showing).expect("the window's thread is this one");
    slint::spawn_local(say_all(said, toasts.clone())).expect("the window's thread is this one");
    Buttons {
        desk,
        work: work.clone(),
        follows,
        stands,
    }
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
    let voices = Voices::of(now);
    if voices == Voices::Streams && now.no_sharing().is_some() {
        // Nobody can do what it waits for.
        return "No voice while sharing is off";
    }
    let room = voices.why_not(sending);
    room.unwrap_or(if is_joined {
        ""
    } else {
        "Waiting for the room's video"
    })
}

impl Desk {
    /// What's pressed in one window. One without toasts says in its menu that there's no microphone.
    fn listen<W>(self: &Rc<Self>, window: &W, work: &Handle, toasts: Option<&ToastLine>, shown: &Shown)
    where
        W: ComponentHandle + 'static,
        for<'a> Voice<'a>: Global<'a, W>,
    {
        let voice = Voice::get(window);
        let (desk, stay) = (self.clone(), shown.clone());
        voice.on_speak(move |on| {
            if on {
                desk.turn_on(&stay.borrow())
            } else {
                drop(desk.asks.send(Ask::Off))
            }
        });
        let (desk, here, stay) = (self.clone(), window.as_weak(), shown.clone());
        voice.on_use_microphone(move |id| {
            desk.keep(&id);
            // One that's off stays off.
            if here
                .upgrade()
                .is_some_and(|window| Voice::get(&window).get_mic() != MicStand::Off)
            {
                desk.turn_on(&stay.borrow());
            }
        });
        let (desk, here, work, toasts) = (self.clone(), window.as_weak(), work.clone(), toasts.cloned());
        voice.on_list_microphones(move || {
            let (chosen, here, toasts) = (desk.kept().microphone, here.clone(), toasts.clone());
            let listing = work.spawn_blocking(move || microphones(chosen.as_deref()));
            let listed = async move {
                let (all, now) = listing.await.unwrap_or_default();
                if let Some(window) = here.upgrade() {
                    list(&window, &all, now.as_deref(), toasts.as_ref());
                }
            };
            slint::spawn_local(listed).expect("the window's thread is this one");
        });
    }

    fn turn_on(&self, shown: &Stay) {
        let speaks = Speaks {
            microphone: self.kept().microphone,
        };
        let _ = self.asks.send(Ask::On(self.gate.press(speaks, shown)));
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

/// The button says how it is now, and why not.
fn show<W>(
    window: &W,
    mut follows: Follows,
    mut stands: watch::Receiver<Stand>,
    shown: Shown,
) -> impl Future<Output = ()> + 'static
where
    W: ComponentHandle + 'static,
    for<'a> Voice<'a>: Global<'a, W>,
{
    let here = window.as_weak();
    moderate::follow_mine(follows.news.clone(), move |words| {
        let window = here.upgrade();
        window
            .map(|window| Voice::get(&window).set_timed_out(words))
            .is_some()
    });
    let here = window.as_weak();
    async move {
        loop {
            {
                let Some(window) = here.upgrade() else { return };
                let voice = Voice::get(&window);
                let now = follows.news.borrow_and_update();
                *shown.borrow_mut() = now.stay.clone();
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

/// Windows' "Microphone (USB Audio)", where it's already said that it's one.
fn which_one(name: &str) -> &str {
    let inside = name.strip_suffix(')').and_then(|name| name.split_once(" ("));
    inside.map_or(name, |(_, one)| one)
}

/// Fills the menu, which opens then.
fn list<W>(window: &W, all: &[Listed], now: Option<&str>, toasts: Option<&ToastLine>)
where
    W: ComponentHandle,
    for<'a> Voice<'a>: Global<'a, W>,
{
    if let (true, Some(toasts)) = (all.is_empty(), toasts) {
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
    let mut rows: Vec<_> = all.iter().map(row).collect();
    if rows.is_empty() {
        rows.push(Entry {
            text: "No microphone was found".into(),
            off: true,
            ..Default::default()
        });
    }
    let used = all.iter().find(|one| now == Some(one.id.as_str()));
    voice.set_used(used.map_or("", |one| which_one(&one.name)).into());
    voice.set_microphones(ModelRc::new(VecModel::from(rows)));
    voice.set_listed(voice.get_listed() + 1);
}

/// For the tests: a desk with nothing behind it, how it stands, and what was asked of it.
#[cfg(test)]
pub struct MadeUp {
    pub buttons: Buttons,
    pub stands: watch::Sender<Stand>,
    pub asked: mpsc::UnboundedReceiver<Ask>,
    /// What it follows ends without these.
    pub kept: (watch::Sender<Now>, watch::Sender<Option<Joined>>),
}

#[cfg(test)]
impl MadeUp {
    pub fn new(work: &Handle, gate: Rc<Gate>) -> Self {
        let (asks, asked) = mpsc::unbounded_channel();
        let (stands, said) = watch::channel(Stand::Off);
        let (news, heard) = watch::channel(Now::default());
        let (joined, joins) = watch::channel(None);
        let desk = Rc::new(Desk {
            gate,
            asks,
            file: None,
        });
        let follows = Follows {
            news: heard,
            joined: joins,
            sending: watch::channel(Sending::default()).1,
        };
        Self {
            buttons: Buttons {
                desk,
                work: work.clone(),
                follows,
                stands: said,
            },
            stands,
            asked,
            kept: (news, joined),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_that_waits_for_a_share_says_that_none_can_come() {
        let mut now = crate::room::tests::now("", &["BIA"]);
        let why = |now: &Now| why_not(now, Sending::default(), true);
        now.rooms[0].voice = Voices::Streams;
        assert_eq!(why(&now), "Your voice goes with your screen or camera");
        now.rooms[0].restriction = Some(crate::restricted::tests::kept("sharing", None, None));
        assert_eq!(why(&now), "No voice while sharing is off");
        now.rooms[0].voice = Voices::Everyone;
        assert_eq!(why(&now), "", "who may speak without a share still does");
    }
}
