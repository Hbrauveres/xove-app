//! My own page while I change it. Nothing is saved until all of it is, in one request, and what isn't saved is only here.
use super::{Desk, account};
use crate::{
    PageStand, PageTool, ProfilePage,
    banner::Kept as KeptBanner,
    card::{known, place},
    clock::ahead,
    join::words,
    picture::Open,
    rows::{and_who_leaves, arrange, made_here},
};
use slint::{Global as _, Image, Model, ModelRc, VecModel};
use xove_core::{
    api::Problem,
    networks::{Account, MOST, Network},
    profile::{Kind, Person},
    rules::{self, ABOUT_MAX, NAME_MAX},
    since::{self, Timestamp},
    whole_profile::{Changes, Field, NewImage, NotSaved},
};

const NOT_SAVED: &str = "Couldn't save your profile. Try again.";
const NOT_REACHED: &str = "Couldn't reach Xovê. Try again.";

/// What's changed on my page and isn't saved.
pub(super) struct Edit {
    /// What's saved.
    had: Person,
    accounts: Vec<Account>,
    picture: Placed,
    banner: Option<KeptBanner>,
    /// What they look like now.
    face: Image,
    strip: (Image, bool),
    /// What the API said no to, and why: it's wrong until it's another.
    refused_name: Option<(String, String)>,
    refused_about: Option<(String, String)>,
    saving: bool,
}

/// My picture, when it isn't the saved one in its saved place.
#[derive(Clone, Default)]
struct Placed {
    open: Option<Open>,
    taken_away: bool,
}

impl Placed {
    fn to_send(&self, has_one: bool) -> Option<NewImage> {
        match &self.open {
            Some(open) => open.to_send(),
            None => (self.taken_away && has_one).then_some(NewImage::Removed),
        }
    }
}

impl Edit {
    fn changes(&self, name: &str, about: &str) -> Changes {
        let had = &self.had.profile;
        let (name, about) = (rules::tidy_line(name), rules::tidy_about(about));
        let banner = self.banner.as_ref();
        let image = banner.and_then(|kept| {
            let placed = Placed {
                open: kept.image.clone(),
                taken_away: kept.taken_away,
            };
            placed.to_send(had.banner.picture.is_some())
        });
        let sent = image.as_ref().is_some_and(|image| *image != NewImage::Removed);
        Changes {
            name: (name != had.name).then_some(name),
            about: (about != had.about.as_deref().unwrap_or_default()).then_some(about),
            accounts: (self.accounts != had.accounts).then(|| self.accounts.clone()),
            picture: self.picture.to_send(had.picture.is_some()),
            look: banner.and_then(|kept| kept.draft.look(sent)),
            banner: image,
        }
    }

    fn name_wrong(&self, name: &str, next: Option<Timestamp>) -> String {
        let letters = rules::name_length(name);
        let tidy = rules::tidy_line(name);
        if letters < 2 {
            return "At least 2 characters.".into();
        }
        if letters > NAME_MAX {
            return format!("Up to {NAME_MAX} characters.");
        }
        if let Some(wrong) = rules::name(name) {
            return wrong.into();
        }
        if let Some((_, why)) = self.refused_name.as_ref().filter(|(what, _)| *what == tidy) {
            return why.clone();
        }
        match next.filter(|next| *next > Timestamp::now() && tidy != self.had.profile.name) {
            Some(next) => too_often(next),
            None => String::new(),
        }
    }

    fn about_wrong(&self, about: &str) -> String {
        if rules::about_length(about) > ABOUT_MAX {
            return format!("Up to {ABOUT_MAX} characters.");
        }
        let tidy = rules::tidy_about(about);
        let refused = self.refused_about.as_ref().filter(|(what, _)| *what == tidy);
        let wrong = rules::about(about).map(str::to_owned);
        wrong
            .or_else(|| refused.map(|(_, why)| why.clone()))
            .unwrap_or_default()
    }
}

fn too_often(next: Timestamp) -> String {
    let at = since::clock(next, ahead());
    format!("You've changed your name 3 times in 30 minutes. Next change at {at}.")
}

