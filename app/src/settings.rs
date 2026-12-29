//! What a person chose about the window, on this PC, in a small file beside the one with its place.
use crate::{AppWindow, Scene, Watching, place};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Global};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

/// As it is for someone who never chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// The background reacts to the mouse.
    mouse_effect: bool,
    /// The light around the stage has the stream's colours.
    stage_glow: bool,
    /// The room's people are only their faces.
    people_folded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mouse_effect: false,
            stage_glow: true,
            people_folded: false,
        }
    }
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
    let settings = Rc::new(Cell::new(read(&file)));
    let watching = Watching::get(window);
    Scene::get(window).set_follows_mouse(settings.get().mouse_effect);
    watching.set_glow(settings.get().stage_glow);
    watching.set_folded(settings.get().people_folded);
    let write = move |settings: Settings| {
        if let Err(error) = place::write(&file, &settings) {
            eprintln!("The settings weren't saved: {error}");
        }
    };
    let (write, shown) = (Rc::new(write), window.as_weak());
    let (kept, writes) = (settings.clone(), write.clone());
    window.on_set_mouse_effect(move |mouse_effect| {
        kept.set(Settings {
            mouse_effect,
            ..kept.get()
        });
        writes(kept.get());
    });
    watching.on_kept(move || {
        let Some(window) = shown.upgrade() else { return };
        let watching = Watching::get(&window);
        settings.set(Settings {
            stage_glow: watching.get_glow(),
            people_folded: watching.get_folded(),
            ..settings.get()
        });
        write(settings.get());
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
        // The room's own go in the same file, and neither forgets the other.
        let (window, _) = follows(&file);
        let watching = Watching::get(&window);
        assert!(watching.get_glow() && !watching.get_folded());
        watching.set_glow(false);
        watching.set_folded(true);
        watching.invoke_kept();
        window.invoke_set_mouse_effect(true);
        let (window, on) = follows(&file);
        let watching = Watching::get(&window);
        assert!(on && !watching.get_glow() && watching.get_folded());
        fs::write(&file, "broken").unwrap();
        assert!(!follows(&file).1);
    }
}
