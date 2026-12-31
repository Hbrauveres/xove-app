//! What's said between Xovê and the program that records a sound for it, and how long Xovê waits to hear it. That program is
//! apart so that Windows can keep it waiting for ever, and nobody else.
use crate::sound::Target;
use std::time::Duration;

/// How recording goes, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heard {
    #[default]
    Not,
    Starts,
    Goes,
    Failed,
}

impl Heard {
    pub fn name(self) -> &'static str {
        match self {
            Self::Not => "without its sound",
            Self::Starts => "its sound starts",
            Self::Goes => "its sound goes",
            Self::Failed => "its sound failed",
        }
    }
}

impl Target {
    /// As one word, for a program's start.
    pub fn word(self) -> String {
        match self {
            Self::Program(id) => id.to_string(),
            Self::AllButXove => "all".into(),
        }
    }

    pub fn read(word: &str) -> Option<Self> {
        match word {
            "all" => Some(Self::AllButXove),
            id => id.parse().ok().map(Self::Program),
        }
    }
}

/// What the program that records says.
#[derive(Clone, Debug, PartialEq)]
pub enum Word {
    /// Windows records from now on.
    Ready,
    /// Nothing came, and Windows still answers.
    Quiet,
    /// Left and right, from -1 to 1.
    Samples(Vec<[f32; 2]>),
    /// Why it can't. It's the last one.
    Failed(String),
}

/// The most moments in one word: a tenth of a second.
pub const AT_ONCE: usize = 4_800;
const MOMENT: usize = size_of::<[f32; 2]>();
const LONGEST: usize = AT_ONCE * MOMENT;
/// Of why it can't.
const REASON: usize = 512;
/// What it is, and how many bytes follow.
const HEAD: usize = 3;

impl Word {
    /// More than `AT_ONCE` samples, and the end of a long reason, are left out.
    pub fn bytes(&self) -> Vec<u8> {
        let (kind, what) = match self {
            Self::Ready => (1, Vec::new()),
            Self::Quiet => (2, Vec::new()),
            Self::Samples(samples) => {
                let samples = &samples[..samples.len().min(AT_ONCE)];
                let sides = samples.as_flattened().iter();
                (3, sides.flat_map(|side| side.to_le_bytes()).collect())
            }
            Self::Failed(why) => (4, why.bytes().take(REASON).collect()),
        };
        let [low, high] = (what.len() as u16).to_le_bytes();
        [&[kind, low, high], &what[..]].concat()
    }

    fn read(kind: u8, what: &[u8]) -> Option<Self> {
        match kind {
            1 if what.is_empty() => Some(Self::Ready),
            2 if what.is_empty() => Some(Self::Quiet),
            3 if what.len().is_multiple_of(MOMENT) => {
                let sides = what
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|side| f32::from_le_bytes(*side));
                let sides: Vec<_> = sides.collect();
                Some(Self::Samples(sides.as_chunks::<2>().0.to_vec()))
            }
            4 if what.len() <= REASON => Some(Self::Failed(String::from_utf8_lossy(what).into_owned())),
            _ => None,
        }
    }
}

/// What came isn't what that program says.
#[derive(Debug, PartialEq, Eq)]
pub struct Nonsense;

/// Makes words again of what comes in pieces of any size. It never keeps more than one that isn't whole.
#[derive(Debug, Default)]
pub struct Words {
    waiting: Vec<u8>,
}

impl Words {
    pub fn came(&mut self, bytes: &[u8]) -> Result<Vec<Word>, Nonsense> {
        self.waiting.extend_from_slice(bytes);
        let (mut words, mut at) = (Vec::new(), 0);
        while let Some([kind, low, high]) = self.waiting[at..].first_chunk::<HEAD>() {
            let long = usize::from(u16::from_le_bytes([*low, *high]));
            if long > LONGEST || !(1..=4).contains(kind) {
                return Err(Nonsense);
            }
            let from = at + HEAD;
            let Some(what) = self.waiting.get(from..from + long) else {
                break;
            };
            words.push(Word::read(*kind, what).ok_or(Nonsense)?);
            at = from + long;
        }
        self.waiting.drain(..at);
        Ok(words)
    }
}

/// How long it may take to be ready, and then to say anything: it does so 5 times a second, however quiet it is.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub start: Duration,
    pub silence: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(5),
            silence: Duration::from_secs(2),
        }
    }
}

/// Whoever waits looked this long ago: Xovê itself was away, as when the PC sleeps, and what was said meanwhile isn't late.
const AWAY: Duration = Duration::from_millis(500);

