//! What a person chose about the window, on this PC, in a small file beside the one with its place.
use crate::{AppWindow, Chat, Pip, RoomSizes, Scene, Watching, place};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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
    /// How strong that light is, in hundredths of the most.
    glow_level: u8,
    /// The room's people are only their faces.
    people_folded: bool,
    /// Who isn't in the room is only how many they are.
    away_folded: bool,
    /// The room's chat is only its button.
    chat_hidden: bool,
    /// How much of the stage's width the small one over it takes, in hundredths.
    corner_size: u8,
    /// Where it is, in thousandths of the way there is to the right and down.
    corner_at: [u16; 2],
    /// How wide the small picture on the other pages is, with the usual shape in a small window.
    pip_size: u16,
    /// Where it is, as `corner_at`.
    pip_at: [u16; 2],
    /// The screen it was dragged to over the other programs, by its corner, when it isn't Xovê's.
    pip_screen: Option<[i32; 2]>,
    /// It goes over the other programs by itself when Xovê is out of sight.
    pip_by_itself: bool,
    /// How tall the streams come at most: 1080, 720, or 0 for the best that the connection keeps up with.
    stream_quality: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mouse_effect: false,
            stage_glow: true,
            glow_level: 50,
            people_folded: false,
            away_folded: false,
            chat_hidden: false,
            corner_size: 24,
            corner_at: [1000, 0],
            pip_size: 360,
            pip_at: [993, 983],
            pip_screen: None,
            pip_by_itself: true,
            stream_quality: 0,
        }
    }
}

/// A choice that can't be read is as if it was never made, and the others stay.
fn read(file: &Path) -> Settings {
    let written = fs::read(file).ok();
    let written = written.and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok());
    let mut good = Map::new();
    for (name, value) in written.unwrap_or_default() {
        let one = Map::from_iter([(name.clone(), value.clone())]);
        if serde_json::from_value::<Settings>(one.into()).is_ok() {
            good.insert(name, value);
        }
    }
    serde_json::from_value(good.into()).unwrap_or_default()
}

/// The window as the file says, and the file as the person changes it.
pub fn follow(window: &AppWindow, file: Option<PathBuf>) {
    let Some(file) = file else { return };
    let settings = Rc::new(Cell::new(read(&file)));
    let watching = Watching::get(window);
    Scene::get(window).set_follows_mouse(settings.get().mouse_effect);
    watching.set_glow(settings.get().stage_glow);
    watching.set_glow_level(f32::from(settings.get().glow_level.min(100)) / 100.0);
    watching.set_folded(settings.get().people_folded);
    watching.set_away_folded(settings.get().away_folded);
    Chat::get(window).set_open(!settings.get().chat_hidden);
    let sizes = RoomSizes::get(window);
    let size = f32::from(settings.get().corner_size) / 100.0;
    watching.set_corner_size(size.clamp(sizes.get_corner_least(), 1.0));
    let [across, down] = settings
        .get()
        .corner_at
        .map(|part| f32::from(part.min(1000)) / 1000.0);
    watching.set_corner_across(across);
    watching.set_corner_down(down);
    let pip = Pip::get(window);
    pip.set_size(f32::from(settings.get().pip_size));
    let [across, down] = settings
        .get()
        .pip_at
        .map(|part| f32::from(part.min(1000)) / 1000.0);
    pip.set_across(across);
    pip.set_down(down);
    watching.set_pip_by_itself(settings.get().pip_by_itself);
    let screen = settings.get().pip_screen;
    pip.set_screen(screen.map(|[x, y]| format!("{x},{y}")).unwrap_or_default().into());
    let quality = match settings.get().stream_quality {
        0 => "auto".to_string(),
        tall => tall.to_string(),
    };
    watching.set_quality(quality.as_str().into());
    watching.invoke_set_quality(quality.into());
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
        let (watching, pip) = (Watching::get(&window), Pip::get(&window));
        settings.set(Settings {
            stage_glow: watching.get_glow(),
            glow_level: (watching.get_glow_level() * 100.0).round() as u8,
            people_folded: watching.get_folded(),
            away_folded: watching.get_away_folded(),
            chat_hidden: !Chat::get(&window).get_open(),
            corner_size: (watching.get_corner_size() * 100.0).round() as u8,
            corner_at: [watching.get_corner_across(), watching.get_corner_down()]
                .map(|part| (part * 1000.0).round() as u16),
            pip_size: pip.get_size().round() as u16,
            pip_at: [pip.get_across(), pip.get_down()].map(|part| (part * 1000.0).round() as u16),
            pip_screen: pip
                .get_screen()
                .split_once(',')
                .and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?])),
            pip_by_itself: watching.get_pip_by_itself(),
            stream_quality: watching.get_quality().parse().unwrap_or(0),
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
        assert!(watching.get_glow() && !watching.get_folded() && !watching.get_away_folded());
        watching.set_glow(false);
        watching.set_folded(true);
        watching.set_away_folded(true);
        assert_eq!(
            (watching.get_corner_size(), watching.get_glow_level()),
            (0.24, 0.5)
        );
        watching.set_glow_level(0.8);
        watching.set_corner_size(0.4);
        watching.set_corner_across(0.25);
        watching.set_corner_down(0.75);
        assert_eq!(watching.get_quality(), "auto");
        watching.set_quality("720".into());
        watching.invoke_kept();
        window.invoke_set_mouse_effect(true);
        let (window, on) = follows(&file);
        let watching = Watching::get(&window);
        assert!(on && !watching.get_glow() && watching.get_folded() && watching.get_away_folded());
        assert_eq!(watching.get_quality(), "720");
        assert_eq!(
            (watching.get_corner_size(), watching.get_glow_level()),
            (0.4, 0.8)
        );
        assert_eq!(
            (watching.get_corner_across(), watching.get_corner_down()),
            (0.25, 0.75)
        );
        let pip = Pip::get(&window);
        assert_eq!(
            (pip.get_size(), pip.get_across(), pip.get_down()),
            (360.0, 0.993, 0.983)
        );
        pip.set_size(500.0);
        pip.set_across(0.1);
        assert!(watching.get_pip_by_itself());
        watching.set_pip_by_itself(false);
        watching.invoke_kept();
        let (window, _) = follows(&file);
        let pip = Pip::get(&window);
        assert_eq!(
            (pip.get_size(), pip.get_across(), pip.get_down()),
            (500.0, 0.1, 0.983)
        );
        assert!(!Watching::get(&window).get_pip_by_itself());
        fs::write(&file, r#"{"corner_size":200}"#).unwrap();
        let (window, _) = follows(&file);
        assert_eq!(
            Watching::get(&window).get_corner_size(),
            1.0,
            "never past the stage"
        );
        fs::write(&file, "broken").unwrap();
        assert!(!follows(&file).1);
    }
}
