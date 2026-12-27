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

pub fn connect(window: &AppWindow, work: &Handle, api: &Api, core: &Core) {
    let joining = Joining::get(window);
    joining.on_wrong(|message| said(rules::message(&message)));
    let (shown, work, api, core) = (window.as_weak(), work.clone(), api.clone(), core.clone());
    joining.on_send(move |message| {
        let Some(window) = shown.upgrade() else { return };
        let joining = Joining::get(&window);
        joining.set_failed(SharedString::default());
        joining.set_sending(true);
        let (shown, api, core) = (shown.clone(), api.clone(), core.clone());
        work.spawn(async move {
            let answer = api.ask_to_join(&message).await;
            match &answer {
                Ok(()) => core.asked_to_join(),
                Err(Problem::SignedOut) => core.session_ended(),
                Err(_) => {}
            }
            let _ = shown.upgrade_in_event_loop(move |window| {
                let joining = Joining::get(&window);
                joining.set_sending(false);
                match answer {
                    Ok(()) => joining.set_message(SharedString::default()),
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
