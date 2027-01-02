//! Sharing my screen, from the window: choosing what, how, and changing it. The sharing itself is in `sharer.rs`, and my
//! camera's button in `camera.rs`. My voice, which goes behind the same gate, is in `voice.rs` and `speaker.rs`.
mod camera;
#[cfg(test)]
pub mod doors;
#[cfg(test)]
mod drawn;
#[cfg(test)]
pub mod e2e_over;
#[cfg(test)]
mod e2e_people;
#[cfg(test)]
pub mod e2e_sound;
#[cfg(test)]
pub mod made_up;
mod pictures;
mod preview;
mod sharer;
mod sounds;
mod speaker;
mod still;
mod voice;

pub use sharer::Joined;
pub use sounds::Hears;

use crate::{
    AppWindow, OverWindow, ShareHow, Shareable, Sharing, SharingStand, TrayMenu,
    frame::Frame,
    log::{self, Log},
    moderate, place, restricted,
    rows::arrange,
    streams::Feeds,
};
use pictures::{Look, Seen};
use preview::Preview;
use serde::{Deserialize, Serialize};
use sharer::{Ask, CLOSED, Say, Sharer, Stand};
use slint::{
    ComponentHandle, Global, Image, Model, ModelRc, Timer, TimerMode, VecModel, Weak,
    winit_030::WinitWindowAccessor,
};
use sounds::Sounds;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::PathBuf,
    pin::Pin,
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    live::Core,
    now::{Link, Now},
    press::{Gate, Stay},
    room::{Code, Kind},
    sharing::{Choice, Mode, Offer, Quality},
    sound::{OFFERED, Sound},
    tray::Sends,
    voice::Sending,
};
use xove_design::ToastLine;
use xove_share::{
    CameraId, Looking, ScreenId, Shown, Source, WindowId,
    camera::{Cameras, Else},
    is_seen_on,
};

/// How often it's asked whether this window is on the screen that's shared.
const LOOKS: Duration = Duration::from_millis(200);

/// How I shared the last time, on this PC.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    screen: Choice,
    sound: Sound,
}

/// The window's side of it.
struct Desk {
    /// Only for what `listen` hears pressed. My camera's button and my microphone's have the same one.
    gate: Rc<Gate>,
    news: watch::Receiver<Now>,
    /// The stay in a room that the picker was opened in. What's chosen in it is for that one.
    opened_in: RefCell<Stay>,
    asks: mpsc::UnboundedSender<Ask>,
    file: Option<PathBuf>,
    windows: Rc<VecModel<Shareable>>,
    screens: Rc<VecModel<Shareable>>,
    /// The pictures taken so far, while the picker is open.
    seen: RefCell<HashMap<Source, (Image, Image)>>,
    look: RefCell<Option<Look>>,
    /// What's on its way from a picker that was closed says another number.
    turn: Cell<u32>,
    sounds: Sounds,
    /// What's shared now, and its sound.
    live: RefCell<Option<(Source, Sound)>>,
}

/// The video of the room I'm in, as `video.rs` says it, and where its pictures go.
pub struct Video {
    pub joined: watch::Receiver<Option<Joined>>,
    pub feeds: Feeds,
    /// Those of this PC, or a test's own.
    pub cameras: Arc<dyn Cameras>,
    pub hears: Hears,
}

/// What the camera's `Sharer` says to its button.
struct CameraDoor {
    stands: watch::Receiver<Stand>,
    said: mpsc::UnboundedReceiver<Say>,
}

/// My controls, for the window over the other programs. What's pressed there goes to the same desks as in Xovê's own, and so
/// through the same gate: it has no other way.
pub struct Controls {
    window: Weak<AppWindow>,
    voice: voice::Buttons,
    camera: Rc<camera::Desk>,
    films: watch::Receiver<Stand>,
    screen: Rc<Desk>,
    shares: watch::Receiver<Stand>,
    joined: watch::Receiver<Option<Joined>>,
    preview: Rc<Preview>,
}

/// From the tray's menu. It only ever ends one.
pub fn stops_sharing(window: &AppWindow) {
    Sharing::get(window).invoke_stop();
}

impl Controls {
    /// My microphone is in the tray's menu too. What's pressed there is a press as in Xovê's window, for the room that menu
    /// shows, and goes through the same gate.
    pub fn are_in_the_menu(&self, menu: &TrayMenu) {
        self.voice.are_also_in(menu);
    }

    /// Says what goes out of this PC, each time it changes. One that's only starting counts.
    pub fn follow_what_goes_out(&self, tell: impl Fn(Sends) + Clone + 'static) {
        let sends = Rc::new(Cell::new(Sends::default()));
        let change = move |how: &dyn Fn(&mut Sends)| {
            let mut now = sends.get();
            how(&mut now);
            if sends.replace(now) != now {
                tell(now);
            }
        };
        let says = change.clone();
        follow(self.shares.clone(), move |stand| {
            says(&|sends| sends.screen = *stand != Stand::Not);
        });
        let says = change.clone();
        follow(self.films.clone(), move |stand| {
            says(&|sends| sends.camera = *stand != Stand::Not);
        });
        follow(self.voice.stands(), move |stand| {
            change(&|sends| sends.microphone = *stand != voice::Stand::Off);
        });
    }

    /// Others see my screen or my camera, or are about to.
    pub fn is_sharing(&self) -> watch::Receiver<bool> {
        let (tell, sharing) = watch::channel(false);
        let tell = Rc::new(tell);
        self.follow_what_goes_out(move |sends| _ = tell.send_replace(sends.screen || sends.camera));
        sharing
    }

