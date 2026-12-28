//! The bar on the left and the page beside it: my rooms and who I am, with their pictures.
use crate::{
    AppWindow, RailRoom, UnderLight,
    person::{decoded, initials, tag},
    photo::FACE,
    trail::Trail,
};
use slint::{ComponentHandle, Global, Image, Model, ModelRc, SharedString, VecModel, Weak};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    live::Core,
    now::{Link, Now, Seat},
    rooms::{MyRoom, Role, in_order},
    status,
};
use xove_design::Picture;

/// The pictures read so far, by their address: a new picture has a new one. None while it's read, or when it can't be.
#[derive(Default)]
struct Pictures(HashMap<String, Option<Image>>);

impl Pictures {
    fn get(&self, path: Option<&String>) -> Image {
        path.and_then(|path| self.0.get(path)?.clone())
            .unwrap_or_default()
    }

    /// Those that show and nobody has asked for yet.
    fn missing(&mut self, now: &Now) -> Vec<String> {
        let mine = now.me.as_ref().and_then(|me| me.picture.as_ref());
        let shown: Vec<_> = now
            .rooms
            .iter()
            .filter_map(|room| room.picture.as_ref())
            .chain(mine)
            .collect();
        self.0.retain(|path, _| shown.contains(&path));
        let missing: Vec<_> = shown
            .into_iter()
            .filter(|path| !self.0.contains_key(*path))
            .cloned()
            .collect();
        self.0.extend(missing.iter().map(|path| (path.clone(), None)));
        missing
    }

    /// After a lost connection, what couldn't be read is worth another try.
    fn try_again(&mut self) {
        self.0.retain(|_, image| image.is_some());
    }
}

/// Fills the bar and Home, and goes where they're pressed.
pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let model = Rc::new(VecModel::default());
    window.set_rooms(ModelRc::from(model.clone()));
    lights(window);
    let (asks, news, shown) = (core.clone(), core.now(), window.as_weak());
    window.on_choose_room(move |code| {
        let Some(window) = shown.upgrade() else {
            return;
        };
        let now = news.borrow().clone();
        // Choosing the one I'm in only shows its page.
        if open(&window, &code, &now) && now.wants.as_deref() != Some(code.as_str()) {
            asks.enter(code.into());
        }
    });
    let asks = core.clone();
    window.on_accept(move || asks.accept());
    let asks = core.clone();
    window.on_go_out(move || asks.go_out());
    let trail = arrows(window, core.now());
    let following = follow(
        core.now(),
        window.as_weak(),
        model,
        trail,
        work.clone(),
        api.clone(),
    );
    slint::spawn_local(following).expect("the window's thread is this one");
}

/// Where the person has been: a room by its code, and Home by nothing.
type Been = Rc<RefCell<Trail<SharedString>>>;

/// Back and forward, over what showed before.
fn arrows(window: &AppWindow, news: watch::Receiver<Now>) -> Been {
    let trail: Been = Rc::new(RefCell::new(Trail::new(window.get_open())));
    let (been, shown) = (trail.clone(), window.as_weak());
    window.on_went(move || {
        let Some(window) = shown.upgrade() else { return };
        been.borrow_mut().visit(window.get_open());
        show_arrows(&window, &been);
    });
    let go = |step: fn(&mut Trail<SharedString>) -> Option<SharedString>| {
        let (been, shown, news) = (trail.clone(), window.as_weak(), news.clone());
        move || {
            let Some(window) = shown.upgrade() else { return };
            let to = step(&mut been.borrow_mut());
            match to {
                Some(code) if code.is_empty() => window.set_open(code),
                Some(code) => {
                    open(&window, &code, &news.borrow());
                }
                None => {}
            }
            show_arrows(&window, &been);
        }
    };
    window.on_back(go(Trail::back));
    window.on_forward(go(Trail::forward));
    trail
}

fn show_arrows(window: &AppWindow, trail: &Been) {
    let trail = trail.borrow();
    window.set_can_go_back(trail.before().is_some());
    window.set_can_go_forward(trail.after().is_some());
}

