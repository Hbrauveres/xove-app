//! The bar on the left and the page beside it: my rooms and who I am, with their pictures.
use crate::{
    AppWindow, Floating, GoesLive, HomePart, HomePlan, HomeSpot, Names, NewRoom, Pip, Pressed, ProfilePage,
    RailRoom, RoomFace, RoomKept, RoomSettings, RoomStream, Scene, SettingsPage, Squares, UnderLight, gate,
    person::{initials, tag},
    pictures::Pictures,
    restricted,
    room::Inside,
    rows::{and_who_leaves, arrange, arrange_by, made_here},
    stills::Shown,
    trail::Trail,
    watch::Back,
};
use slint::{ComponentHandle, Global, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    event::Tell,
    live::Core,
    now::{Link, Now, Opening},
    room::{Kind, Room},
    rooms::{Action, Face, MyRoom, Role, Share, in_order},
    status,
    stills::One,
    view::Which,
};
use xove_design::{FACES, MOVED, Picture, Seen, Turns, WENT_LIVE};

/// Fills the bar and Home, and goes where they're pressed.
pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core, inside: &Inside, stills: Shown) {
    let model = Rc::new(VecModel::default());
    window.set_rooms(ModelRc::from(model.clone()));
    lights(window);
    names(window);
    let (news, shown) = (core.now(), window.as_weak());
    // Opening a room only looks into it. Its page has the way in.
    window.on_choose_room(move |code| {
        if let Some(window) = shown.upgrade() {
            let now = news.borrow().clone();
            open(&window, &code, &now);
        }
    });
    leaves_mine(window, core.clone());
    let trail = arrows(window, core.now());
    let following = follow(
        core.now(),
        window.as_weak(),
        model,
        trail,
        inside.clone(),
        (work.clone(), api.clone()),
        stills,
    );
    slint::spawn_local(following).expect("the window's thread is this one");
}

/// Out of the room I'm in, from its bar on any other page. The page that shows can be another room's.
fn leaves_mine(window: &AppWindow, core: Core) {
    let shown = window.as_weak();
    window.on_exit_mine(move || {
        if let Some(window) = shown.upgrade() {
            core.go_out(window.get_in_room().into());
        }
    });
}

/// Somewhere to be: a room by its code, a person's page by theirs, and Home by nothing. A page of the room's settings is a place of its own.
#[derive(Clone, PartialEq)]
pub(crate) struct Spot {
    code: SharedString,
    page: SettingsPage,
    person: SharedString,
}

impl Spot {
    fn shown(window: &AppWindow) -> Self {
        Self {
            code: window.get_open(),
            page: RoomSettings::get(window).get_page(),
            person: ProfilePage::get(window).get_open(),
        }
    }
}

/// Where the person has been.
pub(crate) type Been = Rc<RefCell<Trail<Spot>>>;

/// Home, and back and forward over what showed before.
pub(crate) fn arrows(window: &AppWindow, news: watch::Receiver<Now>) -> Been {
    let trail: Been = Rc::new(RefCell::new(Trail::new(Spot::shown(window))));
    let shown = window.as_weak();
    window.on_go_home(move || {
        if let Some(window) = shown.upgrade() {
            go_home(&window);
        }
    });
    let shown = window.as_weak();
    window.on_show_room(move |code| {
        if let Some(window) = shown.upgrade() {
            let now = news.borrow().clone();
            open(&window, &code, &now);
        }
    });
    let (been, shown) = (trail.clone(), window.as_weak());
    window.on_went(move || {
        let Some(window) = shown.upgrade() else { return };
        been.borrow_mut().visit(Spot::shown(&window));
        show_arrows(&window, &been);
    });
    let (been, shown) = (trail.clone(), window.as_weak());
    window.on_stepped(move |way| {
        let Some(window) = shown.upgrade() else { return };
        if way < 0 {
            been.borrow_mut().back();
        } else {
            been.borrow_mut().forward();
        }
        show_arrows(&window, &been);
    });
    // The step is taken only once nothing holds it up: what isn't saved is asked about first.
    let go = |way: i32| {
        let (been, shown) = (trail.clone(), window.as_weak());
        move || {
            let Some(window) = shown.upgrade() else { return };
            let to = {
                let been = been.borrow();
                let to = if way < 0 { been.before() } else { been.after() };
                to.cloned()
            };
            match to {
                Some(Spot { person, .. }) if !person.is_empty() => window.invoke_go_person_along(person, way),
                Some(Spot { code, page, .. }) => window.invoke_go_along(code, page, way),
                None => {}
            }
        }
    };
    window.on_back(go(-1));
    window.on_forward(go(1));
    trail
}

fn show_arrows(window: &AppWindow, trail: &Been) {
    let trail = trail.borrow();
    window.set_can_go_back(trail.before().is_some());
    window.set_can_go_forward(trail.after().is_some());
}

/// Whether this page of a room's settings is for who I am there. Xovê's own are for everyone.
fn may_see(page: SettingsPage, role: Option<Role>) -> bool {
    match page {
        SettingsPage::None
        | SettingsPage::Computer
        | SettingsPage::Notifications
        | SettingsPage::EveryRoom => true,
        SettingsPage::Members => role.is_some(),
        SettingsPage::General | SettingsPage::Invites | SettingsPage::Bans => {
            role.is_some_and(|role| role.may(Action::Invite))
        }
    }
}

/// A room that's gone isn't somewhere to go back to, and neither are settings that are no longer mine to change.
fn forget_gone(window: &AppWindow, trail: &Been, now: &Now) {
    trail.borrow_mut().keep(|Spot { code, page, .. }| {
        let room = now.rooms.iter().find(|room| *code == room.code);
        match page {
            SettingsPage::None => code.is_empty() || room.is_some(),
            SettingsPage::EveryRoom => now.me.as_ref().is_some_and(|me| me.admin),
            page => may_see(*page, room.map(|room| room.role)),
        }
    });
    show_arrows(window, trail);
}

