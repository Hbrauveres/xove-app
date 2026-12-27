//! What moves in the background, worked out without a graphics card: how far the lines have drifted, the ground under
//! the mouse, the waves of a press, the logo's corners and light, how much of the banner has come, and the way from one
//! screen's lines to the next one's.
use std::time::Duration;

/// A wave is gone after this many seconds.
const PRESS_LASTS: f32 = 3.0;
/// How many waves the graphics card draws at once.
pub const PRESSES: usize = 4;
/// A window that was stopped for a while goes on from where it was, instead of jumping.
const LONGEST_STEP: f32 = 0.05;
/// How fast the lines drift: slow enough to read over them.
const DRIFT: f32 = 1.8;
/// Where the drift begins.
const BEGINS: f32 = 8.0;

/// How the lines are on one screen. Everything is measured as on a window 1920 wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Half the quiet area around the words, across and down.
    pub quiet: [f32; 2],
    pub lines: f32,
    pub light: f32,
    /// How much of the red line is red.
    pub red: f32,
    /// How much of the lines' colour is the person's own, from their banner.
    pub person: f32,
    pub speed: f32,
}

impl Look {
    pub const OPENING: Self = Self::of([0.21, 0.37], 6.8, 0.9, 1.2);
    pub const SIGN_IN: Self = Self::of([0.2, 0.34], 7.5, 1.0, 1.0);
    pub const BROWSER: Self = Self::of([0.22, 0.36], 6.5, 0.8, 1.0);
    pub const PERSON: Self = Self {
        red: 0.0,
        person: 1.0,
        ..Self::of([0.23, 0.46], 7.0, 0.95, 1.0)
    };
    /// Room for what's written, and no red.
    pub const ASK: Self = Self {
        red: 0.0,
        ..Self::of([0.25, 0.52], 5.5, 0.6, 0.7)
    };
    pub const PENDING: Self = Self::of([0.22, 0.32], 6.0, 0.75, 0.6);
    pub const PROFILE: Self = Self {
        red: 0.0,
        person: 1.0,
        ..Self::of([0.25, 0.56], 6.0, 0.75, 0.8)
    };
    /// When Xovê can't go on: few lines, dim, slower and with no red.
    pub const STOPPED: Self = Self {
        red: 0.0,
        ..Self::of([0.24, 0.4], 4.5, 0.42, 0.35)
    };

    /// `quiet` is in parts of a window of 1920 by 1080.
    const fn of(quiet: [f32; 2], lines: f32, light: f32, speed: f32) -> Self {
        Self {
            quiet: [quiet[0] * 1920.0, quiet[1] * 1080.0],
            lines,
            light,
            red: 1.0,
            person: 0.0,
            speed,
        }
    }

    fn towards(self, next: Self, part: f32) -> Self {
        let step = |from: f32, to: f32| from + (to - from) * part;
        Self {
            quiet: [
                step(self.quiet[0], next.quiet[0]),
                step(self.quiet[1], next.quiet[1]),
            ],
            lines: step(self.lines, next.lines),
            light: step(self.light, next.light),
            red: step(self.red, next.red),
            person: step(self.person, next.person),
            speed: step(self.speed, next.speed),
        }
    }
}

/// What the logo says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    /// Lit, and still.
    #[default]
    Calm,
    /// Xovê itself is working: the corners slowly open and close.
    Working,
    /// Out, and trying to come back: now and then it flickers.
    Trying,
    Out,
}

/// The corners open and close once in this many seconds.
const OPENS_IN: f32 = 2.0;
/// The light flickers three times in each of these, at these moments, for this long.
const TRIES_EVERY: f32 = 8.9;
const FLICKERS: [f32; 3] = [5.5, 5.93, 7.83];
const FLICKER: f32 = 0.16;
const DARK: f32 = 0.12;
const BRIGHT: f32 = 0.9;
/// The logo's squares come in from its middle, and leave the same way, faster: this much of the way each second.
const LOGO_COMES: f32 = 1.9;
const LOGO_LEAVES: f32 = 3.4;
/// How long one banner takes to take another's place.
const SWAPS_IN: f32 = 0.28;
/// The banner comes in a little less than a second.
const BANNER_WHOLE: f32 = 1.3;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    at: [f32; 2],
    age: f32,
}

