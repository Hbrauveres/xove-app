//! For how long I talked: what's counted, when it's said, and that nothing else waits for it.
use super::{
    writes::{goes_into, in_the_sofa},
    *,
};

/// Who speaks, as the video server says, and the room that gets my microphone. Neither is a real one.
struct Mine {
    speaking: watch::Sender<HashSet<Code>>,
    heard_in: watch::Sender<Option<Code>>,
}

impl Mine {
    fn of(core: &Core) -> Self {
        let (speaking, speaks) = watch::channel(HashSet::new());
        let (heard_in, hears) = watch::channel(Some(SOFA.to_owned()));
        tokio::spawn(core.counts_my_talk(speaks, hears));
        Self { speaking, heard_in }
    }

    async fn talks(&self, seconds: u64) {
        self.speaks(&["BIA", "AAAAAAAA"]);
        pass(seconds).await;
        self.speaks(&["BIA"]);
        pass(0).await;
    }

    fn speaks(&self, who: &[&str]) {
        self.speaking
            .send_replace(who.iter().map(|code| (*code).to_owned()).collect());
    }

    fn heard_in(&self, room: Option<&str>) {
        self.heard_in.send_replace(room.map(str::to_owned));
    }
}

/// The API goes on saying that it's there.
fn goes_on(line: Line) {
    tokio::spawn(async move {
        while line.send(Ok(Bytes::from_static(b": here\n\n"))).is_ok() {
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
    });
}

fn said(api: &MadeUp) -> Vec<(u64, String)> {
    let s = api.0.lock().unwrap();
    let all = s.asked.iter().filter(|(_, what)| what.starts_with("talked"));
    all.cloned().collect()
}

fn at(all: &[(u64, &str)]) -> Vec<(u64, String)> {
    all.iter().map(|(at, what)| (*at, (*what).to_owned())).collect()
}

#[tokio::test(start_paused = true)]
async fn its_said_once_a_minute_and_only_if_i_talked() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    goes_on(line);
    let mine = Mine::of(&core);
    pass(5).await;
    mine.talks(20).await;
    pass(5).await;
    mine.talks(21).await;
    pass(200).await;
    assert_eq!(
        said(&api),
        at(&[(60, "talked SOFA 41")]),
        "nobody else's, and no zeros"
    );
    // Across a minute each part is said once.
    pass(29).await;
    mine.talks(30).await;
    pass(60).await;
    let parts = said(&api)[1..].to_vec();
    let seconds = |(_, what): &(u64, String)| what.rsplit(' ').next().unwrap().parse::<u64>().unwrap();
    assert_eq!(parts.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [300, 360]);
    assert_eq!(parts.iter().map(seconds).sum::<u64>(), 30);
}

#[tokio::test(start_paused = true)]
async fn only_what_a_room_hears_counts() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    goes_on(line);
    let mine = Mine::of(&core);
    mine.heard_in(None);
    mine.talks(10).await;
    // Who spoke when the connection was cut still shows as speaking, as nothing says otherwise.
    mine.heard_in(Some(SOFA));
    mine.speaks(&["AAAAAAAA"]);
    pass(7).await;
    mine.heard_in(None);
    pass(70).await;
    assert_eq!(said(&api), at(&[(60, "talked SOFA 7")]));
}

#[tokio::test(start_paused = true)]
async fn going_out_says_the_rest_first() {
    for (leaves, after) in [("out", "exit SOFA"), ("to another", "enter GAMES -")] {
        let api = MadeUp::new();
        let (line, core, _work) = in_the_sofa(&api).await;
        goes_on(line);
        let mine = Mine::of(&core);
        mine.talks(12).await;
        match leaves {
            "out" => core.go_out(SOFA.into()),
            _ => goes_into(&api, &core, GAMES).await,
        }
        mine.heard_in(None);
        pass(5).await;
        let all = api.asked("");
        assert_eq!(all[all.len() - 2..], ["talked SOFA 12", after], "{leaves}");
    }
}

#[tokio::test(start_paused = true)]
async fn going_out_never_waits_long_for_it() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    goes_on(line);
    let mine = Mine::of(&core);
    api.0.lock().unwrap().talks_in = Duration::from_secs(10);
    mine.talks(12).await;
    core.go_out(SOFA.into());
    pass(0).await;
    assert_eq!(known(&core).wants, None, "it shows at once");
    pass(1).await;
    assert_eq!(api.asked("exit"), ["exit SOFA"]);
    pass(100).await;
    assert_eq!(said(&api).len(), 1, "and it's tried once");
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_never_came_is_made_up_for_and_a_no_isnt() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    goes_on(line);
    let mine = Mine::of(&core);
    // An API from before this says that there's no such thing.
    let no = Problem::Refused("No static resource.".into());
    api.0.lock().unwrap().talks = [Err(Problem::NotReached), Ok(()), Err(no)].into();
    mine.talks(10).await;
    pass(60).await;
    mine.talks(5).await;
    pass(60).await;
    mine.talks(3).await;
    pass(120).await;
    let all = [
        (60, "talked SOFA 10"),
        (120, "talked SOFA 15"),
        (180, "talked SOFA 3"),
    ];
    assert_eq!(said(&api), at(&all));
    let now = known(&core);
    assert_eq!(
        (now.seat, now.link, now.seat_problem),
        (Seat::In, Link::Live, None)
    );
}

#[tokio::test(start_paused = true)]
async fn signing_out_says_it_first() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    goes_on(line);
    let mine = Mine::of(&core);
    mine.talks(12).await;
    core.sign_out();
    core.settled().await;
    let all = api.asked("");
    assert_eq!(all[all.len() - 3..], ["talked SOFA 12", "exit SOFA", "sign out"]);
}

#[tokio::test(start_paused = true)]
async fn what_one_person_talked_is_never_said_as_the_next() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    goes_on(line);
    let mine = Mine::of(&core);
    mine.talks(12).await;
    core.session_ended();
    pass(1).await;
    assert_eq!(known(&core).link, Link::SignedOut);
    api.has_session("second");
    let _line = api.will_connect();
    core.signed_in().await;
    assert_eq!(core.talk().take(), None);
}
