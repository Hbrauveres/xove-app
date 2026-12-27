//! Joins setting up my profile, which the core does, to its screen. Placing its picture is in `picture.rs`.
use crate::{Account, AppWindow, MyProfile, ProfileView, join::words};
use slint::{ComponentHandle, Global, Model, ModelRc, SharedString, VecModel};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{runtime::Handle, time::timeout};
use xove_core::{
    api::{Api, Problem},
    live::Core,
    networks::{self, MOST, Network},
    now::Me,
    profile::{NotTaken, Profile, Rest},
    rules,
};

pub const NOT_SAVED: &str = "Couldn't save. Try again.";
/// How long the screen waits for what was saved of a profile before.
const PATIENCE: Duration = Duration::from_secs(3);

/// What the API has of my profile while I write it.
#[derive(Clone)]
pub struct Form {
    api: Api,
    kept: Arc<Mutex<Kept>>,
}

#[derive(Default)]
struct Kept {
    /// Whose profile is on the screen, by code.
    whose: Option<String>,
    /// The name the API has.
    name: String,
    saved: Rest,
}

impl Form {
    pub fn new(api: Api) -> Self {
        Self {
            api,
            kept: Arc::default(),
        }
    }

    /// What was saved before, when the profile was left halfway.
    pub async fn mine(&self, me: &Me) -> Option<Profile> {
        if !me.set_up {
            return None;
        }
        timeout(PATIENCE, self.api.profile()).await.ok()?.ok()
    }

    /// The screen starts with what the API has. Once it's this person's, what they write stays.
    pub fn fill(&self, window: &AppWindow, me: &Me, mine: Option<Profile>) {
        let mut kept = self.kept.lock().unwrap();
        if !me.set_up {
            kept.whose = None;
            return;
        }
        kept.name.clone_from(&me.name);
        if kept.whose.as_deref() == Some(me.code.as_str()) {
            return;
        }
        kept.whose = Some(me.code.clone());
        let mine = mine.unwrap_or_default();
        kept.saved = Rest {
            about: mine.about.unwrap_or_default(),
            accounts: mine.accounts,
        };
        let screen = MyProfile::get(window);
        screen.set_view(ProfileView::Form);
        screen.set_name(me.name.as_str().into());
        screen.set_about(kept.saved.about.as_str().into());
        screen.set_has_photo(me.picture.is_some());
        list(&screen, kept.saved.accounts.iter().map(shown).collect());
        screen.set_name_failed(SharedString::default());
        screen.set_failed(SharedString::default());
    }
}

fn list(screen: &MyProfile, accounts: Vec<Account>) {
    let taken = |at: usize| accounts.iter().any(|account| account.network == at as i32);
    let taken = VecModel::from_iter((0..Network::ALL.len()).map(taken));
    screen.set_taken(ModelRc::new(taken));
    screen.set_accounts(ModelRc::new(VecModel::from(accounts)));
}

fn shown(account: &networks::Account) -> Account {
    let network = Network::ALL
        .iter()
        .position(|network| *network == account.network);
    Account {
        network: network.unwrap_or_default() as i32,
        handle: account.handle.as_str().into(),
        url: account.url.as_deref().unwrap_or_default().into(),
    }
}

fn written(account: &Account) -> Option<networks::Account> {
    let url = account.url.trim();
    Some(networks::Account {
        network: *Network::ALL.get(usize::try_from(account.network).ok()?)?,
        handle: rules::tidy_line(&account.handle),
        url: (!url.is_empty()).then(|| url.into()),
    })
}

/// What's checked while it's written, and the accounts. It asks nothing of anyone.
pub fn answer(window: &AppWindow) {
    let screen = MyProfile::get(window);
    screen.set_most_accounts(MOST as i32);
    screen.set_most_letters(rules::NAME_MAX as i32);
    let said = |problem: Option<&'static str>| SharedString::from(problem.unwrap_or_default());
    screen.on_name_wrong(move |typed| said(rules::name(&typed)));
    screen.on_about_wrong(move |typed| said(rules::about(&typed)));
    screen.on_handle_wrong(move |typed| said(rules::handle(&typed)));
    screen.on_link_wrong(move |typed| said(rules::link(&typed)));
    let change = |window: &AppWindow, change: &dyn Fn(&mut Vec<Account>)| {
        let screen = MyProfile::get(window);
        let mut accounts: Vec<_> = screen.get_accounts().iter().collect();
        change(&mut accounts);
        list(&screen, accounts);
        screen.set_failed(SharedString::default());
    };
    let shown = window.as_weak();
    screen.on_add(move |account| {
        if let Some(window) = shown.upgrade() {
            change(&window, &|accounts| {
                accounts.extend(written(&account).map(|account| self::shown(&account)));
            });
        }
    });
    let shown = window.as_weak();
    screen.on_remove(move |index| {
        if let Some(window) = shown.upgrade() {
            change(&window, &|accounts| {
                if (index as usize) < accounts.len() {
                    accounts.remove(index as usize);
                }
            });
        }
    });
}

pub fn connect(window: &AppWindow, work: &Handle, form: &Form, core: &Core) {
    answer(window);
    let (shown, work, form, core) = (window.as_weak(), work.clone(), form.clone(), core.clone());
    MyProfile::get(window).on_go(move || {
        let Some(window) = shown.upgrade() else { return };
        let screen = MyProfile::get(&window);
        screen.set_name_failed(SharedString::default());
        screen.set_failed(SharedString::default());
        screen.set_saving(true);
        let name = rules::tidy_line(&screen.get_name());
        let rest = Rest {
            about: rules::tidy_about(&screen.get_about()),
            accounts: screen
                .get_accounts()
                .iter()
                .filter_map(|one| written(&one))
                .collect(),
        };
        let (shown, form, core) = (shown.clone(), form.clone(), core.clone());
        work.spawn(async move {
            let (was, mut saved) = {
                let kept = form.kept.lock().unwrap();
                (kept.name.clone(), kept.saved.clone())
            };
            let answer = form.api.finish_set_up(&was, &name, &rest, &mut saved).await;
            form.kept.lock().unwrap().saved = saved;
            if let Err(NotTaken::Name(Problem::SignedOut) | NotTaken::Rest(Problem::SignedOut)) = answer {
                core.session_ended();
            }
            let _ = shown.upgrade_in_event_loop(move |window| {
                let screen = MyProfile::get(&window);
                screen.set_saving(false);
                match answer {
                    Ok(name) => {
                        form.kept.lock().unwrap().whose = None;
                        core.set_up(name);
                    }
                    // About the name only when the API says so. Anything else is about all of it.
                    Err(NotTaken::Name(Problem::Refused(why))) if !why.is_empty() => {
                        screen.set_name_failed(why.into());
                    }
                    Err(NotTaken::Name(problem) | NotTaken::Rest(problem)) => {
                        screen.set_failed(words(problem, NOT_SAVED).into());
                    }
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_goes_to_the_screen_and_back_tidied() {
        let account = |handle: &str, url: Option<&str>| networks::Account {
            network: Network::Steam,
            handle: handle.into(),
            url: url.map(Into::into),
        };
        for one in [
            account("hugo b", None),
            account("hugo", Some("https://steam.example/hugo")),
        ] {
            assert_eq!(written(&shown(&one)), Some(one));
        }
        let mut typed = shown(&account("  hugo   b ", Some(" ")));
        assert_eq!(written(&typed), Some(account("hugo b", None)));
        typed.network = 99;
        assert_eq!(written(&typed), None);
    }
}
