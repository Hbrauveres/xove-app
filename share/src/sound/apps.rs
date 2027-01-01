//! Which apps can be heard now, for the page where they're chosen, and for what records them one by one. It only reads
//! Windows' list: nothing is recorded.
use super::programs;
use crate::sources::{Small, about_file, file_icon, path};
use anyhow::{Context, Result};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
use windows::{
    Win32::{
        Foundation::S_OK,
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
    },
    core::Interface,
};
use xove_core::apps::{App, Session, by_app};

pub struct AppHeard {
    pub app: App,
    pub icon: Option<Small>,
}

/// Anything quieter is silence.
const SILENT: f32 = 0.0001;

/// Each app once, in no order, and never Xovê. Windows may take long to answer: it's asked on a thread that can wait.
pub fn apps_heard() -> Result<Vec<AppHeard>> {
    let (sessions, all) = (sessions()?, programs::all()?);
    let apps = by_app(&sessions, std::process::id(), programs::desktop(), &all);
    let apps = apps.into_iter().map(|(program, key, plays)| {
        let (name, icon) = looks_of(program);
        let file = || {
            let file = all.iter().find(|one| one.id == program);
            file.map_or_else(|| key.file().to_owned(), |one| without_exe(&one.file))
        };
        let name = name.unwrap_or_else(file);
        AppHeard {
            app: App { key, name, plays },
            icon,
        }
    });
    Ok(apps.collect())
}

/// A file's name, without what every program's ends in.
pub(crate) fn without_exe(file: &str) -> String {
    let end = file.len().saturating_sub(4);
    match file.get(end..) {
        Some(last) if end > 0 && last.eq_ignore_ascii_case(".exe") => file[..end].to_owned(),
        _ => file.to_owned(),
    }
}

type Looks = (Option<String>, Option<Small>);

/// What its file says it's called, and its icon. Each file is read once: the page asks every second.
fn looks_of(program: u32) -> Looks {
    static KNOWN: LazyLock<Mutex<HashMap<String, Looks>>> = LazyLock::new(Mutex::default);
    let Some(path) = path(program) else {
        return (None, None);
    };
    if let Some(known) = crate::send::lock(&KNOWN).get(&path) {
        return known.clone();
    }
    let looks = (about_file(&path), file_icon(&path));
    crate::send::lock(&KNOWN).insert(path, looks.clone());
    looks
}

/// This thread may ask Windows' objects, until it's let go of.
struct Asks(bool);

impl Asks {
    fn new() -> Self {
        // SAFETY: undone once, on this thread, when it was done here. A thread that's set up otherwise can ask too.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: said above. What was asked for is let go of before.
            unsafe { CoUninitialize() };
        }
    }
}

/// Every program that has a sound open on any output that's on, once for each sound, without Windows' own sounds. It may wait
/// for ever.
pub(super) fn sessions() -> Result<Vec<Session>> {
    let _asks = Asks::new();
    let mut found = Vec::new();
    // SAFETY: plain calls, whose answers are checked. Each object lets go of itself before `_asks` does.
    unsafe {
        let outputs: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let outputs = outputs.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let (count, mut answered) = (outputs.GetCount()?, 0);
        for at in 0..count {
            // One that was unplugged meanwhile, or can't say, doesn't hide the others.
            if let Ok(output) = outputs.Item(at)
                && of_output(&output, &mut found).is_ok()
            {
                answered += 1;
            }
        }
        (count == 0 || answered > 0)
            .then_some(())
            .context("no output says who has a sound")?;
    }
    Ok(found)
}

/// SAFETY: on a thread that may ask.
unsafe fn of_output(output: &IMMDevice, found: &mut Vec<Session>) -> Result<()> {
    // SAFETY: as in `sessions`.
    unsafe {
        let manager: IAudioSessionManager2 = output.Activate(CLSCTX_ALL, None)?;
        let all = manager.GetSessionEnumerator()?;
        for at in 0..all.GetCount()? {
            let Ok(one) = all
                .GetSession(at)
                .and_then(|one| one.cast::<IAudioSessionControl2>())
            else {
                continue;
            };
            let (Ok(program), Ok(state)) = (one.GetProcessId(), one.GetState()) else {
                continue;
            };
            if program == 0 || state == AudioSessionStateExpired || one.IsSystemSoundsSession() == S_OK {
                continue;
            }
            // Windows doesn't promise a meter for each. Without it, one that's open plays.
            let loud = || {
                let meter = one.cast::<IAudioMeterInformation>();
                let peak = meter.and_then(|meter| meter.GetPeakValue());
                peak.map_or(true, |peak| peak > SILENT)
            };
            found.push(Session {
                program,
                plays: state == AudioSessionStateActive && loud(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_without_a_name_is_called_as_its_file() {
        for (file, name) in [
            ("game.exe", "game"),
            ("Game.EXE", "Game"),
            (".exe", ".exe"),
            ("é", "é"),
            ("a.exe.exe", "a.exe"),
        ] {
            assert_eq!(without_exe(file), name);
        }
    }

    /// This test itself: it has no description, and is read twice from two places.
    #[test]
    fn a_program_that_runs_has_a_look_and_one_thats_gone_has_none() {
        let own = looks_of(std::process::id());
        assert_eq!(own, looks_of(std::process::id()));
        assert_eq!(looks_of(u32::MAX), (None, None));
    }

    #[test]
    fn a_program_of_windows_has_its_name_and_its_icon() {
        let path = r"C:\Windows\explorer.exe";
        assert!(about_file(path).is_some_and(|name| !name.is_empty()));
        let icon = file_icon(path).unwrap();
        assert_eq!((icon.width, icon.height), (32, 32));
        assert!(icon.points.as_chunks::<4>().0.iter().any(|point| point[3] == 255));
        assert_eq!(file_icon(r"C:\there is no such program.exe"), None);
    }

    /// Only by hand: it asks this PC who has a sound, and records nothing.
    #[test]
    #[ignore = "reads this PC's own list of sounds"]
    fn who_has_a_sound_here() {
        for one in apps_heard().unwrap() {
            println!("{:?}, icon: {}", one.app, one.icon.is_some());
        }
    }
}