    /// `comes_forward` puts Xovê in front, in the room I'm in, and says whether it's there.
    pub fn are_also_in(&self, over: &OverWindow, comes_forward: impl Fn() -> bool + Clone + 'static) {
        Sharing::get(over).set_has_sound(OFFERED);
        self.preview.is_in(over);
        self.voice.are_also_in(over);
        self.camera.listen(over);
        let here = over.as_weak();
        follow(self.films.clone(), move |stand| {
            if let Some(over) = here.upgrade() {
                camera::says(&over, stand);
            }
        });
        self.screen
            .listen_over(over, self.window.clone(), comes_forward, Desk::open);
        let here = over.as_weak();
        follow(self.shares.clone(), move |stand| {
            if let Some(over) = here.upgrade() {
                let sharing = Sharing::get(&over);
                sharing.set_stand(says(stand));
                if let Stand::Live(_, _, sound) = stand {
                    sharing.set_shared_how(ShareHow {
                        sound: sound.on,
                        ..sharing.get_shared_how()
                    });
                }
            }
        });
        let here = over.as_weak();
        follow(self.joined.clone(), move |joined| {
            if let Some(over) = here.upgrade() {
                Sharing::get(&over).set_can(joined.is_some());
            }
        });
        let here = over.as_weak();
        moderate::follow_mine(self.camera.news.clone(), move |words| {
            let over = here.upgrade();
            over.map(|over| Sharing::get(&over).set_timed_out(words))
                .is_some()
        });
        let here = over.as_weak();
        moderate::follow_words(self.camera.news.clone(), restricted::no_sharing, move |words| {
            let over = here.upgrade();
            over.map(|over| Sharing::get(&over).set_no_sharing(words))
                .is_some()
        });
    }
}

/// `folder` is where this PC's files are.
pub fn connect(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    core: &Core,
    Video {
        joined,
        feeds,
        cameras,
        hears,
    }: Video,
    toasts: &ToastLine,
    folder: Option<PathBuf>,
) -> Controls {
    let gate = Rc::new(Gate::only().expect("one window shares"));
    let in_folder = |name: &str| folder.as_ref().map(|folder| folder.join(name));
    let preview = Preview::kept_in(in_folder("home-preview.json"));
    preview.is_in(window);
    // My screen and my camera, each by itself: one goes on when the other one ends.
    let shares = |kind, log| {
        let (asks, asked) = mpsc::unbounded_channel();
        let (stand, stands) = watch::channel(Stand::default());
        let (say, said) = mpsc::unbounded_channel();
        let sharer = Sharer {
            kind,
            cameras: cameras.clone(),
            or: Else::No,
            api: api.clone(),
            news: core.now(),
            joined: joined.clone(),
            asks: asked,
            stand,
            say,
            log: Log::new(in_folder(log)),
            feeds: feeds.clone(),
            preview: preview.follow(),
            later: Default::default(),
        };
        work.spawn(sharer.run());
        (asks, stands, said)
    };
    let (sends, sending) = watch::channel(Sending::default());
    let follows = voice::Follows {
        news: core.now(),
        joined: joined.clone(),
        sending,
    };
    let (hears_me, heard_in) = watch::channel(None);
    // Who is shown as speaking, and nothing of any sound.
    work.spawn(core.counts_my_talk(feeds.speaking(), heard_in));
    let voice = voice::connect(
        window,
        work,
        follows,
        gate.clone(),
        toasts,
        folder.as_ref(),
        hears_me,
    );
    let (asks, films, said) = shares(Kind::Camera, log::CAMERA);
    let camera = camera::Desk {
        gate: gate.clone(),
        news: core.now(),
        asks,
        file: in_folder("camera.json"),
        cameras: cameras.clone(),
        work: work.clone(),
        on: Cell::default(),
        sends: sends.clone(),
    };
    let door = CameraDoor {
        stands: films.clone(),
        said,
    };
    let camera = camera::connect(window, camera, door, toasts.clone());
    let (asks, stands, said) = shares(Kind::Screen, log::SHARING);
    let desk = Rc::new(Desk::new(
        gate,
        core.now(),
        asks,
        in_folder("sharing.json"),
        hears,
    ));
    let controls = Controls {
        window: window.as_weak(),
        voice,
        camera,
        films,
        screen: desk.clone(),
        shares: stands.clone(),
        joined: joined.clone(),
        preview,
    };
    Sharing::get(window).set_has_sound(OFFERED);
    desk.listen(window);
    desk.has_sound(window, &desk.kept().sound);
    let here = window.as_weak();
    moderate::follow_mine(core.now(), move |words| {
        let window = here.upgrade();
        window
            .map(|window| Sharing::get(&window).set_timed_out(words))
            .is_some()
    });
    let here = window.as_weak();
    moderate::follow_words(core.now(), restricted::no_sharing, move |words| {
        let window = here.upgrade();
        window
            .map(|window| Sharing::get(&window).set_no_sharing(words))
            .is_some()
    });
    let here = window.as_weak();
    let (asking, api) = (work.clone(), api.clone());
    follow(joined, move |joined| {
        let Some(window) = here.upgrade() else { return };
        Sharing::get(&window).set_can(joined.is_some());
        if joined.is_none() {
            return;
        }
        let (here, api) = (here.clone(), api.clone());
        let answer = asking.spawn(async move { api.share_offer(Kind::Screen).await });
        let told = async move {
            // Without an answer, what was known stays.
            if let (Ok(Some(offer)), Some(window)) = (answer.await, here.upgrade()) {
                offers(&window, offer);
            }
        };
        slint::spawn_local(told).expect("the window's thread is this one");
    });
    let here = window.as_weak();
    let looks = Timer::default();
    follow(stands, move |stand| {
        let Some(window) = here.upgrade() else { return };
        desk.shows(&window, stand);
        let live = matches!(stand, Stand::Live(..));
        crate::watch::sharing(live);
        crate::awake::sharing(live);
        sends.send_modify(|sends| sends.screen = live);
        let Stand::Live(Source::Screen(screen), ..) = *stand else {
            looks.stop();
            return;
        };
        let (here, feeds) = (here.clone(), feeds.clone());
        let look = move || {
            if let Some(window) = here.upgrade() {
                cover(&window, &feeds, screen);
            }
        };
        look();
        looks.start(TimerMode::Repeated, LOOKS, look);
    });
    let saying = say_all(said, toasts.clone(), core.now(), window.as_weak());
    slint::spawn_local(saying).expect("the window's thread is this one");
    controls
}

