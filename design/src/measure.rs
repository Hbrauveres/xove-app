//! `pieces --measure`: the background on the whole screen for a few seconds, with the mouse going around, and how many
//! frames it reached. The mouse is made up: the real one isn't touched. With a file's name it only saves a picture.
use slint::{ComponentHandle, Image, Timer, TimerMode};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    path::PathBuf,
    rc::Rc,
    time::Duration,
    time::Instant,
};
use xove_design::{Behind, Place, background_of_behind, banner_squares};

const SETTLES: Duration = Duration::from_secs(2);
const LASTS: Duration = Duration::from_secs(8);

pub fn run(picture: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    // As the app does.
    slint::BackendSelector::new().require_d3d().select()?;
    let window = Behind::new()?;
    let background = background_of_behind(&window);
    // In squares already, as the app gives it.
    let squares = crate::example()
        .to_rgba8_premultiplied()
        .and_then(|banner| banner_squares(&banner));
    window.set_banner_of(Image::from_rgba8_premultiplied(
        squares.ok_or("the example has no banner")?,
    ));
    if let Some(file) = picture {
        let places = [
            ("person", Place::Person),
            ("sign-in", Place::SignIn),
            ("stopped", Place::Stopped),
        ];
        let named = |name: &str| file.file_stem().is_some_and(|file| file == name);
        if let Some((_, place)) = places.into_iter().find(|(name, _)| named(name)) {
            window.set_place(place);
        }
        let (shown, failed) = (window.as_weak(), Rc::new(RefCell::new(None)));
        let error = failed.clone();
        Timer::single_shot(Duration::from_millis(2500), move || {
            let saved = shown.upgrade().map(|window| crate::save(window.window(), file));
            *error.borrow_mut() = saved.and_then(Result::err);
            let _ = slint::quit_event_loop();
        });
        window.run()?;
        return failed.take().map_or(Ok(()), Err);
    }
    window.window().set_fullscreen(true);

    // When each began, and how long the one before it took to make.
    let frames: Rc<RefCell<Vec<(Instant, Duration)>>> = Rc::default();
    let (seen, moved, started) = (frames.clone(), background.clone(), Instant::now());
    let (shown, mut pressed) = (window.as_weak(), 0);
    background.on_frame(move |took| {
        seen.borrow_mut().push((Instant::now(), took));
        let time = started.elapsed().as_secs_f32();
        moved.point(Some([
            960.0 + 700.0 * (time * 1.7).sin(),
            540.0 + 380.0 * (time * 2.3).cos(),
        ]));
        if time > 6.0
            && let Some(window) = shown.upgrade()
        {
            window.set_place(Place::Person);
        }
        if time as u32 > pressed {
            pressed = time as u32;
            moved.press();
        }
    });
    let end = Timer::default();
    let (used, last, count) = (window.as_weak(), Timer::default(), frames.clone());
    let unused: Rc<Cell<Option<usize>>> = Rc::default();
    let drawn = unused.clone();
    end.start(TimerMode::SingleShot, SETTLES + LASTS, move || {
        // From here on, as when another window is the one in use.
        if let Some(window) = used.upgrade() {
            window.set_in_use(false);
        }
        let (count, drawn, before) = (count.clone(), drawn.clone(), count.borrow().len());
        last.start(TimerMode::SingleShot, SETTLES, move || {
            drawn.set(Some(count.borrow().len() - before));
            count.borrow_mut().truncate(before);
            let _ = slint::quit_event_loop();
        });
    });
    window.run()?;
    if let Some(drawn) = unused.get() {
        println!("{drawn} frames in {} s while it isn't in use", SETTLES.as_secs());
    }

    let size = window.window().size();
    let times = frames.take();
    let thousandths = |time: Duration| time.as_secs_f32() * 1000.0;
    let (mut gaps, mut took): (Vec<f32>, Vec<f32>) = times
        .windows(2)
        .filter(|pair| pair[0].0 > started + SETTLES)
        .map(|pair| (thousandths(pair[1].0 - pair[0].0), thousandths(pair[1].1)))
        .unzip();
    if gaps.is_empty() {
        return Err("nothing was drawn: is there a graphics card?".into());
    }
    let average = gaps.iter().sum::<f32>() / gaps.len() as f32;
    let late = gaps.iter().filter(|gap| **gap > average * 1.5).count();
    // Late for what it took to make, and not for waiting on the screen or on other programs.
    let ours = took
        .iter()
        .zip(&gaps)
        .filter(|(took, gap)| **gap > average * 1.5 && **took > average);
    let ours = ours.count();
    gaps.sort_by(f32::total_cmp);
    took.sort_by(f32::total_cmp);
    let of = |times: &[f32], part: f32| times[((times.len() - 1) as f32 * part) as usize];
    let at = |part: f32| of(&gaps, part);
    println!(
        "{} x {}: {:.1} frames a second; a frame every {average:.2} ms, half under {:.2}, 99 in 100 under {:.2}, the slowest {:.2}; {late} of {} late",
        size.width,
        size.height,
        1000.0 / average,
        at(0.5),
        at(0.99),
        at(1.0),
        gaps.len(),
    );
    println!(
        "making one took: half under {:.2} ms, 99 in 100 under {:.2}, the longest {:.2}; {ours} of the late ones were late for it",
        of(&took, 0.5),
        of(&took, 0.99),
        of(&took, 1.0),
    );
    Ok(())
}
