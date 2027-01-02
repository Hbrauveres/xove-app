//! Who is writing: what's told of me, and what's known of the others.
use super::{
    writes::{goes_into, in_the_sofa},
    *,
};

fn typing(line: &Line, room: &str, person: &str, on: bool) {
    let data = format!(r#"{{"room":"{room}","code":"{person}","name":"{person}","on":{on}}}"#);
    say(line, "person.typing", &data);
}

fn who(core: &Core) -> Vec<String> {
    let chat = core.chat();
    let chat = chat.borrow();
    chat.typing().map(|who| who.name.clone()).collect()
}

/// What was asked about it, and how many seconds after the first.
fn told(api: &MadeUp) -> Vec<(u64, bool)> {
    let s = api.0.lock().unwrap();
    let mut all = s
        .asked
        .iter()
        .filter(|(_, what)| what.starts_with("typing"))
        .peekable();
    let first = all.peek().map_or(0, |(at, _)| *at);
    all.map(|(at, what)| (at - first, what.ends_with("true")))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn i_write_i_go_on_and_i_stop() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    core.typed(false);
    pass(6).await;
    assert!(told(&api).is_empty(), "the box was empty all along");
    // A letter each second, for ten.
    for _ in 0..10 {
        core.typed(true);
        pass(1).await;
    }
    pass(10).await;
    let (on, off) = (true, false);
    assert_eq!(told(&api), [(0, on), (4, on), (8, on), (12, on), (14, off)]);
    assert!(api.asked("typing").iter().all(|what| what.contains(SOFA)));
}

#[tokio::test(start_paused = true)]
async fn emptied_it_says_so_once_and_sent_it_says_nothing() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    core.typed(true);
    pass(1).await;
    core.typed(false);
    core.typed(false);
    pass(20).await;
    assert_eq!(told(&api), [(0, true), (1, false)]);
    core.typed(true);
    pass(1).await;
    core.say(SOFA.into(), "oi", None).unwrap();
    core.typed(false);
    pass(20).await;
    let all: Vec<_> = told(&api).iter().map(|(_, on)| *on).collect();
    assert_eq!(all, [true, false, true]);
}

#[tokio::test(start_paused = true)]
async fn a_no_is_for_nobody_and_it_waits_for_the_next_time() {
    for no in [
        Problem::TooMany(Some(Duration::from_secs(3))),
        Problem::Refused("You're timed out.".into()),
        Problem::NotReached,
    ] {
        let api = MadeUp::new();
        let (_line, core, _work) = in_the_sofa(&api).await;
        let mut chat = core.chat();
        chat.mark_unchanged();
        api.0.lock().unwrap().types.push_back(Err(no));
        for _ in 0..5 {
            core.typed(true);
            pass(1).await;
        }
        assert_eq!(told(&api), [(0, true), (4, true)]);
        assert!(!chat.has_changed().unwrap());
    }
}

#[tokio::test(start_paused = true)]
async fn an_api_without_it_is_asked_once_in_each_connection() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    api.0.lock().unwrap().types.push_back(Ok(false));
    for _ in 0..3 {
        core.typed(true);
        pass(6).await;
    }
    assert_eq!(told(&api), [(0, true)]);
    let again = api.will_connect();
    drop(line);
    pass(5).await;
    picture(&again, 1, IN);
    pass(0).await;
    core.typed(true);
    pass(1).await;
    assert_eq!(told(&api).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn they_go_when_they_stop_in_every_way() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    typing(&line, GAMES, "NINA", true);
    pass(0).await;
    assert!(who(&core).is_empty(), "another room's");
    for person in ["NINA", "GIL", "BIA", "LEO"] {
        typing(&line, SOFA, person, true);
    }
    pass(0).await;
    assert_eq!(who(&core), ["NINA", "GIL", "BIA", "LEO"]);
    typing(&line, SOFA, "NINA", false);
    writes::writes(&line, SOFA, "B1", None);
    say(
        &line,
        "person.left",
        &format!(r#"{{"room":"{SOFA}","code":"LEO"}}"#),
    );
    pass(0).await;
    assert_eq!(who(&core), ["GIL"]);
    // Said again, it lasts again, and nothing is drawn for it.
    pass(4).await;
    let mut chat = core.chat();
    chat.mark_unchanged();
    typing(&line, SOFA, "GIL", true);
    pass(6).await;
    assert!(!chat.has_changed().unwrap());
    assert_eq!(who(&core), ["GIL"]);
    pass(1).await;
    assert!(chat.has_changed().unwrap() && who(&core).is_empty());
}

#[tokio::test(start_paused = true)]
async fn another_room_begins_with_nobody_and_hears_of_me_anew() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    typing(&line, SOFA, "NINA", true);
    core.typed(true);
    pass(1).await;
    assert_eq!(who(&core), ["NINA"]);
    goes_into(&api, &core, GAMES).await;
    assert!(who(&core).is_empty());
    pass(8).await;
    assert_eq!(told(&api), [(0, true)], "leaving it says so");
    core.typed(true);
    pass(0).await;
    assert!(api.asked("typing").last().unwrap().contains(GAMES));
}