/// Of the screen this window is on, my own picture isn't shown in it: it would have itself inside, over and over.
fn cover(window: &AppWindow, feeds: &Feeds, screen: ScreenId) {
    let frame = window.window().with_winit_window(Frame::of).flatten();
    let covered = frame.is_none_or(|frame| is_seen_on(frame.address(), screen));
    let sharing = Sharing::get(window);
    // The small picture over the other programs isn't in what's shared, so mine can be in it.
    feeds.cover_mine(Source::Screen(screen), covered && !sharing.get_left_out());
    sharing.set_covered(covered);
}

/// I shared in this room when Xovê crashed, the PC slept or I lost my seat, and I'm on my way back into it. The window says it once I can share again.
/// Anywhere else it would be about something long gone, so with another room, or none, it's forgotten.
pub async fn says_it_ended(mut news: watch::Receiver<Now>, window: Weak<AppWindow>, room: Code) {
    let set = |ended| {
        if let Some(window) = window.upgrade() {
            Sharing::get(&window).set_ended(ended);
        }
    };
    set(true);
    // Going in may still be on its way to the news.
    let gone = |now: &Now| now.link == Link::SignedOut;
    let _ = news.wait_for(|now| now.wants.is_some() || gone(now)).await;
    let _ = news
        .wait_for(|now| now.wants.as_ref() != Some(&room) || gone(now))
        .await;
    set(false);
}

/// Tells the window each change, on its own thread.
fn follow<T: 'static + Send + Sync>(mut what: watch::Receiver<T>, tell: impl Fn(&T) + 'static) {
    slint::spawn_local(async move {
        loop {
            tell(&what.borrow_and_update());
            if what.changed().await.is_err() {
                return;
            }
        }
    })
    .expect("the window's thread is this one");
}

async fn say_all(
    mut said: mpsc::UnboundedReceiver<Say>,
    toasts: ToastLine,
    news: watch::Receiver<Now>,
    window: Weak<AppWindow>,
) {
    // Only the last one that ended is still worth saying.
    let mut ended: Option<Pin<Box<dyn Future<Output = ()>>>> = None;
    loop {
        let forgotten = async {
            match &mut ended {
                Some(ended) => ended.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            say = said.recv() => match say {
                Some(Say::Note(words)) => toasts.note(words),
                Some(Say::Bad(words)) => toasts.bad(words),
                Some(Say::Gone) => {
                    toasts.note(CLOSED);
                    if let Some(window) = window.upgrade() {
                        window.invoke_share_lost_its_window();
                    }
                }
                Some(Say::Ended(room)) => {
                    ended = Some(Box::pin(says_it_ended(news.clone(), window.clone(), room)));
                }
                None => return,
            },
            () = forgotten => ended = None,
        }
    }
}

fn says(stand: &Stand) -> SharingStand {
    match stand {
        Stand::Not => SharingStand::None,
        Stand::Starting => SharingStand::Starting,
        Stand::Live(..) => SharingStand::Live,
    }
}

fn show(window: &AppWindow, stand: &Stand) {
    let sharing = Sharing::get(window);
    if *stand != Stand::Not {
        // I shared again before it was said that the last one ended.
        sharing.set_ended(false);
    }
    sharing.set_stand(says(stand));
    if let Stand::Live(source, choice, sound) = stand {
        sharing.set_shared(id(*source).into());
        sharing.set_is_screen(matches!(source, Source::Screen(_)));
        if matches!(source, Source::Window(_)) {
            sharing.set_covered(false);
        }
        choose(window, *choice);
        sharing.set_shared_how(ShareHow {
            quality: sharing.get_quality(),
            rate: sharing.get_rate(),
            mode: sharing.get_mode(),
            sound: sound.on,
        });
    } else {
        sharing.set_shared(Default::default());
        sharing.set_is_screen(false);
        sharing.set_covered(false);
    }
}

/// As the window has it: "w" or "s", and Windows' number for it.
fn id(source: Source) -> String {
    match source {
        Source::Camera(CameraId(number)) => format!("c{number}"),
        Source::Window(WindowId(number)) => format!("w{number}"),
        Source::Screen(ScreenId(number)) => format!("s{number}"),
    }
}

fn source(id: &str) -> Option<Source> {
    let number = id.get(1..)?.parse().ok()?;
    match id.as_bytes()[0] {
        b'w' => Some(Source::Window(WindowId(number))),
        b's' => Some(Source::Screen(ScreenId(number))),
        _ => None,
    }
}

/// The one at the place of `had`, or the last one, when that isn't in the list any more. The inner none: there's no other.
fn next_to<'a, T: PartialEq>(before: &[T], now: &'a [T], had: &T) -> Option<Option<&'a T>> {
    let at = before.iter().position(|one| one == had)?;
    (!now.contains(had)).then(|| now.get(at).or(now.last()))
}

/// Which of the qualities there are this one is, or the nearest to it.
fn place_of(sharing: &Sharing, quality: Quality) -> i32 {
    let there = sharing.get_qualities();
    let at = there.iter().position(|name| name == quality.name());
    at.unwrap_or(0) as i32
}

