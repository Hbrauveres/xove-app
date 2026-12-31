//! The small picture that goes along to the other pages: what it shows, and how it comes and goes. Whether there's one,
//! of whom and where is in the core's `pip`.
use super::{CELL, ENDS, Inside, RESIZED, RESTS, State, found, id, swaps, tile_at};
use crate::{
    App, AppWindow, Moving, Pip, PipSpace, RoomSizes, Scene, SettingsPage, Sharing, Squares, TileAt,
    Watching,
    streams::{At, Seen, Shown, Spot, Swap},
};
use slint::{ComponentHandle, Global, Model, ModelRc, Timer, TimerMode};
use std::{rc::Rc, time::Duration};
use xove_core::{
    pip::{Area, Beside, Kept, Turn},
    room::{Kind, Stream},
    shapes::are_near,
    tiles::{SHAPE, Tile},
    view::Which,
};

/// A little longer than it takes to its corner, and than the ripple back on the stage.
const LANDS: Duration = Duration::from_millis(360);
const RETURNS: Duration = Duration::from_millis(400);
const CLOSES: Duration = Duration::from_millis(200);
/// Wider than this on the screen, the small one of a screen's two tracks would be blurred.
const SMALL_TRACK: u32 = 1280;
/// After the mouse leaves, its row's videos are still asked for this long: it often comes back.
const FORGETS: Duration = Duration::from_secs(3);
/// How big a square of the camera over it is.
const CELL_CORNER: f32 = 5.0 / 1.2;
/// How many squares one of its row has from side to side.
const CELLS_ACROSS: f32 = 32.0;

/// Where it is on its way.
#[derive(Default)]
pub struct Way {
    /// How big its place on the stage was: its picture stays as big until it lands.
    pub from: Option<[u32; 2]>,
    /// The one that goes in squares.
    pub goes: Option<Which>,
    /// The one that comes back to the stage.
    pub returns: Option<Which>,
    /// The camera over it, or the screen.
    corner: Option<Which>,
    /// Who else is live, in the row beside it.
    beside: Beside,
    /// The row shows, or did a moment ago: only then are its videos asked for.
    near: bool,
}

/// Each is for one part of the way, and another part takes its place.
#[derive(Default)]
pub struct Timers {
    lands: Timer,
    goes: Timer,
    returns: Timer,
    closes: Timer,
    sized: Timer,
    far: Timer,
    glides: Timer,
}

fn tile_of(at: &TileAt) -> Tile {
    [at.x, at.y, at.width, at.height]
}

fn area_of(space: &PipSpace) -> Area {
    Area {
        size: [space.wide, space.tall],
        top: space.top,
        part: space.part,
    }
}

/// Where it can be in the window now.
fn area(window: &AppWindow) -> Area {
    let scale = window.window().scale_factor();
    let size = window.window().size();
    let filled = window.get_filled();
    Area {
        size: [size.width, size.height].map(|side| side as f32 / scale),
        top: if filled { 0.0 } else { window.get_bar_height() },
        part: App::get(window).get_part(),
    }
}

fn kept(pip: &Pip) -> Kept {
    Kept {
        size: pip.get_size(),
        at: [pip.get_across(), pip.get_down()],
    }
}

/// Of a place in the window, what this one's middle is: a part of its width and height.
fn middle_in(place: Tile, of: Tile) -> [f32; 2] {
    let [x, y, wide, tall] = of;
    [
        (x + wide / 2.0 - place[0]) / place[2].max(1.0),
        (y + tall / 2.0 - place[1]) / place[3].max(1.0),
    ]
}

