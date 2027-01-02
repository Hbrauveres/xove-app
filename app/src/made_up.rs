//! For the tests: an API on this PC that answers what each test says, and writes down what it was asked.
use std::{
    cell::Cell,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    rc::Rc,
    sync::{Arc, Mutex, mpsc::Receiver},
    thread,
    time::Duration,
};
use xove_core::{addresses::Addresses, api::Api};

pub struct Asked {
    /// Such as "PUT /api/me/banner".
    pub what: String,
    pub body: String,
}

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            body: body.into(),
        }
    }

    pub fn no(status: u16) -> Self {
        Self {
            status,
            body: Vec::new(),
        }
    }
}

/// An answer that ends in this stays open until the caller goes, as the API's events do. To them it's only a comment.
pub const STAYS: &str = ": stays\n\n";

/// `answer` hears each call by its method and path. What was changed is written down in order.
pub fn api(answer: impl Fn(&str) -> Answer + Send + Sync + 'static) -> (Api, Arc<Mutex<Vec<Asked>>>) {
    serves(answer, None)
}

/// Its events are said one at a time, as they come here. Only to the first who asks for them.
pub fn api_that_says(
    answer: impl Fn(&str) -> Answer + Send + Sync + 'static,
    events: Receiver<String>,
) -> (Api, Arc<Mutex<Vec<Asked>>>) {
    serves(answer, Some(events))
}

/// What's left to say.
type Events = Arc<Mutex<Option<Receiver<String>>>>;

fn serves(
    answer: impl Fn(&str) -> Answer + Send + Sync + 'static,
    events: Option<Receiver<String>>,
) -> (Api, Arc<Mutex<Vec<Asked>>>) {
    let events = Events::new(Mutex::new(events));
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", door.local_addr().unwrap());
    let (changes, answer) = (Arc::new(Mutex::new(Vec::new())), Arc::new(answer));
    let noted = changes.clone();
    thread::spawn(move || {
        for caller in door.incoming().flatten() {
            let (answer, noted, events) = (answer.clone(), noted.clone(), events.clone());
            thread::spawn(move || serve(caller, &*answer, &noted, &events));
        }
    });
    let settings = |name: &str| (name == "XOVE_API_URL").then(|| address.clone());
    let api = Api::new(&Addresses::from_settings(settings).unwrap()).unwrap();
    assert!(api.use_session("made-up"));
    (api, changes)
}

fn serve(
    mut caller: TcpStream,
    answer: &dyn Fn(&str) -> Answer,
    noted: &Mutex<Vec<Asked>>,
    events: &Events,
) -> Option<()> {
    let (mut whole, mut part) = (Vec::new(), [0; 65536]);
    let (head, size) = loop {
        let n = caller.read(&mut part).ok().filter(|n| *n > 0)?;
        whole.extend(&part[..n]);
        if let Some(end) = whole.windows(4).position(|four| four == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&whole[..end]).to_lowercase();
            let size = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "));
            break (end + 4, size.map_or(0, |size| size.trim().parse().unwrap()));
        }
    };
    while whole.len() < head + size {
        let n = caller.read(&mut part).ok().filter(|n| *n > 0)?;
        whole.extend(&part[..n]);
    }
    let first = String::from_utf8_lossy(&whole[..head]).into_owned();
    let what = first.split(" HTTP").next()?.to_owned();
    let later = what
        .starts_with("GET /api/events")
        .then(|| events.lock().unwrap().take())
        .flatten();
    let Answer { status, body } = answer(&what);
    if !what.starts_with("GET") {
        let body = String::from_utf8_lossy(&whole[head..]).into_owned();
        noted.lock().unwrap().push(Asked { what, body });
    }
    let stays = body.ends_with(STAYS.as_bytes());
    let size = if stays || later.is_some() {
        String::new()
    } else {
        format!("Content-Length: {}\r\n", body.len())
    };
    write!(caller, "HTTP/1.1 {status} -\r\n{size}Connection: close\r\n\r\n").ok()?;
    caller.write_all(&body).ok()?;
    for said in later.into_iter().flatten() {
        caller.write_all(said.as_bytes()).ok()?;
    }
    // Nothing more is said on it: this ends when the caller goes.
    while stays && caller.read(&mut part).ok()? > 0 {}
    Some(())
}

/// Waits, with the window alive. When it never comes, it says who waited.
#[track_caller]
pub fn until(what: &str, is_so: impl Fn() -> bool) -> impl Future<Output = ()> {
    let asked_by = std::panic::Location::caller();
    async move {
        for _ in 0..500 {
            if is_so() {
                return;
            }
            let (tell, told) = tokio::sync::oneshot::channel();
            slint::Timer::single_shot(Duration::from_millis(10), move || {
                let _ = tell.send(());
            });
            let _ = told.await;
        }
        panic!("never: {what}, at {asked_by}");
    }
}

/// Long enough for what shouldn't happen to happen.
pub async fn pause() {
    let began = std::time::Instant::now();
    until("a moment", || began.elapsed() > Duration::from_millis(60)).await;
}

/// Runs a whole test with the window alive.
pub fn run(test: impl Future<Output = ()> + 'static) {
    // A failure would otherwise leave the loop running.
    let done = Rc::new(Cell::new(false));
    let said = done.clone();
    slint::spawn_local(async move {
        test.await;
        said.set(true);
        let _ = slint::quit_event_loop();
    })
    .unwrap();
    // Only for this one: it goes when the test ends.
    let late = slint::Timer::default();
    late.start(slint::TimerMode::SingleShot, Duration::from_secs(20), || {
        let _ = slint::quit_event_loop();
    });
    slint::run_event_loop_until_quit().unwrap();
    assert!(done.get());
}

