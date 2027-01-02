//! With a microphone and a room that are made up: no test ever opens this PC's.
use super::*;
use crate::rooms::tests::room;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};
use xove_core::{now::Seat, press::Gate, rooms::MyRoom};

/// What Windows and the video server would say, and what they were asked.
#[derive(Default)]
struct MadeUp {
    /// Windows' own first. None at all: nothing is plugged in.
    there: Mutex<Vec<&'static str>>,
    blocked: AtomicBool,
    /// Each one that was opened, or gone on with.
    used: Mutex<Vec<String>>,
    open: Arc<AtomicU32>,
    /// What each room receives from me now.
    sent: Mutex<Vec<u32>>,
    /// Sending never gets its answer.
    hangs: AtomicBool,
    refuses: AtomicU32,
    cut: AtomicBool,
    muted: AtomicBool,
    /// The video server lets nobody speak.
    silenced: AtomicBool,
}

struct Mic {
    name: String,
    open: Arc<AtomicU32>,
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.open.fetch_sub(1, SeqCst);
    }
}

impl MadeUp {
    fn which(&self, press: &Press<Speaks>) -> Result<String, NotOpen> {
        let there = self.there.lock().unwrap();
        let chosen = press.what().microphone.as_deref();
        let one = there.iter().find(|one| Some(**one) == chosen);
        let one = one.or(there.first()).ok_or(NotOpen::NoneThere)?;
        Ok((*one).to_owned())
    }

    fn is_open(&self) -> bool {
        self.open.load(SeqCst) > 0
    }

    fn sent(&self) -> Vec<u32> {
        self.sent.lock().unwrap().clone()
    }

    fn used(&self) -> Vec<String> {
        self.used.lock().unwrap().clone()
    }
}

impl Way for MadeUp {
    type Room = u32;
    type Mic = Mic;
    type Track = ();

    fn open(&self, press: &Press<Speaks>) -> Result<Mic, NotOpen> {
        if self.blocked.load(SeqCst) {
            return Err(NotOpen::Blocked);
        }
        let name = self.which(press)?;
        self.used.lock().unwrap().push(name.clone());
        assert_eq!(self.open.fetch_add(1, SeqCst), 0, "one at a time");
        let open = self.open.clone();
        Ok(Mic { name, open })
    }

    fn follow(&self, mic: &mut Mic, press: &Press<Speaks>) -> Result<bool, NotOpen> {
        let name = self.which(press)?;
        let other = name != mic.name;
        if other {
            self.used.lock().unwrap().push(name.clone());
            mic.name = name;
        }
        Ok(other)
    }

    fn track(&self, _: &Mic) {}

    async fn send(&self, room: &u32, (): ()) -> Result<(), String> {
        if self.hangs.load(SeqCst) {
            std::future::pending::<()>().await;
        }
        let refuses = self
            .refuses
            .try_update(SeqCst, SeqCst, |left| left.checked_sub(1));
        if refuses.is_ok() {
            return Err("no answer".into());
        }
        self.sent.lock().unwrap().push(*room);
        Ok(())
    }

    async fn take_back(&self, room: &u32) {
        self.sent.lock().unwrap().retain(|one| one != room);
    }

    fn lets_me(&self, _: &u32) -> bool {
        !self.silenced.load(SeqCst)
    }

    fn receives(&self, _: &u32) -> bool {
        !self.cut.load(SeqCst)
    }

    fn is_muted(&self, _: &u32) -> bool {
        self.muted.load(SeqCst)
    }
}

/// Someone in SOFA, with a microphone they can press.
struct Rig {
    way: Arc<MadeUp>,
    news: watch::Sender<Now>,
    lend: watch::Sender<Option<Joined<u32>>>,
    sends: watch::Sender<Sending>,
    asks: mpsc::UnboundedSender<Ask>,
    stand: watch::Receiver<Stand>,
    heard_in: watch::Receiver<Option<Code>>,
    said: mpsc::UnboundedReceiver<Say>,
}

