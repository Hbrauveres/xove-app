//! Placing my picture, or my banner's image: the photo behind its frame, the ones used before, and what the API makes of
//! it.
use crate::{
    AppWindow, MyProfile, PictureEditor, ProfileView, RecentPhoto, Scene,
    join::words,
    photo,
    placing::{Placing, from_file},
};
use slint::{ComponentHandle, Global, Image, Model, ModelRc, SharedString, VecModel, Weak};
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};
use tokio::{runtime::Handle, task::spawn_blocking};
use xove_core::{
    api::{Api, Problem},
    crop::{Crop, Framed, Photo},
    live::Core,
    now::{Banner, Me},
    profile::{FileKind, Kind, Profile, Recent},
    room::Code,
    whole_profile::NewImage,
};
use xove_design::{Picture, ToastLine};

const NOT_SAVED: &str = "Couldn't save the picture. Try again.";
const NOT_REMOVED: &str = "Couldn't remove the picture. Try again.";
const NOT_LOADED: &str = "Couldn't load the picture. Try again.";
/// Where the photo came from, so it's sent only once.
#[derive(Clone)]
enum From {
    File(Vec<u8>, FileKind),
    Used(String),
}

/// One that's being placed, or that was and isn't saved yet.
#[derive(Clone)]
pub struct Open {
    from: From,
    at: Placing,
    /// How it was when it opened. None for a new one, which is always there to save.
    was: Option<Crop>,
}

impl Open {
    pub fn changed(&self) -> bool {
        self.was != Some(self.at.crop())
    }

    /// As it's sent with the rest of my profile. None when it's the one in use, where it was.
    pub fn to_send(&self) -> Option<NewImage> {
        let crop = self.at.crop();
        self.changed().then(|| match &self.from {
            From::File(bytes, kind) => NewImage::File {
                bytes: bytes.clone().into(),
                kind: *kind,
                crop,
            },
            From::Used(code) => NewImage::Used {
                code: code.clone(),
                crop,
            },
        })
    }

    pub fn cut(&self) -> Option<Picture> {
        self.at.cut()
    }
}

/// What the banner's own part hears of its image.
#[derive(Clone, Copy, Debug)]
pub enum News<'a> {
    /// Another one, another place, or none. `by_hand`: it's being dragged.
    Placed { by_hand: bool },
    /// With my banner as it is without it.
    Removed(&'a Banner),
}

type Tell = Box<dyn Fn(News<'_>)>;

struct Editor {
    kind: Kind,
    open: Option<Open>,
    /// The one in use goes with the page's own Save.
    taken_away: bool,
    recent: Vec<(Recent, Picture)>,
    /// Counts what was opened and closed: an answer for something that's gone is dropped.
    turn: u32,
    /// Counts only the times it was opened and closed. The ones used before are for all of one.
    visit: u32,
    /// Count the faces and the banners I've had here: one that's newer than an answer stays.
    faces: u32,
    banners: u32,
    /// Who opened it: another person may have signed in before an answer comes.
    whose: Option<Code>,
}

impl Editor {
    fn had(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Picture => self.faces,
            Kind::Banner => self.banners,
        }
    }
}

