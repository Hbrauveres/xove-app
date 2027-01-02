//! The room I'm in: who is there, what they share, and what of it I see and hear. What it decides is in the core's
//! `view`, `hearing`, `quality` and `people`; here it goes to the window, to the video server and to the API.
use crate::{
    App, AppWindow, BigStream, Cards, Floating, Moving, NextStream, PersonAt, Pressed, RoomPerson,
    RoomSettings, RoomSizes, RoomStand, RowAsk, RowPlace, Rows, Scene, SettingsPage, SmallStream, Squares,
    StageSays, Stood, StreamAt, TileAt, Voice, Watcher, Watching,
    over::{Desk, Over},
    person::{initials, tag},
    pictures::Pictures,
    rows::arrange_by,
    sharing::Controls,
    streams::{At, Feeds, New, Screen, Seen, Shown, Spot, Swap, Wanted},
};
use away::Away;
use chosen::Chosen;
use grid::Grid;
pub use outside::Answer;
use outside::Outside;
use slint::{
    ComponentHandle, Global, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak,
    winit_030::WinitWindowAccessor,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};
use xove_core::{
    api::{Api, Problem},
    hearing::{Hearing, Part, Sound},
    live::Core,
    now::{Link, Now, Seat},
    people::{self, People, Row, live_until_now},
    pip::Pip as Carried,
    quality::Quality,
    room::{Code, Kind, Stream},
    shapes::{Shapes, are_near},
    status::{Video, video_line},
    tiles::{SHAPE, Space, Tile},
    view::{Next, Playing, View, Which},
    voice::Voices,
};

/// The seat is held this long, unless the API says it's longer.
const HELD: u32 = 60;
/// A window that's being resized asks for its videos at the new size once, when it stops.
const RESIZED: Duration = Duration::from_millis(150);
/// A little longer than each takes.
const GLIDES: Duration = Duration::from_millis(420);
const ROW_GLIDES: Duration = Duration::from_millis(370);
/// One that ended goes in squares, and the others start for its place a little before it's gone.
const ENDS: Duration = Duration::from_millis(400);
const ENDS_FIRST: Duration = Duration::from_millis(200);
const LEAVES: Duration = Duration::from_millis(230);
/// A slider that moved is written down once it rests this long.
const RESTS: Duration = Duration::from_millis(400);
/// How big a square of the cloth and of a stream is, and how much smaller than the words the dark behind them is.
const CELL: f32 = 8.0 / 1.2;
const WORDS: [f32; 2] = [70.0 / 1.2, 50.0 / 1.2];
/// The piles of every row of the window, and a square of what's on top of one.
const PILES: usize = 6;
const PILE_CELL: f32 = 4.0 / 1.2;
/// A new shape is looked at this often until it counts.
const SETTLES: Duration = Duration::from_millis(50);
const SECOND: Duration = Duration::from_secs(1);
/// Until what the API didn't answer is asked, or said, again.
const AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct Inside(Rc<Inner>);

struct Inner {
    window: Weak<AppWindow>,
    screen: Screen,
    wants: watch::Sender<Wanted>,
    tell: mpsc::UnboundedSender<Told>,
    models: Models,
    state: RefCell<State>,
    /// What the API tells of the room I look into. Whoever follows the news takes it.
    answers: RefCell<Option<mpsc::UnboundedReceiver<Answer>>>,
    /// Faces and names, for what changes without news.
    pictures: RefCell<Pictures>,
    resized: Timer,
    glides: Timer,
    row_glides: Timer,
    /// How the row is laid out now, and where it is: from the stage's left, and from the top of a small one there.
    row: RefCell<(RowAsk, [f32; 2])>,
    leaves: Timer,
    ticks: Timer,
    grid: Rc<Grid>,
    /// The window's edge is in the person's hand.
    held: Cell<bool>,
    /// Of what the multi-view button would show.
    next_grid: Rc<Grid>,
    shapes: RefCell<Shapes>,
    /// The multi-view I chose in each room, on this PC.
    chosen: RefCell<Chosen>,
    /// A shape that's new counts when this ends.
    settles: Timer,
    /// The room I look into is asked about again when this ends.
    again: Timer,
    pip: pip::Timers,
    /// Where the small picture may go over the other programs, until its window is made.
    desk: RefCell<Option<Desk>>,
    over: RefCell<Option<Rc<Over>>>,
    controls: RefCell<Option<Controls>>,
    chat: RefCell<Option<chat::Desk>>,
    /// Where each row of the people's list was, and of which room.
    stood: Rc<RefCell<(SharedString, HashMap<SharedString, f32>)>>,
    /// That window has it now, or what's left of it.
    is_over: Cell<bool>,
}

#[derive(Default)]
struct Models {
    live: Rc<VecModel<RoomPerson>>,
    others: Rc<VecModel<RoomPerson>>,
    away: Rc<VecModel<RoomPerson>>,
    big: Rc<VecModel<BigStream>>,
    big_moving: Rc<VecModel<Moving>>,
    /// What the cloth makes room for.
    on_cloth: Rc<VecModel<StreamAt>>,
    small: Rc<VecModel<SmallStream>>,
    small_moving: Rc<VecModel<Moving>>,
    /// The squares of what's on top of each pile, while it changes.
    piles: Rc<VecModel<Image>>,
    /// Beside the small picture of the other pages.
    pip_row: Rc<VecModel<SmallStream>>,
    pip_row_moving: Rc<VecModel<Moving>>,
    next: Rc<VecModel<NextStream>>,
    /// Who watches each stream, by its name: the same list every time, so that a face stays where it is.
    watchers: RefCell<HashMap<SharedString, Rc<VecModel<Watcher>>>>,
}

/// What the API is told: the room I'm in, and what plays here of it.
type Told = (Code, Option<Playing>);

/// The API takes no more than these beside the one on the stage.
const MOST_BESIDE: usize = 20;
/// How long nothing has to play before the API hears it: another stream takes a moment to come.
const STILL: Duration = Duration::from_secs(1);

/// What the API has to hear now, if anything. Only a video that plays here is watched.
fn news(last: Option<&Told>, now: Told, quiet: &mut Option<Instant>, at: Instant) -> Option<Told> {
    if now.1.is_some() {
        *quiet = None;
    } else if last.is_some_and(|(room, what)| *room == now.0 && what.is_some())
        && at.duration_since(*quiet.get_or_insert(at)) < STILL
    {
        return None;
    }
    (last != Some(&now)).then_some(now)
}

/// The places of the streams, in the screen's points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Places {
    stage: [u32; 2],
    small: [u32; 2],
    corner: [u32; 2],
    /// The stage's own, in the window, and how far under the window's bar.
    at: [f32; 2],
    under: f32,
}

/// What the stage showed last: another room's, or one that I've left, has nothing in common with it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Showed {
    code: Code,
    inside: bool,
    /// It was known, and nobody shared.
    empty: bool,
    /// The only one on the stage.
    one: Option<Which>,
}

struct State {
    now: Now,
    /// Whose choices these are. It stays while nobody is signed in.
    whose: Option<Code>,
    outside: Outside,
    away: Away,
    showed: Showed,
    /// Who I asked to watch from outside Xovê, until I'm in their room.
    asked_for: Option<(Code, Which)>,
    /// Where a small one was pressed, until the stage shows it.
    pressed: Option<[f32; 2]>,
    /// The room all of this is about.
    room: Option<Code>,
    view: View,
    hearing: Hearing,
    quality: Quality,
    places: Places,
    next_places: Places,
    /// They're of the page that shows now, and not of the last time it did.
    measured: bool,
    /// The small picture on the other pages, and how far it is on its way.
    pip: Carried,
    way: pip::Way,
    /// What the API was told, and on which connection.
    told: Option<Told>,
    /// Since when nothing of what it was told plays.
    quiet: Option<Instant>,
    /// When the seat that's held for me is gone.
    held: Option<Instant>,
    /// By their codes, as the video server says.
    speaking: HashSet<Code>,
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
    let to = api.clone();
    work.spawn(say_what_i_watch(told, move |(room, what)| {
        let api = to.clone();
        async move { api.watching(&room, what.as_ref()).await }
    }));
    let (tells, answers) = mpsc::unbounded_channel();
    let outside = Outside::new(work, api, tells.clone());
    let away = Away::new(work, api, tells);
    let this = Inside(Rc::new(Inner {
        window: window.as_weak(),
        screen: screen.clone(),
        wants,
        tell,
        models: Models::default(),
        state: RefCell::new(State::new(outside, away)),
        answers: RefCell::new(Some(answers)),
        pictures: RefCell::default(),
        resized: Timer::default(),
        glides: Timer::default(),
        row_glides: Timer::default(),
        row: RefCell::default(),
        leaves: Timer::default(),
        ticks: Timer::default(),
        grid: Rc::default(),
        held: Cell::default(),
        next_grid: Rc::default(),
        shapes: RefCell::default(),
        chosen: RefCell::default(),
        settles: Timer::default(),
        again: Timer::default(),
        pip: pip::Timers::default(),
        desk: RefCell::default(),
        over: RefCell::default(),
        controls: RefCell::default(),
        chat: RefCell::default(),
        stood: Rc::default(),
        is_over: Cell::default(),
    }));
    this.fill(window);
    this.listen(window, core);
    this.lay_rows(window);
    let (shown, again) = (this.clone(), this.clone());
    screen.on_show(
        move |spot, new| shown.picture(spot, new),
        move || again.draw_again(),
    );
    this
}