impl Inside {
    pub(super) fn listen_pip(&self, window: &AppWindow) {
        let pip = Pip::get(window);
        pip.on_rest(|space, shape, size, across, down| {
            let kept = Kept {
                size,
                at: [across, down],
            };
            tile_at(area_of(&space).rest(kept, shape))
        });
        pip.on_moved(|space, at, x, y| tile_at(area_of(&space).moved(tile_of(&at), [x, y])));
        pip.on_pulled(|space, at, across, down, x, y| {
            let corner = [across as f32, down as f32];
            tile_at(area_of(&space).pulled(tile_of(&at), corner, [x, y]))
        });
        // Written once it rests.
        let (this, shown, writes) = (self.clone(), window.as_weak(), Rc::new(Timer::default()));
        pip.on_keep(move |space, at| {
            let Some(window) = shown.upgrade() else { return };
            let pip = Pip::get(&window);
            let now = area_of(&space).kept(tile_of(&at), kept(&pip));
            pip.set_size(now.size);
            pip.set_across(now.at[0]);
            pip.set_down(now.at[1]);
            this.pip_sized();
            let shown = window.as_weak();
            writes.start(TimerMode::SingleShot, RESTS, move || {
                if let Some(window) = shown.upgrade() {
                    Watching::get(&window).invoke_kept();
                }
            });
        });
        let models = &self.0.models;
        pip.set_row(ModelRc::from(models.pip_row.clone()));
        pip.set_row_moving(ModelRc::from(models.pip_row_moving.clone()));
        let this = self.clone();
        pip.on_nears(move |near| {
            let then = this.clone();
            let turn = move || {
                let was = std::mem::replace(&mut then.0.state.borrow_mut().way.near, near);
                if was != near {
                    then.follow();
                }
            };
            let wait = if near { Duration::ZERO } else { FORGETS };
            this.0.pip.far.start(TimerMode::SingleShot, wait, turn);
        });
        let this = self.clone();
        pip.on_sized(move || this.pip_sized());
        let shown = window.as_weak();
        pip.on_back(move || {
            if let Some(window) = shown.upgrade() {
                window.invoke_back_to_the_room();
            }
        });
        let this = self.clone();
        pip.on_close(move || this.close_pip());
        let shown = window.as_weak();
        pip.on_choose(move |id| {
            if let Some(window) = shown.upgrade() {
                Watching::get(&window).invoke_pick(id);
            }
        });
    }

    /// Its videos come at its size once it stops changing.
    fn pip_sized(&self) {
        let this = self.clone();
        let follow = move || this.follow();
        self.0.pip.sized.start(TimerMode::SingleShot, RESIZED, follow);
    }

