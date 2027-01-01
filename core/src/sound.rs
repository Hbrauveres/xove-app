//! The sound of what I share: whose is recorded, and sending it at an even pace. Windows' part is in `share`, and every rule
//! is here, so it's tested with made-up samples. `recording` has what's said between Xovê and what records.
use crate::apps::Apps;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Duration};

/// Whether the picker offers it, and whether anything may be recorded at all. Not yet: on the one PC where recording was
/// tried, Windows stopped answering, and for some minutes no program there could open a sound. It has been built anew since,
/// and that one was never tried.
pub const OFFERED: bool = false;

/// What's chosen in the picker. It can change while it's live.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub on: bool,
    /// Of a screen. A window has only its own app's.
    pub apps: Apps,
}

impl Sound {
    /// What goes with a camera, and with what's shared without its sound.
    pub fn off() -> Self {
        Self {
            on: false,
            ..Self::default()
        }
    }
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            on: true,
            apps: Apps::default(),
        }
    }
}

/// A program that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    /// The one that opened it. It may be gone, and its number another's.
    pub parent: u32,
    /// Its file's name.
    pub file: String,
}

/// What Windows is asked to record. It takes one program with all the ones it opened, or everything but one and those.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Program(u32),
    /// Which program is Xovê isn't said: what records knows who opened it.
    AllButXove,
}

/// Whose sound a window of this program has: the program's, or nobody's when it can't be told from Xovê's. `desktop` opened
/// nearly everything, and Windows would record all of that with it.
pub fn of_window(id: u32, xove: u32, desktop: Option<u32>, all: &[Process]) -> Option<Target> {
    let program = first_of(id, all);
    let not = Some(program) == desktop || brings(program, xove, all);
    (!not).then_some(Target::Program(program))
}

/// Whether recording `program` would record `xove` too: it's the same one, or it opened it.
pub fn brings(program: u32, xove: u32, all: &[Process]) -> bool {
    program == 0 || program == xove || above(xove, all).contains(&program)
}

/// Whether `by` opened `id`, or opened what did.
pub fn opened_by(id: u32, by: u32, all: &[Process]) -> bool {
    above(id, all).contains(&by)
}

/// Who opened this one, and who opened that, as far up as is known.
fn above(id: u32, all: &[Process]) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut at = id;
    while let Some(parent) = all.iter().find(|one| one.id == at).map(|one| one.parent) {
        // A number that was used again can close a circle.
        if parent == 0 || parent == id || chain.contains(&parent) {
            break;
        }
        chain.push(parent);
        at = parent;
    }
    chain
}

/// A program can be many processes of one file, as browsers are, and its window belongs to any of them.
fn first_of(id: u32, all: &[Process]) -> u32 {
    let find = |id: u32| all.iter().find(|one| one.id == id);
    let Some(of) = find(id) else { return id };
    let same = above(id, all)
        .into_iter()
        .take_while(|up| find(*up).is_some_and(|up| up.file.eq_ignore_ascii_case(&of.file)));
    same.last().unwrap_or(id)
}

/// Moments a second, each with one sample for the left and one for the right.
pub const RATE: u32 = 48_000;
/// What goes at once: a hundredth of a second.
pub const PART: usize = 480;
pub const PART_TIME: Duration = Duration::from_millis(10);
/// It begins to go once it has this much, so that what comes a little late leaves no hole.
const START: usize = 2 * PART;
/// More than this waiting would be heard late for ever, behind the picture: the oldest is left out.
const MOST: usize = 10 * PART;
/// What should be left waiting at the quietest moment of a second.
const SPARE: usize = PART;
/// How often it's looked at whether its clock is faster than ours.
const LOOKS: u32 = 100;

/// The sound on its way from what records to whoever watches.
#[derive(Debug, Default)]
pub struct Voice {
    waiting: VecDeque<[f32; 2]>,
    goes: bool,
    /// The fewest that waited since it was last looked at, and how many parts ago that was.
    least: Option<usize>,
    parts: u32,
    /// One moment more or fewer in each part, while its clock isn't ours. Nobody hears that.
    more: isize,
}

impl Voice {
    pub fn came(&mut self, samples: impl IntoIterator<Item = [f32; 2]>) {
        self.waiting.extend(samples);
        if self.waiting.len() > MOST {
            self.waiting.drain(..self.waiting.len() - START);
        }
    }

    /// How many moments wait to go.
    pub fn waits(&self) -> usize {
        self.waiting.len()
    }

