//! `pieces --measure`: the background on the whole screen for a few seconds, with the mouse going around, and how many
//! frames it reached. The mouse is made up: the real one isn't touched. With a file's name it only saves a picture.
use slint::{ComponentHandle, Timer, TimerMode};
use std::{cell::RefCell, error::Error, path::PathBuf, rc::Rc, time::Duration, time::Instant};
use xove_design::{Behind, background_of_behind};

const SETTLES: Duration = Duration::from_secs(2);
const LASTS: Duration = Duration::from_secs(8);

pub fn run(picture: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    // As the app does.
    slint::BackendSelector::new().require_d3d().select()?;
    let window = Behind::new()?;
    let background = background_of_behind(&window);
    background.use_it(true);
    if let Some(file) = picture {
        background.keep_still(true);
        let (shown, failed) = (window.as_weak(), Rc::new(RefCell::new(None)));
        let error = failed.clone();
        Timer::single_shot(Duration::from_millis(600), move || {
            let saved = shown.upgrade().map(|window| crate::save(window.window(), file));
            *error.borrow_mut() = saved.and_then(Result::err);
            let _ = slint::quit_event_loop();
        });
        window.run()?;
        return failed.take().map_or(Ok(()), Err);
    }
    window.window().set_fullscreen(true);

    let frames: Rc<RefCell<Vec<Instant>>> = Rc::default();
    let (seen, moved, started) = (frames.clone(), background.clone(), Instant::now());
    let mut pressed = 0;
    background.on_frame(move || {
        seen.borrow_mut().push(Instant::now());
        let time = started.elapsed().as_secs_f32();
        moved.point(Some([
            960.0 + 700.0 * (time * 1.7).sin(),
            540.0 + 380.0 * (time * 2.3).cos(),
        ]));
        if time as u32 > pressed {
            pressed = time as u32;
            moved.press();
        }
    });
    let end = Timer::default();
    end.start(TimerMode::SingleShot, SETTLES + LASTS, || {
        let _ = slint::quit_event_loop();
    });
    window.run()?;

    let size = window.window().size();
    let times = frames.take();
    let mut gaps: Vec<f32> = times
        .windows(2)
        .filter(|pair| pair[0] > started + SETTLES)
        .map(|pair| (pair[1] - pair[0]).as_secs_f32() * 1000.0)
        .collect();
    if gaps.is_empty() {
        return Err("nothing was drawn: is there a graphics card?".into());
    }
    let average = gaps.iter().sum::<f32>() / gaps.len() as f32;
    let late = gaps.iter().filter(|gap| **gap > average * 1.5).count();
    gaps.sort_by(f32::total_cmp);
    let at = |part: f32| gaps[((gaps.len() - 1) as f32 * part) as usize];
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
    Ok(())
}