impl Desk {
    pub(super) fn edits(&self, page: &ProfilePage) {
        page.set_new_accounts(super::rows());
        page.set_most_name(NAME_MAX as i32);
        page.set_most_about(ABOUT_MAX as i32);
        page.set_most_accounts(MOST as i32);
        page.on_handle_wrong(|typed| rules::handle(&typed).unwrap_or_default().into());
        page.on_link_wrong(|typed| {
            let wrong = rules::link(&typed);
            wrong.map_or("", |_| "A link starts with https://").into()
        });
        let here = self.clone();
        page.on_edit(move || here.edit());
        let here = self.clone();
        page.on_edited(move || here.draw_edit());
        let here = self.clone();
        page.on_save(move || here.save());
        let here = self.clone();
        page.on_stop(move || here.stop_editing());
        let here = self.clone();
        page.on_set_account(move |network, handle, link| {
            here.changes_accounts(|all| {
                let Some(network) = network_at(network) else {
                    return;
                };
                let link = link.trim();
                let new = Account {
                    network,
                    handle: rules::tidy_line(&handle),
                    url: (!link.is_empty()).then(|| link.to_owned()),
                };
                let there = all.iter().position(|one| one.network == network);
                match there {
                    Some(at) => all[at] = new,
                    None if all.len() < MOST => all.push(new),
                    None => {}
                }
            });
        });
        let here = self.clone();
        page.on_remove_account(move |network| {
            here.changes_accounts(|all| all.retain(|one| place(one.network) != network));
        });
        let here = self.clone();
        page.on_move_account(move |from, to| here.move_account(from, to));
        let here = self.clone();
        page.on_hide_name(move |name| here.hide_name(name.into()));
        let here = self.clone();
        page.on_change_picture(move || here.change_picture());
        let here = self.clone();
        page.on_change_banner(move || here.change_banner());
        let here = self.clone();
        page.on_tool_done(move || here.ends_tool(true));
        let here = self.clone();
        page.on_tool_cancel(move || here.ends_tool(false));
        let here = self.clone();
        page.on_tool_removes(move || {
            here.page(|_, page| match page.get_tool() {
                PageTool::Picture => here.0.desk_of_images.take_away(),
                PageTool::Banner => here.0.banners.take_away(),
                PageTool::Nothing => {}
            })
        });
    }

    fn edit(&self) {
        let Some(code) = self.whose().filter(|_| self.is_mine()) else {
            return;
        };
        if self.0.stand.get() != PageStand::Here || self.0.edit.borrow().is_some() {
            return;
        }
        let Some(had) = self.0.read.borrow().get(&code).map(|known| known.person.clone()) else {
            return;
        };
        self.page(|_, page| {
            let strip = (page.get_banner(), page.get_pixels());
            page.set_new_name(had.profile.name.as_str().into());
            page.set_new_about(had.profile.about.as_deref().unwrap_or_default().into());
            page.set_account(-1);
            made_here(&page.get_new_accounts()).clear();
            *self.0.edit.borrow_mut() = Some(Edit {
                accounts: had.profile.accounts.clone(),
                picture: Placed::default(),
                banner: None,
                face: page.get_picture(),
                strip,
                refused_name: None,
                refused_about: None,
                saving: false,
                had,
            });
        });
        self.draw_edit();
        self.page(|_, page| page.set_edits(true));
    }

    /// Out of it. What wasn't saved is forgotten.
    pub(super) fn stop_editing(&self) {
        if self.0.edit.borrow().is_none() {
            return;
        }
        self.ends_tool(false);
        *self.0.edit.borrow_mut() = None;
        self.page(|_, page| {
            page.set_edits(false);
            page.set_account(-1);
            page.set_changed_it(false);
            page.set_saving(false);
        });
    }

    pub(super) fn draw_edit(&self) {
        let edit = self.0.edit.borrow();
        let Some(edit) = &*edit else { return };
        let still = self.is_still();
        self.page(|_, page| {
            let (name, about) = (page.get_new_name(), page.get_new_about());
            page.set_name_letters(rules::name_length(&name) as i32);
            page.set_about_letters(rules::about_length(&about) as i32);
            let name_wrong = edit.name_wrong(&name, self.0.next_name.get());
            let about_wrong = edit.about_wrong(&about);
            let changed = edit.changes(&name, &about) != Changes::default();
            page.set_changed_it(changed);
            page.set_may_save(changed && !edit.saving && name_wrong.is_empty() && about_wrong.is_empty());
            page.set_name_wrong(name_wrong.into());
            page.set_about_wrong(about_wrong.into());
            page.set_saving(edit.saving);
            let list = page.get_new_accounts();
            let rows = and_who_leaves(&list, edit.accounts.iter().map(account).collect(), still);
            arrange(made_here(&list), rows, |one| &one.id);
            let taken = Network::ALL.map(|network| edit.accounts.iter().any(|one| one.network == network));
            if !page.get_taken().iter().eq(taken) {
                page.set_taken(ModelRc::new(VecModel::from(taken.to_vec())));
            }
            page.set_new_picture(edit.face.clone());
            if page.get_tool() != PageTool::Banner {
                page.set_new_banner(edit.strip.0.clone());
                page.set_new_pixels(edit.strip.1);
            }
        });
    }