/// How a name that doesn't fit is cut, for what comes after it to stay close.
pub fn names(window: &AppWindow) {
    Names::get(window).on_first(|name, many| xove_design::name::first(&name, many).into());
}

/// What's made from the rooms' pictures: their light in the bar, and the picture of an empty room on Home.
pub fn lights(window: &AppWindow) {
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

/// How late the words of a restriction may be.
const WORDS_LAST: Duration = Duration::from_secs(20);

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
            let streams = row.streams.iter().map(|one| one.of.to_string());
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

/// The pictures there are of my rooms, of me, of the people in the room I'm in, and of those Home shows in the others.
fn shown(now: &Now) -> impl Iterator<Item = &String> {
    let outside = now.rooms.iter().flat_map(|room| {
        let live = room.streams.iter().filter_map(|share| face_of(room, share));
        room.here.iter().take(FACES).chain(live).map(|face| &face.picture)
    });
    let there = now.room.iter().flat_map(|room| {
        let live = room.streams.iter().map(|stream| &stream.picture);
        room.here.iter().map(|person| &person.picture).chain(live)
    });
    let mine = now.me.iter().map(|me| &me.picture);
    let rooms = now.rooms.iter().map(|room| &room.picture);
    rooms.chain(mine).chain(there).chain(outside).flatten()
}

async fn follow(
    mut news: watch::Receiver<Now>,
    window: Weak<AppWindow>,
    model: Rc<VecModel<RailRoom>>,
    trail: Been,
    inside: Inside,
    (work, api): (Handle, Api),
    stills: Shown,
) {
    let (tell, mut read) = mpsc::unbounded_channel();
    let still = stills.news.clone();
    let mut pictures = Pictures::with(stills);
    let mut link = Link::Connecting;
    let mut setting_up = false;
    let (free, mut turns) = mpsc::unbounded_channel();
    let Some(mut answers) = inside.answers() else {
        return;
    };
    let stage = Stage {
        turns: Rc::default(),
        free,
    };
    // "Tomorrow at 21:13" is "21:13" after midnight.
    let (tick, mut ticks) = watch::channel(());
    let ticking = Timer::default();
    ticking.start(TimerMode::Repeated, WORDS_LAST, move || {
        tick.send_replace(());
    });
    loop {
        let now = news.borrow_and_update().clone();
        // What happened while there was no news isn't happening now.
        let back = now.link == Link::Live && link != Link::Live;
        if back {
            pictures.try_again();
        }
        link = now.link;
        if link == Link::SignedOut {
            pictures.clear();
        }
        let outside = inside.faces_outside();
        pictures.read(shown(&now).chain(outside.iter()), &work, &api, &tell, |one| one);
        let Some(window) = window.upgrade() else {
            return;
        };
        show_with(&window, &model, &now, &pictures, |rows| {
            stage.take(&window, &model, rows, back)
        });
        inside.show(&window, &now, &pictures);
        forget_gone(&window, &trail, &now);
        if let Some(room) = first_room(&mut setting_up, &now) {
            window.invoke_go(room.code.as_str().into(), SettingsPage::None);
        }
        drop(window);
        let ends = now.rooms.iter().any(|room| room.restriction.is_some());
        tokio::select! {
            changed = news.changed() => if changed.is_err() { return },
            _ = ticks.changed(), if ends => {}
            Some(()) = turns.recv() => {}
            () = still.notified() => {}
            Some(answer) = answers.recv() => inside.answered(answer),
            Some(one) = read.recv() => pictures.came(one),
        }
    }
}

pub fn go_home(window: &AppWindow) {
    with_a_wave(window, ["", ""], xove_design::tones_of(None), || {
        window.set_open("".into());
        leave_person(window);
    });
}

/// Shows the page of someone's profile, with a wave in these colours, their banner's.
pub fn open_person(window: &AppWindow, code: &str, tones: [slint::Color; 2]) {
    with_a_wave(window, ["", code], tones, || {
        window.set_open("".into());
        let page = ProfilePage::get(window);
        page.set_open(code.into());
        page.invoke_comes(code.into());
    });
}

fn leave_person(window: &AppWindow) {
    let page = ProfilePage::get(window);
    if !page.get_open().is_empty() {
        page.set_open("".into());
        page.invoke_comes("".into());
    }
}

/// Nothing is drawn in squares over the page: Windows shows no animations, or there's no graphics card to draw them.
pub fn is_plain(window: &AppWindow) -> bool {
    Scene::get(window).get_still() || Squares::get(window).get_plain()
}

/// Where the wave to this page starts, and whether it goes before a stream on its way back to the stage.
fn starts_at(window: &AppWindow, to: &str) -> ([f32; 2], bool) {
    let pip = Pip::get(window);
    let over = pip.get_back_from();
    let comes = pip.get_on() || over.width > 0.0;
    if comes && !to.is_empty() && to == window.get_in_room().as_str() {
        let at = if pip.get_on() { window.get_pip_at() } else { over };
        return ([at.x + at.width / 2.0, at.y + at.height / 2.0], true);
    }
    let pressed = Pressed::get(window);
    ([pressed.get_x(), pressed.get_y()], false)
}

/// Changes the page to this room's, this person's, or Home with neither, with a wave of squares from where the press was, or from the small
/// picture that goes back to its stage. What it takes away is
/// a copy of the page that was there, made at the press, before anything moves.
fn with_a_wave(window: &AppWindow, [to, person]: [&str; 2], tones: [slint::Color; 2], change: impl FnOnce()) {
    // A dialog that's still leaving would be in the copy too.
    let changes = window.get_open() != to || ProfilePage::get(window).get_open() != person;
    let plays = changes && !is_plain(window) && !Floating::get(window).get_dialog_open();
    // The small picture isn't part of any page, nor is what it takes along from the stage.
    let pip = Pip::get(window);
    let (from, along) = starts_at(window, to);
    let before = plays
        .then(|| {
            pip.set_copies(true);
            let copy = window.window().take_snapshot();
            pip.set_copies(false);
            copy.ok()
        })
        .flatten();
    change();
    if let Some(before) = before {
        let ([x, y], [one, other]) = (from, tones);
        Squares::get(window).invoke_start_wave(Image::from_rgba8(before), x, y, one, other, along, false);
    }
}

/// Shows the page of one of my rooms. False when it isn't mine any more.
pub fn open(window: &AppWindow, code: &str, now: &Now) -> bool {
    let room = window.get_rooms().iter().find(|room| room.code == code);
    let mine = room.is_some();
    if let Some(room) = room {
        let tones = xove_design::tones_of(room.picture.to_rgba8_premultiplied().as_ref());
        with_a_wave(window, [code, ""], tones, || {
            window.set_open_room(room);
            window.set_open(code.into());
            leave_person(window);
            show_place(window, now);
        });
    }
    mine
}

/// Whether this is still a room of mine. None: it isn't known yet. Whoever signs in later may be someone else.
fn goes_back(now: &Now, room: &str) -> Option<bool> {
    if now.link == Link::SignedOut {
        return Some(false);
    }
    let known = now.link == Link::Live && now.opening() == Opening::Done;
    known.then(|| now.rooms.iter().any(|mine| mine.code == room))
}

/// Keeps whoever watches for a crash told of the room I'm in, and after one goes back into it.
pub async fn stays_known(core: Core, window: Weak<AppWindow>, back_to: Option<Back>) {
    let mut news = core.now();
    if let Some(Back { room, shared }) = back_to {
        let listed = match news.wait_for(|now| goes_back(now, &room).is_some()).await {
            Ok(now) => goes_back(&now, &room) == Some(true),
            Err(_) => return,
        };
        if let Some(window) = window
            .upgrade()
            .filter(|window| listed && window.get_open().is_empty())
        {
            // Opened by the news, which the window may not have yet.
            open_once_listed(&window, &room);
            core.enter(room.clone());
            if shared {
                let says = crate::sharing::says_it_ended(core.now(), window.as_weak(), room.clone());
                slint::spawn_local(says).expect("the window's thread is this one");
            }
            // A crash before I'm in still brings me back there.
            on_my_way(&mut news, &room).await;
        }
        if news.borrow().seated_in().is_none() {
            crate::watch::going_back(None);
        }
    }
    let mut last = None;
    loop {
        let room = news.borrow_and_update().seated_in().cloned();
        if room != last {
            crate::watch::in_room(room.as_deref());
            last = room;
        }
        if news.changed().await.is_err() {
            return;
        }
    }
}

/// Until I'm in the room, or it's no longer the one I want.
async fn on_my_way(news: &mut watch::Receiver<Now>, room: &str) {
    let gone = |now: &Now| now.link == Link::SignedOut;
    // Going in may still be on its way to the news.
    let _ = news.wait_for(|now| now.wants.is_some() || gone(now)).await;
    let over = |now: &Now| now.wants.as_deref() != Some(room) || now.seated_in().is_some() || gone(now);
    let _ = news.wait_for(over).await;
}

/// Someone new, right after their profile, with a room already: it's the one their invite was for.
fn first_room<'a>(setting_up: &mut bool, now: &'a Now) -> Option<&'a MyRoom> {
    match now.opening() {
        Opening::SetUp => {
            *setting_up = true;
            None
        }
        // It waits for the connection, or going in would be lost.
        Opening::Done if *setting_up && now.link == Link::Live => {
            *setting_up = false;
            now.rooms.first()
        }
        Opening::Done => None,
        _ => {
            *setting_up = false;
            None
        }
    }
}