fn joined(number: u32, code: &str) -> Joined<u32> {
    Joined {
        room: Arc::new(number),
        code: Some(code.into()),
    }
}

impl Rig {
    fn new(voice: Voices) -> Self {
        let way = Arc::new(MadeUp::default());
        *way.there.lock().unwrap() = vec!["desk", "headset"];
        let mut now = Now {
            me: serde_json::from_value(
                serde_json::json!({ "code": "ANA", "name": "Ana", "status": "MEMBER" }),
            )
            .unwrap(),
            rooms: ["SOFA", "GAMES"]
                .map(|code| MyRoom { voice, ..room(code) })
                .into(),
            ..Now::default()
        };
        goes(&mut now, "SOFA");
        let (news, heard) = watch::channel(now);
        let (lend, lent) = watch::channel(Some(joined(1, "SOFA")));
        let (sends, sending) = watch::channel(Sending::default());
        let (asks, asked) = mpsc::unbounded_channel();
        let (tell, stand) = watch::channel(Stand::Off);
        let (hears, heard_in) = watch::channel(None);
        let (say, said) = mpsc::unbounded_channel();
        let speaker = Speaker {
            way: way.clone(),
            news: heard,
            joined: lent,
            sending,
            asks: asked,
            stand: tell,
            heard_in: hears,
            say,
            log: Log::new(None),
            later: None,
        };
        tokio::spawn(speaker.run());
        Self {
            way,
            news,
            lend,
            sends,
            asks,
            stand,
            heard_in,
            said,
        }
    }

    fn press(&self, microphone: Option<&str>) {
        let speaks = Speaks {
            microphone: microphone.map(str::to_owned),
        };
        let press = Gate::of_a_test().press(speaks, &self.news.borrow().stay);
        self.asks.send(Ask::On(press)).unwrap();
    }

    fn change(&self, change: impl FnOnce(&mut Now)) {
        self.news.send_modify(|now| {
            change(now);
            now.follow_stay();
        });
    }

    fn voice_is(&self, voice: Voices) {
        self.change(|now| now.rooms.iter_mut().for_each(|room| room.voice = voice));
    }

    async fn stands(&mut self, stand: Stand) {
        let waits = self.stand.wait_for(|now| *now == stand);
        let there = timeout(Duration::from_secs(100), waits).await;
        assert!(there.is_ok(), "never {stand:?}");
    }

    async fn on(voice: Voices) -> Self {
        let mut rig = Self::new(voice);
        rig.sends.send_replace(SCREEN);
        rig.press(None);
        rig.stands(Stand::On).await;
        assert!(rig.way.is_open());
        assert_eq!(rig.way.sent(), [1]);
        rig
    }

    /// Off, closed, and the room receives nothing.
    async fn is_all_off(&mut self) {
        self.stands(Stand::Off).await;
        let way = self.way.clone();
        soon("it's closed", || !way.is_open() && way.sent().is_empty()).await;
    }

    fn says(&mut self) -> Vec<Say> {
        std::iter::from_fn(|| self.said.try_recv().ok()).collect()
    }
}

const SCREEN: Sending = Sending {
    screen: true,
    camera: false,
};

fn goes(now: &mut Now, room: &str) {
    (now.wants, now.at, now.seat) = (Some(room.into()), Some(room.into()), Seat::In);
    now.follow_stay();
}