/// Whatever waits for the API's answers needs the window alive, and a program can start that only once. So each runs in a
/// program of its own, beside the others.
macro_rules! with_the_window_alive {
    ($($name:ident in $($part:ident)::+;)+) => {
        $(
            #[test]
            fn $name() {
                crate::e2e_rooms::alone_in("made_up", stringify!($name), crate::$($part)::+::$name);
            }
        )+
    };
}

with_the_window_alive! {
    my_banner_and_my_picture_are_changed_saved_and_removed in tests;
    a_room_is_made_changed_and_handed_over in room_settings::tests;
    a_code_shows_its_room_and_an_answer_is_heard in gate::tests;
    a_late_answer_changes_nothing_that_is_not_its_own in gate::tests;
    a_link_shows_its_room_and_waits_for_a_press in gate::tests;
    whoever_asks_is_answered_from_home in gate::tests;
    people_are_invited_and_answered in gate::tests;
    no_door_from_outside_starts_a_share in sharing::doors;
    who_can_be_heard_is_asked_only_while_the_page_is_open in sharing::e2e_sound;
    closing_the_window_leaves_or_stays_and_windows_says_it in tray::tests;
    the_menu_has_what_can_be_done_now_and_does_it in tray::tests;
    exit_ends_xove_and_asks_first_about_what_isnt_saved in tray::tests;
    the_icon_follows_what_happens in tray::tests;
    days_without_the_window_ask_who_it_is in tray::tests;
    what_happens_out_of_sight_is_said_and_a_press_goes_there in tray::notify::tests;
    no_press_gets_past_a_screen_that_stops_xove in tray::notify::tests;
    a_seat_and_a_request_are_answered_without_xove in tray::notify::tests;
    nothing_is_said_in_sight_or_of_what_is_off in tray::notify::tests;
    both_windows_say_the_same_and_ask_the_same_desks in sharing::e2e_over;
    what_happened_is_read_while_home_shows_and_again_after_a_change in earlier::tests;
    older_ones_come_when_its_scrolled in earlier::tests;
    an_api_without_it_leaves_home_without_it in earlier::tests;
    what_cannot_be_undone_asks_first_and_a_no_is_always_said in room_settings::tests;
    all_of_it_goes_to_the_api_and_back in room::chat::tests;
    it_opens_with_whats_known_and_the_rest_comes in profile_page::tests;
    someone_who_left_is_said_to_be_gone_also_while_their_page_is_read in profile_page::tests;
    what_cant_be_read_is_said_apart_and_tried_again in profile_page::tests;
    an_older_api_has_no_rooms_and_no_comments_and_the_page_is_there in profile_page::tests;
    a_comment_is_written_answered_and_deleted in profile_page::tests;
    turned_off_while_i_write_my_words_stay_and_it_says_so in profile_page::tests;
    my_comments_are_turned_off_and_on in profile_page::tests;
    many_comments_come_as_they_are_read in profile_page::tests;
    only_what_i_changed_is_saved_at_once_and_then_its_everywhere in profile_page::tests;
    a_new_name_too_soon_says_when_the_next_can_be in profile_page::tests;
    a_previous_name_is_hidden_right_away in profile_page::tests;
    my_banner_is_changed_on_the_page_and_saved_with_the_rest in profile_page::tests;
    leaving_with_changes_asks_and_back_is_cancel_meanwhile in profile_page::tests;
    back_and_forward_go_over_people_rooms_and_home in profile_page::tests;
    live_is_only_from_my_rooms_and_goes_there in profile_page::tests;
    the_keyboard_comes_to_everything_on_a_page in profile_page::tests;
    the_name_never_touches_the_top_of_the_banner in profile_page::tests;
    what_they_did_is_between_the_accounts_and_the_comments in profile_page::tests;
    with_nothing_to_show_the_page_is_as_it_was_and_says_nothing in profile_page::tests;
    lives_card_has_the_streams_colours_and_since_when_from_outside in profile_page::tests;
    an_admin_acts_on_a_whole_room_and_a_no_is_said in admin::tests;
    home_asks_for_its_pictures_only_while_its_seen in stills::tests;
    what_i_may_do_goes_by_both_roles in moderate::tests;
    what_is_left_counts_down_by_itself in moderate::tests;
    a_time_out_and_a_ban_say_what_was_chosen in moderate::tests;
    a_refusal_is_said_and_all_of_it_is_read_again in moderate::tests;
    a_dialog_i_may_no_longer_use_closes in moderate::tests;
    what_they_send_is_ended_from_their_menu_when_there_is_any in moderate::tests;
    one_of_xoves_admins_only_stops_and_disconnects in moderate::tests;
    several_are_only_those_who_show_as_chosen in moderate::tests;
    the_page_ends_what_my_role_allows in moderate::tests;
    the_members_of_another_room_are_moderated_in_that_one in moderate::tests;
    what_was_done_to_me_is_said_where_i_am in gate::tests;
    a_restricted_room_lets_nobody_in_and_never_says_why in gate::tests;
    what_an_admin_did_to_a_room_is_said_and_never_twice in gate::tests;
    bans_from_while_xove_was_closed_are_said_one_at_a_time_and_once in gate::tests;
}
