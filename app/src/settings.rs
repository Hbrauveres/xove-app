//! What a person chose about the window, on this PC, in a small file beside the one with its place.
use crate::{AppWindow, Scene, place};
use serde::{Deserialize, Serialize};
use slint::Global;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// As it is for someone who never chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// The background reacts to the mouse.
    mouse_effect: bool,
}

fn read(file: &Path) -> Settings {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The window as the file says, and the file as the person changes it.
pub fn follow(window: &AppWindow, file: Option<PathBuf>) {
    let Some(file) = file else { return };
    Scene::get(window).set_follows_mouse(read(&file).mouse_effect);
    window.on_set_mouse_effect(move |mouse_effect| {
        if let Err(error) = place::write(&file, &Settings { mouse_effect }) {
            eprintln!("The settings weren't saved: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_effect_is_off_until_someone_turns_it_on_and_then_its_kept() {
        i_slint_backend_testing::init_no_event_loop();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        let follows = |file: &Path| {
            let window = AppWindow::new().unwrap();
            follow(&window, Some(file.to_owned()));
            let on = Scene::get(&window).get_follows_mouse();
            (window, on)
        };
        let (window, on) = follows(&file);
        assert!(!on);
        window.invoke_set_mouse_effect(true);
        assert!(follows(&file).1);
        window.invoke_set_mouse_effect(false);
        assert!(!follows(&file).1);
        fs::write(&file, "broken").unwrap();
        assert!(!follows(&file).1);
    }
}
