//! The sound of what I share: whose is recorded, and adding it up at an even pace. Windows' part is in `share`, and every
//! rule is here, so it's tested with made-up samples.
use crate::sharing::{Process, above, heard};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Duration};

/// Whether the picker offers it. Not yet: on the one PC where recording was tried, Windows stopped answering, and for some
/// minutes no program there could open a sound. Until that's understood nothing is recorded, whatever was chosen.
pub const OFFERED: bool = false;

/// What's chosen in the picker. It can change while it's live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub on: bool,
    /// Of a whole screen: whoever talks there would hear themselves.
    pub without_discord: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            on: true,
            without_discord: true,
        }
    }
}

/// A program that runs, and its file's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub process: Process,
    pub file: String,
}

/// What the sound is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// The program that has the window.
    Window(u32),
    Screen,
}

/// Programs that are never recorded with others.
#[derive(Clone, Copy, Debug)]
pub struct Apart {
    /// Xovê, which plays everyone's streams.
    pub own: u32,
    /// The desktop itself. It opened nearly everything, and Windows would record all of that with it.
    pub desktop: Option<u32>,
}

/// Its usual one, and the ones for trying what's new.
const DISCORD: [&str; 4] = [
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "discorddevelopment.exe",
];

/// Which programs to record, each with all the ones it opened. `playing` are the ones with sound.
pub fn recorded(of: Of, without_discord: bool, apart: Apart, playing: &[u32], all: &[Program]) -> Vec<u32> {
    let processes: Vec<_> = all.iter().map(|one| one.process).collect();
    let discord = || {
        let all = all.iter();
        all.filter(|one| DISCORD.contains(&one.file.to_lowercase().as_str()))
            .map(|one| one.process.id)
    };
    match of {
        Of::Screen => {
            let mut out = vec![apart.own];
            if without_discord {
                out.extend(discord());
            }
            let playing = playing.iter().copied().filter(|id| Some(*id) != apart.desktop);
            heard(&playing.collect::<Vec<_>>(), &out, &processes)
        }
        Of::Window(id) => {
            let program = first_of(id, all);
            let brings = |other: u32| other == program || above(other, &processes).contains(&program);
            // Discord's own window has Discord's sound. A program that opened it can't be recorded without it.
            let is_discord = discord().any(|id| id == program);
            let not = program == 0
                || Some(program) == apart.desktop
                || brings(apart.own)
                || (!is_discord && discord().any(brings));
            if not { Vec::new() } else { vec![program] }
        }
    }
}

/// A program can be many processes of one file, as browsers are, and its window belongs to any of them.
fn first_of(id: u32, all: &[Program]) -> u32 {
    let find = |id: u32| all.iter().find(|one| one.process.id == id);
    let Some(of) = find(id) else { return id };
    let processes: Vec<_> = all.iter().map(|one| one.process).collect();
    let same = above(id, &processes)
        .into_iter()
        .take_while(|up| find(*up).is_some_and(|up| up.file.eq_ignore_ascii_case(&of.file)));
    same.last().unwrap_or(id)
}

/// Moments a second, each with one sample for the left and one for the right.
pub const RATE: u32 = 48_000;
/// What goes at once: a hundredth of a second.
pub const PART: usize = 480;
pub const PART_TIME: Duration = Duration::from_millis(10);
/// A program's sound begins to go once it has this much, so that what comes a little late leaves no hole.
const START: usize = 2 * PART;
/// More than this waiting is a pause of ours, and would be heard late for ever.
const MOST: usize = 10 * PART;
/// What should be left waiting at the quietest moment of a second.
const SPARE: usize = PART;
/// How often it's looked at whether a program's clock is faster than ours.
const LOOKS: u32 = 100;

