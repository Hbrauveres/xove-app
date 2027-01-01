//! Where the window opens: the rules, and the small file that remembers. Sizes are what's seen, in the screen's pixels.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// How much of this is in sight under these, from 0 to 1.
pub fn seen(of: Rect, over: &[Rect]) -> f64 {
    let sides = |start: fn(&Rect) -> i32, long: fn(&Rect) -> i32| {
        let (least, most) = (start(&of), start(&of) + long(&of));
        let mut all: Vec<i32> = over
            .iter()
            .flat_map(|one| [start(one), start(one) + long(one)])
            .collect();
        all.retain(|side| (least..most).contains(side));
        all.extend([least, most]);
        all.sort_unstable();
        all.dedup();
        all
    };
    // Between two sides next to each other, it's all covered or all in sight.
    let (across, down) = (
        sides(|one| one.x, |one| one.width),
        sides(|one| one.y, |one| one.height),
    );
    let mut free = 0;
    for y in down.windows(2) {
        for x in across.windows(2) {
            let covers = |one: &Rect| {
                one.x <= x[0] && x[1] <= one.x + one.width && one.y <= y[0] && y[1] <= one.y + one.height
            };
            if !over.iter().any(covers) {
                free += i64::from(x[1] - x[0]) * i64::from(y[1] - y[0]);
            }
        }
    }
    let whole = i64::from(of.width) * i64::from(of.height);
    if whole > 0 {
        free as f64 / whole as f64
    } else {
        0.0
    }
}

/// Whether the window is out of sight while another program is in use. That one may be on another screen, or smaller.
#[derive(Default)]
pub struct Sight {
    away: bool,
    looks: u8,
}

impl Sight {
    /// Says when it changed. Not from one look: a window that's dragged past covers it for a moment.
    pub fn look(&mut self, seen: f64) -> Option<bool> {
        // At the half itself it would go out and back.
        let away = seen < if self.away { 0.6 } else { 0.5 };
        if away == self.away {
            self.looks = 0;
            return None;
        }
        self.looks += 1;
        (self.looks >= 2).then(|| {
            (self.away, self.looks) = (away, 0);
            away
        })
    }
}

/// The smallest the window gets, before the display's scale: the size the screens are drawn for.
pub const SMALLEST: (f64, f64) = (1280.0, 720.0);
/// How much of the screen it takes the first time.
const FIRST: f64 = 0.75;
/// How much of the title bar has to be in sight to call the window reachable, before the display's scale.
const REACHABLE: (f64, f64) = (120.0, 18.0);
const BAR: f64 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub whole: Rect,
    /// Without the taskbar.
    pub free: Rect,
    pub scale: f64,
    pub main: bool,
}

/// What the file holds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(flatten)]
    pub seen: Rect,
    /// The scale of the screen it was on, so it comes back as big to the eye when that changes.
    pub scale: f64,
    pub maximized: bool,
}

/// Where to open: when maximized, `seen` is where it goes back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub seen: Rect,
    pub maximized: bool,
}

pub fn smallest(screen: &Screen) -> (i32, i32) {
    let at = |size: f64, free: i32| ((size * screen.scale).round() as i32).min(free);
    (
        at(SMALLEST.0, screen.free.width),
        at(SMALLEST.1, screen.free.height),
    )
}

pub fn open_at(saved: Option<Saved>, screens: &[Screen]) -> Option<Place> {
    let main = screens.iter().find(|screen| screen.main).or(screens.first())?;
    Some(
        saved
            .and_then(|saved| again(saved, screens))
            .unwrap_or_else(|| Place {
                seen: first_time(main),
                maximized: false,
            }),
    )
}

impl Place {
    /// Looking the same, for when Windows mustn't be asked to maximize it.
    pub fn not_maximized(self, screens: &[Screen]) -> Self {
        let on = |screen: &&Screen| {
            let (width, height) = shared(self.seen, screen.free);
            i64::from(width) * i64::from(height)
        };
        let free = screens.iter().max_by_key(on).map(|screen| screen.free);
        Self {
            seen: free.filter(|_| self.maximized).unwrap_or(self.seen),
            maximized: false,
        }
    }
}

