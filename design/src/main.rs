//! Opens the page with every piece. With `--pictures <folder>` it saves a picture of each view there and closes.
use slint::{Color, ComponentHandle, PhysicalSize, Timer};
use std::{cell::RefCell, error::Error, fs::File, path::PathBuf, rc::Rc, time::Duration};
use xove_design::{Page, ToastKind, ToastLine, light, toasts_of_page};

/// A picture: its name, the view, and what's open over it (`Page.open-one`'s number).
const PICTURES: [(&str, i32, i32); 20] = [
    ("pieces", 0, NOTHING),
    ("states", 1, NOTHING),
    ("icons", 2, NOTHING),
    ("colours", 3, NOTHING),
    ("card", 5, NOTHING),
    ("card-lit", 6, NOTHING),
    ("card-tall", 7, NOTHING),
    ("menu-message", 4, 0),
    ("menu-me", 4, 1),
    ("menu-person", 4, 2),
    ("menu-player", 4, 3),
    ("dialog-room", 4, 4),
    ("dialog-member", 4, 5),
    ("dialog-message", 4, 6),
    ("dialog-sign-out", 4, 7),
    ("toast", 4, NOTHING),
    ("toast-note", 4, NOTHING),
    ("toast-warning", 4, NOTHING),
    ("toast-bad", 4, NOTHING),
    ("toast-waiting", 4, NOTHING),
];
/// The design's example of a banner.
const BANNER: [(Color, f32); 4] = [
    (Color::from_rgb_u8(0x2b, 0x14, 0x60), 0.0),
    (Color::from_rgb_u8(0x7a, 0x1f, 0x5c), 0.38),
    (Color::from_rgb_u8(0xe5, 0x24, 0x3b), 0.62),
    (Color::from_rgb_u8(0xf0, 0xb2, 0x32), 1.0),
];
const NOTHING: i32 = -1;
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
    page.set_light(light(&BANNER));
    let toasts = toasts_of_page(&page);
    let said = toasts.clone();
    page.on_say(move |text, kind| match kind {
        ToastKind::Note => said.note(text),
        ToastKind::Good => said.good(text),
        ToastKind::Warning => said.warning(text),
        ToastKind::Bad => said.bad(text),
    });
    let Some(folder) = folder else {
        return Ok(page.run()?);
    };

    let failed: Rc<RefCell<Option<Box<dyn Error>>>> = Rc::default();
    let (first, errors) = (page.as_weak(), failed.clone());
    Timer::single_shot(DRAWN, move || take(first, folder, 0, errors, toasts));
    page.run()?;
    failed.take().map_or(Ok(()), Err)
}

/// Each view in turn, then it closes.
fn take(
    page: slint::Weak<Page>,
    folder: PathBuf,
    index: usize,
    failed: Rc<RefCell<Option<Box<dyn Error>>>>,
    toasts: ToastLine,
) {
    let Some(&(name, view, open)) = PICTURES.get(index) else {
        let _ = slint::quit_event_loop();
        return;
    };
    if let Some(page) = page.upgrade() {
        page.set_view(view);
        page.invoke_open_one(open);
        toasts.dismiss();
        match name {
            "toast" => toasts.good("Link copied"),
            "toast-note" => toasts.note("Rafa joined the room"),
            "toast-warning" => toasts.warning("Your mic is off."),
            "toast-bad" => toasts.bad("Couldn't save. Try again."),
            "toast-waiting" => {
                toasts.good("Saved");
                toasts.warning("Your mic is off.");
                toasts.bad("Couldn't save. Try again.");
            }
            _ => {}
        }
        // Only an open window knows its screen's scale, so it's here and not before.
        let scale = page.window().scale_factor();
        page.window().set_size(PhysicalSize::new(
            (1920.0 * scale) as u32,
            (1080.0 * scale) as u32,
        ));
    }
    Timer::single_shot(DRAWN, move || {
        let Some(shown) = page.upgrade() else { return };
        if let Err(error) = save(&shown, folder.join(format!("{name}.png"))) {
            *failed.borrow_mut() = Some(error);
            let _ = slint::quit_event_loop();
            return;
        }
        take(page, folder, index + 1, failed, toasts);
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