/// Everything here is on the window's thread. What takes time is done on `work`.
#[derive(Clone)]
pub struct Desk {
    window: Weak<AppWindow>,
    rows: Rc<VecModel<RecentPhoto>>,
    news: Rc<OnceCell<Tell>>,
    editor: Rc<RefCell<Editor>>,
    work: Handle,
    api: Api,
    core: Core,
    toasts: ToastLine,
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, toasts: &ToastLine) -> Desk {
    let desk = Desk {
        window: window.as_weak(),
        rows: Rc::default(),
        news: Rc::default(),
        editor: Rc::new(RefCell::new(Editor {
            kind: Kind::Picture,
            open: None,
            taken_away: false,
            recent: Vec::new(),
            turn: 0,
            visit: 0,
            faces: 0,
            banners: 0,
            whose: None,
        })),
        work: work.clone(),
        api: api.clone(),
        core: core.clone(),
        toasts: toasts.clone(),
    };
    let screen = PictureEditor::get(window);
    screen.set_recent(ModelRc::from(desk.rows.clone()));
    let here = desk.clone();
    MyProfile::get(window).on_place_picture(move || {
        here.screen(|window, _| {
            here.start(Kind::Picture, MyProfile::get(window).get_has_photo());
            MyProfile::get(window).set_view(ProfileView::Picture);
        });
    });
    let here = desk.clone();
    screen.on_choose(move || here.later(Desk::choose));
    let here = desk.clone();
    screen.on_pick(move |index| here.pick(index as usize));
    let here = desk.clone();
    screen.on_moved(move |x, y| here.place(|photo| photo.moved(x, y)));
    let here = desk.clone();
    screen.on_wheel(move |pixels, x, y| here.place(|photo| photo.wheel(pixels, x, y)));
    let here = desk.clone();
    screen.on_zoom_to(move |zoom| here.place(|photo| photo.zoom_to(zoom)));
    let here = desk.clone();
    screen.on_save(move || here.later(Desk::save));
    let here = desk.clone();
    screen.on_remove(move || here.later(Desk::remove));
    let here = desk.clone();
    screen.on_cancel(move || here.close());
    desk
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

    /// Who hears of the banner's image.
    pub fn tell(&self, whom: impl Fn(News<'_>) + 'static) {
        let _ = self.news.set(Box::new(whom));
    }

    fn told(&self, news: News<'_>) {
        let banner = self.editor.borrow().kind == Kind::Banner;
        if let Some(tell) = self.news.get().filter(|_| banner) {
            tell(news);
        }
    }

    /// Whether what was open at this turn still is, for the same person.
    pub fn same(&self, turn: u32) -> bool {
        let editor = self.editor.borrow();
        editor.turn == turn && editor.whose == self.me().map(|me| me.code)
    }

    pub fn me(&self) -> Option<Me> {
        self.core.now().borrow().me.clone()
    }

    /// Everything that shows me hears of it.
    pub fn my_banner(&self, whose: Code, banner: &Banner) {
        self.editor.borrow_mut().banners += 1;
        self.core.my_banner(whose, banner.clone());
    }

    /// Opens on the one in use, where it was left. Nothing of the last time is there, and it may have been someone else's.
    pub fn start(&self, kind: Kind, has_one: bool) {
        self.start_with(kind, has_one, None);
    }

    /// The same, on one that was placed before and isn't saved yet.
    pub fn start_with(&self, kind: Kind, has_one: bool, kept: Option<Open>) {
        {
            let mut editor = self.editor.borrow_mut();
            editor.kind = kind;
            editor.taken_away = false;
            editor.visit += 1;
            editor.recent.clear();
            editor.whose = self.me().map(|me| me.code);
        }
        self.screen(|_, screen| {
            screen.set_for_banner(kind == Kind::Banner);
            screen.set_in_use(has_one);
            screen.set_busy(has_one && kept.is_none());
            screen.set_saving(false);
            screen.set_failed(SharedString::default());
        });
        let loads = has_one && kept.is_none();
        self.show(kept);
        self.later(move |desk| desk.load(loads));
    }

    /// What's placed now, to go on from later.
    pub fn kept(&self) -> Option<Open> {
        self.editor.borrow().open.clone()
    }

    /// None from now on, and nothing is asked of the API: that's for whoever saves.
    pub fn take_away(&self) {
        {
            let mut editor = self.editor.borrow_mut();
            editor.taken_away = true;
            for (recent, _) in &mut editor.recent {
                recent.in_use = false;
            }
        }
        self.screen(|_, screen| {
            screen.set_in_use(false);
            screen.set_busy(false);
            screen.set_failed(SharedString::default());
        });
        self.show(None);
    }

    pub fn is_taken_away(&self) -> bool {
        let editor = self.editor.borrow();
        editor.taken_away && editor.open.is_none()
    }

    /// The ones used before, and the one in use.
    async fn load(self, open: bool) {
        let (turn, visit) = {
            let editor = self.editor.borrow();
            (editor.turn, editor.visit)
        };
        let read = self.read_recent(visit).await;
        // Closed, or another photo is there by now.
        if !self.same(turn) {
            return;
        }
        if !read {
            self.say(NOT_LOADED);
        }
        let used = {
            let editor = self.editor.borrow();
            let used = editor.recent.iter().position(|(recent, _)| recent.in_use);
            used.filter(|_| open)
        };
        match used {
            Some(index) => self.pick(index),
            None => self.screen(|_, screen| screen.set_busy(false)),
        }
    }

    /// Whether they could be read. Without them there's still a file to choose.
    async fn read_recent(&self, visit: u32) -> bool {
        let kind = self.editor.borrow().kind;
        let reading = self.ask(async move |api| {
            let mut all = Vec::new();
            for recent in api.recent(kind).await? {
                // One that can't be seen can still be used.
                let cut = match api.picture(&recent.cut).await {
                    Ok(bytes) => spawn_blocking(move || photo::open(&bytes)).await.ok(),
                    Err(_) => None,
                };
                let cut = cut.and_then(Result::ok).map(|opened| opened.shown);
                all.push((recent, cut.unwrap_or_else(|| Picture::new(1, 1))));
            }
            Ok(all)
        });
        let answer = reading.await;
        let still = {
            let editor = self.editor.borrow();
            editor.visit == visit && editor.whose == self.me().map(|me| me.code)
        };
        if !still {
            return true;
        }
        let read = answer.is_ok();
        if let Ok(recent) = answer {
            self.editor.borrow_mut().recent = recent;
            self.show_recent();
        }
        read
    }

    /// Asks the API away from the window.
    pub async fn ask<T: Send + 'static, F>(&self, what: impl FnOnce(Api) -> F) -> Result<T, Problem>
    where
        F: Future<Output = Result<T, Problem>> + Send + 'static,
    {
        let asking = self.work.spawn(what(self.api.clone()));
        asking.await.unwrap_or(Err(Problem::NotReached))
    }

    /// In the same rows, so the keyboard stays on the one it's on.
    fn show_recent(&self) {
        let editor = self.editor.borrow();
        let chosen = |recent: &Recent| matches!(&editor.open, Some(Open { from: From::Used(code), .. }) if *code == recent.code);
        for (index, (recent, cut)) in editor.recent.iter().enumerate() {
            let row = RecentPhoto {
                picture: Image::from_rgba8_premultiplied(cut.clone()),
                chosen: chosen(recent),
            };
            if index < self.rows.row_count() {
                self.rows.set_row_data(index, row);
            } else {
                self.rows.push(row);
            }
        }
        while self.rows.row_count() > editor.recent.len() {
            self.rows.remove(self.rows.row_count() - 1);
        }
    }

    /// Another photo, or none, takes the place of the one that's there.
    fn show(&self, open: Option<Open>) {
        {
            let mut editor = self.editor.borrow_mut();
            editor.turn += 1;
            editor.open = open;
            let photo = editor.open.as_ref().map(|open| open.at.shown.clone());
            let photo = photo.map(Image::from_rgba8_premultiplied).unwrap_or_default();
            let most = editor.open.as_ref().map_or(1.0, |open| open.at.size.most());
            self.screen(|_, screen| {
                screen.set_photo(photo);
                screen.set_most(most as f32);
            });
        }
        self.show_place();
        self.show_recent();
        self.told(News::Placed { by_hand: false });
    }

    fn show_place(&self) {
        let editor = self.editor.borrow();
        self.screen(|_, screen| {
            let open = editor.open.as_ref();
            screen.set_zoom(open.map_or(1.0, |open| open.at.view.zoom as f32));
            screen.set_changed_it(open.map_or(editor.taken_away, Open::changed));
            if let Some(open) = open {
                screen.set_placed(open.at.placed());
            }
        });
    }

    fn place(&self, to: impl FnOnce(&mut Placing)) {
        if let Some(open) = &mut self.editor.borrow_mut().open {
            to(&mut open.at);
        }
        self.show_place();
        self.told(News::Placed { by_hand: true });
    }

    /// What the banner's frame holds.
    pub fn cut(&self) -> Option<Picture> {
        self.editor.borrow().open.as_ref().and_then(|open| open.at.cut())
    }

    pub fn has_open(&self) -> bool {
        self.editor.borrow().open.is_some()
    }

    pub fn changed(&self) -> bool {
        self.editor.borrow().open.as_ref().is_some_and(Open::changed)
    }

    async fn choose(self) {
        let turn = self.editor.borrow().turn;
        self.screen(|_, screen| screen.set_busy(true));
        let shape = self.editor.borrow().kind.shape();
        let chosen = from_file(&self.window, &self.work, shape).await;
        // Closed meanwhile: what's there now is someone else's to say.
        if !self.same(turn) {
            return;
        }
        match chosen {
            Some(Ok(file)) => {
                self.say("");
                self.show(Some(Open {
                    from: From::File(file.bytes, file.kind),
                    at: file.placing,
                    was: None,
                }));
            }
            Some(Err(why)) => self.say(why),
            None => {}
        }
        self.screen(|_, screen| screen.set_busy(false));
    }

    fn framed(&self, photo: Photo) -> Framed {
        let shape = self.editor.borrow().kind.shape();
        Framed { photo, shape }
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
                let bytes = api.original(&address).await.ok()?;
                spawn_blocking(move || photo::open(&bytes)).await.ok()?.ok()
            });
            let opened = reading.await.ok().flatten();
            if desk.editor.borrow().turn != turn {
                return;
            }
            match opened {
                Some(opened) => {
                    let size = desk.framed(opened.size);
                    let view = size.view(recent.crop);
                    desk.show(Some(Open {
                        from: From::Used(recent.code),
                        // Another one than the one in use is there to save as it is.
                        was: recent.in_use.then(|| size.crop(view)),
                        at: Placing {
                            size,
                            shown: opened.shown,
                            view,
                        },
                    }));
                }
                None => desk.say(NOT_LOADED),
            }
            desk.screen(|_, screen| screen.set_busy(false));
        });
    }

    async fn save(self) {
        let face = self.cut();
        let Some(turn) = self.begins_to_save() else { return };
        let answer = self.send().await;
        if !self.is_done(turn) {
            return;
        }
        match answer {
            Ok(_) => {
                self.has(face);
                self.close();
            }
            Err(problem) => self.failed(problem),
        }
    }

    /// Nothing else can be done meanwhile. None when something already is.
    pub fn begins_to_save(&self) -> Option<u32> {
        let window = self.window.upgrade()?;
        let screen = PictureEditor::get(&window);
        if screen.get_busy() {
            return None;
        }
        screen.set_failed(SharedString::default());
        screen.set_busy(true);
        screen.set_saving(true);
        Some(self.editor.borrow().turn)
    }

    /// Whether it's still the same one that's open.
    pub fn is_done(&self, turn: u32) -> bool {
        let same = self.same(turn);
        if same {
            self.screen(|_, screen| {
                screen.set_busy(false);
                screen.set_saving(false);
            });
        }
        same
    }

    /// The photo with its place. Once it's there it isn't sent again, unless it changes.
    pub async fn send(&self) -> Result<Option<Profile>, Problem> {
        let sending = {
            let editor = self.editor.borrow();
            let open = editor.open.as_ref();
            open.map(|open| (editor.turn, editor.kind, open.from.clone(), open.at.crop()))
        };
        let Some((turn, kind, from, crop)) = sending else {
            return Ok(None);
        };
        let sending = self.ask(async move |api| match from {
            From::File(bytes, file) => api.send_image(kind, bytes.into(), file, crop).await,
            From::Used(code) => api.cut_image(kind, &code, crop).await,
        });
        let answer = sending.await?;
        let mut editor = self.editor.borrow_mut();
        if editor.turn == turn
            && let Some(open) = &mut editor.open
        {
            open.was = Some(crop);
        }
        Ok(Some(answer))
    }

    async fn remove(self) {
        self.say("");
        self.screen(|_, screen| screen.set_busy(true));
        let (turn, kind, had) = {
            let editor = self.editor.borrow();
            (editor.turn, editor.kind, editor.had(editor.kind))
        };
        let answer = self.ask(async move |api| api.remove_image(kind).await).await;
        if !self.same(turn) {
            return self.removed_after(kind, had, answer);
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(problem) => {
                self.screen(|_, screen| screen.set_busy(false));
                return self.says_why(problem, NOT_REMOVED);
            }
        };
        // The one that was in use is now there to choose again.
        for (recent, _) in &mut self.editor.borrow_mut().recent {
            recent.in_use = false;
        }
        match kind {
            Kind::Picture => self.has(None),
            Kind::Banner => {
                self.screen(|_, screen| screen.set_in_use(false));
                self.told(News::Removed(&answer.banner));
            }
        }
        self.show(None);
        let (turn, visit) = {
            let editor = self.editor.borrow();
            (editor.turn, editor.visit)
        };
        self.read_recent(visit).await;
        if self.same(turn) {
            self.screen(|_, screen| screen.set_busy(false));
        }
    }

    /// The answer to a removal whose screen was left before it came.
    fn removed_after(&self, kind: Kind, had: u32, answer: Result<Profile, Problem>) {
        let (mine, newer) = {
            let editor = self.editor.borrow();
            let mine = editor.whose == self.me().map(|me| me.code);
            (mine, editor.had(kind) != had)
        };
        match answer {
            _ if !mine => {}
            Err(Problem::SignedOut) => self.core.session_ended(),
            Err(problem) => self.toasts.bad(words(problem, NOT_REMOVED)),
            Ok(_) if newer => {}
            Ok(answer) => {
                match kind {
                    Kind::Picture => self.has(None),
                    // Whichever of the two is open by now.
                    Kind::Banner => {
                        if let Some(tell) = self.news.get() {
                            tell(News::Removed(&answer.banner));
                        }
                    }
                }
                self.not_in_use(kind);
            }
        }
    }

    /// Its screen may be open again by now, on the one that's gone: it's there to choose again.
    fn not_in_use(&self, kind: Kind) {
        let mut editor = self.editor.borrow_mut();
        if editor.kind != kind {
            return;
        }
        for (recent, _) in &mut editor.recent {
            recent.in_use = false;
        }
        if let Some(open) = &mut editor.open {
            open.was = None;
        }
        drop(editor);
        self.screen(|_, screen| screen.set_in_use(false));
        self.show_place();
        self.told(News::Placed { by_hand: false });
    }

    /// My face from now on, on every screen of mine.
    fn has(&self, face: Option<Picture>) {
        self.editor.borrow_mut().faces += 1;
        self.screen(|window, screen| {
            let has_one = face.is_some();
            let mut person = window.get_person();
            person.picture = face.map(Image::from_rgba8_premultiplied).unwrap_or_default();
            window.set_person(person);
            // It may be the banner's by now.
            if self.editor.borrow().kind == Kind::Picture {
                screen.set_in_use(has_one);
            }
            MyProfile::get(window).set_has_photo(has_one);
        });
    }

    pub fn failed(&self, problem: Problem) {
        self.says_why(problem, NOT_SAVED);
    }

    fn says_why(&self, problem: Problem, not_reached: &str) {
        if problem == Problem::SignedOut {
            self.core.session_ended();
        }
        self.say(words(problem, not_reached));
    }

    /// Back to the profile. What was being placed is forgotten once it's out of sight.
    pub fn close(&self) {
        {
            let mut editor = self.editor.borrow_mut();
            editor.turn += 1;
            editor.visit += 1;
        }
        self.screen(|window, _| {
            Scene::get(window).set_by_hand(false);
            MyProfile::get(window).set_view(ProfileView::Form);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xove_core::crop::{Shape, View};

    #[test]
    fn theres_something_to_save_once_its_another_photo_or_another_place() {
        let size = Framed {
            photo: Photo {
                width: 3000,
                height: 2000,
            },
            shape: Shape::Square,
        };
        let crop = Crop {
            x: 900,
            y: 300,
            w: 1200,
            h: 1200,
        };
        let mut open = Open {
            from: From::Used("P1".into()),
            at: Placing {
                size,
                shown: Picture::new(1, 1),
                view: size.view(crop),
            },
            was: Some(crop),
        };
        assert!(!open.changed());
        open.at.view.x += 40.0;
        assert!(open.changed());
        open.at.view.x -= 40.0;
        open.was = None;
        assert!(open.changed(), "a new one");
        open.at.view = View::START;
        let placed = open.at.placed();
        assert_eq!((placed.width, placed.height, placed.x), (1.5, 1.0, 0.0));
    }
}
