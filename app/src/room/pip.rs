//! The small picture that goes along to the other pages: what it shows, and how it comes and goes. Whether there's one,
//! of whom and where is in the core's `pip`.
use super::{CELL, ENDS, Inside, RESIZED, RESTS, State, found, id, swaps, tile_at};
use crate::{
    App, AppWindow, Moving, Pip, PipSpace, RoomSizes, Scene, SettingsPage, Sharing, Squares, TileAt,
    Watching,
    streams::{At, Seen, Shown, Spot, Swap},
};
use slint::{ComponentHandle, Global, Model, Timer, TimerMode};
use std::{rc::Rc, time::Duration};
use xove_core::{
    pip::{Area, Kept, Turn},
    room::{Kind, Stream},
    shapes::are_near,
    tiles::{SHAPE, Tile},
    view::Which,
};

/// A little longer than it takes to its corner, and than the ripple back on the stage.
const LANDS: Duration = Duration::from_millis(360);
const RETURNS: Duration = Duration::from_millis(400);
const CLOSES: Duration = Duration::from_millis(200);
/// How big a square of the camera over it is.
const CELL_CORNER: f32 = 5.0 / 1.2;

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
}

/// Each is for one part of the way, and another part takes its place.
#[derive(Default)]
pub struct Timers {
    lands: Timer,
    goes: Timer,
    returns: Timer,
    closes: Timer,
    sized: Timer,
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

    /// The places of it and of what's over it, and what's downloaded for them. On its way it keeps what it had on the
    /// stage.
    pub(super) fn pip_places(&self, window: &AppWindow, state: &State) -> Vec<((Spot, Shown), Seen)> {
        let Some(which) = state.pip.shown().filter(|_| !window.window().is_minimized()) else {
            return vec![];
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
        let mut all = vec![((first, its), seen(which, travels.is_some(), its.room))];
        if let Some(other) = &state.way.corner {
            let wide = wide * sizes.get_pip_cam();
            let room = [wide, wide / SHAPE].map(|side| (side * scale).round() as u32);
            let corner = sizes.get_pip_cam_corner() * part * scale;
            let spot = Spot::new(other, At::PipCorner);
            all.push((
                (spot, shown(room, [0.0; 2], CELL_CORNER, corner)),
                seen(other, false, room),
            ));
        }
        all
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
