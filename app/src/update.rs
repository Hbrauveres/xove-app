//! A version that's too old, its update, and the way from there to Xovê.
use crate::{AppWindow, Showing, Squares, Updating, browser, rooms::is_plain};
use slint::{ComponentHandle, Global, Image};
use xove_core::update::{Update, Updater};

/// Its buttons.
pub fn connect(window: &AppWindow, updater: &Updater) {
    let by = updater.clone();
    window.on_updates(move || by.start());
    let page = updater.page();
    window.on_downloads(move || {
        if let Some(page) = &page {
            browser::open(page, |error| eprintln!("The browser didn't open: {error}"));
        }
    });
    let goes_on = window.as_weak();
    window.on_goes_on_after_update(move || {
        if let Some(window) = goes_on.upgrade() {
            goes_on_to(&window, window.get_after_update());
        }
    });
    let was = window.get_update();
    window.set_update(Updating {
        can: updater.can(),
        ..was
    });
}

/// Shows this, or how the update is going, which goes before it.
pub fn show(window: &AppWindow, showing: Showing, update: Update) {
    let was = window.get_update();
    let (now, instead) = match update {
        Update::Nothing => (was, None),
        Update::TooOld { mine, oldest } => {
            let now = Updating {
                mine: mine.to_string().into(),
                oldest: oldest.to_string().into(),
                ..was
            };
            (now, Some(Showing::TooOld))
        }
        Update::Failed => (was, Some(Showing::UpdateFailed)),
        Update::Working(part) => (Updating { part, ..was }, Some(Showing::Updating)),
        Update::Done => (Updating { part: 1.0, ..was }, Some(Showing::Updating)),
    };
    window.set_update(now);
    if update == Update::Done {
        window.set_after_update(showing);
        window.set_update_done(true);
        if window.get_full_stayed() {
            return goes_on_to(window, showing);
        }
    } else {
        window.set_update_done(false);
        if !matches!(update, Update::Working(_)) {
            window.set_full_stayed(false);
        }
    }
    let Some(instead) = instead else {
        return window.set_showing(showing);
    };
    // There's no way out of a room from these screens, and nobody should be heard in one without knowing it.
    if window.get_showing() == Showing::App {
        window.invoke_exit_mine();
    }
    window.set_showing(instead);
}

/// From a bar that was full for a moment to what comes next: Xovê comes with its own wave, out of the middle of the logo.
/// Until it's known what that is, the full bar stays.
fn goes_on_to(window: &AppWindow, showing: Showing) {
    if showing == Showing::Opening {
        return;
    }
    let from_bar = window.get_showing() == Showing::Updating;
    if !from_bar || showing != Showing::App {
        return window.set_showing(showing);
    }
    let (x, y) = (window.get_logo_x(), window.get_logo_y());
    let before = (!is_plain(window))
        .then(|| window.window().take_snapshot().ok())
        .flatten();
    // With no picture of what was there, or no moves, it just changes.
    window.set_comes_at_once(true);
    window.set_showing(showing);
    if let Some(before) = before {
        let [one, other] = xove_design::tones_of(None);
        Squares::get(window).invoke_start_wave(Image::from_rgba8(before), x, y, one, other, false, true);
    }
}

