//! Home and a room's page as they're really drawn: pictures of them, and how evenly they move. Both need a screen, so
//! they only run by hand. `WGPU_ADAPTER_NAME="Microsoft Basic Render Driver"` is a computer without a graphics card.
use super::tests::press;
use super::*;
use crate::{
    App, Gate, GateStep, HomeAsk, HomeEvent, MarkMood, Member, Place, Showing, Strike, TypingLights,
};
use slint::{
    Rgba8Pixel, SharedPixelBuffer, platform::WindowEvent,
    winit_030::winit::platform::windows::EventLoopBuilderExtWindows,
};
use std::{cell::Cell, time::Instant};

const LONG: &str = "Maximiliana Aparecida dos Santos";

/// When each frame was made, and how long the one before it took.
type Frames = Rc<RefCell<Vec<(Instant, Duration)>>>;

/// The window with made-up rooms, and what keeps time.
struct Staged {
    window: AppWindow,
    rooms: Vec<RailRoom>,
    faces: Vec<RoomFace>,
    frames: Frames,
    _beat: Timer,
}

fn painted(code: &str) -> Image {
    let picture = xove_design::drawn(&xove_design::from_code(code)).unwrap();
    Image::from_rgba8_premultiplied(xove_design::whole_banner(&picture).unwrap())
}

fn named(name: &str, letters: &str, favorite: bool, mine: bool, live: bool, people: i32) -> RailRoom {
    RailRoom {
        code: name.into(),
        name: name.into(),
        letters: letters.into(),
        favorite,
        mine,
        live,
        people,
        ..Default::default()
    }
}

async fn wait(millis: u64) {
    let (tell, told) = tokio::sync::oneshot::channel();
    Timer::single_shot(Duration::from_millis(millis), move || {
        let _ = tell.send(());
    });
    let _ = told.await;
}

/// Only what `XOVE_ONLY` names, when it names something.
fn asked(what: &[&str]) -> bool {
    let only = crate::setting("XOVE_ONLY").unwrap_or_default();
    only.is_empty() || only.split(',').any(|one| what.contains(&one))
}

/// One who asks, and what happened, as in the design.
pub(crate) fn activity(window: &AppWindow) {
    window.set_home_asks(ModelRc::new(VecModel::from(vec![HomeAsk {
        id: "1".into(),
        name: "Marina".into(),
        initials: initials("Marina").into(),
        room: "Sofá".into(),
        ..Default::default()
    }])));
    let happened = |name: &str, live: bool, room: &str, when: &str| HomeEvent {
        id: format!("{name} {when}").into(),
        name: name.into(),
        live,
        room: room.into(),
        when: when.into(),
        initials: initials(name).into(),
        ..Default::default()
    };
    window.set_home_earlier(ModelRc::new(VecModel::from(vec![
        happened("Nina", true, "Racing", "2 hours ago"),
        happened("Lia", true, "Movies", "Yesterday"),
        happened("Davi", false, "Friday games", "Yesterday"),
        happened("Bia", true, "Sofá", "Friday"),
    ])));
}

/// What happened, for the pictures of Home that show more or less of it: many, some with the longest names, or nothing.
fn happened_for(window: &AppWindow, name: &str) {
    activity(window);
    window.set_home_earlier_loading(name == "earlier-loading");
    if !name.starts_with("earlier") {
        return;
    }
    let all = window.get_home_earlier();
    let ask = window.get_home_asks().row_data(0).unwrap();
    window.set_home_asks(ModelRc::default());
    window.set_home_earlier(ModelRc::default());
    if name == "earlier-asks" {
        let asks = [("Marina", "Sofá"), (LONG, "Sofá"), ("Marina", LONG), (LONG, LONG)];
        let asks = asks.into_iter().zip(1..).map(|((name, room), id)| HomeAsk {
            id: id.to_string().into(),
            name: name.into(),
            initials: initials(name).into(),
            room: room.into(),
            ..ask.clone()
        });
        window.set_home_asks(ModelRc::new(VecModel::from_iter(asks)));
    }
    if name == "earlier" || name == "earlier-end" {
        let many = (0..30).map(|at| {
            let mut one = all.row_data(at % all.row_count()).unwrap();
            one.id = at.to_string().into();
            match at {
                1 => one.name = LONG.into(),
                2 => one.room = LONG.into(),
                3 => (one.name, one.room) = (LONG.into(), LONG.into()),
                _ => {}
            }
            one.initials = initials(&one.name).into();
            one
        });
        window.set_home_earlier(ModelRc::new(VecModel::from_iter(many)));
    }
}