/// Knows when to stop waiting. Every time is since it began.
#[derive(Debug)]
pub struct Patience {
    limits: Limits,
    ready: bool,
    heard: Duration,
    looked: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Late {
    Start,
    Answer,
}

impl Patience {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            ready: false,
            heard: Duration::ZERO,
            looked: Duration::ZERO,
        }
    }

    pub fn hears(&mut self, now: Duration, word: &Word) {
        self.ready |= *word == Word::Ready;
        // Before it's ready nothing counts: it's Windows' answer that's waited for.
        if self.ready {
            self.heard = now;
        }
    }

    /// Asked many times a second, after what came was heard.
    pub fn is_over(&mut self, now: Duration) -> Option<Late> {
        let away = now.saturating_sub(self.looked);
        if away > AWAY {
            self.heard = now.min(self.heard + away);
        }
        self.looked = now;
        let (most, late) = if self.ready {
            (self.limits.silence, Late::Answer)
        } else {
            (self.limits.start, Late::Start)
        };
        (now.saturating_sub(self.heard) > most).then_some(late)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Word> {
        vec![
            Word::Ready,
            Word::Samples(vec![[0.25, -0.5], [1.0, 0.0]]),
            Word::Quiet,
            Word::Samples(vec![[-1.0, 0.125]; AT_ONCE]),
            Word::Failed("não".into()),
        ]
    }

    #[test]
    fn what_was_said_comes_out_the_same_in_pieces_of_any_size() {
        let said: Vec<u8> = all().iter().flat_map(Word::bytes).collect();
        for size in [1, 2, 7, 4096, said.len()] {
            let mut words = Words::default();
            let came = said.chunks(size).flat_map(|piece| words.came(piece).unwrap());
            assert_eq!(came.collect::<Vec<_>>(), all(), "{size}");
            assert!(words.waiting.is_empty());
        }
    }

    #[test]
    fn a_word_is_never_longer_than_it_may_be() {
        let long = [
            Word::Samples(vec![[0.0; 2]; 9 * AT_ONCE]),
            Word::Failed("é".repeat(9000)),
        ];
        for word in long {
            let words = Words::default().came(&word.bytes()).unwrap();
            assert_eq!(words.len(), 1);
            assert!(word.bytes().len() <= HEAD + LONGEST);
        }
    }

    #[test]
    fn what_isnt_a_word_is_never_waited_for() {
        let nonsense: [&[u8]; 6] = [
            &[0, 0, 0],
            &[9, 0, 0],
            &[3, 0xFF, 0xFF],
            &[1, 1, 0, 0],
            &[3, 4, 0, 0, 0, 0, 0],
            b"running 1 test\n",
        ];
        for bytes in nonsense {
            assert_eq!(Words::default().came(bytes), Err(Nonsense), "{bytes:?}");
        }
    }

    #[test]
    fn a_target_is_the_same_on_the_other_side() {
        for target in [Target::Program(42), Target::AllButXove] {
            assert_eq!(Target::read(&target.word()), Some(target));
        }
        assert_eq!((Target::read(""), Target::read("-1")), (None, None));
    }

    /// Looks a hundred times a second, and hears `word` as often as said. When it's over, and how.
    fn over(word: impl Fn(u64) -> Option<Word>, until: u64) -> Option<(u64, Late)> {
        let mut patience = Patience::new(Limits::default());
        (0..until).step_by(10).find_map(|ms| {
            let now = Duration::from_millis(ms);
            if let Some(word) = word(ms) {
                patience.hears(now, &word);
            }
            patience.is_over(now).map(|late| (ms, late))
        })
    }

    #[test]
    fn its_waited_for_five_seconds_and_then_two() {
        assert_eq!(over(|_| None, 60_000), Some((5010, Late::Start)));
        // Only Windows' answer makes it ready.
        assert_eq!(over(|_| Some(Word::Quiet), 60_000), Some((5010, Late::Start)));
        let stops = |ms| (ms == 4900).then_some(Word::Ready);
        assert_eq!(over(stops, 60_000), Some((6910, Late::Answer)));
        let goes = |ms: u64| match ms {
            1000 => Some(Word::Ready),
            ms => ms.is_multiple_of(200).then_some(Word::Quiet),
        };
        assert_eq!(over(goes, 60_000), None);
    }

    #[test]
    fn a_pc_that_slept_isnt_what_records_being_late() {
        let mut patience = Patience::new(Limits::default());
        let at = Duration::from_millis;
        patience.hears(at(10), &Word::Ready);
        assert_eq!(patience.is_over(at(10)), None);
        assert_eq!(patience.is_over(at(3_600_000)), None);
        // It has as long as ever from there on.
        for ms in (3_600_010..3_602_000).step_by(10) {
            assert_eq!(patience.is_over(at(ms)), None, "{ms}");
        }
        assert_eq!(patience.is_over(at(3_602_010)), Some(Late::Answer));
    }
}
