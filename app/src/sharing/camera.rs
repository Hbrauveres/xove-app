//! My camera's button: on, off, and which one. What it sends is `sharer.rs`'s, as for my screen.
use super::{
    CameraDoor, Say, follow,
    sharer::{Ask, Stand},
};
use crate::{AppWindow, Entry, EntryKind, MyCamera, Sharing, SharingStand, place};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Global, ModelRc, VecModel, Weak};
use std::{cell::Cell, fs, path::PathBuf, rc::Rc, sync::Arc};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{now::Now, press::Gate, sound::Sound, voice::Sending};
use xove_design::ToastLine;
use xove_share::{
    CameraId, Shown, Source,
    camera::{Camera, Cameras, Else},
};

/// With nobody pressing, as after the PC slept.
const TURNED_OFF: &str = "Your camera was turned off.";

/// The camera I used the last time, on this PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    camera: u64,
}

pub(super) struct Desk {
    /// Only for what `listen` hears pressed.
    pub gate: Rc<Gate>,
    pub news: watch::Receiver<Now>,
    pub asks: mpsc::UnboundedSender<Ask>,
    pub file: Option<PathBuf>,
    pub cameras: Arc<dyn Cameras>,
    /// Where the list is asked for: it can take a moment.
    pub work: Handle,
    /// The one that's on, while one is.
    pub on: Cell<Option<CameraId>>,
    /// Who may speak can depend on what I stream.
    pub sends: watch::Sender<Sending>,
}

/// The button, and what its `Sharer` says back.
pub(super) fn connect(window: &AppWindow, desk: Desk, door: CameraDoor, toasts: ToastLine) -> Rc<Desk> {
    let CameraDoor { stands, mut said } = door;
    let desk = Rc::new(desk);
    desk.listen(window);
    let (here, its) = (window.as_weak(), desk.clone());
    follow(stands, move |stand| {
        if let Some(window) = here.upgrade() {
            its.shows(&window, stand);
        }
        crate::awake::filming(matches!(stand, Stand::Live(..)));
    });
    slint::spawn_local(async move {
        while let Some(say) = said.recv().await {
            match say {
                Say::Note(words) => toasts.note(words),
                Say::Bad(words) => toasts.bad(words),
                // A camera that's gone says so in its own words.
                Say::Gone => toasts.note(super::sharer::CLOSED),
                Say::Ended(_) => toasts.note(TURNED_OFF.to_owned()),
            }
        }
    })
    .expect("the window's thread is this one");
    desk
}

/// The button of one window. Both have the same.
pub(super) fn says<W>(window: &W, stand: &Stand)
where
    W: ComponentHandle,
    for<'a> MyCamera<'a>: Global<'a, W>,
{
    MyCamera::get(window).set_stand(match stand {
        Stand::Not => SharingStand::None,
        Stand::Starting => SharingStand::Starting,
        Stand::Live(..) => SharingStand::Live,
    });
}

impl Desk {
    /// What's pressed in this window, or in the one over the other programs.
    pub fn listen<W>(self: &Rc<Self>, window: &W)
    where
        W: ComponentHandle + 'static,
        for<'a> MyCamera<'a>: Global<'a, W>,
        for<'a> Sharing<'a>: Global<'a, W>,
    {
        let mine = MyCamera::get(window);
        let desk = self.clone();
        mine.on_turn_on(move || desk.asks_for(CameraId(desk.kept().camera), Else::First));
        let desk = self.clone();
        mine.on_turn_off(move || {
            let _ = desk.asks.send(Ask::Stop);
        });
        let (desk, here) = (self.clone(), window.as_weak());
        mine.on_look(move || desk.look(here.clone()));
        let desk = self.clone();
        mine.on_choose_camera(move |id| {
            let Ok(id) = id.parse() else { return };
            desk.keep(id);
            // Off, it's only for the next time: choosing one turns nothing on.
            if desk.on.get().is_some_and(|on| on != CameraId(id)) {
                desk.asks_for(CameraId(id), Else::No);
            }
        });
        let desk = self.clone();
        mine.on_start_with(move |id| {
            let Ok(id) = id.parse() else { return };
            desk.keep(id);
            if desk.on.get() != Some(CameraId(id)) {
                desk.asks_for(CameraId(id), Else::No);
            }
        });
    }

