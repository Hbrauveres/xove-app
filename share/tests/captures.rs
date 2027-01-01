//! What captures is only here, behind a press. A new way to a picture or a sound of this PC goes in one of these files,
//! and asks for a `Press` as they do.
use std::{fs, path::Path};

/// Windows' own words for capturing and for opening a camera, and LiveKit's for opening a microphone.
const WAYS: [&str; 19] = [
    "GraphicsCaptureItem",
    "IDXGIOutputDuplication",
    "PrintWindow",
    "BitBlt",
    "IAudioCaptureClient",
    "waveInOpen",
    "IMFMediaSource",
    "MediaCapture",
    "MFEnumDeviceSources",
    "MFCreateDeviceSource",
    "MFCreateSourceReader",
    "IMFSourceReader",
    "ICaptureGraphBuilder",
    "DesktopCapturer",
    "rtc_source(",
    "start_recording(",
    "allow_recording(",
    "set_recording_device",
    "switch_recording_device",
];
const HERE: [&str; 3] = [
    "share/src/capture.rs",
    "share/src/sound/listen.rs",
    "share/src/testing/window.rs",
];

fn look(folder: &Path, seen: &mut dyn FnMut(&Path, &str)) {
    look_for(folder, "rs", seen);
}

fn look_for(folder: &Path, what: &str, seen: &mut dyn FnMut(&Path, &str)) {
    for one in fs::read_dir(folder).unwrap() {
        let path = one.unwrap().path();
        if path.is_dir() {
            look_for(&path, what, seen);
        } else if path.extension().is_some_and(|kind| kind == what) {
            seen(&path, &fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn nothing_captures_but_what_asks_for_a_press() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (mut found, mut looked) = (Vec::new(), 0);
    for part in ["app", "core", "design", "share"] {
        look(&top.join(part).join("src"), &mut |path, code| {
            looked += 1;
            let name = path
                .strip_prefix(top)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let ways = WAYS.iter().filter(|way| code.contains(**way));
            if !HERE.contains(&name.as_str()) {
                found.extend(ways.map(|way| format!("{name}: {way}")));
            }
        });
    }
    assert!(looked > 50, "{looked}");
    assert!(found.is_empty(), "{found:#?}");
}

/// What opens a camera takes an `Allowed`, and only a press gives one.
#[test]
fn a_camera_is_opened_only_with_what_a_press_gives() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = fs::read_to_string(top.join("src/camera.rs")).unwrap();
    assert!(code.contains("fn by(press: &Press<Shown>) -> Option<Self>"));
    assert!(
        code.contains("pub struct Allowed(CameraId);"),
        "nobody else makes one"
    );
    assert_eq!(
        code.matches("Some(Self(").count(),
        1,
        "nor is it made in two places"
    );
    let windows = fs::read_to_string(top.join("src/capture.rs")).unwrap();
    assert_eq!(windows.matches(".ActivateObject(").count(), 1);
    let from = windows.find("impl Cameras for WindowsCameras").unwrap();
    let opens = windows.find("fn open(&self, allowed: Allowed").unwrap();
    let does = windows.find(".ActivateObject(").unwrap();
    assert!(from < opens && opens < does);
}

/// The window hears a press as one of these. The program calling one itself would be a press that nobody made.
#[test]
fn only_the_window_presses() {
    const PRESSES: [&str; 15] = [
        "invoke_turn_on(",
        "invoke_press_camera(",
        "invoke_choose_camera(",
        "invoke_start_with(",
        "invoke_share(",
        "invoke_opened(",
        "invoke_choose(",
        "invoke_speak(",
        "invoke_use_microphone(",
        "invoke_open_sound(",
        "invoke_turn_app(",
        "invoke_turn_apps(",
        "invoke_turned_sound(",
        "set_asked(",
        "Gate::only(",
    ];
    /// Where the window's one gate is, and the tests that press.
    const HERE: [&str; 13] = [
        "app/src/sharing/doors.rs: invoke_turn_on(",
        "app/src/sharing/doors.rs: invoke_choose(",
        "app/src/sharing/e2e_over.rs: invoke_turn_on(",
        "app/src/sharing/e2e_over.rs: invoke_speak(",
        "app/src/sharing/e2e_over.rs: invoke_choose(",
        "app/src/sharing/e2e_over.rs: invoke_open_sound(",
        "app/src/sharing/e2e_sound.rs: invoke_open_sound(",
        "app/src/sharing/mod.rs: Gate::only(",
        "app/src/sharing/doors.rs: invoke_share(",
        "app/src/sharing/doors.rs: invoke_speak(",
        "app/src/sharing/e2e_people.rs: invoke_choose(",
        "app/src/room/drawn.rs: invoke_choose(",
        "app/src/e2e_rooms.rs: set_asked(",
    ];
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = Vec::new();
    look(&top.join("app/src"), &mut |path, code| {
        let name = path
            .strip_prefix(top)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let presses = PRESSES.iter().filter(|press| code.contains(**press));
        found.extend(presses.map(|press| format!("{name}: {press}")));
    });
    found.retain(|one| !HERE.contains(&one.as_str()));
    assert!(found.is_empty(), "{found:#?}");
}

/// In the window's own files what starts one of them is under a press: a button, a row of a menu, or the way on of a
/// question. Nothing that opens, comes, moves or runs by the clock does it.
#[test]
fn only_a_button_or_a_row_starts_one_in_the_window() {
    const STARTS: [&str; 15] = [
        "MyCamera.turn-on(",
        "MyCamera.press-camera(",
        "MyCamera.start-with(",
        "MyCamera.choose-camera(",
        "self.turn-on(",
        "Voice.speak(",
        "Voice.use-microphone(",
        "Sharing.choose(",
        "Sharing.share(",
        ".press-camera(",
        ".turn-on(",
        "Sharing.open-sound(",
        "Sharing.turn-app(",
        "Sharing.turn-apps(",
        "Sharing.turned-sound(",
    ];
    /// The sound's page has a box and a round button of its own. They start nothing that isn't shared already.
    const OF_THE_SOUND: [&str; 2] = ["done", "turned"];
    const PRESSED: [&str; 3] = ["clicked", "chosen(id)", "confirmed"];
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (mut found, mut seen) = (Vec::new(), 0);
    look_for(&top.join("app/ui"), "slint", &mut |path, code| {
        for (at, line) in starts_of(code, &STARTS) {
            seen += 1;
            // What it's in, from the inside out, up to the first handler or function.
            let mut depth = 0;
            let mut held = None;
            for (back, letter) in code[..at].char_indices().rev() {
                match letter {
                    '}' => depth += 1,
                    '{' if depth > 0 => depth -= 1,
                    '{' => {
                        let before = code[..back].trim_end();
                        let words = before.rsplit(['\n', '{', ';', '}']).next().unwrap().trim();
                        if let Some(handler) = words.strip_suffix("=>") {
                            held = Some(handler.trim().to_owned());
                            break;
                        }
                        if words.contains("function ") {
                            held = Some(words.to_owned());
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let held = held.unwrap_or_default();
            let the_one_rule = held.contains("function press-camera()");
            let of_the_sound = line.contains("Sharing.turn") && OF_THE_SOUND.contains(&held.as_str());
            if !PRESSED.contains(&held.as_str()) && !the_one_rule && !of_the_sound {
                found.push(format!("{}: {line} in {held:?}", path.display()));
            }
        }
    });
    assert!(seen > 10, "it reads the window's files: {seen}");
    assert!(found.is_empty(), "{found:#?}");
}

/// The window over the other programs has buttons of its own and no way of its own: one gate for both, a picker that only
/// a press in one of the two asks for, and one place that brings Xovê's.
#[test]
fn the_window_over_the_other_programs_has_no_way_of_its_own() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let names = |folder: &str, kind: &str, what: &str| {
        let mut found = Vec::new();
        look_for(&top.join(folder), kind, &mut |path, code| {
            // A test's own hand isn't Xovê.
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.starts_with("e2e_") {
                found.extend(code.matches(what).map(|_| name.clone()));
            }
        });
        found.sort_unstable();
        found
    };
    assert_eq!(names("app/src", "rs", "Gate::only("), ["mod.rs"]);
    assert_eq!(names("app/src", "rs", "set_brought(sharing"), ["mod.rs"]);
    assert_eq!(names("app/src", "rs", ".listen_over("), ["mod.rs"]);
    assert_eq!(names("app/src", "rs", "are_also_in(&over.window"), ["pip.rs"]);
    // The picker says it's open only for `choose`, which only a button or a row calls.
    assert_eq!(
        names("app/ui", "slint", "Sharing.opened("),
        ["over.slint", "sharing.slint"]
    );
    assert_eq!(names("app/ui", "slint", "Sharing.asked +="), [""; 0]);
    let sharing = fs::read_to_string(top.join("app/ui/sharing.slint")).unwrap();
    assert!(sharing.contains("public function choose() { self.asked += 1; }"));
    assert_eq!(sharing.matches("asked += 1").count(), 1);
    for file in ["over.slint", "sharing.slint"] {
        let code = fs::read_to_string(top.join("app/ui").join(file)).unwrap();
        let before = &code[..code.find("Sharing.opened(").unwrap()];
        let handler = before.rfind("changed ").unwrap();
        assert!(before[handler..].starts_with("changed asked =>"), "{file}");
    }
    let bar = fs::read_to_string(top.join("app/ui/room/over-box.slint")).unwrap();
    assert!(bar.contains("Sharing.choose(") && bar.contains("MyCamera.press-camera("));
}

/// Where each of these is, once, with its line.
fn starts_of<'a>(code: &'a str, what: &[&str]) -> Vec<(usize, &'a str)> {
    let mut at = 0;
    let mut all = Vec::new();
    for line in code.split_inclusive('\n') {
        if let Some(first) = what.iter().filter_map(|one| line.find(one)).min() {
            all.push((at + first, line.trim()));
        }
        at += line.len();
    }
    all
}

/// What plays a room is only for hearing. A newer copy of LiveKit's library has to be changed again.
#[test]
fn hearing_a_room_leaves_the_microphone_closed() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let code = fs::read_to_string(top.join("vendor/livekit/src/platform_audio/mod.rs")).unwrap();
    assert!(code.contains("set_adm_recording_enabled(false)"));
    assert!(!code.contains("set_adm_recording_enabled(true)"));
    // One other place, which `WAYS` keeps to what asks for a press.
    assert_eq!(code.matches("set_adm_recording_enabled(").count(), 2);
    let ours = fs::read_to_string(top.join("share/src/capture.rs")).unwrap();
    assert_eq!(ours.matches("allow_recording(true)").count(), 1);
    let opens = ours
        .find("pub fn open(press: &Press<Speaks>)")
        .expect("a press opens it");
    assert!(opens < ours.find("allow_recording(true)").unwrap());
}
