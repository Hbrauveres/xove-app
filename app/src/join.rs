//! Joins asking to be a member, which the core does, to its screen.
use crate::{AppWindow, Joining};
use slint::{ComponentHandle, Global, SharedString};
use tokio::runtime::Handle;
use xove_core::{
    api::{Api, Problem},
    live::Core,
    rules,
};

pub const NOT_SENT: &str = "Couldn't send your request. Try again.";

/// What someone else wrote isn't the next person's.
pub fn for_whom(window: &AppWindow, email: &str) {
    let joining = Joining::get(window);
    if !email.is_empty() && joining.get_whose() != email {
        joining.set_whose(email.into());
        joining.set_message(SharedString::default());
        joining.set_invite(joining.get_sent());
        joining.set_sent(SharedString::default());
        joining.set_failed(SharedString::default());
        joining.set_sending(false);
    }
}

/// A code from a link goes in their request, whether this screen is theirs already or not yet.
pub fn invited(window: &AppWindow, code: &str) {
    let joining = Joining::get(window);
    let email = window.get_email();
    if !email.is_empty() && joining.get_whose() == email {
        joining.set_invite(code.into());
    } else {
        joining.set_sent(code.into());
    }
}

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let joining = Joining::get(window);
    joining.on_wrong(|message| said(rules::message(&message)));
    let (shown, work, api, core) = (window.as_weak(), work.clone(), api.clone(), core.clone());
    joining.on_send(move |message, invite| {
        let Some(window) = shown.upgrade() else { return };
        let joining = Joining::get(&window);
        joining.set_failed(SharedString::default());
        joining.set_sending(true);
        let whose = joining.get_whose();
        let (shown, api, core) = (shown.clone(), api.clone(), core.clone());
        work.spawn(async move {
            let answer = api.ask_to_join(&message, &invite).await;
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
                    Err(problem) => joining.set_failed(words(problem, NOT_SENT).into()),
                }
            });
        });
    });
}

/// Why something wasn't done: the API's own words when it said no.
pub fn words(problem: Problem, not_reached: &str) -> String {
    match problem {
        Problem::Refused(why) if !why.is_empty() => why,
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