/// A room that's gone isn't somewhere to go back to.
fn forget_gone(window: &AppWindow, trail: &Been) {
    let rooms = window.get_rooms();
    trail
        .borrow_mut()
        .keep(|code| code.is_empty() || rooms.iter().any(|room| room.code == *code));
    show_arrows(window, trail);
}

/// The light of the rooms' pictures: on the card of the one I'm in, and in the bar.
fn lights(window: &AppWindow) {
    let lights = UnderLight::get(window);
    let from = |picture: Image, draw: fn(Option<&Picture>) -> Picture| {
        let picture = picture.to_rgba8_premultiplied();
        Image::from_rgba8_premultiplied(draw(picture.as_ref()))
    };
    lights.on_glow(move |picture| from(picture, xove_design::glow_under));
    lights.on_edge(move |picture| from(picture, xove_design::edge_under));
    lights.on_around(move |picture| from(picture, xove_design::glow_around));
    lights.on_tone(|picture| xove_design::tone_of(picture.to_rgba8_premultiplied().as_ref()));
}

async fn follow(
    mut news: watch::Receiver<Now>,
    window: Weak<AppWindow>,
    model: Rc<VecModel<RailRoom>>,
    trail: Been,
    work: Handle,
    api: Api,
) {
    let (tell, mut read) = mpsc::unbounded_channel::<(String, Option<Picture>)>();
    let mut pictures = Pictures::default();
    let mut link = Link::Connecting;
    loop {
        let now = news.borrow_and_update().clone();
        if now.link == Link::Live && link != Link::Live {
            pictures.try_again();
        }
        link = now.link;
        for path in pictures.missing(&now) {
            let (api, tell) = (api.clone(), tell.clone());
            work.spawn(async move {
                let bytes = api.picture(&path).await.ok();
                // Away from what answers the network: it takes a few milliseconds.
                let made = tokio::task::spawn_blocking(move || decoded(&bytes?, Some(FACE[0])));
                let _ = tell.send((path, made.await.ok().flatten()));
            });
        }
        let Some(window) = window.upgrade() else {
            return;
        };
        show(&window, &model, &now, &pictures);
        forget_gone(&window, &trail);
        drop(window);
        tokio::select! {
            changed = news.changed() => if changed.is_err() { return },
            Some((path, picture)) = read.recv() => {
                // A slow try that failed says nothing about the one that came after it.
                if let Some(place) = pictures.0.get_mut(&path).filter(|place| place.is_none()) {
                    *place = picture.map(Image::from_rgba8_premultiplied);
                }
            }
        }
    }
}

/// Shows the page of one of my rooms. False when it isn't mine any more.
fn open(window: &AppWindow, code: &str, now: &Now) -> bool {
    let room = window.get_rooms().iter().find(|room| room.code == code);
    let mine = room.is_some();
    if let Some(room) = room {
        window.set_open_room(room);
        window.set_open(code.into());
        show_place(window, now);
    }
    mine
}

fn show(window: &AppWindow, model: &VecModel<RailRoom>, now: &Now, pictures: &Pictures) {
    let rows = in_order(&now.rooms)
        .into_iter()
        .map(|room| row(room, pictures))
        .collect();
    arrange(model, rows);
    window.set_rooms_of_mine(now.rooms.iter().filter(|room| room.role == Role::Owner).count() as i32);
    let page = window.get_open();
    match model.iter().find(|room| room.code == page) {
        Some(room) => window.set_open_room(room),
        // It's gone, or I am.
        None => window.set_open("".into()),
    }
    let mine = now.wants.as_ref().map_or("", String::as_str);
    window.set_in_room(mine.into());
    window.set_seated(now.seat == Seat::In);
    show_place(window, now);
    if let Some(me) = &now.me {
        window.set_me(me.name.as_str().into());
        window.set_my_initials(initials(&me.name).into());
        window.set_my_code(tag(&me.code).into());
        window.set_my_picture(pictures.get(me.picture.as_ref()));
        window.set_admin(me.admin);
    }
}