/// A room I just came into. What the window shows can still be behind the news: only what it lists can be opened.
pub fn open_once_listed(window: &AppWindow, room: &str) {
    if window.get_rooms().iter().any(|listed| listed.code == room) {
        window.invoke_go(room.into(), SettingsPage::None);
    } else {
        NewRoom::get(window).set_made(room.into());
    }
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
    let mut rows = staged(rows);
    keep_lists(model, &mut rows, Scene::get(window).get_still());
    show_bar(window, rows.clone());
    arrange_by(model, moved(model, rows), |room| &room.code, same);
    place_on_home(window, model);
    let page = window.get_open();
    let [invite, settings, leave] = allowed(&page, now);
    // On Home nothing is open about a room, and what's open there stays.
    if !page.is_empty() && may(window) != [invite, settings, leave] {
        // What's open about it is for who I was there. A page I may still use stays.
        let role = now
            .rooms
            .iter()
            .find(|room| page == room.code)
            .map(|room| room.role);
        if may_see(RoomSettings::get(window).get_page(), role) {
            window.invoke_close_questions();
        } else if may_see(SettingsPage::Members, role) {
            window.invoke_only_members();
        } else {
            window.invoke_close_settings();
        }
    }
    match model.iter().find(|room| room.code == page) {
        Some(room) => window.set_open_room(room),
        // Nothing of a room is open.
        None if page.is_empty() => {}
        // It's gone, or I am. Home comes as it does when it's asked for.
        None if now.me.is_some() => match now.told.last() {
            Some((
                _,
                Tell::Banned {
                    room,
                    name,
                    picture,
                    why,
                },
            )) if *room == page.as_str() => {
                let picture = pictures.get(picture.as_ref());
                gate::show_banned(window, room, name, picture, why);
            }
            Some((_, Tell::Deleted { room, name, picture }))
                if *room == page.as_str() && !gate::i_deleted(window, room) =>
            {
                gate::show_deleted(window, room, name, pictures.get(picture.as_ref()));
            }
            _ => go_home(window),
        },
        None => window.set_open("".into()),
    }
    let here = now.mine();
    let mine = here.or(now.wants.as_ref()).map_or("", String::as_str);
    window.set_in_room(mine.into());
    window.set_seated(here.is_some());
    window.set_mine(
        here.and_then(|here| model.iter().find(|room| room.code == here.as_str()))
            .unwrap_or_default(),
    );
    let [invite, settings, _] = here.map(|here| allowed(here, now)).unwrap_or_default();
    window.set_mine_may_invite(invite);
    window.set_mine_may_settings(settings);
    show_place(window, now);
    // The one I just made, now that it's here.
    let made = NewRoom::get(window).get_made();
    if model.iter().any(|room| room.code == made) {
        NewRoom::get(window).set_made("".into());
        window.invoke_go(made, SettingsPage::None);
    }
    if let Some(me) = &now.me {
        window.set_me(me.name.as_str().into());
        window.set_my_initials(initials(&me.name).into());
        window.set_my_code(tag(&me.code).into());
        window.set_my_picture(pictures.get(me.picture.as_ref()));
        window.set_admin(me.admin);
    }
}