fn staged() -> Staged {
    let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
    events.with_any_thread(true);
    let from = Instant::now();
    let card = xove_design::has_graphics_card();
    println!("a graphics card: {card}, looked for in {:?}", from.elapsed());
    crate::window::drawn_by(card)
        .with_winit_event_loop_builder(events)
        .select()
        .unwrap();
    let window = AppWindow::new().unwrap();
    window.set_showing(Showing::App);
    window.set_me("Hugo".into());
    window.set_my_initials(crate::person::initials("Hugo").into());
    window.set_my_code("#CZ7ZYB3S".into());
    window.set_admin(true);
    window.set_seated(true);
    lights(&window);
    names(&window);
    let mut rooms = vec![
        named("Sofá", "So", true, true, true, 6),
        named("Friday games", "Fr", true, false, false, 2),
        named("Movies", "Mo", false, true, false, 0),
        named("Racing", "Ra", false, false, true, 3),
        named("Design", "De", false, false, false, 1),
    ];
    rooms[0].picture = painted("CZ7ZYB3S");
    rooms[3].picture = painted("RACING01");
    let face = |name: &str, code: &str| RoomFace {
        code: name.into(),
        leaves: false,
        name: name.into(),
        initials: initials(name).into(),
        picture: if code.is_empty() {
            Image::default()
        } else {
            painted(code)
        },
    };
    let stream = |name: &str, camera, code: &str| RoomStream {
        of: format!("{name} {camera}").into(),
        name: name.into(),
        camera,
        still: painted(code),
        initials: initials(name).into(),
        picture: Image::default(),
    };
    let faces = ["Hugo", "Bia", "Léo", "Davi", "Rafa", "Gil"]
        .map(|name| face(name, if name == "Bia" { "BIA00001" } else { "" }));
    for (at, about, people, live) in [
        (
            0,
            "Anything, any night",
            6,
            vec![stream("Bia", false, "BIA00002"), stream("Léo", true, "LEO00003")],
        ),
        (1, "Whatever is new", 2, vec![]),
        (2, "One film every Thursday", 0, vec![]),
        (
            3,
            "Sim racing, league on Sundays",
            3,
            vec![stream("Caio", false, "CAIO0004")],
        ),
        (4, "", 1, vec![]),
    ] {
        rooms[at].about = about.into();
        rooms[at].faces = ModelRc::new(VecModel::from(faces[..people].to_vec()));
        rooms[at].streams = ModelRc::new(VecModel::from(live));
    }
    activity(&window);
    window.set_in_use(true);
    let background = xove_design::background_of!(&window);
    let frames = Frames::default();
    let (told, first) = (frames.clone(), Cell::new(true));
    background.on_frame(move |took| {
        if first.replace(false) {
            println!("the first frame came after {:?}", from.elapsed());
        }
        told.borrow_mut().push((Instant::now(), took));
    });
    // Nobody tells of a frame drawn by the processor. This stops for as long as the window does.
    let beat = Timer::default();
    if !card {
        let told = frames.clone();
        let every = Duration::from_millis(1);
        beat.start(slint::TimerMode::Repeated, every, move || {
            told.borrow_mut().push((Instant::now(), Duration::ZERO));
        });
    }
    window.show().unwrap();
    Staged {
        window,
        rooms,
        faces: faces.into(),
        frames,
        _beat: beat,
    }
}

/// A window full of words, as small as a stream's picture is: its lines can be told, and so can that they're gone.
fn a_page(number: usize) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut page = SharedPixelBuffer::<Rgba8Pixel>::new(640, 360);
    let [paper, side, ink, title] = [
        [[24, 30, 44], [38, 52, 84], [176, 190, 214], [255, 196, 92]],
        [[238, 234, 224], [126, 158, 132], [62, 60, 66], [196, 72, 58]],
    ][number % 2];
    for (at, point) in page.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (at % 640, at / 640);
        let (line, inside) = (y / 15, y % 15);
        let long = 260 + (line * 97 + number * 41) % 190;
        let word = (x * 7 / 5 + line * 29) % 47 > 6 && (x + line) % 7 > 1;
        let [red, green, blue] = match x {
            0..150 if y / 30 % 3 == 1 && inside < 9 && (24..110).contains(&x) => ink,
            0..150 => side,
            170.. if y < 46 && (16..36).contains(&y) && x < 420 => title,
            170.. if y > 60 && (4..11).contains(&inside) && x < 170 + long && word => ink,
            _ => paper,
        };
        *point = Rgba8Pixel::new(red, green, blue, 255);
    }
    page
}

/// How even these frames were. On a screen of 144 a second there's one each 7 ms, and one that takes 14 is a frame lost.
pub(crate) fn say(what: &str, made: &[(Instant, Duration)]) {
    let millis = |of: Duration| of.as_secs_f64() * 1e3;
    let mut gaps: Vec<_> = made.windows(2).map(|two| millis(two[1].0 - two[0].0)).collect();
    let mut took: Vec<_> = made.iter().skip(1).map(|one| millis(one.1)).collect();
    if gaps.is_empty() {
        println!("{what}: no frames");
        return;
    }
    let lost = gaps.iter().filter(|gap| **gap > 14.0).count();
    let late: Vec<_> = made
        .windows(2)
        .filter(|two| millis(two[1].0 - two[0].0) > 14.0)
        .map(|two| millis(two[0].0 - made[0].0).round() as u32)
        .collect();
    let of = |all: &mut Vec<f64>| {
        all.sort_by(f64::total_cmp);
        [0.5, 0.99, 1.0].map(|part| all[((all.len() - 1) as f64 * part) as usize])
    };
    println!(
        "{what:24} {:4} frames, {lost:3} over 14 ms. Between two, most of them, 99 in 100 and all: {:.1?}. To make one: {:.1?}. The late ones came after {late:?}",
        made.len(),
        of(&mut gaps),
        of(&mut took),
    );
}