    fn close_pip(&self) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        if self.0.state.borrow_mut().pip.close().is_none() {
            return;
        }
        // It fades with what it shows. What still plays of it isn't asked for any more.
        let pip = Pip::get(&window);
        pip.set_closes(true);
        self.land(&window);
        let shown = window.as_weak();
        self.0.pip.closes.start(TimerMode::SingleShot, CLOSES, move || {
            if let Some(window) = shown.upgrade() {
                let pip = Pip::get(&window);
                pip.set_on(false);
                pip.set_closes(false);
            }
        });
        self.follow();
    }

    /// It's in its corner, or nowhere on the way to it.
    fn land(&self, window: &AppWindow) {
        self.0.pip.lands.stop();
        self.0.state.borrow_mut().way.from = None;
        Pip::get(window).set_travels(false);
    }

    /// What the page that shows makes of it. It leaves before anything of the stage is gone.
    pub(super) fn pip_leaves(&self, window: &AppWindow, state: &mut State, page_shows: bool) -> Turn {
        let plays = state.main().cloned();
        let can = plays
            .as_ref()
            .is_some_and(|which| !self.0.screen.cant_show(which));
        let turn = state.pip.follow(page_shows, plays.as_ref(), can);
        let pip = Pip::get(window);
        pip.set_comes_along(state.pip.comes_along());
        if !page_shows {
            pip.set_returned(false);
        }
        let Turn::Leaves(which) = &turn else {
            return turn;
        };
        self.stop_returning(window, state);
        self.0.pip.closes.stop();
        pip.set_closes(false);
        let screen = &self.0.screen;
        screen.carries(&Spot::new(which, At::Stage), Spot::new(which, At::Pip));
        screen.carries(
            &Spot::new(&which.other(), At::Small),
            Spot::new(&which.other(), At::PipCorner),
        );
        let models = &self.0.models;
        state.way.beside = Beside::default();
        // Those of the row go on in this one's, with the picture they had.
        models.pip_row.set_vec(vec![]);
        models.pip_row_moving.set_vec(vec![]);
        for (row, moving) in models.small.iter().zip(models.small_moving.iter()) {
            if let Some(one) = super::which(&row.id) {
                screen.carries(&Spot::new(&one, At::Small), Spot::new(&one, At::PipRow));
                models.pip_row.push(row);
                let squares = Default::default();
                models.pip_row_moving.push(Moving { squares, ..moving });
            }
        }
        // And so do those that were beside it on the stage.
        for (row, moving) in models.big.iter().zip(models.big_moving.iter()) {
            let one = super::which(&row.id).filter(|one| one.code != which.code && !row.leaves);
            if let Some(one) = one {
                screen.carries(&Spot::new(&one, At::Stage), Spot::new(&one, At::PipRow));
                models.pip_row.push(crate::SmallStream {
                    id: row.id,
                    ..Default::default()
                });
                let (light, squares) = Default::default();
                models.pip_row_moving.push(Moving {
                    light,
                    squares,
                    ..moving
                });
            }
        }
        let at = models.big.iter().position(|row| row.id == id(which));
        let moving = at.and_then(|at| models.big_moving.row_data(at));
        pip.set_moving(moving.unwrap_or_default());
        let watching = Watching::get(window);
        let corner = watching.get_corner() == id(&which.other());
        pip.set_corner_moving(if corner {
            watching.get_corner_moving()
        } else {
            Moving::default()
        });
        state.way.corner = Some(which.other()).filter(|_| corner);
        let still = Scene::get(window).get_still() || window.window().is_minimized();
        let from = self.stage_tile(window, state, which).filter(|_| !still);
        state.way.from = from.map(|(_, points)| points);
        if let Some((from, _)) = from {
            pip.set_from(tile_at(from));
            pip.set_from_corner(self.stage_corner(window));
            pip.invoke_leaves();
            let this = self.clone();
            let lands = move || {
                if let Some(window) = this.0.window.upgrade() {
                    this.land(&window);
                    this.follow();
                }
            };
            self.0.pip.lands.start(TimerMode::SingleShot, LANDS, lands);
        }
        pip.set_travels(from.is_some());
        turn
    }

    /// Where it is on the stage, in the window's measure, and how big in the screen's points.
    fn stage_tile(&self, window: &AppWindow, state: &State, which: &Which) -> Option<(Tile, [u32; 2])> {
        let scale = window.window().scale_factor();
        let gap = RoomSizes::get(window).get_tiles_gap() * App::get(window).get_part() * scale;
        let place = state.view.big().iter().position(|one| one == which)?;
        let [left, top, wide, tall] = *self.0.grid.lay(state.places.space(gap)).get(place)?;
        let there = [state.places.at[0] + left, state.places.at[1] + top, wide, tall];
        let points = [wide, tall].map(|side| side.round() as u32);
        (!points.contains(&0)).then(|| (there.map(|side| side / scale), points))
    }

    fn stage_corner(&self, window: &AppWindow) -> f32 {
        let (sizes, watching) = (RoomSizes::get(window), Watching::get(window));
        let corner = match (watching.get_many(), watching.get_filled()) {
            (true, _) => sizes.get_tile_corner(),
            (false, true) => 0.0,
            (false, false) => sizes.get_stage_corner(),
        };
        corner * App::get(window).get_part()
    }

    /// The rest of what happens to it, with the stage as it is now. A ripple of its own, if it has one.
    pub(super) fn pip_goes_on(
        &self,
        window: &AppWindow,
        state: &mut State,
        streams: &[Stream],
        turn: Turn,
    ) -> Vec<Swap> {
        let pip = Pip::get(window);
        let mut ripples = Vec::new();
        let before = match &turn {
            Turn::Changes { before, .. } => Some(before.clone()),
            _ => None,
        };
        match turn {
            Turn::Stays | Turn::Leaves(_) => {}
            Turn::Returns(which) => self.pip_returns(window, state, which),
            Turn::Ends(which) => {
                // In a window that's hidden, or drawn by the processor, nothing goes in squares.
                if !pip.get_closes() {
                    self.pip_ends(window, state, which);
                    pip.set_on(false);
                }
            }
            Turn::Changes { before, now } => {
                let near = {
                    let shapes = self.0.shapes.borrow();
                    are_near(shapes.of(&before), shapes.of(&now))
                };
                if near {
                    let at = tile_of(&window.get_pip_at());
                    let from = state.pressed.map_or([0.5; 2], |[x, y]| {
                        [(x - at[0]) / at[2].max(1.0), (y - at[1]) / at[3].max(1.0)]
                    });
                    let corner = state.way.corner.as_ref();
                    ripples = swaps(before, now.clone(), from, corner, [At::Pip, At::PipCorner]);
                    if self.0.screen.size(&now).is_none() {
                        // Nothing of it came yet: what's there is the last one's.
                        pip.set_moving(Moving {
                            shape: 0.0,
                            ..pip.get_moving()
                        });
                    }
                } else {
                    // It has a place of its own shape: the last one goes from the one it had.
                    self.pip_ends(window, state, before);
                    pip.set_moving(Moving::default());
                }
            }
        }
        self.pip_shows(window, state, streams);
        ripples.extend(self.pip_row(window, state, streams, before));
        ripples
    }

    fn pip_returns(&self, window: &AppWindow, state: &mut State, which: Which) {
        let pip = Pip::get(window);
        let at = tile_of(&window.get_pip_at());
        self.0.pip.lands.stop();
        state.way.from = None;
        self.0.screen.carries(
            &Spot::new(&which.other(), At::PipCorner),
            Spot::new(&which.other(), At::Small),
        );
        let models = &self.0.models;
        for (row, moving) in models.pip_row.iter().zip(models.pip_row_moving.iter()) {
            let Some(one) = super::which(&row.id) else {
                continue;
            };
            if let Some(at) = models.small.iter().position(|small| small.id == row.id) {
                self.0
                    .screen
                    .carries(&Spot::new(&one, At::PipRow), Spot::new(&one, At::Small));
                models.small_moving.set_row_data(at, moving);
            }
        }
        let stage = self.stage_tile(window, state, &which);
        let plays = !Squares::get(window).get_plain() && !Scene::get(window).get_still();
        let (small, big) = (Spot::new(&which, At::Pip), Spot::new(&which, At::Stage));
        let comes = stage
            .filter(|_| plays)
            .filter(|(stage, _)| self.0.screen.returns(&small, big, middle_in(*stage, at)));
        if let Some((stage, _)) = comes {
            self.goes(window, state, which.clone(), at, RETURNS);
            pip.set_stage(tile_at(stage));
            pip.set_stage_corner(self.stage_corner(window));
            pip.set_returns_moving(Moving::default());
            pip.set_returns(id(&which));
            state.way.returns = Some(which);
            let this = self.clone();
            let ends = move || {
                if let Some(window) = this.0.window.upgrade() {
                    let state = &mut *this.0.state.borrow_mut();
                    this.stop_returning(&window, state);
                    Pip::get(&window).set_returned(true);
                }
            };
            self.0.pip.returns.start(TimerMode::SingleShot, RETURNS, ends);
        }
        pip.set_on(false);
        pip.set_travels(false);
    }

    fn stop_returning(&self, window: &AppWindow, state: &mut State) {
        self.0.pip.returns.stop();
        state.way.returns = None;
        let pip = Pip::get(window);
        pip.set_returns("".into());
        pip.set_returns_moving(Moving::default());
    }

    /// Its last picture goes in squares, where it is.
    fn pip_ends(&self, window: &AppWindow, state: &mut State, which: Which) {
        let at = tile_of(&window.get_pip_at());
        self.0.pip.lands.stop();
        state.way.from = None;
        if !Squares::get(window).get_plain() {
            self.goes(window, state, which, at, ENDS);
        }
        Pip::get(window).set_travels(false);
    }

    fn goes(&self, window: &AppWindow, state: &mut State, which: Which, at: Tile, takes: Duration) {
        let pip = Pip::get(window);
        pip.set_goes_moving(pip.get_moving());
        pip.set_goes_at(tile_at(at));
        pip.set_goes_corner(RoomSizes::get(window).get_pip_corner() * App::get(window).get_part());
        pip.set_goes(true);
        state.way.goes = Some(which);
        let this = self.clone();
        self.0.pip.goes.start(TimerMode::SingleShot, takes, move || {
            this.0.state.borrow_mut().way.goes = None;
            if let Some(window) = this.0.window.upgrade() {
                let pip = Pip::get(&window);
                pip.set_goes(false);
                pip.set_goes_moving(Moving::default());
            }
        });
    }

    /// What it says of the one it shows.
    fn pip_shows(&self, window: &AppWindow, state: &mut State, streams: &[Stream]) {
        let pip = Pip::get(window);
        let Some(which) = state.pip.shown().cloned() else {
            return;
        };
        let Some(stream) = found(streams, &which) else {
            return;
        };
        let row = self.big_row(state, stream, 0);
        let mine = which.code == state.my_code();
        let their = match (mine, which.kind) {
            (true, Kind::Screen) => "Your screen".into(),
            (true, Kind::Camera) => "Your camera".into(),
            (false, Kind::Screen) => format!("{}'s screen", stream.name),
            (false, Kind::Camera) => format!("{}'s camera", stream.name),
        };
        let covered = mine && which.kind == Kind::Screen && Sharing::get(window).get_covered();
        pip.set_loading(
            if covered {
                "You are sharing the screen this window is on".into()
            } else if mine {
                "You are sharing your screen".into()
            } else if row.cant_show {
                format!("{their} can't be shown")
            } else {
                format!("Loading {their}")
            }
            .into(),
        );
        if covered {
            // Its last picture had this window in it.
            pip.set_moving(Moving::default());
        }
        pip.set_rests(mine || row.cant_show);
        pip.set_mine(mine);
        let name = if mine { their.into() } else { row.name.clone() };
        pip.set_stream(crate::BigStream { name, ..row });
        pip.set_shape(self.0.shapes.borrow().of(&which));
        let other = Some(which.other()).filter(|other| other.is_live(streams));
        let name = other.as_ref().map(id).unwrap_or_default();
        if pip.get_corner() != name {
            if state.way.corner != other {
                pip.set_corner_moving(Moving::default());
            }
            pip.set_corner(name);
        }
        pip.set_corner_camera(which.kind == Kind::Screen);
        state.way.corner = other;
        pip.set_trouble(Watching::get(window).get_problem());
        pip.set_on(true);
    }

    /// Everybody else who's live, one for each: their screen, if they share both. The one chosen here gives its place to
    /// the one that was in the picture, in a ripple.
    fn pip_row(
        &self,
        window: &AppWindow,
        state: &mut State,
        streams: &[Stream],
        before: Option<Which>,
    ) -> Option<Swap> {
        let shown = state.pip.shown().cloned()?;
        let mut live: Vec<&str> = Vec::new();
        for stream in streams {
            if !live.contains(&stream.code.as_str()) {
                live.push(&stream.code);
            }
        }
        let before = before.filter(|before| before.code != shown.code);
        let last = before.as_ref().map(|before| before.code.as_str());
        let codes = state.way.beside.follow(&live, last, &shown.code);
        let first = |code: &str| {
            let theirs = streams.iter().filter(|stream| stream.code == code);
            theirs.min_by_key(|stream| stream.kind)
        };
        let rows: Vec<_> = codes
            .iter()
            .filter_map(|code| first(code))
            .map(|stream| self.small_row(state, &state.view, None, &[Which::from(stream)], stream))
            .collect();
        let (model, moving) = (&self.0.models.pip_row, &self.0.models.pip_row_moving);
        if model.row_count() == rows.len() {
            // Each place stays what it was, with the keyboard on it.
            let had: Vec<_> = model.iter().map(|row| row.id).zip(moving.iter()).collect();
            for (at, row) in rows.into_iter().enumerate() {
                if had[at].0 != row.id {
                    let its = had.iter().find(|(id, _)| *id == row.id);
                    moving.set_row_data(at, its.map(|(_, moving)| moving.clone()).unwrap_or_default());
                }
                if model.row_data(at).as_ref() != Some(&row) {
                    model.set_row_data(at, row);
                }
            }
        } else if !state.way.near {
            super::side_by_side(model, moving, rows);
        } else {
            let pip = Pip::get(window);
            pip.set_row_glides(true);
            let shown = window.as_weak();
            let glides = &self.0.pip.glides;
            glides.start(TimerMode::SingleShot, super::ROW_GLIDES, move || {
                if let Some(window) = shown.upgrade() {
                    Pip::get(&window).set_row_glides(false);
                }
            });
            super::side_by_side(model, moving, rows);
        }
        let [now, before] = [&shown, &before?].map(|which| first(&which.code).map(Which::from));
        Some(Swap {
            before: Spot::new(&now?, At::PipRow),
            now: Spot::new(&before?, At::PipRow),
            from: [0.5; 2],
        })
    }

    /// The places of it, of what's over it and of its row, and what's downloaded for them. On its way it keeps what it had
    /// on the stage.
    pub(super) fn pip_places(&self, window: &AppWindow, state: &State) -> (Vec<(Spot, Shown)>, Vec<Seen>) {
        let Some(which) = state.pip.shown().filter(|_| !window.window().is_minimized()) else {
            return Default::default();
        };
        let (scale, part) = (window.window().scale_factor(), App::get(window).get_part());
        let (sizes, pip) = (RoomSizes::get(window), Pip::get(window));
        let [x, y, wide, tall] = area(window).rest(kept(&pip), pip.get_shape());
        let room = [wide, tall].map(|side| (side * scale).round() as u32);
        let shown = |room: [u32; 2], at: [f32; 2], cell: f32, corner: f32| Shown {
            room,
            at,
            cell: cell * part * scale,
            corner,
            ..Shown::default()
        };
        let seen = |which: &Which, big: bool, shown: [u32; 2]| Seen {
            which: which.clone(),
            big,
            shown,
            quality: state.quality,
        };
        let corner = sizes.get_pip_corner() * part * scale;
        let travels = state.way.from;
        let its = match travels {
            Some(room) => shown(room, [0.0; 2], CELL, self.stage_corner(window) * scale),
            None => shown(room, [x * scale, y * scale], CELL, corner),
        };
        let first = Spot::new(which, At::Pip);
        let mut places = vec![(first, its)];
        let big = travels.is_some() || its.room[0] > SMALL_TRACK;
        let mut all = vec![seen(which, big, its.room)];
        if let Some(other) = &state.way.corner {
            let wide = wide * sizes.get_pip_cam();
            let room = [wide, wide / SHAPE].map(|side| (side * scale).round() as u32);
            let corner = sizes.get_pip_cam_corner() * part * scale;
            let spot = Spot::new(other, At::PipCorner);
            places.push((spot, shown(room, [0.0; 2], CELL_CORNER, corner)));
            all.push(seen(other, false, room));
        }
        // They keep the last picture they had until the row shows again.
        let room = [pip.get_row_wide(), pip.get_row_tall()].map(|side| (side * scale).round() as u32);
        let corner = sizes.get_pile_small_corner() * part * scale;
        for row in self.0.models.pip_row.iter() {
            let Some(one) = super::which(&row.id) else {
                continue;
            };
            let one_of_them = Shown {
                fills: true,
                cell: room[0] as f32 / CELLS_ACROSS,
                ..shown(room, [0.0; 2], 0.0, corner)
            };
            places.push((Spot::new(&one, At::PipRow), one_of_them));
            if state.way.near {
                all.push(seen(&one, false, room));
            }
        }
        (places, all)
    }

    /// Something new of what's on its way back, or in it. Whether it was for one of these places.
    pub(super) fn pip_picture(&self, window: &AppWindow, spot: &Spot, moved: &dyn Fn(Moving) -> Moving) {
        let (name, pip) = (id(&spot.which), Pip::get(window));
        match spot.at {
            At::Pip if pip.get_on() && pip.get_stream().id == name => {
                pip.set_moving(moved(pip.get_moving()));
            }
            At::Pip if pip.get_goes() => pip.set_goes_moving(moved(pip.get_goes_moving())),
            At::PipCorner if pip.get_corner() == name => {
                pip.set_corner_moving(moved(pip.get_corner_moving()));
            }
            At::PipRow => {
                let models = &self.0.models;
                if let Some(at) = models.pip_row.iter().position(|row| row.id == name) {
                    let last = models.pip_row_moving.row_data(at).unwrap_or_default();
                    models.pip_row_moving.set_row_data(at, moved(last));
                }
            }
            At::Stage if pip.get_returns() == name => {
                pip.set_returns_moving(moved(pip.get_returns_moving()));
            }
            _ => {}
        }
    }

    /// The page with the stage is the one that's open. A window in the taskbar doesn't change that.
    pub(super) fn is_on_stage(window: &AppWindow, inside: bool) -> bool {
        inside && crate::RoomSettings::get(window).get_page() == SettingsPage::None
    }
}

/// "BIA screen" of what the small picture shows.
#[cfg(test)]
pub fn of(window: &AppWindow) -> slint::SharedString {
    let pip = Pip::get(window);
    if pip.get_on() {
        pip.get_stream().id
    } else {
        "".into()
    }
}

#[cfg(test)]
impl Inside {
    /// As the window does once it has a graphics card, and before each frame.
    pub fn draws_on(&self, device: &slint::wgpu_30::wgpu::Device, queue: &slint::wgpu_30::wgpu::Queue) {
        self.0.screen.draw_on(Some((device, queue)));
    }

    pub fn draws(&self, by: Duration) {
        self.0.screen.look();
        self.0.screen.step_by(by);
    }
}