/// One program's sound, on its way.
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
    }

    /// How many moments wait to go.
    pub fn waits(&self) -> usize {
        self.waiting.len()
    }

    fn add_to(&mut self, part: &mut [[f32; 2]; PART]) {
        if !self.goes {
            if self.waiting.len() < START {
                return;
            }
            self.goes = true;
            (self.least, self.parts, self.more) = (None, 0, 0);
        }
        if self.waiting.len() > MOST {
            self.waiting.drain(..self.waiting.len() - START);
        }
        let takes = PART.saturating_add_signed(self.more);
        if self.waiting.len() < takes {
            // It stopped, or it's late. What there is still goes.
            for (into, one) in part.iter_mut().zip(self.waiting.drain(..)) {
                *into = [into[0] + one[0], into[1] + one[1]];
            }
            self.goes = false;
            return;
        }
        let last = (takes - 1) as f32;
        for (at, into) in part.iter_mut().enumerate() {
            // Exactly the same ones, when it takes as many as go.
            let from = at as f32 * last / (PART - 1) as f32;
            let (low, rest) = (from.floor() as usize, from.fract());
            let (one, next) = (self.waiting[low], self.waiting[(low + 1).min(takes - 1)]);
            for side in 0..2 {
                into[side] += one[side] + (next[side] - one[side]) * rest;
            }
        }
        self.waiting.drain(..takes);
        self.keep_pace();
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

/// The next hundredth of a second of all of them: left, right, left… There's always one, silent when nobody plays.
pub fn mix<'a>(voices: impl IntoIterator<Item = &'a mut Voice>) -> Vec<i16> {
    let mut part = [[0.0; 2]; PART];
    voices.into_iter().for_each(|voice| voice.add_to(&mut part));
    let whole = |one: f32| (one.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
    part.as_flattened().iter().map(|one| whole(*one)).collect()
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

    fn program(id: u32, parent: u32, file: &str) -> Program {
        Program {
            process: Process { id, parent },
            file: file.into(),
        }
    }

    /// The desktop (1) opened a browser (10, 11, 12), Discord (20, 21), Xovê (30) and Steam (40), and that one a game (41).
    fn desk() -> Vec<Program> {
        vec![
            program(1, 0, "explorer.exe"),
            program(10, 1, "chrome.exe"),
            program(11, 10, "chrome.exe"),
            program(12, 10, "chrome.exe"),
            program(20, 1, "Discord.exe"),
            program(21, 20, "Discord.exe"),
            program(30, 1, "xove.exe"),
            program(40, 1, "steam.exe"),
            program(41, 40, "game.exe"),
        ]
    }

    const APART: Apart = Apart {
        own: 30,
        desktop: Some(1),
    };

    #[test]
    fn a_window_has_its_whole_programs_sound_and_nobody_elses() {
        let of = |window| recorded(Of::Window(window), true, APART, &[1, 11, 21, 30, 41], &desk());
        assert_eq!(of(41), [41], "the game, and not what opened it");
        // A window of any of a browser's processes: the sound comes from another of them.
        assert_eq!((of(10), of(12)), (vec![10], vec![10]));
        assert_eq!(of(21), [20], "Discord itself was chosen");
        // A folder: with the desktop would come everything it opened, Discord and Xovê too.
        assert_eq!((of(1), of(30), of(0)), (vec![], vec![], vec![]));
        assert_eq!(of(99), [99], "one that just opened isn't in the list yet");
    }

    #[test]
    fn a_program_that_opened_xove_or_discord_cant_be_heard_without_them() {
        let mut all = desk();
        all.extend([
            program(50, 1, "cmd.exe"),
            program(51, 50, "xove.exe"),
            program(60, 1, "launcher.exe"),
            program(61, 60, "DiscordPTB.exe"),
        ]);
        let own = Apart { own: 51, ..APART };
        assert_eq!(recorded(Of::Window(50), true, own, &[], &all), [0; 0]);
        assert_eq!(recorded(Of::Window(60), true, own, &[], &all), [0; 0]);
    }

    #[test]
    fn a_screen_has_everyones_sound_without_xoves_and_discords() {
        let playing = [0, 1, 11, 21, 30, 41];
        assert_eq!(recorded(Of::Screen, true, APART, &playing, &desk()), [11, 41]);
        assert_eq!(
            recorded(Of::Screen, false, APART, &playing, &desk()),
            [11, 21, 41]
        );
        // Opened again after an error, Xovê is nobody's any more, and the desktop is still never recorded.
        let mut alone = desk();
        alone[6].process.parent = 999;
        assert_eq!(recorded(Of::Screen, false, APART, &playing, &alone), [11, 21, 41]);
    }

    #[test]
    fn what_was_chosen_is_kept_and_a_file_of_before_still_reads() {
        let off = Sound {
            on: false,
            without_discord: false,
        };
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
            let mixed = mix([&mut voice]);
            assert!(mixed.as_chunks::<2>().0.iter().all(|[l, r]| *l == -*r && *l >= 0));
            went.extend(left(&mixed));
        }
        // The first part waited for the second.
        assert!(went[..PART].iter().all(|one| *one == 0));
        let whole = went[PART..].iter().enumerate();
        whole.for_each(|(at, one)| assert!(one.abs_diff(at as i16) <= 1, "{at}: {one}"));
    }

    #[test]
    fn several_are_added_up_and_too_loud_is_only_as_loud_as_it_gets() {
        let play = |level: f32| {
            let mut voice = Voice::default();
            voice.came(vec![[level, -level]; START]);
            voice
        };
        let (mut one, mut other, mut quiet) = (play(0.25), play(0.5), Voice::default());
        let part = mix([&mut one, &mut other, &mut quiet]);
        assert_eq!(part.len(), 2 * PART);
        assert!(
            part[0].abs_diff(24_575) <= 1 && part[1].abs_diff(-24_575) <= 1,
            "{part:?}"
        );
        let (mut one, mut other) = (play(0.9), play(0.9));
        assert_eq!(mix([&mut one, &mut other])[..2], [i16::MAX, -i16::MAX]);
        assert!(mix(std::iter::empty::<&mut Voice>()).iter().all(|one| *one == 0));
    }

    #[test]
    fn one_that_stops_is_silent_and_begins_again_later() {
        let mut voice = Voice::default();
        voice.came(vec![[0.5; 2]; START + 100]);
        let heard = |voice: &mut Voice| mix([voice]).iter().filter(|one| **one != 0).count() / 2;
        assert_eq!([0; 4].map(|_| heard(&mut voice)), [PART, PART, 100, 0]);
        voice.came(vec![[0.5; 2]; PART]);
        assert_eq!(heard(&mut voice), 0, "not before there's enough");
        voice.came(vec![[0.5; 2]; PART]);
        assert_eq!(heard(&mut voice), PART);
    }

    /// Plays for some minutes from a clock that isn't ours, and says the most that waited and how many holes there were.
    fn drifts(extra: f64) -> (usize, usize) {
        let (mut voice, mut came, mut most, mut holes) = (Voice::default(), 0.0, 0, 0);
        for part in 0..60_000 {
            came += PART as f64 * (1.0 + extra);
            voice.came(std::iter::repeat_n([0.5; 2], came as usize));
            came -= came.floor();
            let silent = mix([&mut voice]).contains(&0);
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
    fn a_long_pause_is_not_heard_late_for_ever() {
        let mut voice = Voice::default();
        voice.came(count(0, 30 * PART));
        mix([&mut voice]);
        assert_eq!(voice.waits(), START - PART);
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
