//! What's recorded at once, and adding it up: each program by itself, on a thread of its own, or everyone but Xovê. Whatever
//! Windows keeps waiting is only that thread: it's left out, and the others go on. Nothing here waits.
use super::recorder::{Ear, ROUND};
use anyhow::{Result, bail};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, channel, sync_channel},
    },
    thread::JoinHandle,
    time::Duration,
};
use xove_core::{
    apps::{Key, of_others},
    recording::{AT_ONCE, Late, Limits, Patience, Record, Word},
    sound::{Mix, Process, Target, Voice, brings, opened_by},
};

/// Windows' side of it, or a made-up one.
pub trait Ears: Send + Sync + 'static {
    type One: Ear;
    /// May never come back, and gives up soon after `over`.
    fn open(&self, target: Target, over: &AtomicBool) -> Result<Self::One>;
    /// The programs that have a sound open. May never come back.
    fn heard(&self) -> Result<Vec<u32>>;
    fn programs(&self) -> Result<Vec<Process>>;
    fn desktop(&self) -> Option<u32>;
}

/// How many words of each can wait to be added up. The new ones are left out after that.
const WAITING: usize = 20;
/// How often it looks for programs that came or went.
const LOOKS: Duration = Duration::from_millis(200);
/// How long Windows may take to start one: a little less than Xovê waits, so that the reason gets there.
const LIMITS: Limits = Limits {
    start: Duration::from_millis(4500),
    silence: Duration::from_secs(2),
};
/// How long nobody may say who has a sound.
const NOBODY_SAYS: Duration = Duration::from_secs(10);
/// A longer step than this is the PC that slept, or Xovê that didn't listen.
const STEP: Duration = Duration::from_millis(100);
/// How long after each failure an app is tried again. After the last one it's left out.
const AGAIN: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];
/// One that went this long is as good as new when it fails.
const WENT_WELL: Duration = Duration::from_secs(10);

/// One that's being recorded.
struct Open {
    /// Its program's file: the number may be another's later.
    file: Option<Key>,
    words: Receiver<Word>,
    over: Arc<AtomicBool>,
    thread: JoinHandle<()>,
    since: Duration,
    patience: Patience,
    voice: Voice,
    ready: bool,
    /// This one brings its sound too, and takes its place once it's heard.
    until: Option<Target>,
}

/// One that couldn't be.
struct Failed {
    tries: usize,
    again: Duration,
    /// It was recorded once.
    went: bool,
    why: String,
    /// Windows didn't come back to it, and another one asking for the same would wait too.
    stuck: Option<JoinHandle<()>>,
}

impl Failed {
    fn is_stuck(&self) -> bool {
        self.stuck.as_ref().is_some_and(|thread| !thread.is_finished())
    }

    fn is_given_up(&self) -> bool {
        self.tries > AGAIN.len() || self.is_stuck()
    }

    fn rests(&self, now: Duration) -> bool {
        now < self.again || self.is_given_up()
    }
}

/// What's found out on threads of their own. Who has a sound may never be said; which programs run is, and takes long enough
/// for a hole in the sound.
struct Looks {
    heard: Receiver<Result<Vec<u32>>>,
    programs: Receiver<Result<Vec<Process>>>,
}

pub struct Desk<E> {
    ears: Arc<E>,
    xove: u32,
    record: Option<Record>,
    open: BTreeMap<Target, Open>,
    failed: BTreeMap<Target, Failed>,
    leaving: Vec<JoinHandle<()>>,
    /// Once it goes app by app.
    looks: Option<Looks>,
    heard: Option<Vec<u32>>,
    unheard: Duration,
    programs: Vec<Process>,
    /// When it looks again which ones to record.
    next: Duration,
    stepped: Duration,
    mix: Mix,
    /// Anything was recorded.
    went: bool,
    said_ready: bool,
}

impl<E: Ears> Desk<E> {
    pub fn new(ears: E, xove: u32) -> Self {
        Self {
            ears: Arc::new(ears),
            xove,
            record: None,
            open: BTreeMap::new(),
            failed: BTreeMap::new(),
            leaving: Vec::new(),
            looks: None,
            heard: None,
            unheard: Duration::ZERO,
            programs: Vec::new(),
            next: Duration::ZERO,
            stepped: Duration::ZERO,
            mix: Mix::default(),
            went: false,
            said_ready: false,
        }
    }