    /// The next hundredth of a second: left, right, left… There's always one, silent when nothing came.
    pub fn part(&mut self) -> Vec<i16> {
        let part = self.moments().unwrap_or([[0.0; 2]; PART]);
        let whole = |one: f32| (one.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        part.as_flattened().iter().map(|one| whole(*one)).collect()
    }

    /// The same, as it came. None when there's nothing.
    pub fn moments(&mut self) -> Option<[[f32; 2]; PART]> {
        let mut part = [[0.0; 2]; PART];
        if !self.goes {
            if self.waiting.len() < START {
                return None;
            }
            self.goes = true;
            (self.least, self.parts, self.more) = (None, 0, 0);
        }
        let takes = PART.saturating_add_signed(self.more);
        if self.waiting.len() < takes {
            // It stopped, or it's late. What there is still goes.
            self.goes = false;
            if self.waiting.is_empty() {
                return None;
            }
            for (into, one) in part.iter_mut().zip(self.waiting.drain(..)) {
                *into = one;
            }
            return Some(part);
        }
        let last = (takes - 1) as f32;
        for (at, into) in part.iter_mut().enumerate() {
            // Exactly the same ones, when it takes as many as go.
            let from = at as f32 * last / (PART - 1) as f32;
            let (low, rest) = (from.floor() as usize, from.fract());
            let (one, next) = (self.waiting[low], self.waiting[(low + 1).min(takes - 1)]);
            for side in 0..2 {
                into[side] = one[side] + (next[side] - one[side]) * rest;
            }
        }
        self.waiting.drain(..takes);
        self.keep_pace();
        Some(part)
    }

    fn keep_pace(&mut self) {
        let left = self.waiting.len();
        self.least = Some(self.least.map_or(left, |least| least.min(left)));
        self.parts += 1;
        if self.parts < LOOKS {
            return;
        }
        self.more = match self.least {
            Some(least) if least > SPARE + PART / 2 => 1,
            Some(least) if least < SPARE / 2 => -1,
            _ => 0,
        };
        (self.least, self.parts) = (None, 0);
    }
}

/// Adds sounds up. Together they can be louder than a sound can be: then all of it gets quieter at once, as little as it has
/// to, and comes back slowly, so that nothing crackles. One alone goes as it is.
#[derive(Debug)]
pub struct Mix {
    /// How much of it goes.
    gain: f32,
}

/// How much comes back with each moment: all of it in a third of a second.
const COMES_BACK: f32 = 3.0 / RATE as f32;

impl Default for Mix {
    fn default() -> Self {
        Self { gain: 1.0 }
    }
}

impl Mix {
    pub fn of(&mut self, parts: impl IntoIterator<Item = [[f32; 2]; PART]>) -> Vec<[f32; 2]> {
        // One that gives nonsense, or is far too loud, doesn't spoil the others.
        let sane = |one: f32| if one.is_nan() { 0.0 } else { one.clamp(-1.0, 1.0) };
        let mut sum = vec![[0.0; 2]; PART];
        for part in parts {
            for (into, one) in sum.iter_mut().zip(part) {
                *into = [into[0] + sane(one[0]), into[1] + sane(one[1])];
            }
        }
        let fits = |one: &[f32; 2]| one[0].abs().max(one[1].abs()).max(1.0).recip();
        let fits: Vec<f32> = sum.iter().map(fits).collect();
        let mut at = 0;
        while at < PART {
            // Straight to the moment that asks for the steepest way down, so that it's quiet enough when that one comes.
            let ways = fits[at..].iter().zip(1_u16..);
            let ways = ways.filter(|(fits, _)| **fits < 1.0);
            let ways = ways.map(|(fits, far)| ((fits - self.gain) / f32::from(far), far));
            let (way, far) = ways
                .min_by(|one, other| one.0.total_cmp(&other.0))
                .filter(|(way, _)| *way < COMES_BACK)
                .unwrap_or((COMES_BACK, (PART - at) as u16));
            for one in &mut sum[at..at + usize::from(far)] {
                self.gain = (self.gain + way).min(1.0);
                *one = one.map(|side| (side * self.gain).clamp(-1.0, 1.0));
            }
            at += usize::from(far);
        }
        sum
    }
}

/// How many parts are due, by our clock. That one is the picture's too.
#[derive(Debug, Default)]
pub struct Beat {
    went: u128,
}

impl Beat {
    /// After a longer stop than this the rest is left out: the PC slept.
    const AT_ONCE: u128 = 50;

    /// `since` it began.
    pub fn due(&mut self, since: Duration) -> usize {
        let all = since.as_nanos() / PART_TIME.as_nanos();
        let due = all.saturating_sub(self.went).min(Self::AT_ONCE);
        self.went = self.went.max(all);
        due as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, file: &str) -> Process {
        Process {
            id,
            parent,
            file: file.into(),
        }
    }

