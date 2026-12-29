//! The room I'm in: who is there, what they share, and what of it I see and hear. What it decides is in the core's
//! `view`, `hearing`, `quality` and `people`; here it goes to the window, to the video server and to the API.
use crate::{
    App, AppWindow, BigStream, Moving, RoomPerson, RoomSettings, RoomStand, Scene, SettingsPage, SmallStream,
    TileAt, Watching,
    person::{initials, tag},
    pictures::Pictures,
    rows::arrange_by,
    streams::{New, Screen, Seen, Shown, Spot, Wanted},
};
use slint::{ComponentHandle, Global, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::Api,
    hearing::{Hearing, Part, Sound},
    live::Core,
    now::{Link, Now, Seat},
    people::{People, Row, live_until_now, watching},
    quality::Quality,
    room::{Code, Kind, Room, Stream},
    status::{Video, video_line},
    tiles::Tiles,
    view::{View, Which},
};

/// The seat is held this long, unless the API says it's longer.
const HELD: u32 = 60;
/// A window that's being resized asks for its videos at the new size once, when it stops.
const RESIZED: Duration = Duration::from_millis(150);
/// A little longer than each takes.
const GLIDES: Duration = Duration::from_millis(420);
const LEAVES: Duration = Duration::from_millis(230);
/// The lines hardly move: this often is enough.
const LINES: Duration = Duration::from_millis(33);
const SECOND: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct Inside(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    screen: Screen,
    wants: watch::Sender<Wanted>,
    tell: mpsc::UnboundedSender<(Code, Option<Which>)>,
    models: Models,
    state: RefCell<State>,
    /// Faces and names, for what changes without news.
    pictures: RefCell<Pictures>,
    resized: Timer,
    glides: Timer,
    leaves: Timer,
    ticks: Timer,
    /// The lines behind an empty stage: how big they are, and since when they move.
    quiet: Cell<[u32; 2]>,
    lines: Timer,
    since: Instant,
}

#[derive(Default)]
struct Models {
    live: Rc<VecModel<RoomPerson>>,
    others: Rc<VecModel<RoomPerson>>,
    big: Rc<VecModel<BigStream>>,
    big_moving: Rc<VecModel<Moving>>,
    small: Rc<VecModel<SmallStream>>,
    small_moving: Rc<VecModel<Moving>>,
}

/// The places of the streams, in the screen's points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Places {
    big: [u32; 2],
    small: [u32; 2],
    corner: [u32; 2],
}

#[derive(Default)]
struct State {
    now: Now,
    /// The room all of this is about.
    room: Option<Code>,
    view: View,
    hearing: Hearing,
    quality: Quality,
    places: Places,
    next_places: Places,
    /// What the API was told, and on which connection.
    told: Option<(Code, Option<Which>)>,
    /// When the seat that's held for me is gone.
    held: Option<Instant>,
}

/// "BIA screen", as the window has it.
fn id(which: &Which) -> SharedString {
    format!("{} {}", which.code, which.kind.word()).into()
}

fn which(id: &str) -> Option<Which> {
    let (code, kind) = id.split_once(' ')?;
    let kind = [Kind::Screen, Kind::Camera]
        .into_iter()
        .find(|one| one.word() == kind)?;
    Some(Which::new(code, kind))
}

pub fn connect(
    window: &AppWindow,
    work: &Handle,
    api: &Api,
    core: &Core,
    screen: &Screen,
    wants: watch::Sender<Wanted>,
) -> Inside {
    let (tell, told) = mpsc::unbounded_channel();
    work.spawn(say_what_i_watch(api.clone(), told));
    let this = Inside(Rc::new(Inner {
        window: window.as_weak(),
        screen: screen.clone(),
        wants,
        tell,
        models: Models::default(),
        state: RefCell::default(),
        pictures: RefCell::default(),
        resized: Timer::default(),
        glides: Timer::default(),
        leaves: Timer::default(),
        ticks: Timer::default(),
        quiet: Cell::default(),
        lines: Timer::default(),
        since: Instant::now(),
    }));
    this.fill(window);
    this.listen(window, core);
    let (shown, again) = (this.clone(), window.as_weak());
    screen.on_show(
        move |spot, new| shown.picture(spot, new),
        move || {
            if let Some(window) = again.upgrade() {
                window.window().request_redraw();
            }
        },
    );
    this
}