    /// From now on. What doesn't go any more is in nothing that `part` gives after this.
    pub fn follow(&mut self, record: Record, now: Duration) {
        self.record = Some(record);
        // Whoever asks again has perhaps closed what was in the way.
        self.failed.retain(|_, one| one.is_stuck());
        self.look(now);
    }

    /// What there's to say. It can't go on after `Failed`.
    pub fn step(&mut self, now: Duration) -> Vec<Word> {
        let step = now.saturating_sub(self.stepped).min(STEP);
        self.stepped = now;
        let mut says = self.hear(now);
        if let Some(looks) = &self.looks {
            self.unheard += step;
            // Of one that failed nothing is known, and what was known before stays.
            for found in looks.heard.try_iter().flatten() {
                self.unheard = Duration::ZERO;
                self.next = now;
                self.heard = Some(found);
            }
            for found in looks.programs.try_iter().flatten() {
                self.next = now;
                self.programs = found;
            }
        }
        if now >= self.next {
            self.look(now);
        }
        self.leaving.retain(|thread| !thread.is_finished());
        if let Some(why) = self.is_hopeless() {
            says.push(Word::Failed(why));
        } else if !self.said_ready && self.is_ready() {
            self.said_ready = true;
            says.push(Word::Ready);
        }
        says
    }

    /// The next hundredth of a second of all of them together. None when nothing is heard.
    pub fn part(&mut self) -> Option<Vec<[f32; 2]>> {
        let parts = self.open.iter_mut();
        let parts = parts.filter_map(|(target, one)| Some((*target, one.voice.moments()?)));
        let mut parts: BTreeMap<_, _> = parts.collect();
        let replaced = self.open.iter().filter(|(_, one)| {
            let by = one.until.as_ref();
            by.is_some_and(|by| parts.contains_key(by))
        });
        for target in replaced.map(|(target, _)| *target).collect::<Vec<_>>() {
            parts.remove(&target);
            self.stop(target);
        }
        (!parts.is_empty()).then(|| self.mix.of(parts.into_values()))
    }

    pub fn let_go(&mut self) {
        self.record = None;
        let open: Vec<_> = self.open.keys().copied().collect();
        open.into_iter().for_each(|target| self.stop(target));
    }

    /// After `let_go`: whether Windows took all of it back.
    pub fn is_gone(&self) -> bool {
        self.leaving.iter().all(JoinHandle::is_finished)
    }

    /// Nothing of it is heard from now on.
    fn stop(&mut self, target: Target) {
        if let Some(one) = self.open.remove(&target) {
            one.over.store(true, Ordering::Release);
            self.leaving.push(one.thread);
        }
    }

    fn hear(&mut self, now: Duration) -> Vec<Word> {
        let mut fails = Vec::new();
        for (target, one) in &mut self.open {
            let since = now.saturating_sub(one.since);
            // One that never ends doesn't keep the others waiting.
            for _ in 0..WAITING {
                let word = match one.words.try_recv() {
                    Ok(word) => word,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => Word::Failed("it broke off".into()),
                };
                one.patience.hears(since, &word);
                match word {
                    Word::Ready => (one.ready, self.went) = (true, true),
                    Word::Samples(samples) => one.voice.came(samples),
                    Word::Failed(why) => {
                        fails.push((*target, why, false));
                        break;
                    }
                    Word::Quiet | Word::Took(_) | Word::LeftOut(_) => {}
                }
            }
            if let Some(late) = one.patience.is_over(since)
                && fails.last().is_none_or(|(last, ..)| last != target)
            {
                let why = match late {
                    Late::Start => "it didn't start in time",
                    Late::Answer => "it stopped answering",
                };
                fails.push((*target, why.to_owned(), true));
            }
        }
        let fails = fails.into_iter();
        fails
            .filter_map(|(target, why, stuck)| self.fail(target, why, stuck, now))
            .collect()
    }