fn quality_at(sharing: &Sharing, at: i32) -> Quality {
    let name = usize::try_from(at)
        .ok()
        .and_then(|at| sharing.get_qualities().row_data(at));
    let named = |one: &Quality| name.as_ref().is_some_and(|name| name == one.name());
    Quality::ALL.into_iter().find(named).unwrap_or_default()
}

/// Only what the site lists can be chosen. What was chosen by then goes to the nearest.
fn offers(window: &AppWindow, offer: Offer) {
    let sharing = Sharing::get(window);
    let how = sharing.get_shared_how();
    let [chosen, shared] = [sharing.get_quality(), how.quality].map(|at| quality_at(&sharing, at));
    let names: Vec<_> = offer.qualities().map(|one| one.name().into()).collect();
    sharing.set_qualities(ModelRc::new(VecModel::from(names)));
    sharing.set_quality(place_of(&sharing, chosen));
    sharing.set_shared_how(ShareHow {
        quality: place_of(&sharing, shared),
        ..how
    });
}

fn choose(window: &AppWindow, choice: Choice) {
    let sharing = Sharing::get(window);
    sharing.set_quality(place_of(&sharing, choice.quality));
    sharing.set_rate(i32::from(choice.sixty));
    sharing.set_mode(i32::from(choice.mode == Mode::Sharp));
}

fn chosen(window: &AppWindow) -> Choice {
    let sharing = Sharing::get(window);
    let is = |value: i32| value != 0;
    Choice {
        quality: quality_at(&sharing, sharing.get_quality()),
        sixty: is(sharing.get_rate()),
        mode: if is(sharing.get_mode()) {
            Mode::Sharp
        } else {
            Mode::Smooth
        },
    }
}

impl Desk {
    fn new(
        gate: Rc<Gate>,
        news: watch::Receiver<Now>,
        asks: mpsc::UnboundedSender<Ask>,
        file: Option<PathBuf>,
        hears: Hears,
    ) -> Self {
        Self {
            gate,
            news,
            opened_in: RefCell::default(),
            asks,
            file,
            windows: Rc::default(),
            screens: Rc::default(),
            seen: RefCell::default(),
            look: RefCell::default(),
            turn: Cell::default(),
            sounds: Sounds::new(hears),
            live: RefCell::default(),
        }
    }

    fn shows(&self, window: &AppWindow, stand: &Stand) {
        show(window, stand);
        let live = match stand {
            Stand::Live(source, _, sound) => Some((*source, sound.clone())),
            Stand::Not | Stand::Starting => None,
        };
        // While I change it there, what I pressed last is on the page already, and this is an answer to one before.
        if let (Some((_, sound)), false) = (&live, self.sounds.is_for_now()) {
            self.has_sound(window, sound);
        }
        self.live.replace(live);
    }

    /// One that isn't offered was chosen by nobody.
    fn chosen_sound(&self, window: &AppWindow) -> Sound {
        let sharing = Sharing::get(window);
        if !sharing.get_has_sound() {
            return Sound::off();
        }
        Sound {
            on: sharing.get_sound(),
            apps: self.sounds.chosen(),
        }
    }

    fn listen(self: &Rc<Self>, window: &AppWindow) {
        let sharing = Sharing::get(window);
        sharing.set_windows(ModelRc::from(self.windows.clone()));
        sharing.set_screens(ModelRc::from(self.screens.clone()));
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_opened(move || {
            if let Some(window) = here.upgrade() {
                desk.open(&window);
            }
        });
        let desk = self.clone();
        sharing.on_closed(move || desk.close());
        let (desk, here) = (self.clone(), window.as_weak());
        sharing.on_share(move || {
            let Some(window) = here.upgrade() else { return };
            let (choice, sound) = (chosen(&window), desk.chosen_sound(&window));
            if let Some(source) = source(&Sharing::get(&window).get_chosen()) {
                let offered = Sharing::get(&window).get_has_sound();
                desk.keep(choice, if offered { sound.clone() } else { desk.kept().sound });
                let press = desk.gate.press(Shown { source, sound }, &desk.opened_in.borrow());
                let _ = desk.asks.send(Ask::Share(press, choice));
            }
        });
        let desk = self.clone();
        sharing.on_stop(move || {
            let _ = desk.asks.send(Ask::Stop);
        });
        self.listen_sounds(window);
    }

    /// What's pressed in the window over the other programs. The picker is Xovê's own: it comes forward with it open.
    fn listen_over(
        self: &Rc<Self>,
        over: &OverWindow,
        window: Weak<AppWindow>,
        comes_forward: impl Fn() -> bool + Clone + 'static,
        opens: fn(&Rc<Self>, &AppWindow),
    ) {
        let sharing = Sharing::get(over);
        let (desk, here, comes) = (self.clone(), window.clone(), comes_forward.clone());
        sharing.on_open_sound(move || {
            if let Some(window) = here.upgrade().filter(|_| comes()) {
                desk.open_sound(&window);
            }
        });
        let desk = self.clone();
        sharing.on_opened(move || {
            let Some(window) = window.upgrade().filter(|_| comes_forward()) else {
                return;
            };
            opens(&desk, &window);
            let sharing = Sharing::get(&window);
            sharing.set_brought(sharing.get_brought() + 1);
        });
        let desk = self.clone();
        sharing.on_stop(move || {
            let _ = desk.asks.send(Ask::Stop);
        });
    }