/// What Caio wrote, in the pictures of a long request.
fn asks_long(name: &str) -> Option<&'static str> {
    match name {
        "asks-lines" => Some(LINES),
        "asks-word" => Some(WORD),
        _ => name.starts_with("asks").then_some(LONG_ASK),
    }
}
const LONG_ASK: &str = "Hi! I'm Caio, Rafa's friend from the Friday group. We played together last month and Rafa told me you all watch the races here on Sundays. I can bring my own screen too, I have the onboard cameras of the whole season. If it's only for people you already know, no problem at all, just tell Rafa and I'll wait for the next one. Thank you!";
const LINES: &str = "Hi!\nI'm Caio, Rafa's friend from the Friday group. We played together last month and Rafa told me you all watch the races here on Sundays.\n\nI can bring my own screen too.\nThank you!\nCaio";
const WORD: &str = "https://example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa is what I made last week.";

/// The line that opens it.
const ASKS: &str = "Message from Caio";

/// A room's settings, for the pictures that show them.
fn settings_for(window: &AppWindow, name: &str) {
    let settings = RoomSettings::get(window);
    settings.set_page(match name {
        "invites" | "invites-moderator" | "revoke" | "invites-loading" | "invites-again" => {
            SettingsPage::Invites
        }
        _ if name.starts_with("asks") => SettingsPage::Invites,
        _ if name.starts_with("notifications") => SettingsPage::Notifications,
        "computer" | "computer-off" | "crash-logs" => SettingsPage::Computer,
        _ if name.starts_with("admin") => SettingsPage::EveryRoom,
        "general" | "changed" | "delete" => SettingsPage::General,
        "members" | "hand-over" | "transfer" | "remove" | "long-name" => SettingsPage::Members,
        _ => SettingsPage::None,
    });
    crate::ThisComputer::get(window).set_stays(name != "computer-off");
    let crashed = if name == "crash-logs" {
        "1 January, 21:07"
    } else {
        ""
    };
    crate::ThisComputer::get(window).set_crashed(crashed.into());
    let notifies = crate::Notifications::get(window);
    notifies.set_live(i32::from(name == "notifications-picked"));
    notifies.set_all(name != "notifications-off");
    notifies.set_blocked(name == "notifications-blocked");
    notifies.on_picked(|room, _| room != "Movies");
    settings.set_saved_name("Sofá".into());
    settings.set_saved_description("Anything, any night".into());
    settings.set_description("Anything, any night".into());
    let changed = name == "changed";
    settings.set_voice(if changed { 2 } else { 1 });
    settings.set_saved_voice(1);
    settings.set_name(if changed { "Sofá da sala" } else { "Sofá" }.into());
    let person = |name: &str, tag: &str, joined: &str| Member {
        code: tag.into(),
        name: name.into(),
        initials: initials(name).into(),
        tag: tag.into(),
        joined: joined.into(),
        ..Default::default()
    };
    let mut people = vec![
        person("Hugo Barros", "CZ7Z-YB3S", "11 months ago"),
        person("Rafa", "RAFA-0001", "3 weeks ago"),
        person("Júlia Prado", "K2M4-PQ7T", "2 days ago"),
        person("Caio", "9XWT-H3NB", "Yesterday"),
    ];
    (people[0].owner, people[1].moderator) = (true, true);
    people[1].picture = painted("RAFA0001");
    if name == "long-name" {
        people[2].name = LONG.into();
    }
    settings.set_members(ModelRc::new(VecModel::from(people)));
    window.set_may_invite(true);
    window.set_may_settings(!["invites-moderator", "leave", "title-member"].contains(&name));
    crate::invites::tests::sample(
        window,
        name == "invites" || name.starts_with("asks"),
        asks_long(name),
    );
    let invites = crate::Invites::get(window);
    let known = !["invites-loading", "invites-again"].contains(&name);
    invites.set_known(known);
    invites.set_reading(!known);
    if !known {
        invites.set_asks(ModelRc::default());
        invites.set_unused(ModelRc::default());
        invites.set_used(ModelRc::default());
    }
    invites.set_not_read(if name == "invites-again" {
        "The requests and the invites couldn't be read.".into()
    } else {
        "".into()
    });
}

/// The card of a room I'm not in yet, for the pictures that show it.
fn gate_for(window: &AppWindow, name: &str) {
    let gate = Gate::get(window);
    gate.set_name("Friday movies".into());
    gate.set_letters("FM".into());
    gate.set_by("Júlia Prado".into());
    gate.set_again("23 hours".into());
    gate.set_why("Someone already used this invite.".into());
    gate.set_step(match name {
        "gate-mine" => GateStep::Mine,
        "gate-invite" => GateStep::Invite,
        "gate-door" => GateStep::Door,
        "gate-wrong" => GateStep::Wrong,
        "gate-waiting" => GateStep::Waiting,
        "gate-later" => GateStep::Later,
        _ => GateStep::None,
    });
}

