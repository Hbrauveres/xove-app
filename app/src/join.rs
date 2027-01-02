//! Joins asking to be a member, which the core does, to its screen.
use crate::{AppWindow, Joining};
use slint::{ComponentHandle, Global, SharedString};
use std::time::Duration;
use tokio::runtime::Handle;
use xove_core::{
    api::{Api, BANNED, Problem},
    live::{Core, Server},
    now::Access,
    rules,
};

pub const NOT_SENT: &str = "Couldn't send your request. Try again.";

/// What someone else wrote isn't the next person's.
pub fn for_whom(window: &AppWindow, email: &str) {
    let joining = Joining::get(window);
    if !email.is_empty() && joining.get_whose() != email {
        joining.set_whose(email.into());
        joining.set_message(SharedString::default());
        joining.set_invite(SharedString::default());
        joining.set_failed(SharedString::default());
        joining.set_invite_failed(SharedString::default());
        joining.set_sending(false);
    }
}

/// A code from a link goes in the request of whoever is signed in, whose screen this may not be yet.
pub fn invited(window: &AppWindow, email: &str, code: &str) {
    for_whom(window, email);
    Joining::get(window).set_invite(code.into());
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let joining = Joining::get(window);
    joining.on_wrong(|message| said(rules::message(&message)));
    let (shown, work, api, core) = (window.as_weak(), work.clone(), api.clone(), core.clone());
    joining.on_send(move |message, invite| {
        let Some(window) = shown.upgrade() else { return };
        let joining = Joining::get(&window);
        joining.set_failed(SharedString::default());
        joining.set_invite_failed(SharedString::default());
        joining.set_sending(true);
        let whose = joining.get_whose();
        let (shown, api, core) = (shown.clone(), api.clone(), core.clone());
        work.spawn(async move {
            let mut answer = api.ask_to_join(&message, &invite).await;
            let mut invited = !invite.is_empty();
            if matches!(answer, Err(Problem::Refused(_))) {
                // Where I stand says it better: an earlier try may have got there, or another Xovê of mine.
                match api.me().await.map(|me| me.access) {
                    Ok(Access::Pending) => answer = Ok(()),
                    Ok(Access::Member) => invited = false,
                    _ => {}
                }
            }
            match &answer {
                Ok(()) => core.asked_to_join(),
                Err(Problem::SignedOut) => core.session_ended(),
                Err(_) => {}
            }
            let _ = shown.upgrade_in_event_loop(move |window| {
                let joining = Joining::get(&window);
                if joining.get_whose() != whose {
                    return;
                }
                joining.set_sending(false);
                match answer {
                    Ok(()) => {
                        joining.set_message(SharedString::default());
                        joining.set_invite(SharedString::default());
                    }
                    Err(problem) => refused(&joining, problem, invited),
                }
            });
        });
    });
}

/// Under what caused it. The message was checked while it was written, so with an invite a no is about that.
fn refused(joining: &Joining, problem: Problem, invited: bool) {
    let about_the_invite = invited && matches!(problem, Problem::Refused(_));
    let why = words(problem, NOT_SENT).into();
    if about_the_invite {
        joining.set_invite_failed(why);
    } else {
        joining.set_failed(why);
    }
}

/// The API was reached, and said to wait, but not for how long.
pub const TOO_MANY: &str = "Too many tries. Try again in a minute.";

/// Never less than the wait: whoever comes back then is let in.
pub fn too_many(wait: Option<Duration>) -> String {
    let Some(wait) = wait else {
        return TOO_MANY.into();
    };
    let seconds = wait.as_secs().max(1);
    let (many, of) = match (seconds, seconds.div_ceil(60)) {
        (..60, _) => (seconds, "second"),
        (_, minutes @ ..60) => (minutes, "minute"),
        _ => (seconds.div_ceil(3600), "hour"),
    };
    let s = if many == 1 { "" } else { "s" };
    format!("Too many tries. Try again in {many} {of}{s}.")
}

/// Why something wasn't done: the API's own words when it said no.
pub fn words(problem: Problem, not_reached: &str) -> String {
    match problem {
        Problem::TooMany(wait) => too_many(wait),
        Problem::Refused(why) if !why.is_empty() => why,
        Problem::Banned(_) => BANNED.into(),
        _ => not_reached.into(),
    }
}

pub fn said(problem: Option<&'static str>) -> SharedString {
    problem.unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_said_as_long_as_it_is() {
        let says = |seconds| words(Problem::TooMany(Some(Duration::from_secs(seconds))), NOT_SENT);
        for (seconds, wait) in [
            (0, "1 second"),
            (40, "40 seconds"),
            (60, "1 minute"),
            (61, "2 minutes"),
            (300, "5 minutes"),
            (3590, "1 hour"),
            (3601, "2 hours"),
        ] {
            assert_eq!(says(seconds), format!("Too many tries. Try again in {wait}."));
        }
        assert_eq!(words(Problem::TooMany(None), NOT_SENT), TOO_MANY);
    }

    #[test]
    fn why_an_invite_wasnt_taken_is_said_under_it() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        let joining = Joining::get(&window);
        let said = || {
            (
                joining.get_failed().to_string(),
                joining.get_invite_failed().to_string(),
            )
        };
        refused(&joining, Problem::Refused("This invite was used.".into()), true);
        assert_eq!(said(), (String::new(), "This invite was used.".into()));
        joining.set_invite_failed("".into());
        refused(&joining, Problem::Refused("Not now.".into()), false);
        assert_eq!(said(), ("Not now.".into(), String::new()));
        refused(&joining, Problem::NotReached, true);
        assert_eq!(said(), (NOT_SENT.into(), String::new()), "nobody read the invite");
    }

    #[test]
    fn what_one_person_wrote_isnt_the_next_ones() {
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        let joining = Joining::get(&window);
        for_whom(&window, "ana@example.com");
        joining.set_message("from Hugo".into());
        joining.set_failed(NOT_SENT.into());
        // Signed out for a moment, and the same person again.
        for email in ["", "ana@example.com"] {
            for_whom(&window, email);
            assert_eq!(joining.get_message(), "from Hugo");
        }
        for_whom(&window, "hugo@example.com");
        assert_eq!(
            (joining.get_message(), joining.get_failed()),
            ("".into(), "".into())
        );
    }
}