    fn open(self: &Rc<Self>, window: &AppWindow) {
        let sharing = Sharing::get(window);
        let live = sharing.get_stand() == SharingStand::Live;
        if !live {
            let kept = self.kept();
            choose(window, kept.screen);
            self.has_sound(window, &kept.sound);
        }
        sharing.set_chosen(sharing.get_shared());
        if live {
            sharing.set_part(i32::from(sharing.get_shared().starts_with('s')));
        }
        sharing.set_looked(false);
        sharing.set_keyboard(Default::default());
        sharing.set_given(Default::default());
        self.turn.set(self.turn.get() + 1);
        let shared = source(&sharing.get_shared()).and_then(|source| match source {
            Source::Window(window) => Some(window),
            Source::Screen(_) | Source::Camera(_) => None,
        });
        *self.opened_in.borrow_mut() = self.news.borrow().stay.clone();
        let press = self.gate.press(Looking, &self.opened_in.borrow());
        let (look, mut seen) = pictures::look(press, shared);
        *self.look.borrow_mut() = Some(look);
        let (desk, turn, here) = (self.clone(), self.turn.get(), window.as_weak());
        slint::spawn_local(async move {
            while let Some(seen) = seen.recv().await {
                let Some(window) = here.upgrade().filter(|_| desk.turn.get() == turn) else {
                    return;
                };
                desk.saw(&window, seen);
            }
        })
        .expect("the window's thread is this one");
    }

    /// The pictures stay for the moment it takes to leave, and go when it's opened again.
    fn close(&self) {
        *self.look.borrow_mut() = None;
        if !self.sounds.is_for_now() {
            self.close_apps();
        }
    }

    fn saw(&self, window: &AppWindow, seen: Seen) {
        let sharing = Sharing::get(window);
        match seen {
            Seen::List(windows, screens) => {
                let there = |source: &Source| {
                    windows.iter().any(|one| Source::Window(one.id) == *source)
                        || screens.iter().any(|one| Source::Screen(one.id) == *source)
                };
                self.seen.borrow_mut().retain(|source, _| there(source));
                let row = |source: Source, name: String| {
                    let (picture, icon) = self.seen.borrow().get(&source).cloned().unwrap_or_default();
                    Shareable {
                        id: id(source).into(),
                        name: name.into(),
                        picture,
                        icon,
                    }
                };
                let rows = windows
                    .iter()
                    .map(|one| row(Source::Window(one.id), one.title.clone()));
                // Those that stay keep their place, whichever is on top now: a card never moves from under the mouse.
                let mut rows: Vec<_> = rows.collect();
                let order: HashMap<_, _> = self
                    .windows
                    .iter()
                    .enumerate()
                    .map(|(at, row)| (row.id, at))
                    .collect();
                rows.sort_by_key(|row| order.get(&row.id).copied().unwrap_or(usize::MAX));
                let ids = |list: &VecModel<Shareable>| list.iter().map(|row| row.id).collect::<Vec<_>>();
                let before = [ids(&self.windows), ids(&self.screens)];
                arrange(&self.windows, rows, |row| &row.id);
                let rows = screens.iter().enumerate().map(|(at, one)| {
                    let (width, height) = one.size;
                    row(
                        Source::Screen(one.id),
                        format!("Screen {}, {width} × {height}", at + 1),
                    )
                });
                arrange(&self.screens, rows.collect(), |row| &row.id);
                // A card that goes takes the keyboard with it, unless another one gets it.
                let had = sharing.get_keyboard();
                for (before, now) in before.iter().zip([ids(&self.windows), ids(&self.screens)]) {
                    match next_to(before, &now, &had) {
                        Some(Some(next)) => sharing.set_given(next.clone()),
                        Some(None) => sharing.set_none_left(sharing.get_none_left() + 1),
                        None => continue,
                    }
                    sharing.set_keyboard(Default::default());
                }
                sharing.set_looked(true);
                if source(&sharing.get_chosen()).is_none_or(|source| !there(&source)) {
                    sharing.set_chosen(Default::default());
                }
            }
            Seen::Picture(source, picture, icon) => {
                // What it doesn't give this time stays as it was.
                let before = self.seen.borrow().get(&source).cloned().unwrap_or_default();
                let picture = picture.map_or(before.0, Image::from_rgba8_premultiplied);
                let icon = icon.map_or(before.1, Image::from_rgba8_premultiplied);
                let list = if matches!(source, Source::Window(_)) {
                    &self.windows
                } else {
                    &self.screens
                };
                let name = id(source);
                let at = list.iter().position(|row| row.id == name.as_str());
                if let Some((at, mut row)) = at.and_then(|at| Some((at, list.row_data(at)?))) {
                    row.picture = picture.clone();
                    row.icon = icon.clone();
                    list.set_row_data(at, row);
                }
                self.seen.borrow_mut().insert(source, (picture, icon));
            }
        }
    }