#[cfg(test)]
mod drawn;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Copies, MarkSays, WaitCounts, Waits};
    use i_slint_backend_testing::{
        ElementHandle, MotionPreference, init_no_event_loop, mock_elapsed_time, set_motion_preference,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::{Arc, Mutex},
        time::Duration,
    };
    use xove_core::{
        Url,
        update::{Told, Updates},
        version::Version,
    };

    /// One that's made up. What's told to it is the test's.
    #[derive(Default)]
    struct MadeUp(Mutex<Vec<Told>>);

    impl Updates for MadeUp {
        fn start(&self, told: Told) {
            self.0.lock().unwrap().push(told);
        }

        fn page(&self) -> Url {
            "https://example.com/download".parse().unwrap()
        }
    }

    fn too_old() -> Update {
        let [mine, oldest] = ["0.1.0", "0.3.0"].map(|words| Version::read(words).unwrap());
        Update::TooOld { mine, oldest }
    }

    fn opened(updater: &Updater) -> AppWindow {
        // Once in each test's own thread.
        thread_local!(static HERE: () = init_no_event_loop());
        HERE.with(|()| ());
        set_motion_preference(MotionPreference::NoPreference);
        let window = AppWindow::new().unwrap();
        crate::window::says(&window);
        connect(&window, updater);
        window.show().unwrap();
        window
    }

    fn there(window: &AppWindow, label: &str) -> bool {
        ElementHandle::find_by_accessible_label(window, label)
            .next()
            .is_some()
    }

    fn press(window: &AppWindow, label: &str) {
        ElementHandle::find_by_accessible_label(window, label)
            .next()
            .unwrap_or_else(|| panic!("no {label}"))
            .invoke_accessible_default_action();
    }

    fn pass(millis: u64) {
        for _ in 0..millis / 16 {
            mock_elapsed_time(Duration::from_millis(16));
        }
    }

    #[test]
    fn with_nothing_to_update_it_with_no_button_is_there() {
        let window = opened(&Updater::new(None));
        show(&window, Showing::SignIn, too_old());
        pass(800);
        assert!(there(&window, "Update Xovê") && there(&window, "This version is no longer supported."));
        assert!(there(
            &window,
            "Installed version: 0.1.0. Required: 0.3.0 or later."
        ));
        assert!(!there(&window, "Update and restart"));
        assert_eq!(Waits::get(&window).get_says(), MarkSays::Update);
        show(&window, Showing::SignIn, Update::Nothing);
        pass(800);
        assert!(there(&window, "Continue with Google"));
    }

    #[test]
    fn it_updates_fails_and_tries_again() {
        let by = Arc::<MadeUp>::default();
        let window = opened(&Updater::new(Some(by.clone())));
        show(&window, Showing::App, too_old());
        pass(800);
        press(&window, "Update and restart");
        assert_eq!(by.0.lock().unwrap().len(), 1);
        show(&window, Showing::App, Update::Working(0.0));
        pass(800);
        let waits = Waits::get(&window);
        assert!(waits.get_works() && waits.get_counts() == WaitCounts::Update);
        show(&window, Showing::App, Update::Working(0.5));
        pass(1500);
        assert!(
            (48..=50).contains(&waits.get_percent()),
            "{}",
            waits.get_percent()
        );
        by.0.lock().unwrap().pop().unwrap().failed();
        show(&window, Showing::App, Update::Failed);
        pass(800);
        assert!(there(&window, "Update failed") && there(&window, "The download could not be completed."));
        assert!(there(&window, "Download in the browser"));
        assert_eq!(waits.get_says(), MarkSays::Failed);
        press(&window, "Try again");
        assert_eq!(by.0.lock().unwrap().len(), 1, "another try");
        show(&window, Showing::App, Update::Working(0.0));
        pass(300);
        assert_eq!(waits.get_percent(), 0);
    }

    #[test]
    fn a_screen_reader_hears_how_far_it_is_and_none_of_the_jokes() {
        let window = opened(&Updater::new(None));
        show(&window, Showing::App, Update::Working(0.4));
        pass(2000);
        let bars: Vec<_> = ElementHandle::find_by_accessible_label(&window, "Updating Xovê")
            .filter_map(|one| one.accessible_value())
            .collect();
        assert_eq!(bars, ["40%"]);
        let line = Waits::get(&window).get_line();
        assert!(!line.is_empty() && !there(&window, &line), "{line}");
    }

    #[test]
    fn the_lines_change_about_every_three_seconds() {
        let window = opened(&Updater::new(None));
        show(&window, Showing::App, Update::Working(0.4));
        pass(200);
        let waits = Waits::get(&window);
        let (mut last, mut changes) = (waits.get_line(), 0);
        for _ in 0..30 {
            pass(500);
            changes += usize::from(waits.get_line() != last);
            last = waits.get_line();
        }
        assert!((4..=7).contains(&changes), "{changes} in fifteen seconds");
    }

    #[test]
    fn done_the_full_bar_stays_a_moment_and_home_comes_when_its_ready() {
        for ready_first in [true, false] {
            let window = opened(&Updater::new(None));
            let first = if ready_first {
                Showing::App
            } else {
                Showing::Opening
            };
            show(&window, first, Update::Working(0.9));
            pass(1000);
            show(&window, first, Update::Done);
            pass(480);
            assert!(window.get_showing() == Showing::Updating);
            pass(1500);
            if !ready_first {
                // Long after: Home isn't known yet, so the full bar is still there.
                assert!(window.get_showing() == Showing::Updating);
                show(&window, Showing::App, Update::Done);
            }
            assert!(window.get_showing() == Showing::App && window.get_comes_at_once());
            // And it never comes back to the bar.
            show(&window, Showing::App, Update::Done);
            assert!(window.get_showing() == Showing::App);
        }
    }

    #[test]
    fn the_wave_to_home_covers_everything_from_the_middle_of_the_logo() {
        let window = opened(&Updater::new(None));
        window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
        show(&window, Showing::App, Update::Working(1.0));
        pass(300);
        let logo = ElementHandle::find_by_accessible_label(&window, "Xovê")
            .find(|one| (one.size().width - one.size().height).abs() < 0.1 && one.size().width > 60.0)
            .unwrap();
        let middle = [
            logo.absolute_position().x + logo.size().width / 2.0,
            logo.absolute_position().y + logo.size().height / 2.0,
        ];
        let said = [window.get_logo_x(), window.get_logo_y()];
        assert!(
            middle.iter().zip(said).all(|(is, said)| (is - said).abs() < 1.5),
            "{middle:?} {said:?}"
        );
    }

    #[test]
    fn a_version_thats_too_old_leaves_the_room_first() {
        let window = opened(&Updater::new(None));
        window.set_showing(Showing::App);
        let left = Rc::new(Cell::new(0));
        let count = left.clone();
        window.on_exit_mine(move || count.set(count.get() + 1));
        show(&window, Showing::App, too_old());
        show(&window, Showing::App, too_old());
        assert_eq!(left.get(), 1);
    }

    #[test]
    fn the_crash_screen_copies_the_log_and_says_so_for_two_seconds() {
        let window = opened(&Updater::new(None));
        let asked = Rc::new(RefCell::new(0));
        let count = asked.clone();
        window.on_asks_for_crash_log(move || *count.borrow_mut() += 1);
        window.set_showing(Showing::Crashed);
        pass(800);
        assert!(there(&window, "Something went wrong") && there(&window, "Reopen Xovê"));
        assert_eq!(Waits::get(&window).get_says(), MarkSays::Failed);
        press(&window, "Copy the crash log");
        assert_eq!(*asked.borrow(), 1);
        assert!(!there(&window, "Copied"), "only once it is");
        window.set_crash_log(Copies {
            turn: 1,
            words: "the log".into(),
        });
        pass(100);
        assert!(there(&window, "Copied"));
        pass(2100);
        assert!(there(&window, "Copy the crash log"));
    }
}