/// One at a time, in their order: of several that wait, only the last one counts. One that didn't arrive is said again.
async fn say_what_i_watch<Says: Future<Output = Result<(), Problem>>>(
    mut told: mpsc::UnboundedReceiver<Told>,
    say: impl Fn(Told) -> Says,
) {
    let mut next = told.recv().await;
    while let Some(mut now) = next {
        while let Ok(newer) = told.try_recv() {
            now = newer;
        }
        next = match say(now.clone()).await {
            Err(Problem::NotReached | Problem::TooMany(_)) => tokio::select! {
                newer = told.recv() => newer,
                () = tokio::time::sleep(AGAIN) => Some(now),
            },
            // It's told only with a seat the API has confirmed, so a no is that I'm out by now. Back in, it's told again.
            _ => told.recv().await,
        };
    }
}

/// Why the video of this room isn't there, over its stage. Nothing while it is. Without a room, it's of any.
pub fn say_video(window: &AppWindow, room: Option<&str>, video: &Video) {
    let says = match video {
        // Why is for whoever looks for the cause: it can have the server's address in it.
        Video::NotReached(_) => video_line(&Video::NotReached(String::new())),
        Video::TakenOver => video_line(video),
        _ => String::new(),
    };
    let watching = Watching::get(window);
    watching.set_problem_of(room.unwrap_or_default().into());
    watching.set_problem(says.into());
}

impl Inside {
    /// Where the multi-view of each room is kept, from now on.
    pub fn keeps(&self, file: Option<PathBuf>) {
        *self.0.chosen.borrow_mut() = file.map(Chosen::read).unwrap_or_default();
    }

