//! Joins setting up my profile, which the core does, to its screen. Placing its picture is in `picture.rs`.
use crate::{Account, AppWindow, MyProfile, ProfileView, banner, join::words};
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
    profile::{NotTaken, Profile, Rest, SoFar},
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
    /// None: what's already there couldn't be read, so it isn't written over.
    so_far: Option<SoFar>,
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

    async fn finish(
        &self,
        was: &str,
        name: &str,
        new: Rest,
        so_far: Option<SoFar>,
    ) -> Result<String, NotTaken> {
        let (rest, mut so_far) = match so_far {
            Some(so_far) => (new, so_far),
            None => {
                let there = self.api.profile().await.map_err(NotTaken::Rest)?;
                let saved = self::rest(there);
                (beside(new, &saved), SoFar { saved, unsure: false })
            }
        };
        let answer = self.api.finish_set_up(was, name, &rest, &mut so_far).await;
        self.kept.lock().unwrap().so_far = Some(so_far);
        answer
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
        let mine = mine.map(rest);
        let there = mine.clone().unwrap_or_default();
        kept.so_far = mine.map(|saved| SoFar { saved, unsure: false });
        let screen = MyProfile::get(window);
        screen.set_view(ProfileView::Form);
        screen.set_name(me.name.as_str().into());
        screen.set_about(there.about.as_str().into());
        screen.set_has_photo(me.picture.is_some());
        screen.set_banner_kind(banner::kind(&me.banner));
        list(&screen, there.accounts.iter().map(shown).collect());
        screen.set_name_failed(SharedString::default());
        screen.set_failed(SharedString::default());
    }
}

fn rest(mine: Profile) -> Rest {
    Rest {
        about: mine.about.unwrap_or_default(),
        accounts: mine.accounts,
    }
}

/// What was written while nobody knew of what's there: both stay, and where they're about the same, the new one.
fn beside(new: Rest, there: &Rest) -> Rest {
    let mut all = new;
    if all.about.is_empty() {
        all.about.clone_from(&there.about);
    }
    for account in &there.accounts {
        if all.accounts.len() < MOST && all.accounts.iter().all(|one| one.network != account.network) {
            all.accounts.push(account.clone());
        }
    }
    all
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
    screen.on_name_length(|typed| rules::name_length(&typed) as i32);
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
            let (was, so_far) = {
                let kept = form.kept.lock().unwrap();
                (kept.name.clone(), kept.so_far.clone())
            };
            let answer = form.finish(&was, &name, rest, so_far).await;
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
    fn whats_there_already_isnt_lost_when_it_couldnt_be_read() {
        let account = |network, handle: &str| networks::Account {
            network,
            handle: handle.into(),
            url: None,
        };
        let there = Rest {
            about: "Mostly racing games.".into(),
            accounts: vec![account(Network::Steam, "old"), account(Network::Discord, "hugob")],
        };
        let new = Rest {
            about: String::new(),
            accounts: vec![account(Network::Steam, "new")],
        };
        let both = beside(new, &there);
        assert_eq!(both.about, there.about);
        assert_eq!(
            both.accounts,
            [account(Network::Steam, "new"), account(Network::Discord, "hugob")]
        );
        let written = Rest {
            about: "Films.".into(),
            accounts: Vec::new(),
        };
        assert_eq!(beside(written, &there).about, "Films.");
    }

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