    fn changes_accounts(&self, change: impl FnOnce(&mut Vec<Account>)) {
        if let Some(edit) = self.0.edit.borrow_mut().as_mut().filter(|edit| !edit.saving) {
            change(&mut edit.accounts);
        }
        self.draw_edit();
    }

    /// From one place of the list to another. One that's on its way out still has its own there.
    fn move_account(&self, from: i32, to: i32) {
        let mut networks = Vec::new();
        self.page(|_, page| networks.extend(page.get_new_accounts().iter().map(|one| one.network)));
        let at = |index: i32| networks.get(usize::try_from(index).ok()?).copied();
        let Some((from, to)) = at(from).zip(at(to)) else {
            return;
        };
        self.changes_accounts(|all| {
            let at = |network: i32| all.iter().position(|one| place(one.network) == network);
            if let Some((from, to)) = at(from).zip(at(to)) {
                let moved = all.remove(from);
                all.insert(to, moved);
            }
        });
    }

    fn hide_name(&self, name: String) {
        let Some(mine) = self.whose() else { return };
        let api = self.0.api.clone();
        let hiding = self.0.work.spawn(async move { api.hide_name(&name).await });
        let here = self.clone();
        let answer = async move {
            match hiding.await.unwrap_or(Err(Problem::NotReached)) {
                Ok(own) => {
                    // What was asked before this still has it.
                    here.next_turn();
                    if here.whose().as_ref() == Some(&mine) {
                        here.0.next_name.set(own.next_name);
                        here.knows_same_banner(mine, own.person);
                        here.draw();
                    }
                }
                Err(Problem::SignedOut) => here.0.core.session_ended(),
                Err(why) => here.0.toasts.bad(words(why, NOT_REACHED)),
            }
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    /// Who I am now, with the banner that's on the page.
    fn knows_same_banner(&self, mine: String, person: Person) {
        let mut read = self.0.read.borrow_mut();
        if let Some(known) = read.get_mut(&mine) {
            known.person = person;
        }
    }

    fn change_picture(&self) {
        // The other one goes as with its own Cancel.
        self.ends_tool(false);
        let kept = {
            let edit = self.0.edit.borrow();
            let Some(edit) = edit.as_ref().filter(|edit| !edit.saving) else {
                return;
            };
            (edit.picture.clone(), edit.had.profile.picture.is_some())
        };
        let (placed, has_one) = kept;
        let desk = &self.0.desk_of_images;
        desk.start_with(Kind::Picture, has_one && !placed.taken_away, placed.open);
        if placed.taken_away {
            desk.take_away();
        }
        self.page(|_, page| page.set_tool(PageTool::Picture));
    }

    fn change_banner(&self) {
        // The other one goes as with its own Cancel.
        self.ends_tool(false);
        let (Some(code), Some((banner, kept))) = (self.whose(), {
            let edit = self.0.edit.borrow();
            let edit = edit.as_ref().filter(|edit| !edit.saving);
            edit.map(|edit| (edit.had.profile.banner.clone(), edit.banner.clone()))
        }) else {
            return;
        };
        let mut was = Image::default();
        self.page(|_, page| {
            was = page.get_banner();
            page.set_tool(PageTool::Banner);
        });
        let shown = self.0.window.clone();
        self.0
            .banners
            .start_on_page(&banner, &code, kept, was, move |image, pixels| {
                if let Some(window) = shown.upgrade() {
                    let page = ProfilePage::get(&window);
                    page.set_new_banner(image);
                    page.set_new_pixels(pixels);
                }
            });
    }

    /// The tool that's over the page closes. `keeps`: what was done there is part of what's saved later.
    fn ends_tool(&self, keeps: bool) {
        let Some(window) = self.0.window.upgrade() else {
            return;
        };
        let page = ProfilePage::get(&window);
        let tool = page.get_tool();
        if let Some(edit) = self.0.edit.borrow_mut().as_mut() {
            let desk = &self.0.desk_of_images;
            match tool {
                PageTool::Nothing => return,
                PageTool::Picture => {
                    if keeps {
                        let taken_away = desk.is_taken_away();
                        let open = desk.kept().filter(Open::changed);
                        edit.face = match &open {
                            Some(open) => open
                                .cut()
                                .map(Image::from_rgba8_premultiplied)
                                .unwrap_or_default(),
                            None if taken_away => Image::default(),
                            None => page.get_picture(),
                        };
                        edit.picture = Placed { open, taken_away };
                    }
                    desk.close();
                }
                PageTool::Banner => {
                    let kept = self.0.banners.ends_on_page();
                    if keeps {
                        edit.banner = kept;
                        edit.strip = (page.get_new_banner(), page.get_new_pixels());
                    }
                }
            }
        }
        page.set_tool(PageTool::Nothing);
        self.draw_edit();
    }

    fn save(&self) {
        let Some(mine) = self.whose() else { return };
        let mut what = None;
        self.page(|_, page| {
            if let Some(edit) = self.0.edit.borrow_mut().as_mut().filter(|_| page.get_can_save()) {
                edit.saving = true;
                let changes = edit.changes(&page.get_new_name(), &page.get_new_about());
                what = Some((edit.had.clone(), changes));
            }
        });
        let Some((had, changes)) = what else { return };
        self.draw_edit();
        let (api, sent) = (self.0.api.clone(), changes.clone());
        let saving = self
            .0
            .work
            .spawn(async move { api.save_whole(&had, &sent).await });
        let here = self.clone();
        let answer = async move {
            let lost = || Err(NotSaved::from(Problem::NotReached));
            match saving.await.unwrap_or_else(|_| lost()) {
                Ok(own) => here.saved(mine, own.person, own.next_name),
                Err(why) => here.not_saved(&changes, why),
            }
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn saved(&self, mine: String, person: Person, next_name: Option<Timestamp>) {
        // What was asked before this is older.
        self.next_turn();
        self.0.core.my_profile(mine.clone(), person.profile.clone());
        let editing = self.0.edit.borrow_mut().take();
        if let Some(edit) = editing.filter(|_| self.whose().as_ref() == Some(&mine)) {
            let (face, (strip, _)) = (edit.face, edit.strip);
            self.0.next_name.set(next_name);
            *self.0.called.borrow_mut() = (person.profile.name.clone(), person.profile.picture.clone());
            let banner = strip.to_rgba8_premultiplied();
            self.0.read.borrow_mut().insert(mine, known(person, banner));
            self.page(|_, page| {
                page.set_picture(face);
                page.set_account(-1);
                page.set_changed_it(false);
                page.set_saving(false);
            });
            self.draw();
            self.page(|_, page| page.set_edits(false));
        } else {
            // The page isn't there any more, and next time it's asked for again.
            self.0.read.borrow_mut().remove(&mine);
        }
        self.0.toasts.good("Profile saved");
    }

    /// Everything stays as it was being changed.
    fn not_saved(&self, changes: &Changes, why: NotSaved) {
        if why.problem == Problem::SignedOut {
            self.0.core.session_ended();
        }
        let mut said = false;
        if let Some(edit) = self.0.edit.borrow_mut().as_mut() {
            edit.saving = false;
            let words = || words(why.problem.clone(), NOT_SAVED);
            match why.field {
                Some(Field::Name) => {
                    if why.again.is_some() {
                        self.0.next_name.set(why.again);
                    }
                    let says = why.again.map_or_else(words, too_often);
                    edit.refused_name = changes.name.clone().map(|name| (name, says));
                    said = edit.refused_name.is_some();
                }
                Some(Field::About) => {
                    edit.refused_about = changes.about.clone().map(|about| (about, words()));
                    said = edit.refused_about.is_some();
                }
                _ => {}
            }
        }
        if !said {
            self.0.toasts.bad(words(why.problem, NOT_SAVED));
        }
        self.draw_edit();
    }
}

fn network_at(at: i32) -> Option<Network> {
    Network::ALL.get(usize::try_from(at).ok()?).copied()
}
