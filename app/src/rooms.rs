//! The bar on the left and the page beside it: my rooms and who I am, with their pictures.
use crate::{
    AppWindow, GoesLive, HomePart, HomePlan, HomeSpot, Pressed, RailRoom, RoomFace, RoomStream, Scene,
    Squares, UnderLight,
    person::{decoded, initials, tag},
    photo::FACE,
    trail::Trail,
};
use slint::{ComponentHandle, Global, Image, Model, ModelRc, SharedString, Timer, VecModel, Weak};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    live::Core,
    now::{Link, Now, Seat},
    room::{Kind, Room},
    rooms::{MyRoom, Role, in_order},
    status,
};
use xove_design::{MOVED, Picture, Seen, Turns, WENT_LIVE};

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
        let there = now.room.iter().flat_map(|room| {
            let live = room.streams.iter().map(|stream| &stream.picture);
            room.here.iter().map(|person| &person.picture).chain(live)
        });
        let shown: Vec<_> = now
            .rooms
            .iter()
            .filter_map(|room| room.picture.as_ref())
            .chain(mine)
            .chain(there.flatten())
            .collect();
        self.0.retain(|path, _| shown.contains(&path));
        let mut missing = Vec::new();
        // The same person may be there and live.
        for path in shown {
            if !self.0.contains_key(path) {
                self.0.insert(path.clone(), None);
                missing.push(path.clone());
            }
        }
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
    let shown = window.as_weak();
    window.on_go_home(move || {
        if let Some(window) = shown.upgrade() {
            go_home(&window);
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
                Some(code) if code.is_empty() => go_home(&window),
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

/// What's made from the rooms' pictures: their light in the bar, and the picture of an empty room on Home.
fn lights(window: &AppWindow) {
    let lights = UnderLight::get(window);
    lights.on_without_colour(once_each(|picture| {
        let grey = picture.map(xove_design::without_colour);
        grey.map(Image::from_rgba8_premultiplied).unwrap_or_default()
    }));
    lights.on_around(once_each(|picture| {
        Image::from_rgba8_premultiplied(xove_design::glow_around(picture))
    }));
    lights.on_tone(once_each(xove_design::tone_of));
    // The bar and Home show it in two sizes. A window that's being resized goes through many: only the last are kept.
    const SIZES: usize = 4;
    let sizes: RefCell<VecDeque<([i32; 2], Made)>> = RefCell::default();
    lights.on_fitted(move |picture, points, corner| {
        let (mut sizes, asked) = (sizes.borrow_mut(), [points, corner]);
        let place = sizes.iter().position(|(size, _)| *size == asked);
        let place = place.unwrap_or_else(|| {
            if sizes.len() == SIZES {
                sizes.pop_front();
            }
            let [points, corner] = asked.map(|side| side.max(0) as usize);
            let make = once_each(move |picture| {
                let small = picture.map(|picture| xove_design::fitted(picture, points, corner));
                small.map(Image::from_rgba8_premultiplied).unwrap_or_default()
            });
            sizes.push_back((asked, Box::new(make)));
            sizes.len() - 1
        });
        (sizes[place].1)(picture)
    });
}

/// Makes a picture of another.
type Made = Box<dyn Fn(Image) -> Image>;

/// What `make` makes of a picture, worked out once for each. Slint asks again whenever anything of a room changes, and
/// its picture is seldom what did.
fn once_each<T: Clone>(make: impl Fn(Option<&Picture>) -> T) -> impl Fn(Image) -> T {
    /// More than the rooms of almost anyone. Past it, the first one goes.
    const KEPT: usize = 64;
    let made: RefCell<VecDeque<(Image, T)>> = RefCell::default();
    move |picture| {
        let mut made = made.borrow_mut();
        if let Some((_, known)) = made.iter().find(|(of, _)| *of == picture) {
            return known.clone();
        }
        let new = make(picture.to_rgba8_premultiplied().as_ref());
        if made.len() == KEPT {
            made.pop_front();
        }
        made.push_back((picture, new.clone()));
        new
    }
}

/// Someone goes live: first their room goes to its place, then they're live in it, and then it's the next one's turn.
#[derive(Clone)]
struct Stage {
    turns: Rc<RefCell<Turns>>,
    /// Told when a turn is over.
    free: mpsc::UnboundedSender<()>,
}

impl Stage {
    /// Plays who goes live, and gives back the rows as they're to be shown: a room that waits for its turn is as it was.
    fn take(
        &self,
        window: &AppWindow,
        old: &VecModel<RailRoom>,
        mut rows: Vec<RailRoom>,
        at_once: bool,
    ) -> Vec<RailRoom> {
        let seen = rows.iter().map(|row| {
            let streams = row.streams.iter().map(|one| format!("{} {}", one.of, one.camera));
            let seen = Seen {
                live: row.live,
                streams: streams.collect(),
            };
            (row.code.to_string(), seen)
        });
        let still = is_plain(window);
        let taken = self.turns.borrow_mut().take(seen.collect(), at_once || still);
        for row in rows
            .iter_mut()
            .filter(|row| taken.held.iter().any(|code| row.code == code))
        {
            if let Some(was) = old.iter().find(|was| was.code == row.code) {
                (row.live, row.streams) = (was.live, was.streams);
            }
        }
        if let Some((code, stream)) = taken.starts {
            let goes = GoesLive {
                code: code.into(),
                stream: stream.map_or(-1, |stream| stream as i32),
                on: false,
            };
            self.play(window, goes);
        } else if let Some(place) = taken.playing {
            let squares = Squares::get(window);
            let stream = place.map_or(i32::MAX, |place| place as i32);
            squares.set_goes(GoesLive {
                stream,
                ..squares.get_goes()
            });
        }
        rows
    }

    fn play(&self, window: &AppWindow, goes: GoesLive) {
        let squares = Squares::get(window);
        squares.set_begun(false);
        squares.set_goes(goes);
        // Only Home has something that moves first. Elsewhere, only time for the last ring to be gone.
        let moves = if window.get_open().is_empty() {
            MOVED
        } else {
            Duration::from_millis(50)
        };
        let shown = window.as_weak();
        Timer::single_shot(moves, move || {
            if let Some(window) = shown.upgrade() {
                let squares = Squares::get(&window);
                squares.set_goes(GoesLive {
                    on: true,
                    ..squares.get_goes()
                });
            }
        });
        let (stage, shown) = (self.clone(), window.as_weak());
        Timer::single_shot(moves + WENT_LIVE, move || {
            if let Some(window) = shown.upgrade() {
                let squares = Squares::get(&window);
                squares.set_goes(GoesLive::default());
                squares.set_begun(false);
            }
            stage.turns.borrow_mut().done();
            let _ = stage.free.send(());
        });
    }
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
    let (free, mut turns) = mpsc::unbounded_channel();
    let stage = Stage {
        turns: Rc::default(),
        free,
    };
    loop {
        let now = news.borrow_and_update().clone();
        // What happened while there was no news isn't happening now.
        let back = now.link == Link::Live && link != Link::Live;
        if back {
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
        show_with(&window, &model, &now, &pictures, |rows| {
            stage.take(&window, &model, rows, back)
        });
        forget_gone(&window, &trail);
        drop(window);
        tokio::select! {
            changed = news.changed() => if changed.is_err() { return },
            Some(()) = turns.recv() => {}
            Some((path, picture)) = read.recv() => {
                // A slow try that failed says nothing about the one that came after it.
                if let Some(place) = pictures.0.get_mut(&path).filter(|place| place.is_none()) {
                    *place = picture.map(Image::from_rgba8_premultiplied);
                }
            }
        }
    }
}

fn go_home(window: &AppWindow) {
    with_a_wave(window, "", xove_design::tones_of(None), || {
        window.set_open("".into())
    });
}

/// Nothing is drawn in squares over the page: Windows shows no animations, or there's no graphics card to draw them.
fn is_plain(window: &AppWindow) -> bool {
    Scene::get(window).get_still() || Squares::get(window).get_plain()
}

/// Changes the page to this room's, or to Home, with a wave of squares from where the press was. What it takes away is
/// a copy of the page that was there, made at the press, before anything moves.
fn with_a_wave(window: &AppWindow, to: &str, tones: [slint::Color; 2], change: impl FnOnce()) {
    let plays = window.get_open() != to && !is_plain(window);
    let before = plays.then(|| window.window().take_snapshot().ok()).flatten();
    change();
    if let Some(before) = before {
        let (from, [one, other]) = (Pressed::get(window), tones);
        Squares::get(window).invoke_start_wave(
            Image::from_rgba8(before),
            from.get_x(),
            from.get_y(),
            one,
            other,
        );
    }
}

/// Shows the page of one of my rooms. False when it isn't mine any more.
fn open(window: &AppWindow, code: &str, now: &Now) -> bool {
    let room = window.get_rooms().iter().find(|room| room.code == code);
    let mine = room.is_some();
    if let Some(room) = room {
        let tones = xove_design::tones_of(room.picture.to_rgba8_premultiplied().as_ref());
        with_a_wave(window, code, tones, || {
            window.set_open_room(room);
            window.set_open(code.into());
            show_place(window, now);
        });
    }
    mine
}

/// Shows it all as it is now. `staged` holds back the rooms that wait for their turn.
fn show_with(
    window: &AppWindow,
    model: &VecModel<RailRoom>,
    now: &Now,
    pictures: &Pictures,
    staged: impl FnOnce(Vec<RailRoom>) -> Vec<RailRoom>,
) {
    let rows = in_order(&now.rooms)
        .into_iter()
        .map(|room| row(room, now, pictures))
        .collect();
    arrange(model, staged(rows));
    place_on_home(window, model);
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

/// Where the rooms go on Home. Only when one's place is another do the cards move.
fn place_on_home(window: &AppWindow, model: &VecModel<RailRoom>) {
    let rooms: Vec<_> = model.iter().collect();
    let old = window.get_home_plan();
    let new = xove_design::home_plan!(rooms, old.turn + 1);
    if !old.spots.iter().eq(new.spots.iter()) {
        window.set_home_plan(new);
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

fn row(room: &MyRoom, now: &Now, pictures: &Pictures) -> RailRoom {
    // The API says who's in the room I'm in, and only how many are in the others.
    let inside = now.room.as_ref().filter(|_| now.seated_in() == Some(&room.code));
    let (faces, streams) = inside.map_or_else(Default::default, |inside| there(inside, now, pictures));
    RailRoom {
        code: room.code.as_str().into(),
        name: room.name.as_str().into(),
        letters: room.letters().into(),
        picture: pictures.get(room.picture.as_ref()),
        favorite: room.favorite,
        mine: room.role == Role::Owner,
        live: room.live,
        people: room.people as i32,
        faces: ModelRc::new(VecModel::from(faces)),
        streams: ModelRc::new(VecModel::from(streams)),
        // Rooms have no description yet.
        about: "".into(),
    }
}

/// Who's in a room, me first, and who's live in it.
fn there(room: &Room, now: &Now, pictures: &Pictures) -> (Vec<RoomFace>, Vec<RoomStream>) {
    let me = now.me.as_ref().map(|me| &me.code);
    let (mine, others): (Vec<_>, Vec<_>) = room.here.iter().partition(|person| Some(&person.code) == me);
    let faces = mine.into_iter().chain(others).map(|person| RoomFace {
        name: person.name.as_str().into(),
        initials: initials(&person.name).into(),
        picture: pictures.get(person.picture.as_ref()),
    });
    let streams = room.streams.iter().map(|stream| RoomStream {
        of: stream.code.as_str().into(),
        name: stream.name.as_str().into(),
        camera: stream.kind == Kind::Camera,
        // Nobody sends stills yet.
        still: Image::default(),
        initials: initials(&stream.name).into(),
        picture: pictures.get(stream.picture.as_ref()),
    });
    (faces.collect(), streams.collect())
}

/// Whether two rows show the same: two lists with the same in them aren't equal to Slint.
fn same(one: &RailRoom, other: &RailRoom) -> bool {
    let lists_apart = RailRoom {
        faces: other.faces.clone(),
        streams: other.streams.clone(),
        ..one.clone()
    };
    lists_apart == *other
        && one.faces.iter().eq(other.faces.iter())
        && one.streams.iter().eq(other.streams.iter())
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
                if !same(&there, &row) {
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
mod drawn;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Showing;
    use i_slint_backend_testing::{MotionPreference, mock_elapsed_time, set_motion_preference};
    use std::cell::Cell;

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

    /// Everything at once, with nothing played.
    fn show(window: &AppWindow, model: &VecModel<RailRoom>, now: &Now, pictures: &Pictures) {
        show_with(window, model, now, pictures, |rows| rows);
    }

    #[test]
    fn a_pictures_light_is_worked_out_once() {
        let times = Rc::new(RefCell::new(0));
        let count = times.clone();
        let light = once_each(move |_| {
            *count.borrow_mut() += 1;
            *count.borrow()
        });
        let picture = || Image::from_rgba8_premultiplied(Picture::new(2, 2));
        let (one, other) = (picture(), picture());
        assert_eq!(
            [&one, &other, &one, &other].map(|of| light(of.clone())),
            [1, 2, 1, 2]
        );
        // It doesn't grow for ever.
        (0..64).for_each(|_| {
            light(picture());
        });
        assert_eq!((light(one), *times.borrow()), (67, 67));
    }

    #[test]
    fn the_logo_goes_home_and_the_way_back_is_there() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let now = Now {
            rooms: vec![room("ONE")],
            ..Now::default()
        };
        show(&window, &model, &now, &Pictures::default());
        assert!(open(&window, "ONE", &now));
        assert_eq!(window.get_open(), "ONE");
        go_home(&window);
        assert_eq!(window.get_open(), "");
        assert!(
            !Squares::get(&window).get_waves(),
            "no wave when Windows shows no animations"
        );
    }

    #[test]
    fn a_room_goes_to_its_place_before_it_goes_live_and_the_next_one_waits() {
        let window = window();
        Scene::get(&window).set_still(false);
        Squares::get(&window).set_plain(false);
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let (free, mut turns) = mpsc::unbounded_channel();
        let stage = Stage {
            turns: Rc::default(),
            free,
        };
        let none = Pictures::default();
        let mut now = Now {
            rooms: vec![room("ONE"), room("TWO")],
            ..Now::default()
        };
        let show = |now: &Now| {
            show_with(&window, &model, now, &none, |rows| {
                stage.take(&window, &model, rows, false)
            })
        };
        let live = || model.iter().map(|room: RailRoom| room.live).collect::<Vec<_>>();
        let goes = || Squares::get(&window).get_goes();
        show(&now);
        assert!(goes().code.is_empty());
        now.rooms
            .iter_mut()
            .for_each(|room| (room.live, room.people) = (true, 1));
        show(&now);
        assert_eq!(
            (live(), goes().code.as_str(), goes().on),
            (vec![true, false], "ONE", false)
        );
        // News meanwhile changes neither.
        show(&now);
        assert_eq!(live(), [true, false]);
        mock_elapsed_time(MOVED);
        assert!(goes().on);
        assert!(turns.try_recv().is_err());
        mock_elapsed_time(WENT_LIVE);
        assert!(goes().code.is_empty() && turns.try_recv().is_ok());
        show(&now);
        assert_eq!((live(), goes().code.as_str()), (vec![true, true], "TWO"));
    }

    #[test]
    fn home_shows_who_is_in_the_room_im_in_me_first() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let person = |code: &str, minute: u32| serde_json::json!({ "code": code, "name": code, "picture": null, "since": format!("2026-12-28T20:{minute:02}:00Z") });
        let mut streaming = person("BIA", 3);
        streaming["kind"] = "camera".into();
        streaming["settings"] = serde_json::json!({ "quality": "720p", "mode": "motion" });
        let inside = serde_json::json!({ "free": 5, "streams": [streaming], "here": [person("BIA", 1), person("ME", 2)] });
        let mut now = Now {
            rooms: vec![room("ONE"), room("TWO")],
            me: Some(
                serde_json::from_value(serde_json::json!({ "code": "ME", "name": "ME", "status": "MEMBER" }))
                    .unwrap(),
            ),
            wants: Some("ONE".into()),
            at: Some("ONE".into()),
            seat: Seat::In,
            room: Some(serde_json::from_value(inside).unwrap()),
            ..Now::default()
        };
        (now.rooms[0].people, now.rooms[0].live) = (2, true);
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        let faces = |at| {
            let room: RailRoom = model.row_data(at).unwrap();
            room.faces
                .iter()
                .map(|face| face.name.into())
                .collect::<Vec<String>>()
        };
        assert_eq!((faces(0), faces(1)), (vec!["ME".into(), "BIA".into()], vec![]));
        let stream = model.row_data(0).unwrap().streams.row_data(0).unwrap();
        assert_eq!((stream.name.as_str(), stream.camera), ("BIA", true));

        // The same news again moves nothing and changes no row.
        let (turn, before) = (window.get_home_plan().turn, model.row_data(0).unwrap());
        show(&window, &model, &now, &none);
        assert_eq!(window.get_home_plan().turn, turn);
        assert!(model.row_data(0).unwrap() == before, "not even its lists are new");
        now.rooms[1].people = 1;
        show(&window, &model, &now, &none);
        assert_eq!(window.get_home_plan().turn, turn + 1);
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
    fn home_stays_behind_a_rooms_page_and_nothing_on_it_can_be_pressed() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let now = Now {
            rooms: vec![room("ONE")],
            ..Now::default()
        };
        show(&window, &model, &now, &Pictures::default());
        let chosen = Rc::new(Cell::new(0));
        let count = chosen.clone();
        window.on_choose_room(move |_| count.set(count.get() + 1));
        let press = || {
            let card = i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Enter ONE")
                .find(|piece| piece.size().width > 100.0);
            let position = slint::LogicalPosition::new(300.0, 160.0);
            let button = PointerEventButton::Left;
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                window.window().dispatch_event(event);
            }
            mock_elapsed_time(Duration::from_millis(500));
            card.is_some()
        };
        assert_eq!((press(), chosen.get()), (true, 1));
        window.set_open("ONE".into());
        mock_elapsed_time(Duration::from_millis(500));
        press();
        // The keyboard was on the card: it isn't any more.
        let text = SharedString::from(slint::platform::Key::Return);
        window.window().dispatch_event(WindowEvent::KeyPressed { text });
        assert_eq!(chosen.get(), 1);
        window.set_open("".into());
        mock_elapsed_time(Duration::from_millis(500));
        press();
        assert_eq!(chosen.get(), 2, "it's back");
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
}