/// How many points between these sides (left, top, right and bottom) aren't as they were.
fn changed(before: &Picture, now: &Picture, [left, top, right, bottom]: [usize; 4]) -> usize {
    let wide = now.width() as usize;
    let far = |one: u8, other: u8| one.abs_diff(other) > 12;
    (top..bottom.min(now.height() as usize))
        .flat_map(|row| row * wide + left..row * wide + right.min(wide))
        .filter(|at| {
            let (one, other) = (before.as_slice()[*at], now.as_slice()[*at]);
            far(one.r, other.r) || far(one.g, other.g) || far(one.b, other.b)
        })
        .count()
}

/// `XOVE_PICTURES` is a folder that exists.
#[test]
#[ignore = "needs a screen, and a folder for the pictures"]
fn pictures_of_rooms() {
    let folder = std::path::PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
    let staged = staged();
    slint::spawn_local(async move {
        let Staged {
            window,
            rooms,
            frames,
            ..
        } = &staged;
        for (size, wide, tall) in [
            ("smallest", 1280.0, 720.0),
            ("full-hd", 1920.0, 1080.0),
            ("large", 2560.0, 1360.0),
        ] {
            let scale = window.window().scale_factor();
            let pixels = |side: f32| (side * scale) as u32;
            window
                .window()
                .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
            for name in [
                "none",
                "home",
                "quiet",
                "one",
                "three",
                "no-stills",
                "closed",
                "colours",
                "earlier",
                "earlier-end",
                "earlier-asks",
                "earlier-loading",
                "earlier-none",
                "four",
                "room",
                "other",
                "many",
                "between",
                "end",
                "hint",
                "menu",
                "title",
                "title-member",
                "computer",
                "computer-off",
                "crash-logs",
                "notifications",
                "notifications-picked",
                "notifications-off",
                "notifications-blocked",
                "create",
                "general",
                "changed",
                "members",
                "delete",
                "hand-over",
                "transfer",
                "remove",
                "leave",
                "invite",
                "invites",
                "invites-moderator",
                "revoke",
                "invites-loading",
                "invites-again",
                "asks",
                "asks-pointed",
                "asks-open",
                "asks-keyboard",
                "asks-lines",
                "asks-word",
                "asks-opening",
                "asks-closing",
                "long-name",
                "add",
                "enter",
                "gate-mine",
                "gate-invite",
                "gate-door",
                "gate-wrong",
                "gate-waiting",
                "gate-later",
                "admin",
                "admin-menu",
                "admin-menu-restricted",
                "admin-stop",
                "admin-disconnect",
                "admin-transfer",
                "admin-delete",
                "admin-restrict",
                "admin-restrict-custom",
                "admin-restrict-written",
                "admin-change",
                "admin-hint",
                "admin-long",
            ] {
                if !asked(&[name, &format!("{name}-{size}")]) {
                    continue;
                }
                let mut shown = if name == "none" { vec![] } else { rooms.clone() };
                let live = match name {
                    "quiet" => 0,
                    "one" => 1,
                    "three" => 3,
                    "four" => 4,
                    _ => 2,
                };
                let some = if shown.is_empty() { &[][..] } else { &[0, 3, 1, 4] };
                for (number, at) in some.iter().copied().enumerate() {
                    shown[at].live = number < live;
                    if shown[at].streams.row_count() == 0 {
                        shown[at].streams = shown[3].streams.clone();
                    }
                }
                if name == "closed" {
                    use crate::restricted::{shown as as_shown, tests};
                    let one = tests::kept("closed", Some("2027-01-08T21:13:00Z"), None);
                    shown[1] = RailRoom {
                        live: false,
                        people: 0,
                        faces: ModelRc::default(),
                        streams: ModelRc::default(),
                        ..as_shown(shown[1].clone(), Some(&one), tests::at())
                    };
                }
                // As it is until the stills come.
                if name == "no-stills" {
                    for room in &mut shown {
                        let bare = room.streams.iter().map(|stream| RoomStream {
                            still: Image::default(),
                            ..stream
                        });
                        room.streams = ModelRc::new(VecModel::from_iter(bare));
                    }
                }
                // Small pictures of what's on a screen. Off, the first one is only its colours.
                if ["home", "colours"].contains(&name) {
                    let streams = shown[0].streams.iter().enumerate().map(|(number, one)| {
                        let page = a_page(number);
                        let still = if name == "colours" && number == 0 {
                            let of = xove_core::look::Cover::of(page.as_bytes(), 640, 360).unwrap();
                            crate::stills::soft(&of)
                        } else {
                            page
                        };
                        RoomStream {
                            still: Image::from_rgba8(still),
                            ..one
                        }
                    });
                    shown[0].streams = ModelRc::new(VecModel::from_iter(streams));
                }
                if ["many", "between", "end"].contains(&name) {
                    shown.extend(
                        (1..20).map(|number| named(&format!("Room {number}"), "Ro", false, false, false, 0)),
                    );
                }
                window.set_home_plan(xove_design::home_plan!(shown, window.get_home_plan().turn + 1));
                window.set_rooms(ModelRc::new(VecModel::from(shown)));
                window.set_open_room(rooms[if name == "other" { 3 } else { 0 }].clone());
                window.set_open(match name {
                    "other" => "Racing".into(),
                    "room" | "title" | "title-member" | "general" | "changed" | "members" | "delete"
                    | "hand-over" | "transfer" | "remove" | "leave" | "invite" | "invites"
                    | "invites-moderator" | "revoke" | "invites-loading" | "invites-again" | "long-name" => {
                        "Sofá".into()
                    }
                    _ if name.starts_with("asks") => "Sofá".into(),
                    _ => "".into(),
                });
                happened_for(window, name);
                settings_for(window, name);
                gate_for(window, name);
                if name.starts_with("admin") {
                    crate::admin::tests::sample(window);
                }
                window.set_can_go_back(name == "room");
                window.set_in_room(match name {
                    "none" => "".into(),
                    _ => "Sofá".into(),
                });
                wait(300).await;
                // The bar's rooms and Home's, from the top.
                let down = match name {
                    "between" => -160.0,
                    "end" => -9000.0,
                    _ => 0.0,
                };
                let happened = if name == "earlier-end" { -9000.0 } else { 0.0 };
                for (x, down) in [(40.0, down), (600.0, down), (wide - 100.0, happened)] {
                    for delta_y in [9000.0, down] {
                        window.window().dispatch_event(WindowEvent::PointerScrolled {
                            position: slint::LogicalPosition::new(x, 330.0),
                            delta_x: 0.0,
                            delta_y,
                        });
                    }
                }
                wait(300).await;
                // The middle of Settings, and of my face under it.
                let part = if size == "smallest" { 1.0 } else { 1.2 };
                let up = if name == "hint" { 81.0 } else { 39.0 };
                let position = slint::LogicalPosition::new(38.0 * part, tall - up * part);
                let button = slint::platform::PointerEventButton::Left;
                let mouse = match name {
                    "hint" => vec![WindowEvent::PointerMoved { position }],
                    "menu" => vec![
                        WindowEvent::PointerMoved { position },
                        WindowEvent::PointerPressed { position, button },
                        WindowEvent::PointerReleased { position, button },
                    ],
                    _ => vec![WindowEvent::PointerExited],
                };
                mouse
                    .into_iter()
                    .for_each(|event| window.window().dispatch_event(event));
                match name {
                    "title" | "title-member" => press(window, "Sofá, room menu"),
                    "create" => window.invoke_ask_for_room(),
                    _ if name.starts_with("admin") => crate::admin::tests::opens(window, name),
                    "delete" => press(window, "Delete the room"),
                    "add" => press(window, "Add a room"),
                    "enter" => window.invoke_ask_for_code(),
                    "invite" => {
                        press(window, "Sofá, room menu");
                        wait(300).await;
                        press(window, "Invite people");
                    }
                    "hand-over" => press(window, "Rafa's role: Moderator"),
                    "asks-open" | "asks-lines" | "asks-word" => press(window, ASKS),
                    "asks-pointed" => {
                        let line =
                            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, ASKS)
                                .next();
                        let at = line.unwrap().absolute_position();
                        let position = slint::LogicalPosition::new(at.x + 60.0, at.y + 8.0);
                        window
                            .window()
                            .dispatch_event(WindowEvent::PointerMoved { position });
                    }
                    "asks-keyboard" => {
                        press(window, ASKS);
                        for _ in 0..40 {
                            let text = slint::SharedString::from(slint::platform::Key::Tab);
                            window
                                .window()
                                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                            window.window().dispatch_event(WindowEvent::KeyReleased { text });
                            let ring = i_slint_backend_testing::ElementQuery::from_root(window)
                                .match_type_name("Written")
                                .find_first()
                                .is_some_and(|line| {
                                    line.query_descendants()
                                        .match_type_name("Ring")
                                        .find_first()
                                        .is_some()
                                });
                            if ring {
                                break;
                            }
                        }
                    }
                    "asks-opening" | "asks-closing" => {
                        if name == "asks-closing" {
                            press(window, ASKS);
                            wait(600).await;
                        }
                        press(window, ASKS);
                        // Saving one takes longer than the whole way.
                        let mut made = Vec::new();
                        for _ in 0..14 {
                            wait(8).await;
                            made.push(window.window().take_snapshot().unwrap());
                        }
                        for (frame, picture) in made.iter().enumerate() {
                            let file = format!("rooms-{name}-{size}-{frame:02}.png");
                            image::RgbaImage::from_raw(
                                picture.width(),
                                picture.height(),
                                picture.as_bytes().to_vec(),
                            )
                            .unwrap()
                            .save(folder.join(file))
                            .unwrap();
                        }
                    }
                    "remove" => press(window, "Remove Rafa"),
                    "revoke" => press(window, "Revoke K7Q2-PX9M"),
                    "long-name" => {
                        let label =
                            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, LONG);
                        let at = label.into_iter().next().unwrap().absolute_position();
                        let position = slint::LogicalPosition::new(at.x + 110.0 * part, at.y + 20.0 * part);
                        let moved = WindowEvent::PointerMoved { position };
                        window.window().dispatch_event(moved);
                    }
                    "transfer" | "leave" => {
                        let (menu, row) = match name {
                            "leave" => ("Sofá, room menu", "Remove from my rooms"),
                            _ => ("Rafa's role: Moderator", "Transfer ownership"),
                        };
                        press(window, menu);
                        wait(300).await;
                        press(window, row);
                    }
                    _ => {}
                }
                wait(900).await;
                let from = Instant::now();
                let picture = window.window().take_snapshot().unwrap();
                println!(
                    "{name} {size}: frames, a copy of the page takes {:?}",
                    from.elapsed()
                );
                image::RgbaImage::from_raw(picture.width(), picture.height(), picture.as_bytes().to_vec())
                    .unwrap()
                    .save(folder.join(format!("rooms-{name}-{size}.png")))
                    .unwrap();
                if name == "revoke" {
                    press(window, "Cancel");
                }
                // Into the first room from its place in the bar, and Home again.
                for (to, at) in [("in", [45.0, 152.0]), ("home", [45.0, 70.0])] {
                    if name != "home" {
                        continue;
                    }
                    let pressed = Pressed::get(window);
                    pressed.set_x(at[0]);
                    pressed.set_y(at[1]);
                    frames.borrow_mut().clear();
                    let from = Instant::now();
                    if to == "in" {
                        let room = rooms[0].clone();
                        let tones = xove_design::tones_of(room.picture.to_rgba8_premultiplied().as_ref());
                        with_a_wave(window, [&room.code.clone(), ""], tones, || {
                            window.set_open(room.code.clone());
                            window.set_open_room(room);
                        });
                    } else {
                        go_home(window);
                    }
                    println!("{to} {size}: frames, the press took {:?}", from.elapsed());
                    for moment in [250, 200, 200, 1200] {
                        wait(moment).await;
                        let at = from.elapsed().as_millis();
                        let picture = window.window().take_snapshot().unwrap();
                        image::RgbaImage::from_raw(
                            picture.width(),
                            picture.height(),
                            picture.as_bytes().to_vec(),
                        )
                        .unwrap()
                        .save(folder.join(format!("wave-{to}-{size}-{at:04}.png")))
                        .unwrap();
                    }
                    assert!(!Squares::get(window).get_waves(), "it ends");
                }
                // Another press during a wave: the next one moves too.
                if name == "home" {
                    for (to, after) in [("OTHER", 300), ("", 100)] {
                        with_a_wave(window, [to, ""], xove_design::tones_of(None), || {
                            window.set_open(to.into());
                        });
                        wait(after).await;
                        let wave = Squares::get(window).get_wave();
                        assert!(
                            wave.size().width > 0 && wave.to_rgba8().is_none(),
                            "the graphics card draws it, and no still copy is left"
                        );
                    }
                    wait(1500).await;
                    assert!(!Squares::get(window).get_waves(), "it ends");
                }
                // Someone goes live in the second room, and then one more in the first.
                let steps = [("live", 1, None), ("more", 0, Some(2))];
                for (step, at, stream) in steps.into_iter().filter(|_| name == "one") {
                    let before = window.get_rooms();
                    let mut after: Vec<RailRoom> = before.iter().collect();
                    after[at].live = true;
                    let mut streams: Vec<_> = after[at].streams.iter().collect();
                    if stream.is_some() {
                        streams.push(after[3].streams.row_data(0).unwrap());
                    }
                    after[at].streams = ModelRc::new(VecModel::from(streams));
                    let goes = GoesLive {
                        code: after[at].code.clone(),
                        stream: stream.unwrap_or(-1),
                        on: false,
                    };
                    let squares = Squares::get(window);
                    squares.set_begun(false);
                    squares.set_goes(goes.clone());
                    window.set_home_plan(xove_design::home_plan!(after, window.get_home_plan().turn + 1));
                    after
                        .into_iter()
                        .enumerate()
                        .for_each(|(at, room)| before.set_row_data(at, room));
                    frames.borrow_mut().clear();
                    let from = Instant::now();
                    let mut last = None;
                    for (moment, on) in [
                        (300, false),
                        (450, false),
                        (250, true),
                        (350, true),
                        (400, true),
                        (900, true),
                        (900, true),
                    ] {
                        if on && !squares.get_goes().on {
                            squares.set_goes(GoesLive {
                                on: true,
                                ..goes.clone()
                            });
                        }
                        wait(moment).await;
                        let at = from.elapsed().as_millis();
                        let picture = window.window().take_snapshot().unwrap();
                        image::RgbaImage::from_raw(
                            picture.width(),
                            picture.height(),
                            picture.as_bytes().to_vec(),
                        )
                        .unwrap()
                        .save(folder.join(format!("goes-{step}-{size}-{at:04}.png")))
                        .unwrap();
                        // Only the graphics card knows that the ring moves: a piece kept as a picture would stop it.
                        if let Some(before) = last.replace(picture.clone()).filter(|_| squares.get_begun())
                            && from.elapsed() < Duration::from_millis(1700)
                            && !squares.get_plain()
                        {
                            let (bar, live) = (squares.get_bar(), squares.get_quiet());
                            let bar = [bar.x, bar.y, bar.x + bar.width, bar.y + bar.height];
                            for (place, sides) in [
                                ("bar", bar),
                                ("cards", [live.left, live.top, live.right, live.bottom]),
                            ] {
                                let sides = sides.map(|side| (side * scale) as usize);
                                let new = changed(&before, &picture, sides);
                                assert!(new > 200, "the ring stands still in the {place}: {new} at {at}");
                            }
                        }
                    }
                    squares.set_goes(GoesLive::default());
                    squares.set_begun(false);
                    let made = frames.borrow();
                    let mut slow: Vec<_> = made.iter().filter(|(_, took)| took.as_millis() > 8).collect();
                    slow.sort_by_key(|(_, took)| std::cmp::Reverse(*took));
                    let slow: Vec<_> = slow
                        .iter()
                        .take(4)
                        .map(|(at, took)| format!("{took:?} at {:?}", *at - from))
                        .collect();
                    println!("{step} {size}: {} frames, those over 8 ms: {slow:?}", made.len());
                }
                if [
                    "menu",
                    "title",
                    "title-member",
                    "create",
                    "delete",
                    "hand-over",
                    "invite",
                    "add",
                    "enter",
                    "transfer",
                    "remove",
                    "leave",
                ]
                .contains(&name)
                {
                    let text = slint::platform::Key::Escape.into();
                    window.window().dispatch_event(WindowEvent::KeyPressed { text });
                    wait(400).await;
                }
            }
        }
        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop().unwrap();
}

