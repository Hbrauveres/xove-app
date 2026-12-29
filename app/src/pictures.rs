//! The pictures of rooms and people, read once each.
use crate::{person::decoded, photo::FACE};
use slint::Image;
use std::collections::HashMap;
use tokio::{runtime::Handle, sync::mpsc, task::spawn_blocking};
use xove_core::api::Api;
use xove_design::Picture;

/// Its address, and what came of it.
pub type Read = (String, Option<Picture>);

/// The pictures read so far, by their address: a new picture has a new one. None while it's read, or when it can't be.
#[derive(Clone, Default)]
pub struct Pictures(HashMap<String, Option<Image>>);

impl Pictures {
    pub fn get(&self, path: Option<&String>) -> Image {
        path.and_then(|path| self.0.get(path)?.clone())
            .unwrap_or_default()
    }

    /// Reads those that show and nobody has asked for yet, away from the window. The others are forgotten.
    pub fn read<'a>(
        &mut self,
        shown: impl Iterator<Item = &'a String>,
        work: &Handle,
        api: &Api,
        tell: &mpsc::UnboundedSender<Read>,
    ) {
        for path in self.missing(shown) {
            let (api, tell) = (api.clone(), tell.clone());
            work.spawn(async move {
                let bytes = api.picture(&path).await.ok();
                // It takes a few milliseconds, away from what answers the network.
                let made = spawn_blocking(move || decoded(&bytes?, Some(FACE[0])));
                let _ = tell.send((path, made.await.ok().flatten()));
            });
        }
    }

    fn missing<'a>(&mut self, shown: impl Iterator<Item = &'a String>) -> Vec<String> {
        let shown: Vec<_> = shown.collect();
        self.0.retain(|path, _| shown.contains(&path));
        let mut missing = Vec::new();
        // The same person may be there and live.
        for path in shown {
            if !self.0.contains_key(path) {
                self.0.insert(path.clone(), None);
                missing.push(path.clone());
            }
        }
        missing
    }

    /// One that was read, or couldn't be.
    pub fn came(&mut self, (path, picture): Read) {
        // A slow try that failed says nothing about the one that came after it.
        if let Some(place) = self.0.get_mut(&path).filter(|place| place.is_none()) {
            *place = picture.map(Image::from_rgba8_premultiplied);
        }
    }

    /// After a lost connection, what couldn't be read is worth another try.
    pub fn try_again(&mut self) {
        self.0.retain(|_, image| image.is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_asked_for_once_and_again_after_a_lost_connection() {
        let mut pictures = Pictures::default();
        let [one, two] = ["/a?v=1", "/a?v=2"].map(String::from);
        assert_eq!(pictures.missing([&one, &one].into_iter()), ["/a?v=1"]);
        assert!(pictures.missing([&one].into_iter()).is_empty(), "it's on its way");
        pictures.came((one.clone(), None));
        pictures.try_again();
        assert_eq!(pictures.missing([&one].into_iter()), ["/a?v=1"]);
        pictures.came((one.clone(), Some(Picture::new(2, 2))));
        pictures.came((one.clone(), None));
        assert_eq!(
            pictures.get(Some(&one)).size().width,
            2,
            "the slow try that failed is late"
        );
        assert_eq!(pictures.missing([&two].into_iter()), ["/a?v=2"]);
        assert_eq!(pictures.0.len(), 1, "the old one isn't kept");
    }
}