/// What the open page says of its room and of my place in it.
fn show_place(window: &AppWindow, now: &Now) {
    let page = window.get_open();
    // Where I stand is said only on the page of the room it's about.
    window
        .set_can_accept(now.at.as_deref() == Some(page.as_str()) && matches!(now.seat, Seat::Offered { .. }));
    let about = now.at.as_deref() == Some(page.as_str()) || now.at.is_none();
    let unknown = Now {
        me: now.me.clone(),
        link: now.link,
        ..Now::default()
    };
    let here = if about { now } else { &unknown };
    window.set_seat(status::seat_line(here).into());
    window.set_people(status::people_line(here).into());
    window.set_streams(status::streams_line(here).into());
    let line = status::link_line(now.link);
    window.set_api_status(line.into());
    window.set_offline(if now.link == Link::Live {
        "".into()
    } else {
        line.into()
    });
}

fn row(room: &MyRoom, pictures: &Pictures) -> RailRoom {
    RailRoom {
        code: room.code.as_str().into(),
        name: room.name.as_str().into(),
        letters: room.letters().into(),
        picture: pictures.get(room.picture.as_ref()),
        favorite: room.favorite,
        mine: room.role == Role::Owner,
        live: room.live,
        people: room.people as i32,
    }
}

/// Makes the list these rows, touching only what's different: a room that stays keeps its place on the screen, and the
/// keyboard.
fn arrange(model: &VecModel<RailRoom>, rows: Vec<RailRoom>) {
    let place = |room: RailRoom| rows.iter().position(|row| row.code == room.code);
    let stay = in_a_row(&model.iter().map(place).collect::<Vec<_>>());
    for at in (0..model.row_count()).rev().filter(|at| !stay.contains(at)) {
        model.remove(at);
    }
    for (at, row) in rows.into_iter().enumerate() {
        match model.row_data(at) {
            Some(there) if there.code == row.code => {
                if there != row {
                    model.set_row_data(at, row);
                }
            }
            _ => model.insert(at, row),
        }
    }
}