/// The clock goes on by itself while everyone waits.
async fn soon(what: &str, is_so: impl Fn() -> bool) {
    let waits = async {
        while !is_so() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let there = timeout(Duration::from_secs(100), waits).await;
    assert!(there.is_ok(), "never: {what}");
}

/// Long enough for whatever would happen by itself.
async fn a_while() {
    tokio::time::sleep(Duration::from_secs(8)).await;
}

#[tokio::test(start_paused = true)]
async fn a_press_turns_it_on_and_another_closes_it() {
    let mut rig = Rig::on(Voices::Everyone).await;
    rig.asks.send(Ask::Off).unwrap();
    rig.is_all_off().await;
    rig.press(None);
    rig.stands(Stand::On).await;
    assert_eq!(rig.way.used(), ["desk", "desk"]);
    assert_eq!(rig.says(), []);
}

#[tokio::test(start_paused = true)]
async fn a_room_hears_me_only_while_it_gets_my_voice() {
    let mut rig = Rig::new(Voices::Everyone);
    let hears = |rig: &Rig| rig.heard_in.borrow().clone();
    a_while().await;
    assert_eq!(hears(&rig), None, "never pressed");
    rig.press(None);
    rig.stands(Stand::On).await;
    a_while().await;
    assert_eq!(hears(&rig).as_deref(), Some("SOFA"));
    // A cut that the video server's library mends by itself, and one that it doesn't.
    rig.way.cut.store(true, SeqCst);
    a_while().await;
    assert_eq!((hears(&rig), *rig.stand.borrow()), (None, Stand::On));
    rig.way.cut.store(false, SeqCst);
    a_while().await;
    assert!(hears(&rig).is_some());
    rig.lend.send_replace(None);
    a_while().await;
    assert_eq!((hears(&rig), *rig.stand.borrow()), (None, Stand::On));
    rig.lend.send_replace(Some(joined(2, "SOFA")));
    a_while().await;
    assert!(hears(&rig).is_some());
    rig.asks.send(Ask::Off).unwrap();
    rig.is_all_off().await;
    assert_eq!(hears(&rig), None);
    assert_eq!(rig.way.used().len(), 2, "listening to it opened nothing more");
}

#[tokio::test(start_paused = true)]
async fn nothing_but_a_press_opens_it() {
    let rig = Rig::new(Voices::Nobody);
    for voice in [Voices::Everyone, Voices::Streams, Voices::Everyone] {
        rig.voice_is(voice);
        rig.sends.send_replace(SCREEN);
        rig.lend.send_replace(None);
        a_while().await;
        rig.lend.send_replace(Some(joined(2, "SOFA")));
        rig.sends.send_replace(Sending::default());
        a_while().await;
    }
    rig.asks.send(Ask::Off).unwrap();
    a_while().await;
    assert!(rig.way.used().is_empty());
}

#[tokio::test(start_paused = true)]
async fn someone_else_can_only_turn_it_off_and_its_person_turns_it_on_again() {
    let mut rig = Rig::on(Voices::Everyone).await;
    rig.change(|now| now.silenced.microphone += 1);
    rig.is_all_off().await;
    a_while().await;
    assert!(!rig.way.is_open(), "nothing but a press");
    rig.press(None);
    rig.stands(Stand::On).await;
    a_while().await;
    assert!(rig.way.is_open(), "it isn't for good");

    // The video server says it too, and its news can be the only one.
    rig.way.muted.store(true, SeqCst);
    rig.is_all_off().await;
    rig.way.muted.store(false, SeqCst);
    a_while().await;
    assert!(!rig.way.is_open());
    // What's done to one that's off is no reason to open it.
    rig.change(|now| now.silenced.microphone += 1);
    a_while().await;
    assert!(!rig.way.is_open());
    assert_eq!(rig.says(), [], "the API's own news say it");
}

#[tokio::test(start_paused = true)]
async fn where_everyone_speaks_streaming_changes_nothing() {
    let mut rig = Rig::new(Voices::Everyone);
    rig.press(None);
    rig.stands(Stand::On).await;
    for sending in [SCREEN, Sending::default()] {
        rig.sends.send_replace(sending);
        a_while().await;
        assert!(rig.way.is_open());
    }
    assert_eq!(rig.way.used().len(), 1, "it never closed");
}

#[tokio::test(start_paused = true)]
async fn where_only_who_streams_speaks_it_goes_with_my_last_stream() {
    let mut rig = Rig::new(Voices::Streams);
    rig.press(None);
    a_while().await;
    assert!(rig.way.used().is_empty(), "I stream nothing");
    let camera = Sending {
        camera: true,
        ..Sending::default()
    };
    rig.sends.send_replace(SCREEN);
    rig.press(None);
    rig.stands(Stand::On).await;
    rig.sends.send_replace(camera);
    a_while().await;
    assert!(rig.way.is_open());
    rig.sends.send_replace(Sending::default());
    rig.is_all_off().await;
    rig.sends.send_replace(SCREEN);
    a_while().await;
    assert!(!rig.way.is_open(), "off each time I start");
    assert_eq!(rig.says(), [], "I ended it myself");
}

#[tokio::test(start_paused = true)]
async fn the_owners_choice_closes_it_and_says_so_once() {
    for voice in [Voices::Nobody, Voices::Streams] {
        let mut rig = Rig::on(Voices::Everyone).await;
        rig.sends.send_replace(Sending::default());
        rig.voice_is(voice);
        rig.is_all_off().await;
        assert_eq!(rig.says(), [Say::Note(voice.closed())]);
        rig.voice_is(Voices::Everyone);
        a_while().await;
        assert!(!rig.way.is_open(), "only a press opens it again");
        assert_eq!(rig.says(), []);
    }
}

#[tokio::test(start_paused = true)]
async fn it_ends_with_the_stay_and_never_comes_back_with_the_next() {
    type Change = fn(&mut Now);
    let changes: [(&str, Change, &[Say]); 4] = [
        ("another room", |now| goes(now, "GAMES"), &[]),
        ("signed out", |now| now.me = None, &[]),
        ("sleep", |now| now.slept += 1, &[Say::Note(STOPPED)]),
        (
            "no seat",
            |now| now.seat = Seat::Waiting { place: 1 },
            &[Say::Note(STOPPED)],
        ),
    ];
    for (what, change, says) in changes {
        let mut rig = Rig::on(Voices::Everyone).await;
        let me = rig.news.borrow().me.clone();
        rig.change(change);
        rig.is_all_off().await;
        assert_eq!(rig.says(), says, "{what}");
        rig.change(|now| {
            now.me = me;
            goes(now, "SOFA");
        });
        a_while().await;
        assert!(!rig.way.is_open(), "{what}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_press_of_a_stay_that_ended_opens_nothing() {
    let rig = Rig::new(Voices::Everyone);
    let old = Gate::of_a_test().press(Speaks::default(), &rig.news.borrow().stay);
    rig.change(|now| goes(now, "GAMES"));
    rig.change(|now| goes(now, "SOFA"));
    rig.asks.send(Ask::On(old)).unwrap();
    a_while().await;
    // Nor one for this room, while the video is still the last one's.
    rig.lend.send_replace(Some(joined(2, "GAMES")));
    rig.press(None);
    a_while().await;
    assert!(rig.way.used().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_short_cut_closes_it_and_it_comes_back_and_a_minute_ends_it() {
    let mut rig = Rig::on(Voices::Everyone).await;
    rig.lend.send_replace(None);
    let way = rig.way.clone();
    soon("closed meanwhile", || !way.is_open()).await;
    a_while().await;
    rig.way.refuses.store(2, SeqCst);
    rig.lend.send_replace(Some(joined(2, "SOFA")));
    soon("sent again", || way.sent() == [2]).await;
    assert_eq!(*rig.stand.borrow(), Stand::On);
    assert_eq!(rig.says(), []);
    // It's still joined, and nothing gets there.
    rig.way.cut.store(true, SeqCst);
    let since = tokio::time::Instant::now();
    rig.is_all_off().await;
    assert!(since.elapsed() >= Duration::from_secs(59));
    assert_eq!(rig.says(), [Say::Note(STOPPED)]);
    rig.way.cut.store(false, SeqCst);
    rig.lend.send_replace(Some(joined(3, "SOFA")));
    a_while().await;
    assert!(!rig.way.is_open());
}

#[tokio::test(start_paused = true)]
async fn it_can_be_turned_off_before_it_gets_there() {
    let mut rig = Rig::new(Voices::Everyone);
    rig.way.hangs.store(true, SeqCst);
    rig.press(None);
    rig.stands(Stand::Starting).await;
    let way = rig.way.clone();
    soon("it's opening", || way.is_open()).await;
    rig.asks.send(Ask::Off).unwrap();
    rig.is_all_off().await;
    rig.press(None);
    soon("again", || way.is_open()).await;
    rig.voice_is(Voices::Nobody);
    rig.is_all_off().await;
}

#[tokio::test(start_paused = true)]
async fn it_goes_on_with_the_one_i_choose_and_with_whats_plugged_in() {
    let mut rig = Rig::on(Voices::Everyone).await;
    let way = rig.way.clone();
    rig.press(Some("headset"));
    soon("the one I chose", || way.used() == ["desk", "headset"]).await;
    *rig.way.there.lock().unwrap() = vec!["desk"];
    soon("it was unplugged", || way.used() == ["desk", "headset", "desk"]).await;
    assert_eq!(rig.way.sent(), [1], "sent once, all along");
    assert_eq!(rig.says(), []);
    rig.way.there.lock().unwrap().clear();
    rig.is_all_off().await;
    assert_eq!(rig.says(), [Say::Bad(UNPLUGGED)]);
}

#[tokio::test(start_paused = true)]
async fn one_that_cant_be_opened_or_sent_says_why_in_one_toast() {
    let mut rig = Rig::new(Voices::Everyone);
    rig.way.blocked.store(true, SeqCst);
    rig.press(None);
    let said = rig.said.recv().await;
    assert_eq!(said, Some(Say::Bad(BLOCKED)));
    rig.is_all_off().await;
    rig.way.blocked.store(false, SeqCst);
    rig.way.there.lock().unwrap().clear();
    rig.press(None);
    assert_eq!(rig.said.recv().await, Some(Say::Bad(NONE_THERE)));
    rig.way.there.lock().unwrap().push("desk");
    rig.way.refuses.store(1, SeqCst);
    rig.press(None);
    assert_eq!(rig.said.recv().await, Some(Say::Bad(NOT_ON)));
    rig.is_all_off().await;
    assert_eq!(rig.says(), []);
}

#[tokio::test(start_paused = true)]
async fn it_waits_to_be_let_and_opens_nothing_meanwhile() {
    let mut rig = Rig::new(Voices::Everyone);
    rig.way.silenced.store(true, SeqCst);
    rig.press(None);
    rig.stands(Stand::Starting).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(rig.way.used().is_empty());
    rig.way.silenced.store(false, SeqCst);
    rig.stands(Stand::On).await;
    assert_eq!(rig.way.sent(), [1]);

    let mut rig = Rig::new(Voices::Everyone);
    rig.way.silenced.store(true, SeqCst);
    rig.press(None);
    assert_eq!(rig.said.recv().await, Some(Say::Bad(NOT_ON)), "never let");
    rig.is_all_off().await;
    assert!(rig.way.used().is_empty());
}

#[tokio::test(start_paused = true)]
async fn when_the_video_server_takes_my_voice_away_it_closes_for_good() {
    let mut rig = Rig::on(Voices::Everyone).await;
    rig.way.silenced.store(true, SeqCst);
    rig.is_all_off().await;
    assert_eq!(rig.says(), [Say::Note(NOT_LET)]);
    rig.way.silenced.store(false, SeqCst);
    a_while().await;
    assert!(!rig.way.is_open());
    assert_eq!(rig.says(), []);
}
