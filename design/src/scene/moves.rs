//! What moves in the background, worked out without a graphics card: how far the lines have drifted, the ground under
//! the mouse, the waves of a press, and the way from one screen's lines to the next one's.
use std::time::Duration;

/// A wave is gone after this many seconds.
const PRESS_LASTS: f32 = 3.0;
/// How many waves the graphics card draws at once.
pub const PRESSES: usize = 4;
/// A window that was stopped for a while goes on from where it was, instead of jumping.
const LONGEST_STEP: f32 = 0.05;
/// Where the drift begins: a place in the ground that looks good standing still.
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
    pub speed: f32,
}

impl Look {
    /// The lines of "Start sharing on Xovê", which the other screens are quieter than.
    pub const SIGN_IN: Self = Self {
        quiet: [384.0, 367.2],
        lines: 7.5,
        light: 1.0,
        red: 1.0,
        speed: 1.0,
    };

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
            speed: step(self.speed, next.speed),
        }
    }
}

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
            still: false,
        }
    }

    pub fn keep_still(&mut self, still: bool) {
        self.still = still;
        if still {
            self.look = self.next;
            self.under_mouse = 0.0;
            self.presses.clear();
        }
    }

    pub fn is_still(&self) -> bool {
        self.still
    }

    pub fn become_like(&mut self, look: Look) {
        self.next = look;
        if self.still {
            self.look = look;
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
        let Some(at) = self.pointed.filter(|_| !self.still) else {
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
        self.time += by * self.look.speed * 1.5;
        if let Some(to) = self.pointed {
            for (at, to) in self.mouse.iter_mut().zip(to) {
                *at += (to - *at) * part(9.0);
            }
        }
        let deep = if self.pointed.is_some() { -0.7 * 1.9 } else { 0.0 };
        self.under_mouse += (deep - self.under_mouse) * part(3.5);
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
            moves.become_like(QUIET);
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
        moves.become_like(QUIET);
        moves.advance(Duration::from_millis(40));
        assert_eq!((moves.time, moves.under_mouse, moves.look), (BEGINS, 0.0, QUIET));
        assert_eq!(moves.waves(), [[0.0; 4]; PRESSES]);
    }
}