#[derive(Clone, Debug)]
pub struct Moves {
    pub look: Look,
    next: Look,
    pub time: f32,
    /// Where the hole is: it follows the mouse, a little behind.
    pub mouse: [f32; 2],
    pointed: Option<[f32; 2]>,
    /// How deep the hole is, from 0 to -1.33.
    pub under_mouse: f32,
    presses: Vec<Press>,
    mood: Mood,
    /// How far the corners are in opening and closing, from 0 to 1.
    turn: f32,
    trying: f32,
    /// The logo's light, from 0 to 1.
    pub lit: f32,
    /// This screen has the logo.
    has_logo: bool,
    /// It's leaving its place on the last screen, to come in on this one.
    logo_leaves: bool,
    /// How much of the logo has come, from 0 to 1.
    pub logo_came: f32,
    pub has_banner: bool,
    pub banner_came: f32,
    /// How far a new banner is in taking the last one's place, from 0 to 1.
    swap: f32,
    /// The lines sink under the mouse.
    pub follows_mouse: bool,
    /// As the window says: how much of the banner is in squares, and the face's size.
    pub squares: f32,
    pub face: f32,
    /// None of these screens is shown.
    away: bool,
    /// Windows shows no animations.
    still: bool,
}

impl Moves {
    pub fn new(look: Look) -> Self {
        Self {
            look,
            next: look,
            time: BEGINS,
            mouse: [0.0; 2],
            pointed: None,
            under_mouse: 0.0,
            presses: Vec::new(),
            mood: Mood::Calm,
            turn: 0.0,
            trying: 0.0,
            lit: 1.0,
            has_logo: true,
            logo_leaves: false,
            logo_came: 0.0,
            has_banner: false,
            banner_came: 0.0,
            swap: 1.0,
            follows_mouse: false,
            squares: 1.0,
            face: 104.0,
            away: false,
            still: false,
        }
    }

    pub fn keep_still(&mut self, still: bool) {
        self.still = still;
        if still {
            self.under_mouse = 0.0;
            self.presses.clear();
            self.settle();
        }
    }

    /// What it all comes to, at once.
    fn settle(&mut self) {
        self.look = self.next;
        self.turn = 0.0;
        self.lit = self.light_of(false);
        self.logo_leaves = false;
        self.logo_came = self.logo_goes_to();
        self.banner_came = if self.has_banner { BANNER_WHOLE } else { 0.0 };
        self.swap = 1.0;
    }

    fn light_of(&self, flickers: bool) -> f32 {
        match self.mood {
            Mood::Calm | Mood::Working => 1.0,
            Mood::Trying if flickers => BRIGHT,
            Mood::Trying | Mood::Out => DARK,
        }
    }

    pub fn feel(&mut self, mood: Mood) {
        if self.mood != mood {
            self.mood = mood;
            self.trying = 0.0;
        }
        if self.still {
            self.settle();
        }
    }

    /// A person's banner is on the screen, or it left.
    pub fn show_banner(&mut self, shown: bool) {
        self.has_banner = shown;
        if !shown {
            self.banner_came = 0.0;
        }
        if self.still {
            self.settle();
        }
    }

    /// Another banner takes the place of the one that's shown. Whether that one is still to be seen: not when another
    /// swap has only begun.
    pub fn swap_banner(&mut self) -> bool {
        let seen = self.swap > 0.5;
        if seen && !self.still {
            self.swap = 0.0;
        }
        seen
    }

    pub fn swapped(&self) -> f32 {
        self.swap * self.swap * (3.0 - 2.0 * self.swap)
    }

