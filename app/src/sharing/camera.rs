//! My camera's button: on, off, and which one. What it sends is `sharer.rs`'s, as for my screen.
use super::{
    CameraDoor, Say, follow,
    sharer::{Ask, Stand},
};
use crate::{AppWindow, Entry, EntryKind, MyCamera, SharingStand, place};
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
    camera::{Camera, Cameras},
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
}

/// The button, and what its `Sharer` says back. My voice may go with it, so `sends` hears of it.
pub(super) fn connect(
    window: &AppWindow,
    desk: Desk,
    door: CameraDoor,
    sends: watch::Sender<Sending>,
    toasts: ToastLine,
) {
    let CameraDoor { stands, mut said } = door;
    let desk = Rc::new(desk);
    desk.listen(window);
    let here = window.as_weak();
    follow(stands, move |stand| {
        if let Some(window) = here.upgrade() {
            desk.shows(&window, *stand);
        }
        let live = matches!(stand, Stand::Live(..));
        crate::awake::filming(live);
        sends.send_modify(|sends| sends.camera = live);
    });
    slint::spawn_local(async move {
        while let Some(say) = said.recv().await {
            match say {
                Say::Note(words) => toasts.note(words),
                Say::Bad(words) => toasts.bad(words),
                Say::Ended(_) => toasts.note(TURNED_OFF.to_owned()),
            }
        }
    })
    .expect("the window's thread is this one");
}

impl Desk {
    pub fn listen(self: &Rc<Self>, window: &AppWindow) {
        let mine = MyCamera::get(window);
        let desk = self.clone();
        mine.on_turn_on(move || desk.asks_for(CameraId(desk.kept().camera)));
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
                desk.asks_for(CameraId(id));
            }
        });
    }

    /// It was pressed just now, in the room I'm in.
    fn asks_for(&self, camera: CameraId) {
        let shown = Shown {
            source: Source::Camera(camera),
            sound: Sound { on: false },
        };
        let press = self.gate.press(shown, &self.news.borrow().stay);
        let _ = self.asks.send(Ask::Share(press, xove_core::camera::SENT));
    }

    pub fn shows(&self, window: &AppWindow, stand: Stand) {
        self.on.set(match stand {
            Stand::Live(Source::Camera(id), ..) => Some(id),
            _ => None,
        });
        MyCamera::get(window).set_stand(match stand {
            Stand::Not => SharingStand::None,
            Stand::Starting => SharingStand::Starting,
            Stand::Live(..) => SharingStand::Live,
        });
    }

    /// The cameras there are now, for the menu that opens with them. None is opened for it.
    fn look(self: &Rc<Self>, here: Weak<AppWindow>) {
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

    fn lists(&self, window: &AppWindow, list: &[Camera]) {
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
        let mine = MyCamera::get(window);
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
        Sharing,
        sharing::tests::{in_a_room, settle, there},
    };
    use i_slint_backend_testing::ElementHandle;
    use slint::{
        LogicalPosition, Model, SharedString,
        platform::{Key, PointerEventButton, WindowEvent},
    };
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
            self.desk.shows(&self.window, stand);
            settle();
        }

        /// Which camera was asked for.
        fn asked(&mut self) -> Option<CameraId> {
            match self.asked.try_recv() {
                Ok(Ask::Share(press, choice)) => {
                    assert_eq!(choice, xove_core::camera::SENT);
                    match press.what().source {
                        Source::Camera(id) => Some(id),
                        other => panic!("{other:?}"),
                    }
                }
                Ok(Ask::Stop) => panic!("it was turned off"),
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
        Stand::Live(source, Choice::default(), Sound { on: false })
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

    #[test]
    fn the_empty_stages_button_does_the_same_beside_share() {
        let mut made = made();
        let stage = |name: &str| places(&made.window, name).pop().expect(name);
        made.press_on(&stage(ON), PointerEventButton::Left);
        assert!(matches!(made.asked.try_recv(), Ok(Ask::Share(press, _))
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

    #[test]
    fn the_arrow_in_the_empty_stages_button_chooses_a_camera_and_turns_none_on() {
        let mut made = made();
        const ARROW: &str = "Choose the camera";
        let looks = Rc::new(Cell::new(0));
        let counted = looks.clone();
        MyCamera::get(&made.window).on_look(move || counted.set(counted.get() + 1));
        let edges = |piece: ElementHandle| {
            let (at, size) = (piece.absolute_position(), piece.size());
            [at.x, at.y, at.x + size.width, at.y + size.height]
        };
        let arrow = edges(there(&made.window, ARROW).unwrap());
        let button = edges(places(&made.window, ON).pop().unwrap());
        assert!(button[0] < arrow[0] && arrow[2] < button[2] && button[1] < arrow[1] && arrow[3] < button[3]);

        made.click(ARROW);
        assert_eq!(looks.get(), 1);
        assert!(
            made.asked.try_recv().is_err(),
            "it's not a press on the button around it"
        );
        made.desk.lists(&made.window, &made.cameras.list().unwrap());
        settle();
        assert_eq!(made.checked(), ["Desk camera"]);
        assert_eq!(
            places(&made.window, "Cameras").len(),
            1,
            "only where it was asked for"
        );
        let door = edges(there(&made.window, "Door camera").unwrap());
        assert!(
            door[1] > button[3] && door[0] >= button[0] - 1.0,
            "under the button"
        );
        made.click("Door camera");
        assert!(made.asked.try_recv().is_err(), "choosing turns nothing on");
        assert_eq!(made.desk.kept().camera, 2);
        assert!(there(&made.window, "Door camera").is_none(), "it closed");

        made.is(Stand::Starting);
        assert_eq!(
            there(&made.window, ARROW).unwrap().accessible_enabled(),
            Some(false)
        );
        made.is(Stand::Not);
        made.press_on(&places(&made.window, ON)[1], PointerEventButton::Left);
        assert_eq!(made.asked(), Some(CameraId(2)));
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
            // The empty stage has a Share of its own, farther to the right.
            let place = |name: &str| {
                let piece = &places(&made.window, name)[0];
                (piece.absolute_position(), piece.size())
            };
            let buttons = || [ON, "Share my screen", "Exit room"].map(place);
            let [camera, share, out] = buttons();
            assert_eq!([camera.0.y, share.0.y], [out.0.y; 2]);
            assert!(camera.0.x + camera.1.width < share.0.x && share.0.x + share.1.width < out.0.x);
            // The microphone's and the headphones' come before it, as wide and as far apart.
            let people = place("People in Sofá").0;
            let first = camera.0.x - 2.0 * (share.0.x - camera.0.x);
            assert!(first > people.x, "{first} in a window of {width}");

            crate::Watching::get(&made.window).set_folded(true);
            settle();
            let [camera, share, out] = buttons();
            assert_eq!([camera.0.x, share.0.x], [out.0.x; 2]);
            assert!(camera.0.y + camera.1.height < share.0.y && share.0.y + share.1.height < out.0.y);
            assert!(out.0.y + out.1.height <= height);
            let me = place(", your menu");
            let first = camera.0.y - 2.0 * (share.0.y - camera.0.y);
            // I go up with them: there has to be room for the room's own picture and someone over me.
            let up = me.0.y - (camera.0.y - first);
            assert!(up > 4.0 * me.1.height, "{up} in a window of {height}");
        }
    }
}