/// Which ones are already in order among themselves: as many as can be. None is one that goes.
fn in_a_row(places: &[Option<usize>]) -> Vec<usize> {
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (at, place) in places.iter().enumerate() {
        let before = runs
            .iter()
            .filter(|run| run.last().is_none_or(|last| places[*last] < *place));
        let mut run = before.max_by_key(|run| run.len()).cloned().unwrap_or_default();
        if place.is_some() {
            run.push(at);
        }
        runs.push(run);
    }
    runs.into_iter().max_by_key(Vec::len).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Showing;
    use i_slint_backend_testing::{MotionPreference, set_motion_preference};
    use std::time::Duration;

    fn room(code: &str) -> MyRoom {
        MyRoom {
            code: code.into(),
            name: code.into(),
            picture: None,
            role: Role::Member,
            favorite: false,
            asking: false,
            people: 0,
            live: false,
        }
    }

    fn codes(model: &VecModel<RailRoom>) -> Vec<String> {
        model.iter().map(|room| room.code.into()).collect()
    }

    fn window() -> AppWindow {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(MotionPreference::Reduced);
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.show().unwrap();
        window
    }

    #[test]
    fn the_list_follows_what_changes_in_the_bars_order() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: ["ONE", "TWO", "THREE"].map(room).into(),
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        assert_eq!(codes(&model), ["ONE", "TWO", "THREE"]);
        now.rooms[1].role = Role::Owner;
        now.rooms[2].favorite = true;
        now.rooms[0].live = true;
        show(&window, &model, &now, &none);
        assert_eq!(codes(&model), ["THREE", "TWO", "ONE"]);
        assert!(model.iter().any(|room| room.code == "ONE" && room.live));
        now.rooms.remove(1);
        show(&window, &model, &now, &none);
        assert_eq!(codes(&model), ["THREE", "ONE"]);
    }

    #[test]
    fn a_room_that_is_gone_takes_its_page_with_it() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![room("ONE")],
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        assert!(open(&window, "ONE", &now) && !open(&window, "NOT MINE", &now));
        assert_eq!(
            (window.get_open(), window.get_open_room().name),
            ("ONE".into(), "ONE".into())
        );
        now.rooms[0].name = "Uno".into();
        show(&window, &model, &now, &none);
        assert_eq!(
            window.get_open_room().name,
            "Uno",
            "the title bar follows its name"
        );
        now.rooms.clear();
        show(&window, &model, &now, &none);
        assert_eq!(window.get_open(), "");
    }

    #[test]
    fn back_and_forward_change_what_shows_and_not_the_room_im_in() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![room("ONE"), room("TWO")],
            wants: Some("TWO".into()),
            seat: Seat::In,
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        let (_tell, news) = watch::channel(now.clone());
        let trail = arrows(&window, news);
        let entered = Rc::new(RefCell::new(0));
        let count = entered.clone();
        window.on_choose_room(move |_| *count.borrow_mut() += 1);
        let settle = || i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
        let can = || (window.get_can_go_back(), window.get_can_go_forward());
        for code in ["ONE", "TWO"] {
            open(&window, code, &now);
            settle();
        }
        assert_eq!(can(), (true, false));
        window.invoke_mouse_goes(false);
        settle();
        assert_eq!((window.get_open(), can()), ("ONE".into(), (true, true)));
        window.invoke_back();
        settle();
        assert_eq!((window.get_open(), can()), ("".into(), (false, true)));
        window.invoke_mouse_goes(false);
        window.invoke_forward();
        settle();
        assert_eq!(
            (window.get_open(), window.get_open_room().code),
            ("ONE".into(), "ONE".into())
        );
        assert_eq!((window.get_in_room(), *entered.borrow()), ("TWO".into(), 0));

        now.rooms.remove(0);
        show(&window, &model, &now, &none);
        forget_gone(&window, &trail);
        settle();
        assert_eq!(
            (window.get_open(), can()),
            ("".into(), (false, true)),
            "TWO is still ahead"
        );
    }

    #[test]
    fn only_the_room_that_moved_leaves_its_place() {
        for (places, stay) in [
            (vec![Some(0), Some(1), Some(2)], vec![0, 1, 2]),
            (vec![None, Some(0), Some(1)], vec![1, 2]),
            (vec![Some(2), Some(0), Some(1)], vec![1, 2]),
            (vec![Some(1), Some(2), Some(0)], vec![0, 1]),
            (vec![None], vec![]),
            (vec![], vec![]),
        ] {
            assert_eq!(in_a_row(&places), stay, "{places:?}");
        }
    }

    #[test]
    fn coming_back_to_a_room_shows_what_happened_meanwhile() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![room("ONE")],
            wants: Some("ONE".into()),
            at: Some("ONE".into()),
            seat: Seat::Waiting { place: 1 },
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        now.seat = Seat::Offered { seconds: 60 };
        show(&window, &model, &now, &none);
        assert!(!window.get_can_accept(), "Home has no such button");
        assert!(!window.get_seated(), "a seat that's offered isn't mine yet");
        open(&window, "ONE", &now);
        assert!(window.get_can_accept());
        assert_eq!(window.get_seat(), status::seat_line(&now));
        now.seat = Seat::In;
        show(&window, &model, &now, &none);
        assert!(window.get_seated());
    }

    #[test]
    fn a_picture_is_asked_for_once_and_again_after_a_lost_connection() {
        let mut pictures = Pictures::default();
        let mut now = Now {
            rooms: vec![room("ONE"), room("TWO")],
            ..Now::default()
        };
        now.rooms[0].picture = Some("/a?v=1".into());
        assert_eq!(pictures.missing(&now), ["/a?v=1"]);
        assert!(pictures.missing(&now).is_empty(), "it's on its way");
        pictures.try_again();
        assert_eq!(pictures.missing(&now), ["/a?v=1"]);
        now.rooms[0].picture = Some("/a?v=2".into());
        assert_eq!(pictures.missing(&now), ["/a?v=2"]);
        assert_eq!(pictures.0.len(), 1, "the old one isn't kept");
    }

    /// Home and a room's page, as they're really drawn. `XOVE_PICTURES` is a folder that exists.
    #[test]
    #[ignore = "needs a graphics card and a screen, and a folder for the pictures"]
    fn pictures_of_rooms() {
        use slint::{platform::WindowEvent, winit_030::winit::platform::windows::EventLoopBuilderExtWindows};
        let folder = std::path::PathBuf::from(crate::setting("XOVE_PICTURES").expect("XOVE_PICTURES"));
        let mut events = slint::winit_030::winit::event_loop::EventLoop::with_user_event();
        events.with_any_thread(true);
        slint::BackendSelector::new()
            .require_d3d()
            .with_winit_event_loop_builder(events)
            .select()
            .unwrap();
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.set_me("Hugo".into());
        window.set_my_initials("HU".into());
        window.set_my_code("#CZ7ZYB3S".into());
        window.set_admin(true);
        window.set_seated(true);
        lights(&window);
        let painted = |code: &str| {
            let picture = xove_design::drawn(&xove_design::from_code(code)).unwrap();
            Image::from_rgba8_premultiplied(xove_design::whole_banner(&picture).unwrap())
        };
        let named = |name: &str, letters: &str, favorite, mine, live, people| RailRoom {
            code: name.into(),
            name: name.into(),
            letters: letters.into(),
            favorite,
            mine,
            live,
            people,
            ..Default::default()
        };
        let mut rooms = vec![
            named("Sofá", "So", true, true, true, 6),
            named("Friday games", "Fr", true, false, false, 2),
            named("Movies", "Mo", false, true, false, 0),
            named("Racing", "Ra", false, false, true, 3),
            named("Design", "De", false, false, false, 1),
        ];
        rooms[0].picture = painted("CZ7ZYB3S");
        rooms[3].picture = painted("RACING01");
        window.show().unwrap();
        let shown = window.as_weak();
        slint::spawn_local(async move {
            let window = shown.unwrap();
            let wait = |millis| {
                let (tell, told) = tokio::sync::oneshot::channel();
                slint::Timer::single_shot(Duration::from_millis(millis), move || {
                    let _ = tell.send(());
                });
                told
            };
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
                    "none", "home", "letters", "room", "other", "many", "between", "end", "hint", "menu",
                ] {
                    let mut shown = if name == "none" { vec![] } else { rooms.clone() };
                    if ["many", "between", "end"].contains(&name) {
                        shown
                            .extend((1..20).map(|number| {
                                named(&format!("Room {number}"), "Ro", false, false, false, 0)
                            }));
                    }
                    window.set_rooms(ModelRc::new(VecModel::from(shown)));
                    window.set_open_room(rooms[if name == "other" { 3 } else { 0 }].clone());
                    window.set_open(match name {
                        "room" => "Sofá".into(),
                        "other" => "Racing".into(),
                        _ => "".into(),
                    });
                    window.set_can_go_back(name == "room");
                    window.set_in_room(match name {
                        "none" => "".into(),
                        "letters" => "Friday games".into(),
                        _ => "Sofá".into(),
                    });
                    let _ = wait(300).await;
                    // The bar's rooms and Home's, from the top.
                    let down = match name {
                        "between" => -160.0,
                        "end" => -9000.0,
                        _ => 0.0,
                    };
                    for x in [40.0, 600.0] {
                        for delta_y in [9000.0, down] {
                            window.window().dispatch_event(WindowEvent::PointerScrolled {
                                position: slint::LogicalPosition::new(x, 330.0),
                                delta_x: 0.0,
                                delta_y,
                            });
                        }
                    }
                    let _ = wait(300).await;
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
                    let _ = wait(900).await;
                    let picture = window.window().take_snapshot().unwrap();
                    image::RgbaImage::from_raw(
                        picture.width(),
                        picture.height(),
                        picture.as_bytes().to_vec(),
                    )
                    .unwrap()
                    .save(folder.join(format!("rooms-{name}-{size}.png")))
                    .unwrap();
                    if name == "menu" {
                        let text = slint::platform::Key::Escape.into();
                        window.window().dispatch_event(WindowEvent::KeyPressed { text });
                    }
                }
            }
            slint::quit_event_loop().unwrap();
        })
        .unwrap();
        slint::run_event_loop().unwrap();
    }
}
