//! The room as it's really drawn, with made-up people and videos from a folder. It needs a screen, so it only runs by
//! hand. The window stays under every other one.
use super::{
    tests::{now, place},
    *,
};
use crate::{
    App, MarkMood, Place, Showing, Squares, made_up,
    rooms::tests::press,
    streams::{Feeds, feed::tests::play},
};
use slint::{
    platform::WindowEvent,
    winit_030::winit::{platform::windows::EventLoopBuilderExtWindows, window::WindowLevel},
};
use std::path::PathBuf;

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

#[test]
#[ignore = "needs a screen, and folders for the pictures and the videos"]
fn pictures_of_the_room() {
    let folder = PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
    let videos = PathBuf::from(crate::setting("XOVE_VIDEOS").expect("XOVE_VIDEOS"));
    let only = crate::setting("XOVE_ONLY").unwrap_or_default();
    let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
    events.with_any_thread(true);
    crate::window::drawn_by(xove_design::has_graphics_card())
        .with_winit_event_loop_builder(events)
        .with_winit_window_attributes_hook(|window| {
            window
                .with_active(false)
                .with_window_level(WindowLevel::AlwaysOnBottom)
        })
        .select()
        .unwrap();
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.set_me("Hugo".into());
    window.set_my_initials("HU".into());
    window.set_in_use(true);
    window.set_seated(true);
    window.set_may_invite(true);
    window.set_may_settings(true);
    let named = |code: &str, name: &str, letters: &str| crate::RailRoom {
        code: code.into(),
        name: name.into(),
        letters: letters.into(),
        people: 6,
        live: code == "SOFA",
        ..Default::default()
    };
    let rooms = vec![
        named("SOFA", "Sofá", "So"),
        named("FRI", "Friday games", "Fr"),
        named("MOV", "Movies", "Mo"),
    ];
    window.set_open_room(rooms[0].clone());
    window.set_rooms(ModelRc::new(VecModel::from(rooms)));
    window.set_open("SOFA".into());
    window.set_in_room("SOFA".into());
    crate::Sharing::get(&window).set_can(true);
    crate::rooms::lights(&window);
    let work = tokio::runtime::Runtime::new().unwrap();
    let (api, _) = made_up::api(|_| made_up::Answer::no(404));
    let (core, _following) = live(&api);
    let (wants, _wanted) = watch::channel(Wanted::default());
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let inside = connect(&window, work.handle(), &api, &core, &screen, wants);
    let background = xove_design::background_of!(&window);
    let drawn = screen.clone();
    background.on_card(move |card| drawn.draw_on(card));
    let made: Rc<RefCell<Vec<(Instant, Duration)>>> = Rc::default();
    let told = made.clone();
    background.on_frame(move |took| told.borrow_mut().push((Instant::now(), took)));
    window.show().unwrap();
    slint::spawn_local(async move {
        wait(500).await;
        for (at, which) in [
            "BIA screen",
            "LEO camera",
            "RAFA screen",
            "GIL screen",
            "BIA camera",
            "NINA screen",
        ]
        .iter()
        .enumerate()
        {
            let whole = std::fs::read(videos.join(format!("{}.h264", at + 1))).unwrap();
            let size = if at == 5 { [720, 1280] } else { [1920, 1080] };
            play(&feeds, super::which(which).unwrap(), true, size, whole);
        }
        let people = ["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"];
        for (size, wide, tall) in [("full-hd", 1920.0, 1080.0), ("smallest", 1280.0, 720.0)] {
            let scale = window.window().scale_factor();
            let pixels = |side: f32| (side * scale) as u32;
            window
                .window()
                .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
            for name in [
                "one",
                "stage",
                "awake",
                "corner",
                "corner-free",
                "corner-away",
                "folded",
                "many",
                "two",
                "back",
                "lift",
                "empty",
                "empty-folded",
                "loading",
                "settings",
                "person",
                "filled",
                "out",
                "waiting",
                "offered",
            ] {
                // That one covers the whole screen, and shows only when it's asked for.
                if !((only.is_empty() && name != "filled") || only.split(',').any(|one| one == name)) {
                    continue;
                }
                let watching = Watching::get(&window);
                let streams = match name {
                    "one" => "BIA screen",
                    "corner" | "corner-free" | "corner-away" => "BIA screen,LEO camera,BIA camera",
                    "many" | "back" => "BIA screen,LEO camera,RAFA screen,GIL screen,BIA camera,NINA screen",
                    "empty" | "empty-folded" | "out" | "waiting" | "offered" => "",
                    "loading" => "DAVI screen,LEO camera",
                    _ => "BIA screen,LEO camera,RAFA screen",
                };
                let mut now = now(streams, &people);
                let bia = Which::new("BIA", Kind::Screen);
                if let Some(room) = now.room.as_mut().filter(|room| !room.streams.is_empty()) {
                    for code in ["LEO", "RAFA", "GIL", "DAVI"] {
                        room.watching.push(xove_core::room::Watch {
                            code: code.into(),
                            sharer_code: bia.code.clone(),
                            kind: bia.kind,
                        });
                    }
                }
                match name {
                    "out" => (now.room, now.seat, now.wants, now.at) = (None, Seat::Out, None, None),
                    "waiting" => (now.room, now.seat) = (None, Seat::Waiting { place: 2 }),
                    "offered" => (now.room, now.seat) = (None, Seat::Offered { seconds: 57 }),
                    _ => {}
                }
                watching.set_filled(false);
                watching.invoke_show_all(false);
                watching.invoke_set_folded(name.ends_with("folded"));
                watching.invoke_pick("BIA screen".into());
                inside.show(&window, &now, &Pictures::default());
                watching.invoke_fold_corner(name == "corner-away");
                if name == "corner-free" {
                    watching.invoke_set_corner(0.3, 0.7, 0.38);
                } else {
                    watching.invoke_set_corner(1.0, 0.0, 0.24);
                }
                match name {
                    "many" | "back" => watching.invoke_show_all(true),
                    "two" | "lift" => watching.invoke_add("LEO camera".into()),
                    "filled" => watching.set_filled(true),
                    _ => {}
                }
                let middle = slint::LogicalPosition::new(wide * 0.6, tall * 0.4);
                window.window().dispatch_event(
                    if ["awake", "corner", "corner-away", "filled"].contains(&name) {
                        WindowEvent::PointerMoved { position: middle }
                    } else {
                        WindowEvent::PointerExited
                    },
                );
                wait(900).await;
                match name {
                    "settings" => press(&window, "Stream settings"),
                    "corner" => {
                        let [x, y, across, down] = place(&window, "Their camera, over the stage");
                        let position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "person" => press(&window, "Davi"),
                    // On its way back to the row, not let go yet.
                    "back" | "lift" => {
                        let [x, y, across, down] = place(&window, "Leo's camera");
                        let mut position = slint::LogicalPosition::new(x + across / 2.0, y + down / 2.0);
                        let button = slint::platform::PointerEventButton::Left;
                        let window = window.window();
                        window.dispatch_event(WindowEvent::PointerMoved { position });
                        window.dispatch_event(WindowEvent::PointerPressed { position, button });
                        let way = [tall * 0.75, tall - 90.0];
                        for to in way.into_iter().take(if name == "back" { 2 } else { 1 }) {
                            position.y = to;
                            window.dispatch_event(WindowEvent::PointerMoved { position });
                        }
                    }
                    _ => {}
                }
                made.borrow_mut().clear();
                wait(700).await;
                {
                    let made = made.borrow();
                    let took: Vec<_> = made.iter().map(|one| one.1.as_secs_f64() * 1e3).collect();
                    let most = took.iter().copied().fold(0.0, f64::max);
                    let mean = took.iter().sum::<f64>() / took.len().max(1) as f64;
                    println!(
                        "{name} {size}: {} frames in 0.7 s, {mean:.2} ms each, {most:.2} the longest",
                        took.len()
                    );
                }
                let picture = window.window().take_snapshot().unwrap();
                image::RgbaImage::from_raw(picture.width(), picture.height(), picture.as_bytes().to_vec())
                    .unwrap()
                    .save(folder.join(format!("room-{name}-{size}.png")))
                    .unwrap();
                if ["back", "lift"].contains(&name) {
                    window.window().dispatch_event(WindowEvent::PointerReleased {
                        position: slint::LogicalPosition::new(0.0, 0.0),
                        button: slint::platform::PointerEventButton::Left,
                    });
                }
                crate::Floating::get(&window)
                    .set_close_menu(crate::Floating::get(&window).get_close_menu() + 1);
                wait(300).await;
            }
        }
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}

fn live(api: &Api) -> (Core, impl Future<Output = ()> + use<>) {
    xove_core::live::start(api.clone())
}