fn first_time(screen: &Screen) -> Rect {
    let least = smallest(screen);
    let part = |whole: i32, least: i32, free: i32| ((f64::from(whole) * FIRST) as i32).max(least).min(free);
    let (width, height) = (
        part(screen.whole.width, least.0, screen.free.width),
        part(screen.whole.height, least.1, screen.free.height),
    );
    Rect {
        x: screen.free.x + (screen.free.width - width) / 2,
        y: screen.free.y + (screen.free.height - height) / 2,
        width,
        height,
    }
}

/// As it was, if its bar can still be reached and it still fits on the screens there are.
fn again(saved: Saved, screens: &[Screen]) -> Option<Place> {
    let bar = |seen: Rect, scale: f64| Rect {
        height: (BAR * scale) as i32,
        ..seen
    };
    let screen = screens.iter().max_by_key(|screen| {
        let (width, height) = shared(bar(saved.seen, saved.scale), screen.free);
        i64::from(width) * i64::from(height)
    })?;
    let least = smallest(screen);
    let resized = |size: i32| (f64::from(size) * screen.scale / saved.scale).round() as i32;
    let seen = Rect {
        width: resized(saved.seen.width).max(least.0),
        height: resized(saved.seen.height).max(least.1),
        ..saved.seen
    };
    let reach = shared(bar(seen, screen.scale), screen.free);
    if f64::from(reach.0) < REACHABLE.0 * screen.scale || f64::from(reach.1) < REACHABLE.1 * screen.scale {
        return None;
    }
    // It can lie across two screens, but not be bigger than all of them.
    let across = |from: fn(&Rect) -> i32, to: fn(&Rect) -> i32| {
        let ends = screens.iter().map(|screen| to(&screen.whole)).max();
        let starts = screens.iter().map(|screen| from(&screen.whole)).min();
        ends.zip(starts).map_or(0, |(end, start)| end - start)
    };
    let fits = seen.width <= across(|r| r.x, |r| r.x + r.width)
        && seen.height <= across(|r| r.y, |r| r.y + r.height);
    fits.then_some(Place {
        seen,
        maximized: saved.maximized,
    })
}

/// How wide and tall the part two rectangles share is.
fn shared(a: Rect, b: Rect) -> (i32, i32) {
    let along = |a: i32, long: i32, b: i32, other: i32| ((a + long).min(b + other) - a.max(b)).max(0);
    (
        along(a.x, a.width, b.x, b.width),
        along(a.y, a.height, b.y, b.height),
    )
}

/// Where a server's Xovê keeps its files. Each has its own: two of them can be open side by side.
pub fn folder(local: &Path, name: &str) -> PathBuf {
    // An address can have what a folder's name can't, such as [::1].
    let folder = name.replace(
        |letter: char| !letter.is_alphanumeric() && !"-.".contains(letter),
        "_",
    );
    local.join("Xove").join(folder)
}

/// Nothing when there's no file, or when what's in it can't be a window.
pub fn read(file: &Path) -> Option<Saved> {
    let saved: Saved = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let sane = |value: i32, from: i32| (from..=100_000).contains(&value);
    let Rect { x, y, width, height } = saved.seen;
    let all_sane = sane(x, -100_000) && sane(y, -100_000) && sane(width, 1) && sane(height, 1);
    (all_sane && (0.5..=10.0).contains(&saved.scale)).then_some(saved)
}