    fn fail(&mut self, target: Target, why: String, stuck: bool, now: Duration) -> Option<Word> {
        let one = self.open.remove(&target)?;
        one.over.store(true, Ordering::Release);
        self.next = now;
        let before = self.failed.remove(&target);
        let well = one.ready && now.saturating_sub(one.since) > WENT_WELL;
        let tries = before.as_ref().filter(|_| !well).map_or(0, |before| before.tries);
        let name = match &one.file {
            Some(file) => file.file().to_owned(),
            None => format!("{target:?}"),
        };
        let said = format!("{name}: {why}");
        let wait = AGAIN.get(tries).copied().unwrap_or_default();
        let failed = Failed {
            tries: tries + 1,
            again: now + wait,
            went: one.ready || before.is_some_and(|before| before.went),
            why,
            stuck: stuck.then_some(one.thread),
        };
        self.failed.insert(target, failed);
        self.is_by_app().then_some(Word::LeftOut(said))
    }

    fn is_by_app(&self) -> bool {
        matches!(&self.record, Some(Record::Screen(apps)) if !apps.is_all())
    }

    fn is_ready(&self) -> bool {
        let silent =
            self.is_by_app() && self.heard.is_some() && self.open.is_empty() && self.failed.is_empty();
        silent || self.open.values().any(|one| one.ready)
    }

    /// Why nothing can be recorded.
    fn is_hopeless(&self) -> Option<String> {
        if self.is_by_app() && self.unheard > NOBODY_SAYS {
            return Some("Windows doesn't say who has a sound".into());
        }
        let one = match &self.record {
            Some(Record::Window(id)) => Some(Target::Program(*id)),
            Some(Record::Screen(apps)) if apps.is_all() => Some(Target::AllButXove),
            _ => None,
        };
        if let Some(one) = one {
            return self.failed.get(&one).map(|failed| failed.why.clone());
        }
        let first = self.failed.values().next().filter(|_| self.open.is_empty())?;
        // One that never could be, left alone after the others closed, says nothing about the next ones.
        let over = self.failed.values().all(Failed::is_given_up);
        let all = !self.went || self.failed.values().any(|one| one.went);
        (over && all).then(|| first.why.clone())
    }

    /// Begins what should be recorded, and ends what shouldn't.
    fn look(&mut self, now: Duration) {
        self.next = now + LOOKS;
        if self.is_by_app() && self.looks.is_none() {
            self.programs = self.ears.programs().unwrap_or_default();
            let heard = looks(&self.ears, E::heard);
            let programs = looks(&self.ears, E::programs);
            self.looks = heard
                .zip(programs)
                .map(|(heard, programs)| Looks { heard, programs });
        }
        let files: BTreeMap<u32, Key> = self
            .programs
            .iter()
            .map(|one| (one.id, Key::of(&one.file)))
            .collect();
        let file = |target: &Target| match target {
            Target::Program(id) => files.get(id).cloned(),
            Target::AllButXove => None,
        };
        if let Some(Record::Screen(apps)) = &self.record
            && !apps.is_all()
        {
            // What's gone, or is turned off, is nothing that failed.
            self.failed
                .retain(|target, _| file(target).is_some_and(|file| apps.goes(&file)));
        }
        let wanted = self.wanted(now);
        let (by_app, mut ends) = (self.is_by_app(), Vec::new());
        for (target, one) in &mut self.open {
            one.until = None;
            if by_app && one.file != file(target) {
                ends.push(*target);
            } else if !wanted.contains(target) {
                one.until = wanted
                    .iter()
                    .find(|by| bring(**by, *target, &self.programs))
                    .copied();
                if one.until.is_none() {
                    ends.push(*target);
                }
            }
        }
        ends.into_iter().for_each(|target| self.stop(target));
        for target in wanted {
            if !self.open.contains_key(&target) {
                self.start(target, file(&target), now);
            }
        }
    }

