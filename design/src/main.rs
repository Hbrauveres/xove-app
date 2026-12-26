//! Opens the page with every piece. With `--pictures <folder>` it saves a picture of each view there and closes.
use slint::{ComponentHandle, PhysicalSize, Timer};
use std::{cell::RefCell, error::Error, fs::File, path::PathBuf, rc::Rc, time::Duration};
use xove_design::Page;

const VIEWS: [&str; 4] = ["pieces", "states", "icons", "colours"];
/// For a view to be drawn after it's chosen.
const DRAWN: Duration = Duration::from_millis(400);

fn main() -> Result<(), Box<dyn Error>> {
    // Read for what the page should do, never for a security decision.
    // nosemgrep: rust.lang.security.args.args
    let mut arguments = std::env::args().skip(1);
    let folder = match (arguments.next().as_deref(), arguments.next()) {
        (None, _) => None,
        (Some("--pictures"), Some(folder)) => Some(PathBuf::from(folder)),
        _ => return Err("only `--pictures <folder>` is known".into()),
    };
    let page = Page::new()?;
    let Some(folder) = folder else {
        return Ok(page.run()?);
    };

    let failed: Rc<RefCell<Option<Box<dyn Error>>>> = Rc::default();
    let (first, errors) = (page.as_weak(), failed.clone());
    Timer::single_shot(DRAWN, move || take(first, folder, 0, errors));
    page.run()?;
    failed.take().map_or(Ok(()), Err)
}

/// Each view in turn, then it closes.
fn take(page: slint::Weak<Page>, folder: PathBuf, view: usize, failed: Rc<RefCell<Option<Box<dyn Error>>>>) {
    let Some(name) = VIEWS.get(view) else {
        let _ = slint::quit_event_loop();
        return;
    };
    if let Some(page) = page.upgrade() {
        page.set_view(view as i32);
        // Only an open window knows its screen's scale, so it's here and not before.
        let scale = page.window().scale_factor();
        page.window().set_size(PhysicalSize::new(
            (1920.0 * scale) as u32,
            (1080.0 * scale) as u32,
        ));
    }
    Timer::single_shot(DRAWN, move || {
        let Some(open) = page.upgrade() else { return };
        if let Err(error) = save(&open, folder.join(format!("{name}.png"))) {
            *failed.borrow_mut() = Some(error);
            let _ = slint::quit_event_loop();
            return;
        }
        take(page, folder, view + 1, failed);
    });
}

fn save(page: &Page, path: PathBuf) -> Result<(), Box<dyn Error>> {
    let picture = page.window().take_snapshot()?;
    let mut file = png::Encoder::new(File::create(path)?, picture.width(), picture.height());
    file.set_color(png::ColorType::Rgba);
    file.set_depth(png::BitDepth::Eight);
    file.write_header()?.write_image_data(picture.as_bytes())?;
    Ok(())
}