/// One at a time, in their order: of several that wait, only the last one counts.
async fn say_what_i_watch(api: Api, mut told: mpsc::UnboundedReceiver<(Code, Option<Which>)>) {
    while let Some(mut now) = told.recv().await {
        while let Ok(newer) = told.try_recv() {
            now = newer;
        }
        let (room, what) = now;
        // Refused only when I'm not in it any more, and unreachable it's said again when the connection is back.
        let _ = api.watching(&room, what.as_ref()).await;
    }
}

/// Why the video isn't there, over the stage. Nothing while it is.
pub fn say_video(window: &AppWindow, video: &Video) {
    let says = match video {
        Video::NotReached(_) | Video::TakenOver => video_line(video),
        _ => String::new(),
    };
    Watching::get(window).set_problem(says.into());
}

impl Inside {
    fn fill(&self, window: &AppWindow) {
        let (watching, models) = (Watching::get(window), &self.0.models);
        watching.set_live(ModelRc::from(models.live.clone()));
        watching.set_others(ModelRc::from(models.others.clone()));
        watching.set_big(ModelRc::from(models.big.clone()));
        watching.set_big_moving(ModelRc::from(models.big_moving.clone()));
        watching.set_small(ModelRc::from(models.small.clone()));
        watching.set_small_moving(ModelRc::from(models.small_moving.clone()));
        watching.on_tile(|count, place, width, height, gap| {
            let count = usize::try_from(count).unwrap_or(0);
            let tiles = Tiles::new(count, [width, height], gap);
            let [x, y] = tiles.place(usize::try_from(place).unwrap_or(0).min(count.saturating_sub(1)));
            let [width, height] = tiles.tile;
            TileAt { x, y, width, height }
        });
    }