    /// The desktop (1) opened a browser (10, 11, 12), Xovê (30) and Steam (40), and that one a game (41).
    fn desk() -> Vec<Process> {
        vec![
            process(1, 0, "explorer.exe"),
            process(10, 1, "chrome.exe"),
            process(11, 10, "chrome.exe"),
            process(12, 10, "Chrome.exe"),
            process(30, 1, "xove.exe"),
            process(40, 1, "steam.exe"),
            process(41, 40, "game.exe"),
        ]
    }

    #[test]
    fn a_window_has_its_whole_programs_sound_and_nobody_elses() {
        let of = |window| of_window(window, 30, Some(1), &desk());
        assert_eq!(
            of(41),
            Some(Target::Program(41)),
            "the game, and not what opened it"
        );
        // A window of any of a browser's processes: the sound comes from another of them.
        assert_eq!(
            (of(10), of(12)),
            (Some(Target::Program(10)), Some(Target::Program(10)))
        );
        assert_eq!(
            of(99),
            Some(Target::Program(99)),
            "one that just opened isn't in the list yet"
        );
    }

    #[test]
    fn what_would_bring_xoves_own_sound_is_nobodys() {
        let mut all = desk();
        all.extend([process(50, 1, "cmd.exe"), process(51, 50, "xove.exe")]);
        let of = |window, xove, all: &[Process]| of_window(window, xove, Some(1), all);
        assert_eq!((of(30, 30, &all), of(0, 30, &all)), (None, None));
        assert_eq!(
            (of(50, 51, &all), of(50, 30, &all)),
            (None, Some(Target::Program(50)))
        );
        // Opened again after a crash, Xovê is nobody's any more, and the desktop is still never recorded.
        all[4].parent = 999;
        assert_eq!(of(1, 30, &all), None);
    }

    #[test]
    fn numbers_used_again_dont_go_round_for_ever() {
        let all = [process(5, 6, "a"), process(6, 5, "a"), process(7, 7, "a")];
        assert!(brings(6, 5, &all) && !brings(8, 5, &all) && !brings(5, 7, &all));
        assert_eq!(first_of(7, &all), 7);
    }

    #[test]
    fn what_was_chosen_is_kept_and_a_file_of_before_still_reads() {
        let off = Sound::off();
        let kept = serde_json::to_string(&off).unwrap();
        assert_eq!(serde_json::from_str::<Sound>(&kept).unwrap(), off);
        assert_eq!(serde_json::from_str::<Sound>("{}").unwrap(), Sound::default());
    }

    /// Moments that count up, so each can be told from the others.
    fn count(from: usize, many: usize) -> impl Iterator<Item = [f32; 2]> {
        (from..from + many).map(|at| [at as f32 / 32768.0, -(at as f32) / 32768.0])
    }

    fn left(part: &[i16]) -> Vec<i16> {
        part.iter().step_by(2).copied().collect()
    }

    #[test]
    fn a_sound_goes_on_whole_a_moment_late_and_each_side_stays_on_its_side() {
        let (mut voice, mut went) = (Voice::default(), Vec::new());
        for part in 0..20 {
            voice.came(count(part * PART, PART));
            let mixed = voice.part();
            assert!(mixed.as_chunks::<2>().0.iter().all(|[l, r]| *l == -*r && *l >= 0));
            went.extend(left(&mixed));
        }
        // The first part waited for the second.
        assert!(went[..PART].iter().all(|one| *one == 0));
        let whole = went[PART..].iter().enumerate();
        whole.for_each(|(at, one)| assert!(one.abs_diff(at as i16) <= 1, "{at}: {one}"));
    }

    #[test]
    fn too_loud_is_only_as_loud_as_it_gets_and_nonsense_is_silent() {
        let play = |one: [f32; 2]| {
            let mut voice = Voice::default();
            voice.came(vec![one; START]);
            voice.part()[..2].to_vec()
        };
        assert_eq!(play([1.8, -1.8]), [i16::MAX, -i16::MAX]);
        assert_eq!(play([f32::NAN, 0.0]), [0, 0]);
    }

    #[test]
    fn one_that_stops_is_silent_and_begins_again_later() {
        let mut voice = Voice::default();
        voice.came(vec![[0.5; 2]; START + 100]);
        let heard = |voice: &mut Voice| voice.part().iter().filter(|one| **one != 0).count() / 2;
        assert_eq!([0; 4].map(|_| heard(&mut voice)), [PART, PART, 100, 0]);
        voice.came(vec![[0.5; 2]; PART]);
        assert_eq!(heard(&mut voice), 0, "not before there's enough");
        voice.came(vec![[0.5; 2]; PART]);
        assert_eq!(heard(&mut voice), PART);
    }