    fn wanted(&self, now: Duration) -> Vec<Target> {
        let all = match &self.record {
            None => vec![],
            Some(Record::Window(id)) => vec![Target::Program(*id)],
            Some(Record::Screen(apps)) if apps.is_all() => vec![Target::AllButXove],
            Some(Record::Screen(apps)) => {
                let mut heard = self.heard.clone().unwrap_or_default();
                // One that's recorded goes on while its program closes its sound and opens it again.
                heard.extend(self.open.keys().filter_map(|target| match target {
                    Target::Program(id) => Some(*id),
                    Target::AllButXove => None,
                }));
                // Without one that can't be recorded, what it opened is recorded by itself.
                let rests = |id: &u32| {
                    self.failed
                        .get(&Target::Program(*id))
                        .is_some_and(|one| one.rests(now))
                };
                heard.retain(|id| !rests(id));
                let heard = of_others(&heard, self.xove, self.ears.desktop(), &self.programs);
                let programs = apps.to_record(&heard, self.xove, &self.programs);
                programs.into_iter().map(Target::Program).collect()
            }
        };
        let rests = |target: &Target| self.failed.get(target).is_some_and(|one| one.rests(now));
        all.into_iter().filter(|target| !rests(target)).collect()
    }

    fn start(&mut self, target: Target, file: Option<Key>, now: Duration) {
        let (tell, words) = sync_channel(WAITING);
        let over = Arc::new(AtomicBool::new(false));
        let (ears, stops) = (self.ears.clone(), over.clone());
        let thread = std::thread::Builder::new().name("a sound".into());
        let thread = thread.spawn(move || {
            if let Err(e) = listen(target, &*ears, &tell, &stops) {
                let _ = tell.send(Word::Failed(format!("{e:#}")));
            }
        });
        // Without room for a thread it's tried again at the next look.
        let Ok(thread) = thread else { return };
        let one = Open {
            file,
            words,
            over,
            thread,
            since: now,
            patience: Patience::new(LIMITS),
            voice: Voice::default(),
            ready: false,
            until: None,
        };
        self.open.insert(target, one);
    }
}

/// Whether recording `by` records `target` too.
fn bring(by: Target, target: Target, all: &[Process]) -> bool {
    match (by, target) {
        (Target::AllButXove, _) => true,
        (Target::Program(by), Target::Program(id)) => opened_by(id, by, all),
        (Target::Program(_), Target::AllButXove) => false,
    }
}

/// Asks again and again, until nobody hears it.
fn looks<E: Ears, Found: Send + 'static>(
    ears: &Arc<E>,
    ask: fn(&E) -> Result<Found>,
) -> Option<Receiver<Result<Found>>> {
    let (tell, found) = channel();
    let ears = ears.clone();
    let thread = std::thread::Builder::new().name("who has a sound".into());
    let thread = thread.spawn(move || {
        while tell.send(ask(&ears)).is_ok() {
            std::thread::sleep(LOOKS);
        }
    });
    thread.is_ok().then_some(found)
}

/// The thread that Windows may keep.
fn listen<E: Ears>(target: Target, ears: &E, tell: &SyncSender<Word>, over: &AtomicBool) -> Result<()> {
    if records_xove(target, &ears.programs()?) {
        bail!("that would record Xovê itself");
    }
    let mut ear = ears.open(target, over)?;
    // Whoever hears nothing has no room for more, and what's late is worth nothing.
    let says = |word| drop(tell.try_send(word));
    says(Word::Ready);
    while !over.load(Ordering::Acquire) {
        ear.wait(ROUND);
        let mut quiet = true;
        while !over.load(Ordering::Acquire)
            && let Some(samples) = ear.read()?
        {
            quiet = false;
            samples
                .chunks(AT_ONCE)
                .for_each(|some| says(Word::Samples(some.to_vec())));
        }
        if quiet {
            says(Word::Quiet);
        }
    }
    Ok(())
}

/// Xovê opened this program, so whoever has Xovê's sound opened this one too.
fn records_xove(target: Target, all: &[Process]) -> bool {
    matches!(target, Target::Program(id) if brings(id, std::process::id(), all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::programs;

    #[test]
    fn it_refuses_to_record_itself_and_who_opened_it() {
        let all = programs::all().unwrap();
        let own = std::process::id();
        let opener = all.iter().find(|one| one.id == own).unwrap().parent;
        for id in [0, own, opener] {
            assert!(records_xove(Target::Program(id), &all), "{id}");
        }
        assert!(!records_xove(Target::Program(u32::MAX), &all));
        assert!(!records_xove(Target::AllButXove, &all));
    }
}