/// The bar's own list: my rooms, and for a moment one that isn't any more, on its way out.
fn show_bar(window: &AppWindow, rows: Vec<RailRoom>) {
    if window.get_bar_rooms() == window.get_rooms() {
        window.set_bar_rooms(ModelRc::new(VecModel::default()));
    }
    let bar = window.get_bar_rooms();
    let rows = and_who_leaves(&bar, rows, Scene::get(window).get_still());
    let bar = made_here(&bar);
    arrange_by(bar, moved(bar, rows), |room| &room.code, same);
}

/// Each row with how far it moved from where it is now, for the bar to take it there.
fn moved(model: &VecModel<RailRoom>, mut rows: Vec<RailRoom>) -> Vec<RailRoom> {
    for (at, row) in rows.iter_mut().enumerate() {
        let before = model.iter().position(|there| there.code == row.code);
        row.moved = before.map_or(0, |before| before as i32 - at as i32);
    }
    rows
}

/// To invite, to change its settings, and to leave: what my role in a room allows. Nothing in one that isn't mine.
fn allowed(room: &str, now: &Now) -> [bool; 3] {
    let role = now
        .rooms
        .iter()
        .find(|mine| mine.code == room)
        .map(|mine| mine.role);
    [Action::Invite, Action::Settings, Action::Leave].map(|action| role.is_some_and(|role| role.may(action)))
}

fn may(window: &AppWindow) -> [bool; 3] {
    [
        window.get_may_invite(),
        window.get_may_settings(),
        window.get_may_leave(),
    ]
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
    let [invite, settings, leave] = allowed(&page, now);
    window.set_may_invite(invite);
    window.set_may_settings(settings);
    window.set_may_leave(leave);
    let line = status::link_line(now.link);
    window.set_offline(if now.link == Link::Live {
        "".into()
    } else {
        line.into()
    });
}

pub fn row(room: &MyRoom, now: &Now, pictures: &Pictures) -> RailRoom {
    // What goes on in the room I'm in is known better, and sooner, from inside it.
    let inside = now.room.as_ref().filter(|_| now.mine() == Some(&room.code));
    let (faces, streams) = inside.map_or_else(
        || outside(room, now, pictures),
        |inside| there(&room.code, inside, now, pictures),
    );
    let row = RailRoom {
        code: room.code.as_str().into(),
        name: room.name.as_str().into(),
        letters: room.letters().into(),
        picture: pictures.get(room.picture.as_ref()),
        favorite: room.favorite,
        mine: room.role == Role::Owner,
        live: room.live,
        people: room.people as i32,
        asking: room.asking,
        asks: room.asks as i32,
        faces: ModelRc::new(VecModel::from(faces)),
        streams: ModelRc::new(VecModel::from(streams)),
        about: room.description.as_deref().unwrap_or_default().into(),
        admin: room.admin,
        moved: 0,
        leaves: false,
        ..RailRoom::default()
    };
    let row = restricted::shown(row, room.restriction.as_ref(), restricted::time());
    if row.kept != RoomKept::Closed {
        return row;
    }
    // Nobody is in it, also while the last ones are on their way out.
    RailRoom {
        live: false,
        people: 0,
        faces: ModelRc::default(),
        streams: ModelRc::default(),
        ..row
    }
}

/// Someone in a room, and something live in it, from wherever they're known.
type Who<'a> = (&'a str, &'a str, Option<&'a String>);

fn face((code, name, picture): Who, pictures: &Pictures) -> RoomFace {
    RoomFace {
        code: code.into(),
        name: name.into(),
        initials: initials(name).into(),
        picture: pictures.get(picture),
        leaves: false,
    }
}

fn stream(room: &str, (code, name, picture): Who, kind: Kind, pictures: &Pictures) -> RoomStream {
    let one = One {
        room: room.into(),
        of: Which::new(code, kind),
    };
    let camera = kind == Kind::Camera;
    RoomStream {
        of: format!("{code} {}", if camera { "camera" } else { "screen" }).into(),
        name: name.into(),
        camera,
        still: pictures.stills.get(&one),
        initials: initials(name).into(),
        picture: pictures.get(picture),
    }
}

/// The faces a card shows, me first.
fn me_first<'a>(here: impl Iterator<Item = Who<'a>>, now: &Now, pictures: &Pictures) -> Vec<RoomFace> {
    let me = now.me.as_ref().map(|me| me.code.as_str());
    let (mine, others): (Vec<_>, Vec<_>) = here.partition(|(code, ..)| Some(*code) == me);
    let all = mine.into_iter().chain(others).take(FACES);
    all.map(|who| face(who, pictures)).collect()
}

