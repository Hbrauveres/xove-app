//! What's written in a room, from the ask to the chat, beside everything else that's followed.
use super::*;
use crate::chat::{Message, Sending};

/// In the sofa's room, with its chat open.
async fn in_the_sofa(api: &MadeUp) -> (Line, Core, tokio::task::JoinHandle<()>) {
    let line = api.will_connect();
    let (core, work) = following(api);
    picture(&line, 1, "null");
    pass(0).await;
    goes_into(api, &core, SOFA).await;
    (line, core, work)
}

async fn goes_into(api: &MadeUp, core: &Core, room: &str) {
    api.will_seat(Ok(Seat::In));
    core.enter(room.into());
    pass(0).await;
}

fn writes(line: &Line, room: &str, code: &str, mark: Option<&str>) {
    let mark = mark.map_or(String::new(), |mark| format!(r#","mark":"{mark}""#));
    let data = format!(
        r#"{{"room":"{room}","message":"{code}","code":"BIA","name":"Bia","picture":null,"text":"text of {code}","at":"2027-01-01T10:00:00Z"{mark}}}"#
    );
    say(line, "message.sent", &data);
}

fn messages(core: &Core) -> Vec<Message> {
    core.chat().borrow().messages.iter().cloned().collect()
}

fn texts(core: &Core) -> Vec<String> {
    let all = messages(core);
    all.iter().map(|one| one.text.as_str().to_owned()).collect()
}

fn last_mark(api: &MadeUp) -> String {
    api.0.lock().unwrap().said_as.last().unwrap().clone()
}

fn takes_to_say(api: &MadeUp, seconds: u64) {
    api.0.lock().unwrap().says_in = Duration::from_secs(seconds);
}

fn will_answer(api: &MadeUp, problem: Problem) {
    api.0.lock().unwrap().said.push_back(Err(problem));
}

#[tokio::test(start_paused = true)]
async fn a_message_changes_the_chat_and_nothing_else() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    let (mut now, mut chat) = (core.now(), core.chat());
    now.mark_unchanged();
    chat.mark_unchanged();
    writes(&line, SOFA, "M1", None);
    pass(0).await;
    assert!(chat.has_changed().unwrap());
    chat.mark_unchanged();
    writes(&line, GAMES, "M2", None);
    pass(0).await;
    assert!(!chat.has_changed().unwrap(), "another room's");
    assert_eq!(core.say(SOFA.into(), " oi "), Ok(()));
    pass(0).await;
    assert_eq!(texts(&core), ["text of M1", "oi"]);
    assert!(!now.has_changed().unwrap(), "Home has nothing to draw");
}

#[tokio::test(start_paused = true)]
async fn mine_shows_at_once_and_is_sent_once_by_its_answer_or_its_event() {
    for event_first in [false, true] {
        let api = MadeUp::new();
        let (line, core, _work) = in_the_sofa(&api).await;
        takes_to_say(&api, 2);
        core.say(SOFA.into(), "oi").unwrap();
        pass(0).await;
        let mine = messages(&core).remove(0);
        assert_eq!(
            (mine.sending, &*mine.from, mine.at),
            (Sending::Going, "AAAAAAAA", None)
        );
        let mark = last_mark(&api);
        assert_eq!(mark.len(), 22);
        if event_first {
            writes(&line, SOFA, "M1", Some(&mark));
            pass(0).await;
            assert_eq!(messages(&core)[0].sending, Sending::Sent);
        }
        pass(2).await;
        if !event_first {
            assert_eq!(messages(&core)[0].sending, Sending::Sent);
            writes(&line, SOFA, "M1", Some(&mark));
            pass(0).await;
        }
        let all = messages(&core);
        assert_eq!((all.len(), all[0].number), (1, mine.number));
    }
}

#[tokio::test(start_paused = true)]
async fn what_cant_be_sent_is_said_before_anything_is_asked() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    assert_eq!(core.say(SOFA.into(), " \n "), Err(rules::CHAT_EMPTY));
    assert_eq!(core.say(SOFA.into(), &"a".repeat(501)), Err(rules::MESSAGE_LONG));
    assert_eq!(core.say(GAMES.into(), "oi"), Err(chat::NOT_IN_IT));
    pass(1).await;
    assert!(api.asked("say").is_empty() && messages(&core).is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_that_failed_goes_again_with_the_same_mark() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    will_answer(&api, Problem::TooMany(Some(Duration::from_secs(4))));
    core.say(SOFA.into(), "oi").unwrap();
    pass(0).await;
    let Sending::Failed {
        again: Some(again), ..
    } = messages(&core)[0].sending
    else {
        panic!("it says when again");
    };
    assert!(again > Instant::now() + Duration::from_secs(3));
    pass(10).await;
    assert_eq!(api.asked("say").len(), 1, "only when asked to");
    core.say_again(messages(&core)[0].number);
    pass(0).await;
    assert_eq!(messages(&core)[0].sending, Sending::Sent);
    let marks = api.0.lock().unwrap().said_as.clone();
    assert!(marks.len() == 2 && marks[0] == marks[1]);
}

#[tokio::test(start_paused = true)]
async fn they_go_one_at_a_time_and_going_out_isnt_held_by_them() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    takes_to_say(&api, 5);
    for text in ["one", "two", "three"] {
        core.say(SOFA.into(), text).unwrap();
    }
    pass(0).await;
    assert_eq!(
        (texts(&core).len(), api.asked("say")),
        (3, vec!["say SOFA one".into()])
    );
    pass(5).await;
    assert_eq!(api.asked("say"), ["say SOFA one", "say SOFA two"]);
    core.go_out(SOFA.into());
    pass(0).await;
    assert_eq!(api.asked("exit").len(), 1);
    assert!(messages(&core).is_empty());
    pass(20).await;
    assert_eq!(api.asked("say").len(), 2, "I'm not there to say the third");
}