    /// It was pressed just now, in the room I'm in. One that was pointed out is that one or none.
    fn asks_for(&self, camera: CameraId, or: Else) {
        let shown = Shown {
            source: Source::Camera(camera),
            sound: Sound::off(),
        };
        let press = self.gate.press(shown, &self.news.borrow().stay);
        let _ = self.asks.send(Ask::Film(press, or));
    }

    pub fn shows(&self, window: &AppWindow, stand: &Stand) {
        self.on.set(match stand {
            Stand::Live(Source::Camera(id), ..) => Some(*id),
            _ => None,
        });
        let live = matches!(stand, Stand::Live(..));
        self.sends.send_modify(|sends| sends.camera = live);
        says(window, stand);
    }

    /// The cameras there are now, for the menu that opens with them. None is opened for it.
    fn look<W>(self: &Rc<Self>, here: Weak<W>)
    where
        W: ComponentHandle + 'static,
        for<'a> MyCamera<'a>: Global<'a, W>,
        for<'a> Sharing<'a>: Global<'a, W>,
    {
        let cameras = self.cameras.clone();
        let list = self.work.spawn_blocking(move || cameras.list());
        let desk = self.clone();
        slint::spawn_local(async move {
            let list = list.await.ok().and_then(Result::ok).unwrap_or_default();
            if let Some(window) = here.upgrade() {
                desk.lists(&window, &list);
            }
        })
        .expect("the window's thread is this one");
    }

    pub fn lists<W>(&self, window: &W, list: &[Camera])
    where
        W: ComponentHandle,
        for<'a> MyCamera<'a>: Global<'a, W>,
        for<'a> Sharing<'a>: Global<'a, W>,
    {
        let wanted = self.on.get().unwrap_or(CameraId(self.kept().camera));
        // As when it's turned on: the first one, when that one isn't there.
        let used = list.iter().find(|one| one.id == wanted).or(list.first());
        let mut rows: Vec<_> = list
            .iter()
            .map(|one| Entry {
                kind: EntryKind::Option,
                id: one.id.0.to_string().into(),
                text: one.name.as_str().into(),
                on: used == Some(one),
                ..Default::default()
            })
            .collect();
        if rows.is_empty() {
            rows.push(Entry {
                text: "No camera was found".into(),
                off: true,
                ..Default::default()
            });
        }
        rows[0].title = "Camera".into();
        // The same as my screen's, which has its words: one choice for both.
        let mut preview = Sharing::get(window).get_of_preview();
        preview.line = true;
        rows.push(preview);
        let mine = MyCamera::get(window);
        mine.set_used(used.map(|one| one.name.as_str()).unwrap_or_default().into());
        mine.set_cameras(ModelRc::new(VecModel::from(rows)));
        mine.set_listed(mine.get_listed() + 1);
    }

