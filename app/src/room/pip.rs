//! The small picture that goes along to the other pages: what it shows, and how it comes and goes. Whether there's one,
//! of whom and where is in the core's `pip`.
use super::{CELL, ENDS, Inside, RESIZED, RESTS, State, found, id, swaps, tile_at};
use crate::{
    App, AppWindow, Moving, Pip, PipSpace, Pressed, RoomSizes, Rows, Scene, SettingsPage, Sharing, Squares,
    TileAt, Voice, Watching,
    frame::Frame,
    over::{Desk, Over, corner_of, kept},
    place::{Rect, Screen},
    sharing::Controls,
    streams::{At, Seen, Shown, Spot, Swap},
};
use slint::{ComponentHandle, Global, Model, ModelRc, Timer, TimerMode, winit_030::WinitWindowAccessor};
use std::{cell::Cell, rc::Rc, time::Duration};
use xove_core::{
    pip::{Area, Beside, Kept, Out, Turn},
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

/// The two at once while it goes from one window to the other: the new one needs a moment for its first picture.
const HANDS_OVER: Duration = Duration::from_millis(50);
/// From the stage it stays this far over the stage's foot, in a small window: what's under it is still used.
const OVER_THE_FOOT: f32 = 16.0 / 1.2;
/// The first of the piles of the row in the window over the other programs.
const PILES_OVER: i32 = 4;

/// The window that has the small picture: Xovê's own, or the one over the other programs.
enum Holder {
    Inside(AppWindow),
    Over(Rc<Over>),
}

impl Holder {
    fn pip(&self) -> Pip<'_> {
        match self {
            Self::Inside(window) => Pip::get(window),
            Self::Over(over) => over.pip(),
        }
    }

    fn is_over(&self) -> bool {
        matches!(self, Self::Over(_))
    }

    /// Where it is right now, in its window.
    fn at(&self) -> Tile {
        match self {
            Self::Inside(window) => tile_of(&window.get_pip_at()),
            Self::Over(over) => over.at(),
        }
    }

    fn area(&self) -> Area {
        match self {
            Self::Inside(window) => area(window),
            Self::Over(over) => over.area(),
        }
    }

    fn scale(&self) -> f32 {
        match self {
            Self::Inside(window) => window.window().scale_factor(),
            Self::Over(over) => over.screen().map_or(1.0, |screen| screen.scale as f32),
        }
    }

    fn corner(&self) -> [f32; 2] {
        match self {
            Self::Inside(window) => corner_of(window.window()),
            Self::Over(over) => over
                .screen()
                .map_or([0.0; 2], |screen| [screen.free.x as f32, screen.free.y as f32]),
        }
    }

    /// A place of this window, as one of the other's: both are somewhere on the screens.
    fn place_in(&self, other: &Self, [x, y, wide, tall]: Tile) -> Tile {
        let (from, to, by) = (self.corner(), other.corner(), self.scale() / other.scale());
        let along = |at: f32, side: usize| at * by + (from[side] - to[side]) / other.scale();
        [along(x, 0), along(y, 1), wide * by, tall * by]
    }
}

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
    /// Another program is in use, and Xovê is out of sight.
    elsewhere: bool,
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
    hands: Timer,
}

fn tile_of(at: &TileAt) -> Tile {
    [at.x, at.y, at.width, at.height]
}

fn area_of(space: &PipSpace) -> Area {
    Area {
        size: [space.wide, space.tall],
        top: space.top,
        part: space.part,
        bar: tile_of(&space.bar),
        row: space.row,
    }
}

/// Where it can be in the window now.
fn area(window: &AppWindow) -> Area {
    let scale = window.window().scale_factor();
    let size = window.window().size();
    let filled = window.get_filled();
    let (pip, part) = (Pip::get(window), App::get(window).get_part());
    let row = pip.get_row().row_count() > 0;
    let gap = RoomSizes::get(window).get_row_small_gap() * part;
    Area {
        size: [size.width, size.height].map(|side| side as f32 / scale),
        top: if filled { 0.0 } else { window.get_bar_height() },
        part,
        bar: tile_of(&window.get_bar_under_pip()),
        row: if row { pip.get_row_tall() + gap } else { 0.0 },
    }
}

