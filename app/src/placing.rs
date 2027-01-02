//! A photo behind its frame: how it's moved and zoomed, and what the frame holds.
use crate::{AppWindow, Placed, choose_file, frame::Frame, photo};
use slint::{ComponentHandle, Weak, winit_030::WinitWindowAccessor};
use tokio::runtime::Handle;
use xove_core::{
    crop::{self, Crop, Framed, Shape, View},
    profile::FileKind,
};
use xove_design::Picture;

/// The window tells a turn of the wheel in fewer pixels than a browser does, and the zoom is made for a browser's.
const WHEEL: f64 = 100.0 / 60.0;

#[derive(Clone)]
pub struct Placing {
    pub size: Framed,
    pub shown: Picture,
    pub view: View,
}

impl Placing {
    pub fn crop(&self) -> Crop {
        self.size.crop(self.view)
    }

    pub fn placed(&self) -> Placed {
        let [width, height] = self.size.drawn(self.view.zoom);
        let across = self.size.shape.width();
        Placed {
            width: width as f32,
            height: height as f32,
            x: (self.view.x / across) as f32,
            y: (self.view.y / across) as f32,
        }
    }

    /// As parts of the frame's width.
    pub fn moved(&mut self, x: f32, y: f32) {
        let across = self.size.shape.width();
        self.go(View {
            x: self.view.x + f64::from(x) * across,
            y: self.view.y + f64::from(y) * across,
            ..self.view
        });
    }

    pub fn wheel(&mut self, pixels: f32, x: f32, y: f32) {
        let at = [x, y].map(|at| f64::from(at) * self.size.shape.width());
        let zoom = crop::wheel(self.view.zoom, f64::from(pixels) * WHEEL);
        self.go(self.size.zoomed(self.view, zoom, at));
    }

    pub fn zoom_to(&mut self, zoom: f32) {
        self.go(self.size.zoomed(self.view, zoom.into(), [0.0; 2]));
    }

    fn go(&mut self, to: View) {
        self.view = self.size.within(to);
    }

    pub fn cut(&self) -> Option<Picture> {
        let most = match self.size.shape {
            Shape::Square => photo::FACE,
            Shape::Banner => photo::BANNER,
        };
        photo::cut(&self.shown, self.size.photo, self.crop(), most)
    }
}

/// What's sent, the file's own bytes when the API takes them, and the photo in it.
pub struct FromFile {
    pub bytes: Vec<u8>,
    pub kind: FileKind,
    pub placing: Placing,
}

/// Asks for a file and opens it, away from the window. None when nothing was chosen.
pub async fn from_file(
    window: &Weak<AppWindow>,
    work: &Handle,
    shape: Shape,
) -> Option<Result<FromFile, &'static str>> {
    let owner = window
        .upgrade()?
        .window()
        .with_winit_window(Frame::of)
        .flatten()?;
    let path = choose_file::picture(owner.address()).await?;
    let reading =
        work.spawn_blocking(move || photo::file(&path).and_then(|bytes| FromFile::of(bytes, shape)));
    Some(reading.await.unwrap_or(Err(photo::NOT_READ)))
}

impl FromFile {
    fn of(bytes: Vec<u8>, shape: Shape) -> Result<Self, &'static str> {
        let opened = photo::open(&bytes)?;
        Ok(Self {
            bytes: opened.redrawn.unwrap_or(bytes),
            kind: opened.kind,
            placing: Placing {
                size: Framed {
                    photo: opened.size,
                    shape,
                },
                shown: opened.shown,
                view: View::START,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};
    use std::io::Cursor;

    #[test]
    fn what_goes_to_the_api_is_always_what_it_says_it_is() {
        for (format, kind, sent) in [
            (ImageFormat::Png, FileKind::Png, ImageFormat::Png),
            (ImageFormat::Jpeg, FileKind::Jpeg, ImageFormat::Jpeg),
            (ImageFormat::WebP, FileKind::Jpeg, ImageFormat::Jpeg),
        ] {
            let mut bytes = Cursor::new(Vec::new());
            RgbImage::new(30, 10).write_to(&mut bytes, format).unwrap();
            let bytes = bytes.into_inner();
            let file = FromFile::of(bytes.clone(), Shape::Banner).unwrap();
            assert_eq!(file.kind, kind);
            assert_eq!(image::guess_format(&file.bytes).unwrap(), sent);
            assert_eq!(
                file.bytes == bytes,
                format == sent,
                "nothing is written again without need"
            );
        }
    }
}
