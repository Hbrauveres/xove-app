//! The room to try by hand, with made-up people and videos from a folder. A small window beside it has someone start or
//! stop sharing. It ends when the room's window is closed.
use super::{tests::now, *};
use crate::{
    Showing, made_up,
    streams::{Feeds, feed::tests::play},
    window::{self, Opens},
};
use std::path::PathBuf;

slint::slint! {
    #[edition = "1.19"]
    component Choice inherits Rectangle {
        in property <string> text;
        in property <bool> off;
        callback clicked;
        height: 40px;
        border-radius: 20px;
        background: root.off ? #1a1a1e : touch.has-hover ? #3a3a42 : #2a2a30;
        Text { text: root.text; color: root.off ? #6a6a72 : #ffffff; font-size: 14px; }
        touch := TouchArea { enabled: !root.off; clicked => { root.clicked(); } }
    }
    export component DemoControls inherits Window {
        in property <int> sharing;
        callback changes(by: int);
        title: "Demo";
        always-on-top: true;
        width: 240px;
        height: 170px;
        background: #0f0f12;
        VerticalLayout {
            padding: 16px;
            spacing: 10px;
            Text { text: root.sharing == 1 ? "1 stream" : root.sharing + " streams"; color: #c0c0c8; font-size: 14px; horizontal-alignment: center; }
            Choice { text: "Someone starts"; off: root.sharing == 6; clicked => { root.changes(1); } }
            Choice { text: "Someone stops"; off: root.sharing == 0; clicked => { root.changes(-1); } }
        }
    }
}

/// The fifth is a tall one.
const STREAMS: [(&str, [u32; 2]); 6] = [
    ("BIA screen", [1920, 1080]),
    ("LEO camera", [1920, 1080]),
    ("RAFA screen", [1920, 1080]),
    ("GIL screen", [1920, 1080]),
    ("NINA screen", [720, 1280]),
    ("BIA camera", [1920, 1080]),
];
const VIDEOS: [usize; 6] = [1, 2, 3, 4, 6, 5];

#[test]
#[ignore = "a window to try by hand, which needs a folder with the videos"]
fn demo_of_the_room() {
    let videos = PathBuf::from(crate::setting("XOVE_VIDEOS").expect("XOVE_VIDEOS"));
    let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
    slint::winit_030::winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(
        &mut events,
        true,
    );
    window::drawn_by(xove_design::has_graphics_card())
        .with_winit_event_loop_builder(events)
        .select()
        .unwrap();
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.set_me("Hugo".into());
    window.set_my_initials(crate::person::initials("Hugo").into());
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
    crate::rooms::lights(&window);
    crate::rooms::names(&window);

    let work = tokio::runtime::Runtime::new().unwrap();
    let (api, _) = made_up::api(|_| made_up::Answer::no(404));
    let (core, _following) = xove_core::live::start(api.clone());
    let (wants, _wanted) = watch::channel(Wanted::default());
    let feeds = Feeds::default();
    let screen = Screen::new(&feeds);
    let inside = connect(&window, work.handle(), &api, &core, &screen, wants);
    window::open(&window, None, Opens::AsUsual, Some(&screen)).unwrap();

    // To try the small picture over other programs: its button, or another program in front.
    if xove_design::has_graphics_card() {
        inside.may_go_over(crate::over::Desk::Windows);
    }
    let opens = window.as_weak();
    window.on_choose_room(move |code| {
        if let Some(window) = opens.upgrade() {
            window.set_open(code);
        }
    });

    let controls = DemoControls::new().unwrap();
    let share = {
        let (shown, controls) = (window.as_weak(), controls.as_weak());
        move |count: usize| {
            let (Some(window), Some(controls)) = (shown.upgrade(), controls.upgrade()) else {
                return;
            };
            let streams: Vec<_> = STREAMS[..count].iter().map(|(which, _)| *which).collect();
            let now = now(&streams.join(","), &["BIA", "LEO", "RAFA", "GIL", "NINA", "DAVI"]);
            inside.show(&window, &now, &Pictures::default());
            controls.set_sharing(count as i32);
        }
    };
    let of = controls.as_weak();
    let changes = share.clone();
    controls.on_changes(move |by| {
        let Some(controls) = of.upgrade() else { return };
        changes((controls.get_sharing() + by).clamp(0, STREAMS.len() as i32) as usize);
    });
    // Once the card is there, the videos come on it.
    let first = Timer::default();
    first.start(TimerMode::SingleShot, Duration::from_millis(900), move || {
        for ((which, size), video) in STREAMS.iter().zip(VIDEOS) {
            let whole = std::fs::read(videos.join(format!("{video}.h264"))).unwrap();
            play(&feeds, super::which(which).unwrap(), true, *size, whole);
        }
        share(3);
        controls.show().unwrap();
    });
    let (shown, was) = (window.as_weak(), std::cell::Cell::new(false));
    let ends = Timer::default();
    ends.start(TimerMode::Repeated, Duration::from_millis(300), move || {
        let is = shown.upgrade().is_some_and(|window| window.window().is_visible());
        if was.replace(is) && !is {
            let _ = slint::quit_event_loop();
        }
    });
    slint::run_event_loop_until_quit().unwrap();
}
