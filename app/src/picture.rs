//! Placing my picture: the photo behind the circle, the ones used before, and what the API makes of it.
use crate::{
    AppWindow, MyProfile, PictureEditor, Placed, ProfileView, RecentPhoto, choose_file, frame::Frame,
    join::words, photo,
};
use slint::{
    ComponentHandle, Global, Image, ModelRc, SharedString, VecModel, Weak, winit_030::WinitWindowAccessor,
};
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use tokio::{runtime::Handle, task::spawn_blocking};
use xove_core::{
    api::{Api, Problem},
    crop::{self, Crop, FRAME, Photo, View},
    live::Core,
    profile::{FileKind, Recent},
};
use xove_design::Picture;

const NOT_SAVED: &str = "Couldn't save the image. Try again.";
const NOT_LOADED: &str = "Couldn't load the image. Try again.";
/// The window tells a turn of the wheel in fewer pixels than a browser does, and the zoom is made for a browser's.
const WHEEL: f64 = 100.0 / 60.0;

/// Where the photo came from, so it's sent only once.
#[derive(Clone)]
enum From {
    File(Vec<u8>, FileKind),
    Used(String),
}

struct Open {
    from: From,
    size: Photo,
    shown: Picture,
    view: View,
    /// How it was when it opened. None for a new one, which is always there to save.
    was: Option<Crop>,
}

impl Open {
    fn crop(&self) -> Crop {
        self.size.crop(self.view)
    }

    fn changed(&self) -> bool {
        self.was != Some(self.crop())
    }

    fn placed(&self) -> Placed {
        let [width, height] = self.size.drawn(self.view.zoom);
        Placed {
            width: width as f32,
            height: height as f32,
            x: (self.view.x / FRAME) as f32,
            y: (self.view.y / FRAME) as f32,
        }
    }
}

#[derive(Default)]
struct Editor {
    open: Option<Open>,
    recent: Vec<(Recent, Picture)>,
    /// Counts what was opened and closed: an answer for something that's gone is dropped.
    turn: u32,
}

/// Everything here is on the window's thread. What takes time is done on `work`.
#[derive(Clone)]
struct Desk {
    window: Weak<AppWindow>,
    editor: Rc<RefCell<Editor>>,
    work: Handle,
    api: Api,
    core: Core,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let desk = Desk {
        window: window.as_weak(),
        editor: Rc::default(),
        work: work.clone(),
        api: api.clone(),
        core: core.clone(),
    };
    let screen = PictureEditor::get(window);
    let here = desk.clone();
    MyProfile::get(window).on_place_picture(move || here.start());
    let here = desk.clone();
    screen.on_choose(move || here.later(Desk::choose));
    let here = desk.clone();
    screen.on_pick(move |index| here.pick(index as usize));
    let here = desk.clone();
    screen.on_moved(move |x, y| {
        here.place(|open| View {
            x: open.view.x + f64::from(x) * FRAME,
            y: open.view.y + f64::from(y) * FRAME,
            ..open.view
        });
    });
    let here = desk.clone();
    screen.on_wheel(move |pixels, x, y| {
        let at = [x, y].map(|at| f64::from(at) * FRAME);
        here.place(|open| {
            let zoom = crop::wheel(open.view.zoom, f64::from(pixels) * WHEEL);
            open.size.zoomed(open.view, zoom, at)
        });
    });
    let here = desk.clone();
    screen.on_zoom_to(move |zoom| here.place(|open| open.size.zoomed(open.view, zoom.into(), [0.0; 2])));
    let here = desk.clone();
    screen.on_save(move || here.later(Desk::save));
    let here = desk.clone();
    screen.on_remove(move || here.later(Desk::remove));
    screen.on_cancel(move || desk.close());
}