/// Written beside it and then renamed, so a crash in the middle leaves the old one.
pub fn write(file: &Path, saved: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_vec(saved)?)?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn whats_in_sight_is_what_no_window_covers() {
        let xove = rect(1920, 0, 1000, 1000);
        for (over, left) in [
            (vec![], 1.0),
            (vec![rect(0, 0, 1920, 1080)], 1.0),
            (vec![rect(1900, -20, 2000, 2000)], 0.0),
            (vec![rect(1920, 0, 500, 1000)], 0.5),
            (vec![rect(1920, 0, 500, 1000), rect(2170, 0, 500, 1000)], 0.25),
            (vec![rect(2120, 200, 500, 500)], 0.75),
        ] {
            assert!((seen(xove, &over) - left).abs() < 1e-9, "{over:?}");
        }
        assert_eq!(seen(rect(0, 0, 0, 0), &[]), 0.0);
    }

    #[test]
    fn its_out_of_sight_once_mostly_covered_and_never_for_one_look() {
        let mut sight = Sight::default();
        for (seen, says) in [
            (1.0, None),
            (0.5, None),
            (0.1, None),
            (0.9, None),
            (0.1, None),
            (0.1, Some(true)),
            (0.0, None),
            (0.55, None),
            (0.55, None),
            (0.7, None),
            (0.7, Some(false)),
            (0.55, None),
            (0.55, None),
        ] {
            assert_eq!(sight.look(seen), says, "{seen}");
        }
    }

    /// A screen with a taskbar of 48 at the bottom, as Windows 11 has.
    fn screen(x: i32, y: i32, width: i32, height: i32, scale: f64) -> Screen {
        let taskbar = (48.0 * scale) as i32;
        Screen {
            whole: rect(x, y, width, height),
            free: rect(x, y, width, height - taskbar),
            scale,
            main: (x, y) == (0, 0),
        }
    }

    fn full_hd() -> Screen {
        screen(0, 0, 1920, 1080, 1.0)
    }

    fn saved(seen: Rect) -> Saved {
        Saved {
            seen,
            scale: 1.0,
            maximized: false,
        }
    }

    fn opens(saved: Option<Saved>, screens: &[Screen]) -> Rect {
        open_at(saved, screens).unwrap().seen
    }

    #[test]
    fn the_first_time_it_takes_three_quarters_of_the_main_screen_in_its_middle() {
        assert_eq!(opens(None, &[full_hd()]), rect(240, 111, 1440, 810));
        let second = screen(-2560, 0, 2560, 1440, 1.0);
        assert_eq!(opens(None, &[second, full_hd()]), rect(240, 111, 1440, 810));
        assert_eq!(
            opens(None, &[screen(0, 0, 3840, 2160, 1.0)]),
            rect(480, 246, 2880, 1620)
        );
    }

    #[test]
    fn it_is_never_smaller_than_the_screens_are_drawn_for() {
        // Three quarters of this one would be 1200 x 675 to the eye.
        let screen = screen(0, 0, 2400, 1350, 1.5);
        assert_eq!(smallest(&screen), (1920, 1080));
        assert_eq!(opens(None, &[screen]), rect(240, 99, 1920, 1080));
        let small = saved(rect(100, 100, 300, 200));
        assert_eq!(opens(Some(small), &[full_hd()]), rect(100, 100, 1280, 720));
    }

    #[test]
    fn on_a_screen_too_small_for_that_it_takes_the_free_space() {
        // A laptop at 150%: 1280 x 720 to the eye, less the taskbar.
        let laptop = screen(0, 0, 1920, 1080, 1.5);
        assert_eq!(smallest(&laptop), (1920, 1008));
        assert_eq!(opens(None, &[laptop]), laptop.free);
    }

    #[test]
    fn it_opens_as_it_was() {
        let was = rect(37, 52, 1500, 900);
        assert_eq!(opens(Some(saved(was)), &[full_hd()]), was);
        let maximized = Saved {
            maximized: true,
            ..saved(was)
        };
        assert_eq!(
            open_at(Some(maximized), &[full_hd()]),
            Some(Place {
                seen: was,
                maximized: true
            })
        );
        // Partly off the screen, or across two: it was put there.
        let low = rect(900, 600, 1400, 800);
        assert_eq!(opens(Some(saved(low)), &[full_hd()]), low);
        let both = [full_hd(), screen(1920, 0, 1920, 1080, 1.0)];
        let across = rect(1000, 100, 2400, 900);
        assert_eq!(opens(Some(saved(across)), &both), across);
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_not_used() {
        let there = Saved {
            maximized: true,
            ..saved(rect(2100, 100, 1500, 900))
        };
        let both = [full_hd(), screen(1920, 0, 1920, 1080, 1.0)];
        assert_eq!(opens(Some(there), &both), there.seen);
        let first = open_at(None, &[full_hd()]);
        assert_eq!(open_at(Some(there), &[full_hd()]), first);
        // Its bar is above the screen, or only a corner of it is left: it couldn't be dragged back.
        for lost in [rect(100, -60, 1500, 900), rect(1850, 100, 1500, 900)] {
            assert_eq!(open_at(Some(saved(lost)), &[full_hd()]), first, "{lost:?}");
        }
        // Bigger than the only screen left.
        assert_eq!(open_at(Some(saved(rect(0, 0, 3000, 1000))), &[full_hd()]), first);
    }

    #[test]
    fn it_is_as_big_to_the_eye_when_the_scale_changed() {
        let was = saved(rect(40, 40, 1400, 800));
        assert_eq!(
            opens(Some(was), &[screen(0, 0, 3840, 2160, 2.0)]),
            rect(40, 40, 2800, 1600)
        );
        // Most of it was past the left side, and it got smaller: all of it would be there.
        let past = Saved {
            scale: 2.0,
            ..saved(rect(-1400, 40, 2560, 1440))
        };
        let same = [screen(0, 0, 3840, 2160, 1.0)];
        assert_eq!(open_at(Some(past), &same), open_at(None, &same));
    }

    #[test]
    fn behind_another_program_it_only_looks_maximized() {
        let screens = [full_hd(), screen(1920, 0, 2560, 1440, 1.0)];
        let seen = rect(2000, 100, 1300, 800);
        let place = |maximized| Place { seen, maximized }.not_maximized(&screens);
        let same = |seen| Place {
            seen,
            maximized: false,
        };
        assert_eq!(place(true), same(screens[1].free));
        assert_eq!(place(false), same(seen));
    }

    #[test]
    fn with_no_screen_there_is_no_place() {
        assert_eq!(open_at(None, &[]), None);
    }

    #[test]
    fn each_server_has_its_file_in_a_folder_windows_accepts() {
        let at = |name| folder(Path::new("local"), name).join("window.json");
        let is = |folder: &str| Path::new("local").join("Xove").join(folder).join("window.json");
        assert_eq!(at("api.example"), is("api.example"));
        assert_eq!(at("[::1]"), is("___1_"));
    }

    #[test]
    fn what_is_written_is_what_is_read() {
        let folder = Path::new(env!("OUT_DIR")).join(format!("place-{}", std::process::id()));
        let file = super::folder(&folder, "localhost").join("window.json");
        assert_eq!(read(&file), None);
        for x in [-300, 40] {
            let was = Saved {
                maximized: true,
                ..saved(rect(x, 40, 1400, 800))
            };
            write(&file, &was).unwrap();
            assert_eq!(read(&file), Some(was));
        }
        let sizes = |x: &str, width: &str, scale: &str| {
            format!(r#"{{"x":{x},"y":0,"width":{width},"height":800,"scale":{scale},"maximized":false}}"#)
        };
        let good = sizes("0", "1400", "1.0");
        fs::write(&file, &good).unwrap();
        assert!(read(&file).is_some());
        for broken in [
            String::new(),
            "{".into(),
            "{}".into(),
            good[..good.len() / 2].into(),
            sizes("0", "-5", "1.0"),
            sizes("0", "0", "1.0"),
            sizes("0", "1400", "0"),
            sizes("0", "1400", "1e300"),
            sizes("2000000000", "1400", "1.0"),
            sizes("99999999999999", "1400", "1.0"),
        ] {
            fs::write(&file, &broken).unwrap();
            assert_eq!(read(&file), None, "{broken}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