/// Everything a person does on Home, with 25 rooms. It has to be the build people get (`--profile look`): the tests' own
/// is ten times slower.
#[test]
#[ignore = "needs a screen, and half a minute of it"]
fn pace_of_rooms() {
    let staged = staged();
    slint::spawn_local(async move {
        let Staged {
            window,
            rooms,
            faces,
            frames,
            ..
        } = &staged;
        for (size, wide, tall) in [
            ("smallest", 1280.0, 720.0),
            ("full-hd", 1920.0, 1080.0),
            ("large", 2560.0, 1360.0),
        ] {
            let scale = window.window().scale_factor();
            let pixels = |side: f32| (side * scale) as u32;
            window
                .window()
                .set_size(slint::PhysicalSize::new(pixels(wide), pixels(tall)));
            if !asked(&[size]) {
                continue;
            }
            println!("{size}");
            let mut all = rooms.clone();
            for at in 0..20 {
                let mut room = named(&format!("Room {at}"), "Ro", false, false, at < 2, at % 7);
                room.picture = painted(&format!("ROOM{at:04}"));
                room.faces = ModelRc::new(VecModel::from(faces[..(at % 7).min(6) as usize].to_vec()));
                all.push(room);
            }
            window.set_home_plan(xove_design::home_plan!(all, window.get_home_plan().turn + 1));
            window.set_rooms(ModelRc::new(VecModel::from(all)));
            window.set_open("".into());
            window.set_in_room("Sofá".into());
            wait(1500).await;
            let tell = |what: &str| say(what, &frames.borrow());
            let press = |to: &str| {
                let pressed = Pressed::get(window);
                pressed.set_x(45.0);
                pressed.set_y(152.0);
                let from = Instant::now();
                with_a_wave(window, [to, ""], xove_design::tones_of(None), || {
                    if let Some(room) = window.get_rooms().iter().find(|room| room.code == to) {
                        window.set_open_room(room);
                    }
                    window.set_open(to.into());
                });
                from.elapsed().as_secs_f64() * 1e3
            };
            frames.borrow_mut().clear();
            wait(4000).await;
            tell("home, nothing touched");
            for round in 0..3 {
                for to in ["Racing", ""] {
                    frames.borrow_mut().clear();
                    let took = press(to);
                    wait(1200).await;
                    tell(&format!("wave {round} press {took:.1}"));
                }
            }
            frames.borrow_mut().clear();
            let mut most = 0.0_f64;
            for at in 0..12 {
                most = most.max(press(["Racing", "Sofá", ""][at % 3]));
                wait(150).await;
            }
            wait(1200).await;
            tell(&format!("fast presses, {most:.1}"));
            if !window.get_open().is_empty() {
                press("");
                wait(1200).await;
            }
            for (what, x) in [("scroll Home", 700.0), ("scroll the bar", 40.0)] {
                frames.borrow_mut().clear();
                for at in 0..150 {
                    window.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: slint::LogicalPosition::new(x, 400.0),
                        delta_x: 0.0,
                        delta_y: if at < 75 { -12.0 } else { 12.0 },
                    });
                    wait(8).await;
                }
                tell(what);
            }
            frames.borrow_mut().clear();
            for at in 0..200 {
                let turn = at as f32 / 200.0;
                window.window().dispatch_event(WindowEvent::PointerMoved {
                    position: slint::LogicalPosition::new(
                        20.0 + turn * (wide - 60.0),
                        150.0 + 400.0 * (turn * 25.0).sin().abs(),
                    ),
                });
                wait(8).await;
            }
            tell("mouse over everything");
            window.window().dispatch_event(WindowEvent::PointerExited);
            for (what, stream) in [("goes live", -1), ("one more stream", 1)] {
                let squares = Squares::get(window);
                let before = window.get_rooms();
                let mut after: Vec<RailRoom> = before.iter().collect();
                after[1].live = true;
                after[1].streams = ModelRc::new(VecModel::from(vec![
                    rooms[0].streams.row_data(0).unwrap();
                    if stream < 0 { 1 } else { 2 }
                ]));
                let goes = GoesLive {
                    code: after[1].code.clone(),
                    stream,
                    on: false,
                };
                frames.borrow_mut().clear();
                squares.set_begun(false);
                squares.set_goes(goes.clone());
                window.set_home_plan(xove_design::home_plan!(after, window.get_home_plan().turn + 1));
                after
                    .into_iter()
                    .enumerate()
                    .for_each(|(at, room)| before.set_row_data(at, room));
                wait(700).await;
                squares.set_goes(GoesLive { on: true, ..goes });
                wait(1800).await;
                tell(what);
                squares.set_goes(GoesLive::default());
                squares.set_begun(false);
                wait(300).await;
            }
            frames.borrow_mut().clear();
            for at in 0..30 {
                let before = window.get_rooms();
                let after: Vec<RailRoom> = before
                    .iter()
                    .map(|mut room| {
                        room.people = 1 + (room.people + at) % 6;
                        room
                    })
                    .collect();
                window.set_home_plan(xove_design::home_plan!(after, window.get_home_plan().turn + 1));
                after
                    .into_iter()
                    .enumerate()
                    .for_each(|(at, room)| before.set_row_data(at, room));
                wait(100).await;
            }
            tell("every room changes");
            frames.borrow_mut().clear();
            // As by hand: another size as soon as the last one was drawn.
            for at in 0..120 {
                let side = |side: f32| ((side - 3.0 * (60.0 - (at as f32 - 60.0).abs())) * scale) as u32;
                let drawn = frames.borrow().len();
                window
                    .window()
                    .set_size(slint::PhysicalSize::new(side(wide), side(tall)));
                for _ in 0..50 {
                    wait(1).await;
                    if frames.borrow().len() > drawn {
                        break;
                    }
                }
            }
            tell("window resized");
        }
        slint::quit_event_loop().unwrap();
    })
    .unwrap();
    slint::run_event_loop().unwrap();
}