    /// How far open the logo's corners are, from 0 to 1.
    pub fn open(&self) -> f32 {
        0.5 - 0.5 * (self.turn * std::f32::consts::TAU).cos()
    }

    pub fn is_still(&self) -> bool {
        self.still
    }

    /// None of these screens is shown: the logo comes in again with the next one, and no wave waits for it.
    pub fn leave(&mut self) {
        self.away = true;
        self.presses.clear();
        self.logo_leaves = false;
        self.logo_came = 0.0;
    }

    /// This screen has all come: its logo, its lines' colours and its light. What drifts never ends.
    pub fn has_come(&self) -> bool {
        let near = |[from, to]: [f32; 2]| (from - to).abs() < 0.01;
        let [now, next] = [&self.look, &self.next];
        !self.logo_leaves
            && self.logo_came == self.logo_goes_to()
            && [
                [now.light, next.light],
                [now.red, next.red],
                [now.person, next.person],
            ]
            .into_iter()
            .all(near)
            && near([self.lit, self.light_of(false)])
            && (self.mood == Mood::Working || self.turn == 0.0)
            && self.swap == 1.0
    }

    /// Whether it needs another frame. Behind another window only until the screen has come: the browser takes the
    /// window's place just as its screen does, and it isn't left half there in the last one's colours.
    pub fn go_on(&self, in_use: bool) -> bool {
        !self.still && !self.away && (in_use || !self.has_come())
    }

    fn logo_goes_to(&self) -> f32 {
        if self.has_logo { 1.0 } else { 0.0 }
    }

    /// The screen that's shown now, by its lines, and whether it has the logo.
    pub fn become_like(&mut self, look: Look, has_logo: bool) {
        // The logo is at another height on each screen, so it leaves one and comes in on the next.
        self.logo_leaves |= self.next != look && self.logo_came > 0.0;
        self.has_logo = has_logo;
        self.away = false;
        self.next = look;
        if self.still {
            self.settle();
        }
    }

    /// Where the mouse is, or nothing when it left the window.
    pub fn point(&mut self, at: Option<[f32; 2]>) {
        if let (None, Some(at)) = (self.pointed, at) {
            // The hole opens where the mouse comes in, instead of crossing the window to it.
            if self.under_mouse > -0.05 {
                self.mouse = at;
            }
        }
        self.pointed = at;
    }

    pub fn press(&mut self) {
        let Some(at) = self.pointed.filter(|_| !self.still && !self.away) else {
            return;
        };
        if self.presses.len() == PRESSES {
            self.presses.remove(0);
        }
        self.presses.push(Press { at, age: 0.0 });
    }

    pub fn advance(&mut self, by: Duration) {
        if self.still {
            return;
        }
        let by = by.as_secs_f32().min(LONGEST_STEP);
        // The same way there however many frames a second there are.
        let part = |speed: f32| 1.0 - (-by * speed).exp();
        self.look = self.look.towards(self.next, part(4.0));
        self.time += by * self.look.speed * DRIFT;
        if let Some(to) = self.pointed {
            for (at, to) in self.mouse.iter_mut().zip(to) {
                *at += (to - *at) * part(9.0);
            }
        }
        let deep = if self.pointed.is_some() && self.follows_mouse {
            -0.7 * 1.9
        } else {
            0.0
        };
        self.under_mouse += (deep - self.under_mouse) * part(3.5);
        self.trying = (self.trying + by) % TRIES_EVERY;
        let flickers = FLICKERS
            .iter()
            .any(|at| (*at..at + FLICKER).contains(&self.trying));
        // A flicker is quick. Any other change of the light isn't.
        let quick = if self.mood == Mood::Trying && (flickers || self.trying > FLICKERS[0]) {
            30.0
        } else {
            3.5
        };
        self.lit += (self.light_of(flickers) - self.lit) * part(quick);
        if self.has_logo && !self.logo_leaves {
            self.logo_came = (self.logo_came + by * LOGO_COMES).min(1.0);
        } else {
            self.logo_came = (self.logo_came - by * LOGO_LEAVES).max(0.0);
            self.logo_leaves &= self.logo_came > 0.0;
        }
        // When the work ends, the corners close first.
        if self.mood == Mood::Working || self.turn > 0.0 {
            let turned = self.turn + by / OPENS_IN;
            self.turn = if turned < 1.0 {
                turned
            } else if self.mood == Mood::Working {
                turned - 1.0
            } else {
                0.0
            };
        }
        if self.has_banner {
            self.banner_came = (self.banner_came + by * 1.5).min(BANNER_WHOLE);
        }
        self.swap = (self.swap + by / SWAPS_IN).min(1.0);
        for press in &mut self.presses {
            press.age += by;
        }
        self.presses.retain(|press| press.age < PRESS_LASTS);
    }