    fn fill(&self, window: &AppWindow) {
        let (watching, models) = (Watching::get(window), &self.0.models);
        watching.set_live(ModelRc::from(models.live.clone()));
        watching.set_others(ModelRc::from(models.others.clone()));
        watching.set_away(ModelRc::from(models.away.clone()));
        let stood = Stood::get(window);
        let was = self.0.stood.clone();
        stood.on_was(move |of| was.borrow().1.get(&of).copied().unwrap_or_default());
        let is = self.0.stood.clone();
        stood.on_is(move |of, at| {
            is.borrow_mut().1.insert(of, at);
        });
        watching.set_big(ModelRc::from(models.big.clone()));
        Squares::get(window).set_streams(ModelRc::from(models.on_cloth.clone()));
        watching.set_big_moving(ModelRc::from(models.big_moving.clone()));
        watching.set_small(ModelRc::from(models.small.clone()));
        watching.set_small_moving(ModelRc::from(models.small_moving.clone()));
        watching.set_next(ModelRc::from(models.next.clone()));
        models.piles.set_vec(vec![Image::default(); PILES]);
        Rows::get(window).set_squares(ModelRc::from(models.piles.clone()));
        let tile = |grid: &Rc<Grid>| {
            let grid = grid.clone();
            move |place, width, height, gap, _| {
                let space = Space {
                    size: [width, height],
                    gap,
                };
                tile_at(grid.tile(usize::try_from(place).unwrap_or(0), space))
            }
        };
        watching.on_tile(tile(&self.0.grid));
        let grid = self.0.grid.clone();
        watching.on_tiles_end(move |width, height, gap, _| {
            grid.end(Space {
                size: [width, height],
                gap,
            })
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_edge_held(move |held| {
            let Some(window) = shown.upgrade() else { return };
            if held {
                // What was gliding goes with the edge from now on.
                this.0.glides.stop();
                Watching::get(&window).set_glides(false);
            }
            let turn = this.0.grid.hold(held);
            this.0.held.set(held);
            if let Some(turn) = turn {
                this.glide(&window, Duration::ZERO);
                Watching::get(&window).set_tile_turn(turn);
            }
        });
        watching.on_next_tile(tile(&self.0.next_grid));
    }

    /// The rows of small ones ask where everything in them goes, and say what's on top of each pile.
    fn lay_rows(&self, window: &AppWindow) {
        let rows = Rows::get(window);
        rows.on_lay(|ask| row::lay(&ask));
        let this = self.clone();
        rows.on_room_is(move |ask, x, y| {
            *this.0.row.borrow_mut() = (ask, [x, y]);
        });
        let (this, shown) = (self.clone(), window.as_weak());
        rows.on_pile_shows(move |pile, id, wide, tall| {
            let Some(window) = shown.upgrade() else { return };
            let (scale, part) = (window.window().scale_factor(), App::get(&window).get_part());
            this.pile_shows(&window, pile, &id, [wide, tall], scale, part);
        });
        let piles = self.0.models.piles.clone();
        self.0.screen.on_pile(move |pile, squares| {
            if let Some(at) = usize::try_from(pile).ok().filter(|at| *at < piles.row_count()) {
                piles.set_row_data(at, squares);
            }
        });
    }

    /// What's on top of a pile, and its place, in a window of this scale.
    fn pile_shows(
        &self,
        window: &AppWindow,
        pile: i32,
        id: &str,
        [wide, tall]: [f32; 2],
        scale: f32,
        part: f32,
    ) {
        let (sizes, small) = (RoomSizes::get(window), pile >= 2);
        let corner = if small {
            sizes.get_pile_small_corner()
        } else {
            sizes.get_tile_corner()
        } * part;
        let top = which(id).map(|which| {
            let shown = Shown {
                room: [wide, tall].map(|side| (side * scale).round().max(0.0) as u32),
                covered: !small && Watching::get(window).get_looks(),
                cell: PILE_CELL * part * scale,
                corner: corner * scale,
                fills: true,
                ..Shown::default()
            };
            (which, shown)
        });
        self.0.screen.pile(pile, top);
    }

    /// Only squares or a light changed, which Slint can't see.
    fn draw_again(&self) {
        if let Some(window) = self.0.window.upgrade() {
            window.window().request_redraw();
        }
        if let Some(over) = self.0.over.borrow().as_ref().filter(|over| over.is_shown()) {
            over.window.window().request_redraw();
        }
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
            if let Some(which) = which(&id).map(|which| state.has_it_or_the_other(which)) {
                state.view.pick(which);
            }
        });
        let this = self.clone();
        Cards::get(window).on_may_watch(move |code| {
            let state = this.0.state.borrow();
            let which = state.has_it_or_the_other(Which::new(&code, Kind::Screen));
            which.is_live(state.streams()) && state.only_one(false) != Some(which)
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_pick(move |id| {
            if let Some(window) = shown.upgrade() {
                let from = Pressed::get(&window);
                this.0.state.borrow_mut().pressed = Some([from.get_x(), from.get_y()]);
            }
            pick(id);
        });
        let add = self.when(|state, id: SharedString| {
            if let Some(which) = which(&id) {
                state.view.add(which);
            }
        });
        watching.on_add(add);
        let drop = self.when(|state, id: SharedString| {
            if let Some(which) = which(&id) {
                state.view.drop_on(which);
            }
        });
        watching.on_drop_on(drop);
        let forget = self.when(|state, id: SharedString| {
            if let Some(which) = which(&id) {
                state.view.forget(&which);
            }
        });
        watching.on_forget(forget);
        let out = self.when(|state, id: SharedString| {
            if let Some(which) = which(&id) {
                state.view.take_out(&which);
            }
        });
        watching.on_take_out(out);
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_swap_at(move |id, x, y| {
            let there = shown.upgrade().zip(which(&id));
            there.is_some_and(|(window, one)| this.swap_at(&window, &one, [x, y]))
        });
        let this = self.clone();
        watching.on_row_place(move |id| {
            let state = this.0.state.borrow();
            let place = which(&id).map(|which| state.view.place_in_row(&which, state.streams()));
            let (at, joins) = place.unwrap_or_default();
            RowPlace { at: at as i32, joins }
        });
        let many = self.when(|state, many| {
            if many {
                state.view.show_many();
            } else {
                let me = state.my_code().to_owned();
                state.view.show_one(&me);
            }
        });
        watching.on_show_many(many);
        // It may only change places, and that glides too.
        let glides = |then: fn(&mut View) -> bool| {
            let (this, shown) = (self.clone(), window.as_weak());
            move || {
                if !then(&mut this.0.state.borrow_mut().view) {
                    return false;
                }
                if let Some(window) = shown.upgrade() {
                    this.glide(&window, Duration::ZERO);
                }
                this.follow();
                true
            }
        };
        watching.on_undo(glides(View::undo));
        watching.on_redo(glides(View::redo));
        let fold = self.when(|state, folded| state.view.fold_corner(folded));
        watching.on_fold_corner(fold);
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
            state.hearing.set_person_volume(&code, volume);
        });
        watching.on_set_person_volume(move |code, loud| person((code, loud)));
        let person = self.when(|state, (code, on): (SharedString, bool)| {
            state.hearing.set_person_muted(&code, !on);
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
        let shown = window.as_weak();
        let its = self.clone();
        let silence = self.when(move |state, silent| {
            state.hearing.off = silent;
            if let Some(window) = shown.upgrade() {
                Voice::get(&window).set_silent(silent);
                its.tells_over(&window);
            }
        });
        Voice::get(window).on_silence(silence);
        let quality = self.when(|state, quality: SharedString| {
            state.quality = match quality.as_str() {
                "1080" => Quality::P1080,
                "720" => Quality::P720,
                _ => Quality::Auto,
            };
        });
        watching.on_set_quality(quality);
        let shown = window.as_weak();
        watching.on_hide_pointer(move |hides| {
            if let Some(window) = shown.upgrade() {
                let window = window.window();
                window.with_winit_window(|under| under.set_cursor_visible(!hides));
            }
        });
        let (beside, shown) = (self.clone(), window.as_weak());
        watching.on_swap_beside(move |id, way| {
            if let Some(window) = shown.upgrade() {
                beside.swap_beside(&window, &id, way);
            }
        });

        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_set_glow(move |glow| {
            let Some(window) = shown.upgrade() else { return };
            let watching = Watching::get(&window);
            watching.set_glow(glow);
            watching.invoke_kept();
            this.follow();
        });
        // Written once it rests, not at every step of the way.
        let writes = Rc::new(Timer::default());
        let rests = move |window: &AppWindow| {
            let shown = window.as_weak();
            writes.start(TimerMode::SingleShot, RESTS, move || {
                if let Some(window) = shown.upgrade() {
                    Watching::get(&window).invoke_kept();
                }
            });
        };
        let (shown, level_rests) = (window.as_weak(), rests.clone());
        watching.on_set_glow_level(move |level| {
            let Some(window) = shown.upgrade() else { return };
            Watching::get(&window).set_glow_level(level);
            level_rests(&window);
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_set_folded(move |folded| {
            let Some(window) = shown.upgrade() else { return };
            this.glide(&window, Duration::ZERO);
            let watching = Watching::get(&window);
            watching.set_folded(folded);
            watching.invoke_kept();
        });
        let shown = window.as_weak();
        watching.on_set_corner(move |across, down, size| {
            let Some(window) = shown.upgrade() else { return };
            let watching = Watching::get(&window);
            watching.set_corner_across(across);
            watching.set_corner_down(down);
            watching.set_corner_size(size);
            rests(&window);
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_sized(
            move |wide, tall, small_wide, small_tall, corner_wide, corner_tall| {
                let Some(window) = shown.upgrade() else { return };
                let scale = window.window().scale_factor();
                let points =
                    |wide: f32, tall: f32| [wide, tall].map(|side| (side * scale).round().max(0.0) as u32);
                let last = this.0.state.borrow().next_places;
                this.resized(Places {
                    stage: points(wide, tall),
                    small: points(small_wide, small_tall),
                    corner: points(corner_wide, corner_tall),
                    ..last
                });
            },
        );
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_placed(move |x, y, under| {
            let Some(window) = shown.upgrade() else { return };
            let scale = window.window().scale_factor();
            let last = this.0.state.borrow().next_places;
            this.resized(Places {
                at: [x * scale, y * scale],
                under: under * scale,
                ..last
            });
        });
        let (this, shown) = (self.clone(), window.as_weak());
        watching.on_said(move |wide, tall| {
            let Some(window) = shown.upgrade() else { return };
            let (scale, part) = (window.window().scale_factor(), App::get(&window).get_part());
            let half = [wide - WORDS[0] * part, tall - WORDS[1] * part].map(|side| side.max(1.0) * scale);
            this.0.screen.words((wide > 0.0).then_some(half));
        });

        let look = self.when(|_, ()| {});
        watching.on_look(move || look(()));
        self.listen_pip(window);
        // Each is about the room whose page it's pressed on, wherever the API has me by then.
        let of_this_page = |then: fn(&Core, String)| {
            let (asks, shown) = (core.clone(), window.as_weak());
            move || {
                if let Some(window) = shown.upgrade() {
                    then(&asks, window.get_open().into());
                }
            }
        };
        watching.on_enter(of_this_page(Core::enter));
        watching.on_accept(of_this_page(Core::accept));
        watching.on_go_out(of_this_page(Core::go_out));
        watching.on_take_back(of_this_page(Core::take_back));
    }

    /// The first size counts at once, and the others when the window stops changing.
    fn resized(&self, places: Places) {
        let first = {
            let mut state = self.0.state.borrow_mut();
            state.next_places = places;
            !state.measured
        };
        let this = self.clone();
        let take = move || {
            let changed = {
                let mut state = this.0.state.borrow_mut();
                state.measured = true;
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
    fn glide(&self, window: &AppWindow, after: Duration) {
        if self.0.held.get() {
            // It would run after an edge that moves, and come late.
            return;
        }
        Watching::get(window).set_glides_for_chat(false);
        self.glides_for(window, after, GLIDES);
    }

    /// The chat opens or hides, and the streams go with it, in the same movement.
    fn glide_for_chat(&self, window: &AppWindow, after: Duration, takes: Duration) -> bool {
        if self.0.held.get() {
            return false;
        }
        Watching::get(window).set_glides_for_chat(true);
        self.glides_for(window, after, takes);
        true
    }

    fn glides_for(&self, window: &AppWindow, after: Duration, takes: Duration) {
        let watching = Watching::get(window);
        watching.set_glides_after(after.as_millis() as i64);
        watching.set_glides(true);
        let shown = window.as_weak();
        self.0
            .glides
            .start(TimerMode::SingleShot, takes + after, move || {
                if let Some(window) = shown.upgrade() {
                    Watching::get(&window).set_glides(false);
                }
            });
    }

    /// The row gets a pile, or loses one, and the others give it their room, or take it.
    fn glide_row(&self, window: &AppWindow) {
        Watching::get(window).set_row_glides(true);
        let shown = window.as_weak();
        self.0
            .row_glides
            .start(TimerMode::SingleShot, ROW_GLIDES, move || {
                if let Some(window) = shown.upgrade() {
                    Watching::get(&window).set_row_glides(false);
                }
            });
    }

    /// The news, with the faces there are.
    pub fn show(&self, window: &AppWindow, now: &Now, pictures: &Pictures) {
        {
            let mut state = self.0.state.borrow_mut();
            if let Some(me) = now
                .me
                .as_ref()
                .filter(|me| state.whose.as_ref() != Some(&me.code))
            {
                // How loud each person is for me is mine, and not the next account's.
                (state.whose, state.hearing) = (Some(me.code.clone()), Hearing::default());
                Watching::get(window).set_problem("".into());
                Voice::get(window).set_silent(false);
            }
            let room = now.seated_in().cloned();
            if let Some(left) = state.room.clone().filter(|_| state.room != room) {
                let me = state.my_code().to_owned();
                let last = state.now.room.take();
                state.outside.left(&left, last.as_ref(), &me);
            }
            if state.room != room {
                // Another room: nothing of the last one stays, but how loud each person is.
                let mine = room
                    .as_ref()
                    .map(|room| self.0.chosen.borrow().of(state.whose.as_deref(), room));
                state.view = View::with_mine(mine.unwrap_or_default());
                state.room = room;
                (state.told, state.quiet) = (None, None);
            }
            if now.link != Link::Live {
                // It may not have heard, and forgets it when it starts again.
                (state.told, state.quiet) = (None, None);
            }
            match now.seat {
                Seat::Offered { seconds } if state.now.seat != now.seat => {
                    state.held = Some(Instant::now() + Duration::from_secs(seconds.into()));
                    Watching::get(window).set_held_of(seconds.max(HELD) as i32);
                }
                Seat::Offered { .. } => {}
                _ => state.held = None,
            }
            state.outside.follow_link(now.link);
            state.now = now.clone();
            state.hearing.voices = Voices::of(now);
        }
        *self.0.pictures.borrow_mut() = pictures.clone();
        self.tells_over(window);
        self.follow();
        if let Some(chat) = self.0.chat.borrow().clone() {
            chat.news();
        }
    }

    /// Shows everything as it is now, and asks for it.
    pub fn follow(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        self.0.screen.keep_still(Scene::get(&window).get_still());
        let mut state = self.0.state.borrow_mut();
        let state = &mut *state;
        let page = window.get_open();
        let inside = state.room.as_deref() == Some(page.as_str());
        state.outside.open(&page);
        if inside {
            state.outside.joined();
        } else if !page.is_empty() {
            state.outside.ask(&state.now);
        }
        state.outside.count_me(&state.now);
        let shows = if page.is_empty() {
            state.room.clone()
        } else {
            Some(page.as_str().into())
        };
        if let Some(room) = shows {
            state.away.ask(&state.now, &room);
        }
        // I can be in one room, and hear it, while I look into another.
        let mine = state.streams().to_vec();
        state.view = std::mem::take(&mut state.view).after(&mine);
        // Once its streams are known.
        let is_in = |(of, _): &mut (Code, Which)| state.room.as_ref() == Some(of) && state.now.room.is_some();
        if let Some((_, which)) = state.asked_for.take_if(is_in) {
            let which = state.has_it_or_the_other(which);
            if which.is_live(&mine) {
                state.view.pick(which);
            }
        }
        if let Some(room) = &state.room {
            let mine = state.view.mine();
            self.0
                .chosen
                .borrow_mut()
                .keep(state.whose.as_deref(), room, mine);
        }
        let looks = !inside && !page.is_empty();
        if state.now.is_closed(&page) {
            state.outside.empties();
        }
        let streams = if looks {
            let room = state.outside.room.as_ref();
            let streams = room.map_or_else(Vec::new, |room| room.streams.clone());
            state.outside.view = std::mem::take(&mut state.outside.view).after(&streams);
            streams
        } else {
            mine.clone()
        };
        let on_stage = Self::is_on_stage(&window, inside);
        state.measured &= !page.is_empty() && window_shows_a_room(&window);
        let turn = self.pip_leaves(&window, state, on_stage);
        self.start_again(&window, state, &page, inside);
        Watching::get(&window).set_looks(looks);
        self.stand(&window, state);
        self.people(&window, state, looks);
        self.streams(&window, state, &streams, looks);
        let ripples = self.pip_goes_on(&window, state, &mine, turn);
        self.show_streams(&window, state, &streams, looks, ripples);
        // One that ended leaves in its own shape.
        self.0.shapes.borrow_mut().keep(|which| which.is_live(&mine));
        self.ask(state);
        crate::awake::watching(self.watches_someone(state));
        let known = inside || state.outside.room.is_some();
        state.showed = Showed {
            code: page.into(),
            inside,
            empty: known && streams.is_empty(),
            one: state.only_one(looks),
        };
        state.pressed = None;
        self.tick_while_needed(state);
    }

    /// Nothing of one room's streams is left in another's, nor of what I saw inside once I'm out.
    fn start_again(&self, window: &AppWindow, state: &State, page: &str, inside: bool) {
        let last = &state.showed;
        if page.is_empty() || (last.code == page && (inside || !last.inside)) {
            return;
        }
        let models = &self.0.models;
        models.big.set_vec(vec![]);
        models.big_moving.set_vec(vec![]);
        models.on_cloth.set_vec(vec![]);
        models.small.set_vec(vec![]);
        models.small_moving.set_vec(vec![]);
        let watching = Watching::get(window);
        watching.set_corner("".into());
        watching.set_corner_moving(Moving::default());
        watching.set_any(false);
        self.0.screen.starts_again();
    }

    /// This stream is on the stage once I'm in its room.
    pub fn will_watch(&self, room: &str, which: Which) {
        self.0.state.borrow_mut().asked_for = Some((room.into(), which));
        self.follow();
    }

    pub fn answers(&self) -> Option<mpsc::UnboundedReceiver<Answer>> {
        self.0.answers.take()
    }

    /// What the API told of the room I look into. It shows with the news.
    pub fn answered(&self, answer: Answer) {
        let mut state = self.0.state.borrow_mut();
        match answer {
            Answer::Look(asked, look) => state.outside.answered(&asked, look),
            Answer::Members(asked, members) => state.away.answered(&asked, members),
        }
        if state.outside.failed || state.away.failed {
            let this = self.clone();
            self.0.again.start(TimerMode::SingleShot, AGAIN, move || {
                let mut state = this.0.state.borrow_mut();
                state.outside.ask_again();
                state.away.ask_again();
                drop(state);
                this.follow();
            });
        }
    }

    /// The pictures of who I see from outside, and of who isn't here.
    pub fn faces_outside(&self) -> Vec<String> {
        let state = self.0.state.borrow();
        state.outside.faces().chain(state.away.faces()).cloned().collect()
    }

    /// Where I stand with the room whose page is open.
    fn stand(&self, window: &AppWindow, state: &State) {
        let (watching, now) = (Watching::get(window), &state.now);
        let page = window.get_open();
        // Out of its queue at once, before the API answers.
        let leaving = now.leaving.as_deref() == Some(page.as_str());
        let about = now.at.as_deref() == Some(page.as_str()) && !leaving;
        let stand = match now.seat {
            Seat::In if state.room.as_deref() == Some(page.as_str()) => RoomStand::Inside,
            _ if now.is_closed(&page) => RoomStand::Closed,
            Seat::Waiting { place } if about => {
                watching.set_queue(place as i32);
                RoomStand::Waiting
            }
            Seat::Offered { .. } if about => RoomStand::Offered,
            // My seat, held by another Xovê of mine: joining from here takes it over.
            Seat::In if about => RoomStand::Out,
            _ if state.outside.room.as_ref().is_some_and(outside::is_full) => RoomStand::Full,
            _ => RoomStand::Out,
        };
        watching.set_stand(stand);
        let refused = now
            .seat_problem
            .as_ref()
            .filter(|problem| problem.room == page.as_str());
        watching.set_refused(refused.map_or("", |problem| &problem.why).into());
        watching.set_trying(match stand {
            RoomStand::Out | RoomStand::Full => now.wants.as_deref() == Some(page.as_str()) && !leaving,
            RoomStand::Offered => now.accepting,
            _ => false,
        });
        if let Some(until) = state.held {
            let left = until
                .saturating_duration_since(Instant::now())
                .as_secs_f32()
                .ceil();
            watching.set_held(left as i32);
        }
    }

    /// Whoever speaks has a ring round their face, from now on.
    pub fn shows_who_speaks(&self, feeds: &Feeds) {
        let (this, mut speaking) = (self.clone(), feeds.speaking());
        slint::spawn_local(async move {
            while speaking.changed().await.is_ok() {
                let who = speaking.borrow_and_update().clone();
                this.speak(who);
            }
        })
        .expect("the window's thread is this one");
    }

    /// Only the rings change: this comes a few times each second while people talk.
    fn speak(&self, who: HashSet<Code>) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let watching = Watching::get(&window);
        let state = &mut *self.0.state.borrow_mut();
        state.speaking = who;
        let looks = watching.get_looks();
        let ringed = |person: &RoomPerson| !looks && state.speaks(&person.code);
        for rows in [&self.0.models.live, &self.0.models.others] {
            for (at, person) in rows.iter().enumerate() {
                let speaks = ringed(&person);
                if person.speaks != speaks {
                    rows.set_row_data(at, RoomPerson { speaks, ..person });
                }
            }
        }
        let me = watching.get_me();
        let speaks = ringed(&me);
        if me.speaks != speaks {
            watching.set_me(RoomPerson { speaks, ..me });
        }
    }

    fn people(&self, window: &AppWindow, state: &State, looks: bool) {
        let (watching, now) = (Watching::get(window), &state.now);
        let pictures = self.0.pictures.borrow();
        let row = |row: Row| RoomPerson {
            tag: tag(&row.code).into(),
            initials: initials(&row.name).into(),
            picture: pictures.get(row.picture.as_ref()),
            speaks: !looks && state.speaks(&row.code),
            code: row.code.into(),
            name: row.name.into(),
            lines: lines(&row.lines),
        };
        let room = if looks {
            state.outside.room.as_ref()
        } else {
            now.room.as_ref()
        };
        let all = if looks {
            let line = match watching.get_stand() {
                RoomStand::Waiting => format!("Position {} in queue", watching.get_queue()),
                _ if watching.get_trying() => "Joining".into(),
                RoomStand::Offered => "A seat is available".into(),
                RoomStand::Closed => String::new(),
                _ => "Snooping".into(),
            };
            outside::people(now, room, &line)
        } else {
            People::of(now, state.main())
        };
        let goes = !looks && self.last_one_goes(window, state.streams());
        self.say(&watching, state, &all, looks, goes);
        let away = state.away.of(&all);
        let People { live, others, me } = all;
        let fill = |model: &VecModel<RoomPerson>, rows: Vec<Row>| {
            let rows = rows.into_iter().map(row).collect();
            arrange_by(model, rows, |person| &person.code, same_person);
        };
        watching.set_me_live(live.iter().any(|row| row.code == me.code));
        let menu = PersonAt::get(window);
        let is_whose = |row: &Row| row.code == menu.get_person().code.as_str();
        menu.set_away(away.iter().any(is_whose));
        if menu.get_is_open() && !live.iter().chain(&others).chain(&away).any(is_whose) {
            // They left, and there's nobody to be louder.
            let floats = Floating::get(window);
            floats.set_close_menu(floats.get_close_menu() + 1);
        }
        let shows: HashSet<Code> = [&live, &others, &away]
            .into_iter()
            .flatten()
            .map(|row| row.code.clone())
            .collect();
        {
            let mut stood = self.0.stood.borrow_mut();
            let page = window.get_open();
            if stood.0 != page {
                *stood = (page, HashMap::new());
                let global = Stood::get(window);
                global.set_room(global.get_room().wrapping_add(1));
            }
            // The titles are never anyone's code.
            let is_title = |of: &str| of.chars().any(char::is_lowercase);
            stood
                .1
                .retain(|of, _| is_title(of) || shows.contains(of.as_str()));
        }
        fill(&self.0.models.live, live);
        fill(&self.0.models.others, others);
        fill(&self.0.models.away, away);
        // Whoever's card is open may have gone, or have another name.
        Cards::get(window).invoke_people_changed();
        let me = row(me);
        if !same_person(&watching.get_me(), &me) {
            watching.set_me(me);
        }
        // While who is there isn't known, how many is: every member hears that.
        watching.set_here(room.map_or(window.get_open_room().people, |room| room.here.len() as i32));
        let seats = room.and_then(|room| room.seats);
        watching.set_seats(seats.map_or(0, |seats| seats.total) as i32);
        watching.set_waiting(seats.map_or(0, |seats| seats.waiting) as i32);
    }

    /// Nobody shares any more, and the last one is on its way out, in squares. The stage stays for it.
    fn last_one_goes(&self, window: &AppWindow, streams: &[Stream]) -> bool {
        streams.is_empty() && self.0.models.big.row_count() > 0 && !Squares::get(window).get_plain()
    }

    /// What the stage says while nothing plays on it.
    fn say(&self, watching: &Watching, state: &State, people: &People, looks: bool, goes: bool) {
        let live = !people.live.is_empty();
        let says = match watching.get_stand() {
            RoomStand::Closed => StageSays::Closed,
            RoomStand::Waiting => StageSays::Waiting,
            RoomStand::Offered => StageSays::Offered,
            RoomStand::Full => StageSays::Full,
            RoomStand::Inside if live || goes => StageSays::Nothing,
            RoomStand::Inside => StageSays::Start,
            RoomStand::Out if !looks => StageSays::Nothing,
            RoomStand::Out if state.outside.room.is_some() && live => StageSays::Live,
            RoomStand::Out if state.outside.room.is_some() => StageSays::Empty,
            RoomStand::Out if state.outside.untold => StageSays::Count,
            // The API is about to tell.
            RoomStand::Out => StageSays::Nothing,
        };
        let (who, many) = outside::who(people);
        watching.set_says_many(many);
        watching.set_says_who(who);
        watching.set_says(says);
    }

    fn streams(&self, window: &AppWindow, state: &State, streams: &[Stream], looks: bool) {
        let watching = Watching::get(window);
        let view = state.seen(looks);
        let big: Vec<_> = view
            .big()
            .iter()
            .filter_map(|which| found(streams, which))
            .collect();
        let next = view.next().filter(|_| !looks);
        let small = view.previews(streams);
        let small: Vec<_> = small
            .iter()
            .filter_map(|theirs| Some((theirs, found(streams, theirs.first()?)?)))
            .map(|(theirs, stream)| self.small_row(state, view, next.as_ref(), theirs, stream))
            .collect();
        self.next(window, view, next.as_ref(), streams);
        let models = &self.0.models;
        let changes = watching.get_many() != view.is_many()
            || watching.get_count() != big.len() as i32
            || (view.is_many() && !self.are_there(&big))
            || (small.is_empty() != (models.small.row_count() == 0));
        self.arrange(window, state, view, &big, looks);
        // The first ones are there at once: nothing was there before to glide from.
        if changes && watching.get_any() {
            let ended = models.big.iter().filter(|row| !row.leaves).any(|row| {
                let which = which(&row.id);
                which.is_some_and(|which| !which.is_live(streams))
            });
            let after = ended && !Squares::get(window).get_plain() && !big.is_empty();
            self.glide(window, if after { ENDS_FIRST } else { Duration::ZERO });
        }
        watching.set_many(view.is_many());
        watching.set_count(big.len() as i32);
        let any = !streams.is_empty() || self.last_one_goes(window, streams);
        watching.set_any(any);
        if !any || looks {
            watching.set_filled(false);
        }
        self.big_rows(window, state, view, &big, streams);
        // What was being dragged may have ended. Nothing waits for it any more.
        if !view.big().iter().any(|which| id(which) == watching.get_taken()) {
            watching.set_taken("".into());
        }
        if !view.big().iter().any(|which| id(which) == watching.get_in_hand()) {
            watching.set_in_hand("".into());
        }
        let brought = watching.get_brought();
        if !small.iter().any(|row| row.id == brought) {
            watching.set_brought("".into());
        }
        if !small.iter().any(|row| row.id == watching.get_dragged()) {
            watching.set_dragged("".into());
        }
        let ids = |rows: &[SmallStream]| rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
        let most = RoomSizes::get(window).get_row_most();
        let before: Vec<_> = models.small.iter().collect();
        // Up to this many everything is there at once, as it was before there were piles.
        if small.len().max(before.len()) as i32 > most && ids(&before) != ids(&small) && watching.get_any() {
            self.glide_row(window);
        }
        watching.set_behinds(small.iter().filter(|row| !row.behind.is_empty()).count() as i32);
        watching.set_doubles(row::mask(small.iter().map(|row| !row.behind.is_empty())));
        watching.set_small_goes(row::mask(
            small.iter().map(|row| row.next >= 0 || row.next_behind >= 0),
        ));
        side_by_side(&models.small, &models.small_moving, small);

        // From outside there's only what they say over the stage.
        let other = view.other(streams).filter(|_| !looks);
        let folded = other.is_some() && view.is_corner_folded();
        watching.set_corner_folded(folded);
        // Before it comes: the button says which one it is.
        let theirs = other.as_ref().and_then(|which| found(streams, which));
        let theirs = theirs.filter(|stream| stream.code != state.my_code());
        watching.set_corner_name(theirs.map_or("", |stream| stream.name.as_str()).into());
        watching.set_corner_camera(other.is_some_and(|which| which.kind == Kind::Camera));
        let corner = view.corner(streams).filter(|_| !looks);
        let name = corner.as_ref().map(id).unwrap_or_default();
        if watching.get_corner() != name {
            watching.set_corner_moving(Moving::default());
            watching.set_corner(name);
        }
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

    /// What the multi-view button would show, and where.
    fn next(&self, window: &AppWindow, view: &View, next: Option<&Next>, streams: &[Stream]) {
        let watching = Watching::get(window);
        let big = next.map(|next| next.big.as_slice()).unwrap_or_default();
        let rows: Vec<_> = big
            .iter()
            .filter_map(|which| {
                let name = found(streams, which)?.name.as_str().into();
                Some(NextStream { id: id(which), name })
            })
            .collect();
        let shown = &self.0.models.next;
        if !shown.iter().eq(rows.iter().cloned()) {
            shown.set_vec(rows);
        }
        watching.set_next_is_all(next.is_none_or(|next| next.is_all));
        watching.set_adds_to_mine(view.adds_to_mine());
        let shapes = self.0.shapes.borrow();
        let shapes = big.iter().map(|which| shapes.of(which)).collect();
        if let Some(turn) = self.0.next_grid.set(Some(shapes)) {
            watching.set_next_turn(turn);
        }
    }

    fn small_row(
        &self,
        state: &State,
        view: &View,
        next: Option<&Next>,
        theirs: &[Which],
        stream: &Stream,
    ) -> SmallStream {
        let which = &theirs[0];
        let place = |which: Option<&Which>| {
            let at = next.and_then(|next| next.big.iter().position(|one| Some(one) == which));
            at.map_or(-1, |at| at as i32)
        };
        let is_mine = |which: &&Which| !view.is_many() && view.mine().contains(which);
        let adds = theirs.iter().find(|which| !is_mine(which));
        let marked = theirs.iter().find(is_mine);
        SmallStream {
            id: id(which),
            behind: theirs.get(1).map(id).unwrap_or_default(),
            code: which.code.as_str().into(),
            name: stream.name.as_str().into(),
            initials: initials(&stream.name).into(),
            face: self.0.pictures.borrow().get(stream.picture.as_ref()),
            camera: which.kind == Kind::Camera,
            both: which.other().is_live(state.streams()),
            sound: state.hears(which),
            volume: state.hearing.of(&Sound::of(which), state.heard()).volume,
            tag: tag(&which.code).into(),
            marked: marked.map(id).unwrap_or_default(),
            adds: adds.map(id).unwrap_or_default(),
            next: place(Some(which)),
            next_behind: place(theirs.get(1)),
        }
    }

    /// One was let go here on the stage, in the window's measure. Whether another one was there, to change places with.
    /// The one that's before it on the stage, or after, takes its place. At the ends there's none.
    fn swap_beside(&self, window: &AppWindow, id: &str, way: i32) {
        {
            let state = &mut *self.0.state.borrow_mut();
            let Some(one) = which(id) else { return };
            let big = state.view.big();
            let at = big.iter().position(|there| *there == one);
            let to = at.and_then(|at| at.checked_add_signed(way as isize));
            let Some(other) = to.and_then(|to| big.get(to)).cloned() else {
                return;
            };
            let me = state.my_code().to_owned();
            state.view.swap(&one, &other, &me);
        }
        self.glide(window, Duration::ZERO);
        self.follow();
    }

    fn swap_at(&self, window: &AppWindow, one: &Which, at: [f32; 2]) -> bool {
        let scale = window.window().scale_factor();
        let gap = RoomSizes::get(window).get_tiles_gap() * App::get(window).get_part() * scale;
        {
            let state = &mut *self.0.state.borrow_mut();
            let is_there = |[left, top, wide, tall]: &Tile| {
                let [x, y] = [at[0] * scale - left, at[1] * scale - top];
                (0.0..*wide).contains(&x) && (0.0..*tall).contains(&y)
            };
            let tiles = self.0.grid.lay(state.places.space(gap));
            let there = tiles.iter().position(is_there);
            let Some(other) = there.and_then(|there| state.view.big().get(there).cloned()) else {
                return false;
            };
            if other == *one {
                return false;
            }
            let me = state.my_code().to_owned();
            state.view.swap(one, &other, &me);
        }
        self.glide(window, Duration::ZERO);
        self.follow();
        true
    }

    /// Whether these are the ones on the stage already, in any order.
    fn are_there(&self, big: &[&Stream]) -> bool {
        let rows = &self.0.models.big;
        big.iter().all(|stream| {
            let id = id(&Which::from(*stream));
            rows.iter().any(|row| !row.leaves && row.id == id)
        })
    }

    /// Those on the stage, with their shapes, get their places. Whoever leaves stays where it is.
    fn arrange(&self, window: &AppWindow, state: &State, view: &View, big: &[&Stream], looks: bool) {
        let rows = &self.0.models.big;
        let scale = window.window().scale_factor();
        let gap = RoomSizes::get(window).get_tiles_gap() * App::get(window).get_part() * scale;
        let were = self.0.grid.lay(state.places.space(gap));
        let which = |stream: &&Stream| Which::from(*stream);
        for (at, row) in rows.iter().enumerate() {
            if !row.leaves && big.iter().all(|stream| id(&which(stream)) != row.id) {
                let at_all = usize::try_from(row.place).unwrap_or(0);
                let stays = were.get(at_all).copied().unwrap_or_default();
                let stays = tile_at(stays.map(|side| side / scale));
                rows.set_row_data(at, BigStream { stays, ..row });
            }
        }
        let shapes = (view.is_many() || (!looks && !big.is_empty())).then(|| {
            let shapes = self.0.shapes.borrow();
            big.iter().map(|stream| shapes.of(&which(stream))).collect()
        });
        if let Some(turn) = self.0.grid.set(shapes) {
            Watching::get(window).set_tile_turn(turn);
        }
    }

    /// A picture of this size came. With another shape, everything takes its new place once it stays.
    fn saw(&self, which: &Which, [wide, tall]: [u32; 2]) {
        let shape = wide.max(1) as f32 / tall.max(1) as f32;
        self.0.shapes.borrow_mut().saw(which, shape, Instant::now());
        if !self.0.shapes.borrow().waits() || self.0.settles.running() {
            return;
        }
        let this = self.clone();
        self.0.settles.start(TimerMode::Repeated, SETTLES, move || {
            let settled = this.0.shapes.borrow_mut().settle(Instant::now());
            if !this.0.shapes.borrow().waits() {
                this.0.settles.stop();
            }
            if !settled {
                return;
            }
            if let Some(window) = this.0.window.upgrade() {
                this.glide(&window, Duration::ZERO);
                this.follow();
            }
        });
    }

    /// One that was in the row grows from there. Another one waits until those on the stage made room for it.
    fn comes(&self, row: BigStream, others: bool) -> BigStream {
        let small = &self.0.models.small;
        let from = small
            .iter()
            .position(|one| one.id == row.id || one.behind == row.id);
        let grows_from = from.map_or_else(TileAt::default, |at| {
            let (ask, [left, top]) = &*self.0.row.borrow();
            let [x, y, wide, tall] = row::place(ask, at);
            tile_at([left + x, top + y, wide, tall])
        });
        BigStream {
            grows: from.is_some(),
            grows_from,
            waits: from.is_none() && others,
            ..row
        }
    }

    /// One that isn't big any more fades where it is, and then goes. The others take their new places.
    fn big_rows(&self, window: &AppWindow, state: &State, view: &View, big: &[&Stream], streams: &[Stream]) {
        let Models {
            big: rows,
            big_moving,
            ..
        } = &self.0.models;
        let plain = Squares::get(window).get_plain();
        let mut changes_shape = false;
        // One takes another's place on the stage in one ripple of squares, so it's the same piece all along. With
        // another shape it has another place: that one goes in squares, and this one comes in its own.
        if let ([stream], Some(last)) = (big, rows.row_data(0))
            && rows.row_count() == 1
            && !view.is_many()
            && !last.leaves
            && last.id != id(&Which::from(*stream))
            && !plain
        {
            let shapes = self.0.shapes.borrow();
            let before = which(&last.id).map_or(SHAPE, |last| shapes.of(&last));
            changes_shape = !are_near(before, shapes.of(&Which::from(*stream)));
            if !changes_shape {
                let which = Which::from(*stream);
                if self.0.screen.size(&which).is_none()
                    && let Some(last) = big_moving.row_data(0)
                {
                    // Nothing of it came yet: what's there is the last one's.
                    big_moving.set_row_data(0, Moving { shape: 0.0, ..last });
                }
                rows.set_row_data(0, self.big_row(state, stream, 0));
                return;
            }
        }
        let had = rows.row_count();
        let goes_in_squares = (had > 1 || streams.is_empty()) && !plain;
        let mut leaving = false;
        for (at, row) in rows.iter().enumerate() {
            if !row.leaves && big.iter().all(|stream| id(&Which::from(*stream)) != row.id) {
                let ends = changes_shape
                    || (goes_in_squares && which(&row.id).is_some_and(|which| !which.is_live(streams)));
                rows.set_row_data(
                    at,
                    BigStream {
                        leaves: true,
                        ends,
                        ..row
                    },
                );
                leaving = true;
            }
        }
        for (place, stream) in big.iter().enumerate() {
            let row = self.big_row(state, stream, place);
            match rows.iter().position(|one| one.id == row.id) {
                Some(at) => {
                    let Some(last) = rows.row_data(at) else { continue };
                    // It may still be on its way from where it was.
                    let row = BigStream {
                        grows: last.grows,
                        grows_from: last.grows_from.clone(),
                        waits: last.waits,
                        ..row
                    };
                    if last != row {
                        rows.set_row_data(at, row);
                    }
                }
                None => {
                    big_moving.push(Moving::default());
                    self.0.models.on_cloth.push(StreamAt::default());
                    rows.push(if view.is_many() || had > 1 {
                        self.comes(row, had > 0)
                    } else {
                        row
                    });
                }
            }
        }
        if leaving {
            let this = self.clone();
            let after = if rows.iter().any(|row| row.ends) {
                ENDS
            } else {
                LEAVES
            };
            self.0.leaves.start(TimerMode::SingleShot, after, move || {
                let Models {
                    big,
                    big_moving,
                    on_cloth,
                    ..
                } = &this.0.models;
                for at in (0..big.row_count()).rev() {
                    if big.row_data(at).is_some_and(|row| row.leaves) {
                        big.remove(at);
                        big_moving.remove(at);
                        on_cloth.remove(at);
                    }
                }
                if this.0.models.big.row_count() == 0 {
                    // It was the last one, and what the stage says comes now.
                    this.follow();
                }
                let Some(window) = this.0.window.upgrade() else {
                    return;
                };
                // The keyboard may have been on something that went with it. Escape still leaves full screen.
                let handed = Watching::get(&window).get_handed();
                Watching::get(&window).set_handed(false);
                if window.get_filled() && !handed {
                    window.invoke_takes_the_keyboard();
                }
            });
        }
    }

    /// Who has this one on their stage, with their names in one line.
    fn watchers_of(&self, state: &State, which: &Which, mine: bool) -> (ModelRc<Watcher>, SharedString) {
        let me = state.now.me.as_ref();
        let all = state.now.room.as_ref();
        let all = all.map_or_else(Vec::new, |room| people::watchers(room, which, me, mine));
        let names: Vec<_> = all.iter().map(|one| one.name.as_str()).collect();
        let names = names.join(", ");
        let pictures = self.0.pictures.borrow();
        let rows = all.iter().map(|one| Watcher {
            code: one.code.as_str().into(),
            name: one.name.as_str().into(),
            initials: initials(&one.name).into(),
            face: pictures.get(one.picture.as_ref()),
        });
        let mut lists = self.0.models.watchers.borrow_mut();
        lists.retain(|id, _| self::which(id).is_some_and(|which| which.is_live(state.streams())));
        let list = lists.entry(id(which)).or_default();
        arrange_by(list, rows.collect(), |one| &one.code, Watcher::eq);
        (ModelRc::from(list.clone()), names.into())
    }

    fn big_row(&self, state: &State, stream: &Stream, place: usize) -> BigStream {
        let which = Which::from(stream);
        let sound = state.sounds_of(&id(&which)).remove(0);
        let mine = state.main() == Some(&which);
        let (watchers, watched_by) = self.watchers_of(state, &which, mine);
        BigStream {
            id: id(&which),
            code: stream.code.as_str().into(),
            tag: tag(&stream.code).into(),
            name: stream.name.as_str().into(),
            initials: initials(&stream.name).into(),
            face: self.0.pictures.borrow().get(stream.picture.as_ref()),
            camera: stream.kind == Kind::Camera,
            both: which.other().is_live(state.streams()),
            place: place as i32,
            leaves: false,
            ends: false,
            cant_show: self.0.screen.cant_show(&which),
            stays: TileAt::default(),
            grows: false,
            grows_from: TileAt::default(),
            waits: false,
            sound: state.hears(&which),
            volume: state.hearing.of(&sound, state.heard()).volume,
            live_for: live_until_now(stream.since).into(),
            watchers,
            watched_by,
        }
    }

    /// Where each stream shows, and what's downloaded for it. From outside, nothing is but for the small picture of the
    /// room I'm in.
    fn show_streams(
        &self,
        window: &AppWindow,
        state: &State,
        streams: &[Stream],
        looks: bool,
        ripples: Vec<Swap>,
    ) {
        let lit = Watching::get(window).get_glow();
        let (scale, part) = (window.window().scale_factor(), App::get(window).get_part());
        let (sizes, watching) = (RoomSizes::get(window), Watching::get(window));
        let (filled, many) = (watching.get_filled(), watching.get_many());
        let view = state.seen(looks);
        let gap = sizes.get_tiles_gap() * part * scale;
        let (mut spots, mut seen) = self.pip_places(window, state);
        // While it's over the other programs, the room only has its small ones.
        let is_out = state.pip.out().is_some();
        if state.shows(window) {
            let places = state.places;
            let opens = state.showed.empty && state.showed.code == window.get_open().as_str();
            let mut add = |which: Which, big: bool, room: [u32; 2], at: [f32; 2], lit: bool| {
                let spot = Spot::new(&which, if big { At::Stage } else { At::Small });
                // The one in the corner is asked for at that size already.
                if spots.iter().any(|(one, _)| *one == spot) {
                    return;
                }
                let cell = if big {
                    CELL * part * scale
                } else {
                    room[0] as f32 / 32.0
                };
                let corner = match (big, many) {
                    (true, false) if filled => 0.0,
                    (true, false) => sizes.get_stage_corner(),
                    _ => sizes.get_tile_corner(),
                };
                let shown = Shown {
                    room,
                    lit: lit && !looks,
                    covered: looks,
                    at,
                    cell,
                    corner: corner * part * scale,
                    above: places.under,
                    opens: big && (opens || many),
                    fills: false,
                };
                spots.push((spot, shown));
                if looks {
                    return;
                }
                seen.push(Seen {
                    which,
                    big,
                    shown: room,
                    quality: state.quality,
                });
            };
            let tiles = self.0.grid.lay(places.space(gap));
            for (which, [left, top, wide, tall]) in view.big().iter().zip(tiles).filter(|_| !is_out) {
                let room = [wide, tall].map(|side| side.round() as u32);
                add(
                    which.clone(),
                    true,
                    room,
                    [places.at[0] + left, places.at[1] + top],
                    lit,
                );
            }
            if let Some(corner) = view.corner(streams).filter(|_| !looks && !is_out) {
                add(corner, false, places.corner, [0.0; 2], false);
            }
            for theirs in view.previews(streams) {
                add(theirs[0].clone(), false, places.small, [0.0; 2], false);
            }
        }
        let swap = state.showed.one.clone().zip(state.only_one(looks));
        let leaves = |one: &Which| (self.0.models.big.iter()).any(|row| row.leaves && row.id == id(one));
        let swap = swap.filter(|(before, now)| before != now && !is_out && !leaves(before));
        let swap = swap.map(|(before, now)| {
            let [left, top, wide, tall] = self.0.grid.lay(state.places.space(gap))[0];
            let [wide, tall] = [wide, tall].map(|side| side.max(1.0));
            // One that ended gives its place from the foot of the stage, where the small ones are.
            let from = state.pressed.map_or([0.5, 1.0], |[x, y]| {
                [
                    (x * scale - state.places.at[0] - left) / wide,
                    (y * scale - state.places.at[1] - top) / tall,
                ]
            });
            let places = [At::Stage, At::Small];
            swaps(before, now, from, view.corner(streams).as_ref(), places)
        });
        let mut swaps = swap.unwrap_or_default();
        swaps.extend(ripples);
        if !window.get_open().is_empty() {
            self.0.screen.covers(state.outside.covers());
        }
        let ended = self.0.models.big.iter().filter(|row| row.ends);
        let ended = ended.filter_map(|row| Some(Spot::new(&which(&row.id)?, At::Stage)));
        let goes = state.way.goes.iter().map(|which| Spot::new(which, At::Pip));
        let ended: Vec<_> = ended.chain(goes).collect();
        self.0.screen.wants(&spots, &swaps, &ended);
        self.0.wants.send_if_modified(|last| {
            let changed = last.seen != seen;
            if changed {
                last.seen = seen;
            }
            changed
        });
    }

    /// Whether someone's video plays on this page. Nothing is wanted on another one, or minimised.
    fn watches_someone(&self, state: &State) -> bool {
        let wants = self.0.wants.borrow();
        let mut theirs = wants
            .seen
            .iter()
            .filter(|seen| seen.which.code != state.my_code());
        theirs.any(|seen| self.0.screen.size(&seen.which).is_some())
    }

    /// What I hear, and what the API is told.
    fn ask(&self, state: &mut State) {
        let room = state.now.room.as_ref().filter(|_| state.room.is_some());
        let sounds = room.map_or_else(Vec::new, |room| state.hearing.sounds(room, state.my_code()));
        let heard = sounds
            .into_iter()
            .filter(|sound| state.hearing.needs(sound, state.heard()))
            .map(|sound| {
                let loud = state.hearing.plays(&sound, state.heard());
                (sound, loud)
            })
            .collect();
        self.0.wants.send_if_modified(|last| {
            let changed = last.heard != heard;
            if changed {
                last.heard = heard;
            }
            changed
        });
        if let Some(room) = state
            .room
            .clone()
            .filter(|_| state.now.link == Link::Live && !state.now.unconfirmed)
        {
            let plays = self.plays(state);
            let news = news(
                state.told.as_ref(),
                (room, plays),
                &mut state.quiet,
                Instant::now(),
            );
            if let Some(news) = news {
                state.quiet = None;
                state.told = Some(news.clone());
                let _ = self.0.tell.send(news);
            }
        }
    }

    /// Only what really plays here. Of my own stream the API hears that it's on my stage, and nothing else.
    fn plays(&self, state: &State) -> Option<Playing> {
        let comes = |which: &Which| self.0.screen.size(which).is_some();
        let main = state.main()?;
        if main.code == state.my_code() {
            return Some(Playing {
                main: main.clone(),
                also: vec![],
                full_screen: false,
                over: false,
            });
        }
        let window = self.0.window.upgrade().filter(|_| comes(main))?;
        let inside = state.room.as_deref() == Some(window.get_open().as_str());
        let on_page = Self::is_on_stage(&window, inside) && state.shows(&window);
        let wants = self.0.wants.borrow();
        let plays_big = |which: &Which| wants.seen.iter().any(|seen| seen.big && seen.which == *which);
        // In the room's order: two that change places are the same ones.
        let others = state.streams().iter().map(Which::from);
        let also =
            others.filter(|one| one != main && one.code != state.my_code() && plays_big(one) && comes(one));
        let over = self.0.is_over.get() && state.pip.shown().is_some();
        Some(Playing {
            main: main.clone(),
            also: also.take(MOST_BESIDE).collect(),
            full_screen: on_page && !over && Watching::get(&window).get_filled(),
            over,
        })
    }

    /// The time it has been live, the seconds a seat is held, and a window that comes back from the taskbar.
    fn tick_while_needed(&self, state: &State) {
        let outside = state.outside.room.as_ref();
        let needed = !state.streams().is_empty()
            || state.held.is_some()
            || state.quiet.is_some()
            || outside.is_some_and(|room| !room.streams.is_empty());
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
        let first = state.main();
        let size = first.and_then(|which| self.0.screen.size(which));
        let now = size.map_or(String::new(), |[wide, tall]| format!("{}p", wide.min(tall)));
        Watching::get(&window).set_quality_now(now.into());
    }

    /// A new picture of one of them.
    fn picture(&self, spot: &Spot, new: New) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        if new.picture.is_some() {
            self.saw(&spot.which, new.size);
        }
        let (name, models) = (id(&spot.which), &self.0.models);
        let shape = new.size[0] as f32 / new.size[1].max(1) as f32;
        let moved = |last: Moving| Moving {
            shape: if new.picture.is_some() { shape } else { last.shape },
            picture: new.picture.clone().unwrap_or(last.picture),
            light: new.light.clone().unwrap_or(last.light),
            squares: new.squares.clone().unwrap_or(last.squares),
        };
        self.pip_picture(&window, spot, &moved);
        if spot.at == At::Stage {
            if let Some(at) = models.big.iter().position(|row| row.id == name) {
                let last = models.big_moving.row_data(at).unwrap_or_default();
                models.big_moving.set_row_data(at, moved(last));
            }
            return;
        }
        if spot.at != At::Small {
            return;
        }
        if let Some(at) = models.small.iter().position(|row| row.id == name) {
            let last = models.small_moving.row_data(at).unwrap_or_default();
            models.small_moving.set_row_data(at, moved(last));
        }
        let watching = Watching::get(&window);
        if watching.get_corner() == name {
            watching.set_corner_moving(moved(watching.get_corner_moving()));
        }
    }
}

/// The page of a room is open, and not its settings.
fn window_shows_a_room(window: &AppWindow) -> bool {
    !window.get_open().is_empty() && RoomSettings::get(window).get_page() == SettingsPage::None
}

fn tile_at([x, y, width, height]: Tile) -> TileAt {
    TileAt { x, y, width, height }
}

impl Places {
    fn space(&self, gap: f32) -> Space {
        let sides = |sides: [u32; 2]| sides.map(|side| side as f32);
        Space {
            size: sides(self.stage),
            gap,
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
    fn new(outside: Outside, away: Away) -> Self {
        Self {
            now: Now::default(),
            whose: None,
            outside,
            away,
            showed: Showed::default(),
            pressed: None,
            room: None,
            asked_for: None,
            view: View::default(),
            hearing: Hearing::default(),
            quality: Quality::default(),
            places: Places::default(),
            next_places: Places::default(),
            measured: false,
            pip: Carried::default(),
            way: pip::Way::default(),
            told: None,
            quiet: None,
            held: None,
            speaking: HashSet::new(),
        }
    }

    /// What's on the page: of the room I'm in, or of the one I look into.
    fn seen(&self, looks: bool) -> &View {
        if looks { &self.outside.view } else { &self.view }
    }

    /// Someone by their name: their screen, or what they have.
    fn has_it_or_the_other(&self, which: Which) -> Which {
        if which.is_live(self.streams()) {
            which
        } else {
            which.other()
        }
    }

    fn only_one(&self, looks: bool) -> Option<Which> {
        let view = self.seen(looks);
        view.big().first().filter(|_| !view.is_many()).cloned()
    }

    /// A room's page is what's on the screen.
    fn shows(&self, window: &AppWindow) -> bool {
        window_shows_a_room(window) && !crate::window::is_away(window)
    }

    /// Of the room I'm in.
    fn streams(&self) -> &[Stream] {
        let room = self.now.room.as_ref().filter(|_| self.room.is_some());
        room.map_or(&[], |room| &room.streams)
    }

    fn my_code(&self) -> &str {
        self.now.me.as_ref().map_or("", |me| me.code.as_str())
    }

    /// Someone whose voice no longer comes says nothing to me, and the video server doesn't tell when they stop.
    fn speaks(&self, code: &str) -> bool {
        let comes = || self.hearing.needs(&Sound::new(code, Part::Voice), self.heard());
        self.speaking.contains(code) && (code == self.my_code() || comes())
    }

    /// Whose sound comes by itself: whoever is on the stage, or first of those side by side, but me.
    fn heard(&self) -> Option<&str> {
        self.main().map(|which| which.code.as_str())
    }

    /// The one the others see me watch.
    fn main(&self) -> Option<&Which> {
        self.view.main(self.my_code())
    }

    /// What a stream's sound button is about. Someone who shares one thing has their voice in it too.
    fn sounds_of(&self, id: &str) -> Vec<Sound> {
        let Some(which) = which(id) else { return vec![] };
        let mut sounds = vec![Sound::of(&which)];
        let has_the_voice = which.kind == Kind::Screen && !which.other().is_live(self.streams());
        // Where everyone speaks, a voice is its person's and goes with no stream.
        if has_the_voice && self.hearing.voices != Voices::Everyone {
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

mod away;
pub mod chat;
mod chosen;
mod grid;
mod outside;
pub mod pip;
mod row;

#[cfg(test)]
mod demo;
#[cfg(test)]
mod drawn;
#[cfg(test)]
pub mod tests;

/// One takes another's place on the stage. When the other is what's small over it now, that place changes hands too, from
/// where its button is.
fn swaps(
    before: Which,
    now: Which,
    from: [f32; 2],
    corner: Option<&Which>,
    [big, small_over_it]: [At; 2],
) -> Vec<Swap> {
    let of = |which: &Which, is_big: bool| Spot::new(which, if is_big { big } else { small_over_it });
    let small = (corner == Some(&before)).then(|| Swap {
        before: of(&now, false),
        now: of(&before, false),
        from: [1.0, 0.0],
    });
    let stage = Swap {
        before: of(&before, true),
        now: of(&now, true),
        from,
    };
    std::iter::once(stage).chain(small).collect()
}