    fn kept(&self) -> Kept {
        let file = self.file.as_ref().and_then(|file| fs::read(file).ok());
        file.and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn keep(&self, screen: Choice, sound: Sound) {
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &Kept { screen, sound })
        {
            eprintln!("How you share wasn't saved: {error}");
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        BigStream, Moving, RailRoom, RoomPerson, RoomStand, Showing, TileAt, Watching, rooms::tests::press,
    };
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
    use xove_share::{Screen, Window};

    /// Never opened with a real list: that would look at this PC's windows.
    fn desk(folder: Option<PathBuf>) -> (Rc<Desk>, mpsc::UnboundedReceiver<Ask>) {
        let (asks, asked) = mpsc::unbounded_channel();
        let desk = Desk::new(
            Rc::new(Gate::of_a_test()),
            watch::channel(Now::default()).1,
            asks,
            folder.map(|folder| folder.join("sharing.json")),
            Arc::new(|| None),
        );
        (Rc::new(desk), asked)
    }

    pub fn in_a_room() -> AppWindow {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.set_open_room(RailRoom {
            code: "SOFA".into(),
            name: "Sofá".into(),
            ..Default::default()
        });
        window.set_open("SOFA".into());
        let watching = Watching::get(&window);
        watching.set_stand(RoomStand::Inside);
        watching.set_says(crate::StageSays::Start);
        watching.set_me(RoomPerson {
            code: "ME".into(),
            ..Default::default()
        });
        watching.on_tile(|_, width, height, _, _| TileAt {
            x: 0.0,
            y: 0.0,
            width,
            height,
        });
        Sharing::get(&window).set_can(true);
        window.show().unwrap();
        settle();
        window
    }

    pub fn settle() {
        (0..40).for_each(|_| mock_elapsed_time(Duration::from_millis(20)));
    }

    pub fn there(window: &AppWindow, name: &str) -> Option<ElementHandle> {
        ElementHandle::find_by_accessible_label(window, name).next()
    }

    /// One screen on the stage, of this person.
    fn stage(window: &AppWindow, whose: &str) {
        let watching = Watching::get(window);
        let stream = BigStream {
            id: format!("{whose} screen").into(),
            code: whose.into(),
            ..Default::default()
        };
        watching.set_any(true);
        watching.set_count(1);
        watching.set_big(ModelRc::new(VecModel::from(vec![stream])));
        watching.set_big_moving(ModelRc::new(VecModel::from(vec![Moving::default()])));
    }

    fn windows(numbers: &[isize]) -> Vec<Window> {
        let one = |number: &isize| Window {
            id: WindowId(*number),
            title: format!("Window {number}"),
            program: String::new(),
        };
        numbers.iter().map(one).collect()
    }

    fn names(desk: &Desk) -> Vec<String> {
        desk.windows.iter().map(|row| row.name.into()).collect()
    }

    #[test]
    fn what_was_chosen_is_asked_for_and_kept_for_next_time() {
        let window = in_a_room();
        let folder = tempfile::tempdir().unwrap();
        let (desk, mut asked) = desk(Some(folder.path().to_owned()));
        desk.listen(&window);
        Sharing::get(&window).set_has_sound(true);
        let sharing = Sharing::get(&window);
        sharing.on_opened(|| {});
        assert_eq!(desk.kept().screen, Choice::default());

        press(&window, "Share my screen");
        settle();
        let screens = vec![Screen {
            id: ScreenId(7),
            size: (2560, 1440),
        }];
        desk.saw(&window, Seen::List(windows(&[1, 2]), screens));
        settle();
        // Nothing is chosen for the person.
        let share = || {
            ElementHandle::find_by_accessible_label(&window, "Share")
                .next()
                .unwrap()
        };
        assert_eq!(share().accessible_enabled(), Some(false));
        press(&window, "Screens");
        settle();
        press(&window, "Screen 1, 2560 × 1440");
        press(&window, "720p");
        press(&window, "Sharp");
        press(&window, "Turn off the sound");
        settle();
        assert_eq!(share().accessible_enabled(), Some(true));
        press(&window, "Share");
        settle();
        let less = Choice {
            quality: Quality::Half,
            sixty: false,
            mode: Mode::Sharp,
        };
        let Ok(Ask::Share(press, choice)) = asked.try_recv() else {
            panic!("nothing was asked")
        };
        let Shown { source, sound } = press.what().clone();
        assert_eq!(source, Source::Screen(ScreenId(7)));
        assert_eq!((choice.quality, choice.mode), (less.quality, less.mode));
        let off = Sound::off();
        assert_eq!(sound, off);
        assert_eq!((desk.kept().screen, desk.kept().sound), (choice, off));
        assert!(there(&window, "What to share").is_none(), "it closed");
        fs::write(folder.path().join("sharing.json"), "broken").unwrap();
        assert_eq!(desk.kept().screen, Choice::default());
    }

    #[test]
    fn the_sound_is_its_apps_or_every_apps_and_can_be_off() {
        let window = in_a_room();
        let (desk, mut asked) = desk(None);
        desk.listen(&window);
        Sharing::get(&window).set_has_sound(true);
        Sharing::get(&window).on_opened(|| {});
        press(&window, "Share my screen");
        settle();
        desk.saw(&window, Seen::List(windows(&[1]), vec![]));
        settle();
        let across = |name: &str| there(&window, name).map(|piece| piece.absolute_position().x);
        let places = || ["Quality", "Frame rate", "Mode", "Sound", "Share"].map(|name| across(name).unwrap());
        let before = places();
        assert!(before.is_sorted(), "the sound is the last of them: {before:?}");
        assert!(across("App sound").is_some() && across("All apps").is_none());
        press(&window, "Screens");
        settle();
        assert!(across("App sound").is_none() && across("All apps").is_some());
        assert_eq!(places(), before, "none of them moves aside");
        // What's chosen for a screen is chosen for a window too.
        press(&window, "Turn off the sound");
        settle();
        press(&window, "Windows");
        settle();
        press(&window, "Window 1");
        press(&window, "Share");
        settle();
        let Ok(Ask::Share(press, _)) = asked.try_recv() else {
            panic!("nothing was asked")
        };
        assert_eq!(press.what().sound, Sound::off());
    }

    #[test]
    fn a_sound_that_isnt_offered_is_never_asked_for() {
        let window = in_a_room();
        let folder = tempfile::tempdir().unwrap();
        let (desk, mut asked) = desk(Some(folder.path().to_owned()));
        desk.listen(&window);
        Sharing::get(&window).on_opened(|| {});
        press(&window, "Share my screen");
        settle();
        desk.saw(&window, Seen::List(windows(&[1]), vec![]));
        settle();
        assert!(there(&window, "Sound").is_none());
        press(&window, "Window 1");
        press(&window, "Share");
        settle();
        assert!(matches!(asked.try_recv(), Ok(Ask::Share(press, _)) if !press.what().sound.on));
        assert!(desk.kept().sound.on, "nobody turned it off");
    }

    #[test]
    fn only_the_qualities_the_site_lists_can_be_chosen() {
        let window = in_a_room();
        let folder = tempfile::tempdir().unwrap();
        let (desk, mut asked) = desk(Some(folder.path().to_owned()));
        // From another time, when there were two.
        desk.keep(Choice::default(), Sound::default());
        let half = Choice {
            quality: Quality::Half,
            ..Choice::default()
        };
        desk.listen(&window);
        let sharing = Sharing::get(&window);
        sharing.on_opened(|| {});
        let site = |words: &str| {
            let (api, _) = crate::made_up::api({
                let body = format!(r#"{{"screenQualities":"{words}"}}"#);
                move |_| crate::made_up::Answer::ok(body.clone())
            });
            let work = tokio::runtime::Runtime::new().unwrap();
            work.block_on(api.share_offer(Kind::Screen)).unwrap()
        };
        choose(&window, desk.kept().screen);
        press(&window, "Share my screen");
        settle();
        assert!(there(&window, "1080p").is_some());
        offers(&window, site("720p:3"));
        settle();
        assert!(there(&window, "1080p").is_none() && there(&window, "720p").is_some());
        assert!(there(&window, "Quality").is_some(), "the row stays");
        desk.saw(&window, Seen::List(windows(&[1]), vec![]));
        settle();
        press(&window, "Window 1");
        press(&window, "Share");
        settle();
        let Ok(Ask::Share(_, choice)) = asked.try_recv() else {
            panic!("nothing was asked")
        };
        assert_eq!(choice, half);
        // Both again: what was chosen is still what it was.
        offers(&window, site("1080p:9,720p:3"));
        assert_eq!(chosen(&window), half);
        choose(&window, Choice::default());
        offers(&window, site("1080p:9"));
        assert_eq!(chosen(&window), Choice::default());
    }

    #[test]
    fn a_card_stays_in_its_place_while_the_windows_change() {
        let window = in_a_room();
        let (desk, _asked) = desk(None);
        desk.saw(&window, Seen::List(windows(&[1, 2, 3]), vec![]));
        let sharing = Sharing::get(&window);
        sharing.set_chosen("w2".into());
        // Another came to the front, a new one opened and one closed.
        desk.saw(&window, Seen::List(windows(&[3, 4, 2]), vec![]));
        assert_eq!(names(&desk), ["Window 2", "Window 3", "Window 4"]);
        assert_eq!(sharing.get_chosen(), "w2");

        let picture = xove_design::Picture::new(8, 4);
        desk.saw(
            &window,
            Seen::Picture(Source::Window(WindowId(3)), Some(picture.clone()), None),
        );
        // One that just closed is nowhere.
        desk.saw(
            &window,
            Seen::Picture(Source::Window(WindowId(1)), Some(picture.clone()), None),
        );
        let wide = |desk: &Desk| {
            desk.windows
                .iter()
                .map(|row| row.picture.size().width)
                .collect::<Vec<_>>()
        };
        assert_eq!(wide(&desk), [0, 8, 0]);
        // A minimised one gives only its icon, and a busy one nothing for a moment: what was there stays.
        let icon = xove_design::Picture::new(2, 2);
        for number in [2, 3] {
            desk.saw(
                &window,
                Seen::Picture(Source::Window(WindowId(number)), None, Some(icon.clone())),
            );
        }
        desk.saw(
            &window,
            Seen::Picture(Source::Window(WindowId(3)), Some(picture), None),
        );
        let icons: Vec<_> = desk.windows.iter().map(|row| row.icon.size().width).collect();
        assert_eq!((wide(&desk), icons), (vec![0, 8, 0], vec![2, 2, 0]));
        // Its picture is still there with the next list, and what was chosen isn't when it closes.
        desk.saw(&window, Seen::List(windows(&[3, 4]), vec![]));
        assert_eq!(wide(&desk), [8, 0]);
        assert_eq!(sharing.get_chosen(), "");
    }

    #[test]
    fn the_buttons_follow_what_is_going_on() {
        let window = in_a_room();
        let (desk, mut asked) = desk(None);
        desk.listen(&window);
        let sharing = Sharing::get(&window);
        assert!(there(&window, "Share my screen").is_some() && there(&window, "Stop sharing").is_none());
        show(&window, &Stand::Starting);
        settle();
        assert_eq!(
            there(&window, "Starting").unwrap().accessible_enabled(),
            Some(false)
        );
        let choice = Choice {
            quality: Quality::Half,
            ..Choice::default()
        };
        show(
            &window,
            &Stand::Live(Source::Window(WindowId(5)), choice, Sound::default()),
        );
        stage(&window, "BIA");
        settle();
        // Whoever is on the stage, it changes and stops from my controls, and from nowhere else.
        assert!(there(&window, "Stop sharing").is_none() && there(&window, "Your share, menu").is_some());
        stage(&window, "ME");
        settle();
        assert_eq!((sharing.get_shared().as_str(), chosen(&window)), ("w5", choice));
        assert!(
            there(&window, "Stop sharing").is_none() && there(&window, "Change what you share").is_none()
        );
        press(&window, "Your share, menu");
        settle();
        press(&window, "Stop sharing");
        assert!(matches!(asked.try_recv(), Ok(Ask::Stop)));
        show(&window, &Stand::Not);
        Watching::get(&window).set_any(false);
        sharing.set_can(false);
        settle();
        assert_eq!(
            there(&window, "Share my screen").unwrap().accessible_enabled(),
            Some(false)
        );
    }

    /// The mouse rests on the middle of it.
    fn points_at(window: &AppWindow, name: &str) {
        let one = there(window, name).expect(name);
        let (at, size) = (one.absolute_position(), one.size());
        let position = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
        let moved = slint::platform::WindowEvent::PointerMoved { position };
        window.window().dispatch_event(moved);
        settle();
    }

    const SEEN: &str = "On Home, members of the room see a small preview of your share.";
    const NOT_SEEN: &str = "On Home, members of the room see only blurred colors of your share.";

    #[test]
    fn home_preview_is_one_choice_everywhere_and_stays_as_it_was_left() {
        let window = in_a_room();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("home-preview.json");
        let preview = Preview::kept_in(Some(file.clone()));
        let heard = preview.follow();
        preview.listen(&window);
        let (desk, _asked) = desk(None);
        desk.listen(&window);
        Sharing::get(&window).on_opened(|| {});
        let (sharing, hint) = (Sharing::get(&window), crate::Hinting::get(&window));
        // What the watch tells comes with the window's loop, which a test doesn't have.
        let shows = || {
            sharing.set_preview(*heard.borrow());
            settle();
        };
        let is_on = || {
            let all = ElementHandle::find_by_accessible_label(&window, "Home preview");
            all.last().unwrap().accessible_checked().unwrap()
        };
        assert!(*heard.borrow(), "on until it's turned off");

        // In the picker: what it does is said under it.
        press(&window, "Share my screen");
        settle();
        assert!(is_on());
        points_at(&window, "Home preview");
        assert!(hint.get_on());
        assert_eq!(hint.get_name(), SEEN);
        press(&window, "Home preview");
        shows();
        assert!(!is_on() && !*heard.borrow());
        assert_eq!(hint.get_name(), NOT_SEEN);
        press(&window, "Close");
        settle();

        // In my share's menu, which stays open.
        let live = Stand::Live(Source::Window(WindowId(5)), Choice::default(), Sound::default());
        show(&window, &live);
        stage(&window, "ME");
        settle();
        press(&window, "Your share, menu");
        settle();
        assert!(!is_on());
        points_at(&window, "Home preview");
        assert_eq!((hint.get_on(), hint.get_name().as_str()), (true, NOT_SEEN));
        press(&window, "Home preview");
        shows();
        assert!(is_on() && *heard.borrow(), "and it's still there");
        assert_eq!(hint.get_name(), SEEN);
        press(&window, "Home preview");
        shows();

        // The next time Xovê opens.
        assert!(!*Preview::kept_in(Some(file)).follow().borrow());
    }

    #[test]
    fn many_windows_scroll_inside_the_picker_and_a_long_name_stays_in_its_card() {
        let window = in_a_room();
        let (desk, _asked) = desk(None);
        desk.listen(&window);
        let sharing = Sharing::get(&window);
        sharing.on_opened(|| {});
        press(&window, "Share my screen");
        settle();
        let size = |name: &str| there(&window, name).unwrap().size();
        let share = || {
            let button = there(&window, "Share").unwrap();
            (button.absolute_position().y, button.size().height)
        };
        desk.saw(&window, Seen::List(windows(&[1, 2, 3, 4]), vec![]));
        settle();
        let foot = share();
        let mut all = windows(&(1..=60).collect::<Vec<_>>());
        all[1].title = "A name that goes on and on ".repeat(20);
        let long = all[1].title.clone();
        desk.saw(&window, Seen::List(all, vec![]));
        settle();
        assert_eq!(share(), foot, "two rows are the most");
        assert_eq!(size(&long), size("Window 1"));
        assert!(
            there(&window, "Window 60").is_none(),
            "it's further down in the list"
        );
        let first = there(&window, "Window 1").unwrap().absolute_position();
        let position = slint::LogicalPosition::new(first.x + 20.0, first.y + 20.0);
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                position,
                delta_x: 0.0,
                delta_y: -10_000.0,
            });
        settle();
        let far = there(&window, "Window 60").unwrap().absolute_position();
        assert!(far.y > first.y && far.y < foot.0, "{far:?}");
        press(&window, "Window 60");
        assert_eq!(sharing.get_chosen(), "w60");
        // It closes, or goes to the taskbar, while the picker is open: nothing else is chosen in its place.
        desk.saw(&window, Seen::List(windows(&[1, 2]), vec![]));
        settle();
        assert_eq!(sharing.get_chosen(), "");
        assert_eq!(there(&window, "Share").unwrap().accessible_enabled(), Some(false));
        desk.saw(&window, Seen::List(vec![], vec![]));
        settle();
        assert!(there(&window, "Window 1").is_none());
    }

    #[test]
    fn of_the_screen_this_window_is_on_it_only_says_so() {
        let window = in_a_room();
        let sharing = Sharing::get(&window);
        let screen = Stand::Live(Source::Screen(ScreenId(3)), Choice::default(), Sound::default());
        show(&window, &screen);
        // A window whose place isn't known, as in this test, counts as being there.
        cover(&window, &Feeds::default(), ScreenId(3));
        stage(&window, "ME");
        settle();
        let covered = "You are sharing the screen this window is on";
        assert!(there(&window, covered).is_some());
        show(
            &window,
            &Stand::Live(Source::Window(WindowId(5)), Choice::default(), Sound::default()),
        );
        settle();
        assert!(!sharing.get_covered() && there(&window, covered).is_none());
        show(&window, &screen);
        cover(&window, &Feeds::default(), ScreenId(3));
        show(&window, &Stand::Not);
        assert!(!sharing.get_covered());
    }

    #[test]
    fn every_source_comes_back_from_its_name() {
        for one in [Source::Window(WindowId(-3)), Source::Screen(ScreenId(65537))] {
            assert_eq!(source(&id(one)), Some(one));
        }
        for wrong in ["", "w", "x1", "wide"] {
            assert_eq!(source(wrong), None);
        }
    }
}