/// How long the processor has worked for this program.
fn worked() -> Duration {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let mut times = [FILETIME::default(); 4];
    let [made, ended, windows, own] = &mut times;
    // SAFETY: this program, and four places for the answer.
    assert!(unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, windows, own) } != 0);
    let parts =
        [times[2], times[3]].map(|of| (u64::from(of.dwHighDateTime) << 32) | u64::from(of.dwLowDateTime));
    Duration::from_nanos(parts.iter().sum::<u64>() * 100)
}

#[test]
#[ignore = "needs a screen, and half a minute of it"]
fn a_closed_window_rests() {
    let staged = staged();
    slint::spawn_local(async move {
        let Staged {
            window,
            rooms,
            frames,
            ..
        } = &staged;
        window.set_home_plan(xove_design::home_plan!(rooms, 1));
        window.set_rooms(ModelRc::new(VecModel::from(rooms.clone())));
        // Its menu was opened once, and is there too.
        let menu = crate::TrayMenu::new().unwrap();
        wait(3000).await;
        // A room, with someone writing in its chat.
        xove_design::typing_lights!(window, xove_design::Strikes::default());
        window.set_open_room(rooms[0].clone());
        window.set_open(rooms[0].code.clone());
        window.set_in_room(rooms[0].code.clone());
        let chat = crate::Chat::get(window);
        chat.set_of(rooms[0].code.clone());
        chat.set_types("Bia".into());
        chat.set_is_typing(true);
        wait(1000).await;
        for closed in [false, true] {
            if closed {
                // As `tray.rs` does it.
                window.set_put_away(true);
                chat.set_seen(false);
                window.hide().unwrap();
                wait(2000).await;
            }
            frames.borrow_mut().clear();
            let (from, before) = (Instant::now(), worked());
            wait(8000).await;
            let part = (worked() - before).as_secs_f64() / from.elapsed().as_secs_f64() * 100.0;
            let drawn = frames.borrow().len();
            println!("closed: {closed}, {drawn} frames, {part:.2} % of one processor");
            if closed && xove_design::has_graphics_card() {
                assert!(drawn == 0 && part < 1.0);
            }
        }
        drop(menu);
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    slint::run_event_loop_until_quit().unwrap();
}