#[tokio::test(start_paused = true)]
async fn each_room_begins_with_nothing_and_one_that_says_no_changes_nothing() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "M1", None);
    pass(0).await;
    api.will_seat(Err(Problem::Refused("Full".into())));
    core.enter(GAMES.into());
    pass(0).await;
    assert_eq!(texts(&core), ["text of M1"], "I never left");
    goes_into(&api, &core, GAMES).await;
    let chat = core.chat().borrow().clone();
    assert_eq!((chat.room.as_deref(), chat.messages.len()), (Some(GAMES), 0));
    writes(&line, GAMES, "M2", None);
    pass(0).await;
    assert_eq!(texts(&core), ["text of M2"]);
    core.sign_out();
    pass(1).await;
    let chat = core.chat().borrow().clone();
    assert_eq!((chat.room, chat.messages.len()), (None, 0));
}

#[tokio::test(start_paused = true)]
async fn a_cut_loses_what_was_said_meanwhile_and_shows_nothing_twice() {
    let api = MadeUp::new();
    let (line, core, _work) = in_the_sofa(&api).await;
    writes(&line, SOFA, "M0", None);
    pass(0).await;
    takes_to_say(&api, 3);
    will_answer(&api, Problem::NotReached);
    core.say(SOFA.into(), "got there").unwrap();
    pass(0).await;
    let first = last_mark(&api);
    drop(line);
    let back = api.will_connect();
    core.say(SOFA.into(), "written in the cut").unwrap();
    pass(0).await;
    assert_eq!(texts(&core).len(), 3, "it shows, connected or not");
    pass(1).await;
    picture(&back, 1, IN);
    // As it can come after a cut: what was said right then, and mine, which got no answer.
    writes(&back, SOFA, "M1", Some(&first));
    writes(&back, SOFA, "M5", None);
    pass(10).await;
    assert_eq!(
        texts(&core),
        ["text of M0", "got there", "written in the cut", "text of M5"]
    );
    assert!(messages(&core).iter().all(|one| one.sending == Sending::Sent));
}

#[tokio::test(start_paused = true)]
async fn a_session_the_api_no_longer_takes_ends_here_too() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    will_answer(&api, Problem::SignedOut);
    core.say(SOFA.into(), "oi").unwrap();
    pass(1).await;
    assert_eq!(known(&core), Now::signed_out(true));
    assert!(messages(&core).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_late_no_says_nothing_about_who_signed_in_since() {
    let api = MadeUp::new();
    let (_line, core, _work) = in_the_sofa(&api).await;
    takes_to_say(&api, 5);
    will_answer(&api, Problem::SignedOut);
    core.say(SOFA.into(), "oi").unwrap();
    pass(0).await;
    core.sign_out();
    pass(1).await;
    api.has_session("second");
    let line = api.will_connect();
    core.signed_in().await;
    picture(&line, 1, "null");
    pass(10).await;
    assert_eq!(link(&core), Link::Live);
}

#[tokio::test(start_paused = true)]
async fn it_ends_with_the_last_one_interested() {
    let api = MadeUp::new();
    let (_line, core, work) = in_the_sofa(&api).await;
    takes_to_say(&api, 60);
    core.say(SOFA.into(), "oi").unwrap();
    pass(0).await;
    drop(core);
    pass(0).await;
    assert!(work.is_finished());
}