    fn kept(&self) -> Kept {
        let file = self.file.as_ref().and_then(|file| fs::read(file).ok());
        file.and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn keep(&self, camera: u64) {
        if let Some(file) = &self.file
            && let Err(error) = place::write(file, &Kept { camera })
        {
            eprintln!("Your camera wasn't saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        room::tests::held,
        sharing::tests::{in_a_room, settle, there},
    };
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
    use slint::{
        LogicalPosition, Model, SharedString,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    use std::time::Duration;
    use xove_core::sharing::Choice;
    use xove_share::testing::camera::MadeUp;

    const ON: &str = "Turn on camera";
    const OFF: &str = "Turn off camera";

    struct Made {
        window: AppWindow,
        desk: Rc<Desk>,
        asked: mpsc::UnboundedReceiver<Ask>,
        cameras: Arc<MadeUp>,
        _work: tokio::runtime::Runtime,
        folder: tempfile::TempDir,
    }

    /// In a room, with a PC that has two cameras of a test's.
    fn made() -> Made {
        let window = in_a_room();
        let (asks, asked) = mpsc::unbounded_channel();
        let cameras = MadeUp::with(&["Desk camera", "Door camera"]);
        let work = tokio::runtime::Runtime::new().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let desk = Rc::new(Desk {
            gate: Rc::new(Gate::of_a_test()),
            news: watch::channel(Now::default()).1,
            asks,
            file: Some(folder.path().join("camera.json")),
            cameras: cameras.clone(),
            work: work.handle().clone(),
            on: Cell::default(),
            sends: watch::channel(Sending::default()).0,
        });
        desk.listen(&window);
        Made {
            window,
            desk,
            asked,
            cameras,
            _work: work,
            folder,
        }
    }

    /// Everything with that name, from the left.
    fn places(window: &AppWindow, name: &str) -> Vec<ElementHandle> {
        let mut all: Vec<_> = ElementHandle::find_by_accessible_label(window, name).collect();
        all.sort_by(|one, other| one.absolute_position().x.total_cmp(&other.absolute_position().x));
        all
    }

    impl Made {
        /// Among my controls: the empty stage's has the same name, farther to the right.
        fn press(&self, name: &str, button: PointerEventButton) {
            self.press_on(&places(&self.window, name)[0], button);
        }

        fn press_on(&self, piece: &ElementHandle, button: PointerEventButton) {
            let (at, size) = (piece.absolute_position(), piece.size());
            let position = LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
            let window = self.window.window();
            window.dispatch_event(WindowEvent::PointerMoved { position });
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
            settle();
        }

        fn click(&self, name: &str) {
            self.press(name, PointerEventButton::Left);
        }

        /// The menu, once its list has come.
        fn menu(&self) {
            let looks = Rc::new(Cell::new(0));
            let counted = looks.clone();
            // The list comes from a thread, and a test's window has no loop to wait in.
            MyCamera::get(&self.window).on_look(move || counted.set(counted.get() + 1));
            self.press(self.name(), PointerEventButton::Right);
            assert_eq!(looks.get(), 1);
            self.desk.lists(&self.window, &self.cameras.list().unwrap());
            settle();
        }

        fn name(&self) -> &'static str {
            if there(&self.window, OFF).is_some() {
                OFF
            } else {
                ON
            }
        }

        fn is(&self, stand: Stand) {
            self.desk.shows(&self.window, &stand);
            settle();
        }

        /// Which camera was asked for.
        fn asked(&mut self) -> Option<CameraId> {
            match self.asked.try_recv() {
                Ok(Ask::Film(press, _)) => match press.what().source {
                    Source::Camera(id) => Some(id),
                    other => panic!("{other:?}"),
                },
                Ok(other) => panic!("{other:?}"),
                Err(_) => None,
            }
        }

        /// Which one the menu has a check on.
        fn checked(&self) -> Vec<SharedString> {
            let rows = MyCamera::get(&self.window).get_cameras();
            rows.iter().filter(|row| row.on).map(|row| row.text).collect()
        }
    }

    fn live(id: u64) -> Stand {
        let source = Source::Camera(CameraId(id));
        Stand::Live(source, Choice::default(), Sound::off())
    }

    #[test]
    fn a_press_turns_it_on_and_another_one_off() {
        let mut made = made();
        assert!(there(&made.window, OFF).is_none());
        made.click(ON);
        assert_eq!(made.asked(), Some(CameraId(0)), "none was chosen yet");
        made.is(Stand::Starting);
        let button = &places(&made.window, ON)[0];
        assert_eq!(button.accessible_enabled(), Some(false));
        assert_eq!(button.accessible_description().unwrap(), "Starting");
        made.click(ON);
        assert_eq!(made.asked(), None);
        made.is(live(1));
        assert_eq!(places(&made.window, OFF)[0].accessible_checked(), Some(true));
        made.click(OFF);
        assert!(matches!(made.asked.try_recv(), Ok(Ask::Stop)));
        made.is(Stand::Not);
        assert!(there(&made.window, ON).is_some());
        assert_eq!(made.cameras.opened(), 0, "that's the other side's");
    }

    /// One choice for my camera and my screen, and no camera: choosing one is something else.
    #[test]
    fn its_menus_have_home_preview_which_turns_no_camera_on() {
        let mut made = made();
        let turned = Rc::new(Cell::new(0));
        let count = turned.clone();
        Sharing::get(&made.window).on_turn_preview(move || count.set(count.get() + 1));
        made.menu();
        made.click("Home preview");
        assert_eq!((turned.get(), made.asked()), (1, None));
        assert!(there(&made.window, "Home preview").is_some(), "the menu stays");
        assert_eq!(made.checked(), ["Desk camera"]);
    }

    /// On the empty stage choosing a camera turns it on.
    #[test]
    fn the_empty_stages_list_has_home_preview_which_turns_no_camera_on() {
        let mut stage = Stage::new();
        let turned = Rc::new(Cell::new(0));
        let count = turned.clone();
        Sharing::get(&stage.made.window).on_turn_preview(move || count.set(count.get() + 1));
        stage.rests_on_it();
        settle();
        stage.made.click("Home preview");
        assert_eq!((turned.get(), stage.made.asked()), (1, None));
        assert!(stage.is_open(), "and the list stays");
        assert_eq!(stage.made.desk.kept(), Kept::default());
    }

    #[test]
    fn the_empty_stages_button_does_the_same_beside_share() {
        let mut made = made();
        MyCamera::get(&made.window).on_look(|| {});
        let stage = |name: &str| places(&made.window, name).pop().expect(name);
        made.press_on(&stage(ON), PointerEventButton::Left);
        assert!(matches!(made.asked.try_recv(), Ok(Ask::Film(press, Else::First))
            if press.what().source == Source::Camera(CameraId(0))));

        // It says that it starts in its own place, and Share stays where it was.
        let before = stage("Share my screen").absolute_position();
        made.is(Stand::Starting);
        let starting = stage("Starting");
        assert_eq!(starting.accessible_enabled(), Some(false));
        made.press_on(&starting, PointerEventButton::Left);
        assert!(made.asked.try_recv().is_err());
        assert_eq!(stage("Share my screen").absolute_position(), before);
        assert_eq!(stage("Share my screen").accessible_enabled(), Some(true));

        made.is(live(1));
        made.press_on(&stage(OFF), PointerEventButton::Left);
        assert!(matches!(made.asked.try_recv(), Ok(Ask::Stop)));

        made.is(Stand::Not);
        let sharing = Sharing::get(&made.window);
        sharing.set_can(false);
        settle();
        let waits = stage(ON);
        assert_eq!(waits.accessible_enabled(), Some(false));
        assert_eq!(
            waits.accessible_description().unwrap(),
            "Waiting for the room's video"
        );
        made.press_on(&waits, PointerEventButton::Left);
        assert!(made.asked.try_recv().is_err());
    }

    #[test]
    fn the_empty_stages_two_buttons_are_centred_and_stack_only_where_they_dont_fit() {
        let made = made();
        for (width, height, beside) in [
            (1280.0, 720.0, true),
            (1920.0, 1080.0, true),
            (420.0, 720.0, false),
        ] {
            let size = slint::LogicalSize::new(width, height);
            made.window.window().set_size(size);
            crate::Watching::get(&made.window).set_folded(!beside);
            settle();
            let edges = |name: &str| {
                let piece = places(&made.window, name).pop().expect(name);
                let (at, size) = (piece.absolute_position(), piece.size());
                [at.x, at.y, at.x + size.width, at.y + size.height]
            };
            let [title, share, camera] = ["No one is sharing", "Share my screen", ON].map(edges);
            let middle = |left: f32, right: f32| (left + right) / 2.0;
            let of_title = middle(title[0], title[2]);
            let near = |one: f32, other: f32| (one - other).abs() < 1.5;
            assert!(near(share[3] - share[1], camera[3] - camera[1]), "as tall");
            if beside {
                assert_eq!(share[1], camera[1], "{width}");
                assert!(camera[2] < share[0], "in the order they have among my controls");
                assert!(near(middle(camera[0], share[2]), of_title), "{width}");
            } else {
                assert!(camera[3] < share[1], "{width}");
                assert!(
                    near(middle(share[0], share[2]), of_title)
                        && near(middle(camera[0], camera[2]), of_title)
                );
            }
        }
    }

    /// The empty stage's button and its list, with a mouse that only moves until it's told to press.
    struct Stage {
        made: Made,
        looks: Rc<Cell<u32>>,
    }

    impl Stage {
        fn new() -> Self {
            let made = made();
            let size = slint::LogicalSize::new(1280.0, 720.0);
            let window = made.window.window();
            window.set_size(size);
            window.dispatch_event(WindowEvent::Resized { size });
            settle();
            let looks = Rc::new(Cell::new(0));
            let (counted, desk) = (looks.clone(), made.desk.clone());
            let (cameras, here) = (made.cameras.clone(), made.window.as_weak());
            // A test's window has no loop for the thread's answer.
            MyCamera::get(&made.window).on_look(move || {
                counted.set(counted.get() + 1);
                desk.lists(&here.unwrap(), &cameras.list().unwrap());
            });
            Self { made, looks }
        }

        /// Left, top, right and bottom.
        fn button(&self) -> [f32; 4] {
            edges(&places(&self.made.window, ON).pop().unwrap())
        }

        fn moves(&self, x: f32, y: f32) {
            let position = LogicalPosition::new(x, y);
            let window = self.made.window.window();
            window.dispatch_event(WindowEvent::PointerMoved { position });
            waits(20);
        }

        fn rests_on_it(&self) {
            let [left, top, right, bottom] = self.button();
            self.moves((left + right) / 2.0, (top + bottom) / 2.0);
        }

        fn key(&self, key: Key) {
            let text: SharedString = key.into();
            let window = self.made.window.window();
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
            settle();
        }

        fn is_open(&self) -> bool {
            there(&self.made.window, "Cameras").is_some()
        }
    }

    fn edges(piece: &ElementHandle) -> [f32; 4] {
        let (at, size) = (piece.absolute_position(), piece.size());
        [at.x, at.y, at.x + size.width, at.y + size.height]
    }

    fn waits(ms: u64) {
        (0..ms / 10).for_each(|_| mock_elapsed_time(Duration::from_millis(10)));
    }

    /// Security: what the mouse does without a press never gets a camera (#465).
    #[test]
    fn hovering_and_listing_never_ask_for_a_camera() {
        let mut stage = Stage::new();
        for _ in 0..3 {
            stage.rests_on_it();
            settle();
            assert!(stage.is_open());
            // Over each of them, and away.
            for name in ["Desk camera", "Door camera"] {
                let [left, top, right, bottom] = edges(&there(&stage.made.window, name).unwrap());
                stage.moves((left + right) / 2.0, (top + bottom) / 2.0);
                settle();
            }
            stage.moves(5.0, 5.0);
            settle();
            assert!(!stage.is_open());
        }
        assert_eq!(stage.looks.get(), 3);
        assert!(stage.made.asked.try_recv().is_err(), "nothing was pressed");
        assert_eq!(stage.made.cameras.opened(), 0);
        assert_eq!(stage.made.desk.kept(), Kept::default(), "nor chosen");
    }

    #[test]
    fn the_list_waits_a_moment_and_stays_while_the_mouse_goes_to_it() {
        let stage = Stage::new();
        let [left, _, _, bottom] = stage.button();
        stage.rests_on_it();
        waits(60);
        assert!(!stage.is_open(), "the mouse may only be passing");
        waits(100);
        assert!(stage.is_open());
        settle();
        let door = edges(&there(&stage.made.window, "Door camera").unwrap());
        assert!(door[1] > bottom, "under the button");
        let list = edges(&there(&stage.made.window, "Cameras").unwrap());
        assert!((list[0] - left).abs() < 1.0, "from its left edge");

        // The space between them is part of the way.
        stage.moves(left + 40.0, bottom + 3.0);
        settle();
        assert!(stage.is_open());
        stage.moves(left + 40.0, door[1] + 5.0);
        settle();
        assert!(stage.is_open());
        // Off it for less than it waits, and back.
        stage.moves(5.0, 5.0);
        waits(120);
        stage.rests_on_it();
        settle();
        assert!(stage.is_open());
        stage.moves(5.0, 5.0);
        waits(120);
        assert!(stage.is_open());
        waits(400);
        assert!(!stage.is_open());
    }

    #[test]
    fn a_press_on_one_turns_that_one_on_and_the_button_keeps_to_it() {
        let mut stage = Stage::new();
        stage.rests_on_it();
        settle();
        assert_eq!(stage.made.checked(), ["Desk camera"]);
        stage.made.click("Door camera");
        // Pointed out, so it's that one or none.
        assert!(
            matches!(stage.made.asked.try_recv(), Ok(Ask::Film(press, Else::No))
            if press.what().source == Source::Camera(CameraId(2)))
        );
        assert!(stage.made.asked.try_recv().is_err(), "once");
        assert_eq!(stage.made.desk.kept().camera, 2);
        stage.made.is(Stand::Starting);
        assert!(!stage.is_open());

        // It couldn't be had. The list has the check on it, and the button starts with it.
        stage.moves(5.0, 5.0);
        stage.made.is(Stand::Not);
        stage.rests_on_it();
        settle();
        assert_eq!(stage.made.checked(), ["Door camera"]);
        let button = places(&stage.made.window, ON).pop().unwrap();
        stage.made.press_on(&button, PointerEventButton::Left);
        assert_eq!(
            stage.made.asked(),
            Some(CameraId(2)),
            "also while the list is open"
        );
    }

    #[test]
    fn the_down_arrow_opens_the_list_and_escape_closes_it() {
        let mut stage = Stage::new();
        let button = places(&stage.made.window, ON).pop().unwrap();
        stage.made.press_on(&button, PointerEventButton::Left);
        assert_eq!(stage.made.asked(), Some(CameraId(0)));
        // The mouse opened it.
        assert!(stage.is_open());
        stage.key(Key::Escape);
        assert!(!stage.is_open());
        settle();
        assert!(!stage.is_open(), "not again until the mouse has left");
        stage.moves(5.0, 5.0);
        settle();

        stage.key(Key::DownArrow);
        assert!(stage.is_open());
        assert_eq!(places(&stage.made.window, "Cameras").len(), 1);
        stage.key(Key::Escape);
        assert!(!stage.is_open());
        assert!(stage.made.asked.try_recv().is_err());
        stage.key(Key::DownArrow);
        stage.key(Key::DownArrow);
        stage.key(Key::Return);
        assert_eq!(stage.made.asked(), Some(CameraId(2)));
        assert!(!stage.is_open());
    }

    #[test]
    fn off_the_mouse_opens_nothing_and_with_no_camera_the_list_says_so() {
        let mut stage = Stage::new();
        let sharing = Sharing::get(&stage.made.window);
        sharing.set_can(false);
        settle();
        stage.rests_on_it();
        settle();
        assert!(!stage.is_open() && stage.looks.get() == 0);
        sharing.set_can(true);
        stage.made.cameras.has(&[]);
        stage.moves(5.0, 5.0);
        stage.rests_on_it();
        settle();
        stage.made.click("No camera was found");
        assert!(stage.made.asked.try_recv().is_err());
        // Pressing beside it isn't kept from anything else.
        let share = places(&stage.made.window, "Share my screen").pop().unwrap();
        stage.made.press_on(&share, PointerEventButton::Left);
        assert_eq!(Sharing::get(&stage.made.window).get_asked(), 1);
    }

    #[test]
    fn without_the_rooms_video_it_waits_and_one_thats_on_can_still_be_turned_off() {
        let mut made = made();
        Sharing::get(&made.window).set_can(false);
        settle();
        let button = there(&made.window, ON).unwrap();
        assert_eq!(button.accessible_enabled(), Some(false));
        made.click(ON);
        assert_eq!(made.asked(), None);
        made.is(live(1));
        made.click(OFF);
        assert!(matches!(made.asked.try_recv(), Ok(Ask::Stop)));
    }

    #[test]
    fn choosing_one_is_for_the_next_time_and_changes_the_one_thats_on() {
        let mut made = made();
        made.menu();
        assert!(there(&made.window, "Cameras").is_some());
        assert_eq!(made.checked(), ["Desk camera"]);
        made.click("Door camera");
        assert_eq!(made.asked(), None, "choosing turns nothing on");
        assert!(there(&made.window, "Door camera").is_none(), "it closed");
        made.click(ON);
        assert_eq!(made.asked(), Some(CameraId(2)));

        made.is(live(2));
        made.menu();
        assert_eq!(made.checked(), ["Door camera"]);
        made.click("Door camera");
        assert_eq!(made.asked(), None, "it's the one that's on");
        made.menu();
        made.click("Desk camera");
        assert_eq!(made.asked(), Some(CameraId(1)));
        assert_eq!(made.desk.kept().camera, 1);

        // It isn't there any more: the first one is used, and the choice waits for it to be back.
        made.desk.keep(2);
        made.is(Stand::Not);
        made.cameras.has(&["Desk camera"]);
        made.menu();
        assert_eq!(made.checked(), ["Desk camera"]);
        assert_eq!(made.desk.kept().camera, 2);
        fs::write(made.folder.path().join("camera.json"), "broken").unwrap();
        assert_eq!(made.desk.kept(), Kept::default());
    }

    #[test]
    fn with_none_the_menu_says_so_and_the_keyboard_opens_it_too() {
        let made = made();
        made.cameras.has(&[]);
        made.menu();
        let none = there(&made.window, "No camera was found").unwrap();
        assert_eq!(none.accessible_enabled(), Some(false));
        let window = made.window.window();
        let key = |key: Key| {
            let text: SharedString = key.into();
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
            settle();
        };
        key(Key::Escape);
        assert!(there(&made.window, "No camera was found").is_none());
        // The press left the keyboard on the button.
        let looks = Rc::new(Cell::new(0));
        let counted = looks.clone();
        MyCamera::get(&made.window).on_look(move || counted.set(counted.get() + 1));
        key(Key::Menu);
        assert_eq!(looks.get(), 1);
    }

    #[test]
    fn five_buttons_fit_in_a_row_and_one_over_the_other() {
        let made = made();
        for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
            crate::Watching::get(&made.window).set_folded(false);
            made.window
                .window()
                .set_size(slint::LogicalSize::new(width, height));
            settle();
            // The empty stage has these too, and the room's bar.
            let place = |name: &str| {
                let piece = held(&made.window, "PeopleColumn", name).expect(name);
                (piece.absolute_position(), piece.size())
            };
            let all = || {
                [
                    "Unmute microphone",
                    "Mute sound",
                    ON,
                    "Share my screen",
                    "Leave room",
                ]
                .map(place)
            };
            let row = all();
            assert!(row.iter().all(|one| one.0.y == row[4].0.y), "{row:?}");
            let gaps: Vec<_> = row
                .windows(2)
                .map(|two| two[1].0.x - two[0].0.x - two[0].1.width)
                .collect();
            assert!(
                gaps.iter().all(|gap| *gap > 4.0),
                "{gaps:?} in a window of {width}"
            );
            // The way out is apart from the others, which are evenly spread.
            assert!(
                (gaps[0] - gaps[1]).abs() < 1.5 && (gaps[1] - gaps[2]).abs() < 1.5,
                "{gaps:?}"
            );
            assert!(row[0].0.x > places(&made.window, "People in Sofá")[0].absolute_position().x);

            crate::Watching::get(&made.window).set_folded(true);
            settle();
            // One button for both, and I'm among the others.
            assert!(held(&made.window, "PeopleColumn", ON).is_none());
            let names = [
                "Unmute microphone",
                "Mute sound",
                "Share a screen or a camera",
                "Leave room",
            ];
            let column = names.map(place);
            let middle = |one: &(slint::LogicalPosition, slint::LogicalSize)| one.0.x + one.1.width / 2.0;
            for two in column.windows(2) {
                assert!((middle(&two[0]) - middle(&two[1])).abs() < 1.0);
                assert!(two[0].0.y + two[0].1.height <= two[1].0.y);
            }
            let last = column.last().unwrap();
            assert!(last.0.y + last.1.height <= height);
            let me = place(", your menu");
            assert!(me.0.y < height / 2.0, "{} in a window of {height}", me.0.y);
        }
    }

    #[test]
    fn my_camera_counts_as_streaming_for_who_may_speak_while_its_on() {
        let made = made();
        let screen = Sending {
            screen: true,
            camera: false,
        };
        made.desk.sends.send_replace(screen);
        let live = Stand::Live(Source::Camera(CameraId(1)), Choice::default(), Sound::off());
        for (stand, camera) in [(Stand::Starting, false), (live, true), (Stand::Not, false)] {
            made.is(stand.clone());
            // My screen's side is left as it is.
            assert_eq!(
                *made.desk.sends.borrow(),
                Sending { camera, ..screen },
                "{stand:?}"
            );
        }
    }
}