    /// Each wave as the graphics card takes it: where it began, how far it is, how high. The empty places are 0.
    pub fn waves(&self) -> [[f32; 4]; PRESSES] {
        let mut waves = [[0.0; 4]; PRESSES];
        for (wave, Press { at, age }) in waves.iter_mut().zip(&self.presses) {
            *wave = [at[0], at[1], age * 620.0, 0.85 * (-age * 1.7).exp()];
        }
        waves
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Look = Look {
        light: 0.4,
        lines: 4.5,
        speed: 0.35,
        ..Look::SIGN_IN
    };

    fn run(moves: &mut Moves, seconds: f32, a_second: f32) {
        for _ in 0..(seconds * a_second).round() as usize {
            moves.advance(Duration::from_secs_f32(1.0 / a_second));
        }
    }

    fn near(one: f32, other: f32, within: f32) -> bool {
        (one - other).abs() < within
    }

    #[test]
    fn it_moves_the_same_on_a_slow_and_on_a_fast_screen() {
        let [slow, fast] = [30.0, 144.0].map(|a_second| {
            let mut moves = Moves::new(Look::SIGN_IN);
            moves.become_like(QUIET, true);
            moves.follows_mouse = true;
            moves.point(Some([300.0, 200.0]));
            run(&mut moves, 1.0, a_second);
            moves
        });
        assert!(near(slow.look.light, fast.look.light, 0.001));
        assert!(near(slow.under_mouse, fast.under_mouse, 0.001));
        assert!(near(slow.time, fast.time, 0.02));
    }

    #[test]
    fn a_stop_never_makes_it_jump() {
        let mut moves = Moves::new(Look::SIGN_IN);
        moves.advance(Duration::from_secs(600));
        assert!(moves.time < BEGINS + 0.1);
    }

    #[test]
    fn the_hole_opens_where_the_mouse_comes_in_and_closes_when_it_leaves() {
        let mut moves = Moves::new(Look::SIGN_IN);
        moves.point(Some([900.0, 40.0]));
        moves.advance(Duration::from_secs(1));
        assert_eq!(moves.under_mouse, 0.0, "only for someone who wants it");
        moves.follows_mouse = true;
        moves.advance(Duration::from_millis(7));
        assert_eq!(moves.mouse, [900.0, 40.0]);
        run(&mut moves, 2.0, 60.0);
        assert!(near(moves.under_mouse, -1.33, 0.01));
        moves.point(None);
        run(&mut moves, 3.0, 60.0);
        assert!(near(moves.under_mouse, 0.0, 0.001));
    }

    #[test]
    fn a_press_sends_one_wave_that_goes_out_and_ends() {
        let mut moves = Moves::new(Look::SIGN_IN);
        moves.press();
        assert_eq!(moves.waves(), [[0.0; 4]; PRESSES], "the mouse isn't here");
        moves.point(Some([10.0, 20.0]));
        moves.press();
        run(&mut moves, 1.0, 100.0);
        let [x, y, far, high] = moves.waves()[0];
        assert!(x == 10.0 && y == 20.0 && near(far, 620.0, 1.0) && high < 0.2);
        run(&mut moves, 2.1, 100.0);
        assert_eq!(moves.waves(), [[0.0; 4]; PRESSES]);
    }

    #[test]
    fn many_presses_keep_only_the_last_ones() {
        let mut moves = Moves::new(Look::SIGN_IN);
        for x in 0..6 {
            moves.point(Some([x as f32, 0.0]));
            moves.press();
        }
        assert_eq!(moves.waves().map(|wave| wave[0]), [2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn without_animations_nothing_moves_and_a_screen_changes_at_once() {
        let mut moves = Moves::new(Look::SIGN_IN);
        moves.keep_still(true);
        moves.point(Some([300.0, 200.0]));
        moves.press();
        moves.become_like(QUIET, true);
        moves.advance(Duration::from_millis(40));
        assert_eq!((moves.time, moves.under_mouse, moves.look), (BEGINS, 0.0, QUIET));
        assert_eq!(moves.waves(), [[0.0; 4]; PRESSES]);
    }

    #[test]
    fn the_corners_move_only_while_it_works_and_close_before_they_stop() {
        let mut moves = Moves::new(Look::OPENING);
        run(&mut moves, 1.0, 100.0);
        assert_eq!(moves.open(), 0.0);
        moves.feel(Mood::Working);
        run(&mut moves, 1.0, 100.0);
        assert!(near(moves.open(), 1.0, 0.01));
        moves.feel(Mood::Calm);
        assert!(moves.open() > 0.9, "it doesn't jump");
        run(&mut moves, 1.1, 100.0);
        assert_eq!(moves.open(), 0.0);
        run(&mut moves, 1.0, 100.0);
        assert_eq!(moves.open(), 0.0);
    }

    #[test]
    fn without_a_connection_the_light_goes_out_and_flickers_now_and_then() {
        let mut moves = Moves::new(Look::STOPPED);
        moves.feel(Mood::Trying);
        run(&mut moves, 5.0, 100.0);
        assert!(near(moves.lit, DARK, 0.01));
        let mut brightest: f32 = 0.0;
        for _ in 0..100 {
            run(&mut moves, 0.01, 100.0);
            brightest = brightest.max(moves.lit);
        }
        assert!(brightest > 0.8);
        moves.feel(Mood::Working);
        run(&mut moves, 2.0, 100.0);
        assert!(near(moves.lit, 1.0, 0.01), "trying again brings it back");
    }

    #[test]
    fn another_banner_takes_the_place_of_the_one_thats_shown() {
        let mut moves = Moves::new(Look::PROFILE);
        moves.show_banner(true);
        assert!(moves.swap_banner());
        assert_eq!(moves.swapped(), 0.0);
        moves.advance(Duration::from_millis(60));
        assert!(
            !moves.swap_banner(),
            "one more while it's coming goes in its place"
        );
        (0..5).for_each(|_| moves.advance(Duration::from_millis(60)));
        assert_eq!(moves.swapped(), 1.0);
        moves.keep_still(true);
        assert!(moves.swap_banner());
        assert_eq!(moves.swapped(), 1.0, "at once without animations");
    }

    #[test]
    fn a_banner_comes_and_the_next_one_comes_again() {
        let mut moves = Moves::new(Look::PERSON);
        moves.show_banner(true);
        run(&mut moves, 1.0, 100.0);
        assert_eq!(moves.banner_came, BANNER_WHOLE);
        moves.show_banner(false);
        assert_eq!(moves.banner_came, 0.0);
    }

    #[test]
    fn without_animations_the_logo_and_the_banner_are_whole_at_once() {
        let mut moves = Moves::new(Look::SIGN_IN);
        moves.keep_still(true);
        moves.feel(Mood::Trying);
        moves.show_banner(true);
        assert_eq!(
            (moves.lit, moves.open(), moves.banner_came),
            (DARK, 0.0, BANNER_WHOLE)
        );
        moves.feel(Mood::Working);
        assert_eq!((moves.lit, moves.open()), (1.0, 0.0));
    }

    #[test]
    fn the_logo_leaves_one_screen_and_comes_in_on_the_next() {
        let mut moves = Moves::new(Look::OPENING);
        assert_eq!(moves.logo_came, 0.0);
        run(&mut moves, 0.3, 60.0);
        assert!((0.3..0.8).contains(&moves.logo_came) && !moves.has_come());
        run(&mut moves, 0.4, 60.0);
        assert!(moves.logo_came == 1.0 && moves.has_come());

        moves.become_like(Look::SIGN_IN, true);
        assert!(!moves.has_come());
        run(&mut moves, 0.2, 60.0);
        assert!(moves.logo_came < 0.5, "it leaves first");
        run(&mut moves, 1.0, 60.0);
        assert!(moves.logo_came == 1.0 && moves.has_come());

        // Where a person's face takes its place, it leaves and stays away.
        moves.become_like(Look::PERSON, false);
        run(&mut moves, 0.8, 60.0);
        assert!(moves.logo_came == 0.0);
        assert!(!moves.has_come(), "the person's colours are still coming");
        run(&mut moves, 0.7, 60.0);
        assert!(moves.has_come());
        moves.become_like(Look::SIGN_IN, true);
        run(&mut moves, 1.0, 60.0);
        assert_eq!(moves.logo_came, 1.0);
        moves.leave();
        assert_eq!(moves.logo_came, 0.0);
    }

    #[test]
    fn the_logo_is_there_at_once_when_windows_shows_no_animations() {
        let mut moves = Moves::new(Look::OPENING);
        moves.keep_still(true);
        assert_eq!(moves.logo_came, 1.0);
        moves.become_like(Look::PERSON, false);
        assert_eq!(moves.logo_came, 0.0);
        moves.become_like(Look::SIGN_IN, true);
        assert!(moves.logo_came == 1.0 && moves.has_come());
    }

    #[test]
    fn what_was_pressed_while_none_of_these_screens_was_shown_makes_no_wave() {
        let mut moves = Moves::new(Look::SIGN_IN);
        moves.point(Some([100.0, 100.0]));
        moves.press();
        moves.leave();
        moves.press();
        assert!(!moves.go_on(true));
        moves.become_like(Look::SIGN_IN, true);
        assert_eq!(moves.waves(), [[0.0; 4]; PRESSES]);
        moves.press();
        assert_ne!(moves.waves(), [[0.0; 4]; PRESSES]);
    }

    #[test]
    fn behind_another_window_it_ends_what_was_coming_and_stops() {
        let end = |moves: &mut Moves| {
            let mut frames = 0;
            while moves.go_on(false) {
                run(moves, 1.0 / 60.0, 60.0);
                frames += 1;
                assert!(frames < 300, "it never stops");
            }
        };
        let mut moves = Moves::new(Look::OPENING);
        moves.feel(Mood::Working);
        run(&mut moves, 1.5, 60.0);
        moves.become_like(Look::SIGN_IN, true);
        moves.feel(Mood::Calm);
        assert!(moves.go_on(true) && moves.go_on(false));
        end(&mut moves);
        assert!(moves.open() == 0.0 && moves.logo_came == 1.0);
        assert!(moves.go_on(true), "in use it always drifts");

        // A try that failed: the light goes out again.
        moves.become_like(Look::STOPPED, true);
        moves.feel(Mood::Trying);
        end(&mut moves);
        moves.feel(Mood::Working);
        run(&mut moves, 0.5, 60.0);
        moves.feel(Mood::Trying);
        assert!(moves.lit > 0.5);
        end(&mut moves);
        assert!((moves.lit - DARK).abs() < 0.01);

        moves.keep_still(true);
        assert!(!moves.go_on(true) && !moves.go_on(false));
    }
}