impl Desk {
    fn later<F: Future<Output = ()> + 'static>(&self, what: impl FnOnce(Self) -> F) {
        slint::spawn_local(what(self.clone())).expect("the window's thread is this one");
    }

    fn screen(&self, change: impl FnOnce(&AppWindow, &PictureEditor)) {
        if let Some(window) = self.window.upgrade() {
            change(&window, &PictureEditor::get(&window));
        }
    }

    fn say(&self, problem: impl Into<SharedString>) {
        self.screen(|_, screen| screen.set_failed(problem.into()));
    }

    /// Opens on the picture in use, where it was left.
    fn start(&self) {
        self.show(None);
        self.screen(|window, screen| {
            let has_one = MyProfile::get(window).get_has_photo();
            screen.set_in_use(has_one);
            screen.set_busy(has_one);
            screen.set_failed(SharedString::default());
            MyProfile::get(window).set_view(ProfileView::Picture);
            self.later(move |desk| desk.load(has_one));
        });
    }

    /// The ones used before, and the one in use.
    async fn load(self, open: bool) {
        let turn = self.editor.borrow().turn;
        self.read_recent().await;
        if !open || self.editor.borrow().turn != turn {
            return;
        }
        let used = {
            let editor = self.editor.borrow();
            editor.recent.iter().position(|(recent, _)| recent.in_use)
        };
        match used {
            Some(index) => self.pick(index),
            None => self.screen(|_, screen| screen.set_busy(false)),
        }
    }

    async fn read_recent(&self) {
        let api = self.api.clone();
        let reading = self.work.spawn(async move {
            let mut all = Vec::new();
            for recent in api.recent_pictures().await? {
                let bytes = api.picture(&recent.cut).await?;
                let opened = spawn_blocking(move || photo::open(&bytes)).await;
                if let Ok(Ok(opened)) = opened {
                    all.push((recent, opened.shown));
                }
            }
            Ok::<_, Problem>(all)
        });
        // Without them there's still a file to choose.
        if let Ok(Ok(recent)) = reading.await {
            self.editor.borrow_mut().recent = recent;
            self.show_recent();
        }
    }

    fn show_recent(&self) {
        let editor = self.editor.borrow();
        let chosen = |recent: &Recent| matches!(&editor.open, Some(Open { from: From::Used(code), .. }) if *code == recent.code);
        let all = editor.recent.iter().map(|(recent, cut)| RecentPhoto {
            picture: Image::from_rgba8_premultiplied(cut.clone()),
            chosen: chosen(recent),
        });
        let all = ModelRc::new(VecModel::from_iter(all));
        self.screen(|_, screen| screen.set_recent(all));
    }

    /// Another photo, or none, takes the place of the one that's there.
    fn show(&self, open: Option<Open>) {
        {
            let mut editor = self.editor.borrow_mut();
            editor.turn += 1;
            editor.open = open;
            let photo = editor.open.as_ref().map(|open| open.shown.clone());
            let photo = photo.map(Image::from_rgba8_premultiplied).unwrap_or_default();
            let most = editor.open.as_ref().map_or(1.0, |open| open.size.most());
            self.screen(|_, screen| {
                screen.set_photo(photo);
                screen.set_most(most as f32);
            });
        }
        self.show_place();
        self.show_recent();
    }

    fn show_place(&self) {
        let editor = self.editor.borrow();
        self.screen(|_, screen| {
            let open = editor.open.as_ref();
            screen.set_zoom(open.map_or(1.0, |open| open.view.zoom as f32));
            screen.set_changed_it(open.is_some_and(Open::changed));
            if let Some(open) = open {
                screen.set_placed(open.placed());
            }
        });
    }

    fn place(&self, to: impl FnOnce(&Open) -> View) {
        if let Some(open) = &mut self.editor.borrow_mut().open {
            open.view = open.size.within(to(open));
        }
        self.show_place();
    }

    async fn choose(self) {
        let owner = self.window.upgrade().and_then(|window| {
            let frame = window.window().with_winit_window(Frame::of);
            frame.flatten()
        });
        let Some(owner) = owner else { return };
        let turn = self.editor.borrow().turn;
        self.screen(|_, screen| screen.set_busy(true));
        let path = choose_file::picture(owner.address()).await;
        if let Some(path) = path
            && self.editor.borrow().turn == turn
        {
            self.say("");
            match self.read(path).await {
                Ok(open) if self.editor.borrow().turn == turn => self.show(Some(open)),
                Ok(_) => {}
                Err(why) => self.say(why),
            }
        }
        self.screen(|_, screen| screen.set_busy(false));
    }

    async fn read(&self, path: PathBuf) -> Result<Open, &'static str> {
        let reading = self.work.spawn_blocking(move || {
            let bytes = photo::file(&path)?;
            photo::open(&bytes).map(|opened| (bytes, opened))
        });
        let (bytes, opened) = reading.await.map_err(|_| photo::NOT_READ)??;
        Ok(Open {
            from: From::File(bytes, opened.kind),
            size: opened.size,
            shown: opened.shown,
            view: View::START,
            was: None,
        })
    }

    /// One used before, where it was left.
    fn pick(&self, index: usize) {
        let recent = self
            .editor
            .borrow()
            .recent
            .get(index)
            .map(|(recent, _)| recent.clone());
        let Some(recent) = recent else { return };
        self.screen(|_, screen| screen.set_busy(true));
        self.say("");
        self.later(|desk| async move {
            let (turn, api, address) = (
                desk.editor.borrow().turn,
                desk.api.clone(),
                recent.original.clone(),
            );
            let reading = desk.work.spawn(async move {
                let bytes = api.picture(&address).await.ok()?;
                spawn_blocking(move || photo::open(&bytes)).await.ok()?.ok()
            });
            let opened = reading.await.ok().flatten();
            if desk.editor.borrow().turn != turn {
                return;
            }
            match opened {
                Some(opened) => desk.show(Some(Open {
                    from: From::Used(recent.code),
                    view: opened.size.view(recent.crop),
                    // Another one than the one in use is there to save as it is.
                    was: recent
                        .in_use
                        .then(|| opened.size.crop(opened.size.view(recent.crop))),
                    size: opened.size,
                    shown: opened.shown,
                })),
                None => desk.say(NOT_LOADED),
            }
            desk.screen(|_, screen| screen.set_busy(false));
        });
    }

    async fn save(self) {
        let (from, crop, face) = {
            let editor = self.editor.borrow();
            let Some(open) = &editor.open else { return };
            let crop = open.crop();
            (open.from.clone(), crop, photo::cut(&open.shown, open.size, crop))
        };
        self.say("");
        self.screen(|_, screen| {
            screen.set_busy(true);
            screen.set_saving(true);
        });
        let api = self.api.clone();
        let saving = self.work.spawn(async move {
            match from {
                From::File(bytes, kind) => api.send_picture(bytes.into(), kind, crop).await,
                From::Used(code) => api.cut_picture(&code, crop).await,
            }
        });
        let answer = saving.await.unwrap_or(Err(Problem::NotReached));
        self.screen(|_, screen| {
            screen.set_busy(false);
            screen.set_saving(false);
        });
        match answer {
            Ok(_) => {
                self.has(face);
                self.close();
            }
            Err(problem) => self.failed(problem),
        }
    }

    async fn remove(self) {
        self.say("");
        self.screen(|_, screen| screen.set_busy(true));
        let api = self.api.clone();
        let removing = self.work.spawn(async move { api.remove_picture().await });
        let answer = removing.await.unwrap_or(Err(Problem::NotReached));
        self.screen(|_, screen| screen.set_busy(false));
        match answer {
            Ok(_) => {
                self.has(None);
                self.show(None);
                self.read_recent().await;
            }
            Err(problem) => self.failed(problem),
        }
    }

    /// My face from now on, on every screen of mine.
    fn has(&self, face: Option<Picture>) {
        self.screen(|window, screen| {
            let has_one = face.is_some();
            let mut person = window.get_person();
            person.picture = face.map(Image::from_rgba8_premultiplied).unwrap_or_default();
            window.set_person(person);
            screen.set_in_use(has_one);
            MyProfile::get(window).set_has_photo(has_one);
        });
    }

    fn failed(&self, problem: Problem) {
        if problem == Problem::SignedOut {
            self.core.session_ended();
        }
        self.say(words(problem, NOT_SAVED));
    }

    /// Back to the profile. What was being placed is forgotten once it's out of sight.
    fn close(&self) {
        self.editor.borrow_mut().turn += 1;
        self.screen(|window, _| MyProfile::get(window).set_view(ProfileView::Form));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theres_something_to_save_once_its_another_photo_or_another_place() {
        let size = Photo {
            width: 3000,
            height: 2000,
        };
        let crop = Crop {
            x: 900,
            y: 300,
            w: 1200,
            h: 1200,
        };
        let mut open = Open {
            from: From::Used("P1".into()),
            size,
            shown: Picture::new(1, 1),
            view: size.view(crop),
            was: Some(crop),
        };
        assert!(!open.changed());
        open.view.x += 40.0;
        assert!(open.changed());
        open.view.x -= 40.0;
        open.was = None;
        assert!(open.changed(), "a new one");
        open.view = View::START;
        let placed = open.placed();
        assert_eq!((placed.width, placed.height, placed.x), (1.5, 1.0, 0.0));
    }
}
