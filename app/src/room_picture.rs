//! Choosing and placing a room's picture, for the dialog that's open: a new room's, or one that's there.
use crate::{
    AppWindow, RoomPicture,
    placing::{FromFile, Placing, from_file},
};
use slint::{ComponentHandle, Global, Image, Weak};
use std::{cell::RefCell, rc::Rc};
use tokio::runtime::Handle;
use xove_core::{
    crop::{Crop, Shape},
    profile::FileKind,
};

/// What's sent to the API: the file as it is, and the part of it to show.
#[derive(Clone, Debug, PartialEq)]
pub struct ToSend {
    pub bytes: Vec<u8>,
    pub kind: FileKind,
    pub crop: Crop,
}

#[derive(Default)]
struct Frame {
    file: Option<FromFile>,
    /// Counts the dialogs that were opened: a file chosen for one before is dropped.
    turn: u32,
}

/// Everything here is on the window's thread, and the file is read on `work`.
#[derive(Clone)]
pub struct PictureFrame {
    window: Weak<AppWindow>,
    work: Handle,
    frame: Rc<RefCell<Frame>>,
}

pub fn connect(window: &AppWindow, work: &Handle) -> PictureFrame {
    let frame = PictureFrame {
        window: window.as_weak(),
        work: work.clone(),
        frame: Rc::default(),
    };
    let screen = RoomPicture::get(window);
    let here = frame.clone();
    screen.on_begin(move || here.begin());
    let here = frame.clone();
    screen.on_choose(move || {
        slint::spawn_local(here.clone().choose()).expect("the window's thread is this one");
    });
    let here = frame.clone();
    screen.on_moved(move |x, y| here.place(|photo| photo.moved(x, y)));
    let here = frame.clone();
    screen.on_wheel(move |pixels, x, y| here.place(|photo| photo.wheel(pixels, x, y)));
    let here = frame.clone();
    screen.on_zoom_to(move |zoom| here.place(|photo| photo.zoom_to(zoom)));
    frame
}

impl PictureFrame {
    fn screen(&self, change: impl FnOnce(&RoomPicture)) {
        if let Some(window) = self.window.upgrade() {
            change(&RoomPicture::get(&window));
        }
    }

    /// Which dialog this is: another one has another number.
    pub fn turn(&self) -> u32 {
        self.frame.borrow().turn
    }

    fn begin(&self) {
        {
            let mut frame = self.frame.borrow_mut();
            frame.turn += 1;
            frame.file = None;
        }
        self.screen(|screen| {
            screen.set_photo(Image::default());
            screen.set_zoom(1.0);
            screen.set_most(1.0);
            screen.set_failed("".into());
            screen.set_busy(false);
        });
    }

    async fn choose(self) {
        let turn = self.frame.borrow().turn;
        self.screen(|screen| screen.set_busy(true));
        let chosen = from_file(&self.window, &self.work, Shape::Square).await;
        self.chosen(turn, chosen);
    }

    fn chosen(&self, turn: u32, chosen: Option<Result<FromFile, &'static str>>) {
        if self.frame.borrow().turn != turn {
            return;
        }
        match chosen {
            Some(Ok(file)) => {
                self.screen(|screen| {
                    screen.set_photo(Image::from_rgba8_premultiplied(file.placing.shown.clone()));
                    screen.set_most(file.placing.size.most() as f32);
                    screen.set_failed("".into());
                });
                self.frame.borrow_mut().file = Some(file);
                self.show_place();
            }
            Some(Err(why)) => self.screen(|screen| screen.set_failed(why.into())),
            None => {}
        }
        self.screen(|screen| screen.set_busy(false));
    }

    fn place(&self, to: impl FnOnce(&mut Placing)) {
        if let Some(file) = &mut self.frame.borrow_mut().file {
            to(&mut file.placing);
        }
        self.show_place();
    }

    fn show_place(&self) {
        let frame = self.frame.borrow();
        if let Some(file) = &frame.file {
            self.screen(|screen| {
                screen.set_placed(file.placing.placed());
                screen.set_zoom(file.placing.view.zoom as f32);
            });
        }
    }

    pub fn taken(&self) -> Option<ToSend> {
        self.frame.borrow().file.as_ref().map(|file| ToSend {
            bytes: file.bytes.clone(),
            kind: file.kind,
            crop: file.placing.crop(),
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::rooms::tests::window;
    use xove_core::crop::{Framed, Photo, View};
    use xove_design::Picture;

    pub fn file() -> FromFile {
        FromFile {
            bytes: vec![7],
            kind: FileKind::Png,
            placing: Placing {
                size: Framed {
                    photo: Photo {
                        width: 1200,
                        height: 600,
                    },
                    shape: Shape::Square,
                },
                shown: Picture::new(12, 6),
                view: View::START,
            },
        }
    }

    impl PictureFrame {
        pub fn holds(&self, file: FromFile) {
            let turn = self.frame.borrow().turn;
            self.chosen(turn, Some(Ok(file)));
        }
    }

    #[test]
    fn a_photo_is_sent_whole_with_the_part_in_its_square() {
        let window = window();
        let work = tokio::runtime::Runtime::new().unwrap();
        let frame = connect(&window, work.handle());
        let screen = RoomPicture::get(&window);
        screen.invoke_begin();
        assert_eq!(frame.taken(), None);
        frame.holds(file());
        let middle = frame.taken().unwrap();
        assert_eq!((middle.crop.w, middle.crop.h, middle.crop.x), (600, 600, 300));
        screen.invoke_moved(9.0, 0.0);
        assert_eq!(frame.taken().unwrap().crop.x, 0, "never past the photo's side");
        assert_eq!(middle.bytes, [7]);
    }

    #[test]
    fn the_next_dialog_starts_with_nothing_and_an_old_choice_is_dropped() {
        let window = window();
        let work = tokio::runtime::Runtime::new().unwrap();
        let frame = connect(&window, work.handle());
        let screen = RoomPicture::get(&window);
        screen.invoke_begin();
        frame.holds(file());
        let before = frame.frame.borrow().turn;
        frame.chosen(before, Some(Err("It's too big")));
        assert_eq!(screen.get_failed(), "It's too big");
        assert!(frame.taken().is_some(), "the one before stays");
        screen.invoke_begin();
        frame.chosen(before, Some(Ok(file())));
        assert_eq!(frame.taken(), None);
        assert_eq!(
            (screen.get_failed(), screen.get_photo().size().width),
            ("".into(), 0)
        );
    }
}