    /// Plays for a minute from a clock that isn't ours, and says the most that waited and how many holes there were.
    fn drifts(extra: f64) -> (usize, usize) {
        let (mut voice, mut came, mut most, mut holes) = (Voice::default(), 0.0, 0, 0);
        for part in 0..6_000 {
            came += PART as f64 * (1.0 + extra);
            voice.came(std::iter::repeat_n([0.5; 2], came as usize));
            came -= came.floor();
            let silent = voice.part().contains(&0);
            if part > 10 {
                holes += usize::from(silent);
                most = most.max(voice.waits());
            }
        }
        (most, holes)
    }

    #[test]
    fn a_clock_that_isnt_ours_makes_no_holes_and_no_delay() {
        // Ten times worse than any sound card.
        for extra in [0.0, 0.001, -0.001] {
            let (most, holes) = drifts(extra);
            assert_eq!(holes, 0, "{extra}");
            assert!(most <= 2 * PART, "{extra}: {most} waited");
        }
    }

    #[test]
    fn what_comes_too_late_is_left_out_and_the_newest_goes() {
        let mut voice = Voice::default();
        // However much comes at once, no more than this is ever kept.
        for from in 0..100 {
            voice.came(count(from * 7 * PART, 7 * PART));
            assert!(voice.waits() <= MOST);
        }
        let mut voice = Voice::default();
        voice.came(count(0, 30 * PART));
        assert_eq!(voice.waits(), START);
        assert!(voice.part()[0].abs_diff((28 * PART) as i16) <= 1);
    }

    #[test]
    fn sounds_add_up_and_one_alone_is_as_it_was() {
        let mut mix = Mix::default();
        assert_eq!(mix.of([[[1.0, -0.3]; PART]]), [[1.0, -0.3]; PART]);
        assert_eq!(
            mix.of([[[0.25, 0.5]; PART], [[0.5, -0.25]; PART]]),
            [[0.75, 0.25]; PART]
        );
        assert_eq!(mix.of([]), [[0.0; 2]; PART]);
    }

    /// A note of this many turns a second, as loud as it gets.
    fn note(turns: f32, part: usize) -> [[f32; 2]; PART] {
        std::array::from_fn(|at| {
            let at = (part * PART + at) as f32 / RATE as f32;
            [(at * turns * std::f32::consts::TAU).sin(); 2]
        })
    }

    #[test]
    fn loud_ones_together_get_quieter_and_never_crackle() {
        let (mut mix, mut went) = (Mix::default(), Vec::new());
        for part in 0..100 {
            went.extend(mix.of([note(200.0, part), note(310.0, part), note(440.0, part)]));
        }
        assert!(went.iter().all(|one| one[0].abs() <= 1.0));
        // Cut flat, a third of them would be the loudest there is, many in a row. A few are, where a part begins loud.
        let flat = went
            .windows(3)
            .filter(|three| three.iter().all(|one| one[0].abs() > 0.9999));
        assert!(flat.count() < 40);
        // No jump that isn't in the notes themselves.
        let jump = went
            .windows(2)
            .map(|two| (two[1][0] - two[0][0]).abs())
            .fold(0.0, f32::max);
        assert!(jump < 0.13, "{jump}");
        // It comes back, and not at once.
        let after = mix.of([[[0.5; 2]; PART]]);
        assert!(after[0][0] < 0.4, "{after:?}");
        (0..40).for_each(|_| drop(mix.of([[[0.5; 2]; PART]])));
        assert_eq!(mix.of([[[0.5; 2]; PART]])[0], [0.5; 2]);
    }

    #[test]
    fn one_that_gives_nonsense_doesnt_spoil_the_others() {
        let mut mix = Mix::default();
        for bad in [f32::NAN, 0.0] {
            assert_eq!(mix.of([[[bad; 2]; PART], [[0.5; 2]; PART]]), [[0.5; 2]; PART]);
        }
        let most = mix.of([[[f32::INFINITY; 2]; PART], [[0.5; 2]; PART]]);
        assert!(most.iter().all(|one| (one[0] - 1.0).abs() < 1e-3));
        let after = mix.of([[[0.5; 2]; PART]]);
        assert!(
            after[0][0] > 0.3,
            "no quieter than two of them need: {}",
            after[0][0]
        );
    }

    #[test]
    fn a_hundred_parts_go_in_a_second_however_late_its_looked_at() {
        let mut beat = Beat::default();
        let at = Duration::from_millis;
        assert_eq!(
            [0, 9, 10, 25, 25, 60].map(|ms| beat.due(at(ms))),
            [0, 0, 1, 1, 0, 4]
        );
        let mut beat = Beat::default();
        assert_eq!((1..=700).map(|time| beat.due(at(time * 7))).sum::<usize>(), 490);
        // The PC slept, and it goes on from now.
        assert_eq!(beat.due(at(3_600_000)), 50);
        assert_eq!(beat.due(at(3_600_010)), 1);
    }
}