    /// `then` changes what I see or hear, and the window follows.
    fn when<A>(&self, then: impl Fn(&mut State, A) + 'static) -> impl Fn(A) + 'static {
        let this = self.clone();
        move |with| {
            then(&mut this.0.state.borrow_mut(), with);
            this.follow();
        }
    }

    fn listen(&self, window: &AppWindow, core: &Core) {
        let watching = Watching::get(window);
        let pick = self.when(|state, id: SharedString| {
            // Someone by their name: their screen, or what they have.
            let wanted = which(&id).map(|which| {
                let live = state.now.room.iter().flat_map(|room| &room.streams);
                let has = live.clone().any(|stream| Which::from(stream) == which);
                if has { which } else { which.other() }
            });
            if let Some(which) = wanted {
                state.view.pick(which);
            }
        });
        watching.on_pick(pick);
        let add = self.when(|state, id: SharedString| {
            if let Some(which) = which(&id) {
                state.view.add(which);
            }
        });
        watching.on_add(add);
        let out = self.when(|state, id: SharedString| {
            if let Some(which) = which(&id) {
                state.view.take_out(&which);
            }
        });
        watching.on_take_out(out);
        let all = self.when(|state, many| {
            let streams = state.now.room.as_ref().map(|room| room.streams.clone());
            if many {
                state.view.show_all(&streams.unwrap_or_default());
            } else {
                state.view.show_one();
            }
        });
        watching.on_show_all(all);
        let hide = self.when(|state, ()| state.view.hide_corner());
        watching.on_hide_corner(move || hide(()));
        let sound = self.when(|state, (id, on): (SharedString, bool)| {
            for sound in state.sounds_of(&id) {
                state.hearing.set_muted(sound, !on);
            }
        });
        watching.on_set_sound(move |id, on| sound((id, on)));
        let volume = self.when(|state, (id, volume): (SharedString, f32)| {
            for sound in state.sounds_of(&id) {
                state.hearing.set_volume(sound, volume);
            }
        });
        watching.on_set_volume(move |id, loud| volume((id, loud)));
        let person = self.when(|state, (code, volume): (SharedString, f32)| {
            for part in [Part::Screen, Part::Voice] {
                state.hearing.set_volume(Sound::new(&code, part), volume);
            }
        });
        watching.on_set_person_volume(move |code, loud| person((code, loud)));
        let person = self.when(|state, (code, on): (SharedString, bool)| {
            for part in [Part::Screen, Part::Voice] {
                state.hearing.set_muted(Sound::new(&code, part), !on);
            }
        });
        watching.on_set_person_sound(move |code, on| person((code, on)));
        // Asked while the window draws: nothing here changes anything.
        let of = |this: &Self, code: &str| {
            let state = this.0.state.try_borrow().ok()?;
            // Someone who shares nothing is silent for that, and not because I chose it.
            let shares = state.streams().iter().any(|stream| stream.code == code);
            let heard = if shares { state.heard() } else { Some(code) };
            Some(state.hearing.of(&Sound::new(code, Part::Voice), heard))
        };
        let this = self.clone();
        watching.on_person_volume(move |code, _| of(&this, &code).map_or(1.0, |heard| heard.volume));
        let this = self.clone();
        watching.on_person_sound(move |code, _| of(&this, &code).is_some_and(|heard| !heard.muted));
        let quality = self.when(|state, quality: SharedString| {
            state.quality = match quality.as_str() {
                "1080" => Quality::P1080,
                "720" => Quality::P720,
                _ => Quality::Auto,
            };
        });
        watching.on_set_quality(quality);

        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_set_glow(move |glow| {
            let Some(window) = shown.upgrade() else { return };
            let watching = Watching::get(&window);
            watching.set_glow(glow);
            watching.invoke_kept();
            this.follow();
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_set_folded(move |folded| {
            let Some(window) = shown.upgrade() else { return };
            this.glide(&window);
            let watching = Watching::get(&window);
            watching.set_folded(folded);
            watching.invoke_kept();
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_set_corner(move |right, low| {
            let Some(window) = shown.upgrade() else { return };
            this.glide(&window);
            let watching = Watching::get(&window);
            watching.set_corner_right(right);
            watching.set_corner_low(low);
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_sized(
            move |big_wide, big_tall, small_wide, small_tall, corner_wide, corner_tall| {
                let Some(window) = shown.upgrade() else { return };
                let scale = window.window().scale_factor();
                let points =
                    |wide: f32, tall: f32| [wide, tall].map(|side| (side * scale).round().max(0.0) as u32);
                this.resized(Places {
                    big: points(big_wide, big_tall),
                    small: points(small_wide, small_tall),
                    corner: points(corner_wide, corner_tall),
                });
            },
        );

        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_quiet_sized(move |width, height| {
            let Some(window) = shown.upgrade() else { return };
            let scale = window.window().scale_factor();
            this.0
                .quiet
                .set([width, height].map(|side| (side * scale).round().max(0.0) as u32));
            this.lines(&window);
        });
        let look = self.when(|_, ()| {});
        watching.on_look(move || look(()));
        let shown = window.as_weak();
        watching.on_enter(move || {
            if let Some(window) = shown.upgrade() {
                window.invoke_choose_room(window.get_open());
            }
        });
        let asks = core.clone();
        watching.on_accept(move || asks.accept());
        let asks = core.clone();
        watching.on_go_out(move || asks.go_out());
    }

    /// The lines move only while they're seen, in the window that's in use, and stand still when Windows shows no
    /// animations.
    fn lines(&self, window: &AppWindow) {
        let scene = Scene::get(window);
        let seen = {
            let watching = Watching::get(window);
            watching.get_stand() == RoomStand::Inside && !watching.get_any() && self.shows(window)
        };
        let size = seen.then(|| self.0.quiet.get());
        let after = if scene.get_still() {
            Duration::ZERO
        } else {
            self.0.since.elapsed()
        };
        let scale = window.window().scale_factor() * App::get(window).get_part();
        if let Some(lines) = self.0.screen.contours(size, scale, after) {
            Watching::get(window).set_quiet_lines(lines);
        }
        if size.is_none() {
            self.0.lines.stop();
            Watching::get(window).set_quiet_lines(slint::Image::default());
        } else if !self.0.lines.running() {
            let (this, shown) = (self.clone(), window.as_weak());
            self.0.lines.start(TimerMode::Repeated, LINES, move || {
                let Some(window) = shown.upgrade() else { return };
                let first = Watching::get(&window).get_quiet_lines().size().width == 0;
                if first || (Scene::get(&window).get_in_use() && !Scene::get(&window).get_still()) {
                    this.lines(&window);
                    window.window().request_redraw();
                }
            });
        }
    }

    /// The room's page is what's on the screen.
    fn shows(&self, window: &AppWindow) -> bool {
        self.0.state.try_borrow().is_ok_and(|state| state.shows(window))
    }

    /// The first size counts at once, and the others when the window stops changing.
    fn resized(&self, places: Places) {
        let first = {
            let mut state = self.0.state.borrow_mut();
            state.next_places = places;
            state.places == Places::default()
        };
        let this = self.clone();
        let take = move || {
            let changed = {
                let mut state = this.0.state.borrow_mut();
                let new = state.next_places;
                std::mem::replace(&mut state.places, new) != new
            };
            if changed {
                this.follow();
            }
        };
        let after = if first { Duration::ZERO } else { RESIZED };
        self.0.resized.start(TimerMode::SingleShot, after, take);
    }

    /// Everything goes to its new place, instead of being there at once.
    fn glide(&self, window: &AppWindow) {
        Watching::get(window).set_glides(true);
        let shown = window.as_weak();
        self.0.glides.start(TimerMode::SingleShot, GLIDES, move || {
            if let Some(window) = shown.upgrade() {
                Watching::get(&window).set_glides(false);
            }
        });
    }

    /// The news, with the faces there are.
    pub fn show(&self, window: &AppWindow, now: &Now, pictures: &Pictures) {
        {
            let mut state = self.0.state.borrow_mut();
            let room = now.seated_in().cloned();
            if state.room != room {
                // Another room: nothing of the last one stays, but how loud each person is.
                state.view = View::default();
                state.room = room;
                state.told = None;
            }
            if now.link != Link::Live {
                // It may not have heard, and forgets it when it starts again.
                state.told = None;
            }
            match now.seat {
                Seat::Offered { seconds } if state.now.seat != now.seat => {
                    state.held = Some(Instant::now() + Duration::from_secs(seconds.into()));
                    Watching::get(window).set_held_of(seconds.max(HELD) as i32);
                }
                Seat::Offered { .. } => {}
                _ => state.held = None,
            }
            state.now = now.clone();
        }
        *self.0.pictures.borrow_mut() = pictures.clone();
        self.follow();
    }

    /// Shows everything as it is now, and asks for it.
    pub fn follow(&self) {
        self.follow_all();
        if let Some(window) = self.0.window.upgrade() {
            self.lines(&window);
        }
    }

    fn follow_all(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        self.0.screen.keep_still(Scene::get(&window).get_still());
        let mut state = self.0.state.borrow_mut();
        let state = &mut *state;
        let streams = state.streams().to_vec();
        state.view = std::mem::take(&mut state.view).after(&streams);
        self.stand(&window, state);
        self.people(&window, state);
        self.streams(&window, state, &streams);
        self.ask(&window, state, &streams);
        self.tick_while_needed(state);
    }

    /// Where I stand with the room whose page is open.
    fn stand(&self, window: &AppWindow, state: &State) {
        let (watching, now) = (Watching::get(window), &state.now);
        let page = window.get_open();
        let about = now.at.as_deref() == Some(page.as_str());
        let stand = match now.seat {
            Seat::In if state.room.as_deref() == Some(page.as_str()) => RoomStand::Inside,
            Seat::Waiting { place } if about => {
                watching.set_queue(place as i32);
                RoomStand::Waiting
            }
            Seat::Offered { .. } if about => RoomStand::Offered,
            _ => RoomStand::Out,
        };
        watching.set_stand(stand);
        watching.set_refused(now.seat_problem.as_deref().unwrap_or_default().into());
        watching.set_trying(stand == RoomStand::Out && now.wants.as_deref() == Some(page.as_str()));
        if let Some(until) = state.held {
            let left = until
                .saturating_duration_since(Instant::now())
                .as_secs_f32()
                .ceil();
            watching.set_held(left as i32);
        }
    }

    fn people(&self, window: &AppWindow, state: &State) {
        let (watching, now) = (Watching::get(window), &state.now);
        let pictures = self.0.pictures.borrow();
        let row = |row: Row| RoomPerson {
            tag: tag(&row.code).into(),
            initials: initials(&row.name).into(),
            picture: pictures.get(row.picture.as_ref()),
            code: row.code.into(),
            name: row.name.into(),
            lines: lines(&row.lines),
        };
        let People { live, others, me } = People::of(now, state.view.big().first());
        let fill = |model: &VecModel<RoomPerson>, rows: Vec<Row>| {
            let rows = rows.into_iter().map(row).collect();
            arrange_by(model, rows, |person| &person.code, same_person);
        };
        watching.set_me_live(live.iter().any(|row| row.code == me.code));
        fill(&self.0.models.live, live);
        fill(&self.0.models.others, others);
        let me = row(me);
        if !same_person(&watching.get_me(), &me) {
            watching.set_me(me);
        }
        let room = now.room.as_ref();
        watching.set_here(room.map_or(0, |room| room.here.len()) as i32);
        let seats = room.and_then(|room| room.seats).map_or(0, |seats| seats.total);
        watching.set_seats(seats as i32);
    }

    fn streams(&self, window: &AppWindow, state: &State, streams: &[Stream]) {
        let watching = Watching::get(window);
        let big: Vec<_> = state
            .view
            .big()
            .iter()
            .filter_map(|which| found(streams, which))
            .collect();
        let small: Vec<_> = if streams.len() > 1 {
            state.view.previews(streams)
        } else {
            vec![]
        };
        let small: Vec<_> = small
            .iter()
            .filter_map(|theirs| Some((theirs, found(streams, theirs.first()?)?)))
            .map(|(theirs, stream)| self.small_row(state, theirs, stream))
            .collect();
        let models = &self.0.models;
        let changes = watching.get_many() != state.view.is_many()
            || watching.get_count() != big.len() as i32
            || (small.is_empty() != (models.small.row_count() == 0));
        // The first ones are there at once: nothing was there before to glide from.
        if changes && watching.get_any() {
            self.glide(window);
        }
        watching.set_many(state.view.is_many());
        watching.set_count(big.len() as i32);
        watching.set_any(!streams.is_empty());
        if streams.is_empty() {
            watching.set_filled(false);
        }
        self.big_rows(state, &big);
        side_by_side(&models.small, &models.small_moving, small);

        let corner = state.view.corner(streams);
        let name = corner.as_ref().map(id).unwrap_or_default();
        if watching.get_corner() != name {
            watching.set_corner_moving(Moving::default());
            watching.set_corner(name);
        }
        watching.set_corner_camera(corner.is_some_and(|which| which.kind == Kind::Camera));
        watching.set_quality(
            match state.quality {
                Quality::Auto => "auto",
                Quality::P1080 => "1080",
                Quality::P720 => "720",
            }
            .into(),
        );
        watching.set_sound_turn(watching.get_sound_turn().wrapping_add(1));
    }

    fn small_row(&self, state: &State, theirs: &[Which], stream: &Stream) -> SmallStream {
        let which = &theirs[0];
        SmallStream {
            id: id(which),
            behind: theirs.get(1).map(id).unwrap_or_default(),
            code: which.code.as_str().into(),
            name: stream.name.as_str().into(),
            initials: initials(&stream.name).into(),
            face: self.0.pictures.borrow().get(stream.picture.as_ref()),
            camera: which.kind == Kind::Camera,
            on_stage: !state.view.is_many() && state.view.big().first() == Some(which),
            sound: state.hears(which),
        }
    }

    /// One that isn't big any more fades where it is, and then goes. The others take their new places.
    fn big_rows(&self, state: &State, big: &[&Stream]) {
        let Models {
            big: rows,
            big_moving,
            ..
        } = &self.0.models;
        let mut leaving = false;
        for (at, row) in rows.iter().enumerate() {
            if !row.leaves && big.iter().all(|stream| id(&Which::from(*stream)) != row.id) {
                rows.set_row_data(at, BigStream { leaves: true, ..row });
            }
            leaving |= rows.row_data(at).is_some_and(|row| row.leaves);
        }
        for (place, stream) in big.iter().enumerate() {
            let row = self.big_row(state, stream, place);
            match rows.iter().position(|one| one.id == row.id) {
                Some(at) => {
                    if rows.row_data(at).as_ref() != Some(&row) {
                        rows.set_row_data(at, row);
                    }
                }
                None => {
                    big_moving.push(Moving::default());
                    rows.push(row);
                }
            }
        }
        if leaving && !self.0.leaves.running() {
            let this = self.clone();
            self.0.leaves.start(TimerMode::SingleShot, LEAVES, move || {
                let Models { big, big_moving, .. } = &this.0.models;
                for at in (0..big.row_count()).rev() {
                    if big.row_data(at).is_some_and(|row| row.leaves) {
                        big.remove(at);
                        big_moving.remove(at);
                    }
                }
            });
        }
    }

    fn big_row(&self, state: &State, stream: &Stream, place: usize) -> BigStream {
        let which = Which::from(stream);
        let sound = state.sounds_of(&id(&which)).remove(0);
        let mine = place == 0;
        let my_code = state.my_code();
        let watching = state
            .now
            .room
            .as_ref()
            .map_or(0, |room: &Room| watching(room, &which, my_code, mine));
        BigStream {
            id: id(&which),
            code: stream.code.as_str().into(),
            name: stream.name.as_str().into(),
            initials: initials(&stream.name).into(),
            face: self.0.pictures.borrow().get(stream.picture.as_ref()),
            camera: stream.kind == Kind::Camera,
            place: place as i32,
            leaves: false,
            sound: state.hears(&which),
            volume: state.hearing.of(&sound, state.heard()).volume,
            live_for: live_until_now(stream.since).into(),
            watching: watching as i32,
        }
    }

    /// What's asked of the video server, of the screen, and said to the API.
    fn ask(&self, window: &AppWindow, state: &mut State, streams: &[Stream]) {
        let shown = state.shows(window);
        let lit = Watching::get(window).get_glow();
        let mut seen = Vec::new();
        let mut spots = Vec::new();
        if shown {
            let places = state.places;
            let mut add = |which: Which, big: bool, room: [u32; 2], lit: bool| {
                let spot = Spot {
                    which: which.clone(),
                    big,
                };
                // The one in the corner is asked for at that size already.
                if spots.iter().any(|(one, _)| *one == spot) {
                    return;
                }
                spots.push((spot, Shown { room, lit }));
                seen.push(Seen {
                    which,
                    big,
                    shown: room,
                    quality: state.quality,
                });
            };
            for which in state.view.big() {
                add(which.clone(), true, places.big, lit);
            }
            if let Some(corner) = state.view.corner(streams) {
                add(corner, false, places.corner, false);
            }
            if streams.len() > 1 {
                for theirs in state.view.previews(streams) {
                    add(theirs[0].clone(), false, places.small, false);
                }
            }
        }
        self.0.screen.wants(&spots);
        let mut people: Vec<&str> = streams.iter().map(|stream| stream.code.as_str()).collect();
        people.sort_unstable();
        people.dedup();
        let sounds = people
            .into_iter()
            .filter(|code| *code != state.my_code())
            .flat_map(|code| [Part::Screen, Part::Voice].map(|part| Sound::new(code, part)));
        let heard = sounds
            .filter(|sound| state.hearing.needs(sound, state.heard()))
            .map(|sound| {
                let loud = state.hearing.plays(&sound, state.heard());
                (sound, loud)
            })
            .collect();
        let wanted = Wanted { seen, heard };
        self.0.wants.send_if_modified(|last| {
            let changed = *last != wanted;
            if changed {
                *last = wanted;
            }
            changed
        });
        if let Some(room) = state.room.clone().filter(|_| state.now.link == Link::Live) {
            let watch = (room, state.view.big().first().cloned());
            if state.told.as_ref() != Some(&watch) {
                state.told = Some(watch.clone());
                let _ = self.0.tell.send(watch);
            }
        }
    }

    /// The time it has been live, the seconds a seat is held, and a window that comes back from the taskbar.
    fn tick_while_needed(&self, state: &State) {
        let needed = !state.streams().is_empty() || state.held.is_some();
        if !needed {
            self.0.ticks.stop();
        } else if !self.0.ticks.running() {
            let this = self.clone();
            self.0
                .ticks
                .start(TimerMode::Repeated, SECOND, move || this.tick());
        }
    }

    fn tick(&self) {
        self.follow();
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let state = self.0.state.borrow();
        let first = state.view.big().first();
        let size = first.and_then(|which| self.0.screen.size(which));
        let now = size.map_or(String::new(), |[wide, tall]| format!("{}p", wide.min(tall)));
        Watching::get(&window).set_quality_now(now.into());
    }

    /// A new picture of one of them.
    fn picture(&self, spot: &Spot, new: New) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let (name, models) = (id(&spot.which), &self.0.models);
        let shape = new.size[0] as f32 / new.size[1].max(1) as f32;
        let moved = |last: Moving| Moving {
            picture: new.picture.clone(),
            light: new.light.clone().unwrap_or(last.light),
            shape,
        };
        if spot.big {
            if let Some(at) = models.big.iter().position(|row| row.id == name) {
                let last = models.big_moving.row_data(at).unwrap_or_default();
                models.big_moving.set_row_data(at, moved(last));
            }
            return;
        }
        if let Some(at) = models.small.iter().position(|row| row.id == name) {
            models.small_moving.set_row_data(at, moved(Moving::default()));
        }
        let watching = Watching::get(&window);
        if watching.get_corner() == name {
            watching.set_corner_moving(moved(Moving::default()));
        }
    }
}

fn lines(all: &[String]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from_iter(all.iter().map(SharedString::from)))
}

/// Two lists with the same in them aren't equal to Slint.
fn same_person(one: &RoomPerson, other: &RoomPerson) -> bool {
    let lists_apart = RoomPerson {
        lines: other.lines.clone(),
        ..one.clone()
    };
    lists_apart == *other && one.lines.iter().eq(other.lines.iter())
}

fn found<'a>(streams: &'a [Stream], which: &Which) -> Option<&'a Stream> {
    streams.iter().find(|stream| Which::from(*stream) == *which)
}

/// The small ones and their pictures, each beside its own.
fn side_by_side(model: &VecModel<SmallStream>, moving: &VecModel<Moving>, rows: Vec<SmallStream>) {
    let before: Vec<_> = model.iter().map(|row| row.id).zip(moving.iter()).collect();
    let pictures: Vec<_> = rows
        .iter()
        .map(|row| {
            let had = before.iter().find(|(id, _)| *id == row.id);
            had.map(|(_, moving)| moving.clone()).unwrap_or_default()
        })
        .collect();
    let same = before.len() == rows.len() && before.iter().zip(&rows).all(|((id, _), row)| *id == row.id);
    arrange_by(model, rows, |row| &row.code, SmallStream::eq);
    if !same {
        moving.set_vec(pictures);
    }
}

impl State {
    /// The room's page is what's on the screen.
    fn shows(&self, window: &AppWindow) -> bool {
        self.room.as_deref() == Some(window.get_open().as_str())
            && RoomSettings::get(window).get_page() == SettingsPage::None
            && !window.window().is_minimized()
    }

    /// Of the room I'm in.
    fn streams(&self) -> &[Stream] {
        let room = self.now.room.as_ref().filter(|_| self.room.is_some());
        room.map_or(&[], |room| &room.streams)
    }

    fn my_code(&self) -> &str {
        self.now.me.as_ref().map_or("", |me| me.code.as_str())
    }

    /// Whose sound comes by itself: whoever is on the stage, or first of those side by side.
    fn heard(&self) -> Option<&str> {
        self.view.big().first().map(|which| which.code.as_str())
    }

    /// What a stream's sound button is about. Someone who shares one thing has their voice in it too.
    fn sounds_of(&self, id: &str) -> Vec<Sound> {
        let Some(which) = which(id) else { return vec![] };
        let mut sounds = vec![Sound::of(&which)];
        if which.kind == Kind::Screen && !which.other().is_live(self.streams()) {
            sounds.push(Sound::new(&which.code, Part::Voice));
        }
        sounds
    }

    fn hears(&self, which: &Which) -> bool {
        let heard = self.heard();
        let sounds = self.sounds_of(&id(which));
        sounds.iter().any(|sound| !self.hearing.of(sound, heard).muted)
    }
}

#[cfg(test)]
mod drawn;
#[cfg(test)]
pub mod tests;