fn keep(pip: &Pip, now: Kept) {
    pip.set_size(now.size);
    pip.set_across(now.at[0]);
    pip.set_down(now.at[1]);
}

/// Xovê's window on the screens, and the screen it's on, also while it's in the taskbar.
fn screen_of(window: &AppWindow, over: &Over) -> Option<Screen> {
    let frame = window
        .window()
        .with_winit_window(Frame::of)
        .flatten()
        .filter(|_| over.is_real());
    if let Some(frame) = frame {
        return frame.screen();
    }
    let ([x, y], size) = (corner_of(window.window()), window.window().size());
    over.screen_of(Rect {
        x: x as i32,
        y: y as i32,
        width: size.width as i32,
        height: size.height as i32,
    })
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
        self.listen_one(&Holder::Inside(window.clone_strong()));
        let pip = Pip::get(window);
        let this = self.clone();
        pip.on_go_out(move || this.pip_goes_out(Out::ByHand));
        let (this, by_itself) = (self.clone(), window.as_weak());
        window.on_elsewhere(move |yes| {
            {
                let state = &mut *this.0.state.borrow_mut();
                state.way.elsewhere = yes;
                if !yes {
                    state.pip.is_back();
                }
            }
            if yes
                && by_itself
                    .upgrade()
                    .is_some_and(|window| Watching::get(&window).get_pip_by_itself())
            {
                this.pip_goes_out(Out::Away);
            }
            this.follow();
        });
        let this = self.clone();
        window.on_closes(move || {
            if let Some(over) = this.over() {
                over.closes();
            }
        });
    }

    /// What the piece asks for, in either window.
    fn listen_one(&self, holder: &Holder) {
        let (pip, is_over) = (holder.pip(), holder.is_over());
        pip.on_rest(|space, shape, size, across, down| {
            let kept = Kept {
                size,
                at: [across, down],
            };
            tile_at(area_of(&space).rest(kept, shape))
        });
        pip.on_clear(|space, at| tile_at(area_of(&space).clear(tile_of(&at))));
        pip.on_moved(|space, at, x, y| tile_at(area_of(&space).moved(tile_of(&at), [x, y])));
        pip.on_pulled(|space, at, across, down, x, y| {
            let corner = [across as f32, down as f32];
            tile_at(area_of(&space).pulled(tile_of(&at), corner, [x, y]))
        });
        // Written once it rests.
        let (this, writes) = (self.clone(), Rc::new(Timer::default()));
        pip.on_keep(move |space, at| {
            let Some(window) = this.0.window.upgrade() else {
                return;
            };
            let mine = this.holder(&window, is_over);
            let now = area_of(&space).kept(tile_of(&at), kept(&mine.pip()));
            keep(&mine.pip(), now);
            if let Holder::Over(over) = &mine {
                // The next time it's inside, it's there too.
                keep(&Pip::get(&window), now);
                over.let_go(screen_of(&window, over));
                Pip::get(&window).set_screen(
                    over.home()
                        .map(|[x, y]| format!("{x},{y}"))
                        .unwrap_or_default()
                        .into(),
                );
            }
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
            if this.0.is_over.get() != is_over {
                return;
            }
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
        let this = self.clone();
        pip.on_back(move || {
            this.back_to_the_room(is_over);
        });
        let this = self.clone();
        pip.on_exit(move || this.pip_comes_in());
        let this = self.clone();
        pip.on_close(move || this.close_pip());
        let this = self.clone();
        pip.on_watch(move |id| {
            let Some(window) = this.0.window.upgrade() else {
                return;
            };
            if let mine @ Holder::Over(_) = this.holder(&window, is_over) {
                // The ripple starts where it was pressed, which is in the other window.
                let from = match &mine {
                    Holder::Over(over) => Pressed::get(&over.window),
                    Holder::Inside(window) => Pressed::get(window),
                };
                let inside = Holder::Inside(window.clone_strong());
                let [x, y, ..] = mine.place_in(&inside, [from.get_x(), from.get_y(), 0.0, 0.0]);
                let pressed = Pressed::get(&window);
                pressed.set_x(x);
                pressed.set_y(y);
            }
            Watching::get(&window).invoke_pick(id);
        });
    }

    /// From the small picture in one of the windows. Whether its page is there now: what isn't saved is asked about first.
    fn back_to_the_room(&self, is_over: bool) -> bool {
        let Some(window) = self.0.window.upgrade() else {
            return false;
        };
        let mine = self.holder(&window, is_over);
        if mine.is_over() && self.is_seen_with(&window, &mine) {
            // The page that's there goes from where this one is, as from inside.
            let inside = Holder::Inside(window.clone_strong());
            Pip::get(&window).set_back_from(tile_at(mine.place_in(&inside, mine.at())));
        }
        // Its page first: from here it goes right to the stage.
        window.invoke_back_to_the_room();
        Pip::get(&window).set_back_from(TileAt::default());
        if is_over {
            self.pip_comes_in();
            crate::window::come_forward(&window);
        }
        window.get_at_mine()
    }

    /// My microphone, my camera and my share are in the window over the other programs too, once there's one.
    pub fn has_controls(&self, controls: Controls) {
        if let Some(over) = self.over() {
            self.gives_controls(&controls, &over);
        }
        *self.0.controls.borrow_mut() = Some(controls);
    }

    fn gives_controls(&self, controls: &Controls, over: &Over) {
        let this = self.clone();
        controls.are_also_in(&over.window, move || this.back_to_the_room(true));
    }

    /// What I hear, and what I may do in the room I'm in: the same in both windows.
    pub(super) fn tells_over(&self, window: &AppWindow) {
        if let Some(over) = self.over() {
            self.tells_one(window, &over);
        }
    }

    fn tells_one(&self, window: &AppWindow, over: &Over) {
        Voice::get(&over.window).set_silent(Voice::get(window).get_silent());
        over.window.set_may_invite(window.get_mine_may_invite());
    }

    fn over(&self) -> Option<Rc<Over>> {
        self.0.over.borrow().clone()
    }

    /// One of the two windows. While the other one isn't made, it's Xovê's own.
    fn holder(&self, window: &AppWindow, over: bool) -> Holder {
        match self.over().filter(|_| over) {
            Some(over) => Holder::Over(over),
            None => Holder::Inside(window.clone_strong()),
        }
    }

    /// From now on the small picture can go over the other programs. Its window is made the first time that I watch
    /// something.
    pub fn may_go_over(&self, desk: Desk) {
        *self.0.desk.borrow_mut() = Some(desk);
        self.follow();
    }

    /// Not from inside what's going on: a window takes a moment to be made.
    fn makes_over(&self) {
        let Some(desk) = self.0.desk.borrow_mut().take() else {
            return;
        };
        let (this, desk) = (self.clone(), Cell::new(Some(desk)));
        Timer::single_shot(Duration::ZERO, move || {
            let (Some(desk), Some(window)) = (desk.take(), this.0.window.upgrade()) else {
                return;
            };
            let (screen, shown) = (this.0.screen.clone(), window.as_weak());
            let shares = move || {
                shown
                    .upgrade()
                    .is_some_and(|window| Sharing::get(&window).get_is_screen())
            };
            let shown = window.as_weak();
            let tells = move |out| {
                if let Some(window) = shown.upgrade() {
                    Sharing::get(&window).set_left_out(out);
                }
            };
            let real = matches!(desk, Desk::Windows);
            let over = match Over::new(desk, move || screen.step(), shares, tells) {
                Ok(over) => over,
                Err(error) => return eprintln!("Nothing goes over the other programs: {error}"),
            };
            this.fill_over(&window, &over);
            if !real {
                return this.has_over(&window, over);
            }
            let near = screen_of(&window, &over);
            let made = async move {
                if over.opens(near).await {
                    this.has_over(&window, over);
                }
            };
            slint::spawn_local(made).expect("the window's thread is this one");
        });
    }

    fn has_over(&self, window: &AppWindow, over: Rc<Over>) {
        let home = Pip::get(window).get_screen();
        let home = home
            .split_once(',')
            .and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]));
        over.lives_on(home);
        *self.0.over.borrow_mut() = Some(over);
        Pip::get(window).set_can_go_out(true);
    }

    /// Everything the small picture asks its window for.
    fn fill_over(&self, window: &AppWindow, over: &Rc<Over>) {
        self.listen_one(&Holder::Over(over.clone()));
        over.pip().set_piles(PILES_OVER);
        let rows = Rows::get(&over.window);
        rows.on_lay(|ask| super::row::lay(&ask));
        rows.set_squares(ModelRc::from(self.0.models.piles.clone()));
        let (this, weak) = (self.clone(), Rc::downgrade(over));
        rows.on_pile_shows(move |pile, id, wide, tall| {
            if let (Some(window), Some(over)) = (this.0.window.upgrade(), weak.upgrade()) {
                let mine = Holder::Over(over);
                this.pile_shows(&window, pile, &id, [wide, tall], mine.scale(), mine.area().part);
            }
        });
        let theirs = Watching::get(&over.window);
        let shown = window.as_weak();
        theirs.on_set_sound(move |id, on| {
            if let Some(window) = shown.upgrade() {
                Watching::get(&window).invoke_set_sound(id, on);
            }
        });
        let shown = window.as_weak();
        theirs.on_set_volume(move |id, volume| {
            if let Some(window) = shown.upgrade() {
                Watching::get(&window).invoke_set_volume(id, volume);
            }
        });
        self.tells_one(window, over);
        if let Some(controls) = &*self.0.controls.borrow() {
            self.gives_controls(controls, over);
        }
        let shown = window.as_weak();
        Voice::get(&over.window).on_silence(move |silent| {
            if let Some(window) = shown.upgrade() {
                Voice::get(&window).invoke_silence(silent);
            }
        });
        let shown = window.as_weak();
        over.window.on_exits_room(move || {
            if let Some(window) = shown.upgrade() {
                window.invoke_exit_mine();
            }
        });
        let this = self.clone();
        over.window.on_invites(move || {
            if this.back_to_the_room(true)
                && let Some(window) = this.0.window.upgrade()
            {
                window.invoke_invite_people();
            }
        });
        let this = self.clone();
        over.window.on_stops(move || {
            this.close_pip();
            if let Some(window) = this.0.window.upgrade() {
                Sharing::get(&window).invoke_stop();
            }
        });
    }

    fn pip_goes_out(&self, how: Out) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        if self.over().is_none() || !self.0.state.borrow_mut().pip.go_out(how) {
            return;
        }
        self.follow();
        if how == Out::ByHand {
            // There's nothing to fill the screen with.
            Watching::get(&window).set_filled(false);
        }
    }

    fn pip_comes_in(&self) {
        if self.0.state.borrow_mut().pip.come_in() {
            self.follow();
        }
    }

    /// Nothing of it is in the window over the others any more.
    fn puts_over_away(&self) {
        if let Some(over) = self.over() {
            let pip = over.pip();
            if !pip.get_on() && !pip.get_goes() {
                over.hides();
                self.0.is_over.set(false);
            }
        }
    }

    /// From one window to the other. On the same screen it glides from where it was.
    fn hands_over(&self, window: &AppWindow, state: &mut State, to_over: bool) {
        let (from, to) = (self.holder(window, !to_over), self.holder(window, to_over));
        let was = from.at();
        self.0.pip.lands.stop();
        self.0.pip.closes.stop();
        self.comes_to(window, &to);
        self.0.is_over.set(to_over);
        let (old, new) = (from.pip(), to.pip());
        new.set_closes(false);
        new.set_moving(old.get_moving());
        new.set_corner_moving(old.get_corner_moving());
        new.set_corner(old.get_corner());
        new.set_shape(old.get_shape());
        state.way.from = None;
        let corner = RoomSizes::get(window).get_pip_corner() * from.area().part;
        let there = self.is_seen_with(window, &to).then(|| from.place_in(&to, was));
        self.starts(&to, there, corner);
        let this = self.clone();
        self.0
            .pip
            .hands
            .start(TimerMode::SingleShot, HANDS_OVER, move || {
                if let Some(window) = this.0.window.upgrade() {
                    this.holder(&window, !this.0.is_over.get()).pip().set_on(false);
                    if !this.0.is_over.get() {
                        this.puts_over_away();
                    }
                }
            });
    }

    /// The other window shows, if that's where it goes, with the place it had.
    fn comes_to(&self, window: &AppWindow, to: &Holder) {
        if let Holder::Over(over) = to {
            keep(&over.pip(), kept(&Pip::get(window)));
            if let Some(screen) = screen_of(window, over) {
                over.comes(screen);
            }
        }
    }

    /// Whether something can be seen going from Xovê's window to this one, or back.
    fn is_seen_with(&self, window: &AppWindow, to: &Holder) -> bool {
        let over = self.over().filter(|over| to.is_over() || over.is_shown());
        let same = over.is_none_or(|over| {
            let of = |screen: Option<Screen>| screen.map(|screen| screen.whole);
            of(over.screen()) == of(screen_of(window, &over))
        });
        same && !Scene::get(window).get_still() && !window.window().is_minimized()
    }

    /// On its way from a place in its window, or there at once: over the other programs it fades in then.
    fn starts(&self, to: &Holder, from: Option<Tile>, corner: f32) {
        let pip = to.pip();
        if let Some(from) = from {
            pip.set_from(tile_at(from));
            pip.set_from_corner(corner);
            pip.invoke_leaves();
            let this = self.clone();
            let lands = move || {
                if let Some(window) = this.0.window.upgrade() {
                    this.land(&window);
                    this.follow();
                }
            };
            self.0.pip.lands.start(TimerMode::SingleShot, LANDS, lands);
        } else if let Holder::Over(over) = to {
            over.waits_to_fade();
        }
        pip.set_travels(from.is_some());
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
        let is_over = self.0.is_over.get();
        self.holder(&window, is_over).pip().set_closes(true);
        self.land(&window);
        let this = self.clone();
        self.0.pip.closes.start(TimerMode::SingleShot, CLOSES, move || {
            if let Some(window) = this.0.window.upgrade() {
                let holder = this.holder(&window, is_over);
                holder.pip().set_on(false);
                holder.pip().set_closes(false);
                if is_over {
                    this.puts_over_away();
                }
            }
        });
        self.follow();
    }

    /// It's in its corner, or nowhere on the way to it.
    fn land(&self, window: &AppWindow) {
        self.0.pip.lands.stop();
        self.0.state.borrow_mut().way.from = None;
        self.holder(window, self.0.is_over.get()).pip().set_travels(false);
    }

    /// What the page that shows makes of it. It leaves before anything of the stage is gone.
    pub(super) fn pip_leaves(&self, window: &AppWindow, state: &mut State, page_shows: bool) -> Turn {
        let plays = state.main().cloned();
        let can = plays
            .as_ref()
            .is_some_and(|which| !self.0.screen.cant_show(which));
        let turn = state.pip.follow(page_shows, plays.as_ref(), can);
        let (inside, out) = (Pip::get(window), state.pip.out());
        inside.set_comes_along(state.pip.comes_along());
        inside.set_out(out.is_some());
        if page_shows && state.pip.comes_along() {
            self.makes_over();
        }
        let exits = page_shows && out == Some(Out::ByHand) && !state.way.elsewhere;
        if let Some(over) = self.over() {
            over.pip().set_exits(exits);
        }
        let Turn::Leaves(which) = &turn else {
            if state.pip.shown().is_some() && out.is_some() != self.0.is_over.get() {
                self.hands_over(window, state, out.is_some());
            }
            return turn;
        };
        self.stop_returning(window, state);
        self.0.pip.closes.stop();
        self.0.pip.hands.stop();
        // What's left of the last time goes at once.
        let last = self.holder(window, self.0.is_over.get());
        last.pip().set_closes(false);
        if last.is_over() != out.is_some() {
            last.pip().set_on(false);
            last.pip().set_goes(false);
            self.puts_over_away();
        }
        let holder = self.holder(window, out.is_some());
        self.comes_to(window, &holder);
        self.0.is_over.set(holder.is_over());
        let pip = holder.pip();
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
                // The room's own row stays while its page does.
                if !page_shows {
                    screen.carries(&Spot::new(&one, At::Small), Spot::new(&one, At::PipRow));
                }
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
        state.way.corner = corner.then(|| which.other());
        let from = self
            .stage_tile(window, state, which)
            .filter(|_| self.is_seen_with(window, &holder));
        state.way.from = from.map(|(_, points)| points);
        let from = from.map(|(from, _)| Holder::Inside(window.clone_strong()).place_in(&holder, from));
        if let Some(from) = from.filter(|_| out == Some(Out::ByHand)) {
            // The room goes on being used under it.
            let (area, was) = (holder.area(), kept(&pip));
            let rest = area.rest(was, self.0.shapes.borrow().of(which));
            let foot = from[1] + from[3] - OVER_THE_FOOT * area.part;
            keep(&pip, area.kept(area.over(rest, foot), was));
            keep(&Pip::get(window), kept(&pip));
        }
        let corner = self.stage_corner(window) * window.window().scale_factor() / holder.scale();
        self.starts(&holder, from, corner);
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
        let holder = self.holder(window, self.0.is_over.get());
        let pip = holder.pip();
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
                    if holder.is_over() {
                        self.puts_over_away();
                    }
                }
            }
            Turn::Changes { before, now } => {
                let near = {
                    let shapes = self.0.shapes.borrow();
                    are_near(shapes.of(&before), shapes.of(&now))
                };
                if near {
                    let at = holder.at();
                    let inside = Holder::Inside(window.clone_strong());
                    let from = state.pressed.map_or([0.5; 2], |[x, y]| {
                        let [x, y, ..] = inside.place_in(&holder, [x, y, 0.0, 0.0]);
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
        let holder = self.holder(window, self.0.is_over.get());
        // The stage is in Xovê's window, wherever the small one is.
        let (small_one, pip) = (holder.pip(), Pip::get(window));
        let at = holder.at();
        let seen = holder.place_in(&Holder::Inside(window.clone_strong()), at);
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
            let there = Spot::new(&one, At::Small);
            if self.0.screen.has(&there) {
                // It stayed in the room.
                continue;
            }
            if let Some(at) = models.small.iter().position(|small| small.id == row.id) {
                self.0.screen.carries(&Spot::new(&one, At::PipRow), there);
                models.small_moving.set_row_data(at, moving);
            }
        }
        let stage = self.stage_tile(window, state, &which);
        let plays = !Squares::get(window).get_plain() && !Scene::get(window).get_still();
        let (small, big) = (Spot::new(&which, At::Pip), Spot::new(&which, At::Stage));
        let comes = stage
            .filter(|_| plays)
            .filter(|(stage, _)| self.0.screen.returns(&small, big, middle_in(*stage, seen)));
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
                }
            };
            self.0.pip.returns.start(TimerMode::SingleShot, RETURNS, ends);
        }
        small_one.set_on(false);
        small_one.set_travels(false);
        if holder.is_over() {
            self.puts_over_away();
        }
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
        let holder = self.holder(window, self.0.is_over.get());
        let at = holder.at();
        self.0.pip.lands.stop();
        state.way.from = None;
        if !Squares::get(window).get_plain() {
            self.goes(window, state, which, at, ENDS);
        }
        holder.pip().set_travels(false);
    }

    fn goes(&self, window: &AppWindow, state: &mut State, which: Which, at: Tile, takes: Duration) {
        let holder = self.holder(window, self.0.is_over.get());
        let pip = holder.pip();
        pip.set_goes_moving(pip.get_moving());
        pip.set_goes_at(tile_at(at));
        pip.set_goes_corner(RoomSizes::get(window).get_pip_corner() * holder.area().part);
        pip.set_goes(true);
        state.way.goes = Some(which);
        let (this, is_over) = (self.clone(), holder.is_over());
        self.0.pip.goes.start(TimerMode::SingleShot, takes, move || {
            this.0.state.borrow_mut().way.goes = None;
            if let Some(window) = this.0.window.upgrade() {
                let holder = this.holder(&window, is_over);
                holder.pip().set_goes(false);
                holder.pip().set_goes_moving(Moving::default());
                if is_over {
                    this.puts_over_away();
                }
            }
        });
    }

    /// What it says of the one it shows.
    fn pip_shows(&self, window: &AppWindow, state: &mut State, streams: &[Stream]) {
        let holder = self.holder(window, self.0.is_over.get());
        let pip = holder.pip();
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
        Pip::get(window).set_out_says(format!("{their} is in picture in picture").into());
        let sharing = Sharing::get(window);
        // The window over the others isn't in what I share.
        let covered = mine
            && which.kind == Kind::Screen
            && sharing.get_covered()
            && !(holder.is_over() && sharing.get_left_out());
        if let Holder::Over(over) = &holder {
            let theirs = Watching::get(&over.window);
            if theirs.get_me() != Watching::get(window).get_me() {
                theirs.set_me(Watching::get(window).get_me());
            }
        }
        pip.set_loading(
            if covered {
                "You are sharing the screen this window is on".into()
            } else if mine {
                match which.kind {
                    Kind::Screen => "You are sharing your screen".into(),
                    Kind::Camera => "Your camera is on".into(),
                }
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
            let is_over = self.0.is_over.get();
            self.holder(window, is_over).pip().set_row_glides(true);
            let this = self.clone();
            let glides = &self.0.pip.glides;
            glides.start(TimerMode::SingleShot, super::ROW_GLIDES, move || {
                if let Some(window) = this.0.window.upgrade() {
                    this.holder(&window, is_over).pip().set_row_glides(false);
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
        let holder = self.holder(window, self.0.is_over.get());
        let shows = holder.is_over() || !window.window().is_minimized();
        let Some(which) = state.pip.shown().filter(|_| shows) else {
            return Default::default();
        };
        let (sizes, pip, area) = (RoomSizes::get(window), holder.pip(), holder.area());
        let (scale, part) = (holder.scale(), area.part);
        let [x, y, wide, tall] = area.rest(kept(&pip), pip.get_shape());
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
            Some(room) => {
                let corner = self.stage_corner(window) * window.window().scale_factor();
                shown(room, [0.0; 2], CELL, corner)
            }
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
        let name = id(&spot.which);
        // On its way from one window to the other it's in both.
        let over = self.over();
        for pip in [Some(Pip::get(window)), over.as_ref().map(|over| over.pip())]
            .into_iter()
            .flatten()
        {
            match spot.at {
                At::Pip if pip.get_on() && pip.get_stream().id == name => {
                    pip.set_moving(moved(pip.get_moving()));
                }
                At::Pip if pip.get_goes() => pip.set_goes_moving(moved(pip.get_goes_moving())),
                At::PipCorner if pip.get_corner() == name => {
                    pip.set_corner_moving(moved(pip.get_corner_moving()));
                }
                _ => {}
            }
        }
        let pip = Pip::get(window);
        match spot.at {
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
    pub fn its_window(&self) -> Option<Rc<Over>> {
        self.over()
    }

    /// As the window does once it has a graphics card, and before each frame.
    pub fn draws_on(&self, device: &slint::wgpu_30::wgpu::Device, queue: &slint::wgpu_30::wgpu::Queue) {
        self.0.screen.draw_on(Some((device, queue)));
    }

    pub fn draws(&self, by: Duration) {
        self.0.screen.look();
        self.0.screen.step_by(by);
    }
}