/// Who's in the room I'm in, and who's live in it.
fn there(code: &str, room: &Room, now: &Now, pictures: &Pictures) -> (Vec<RoomFace>, Vec<RoomStream>) {
    let here = room
        .here
        .iter()
        .map(|one| (&*one.code, &*one.name, one.picture.as_ref()));
    let streams = room.streams.iter().map(|one| {
        let who = (&*one.code, &*one.name, one.picture.as_ref());
        stream(code, who, one.kind, pictures)
    });
    (me_first(here, now, pictures), streams.collect())
}

/// What's live in a room, in its card's order, and whether Home may show more than its colours.
pub fn live_in(room: &MyRoom, now: &Now) -> Vec<(Which, bool)> {
    let may = |of: &Which| {
        let mut all = room.streams.iter();
        all.find(|one| one.code == of.code && one.kind == of.kind)
            .is_none_or(|one| one.preview)
    };
    match now.room.as_ref().filter(|_| now.mine() == Some(&room.code)) {
        Some(inside) => inside
            .streams
            .iter()
            .map(Which::from)
            .map(|of| (of.clone(), may(&of)))
            .collect(),
        None => named(room)
            .map(|(one, _)| (Which::new(&one.code, one.kind), one.preview))
            .collect(),
    }
}

/// The same of a room I'm not in. An API that doesn't say it leaves both empty, and the card says only how many.
fn outside(room: &MyRoom, now: &Now, pictures: &Pictures) -> (Vec<RoomFace>, Vec<RoomStream>) {
    let here = room
        .here
        .iter()
        .map(|one| (&*one.code, &*one.name, one.picture.as_ref()));
    let streams = named(room).map(|(share, one)| {
        let who = (&*one.code, &*one.name, one.picture.as_ref());
        stream(&room.code, who, share.kind, pictures)
    });
    (me_first(here, now, pictures), streams.collect())
}

/// What's live in it, and whose each is: without that there's nothing to show.
fn named(room: &MyRoom) -> impl Iterator<Item = (&Share, &Face)> {
    let whose = |share| Some((share, face_of(room, share)?));
    room.streams.iter().filter_map(whose)
}

/// Whose stream it is.
fn face_of<'a>(room: &'a MyRoom, share: &Share) -> Option<&'a Face> {
    room.here.iter().find(|face| face.code == share.code)
}

/// A room's faces and streams stay in the lists its card already has, changed only where they're different: a new list
/// would make them all again, and nothing in them could move.
fn keep_lists(old: &VecModel<RailRoom>, rows: &mut [RailRoom], still: bool) {
    for row in rows {
        let Some(was) = old.iter().find(|was| was.code == row.code) else {
            continue;
        };
        if was.faces.as_any().is::<VecModel<RoomFace>>() {
            let faces = and_who_leaves(&was.faces, row.faces.iter().collect(), still);
            arrange(made_here(&was.faces), faces, |face| &face.code);
            row.faces = was.faces;
        }
        if was.streams.as_any().is::<VecModel<RoomStream>>() && was.streams != row.streams {
            arrange(made_here(&was.streams), row.streams.iter().collect(), |stream| {
                &stream.of
            });
            row.streams = was.streams;
        }
    }
}

/// Whether two rows show the same: two lists with the same in them aren't equal to Slint.
fn same(one: &RailRoom, other: &RailRoom) -> bool {
    let lists_apart = RailRoom {
        faces: other.faces.clone(),
        streams: other.streams.clone(),
        moved: other.moved,
        ..one.clone()
    };
    lists_apart == *other
        && one.faces.iter().eq(other.faces.iter())
        && one.streams.iter().eq(other.streams.iter())
}

