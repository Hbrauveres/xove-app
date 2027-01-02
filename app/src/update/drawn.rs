//! These screens as they're really drawn, in a window that's never shown: pictures of them, and what each frame takes.
use super::*;
use crate::{App, MarkMood, Place, RailRoom, Waits, drawing::shared};
use slint::{PhysicalSize, winit_030::winit};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use xove_core::version::Version;

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    slint::Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

fn saved(window: &AppWindow, folder: &std::path::Path, name: &str) {
    let picture = window.window().take_snapshot().unwrap();
    let to = folder.join(format!("{name}.png"));
    image::save_buffer(to, picture.as_bytes(), picture.width(), picture.height(), image::ColorType::Rgba8).unwrap();
}

/// How long each picture of the window takes, drawn one after the other for this long.
fn timed(window: &AppWindow, what: &str, lasts: Duration, mut each: impl FnMut()) {
    let (from, mut took) = (Instant::now(), Vec::new());
    while from.elapsed() < lasts {
        let at = Instant::now();
        each();
        window.window().take_snapshot().unwrap();
        took.push(at.elapsed().as_secs_f64() * 1e3);
    }
    took.sort_by(f64::total_cmp);
    let of = |part: f64| took[((took.len() - 1) as f64 * part) as usize];
    println!(
        "{what:12} {:4} pictures. Most, 99 in 100 and all took {:.1}, {:.1} and {:.1} ms",
        took.len(),
        of(0.5),
        of(0.99),
        of(1.0)
    );
}

#[test]
#[ignore = "needs a graphics card"]
fn pictures_and_what_they_take() {
    let folder = PathBuf::from(env!("OUT_DIR")).join("update-pictures");
    std::fs::create_dir_all(&folder).unwrap();
    println!("in {}", folder.display());
    let mut events = winit::event_loop::EventLoop::with_user_event();
    winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut events, true);
    slint::BackendSelector::new()
        .require_wgpu_30(shared().expect("a graphics card"))
        .with_winit_event_loop_builder(events)
        .select()
        .unwrap();
    let window = AppWindow::new().unwrap();
    crate::window::says(&window);
    let _background = xove_design::background_of!(&window);
    connect(&window, &Updater::new(None));
    let room = |name: &str| RailRoom {
        code: name.into(),
        name: name.into(),
        letters: name[..2].into(),
        ..RailRoom::default()
    };
    window.set_rooms(slint::ModelRc::new(slint::VecModel::from(vec![
        room("Sofa"),
        room("Movies"),
        room("Races"),
    ])));
    let here = window.as_weak();
    slint::spawn_local(async move {
        let window = here.upgrade().unwrap();
        let under = slint::winit_030::WinitWindowAccessor::winit_window(window.window());
        assert_eq!(under.await.unwrap().is_visible(), Some(false));
        let [mine, oldest] = ["0.1.0", "0.3.0"].map(|words| Version::read(words).unwrap());
        for (wide, tall) in [(1920, 1080), (1280, 720)] {
            window.window().set_size(PhysicalSize::new(wide, tall));
            let ways = [
                ("crashed", Showing::Crashed, Update::Nothing, false),
                ("too-old", Showing::SignIn, Update::TooOld { mine, oldest }, false),
                ("too-old-can", Showing::SignIn, Update::TooOld { mine, oldest }, true),
                ("failed", Showing::App, Update::Failed, true),
                ("updating", Showing::App, Update::Working(0.46), true),
            ];
            for (name, showing, update, can) in ways {
                let was = window.get_update();
                window.set_update(Updating { can, ..was });
                show(&window, showing, update);
                timed(&window, name, Duration::from_millis(1800), || {});
                saved(&window, &folder, &format!("{name}-{tall}"));
            }
            show(&window, Showing::App, Update::Done);
            let from = Instant::now();
            while window.get_showing() != Showing::App && from.elapsed() < Duration::from_secs(5) {
                wait(5).await;
                window.window().take_snapshot().unwrap();
            }
            let began = Instant::now();
            for at in [0, 120, 240, 360, 480, 1200] {
                while began.elapsed() < Duration::from_millis(at) {
                    wait(1).await;
                    window.window().take_snapshot().unwrap();
                }
                saved(&window, &folder, &format!("wave-{at}-{tall}"));
            }
            assert!(!Waits::get(&window).get_moves() || window.get_showing() == Showing::App);
            show(&window, Showing::App, Update::Working(0.9));
            timed(&window, "from 90", Duration::from_millis(1200), || {});
            show(&window, Showing::App, Update::Done);
            timed(&window, "to Home", Duration::from_millis(2500), || {
                slint::platform::update_timers_and_animations();
            });
        }
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}
