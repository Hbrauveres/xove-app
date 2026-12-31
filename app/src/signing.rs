//! Joins signing in, which the core does, to the window, the browser, the links and the saved session.
use crate::{
    AppWindow, Gate, ToastCard, ToastKind, Toasts, browser, link, person, profile::Form, saved, window,
};
use slint::{ComponentHandle, Global, ModelRc, VecModel, Weak};
use std::{path::PathBuf, rc::Rc};
use tokio::{
    runtime::Runtime,
    sync::{mpsc::UnboundedReceiver, watch},
};
use xove_core::{
    api::Api,
    live::Core,
    now::{Link, Me, Now},
    sign_in::{Desk, Do, Failed},
};
use xove_design::ToastLine;

/// What makes this Xovê different from one of another API.
pub struct Mine {
    pub name: String,
    /// The name of its links.
    pub scheme: &'static str,
    /// Where its session is kept. None for one that's only borrowed.
    pub session: Option<PathBuf>,
    /// The link it was opened by, when Xovê was closed.
    pub link: Option<String>,
}

#[allow(clippy::too_many_arguments, reason = "each is one thing it joins")]
/// What it gives back says who the screen that asks "Is this you?" is ready for.
pub fn connect(
    window: &AppWindow,
    work: &Runtime,
    api: &Api,
    core: &Core,
    desk: &Desk,
    to_do: UnboundedReceiver<Do>,
    mine: Mine,
    form: Form,
    toasts: ToastLine,
) -> watch::Receiver<Option<Me>> {
    let asks = desk.clone();
    window.on_sign_in(move || asks.start());
    let asks = desk.clone();
    window.on_another_account(move || asks.another());
    let asks = desk.clone();
    window.on_cancel_sign_in(move || asks.cancel());
    let asks = core.clone();
    window.on_its_me(move || asks.its_me());
    let asks = core.clone();
    window.on_sign_out(move || asks.sign_out());

    let (made, ready) = watch::channel(None);
    work.spawn(person::follow(
        core.now(),
        api.clone(),
        window.as_weak(),
        made,
        form,
    ));
    if let Some(file) = mine.session {
        window.set_been_here(saved::been_here(&file));
        let shown = window.as_weak();
        let kept = move || {
            let _ = shown.upgrade_in_event_loop(|window| window.set_been_here(true));
        };
        work.spawn(saved::follow(core.now(), api.clone(), file, kept));
    }
    if let Some(link) = mine.link {
        desk.link(link);
    }
    let given = desk.clone();
    work.spawn(async move {
        if let Err(error) = link::listen(mine.name, move |link| given.link(link)).await {
            eprintln!("The browser can't hand over a sign-in: {error}");
        }
    });
    // A toast belongs to the window's thread, and this sends the words there.
    let shown = window.as_weak();
    let line = slint::spawn_local(say(toasts, act(to_do, shown, desk.clone()), core.now()));
    line.expect("the window's thread is this one");
    ready
}

/// What the core asks for, and the words of what went wrong.
fn act(mut to_do: UnboundedReceiver<Do>, window: Weak<AppWindow>, desk: Desk) -> UnboundedReceiver<String> {
    let (tell, words) = tokio::sync::mpsc::unbounded_channel();
    let doing = async move {
        while let Some(what) = to_do.recv().await {
            match what {
                Do::Say(why) => {
                    let _ = tell.send(words_for(why));
                }
                Do::ComeForward => {
                    if let Some(window) = window.upgrade() {
                        window::come_forward(&window);
                    }
                }
                Do::Show(sent) => {
                    if let Some(window) = window.upgrade() {
                        Gate::get(&window).invoke_sent(sent.code.into(), sent.invite);
                    }
                }
                Do::OpenBrowser(address) => {
                    let (tell, desk) = (tell.clone(), desk.clone());
                    browser::open(&address, move |error| {
                        eprintln!("The browser didn't open: {error}");
                        desk.cancel();
                        let _ = tell.send("The browser could not be opened.".into());
                    });
                }
            }
        }
    };
    slint::spawn_local(doing).expect("the window's thread is this one");
    words
}

async fn say(toasts: ToastLine, mut words: UnboundedReceiver<String>, mut news: watch::Receiver<Now>) {
    // It may have ended before this started to look.
    let mut link = Link::Connecting;
    news.mark_changed();
    loop {
        tokio::select! {
            said = words.recv() => match said {
                Some(said) => toasts.bad(said),
                None => return,
            },
            changed = news.changed() => {
                if changed.is_err() {
                    return;
                }
                let (now, ended) = {
                    let now = news.borrow_and_update();
                    (now.link, now.session_ended)
                };
                if now == Link::SignedOut && link != now && ended {
                    toasts.warning("Your session ended. Sign in again.");
                }
                link = now;
            }
        }
    }
}

pub fn words_for(why: Failed) -> String {
    let words = match why {
        Failed::NotCompleted => "Sign-in was not completed.",
        Failed::EmailNotVerified => "This Google account's email is not verified.",
        Failed::TooLate => "Sign-in took too long.",
        Failed::TooManyTries(wait) => return crate::join::too_many(wait),
        Failed::NotReached => "No connection. Try again.",
    };
    words.into()
}

/// The window's toasts, as the pieces' page does with its own.
pub fn toasts(window: &AppWindow) -> ToastLine {
    let cards: Rc<VecModel<ToastCard>> = Rc::default();
    Toasts::get(window).set_cards(ModelRc::from(cards.clone()));
    let shown = window.as_weak();
    let kind = |kind| match kind {
        xove_design::ToastKind::Note => ToastKind::Note,
        xove_design::ToastKind::Good => ToastKind::Good,
        xove_design::ToastKind::Warning => ToastKind::Warning,
        xove_design::ToastKind::Bad => ToastKind::Bad,
    };
    let line = ToastLine::new(move |pile| {
        xove_design::follow(
            &cards,
            pile,
            |card| card.id,
            |card| ToastCard {
                id: card.id,
                text: card.text.as_str().into(),
                kind: kind(card.kind),
                place: card.place,
            },
        );
        if let Some(window) = shown.upgrade() {
            let toasts = Toasts::get(&window);
            let front = pile.iter().find(|card| card.place == 0);
            toasts.set_text(front.map(|card| card.text.as_str().into()).unwrap_or_default());
            toasts.set_kind(front.map(|card| kind(card.kind)).unwrap_or_default());
            toasts.set_waiting(pile.iter().filter(|card| card.place > 0).count() as i32);
        }
    });
    let toasts = Toasts::get(window);
    let (dismissed, held) = (line.clone(), line.clone());
    toasts.on_dismiss(move || dismissed.dismiss());
    toasts.on_hold(move |on| held.hold(on));
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_session_that_ended_before_anyone_looked_is_still_said() {
        i_slint_backend_testing::init_no_event_loop();
        for (ended, said) in [(true, 1), (false, 0)] {
            let shown: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
            let seen = shown.clone();
            let toasts = ToastLine::new(move |pile| {
                *seen.borrow_mut() = pile.iter().map(|card| card.text.clone()).collect();
            });
            let (_news, now) = watch::channel(Now::signed_out(ended));
            let (_tell, words) = tokio::sync::mpsc::unbounded_channel();
            let saying = say(toasts, words, now);
            let _ = tokio::time::timeout(std::time::Duration::from_millis(50), saying).await;
            assert_eq!(shown.borrow().len(), said);
        }
    }
}