#[cfg(test)]
pub(crate) mod drawn;

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::Showing;
    use i_slint_backend_testing::{
        ElementHandle, MotionPreference, mock_elapsed_time, set_motion_preference,
    };
    use std::cell::Cell;
    use xove_core::now::Seat;

    pub fn room(code: &str) -> MyRoom {
        MyRoom {
            code: code.into(),
            name: code.into(),
            picture: None,
            description: None,
            role: Role::Member,
            favorite: false,
            asking: false,
            people: 0,
            live: false,
            here: vec![],
            streams: vec![],
            version: 0,
            asks: 0,
            voice: Default::default(),
            time_out: None,
            restriction: None,
            admin: false,
        }
    }

    fn codes(model: &VecModel<RailRoom>) -> Vec<String> {
        model.iter().map(|room| room.code.into()).collect()
    }

    pub fn window() -> AppWindow {
        i_slint_backend_testing::init_no_event_loop();
        set_motion_preference(MotionPreference::Reduced);
        let window = AppWindow::new().unwrap();
        window.set_showing(Showing::App);
        window.show().unwrap();
        window
    }

    #[test]
    fn im_on_my_way_back_until_im_in_or_want_another_room() {
        let wants = |room: Option<&str>| Now {
            wants: room.map(Into::into),
            ..Now::default()
        };
        let seated = Now {
            at: Some("SOFA".into()),
            seat: Seat::In,
            ..wants(Some("SOFA"))
        };
        let gone = Now {
            link: Link::SignedOut,
            ..wants(Some("SOFA"))
        };
        for last in [seated, wants(Some("GAMES")), wants(None), gone] {
            let (tell, mut news) = watch::channel(Now::default());
            let mut way = std::pin::pin!(on_my_way(&mut news, "SOFA"));
            let mut is_over = || {
                let mut nobody = std::task::Context::from_waker(std::task::Waker::noop());
                way.as_mut().poll(&mut nobody).is_ready()
            };
            assert!(!is_over(), "nothing was asked yet");
            tell.send_replace(wants(Some("SOFA")));
            assert!(!is_over(), "not in yet");
            tell.send_replace(last);
            assert!(is_over());
        }
    }

    #[test]
    fn someone_new_goes_to_the_room_of_their_invite_after_their_profile() {
        let at = |set_up, link| Now {
            link,
            me: serde_json::from_value(serde_json::json!({
                "code": "HUGO", "name": "Hugo", "picture": null, "status": "MEMBER", "setUp": set_up,
            }))
            .unwrap(),
            loaded: true,
            rooms: vec![room("SOFA")],
            ..Now::default()
        };
        // After a crash, once what's mine is known.
        assert_eq!(goes_back(&at(false, Link::Connecting), "SOFA"), None);
        assert_eq!(goes_back(&at(false, Link::Live), "SOFA"), Some(true));
        assert_eq!(goes_back(&at(false, Link::Live), "GONE"), Some(false));
        assert_eq!(goes_back(&at(false, Link::SignedOut), "SOFA"), Some(false));
        let opens = |steps: &[(bool, Link)]| {
            let mut setting_up = false;
            let mut opened = vec![];
            for (set_up, link) in steps {
                let now = at(*set_up, *link);
                opened.extend(first_room(&mut setting_up, &now).map(|room| room.code.clone()));
            }
            opened
        };
        assert_eq!(
            opens(&[(true, Link::Live), (false, Link::Live), (false, Link::Live)]),
            ["SOFA"]
        );
        let cut = [(true, Link::Live), (false, Link::Cut), (false, Link::Live)];
        assert_eq!(opens(&cut), ["SOFA"], "it waits for the connection");
        assert!(opens(&[(false, Link::Live)]).is_empty(), "not new here");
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
    pub fn show(window: &AppWindow, model: &VecModel<RailRoom>, now: &Now, pictures: &Pictures) {
        show_with(window, model, now, pictures, |rows| rows);
    }

    #[test]
    fn the_bar_knows_the_room_im_in_whatever_page_shows_and_leaves_that_one() {
        let window = window();
        let model = VecModel::default();
        let now = Now {
            rooms: vec![
                MyRoom {
                    role: Role::Owner,
                    ..room("SOFA")
                },
                room("RACE"),
            ],
            wants: Some("SOFA".into()),
            at: Some("SOFA".into()),
            seat: Seat::In,
            ..Now::default()
        };
        window.set_open("RACE".into());
        show(&window, &model, &now, &Pictures::default());
        assert_eq!(window.get_mine().code, "SOFA");
        assert!(window.get_mine_may_invite() && window.get_mine_may_settings());
        assert!(!window.get_may_settings(), "the one that shows isn't mine");

        let work = tokio::runtime::Runtime::new().unwrap();
        let (api, _) = crate::made_up::api(|_| crate::made_up::Answer::no(404));
        let (core, following) = xove_core::live::start(api);
        work.spawn(following);
        leaves_mine(&window, core.clone());
        let mut news = core.now();
        let mut wants = |room: Option<&str>| {
            let there = news.wait_for(|now| now.wants.as_deref() == room);
            work.block_on(async {
                tokio::time::timeout(Duration::from_secs(10), there)
                    .await
                    .unwrap()
                    .unwrap();
            });
        };
        core.enter("SOFA".into());
        wants(Some("SOFA"));
        window.invoke_exit_mine();
        wants(None);

        show(
            &window,
            &model,
            &Now {
                at: None,
                wants: None,
                seat: Seat::Out,
                ..now
            },
            &Pictures::default(),
        );
        assert_eq!(window.get_mine().code, "");
        assert!(!window.get_mine_may_invite() && !window.get_mine_may_settings());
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
    fn back_to_the_small_pictures_room_the_wave_starts_from_it_and_goes_before_the_stream() {
        let window = window();
        window.set_in_room("ONE".into());
        let pressed = Pressed::get(&window);
        pressed.set_x(30.0);
        pressed.set_y(90.0);
        assert_eq!(starts_at(&window, "ONE"), ([30.0, 90.0], false), "nothing is out");
        Pip::get(&window).set_on(true);
        let at = window.get_pip_at();
        let middle = [at.x + at.width / 2.0, at.y + at.height / 2.0];
        assert_eq!(starts_at(&window, "ONE"), (middle, true));
        assert_eq!(starts_at(&window, "TWO"), ([30.0, 90.0], false), "it stays small");
        // Over the other programs it's the same, but only on its way back.
        Pip::get(&window).set_on(false);
        assert_eq!(starts_at(&window, "ONE"), ([30.0, 90.0], false), "it stays out");
        let (x, y, width, height) = (1400.0, 700.0, 400.0, 200.0);
        Pip::get(&window).set_back_from(crate::TileAt { x, y, width, height });
        assert_eq!(starts_at(&window, "ONE"), ([1600.0, 800.0], true));
        assert_eq!(starts_at(&window, ""), ([30.0, 90.0], false));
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

    /// A room with these people in it, the first one with their screen live.
    fn with_people(code: &str, people: &[&str]) -> MyRoom {
        let face = |code: &&str| Face {
            code: (*code).into(),
            name: (*code).into(),
            picture: Some(format!("/{code}")),
        };
        let share = |code: &&str| Share {
            code: (*code).into(),
            kind: Kind::Screen,
            preview: true,
        };
        MyRoom {
            description: Some("Anything, any night".into()),
            people: people.len() as u32,
            live: !people.is_empty(),
            here: people.iter().map(face).collect(),
            streams: people.iter().take(1).map(share).collect(),
            ..room(code)
        }
    }

    #[test]
    fn home_shows_who_is_in_a_room_im_not_in_what_is_live_and_what_its_for() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![with_people("ONE", &["BIA", "LEO"]), room("TWO")],
            ..Now::default()
        };
        // Of someone who isn't there, as never comes: no stream without a name.
        now.rooms[0].streams.push(Share {
            code: "GONE".into(),
            kind: Kind::Camera,
            preview: true,
        });
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        let row = model.row_data(0).unwrap();
        let names: Vec<_> = row.faces.iter().map(|face| face.name.to_string()).collect();
        assert_eq!(names, ["BIA", "LEO"]);
        let streams: Vec<_> = row.streams.iter().map(|one| (one.name, one.camera)).collect();
        assert_eq!(streams, [("BIA".into(), false)]);
        assert_eq!(row.about, "Anything, any night");
        assert_eq!(model.row_data(1).unwrap().about, "");

        // Who comes and what starts go into the same lists, so the others can make room for them.
        now.rooms[0] = with_people("ONE", &["BIA", "LEO", "ANA"]);
        let camera = Kind::Camera;
        now.rooms[0].streams.push(Share {
            code: "BIA".into(),
            kind: camera,
            preview: true,
        });
        show(&window, &model, &now, &none);
        let after = model.row_data(0).unwrap();
        assert!(
            after.faces == row.faces && after.streams == row.streams,
            "the same lists"
        );
        assert_eq!((row.faces.row_count(), row.streams.row_count()), (3, 2));
    }

    #[test]
    fn only_the_faces_a_card_shows_are_read_and_whose_streams_they_are() {
        let mut room = with_people("ONE", &["A", "B", "C", "D", "E", "F", "G"]);
        room.streams[0].code = "G".into();
        let now = Now {
            rooms: vec![room],
            ..Now::default()
        };
        assert_eq!(
            shown(&now).collect::<Vec<_>>(),
            ["/A", "/B", "/C", "/D", "/E", "/G"]
        );
    }

    #[test]
    fn who_goes_out_of_a_room_leaves_its_card_little_by_little() {
        let window = window();
        Scene::get(&window).set_still(false);
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![with_people("ONE", &["A", "B", "C", "D", "E", "F"])],
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        let faces = || -> Vec<(String, bool)> {
            let faces = model.row_data(0).unwrap().faces;
            faces.iter().map(|face| (face.code.into(), face.leaves)).collect()
        };
        assert_eq!(faces().len(), FACES);
        now.rooms[0].here.remove(1);
        show(&window, &model, &now, &none);
        assert!(faces().contains(&("B".into(), true)));
        mock_elapsed_time(Duration::from_millis(200));
        let codes: Vec<_> = faces().into_iter().map(|(code, _)| code).collect();
        assert_eq!(codes, ["A", "C", "D", "E", "F"], "and the next one is seen");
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
        forget_gone(&window, &trail, &now);
        settle();
        assert_eq!(
            (window.get_open(), can()),
            ("".into(), (false, true)),
            "TWO is still ahead"
        );
    }

    #[test]
    fn back_and_forward_go_through_a_rooms_settings_and_ask_about_what_isnt_saved() {
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mine = MyRoom {
            role: Role::Owner,
            ..room("ONE")
        };
        let mut now = Now {
            rooms: vec![mine, room("TWO")],
            ..Now::default()
        };
        let none = Pictures::default();
        show(&window, &model, &now, &none);
        let (_tell, news) = watch::channel(now.clone());
        let trail = arrows(&window, news);
        let (opens, known) = (window.as_weak(), now.clone());
        window.on_choose_room(move |code| {
            open(&opens.unwrap(), &code, &known);
        });
        let settle = || (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
        let settings = RoomSettings::get(&window);
        let shown = || (window.get_open().to_string(), settings.get_page());
        let can = || (window.get_can_go_back(), window.get_can_go_forward());
        for (code, page) in [
            ("ONE", SettingsPage::None),
            ("ONE", SettingsPage::General),
            ("TWO", SettingsPage::None),
        ] {
            window.invoke_go(code.into(), page);
            settle();
        }
        window.invoke_back();
        settle();
        assert_eq!(shown(), ("ONE".into(), SettingsPage::General));

        // The dialog comes after the page, which has a Cancel too.
        let answer = |name: &str| {
            let last = ElementHandle::find_by_accessible_label(&window, name).last();
            last.expect(name).invoke_accessible_default_action();
        };
        // Nothing moves until it's answered, not even where I am between the two.
        settings.set_name("Films".into());
        settings.set_saved_name("ONE".into());
        for forward in [true, false] {
            window.invoke_mouse_goes(forward);
            settle();
            assert_eq!((shown().1, can()), (SettingsPage::General, (true, true)));
            answer("Cancel");
            settle();
        }
        window.invoke_mouse_goes(false);
        settle();
        answer("Leave");
        settle();
        assert_eq!(
            (shown(), can()),
            (("ONE".into(), SettingsPage::None), (true, true))
        );

        // The settings of a room that's no longer mine aren't somewhere to go.
        now.rooms[0].role = Role::Member;
        show(&window, &model, &now, &none);
        forget_gone(&window, &trail, &now);
        window.invoke_forward();
        settle();
        assert_eq!(shown(), ("TWO".into(), SettingsPage::None));
    }

    #[test]
    fn the_rooms_menu_offers_what_my_role_allows() {
        for (role, there, not) in [
            (
                Role::Owner,
                vec!["Invite people", "Room settings", "Add to favorites"],
                vec!["Remove from my rooms"],
            ),
            (
                Role::Moderator,
                vec![
                    "Invite people",
                    "Room settings",
                    "Add to favorites",
                    "Remove from my rooms",
                ],
                vec![],
            ),
            (
                Role::Member,
                vec!["Add to favorites", "Remove from my rooms"],
                vec!["Invite people", "Room settings"],
            ),
        ] {
            let role_name = role.name();
            std::thread::spawn(move || {
                let window = window();
                window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
                let model = Rc::new(VecModel::default());
                window.set_rooms(ModelRc::from(model.clone()));
                let now = Now {
                    rooms: vec![MyRoom { role, ..room("ONE") }],
                    ..Now::default()
                };
                show(&window, &model, &now, &Pictures::default());
                open(&window, "ONE", &now);
                let settle = || (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
                settle();
                press(&window, "ONE, room menu");
                settle();
                let says = |name: &str| {
                    ElementHandle::find_by_accessible_label(&window, name)
                        .next()
                        .is_some()
                };
                for name in there {
                    assert!(says(name), "{role_name}: {name}");
                }
                for name in not {
                    assert!(!says(name), "{role_name}: {name}");
                }
            })
            .join()
            .unwrap();
        }
    }

    #[test]
    fn making_a_room_keeps_its_dialog_until_the_answer() {
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        let new = NewRoom::get(&window);
        let asked = Rc::new(std::cell::Cell::new(0));
        let count = asked.clone();
        new.on_create(move || count.set(count.get() + 1));
        let settle = || (0..10).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
        let escape = || {
            let text = slint::platform::Key::Escape.into();
            window
                .window()
                .dispatch_event(slint::platform::WindowEvent::KeyPressed { text });
            settle();
        };
        const OPEN: &str = "You are its owner. Only the people you invite can enter.";
        let there = || {
            ElementHandle::find_by_accessible_label(&window, OPEN)
                .next()
                .is_some()
        };
        window.invoke_ask_for_room();
        settle();
        assert!(there());
        press(&window, "Create");
        assert_eq!(asked.get(), 0, "it has no name yet");
        new.set_name("Movies".into());
        settle();
        press(&window, "Create");
        new.set_busy(true);
        settle();
        press(&window, "Creating");
        escape();
        assert!(there(), "it waits for the answer");
        assert_eq!(asked.get(), 1);
        new.set_busy(false);
        window.invoke_close_create();
        settle();
        assert!(!there());
        window.invoke_ask_for_room();
        settle();
        assert_eq!(new.get_name(), "", "nothing of the last one");
        escape();
        assert!(!there());
    }

    #[test]
    fn a_seat_thats_offered_isnt_mine_yet() {
        let window = window();
        let model = Rc::new(VecModel::default());
        window.set_rooms(ModelRc::from(model.clone()));
        let mut now = Now {
            rooms: vec![room("ONE")],
            wants: Some("ONE".into()),
            at: Some("ONE".into()),
            seat: Seat::Offered { seconds: 60 },
            ..Now::default()
        };
        show(&window, &model, &now, &Pictures::default());
        assert!(!window.get_seated());
        now.seat = Seat::In;
        show(&window, &model, &now, &Pictures::default());
        assert!(window.get_seated());
        // While I go into another one, only a room I was in here is still marked. In this one another Xovê of mine is.
        now.wants = Some("TWO".into());
        for (before, seated) in [(None, false), (Some("ONE".into()), true)] {
            now.before = before;
            show(&window, &model, &now, &Pictures::default());
            assert_eq!(window.get_seated(), seated);
            assert_eq!(window.get_in_room(), if seated { "ONE" } else { "TWO" });
        }
    }

    pub fn press(window: &AppWindow, name: &str) {
        let mut found = ElementHandle::find_by_accessible_label(window, name);
        found.next().expect(name).invoke_accessible_default_action();
    }

    #[test]
    fn a_question_shows_the_picture_of_what_it_is_about() {
        use i_slint_backend_testing::ElementQuery;
        let window = window();
        window.window().set_size(slint::LogicalSize::new(1920.0, 1080.0));
        let settle = || (0..6).for_each(|_| mock_elapsed_time(Duration::from_millis(200)));
        let shows_a_picture = |menu: &str, row: &str, question: &str| {
            for name in [menu, row].iter().filter(|name| !name.is_empty()) {
                press(&window, name);
                settle();
            }
            let asked = ElementHandle::find_by_accessible_label(&window, question).next();
            assert!(asked.is_some(), "{question}");
            let tile = ElementQuery::from_root(&window)
                .match_inherits("Dialog")
                .match_descendants()
                .match_inherits("Initials")
                .find_first()
                .expect(question);
            let has = tile
                .query_descendants()
                .match_inherits("Image")
                .find_first()
                .is_some();
            let text = SharedString::from(slint::platform::Key::Escape);
            window
                .window()
                .dispatch_event(slint::platform::WindowEvent::KeyPressed { text });
            settle();
            has
        };
        for with in [true, false] {
            let picture = if with {
                Image::from_rgba8_premultiplied(xove_design::Picture::new(4, 4))
            } else {
                Image::default()
            };
            window.set_open("ONE".into());
            window.set_open_room(RailRoom {
                code: "ONE".into(),
                name: "Sofá".into(),
                letters: "So".into(),
                picture: picture.clone(),
                ..Default::default()
            });
            window.set_may_settings(false);
            let settings = RoomSettings::get(&window);
            settings.set_page(SettingsPage::None);
            settle();
            assert_eq!(
                shows_a_picture(
                    "Sofá, room menu",
                    "Remove from my rooms",
                    "Remove Sofá from my rooms?"
                ),
                with
            );
            window.set_may_settings(true);
            settings.set_page(SettingsPage::General);
            settle();
            assert_eq!(shows_a_picture("", "Delete the room", "Delete Sofá?"), with);
            settings.set_members(ModelRc::new(VecModel::from(vec![crate::Member {
                code: "RAFA".into(),
                name: "Rafa".into(),
                initials: "R".into(),
                picture,
                ..Default::default()
            }])));
            settings.set_page(SettingsPage::Members);
            settle();
            assert_eq!(shows_a_picture("", "Remove Rafa", "Remove Rafa from Sofá?"), with);
            assert_eq!(
                shows_a_picture(
                    "Rafa's role: Member",
                    "Transfer ownership",
                    "Transfer Sofá to Rafa?"
                ),
                with
            );
        }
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
            let card = i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Open ONE")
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
        // The time in which a second click counts for nothing starts once the page is there.
        (0..12).for_each(|_| mock_elapsed_time(Duration::from_millis(50)));
        press();
        assert_eq!(chosen.get(), 2, "it's back");
    }
}
