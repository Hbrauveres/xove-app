//! What's written on the page of someone's profile, and the box to write.
use super::Desk;
use crate::{
    PageComment, PageStand, ProfilePage,
    clock::ahead,
    join::words,
    person::initials,
    room::chat::{ink, put},
    rows::{and_who_leaves, arrange, made_here},
};
use slint::{Color, Global, Image, SharedString};
use std::collections::HashSet;
use xove_core::{
    api::Problem,
    comments::{Comment, Comments},
    room::Code,
    rules::{self, COMMENT_MAX},
    since,
};

const NOT_REACHED: &str = "Couldn't reach Xovê. Try again.";
/// How many are on the page before it's gone down.
const SEVERAL: usize = 40;
/// And how many more each time its end is near: few, as all of them are made between two frames.
const A_FEW: usize = 6;

/// What's known of them for the page that's open.
#[derive(Default)]
pub(super) struct Talk {
    /// None until the API says.
    all: Option<Comments>,
    failed: bool,
    trying: bool,
    /// More than the first ones are on the page.
    more: usize,
    /// Those that came while the page was open: they open little by little.
    came: HashSet<Code>,
    /// They were turned off while something was being written: what there was stays until that's put away.
    closes: bool,
    wrong: String,
    posting: bool,
    taking: bool,
}

impl Talk {
    fn each(&self) -> impl Iterator<Item = &Comment> {
        let all = self.all.iter().flat_map(|all| &all.all);
        all.flat_map(|one| std::iter::once(one).chain(&one.replies))
    }

    /// The name and the picture of someone who wrote here.
    pub fn wrote(&self, code: &str) -> Option<(String, Option<String>)> {
        let one = self.each().find(|one| one.author == code)?;
        Some((one.name.clone(), one.picture.clone()))
    }

    pub fn pictures(&self) -> impl Iterator<Item = &String> {
        self.each().filter_map(|one| one.picture.as_ref())
    }

    fn has(&mut self, new: Comments) {
        if self.all.is_some() {
            let had: HashSet<&Code> = self.each().map(|one| &one.code).collect();
            let each = new
                .all
                .iter()
                .flat_map(|one| std::iter::once(one).chain(&one.replies));
            let came = each
                .map(|one| &one.code)
                .filter(|code| !had.contains(code))
                .cloned();
            let came: Vec<_> = came.collect();
            self.came.extend(came);
        }
        self.all = Some(new);
        self.failed = false;
        self.trying = false;
    }

    /// Without this one, and without its answers.
    fn forget(&mut self, code: &str) {
        let Some(all) = &mut self.all else { return };
        let answers = all
            .all
            .iter()
            .find(|one| one.code == code)
            .map_or(0, |one| one.replies.len());
        let before: usize = all.all.iter().map(|one| 1 + one.replies.len()).sum();
        all.all.retain(|one| one.code != code);
        for one in &mut all.all {
            one.replies.retain(|one| one.code != code);
        }
        let after: usize = all.all.iter().map(|one| 1 + one.replies.len()).sum();
        debug_assert!(before == after || before - after == 1 + answers);
        all.count = all.count.saturating_sub((before - after) as u32);
    }
}

impl Desk {
    pub(super) fn writes(&self, page: &ProfilePage) {
        page.set_comments(super::rows());
        page.set_most_letters(COMMENT_MAX as i32);
        let here = self.clone();
        page.on_written(move || here.written());
        let here = self.clone();
        page.on_post(move || here.post());
        let here = self.clone();
        page.on_delete(move |code| here.delete(code.into()));
        let here = self.clone();
        page.on_take_comments(move |on| here.take_comments(on));
        let here = self.clone();
        page.on_comments_again(move || {
            here.0.talk.borrow_mut().trying = true;
            here.draw_comments();
            here.ask_for_comments();
        });
        let here = self.clone();
        page.on_near_the_end(move || here.more());
        let here = self.clone();
        page.on_put(move |from, to, emoji| {
            let mut ends = to;
            here.page(|_, page| {
                let (text, at) = put(&page.get_text(), from, to, &emoji);
                page.set_text(text.into());
                ends = at;
            });
            here.written();
            ends
        });
    }

    fn next_talk(&self) -> u32 {
        self.0.talks.set(self.0.talks.get().wrapping_add(1));
        self.0.talks.get()
    }

    fn is_writing(&self) -> bool {
        let window = self.0.window.upgrade();
        window.is_some_and(|window| {
            let page = ProfilePage::get(&window);
            page.get_writes() || !page.get_answers().is_empty()
        })
    }

    pub(super) fn ask_for_comments(&self) {
        let Some(code) = self.whose() else { return };
        let turn = self.next_talk();
        let (api, asked) = (self.0.api.clone(), code.clone());
        let asking = self.0.work.spawn(async move { api.comments(&asked).await });
        let here = self.clone();
        let answer = async move {
            let answer = asking.await.unwrap_or(Err(Problem::NotReached));
            if turn != here.0.talks.get() || here.whose() != Some(code) {
                return;
            }
            here.heard(answer);
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn heard(&self, answer: Result<Comments, Problem>) {
        let writing = self.is_writing();
        let mut talk = self.0.talk.borrow_mut();
        match answer {
            // What's being written is still about what was there.
            Ok(new) if !new.on && writing && talk.all.as_ref().is_some_and(|all| all.on) => {
                talk.closes = true;
                talk.trying = false;
            }
            Ok(new) => {
                talk.closes = false;
                talk.has(new);
            }
            Err(Problem::SignedOut) => self.0.core.session_ended(),
            Err(_) => {
                talk.failed = talk.all.is_none();
                talk.trying = false;
            }
        }
        drop(talk);
        self.draw_comments();
        self.draw();
    }

    fn more(&self) {
        {
            let mut talk = self.0.talk.borrow_mut();
            let there = talk.all.as_ref().map_or(0, |all| all.all.len());
            if there <= SEVERAL + talk.more {
                return;
            }
            talk.more += A_FEW;
        }
        self.draw_comments();
    }

    /// Something was written, or the box was opened or put away.
    fn written(&self) {
        let closed = {
            let mut talk = self.0.talk.borrow_mut();
            talk.wrong.clear();
            !self.is_writing() && std::mem::take(&mut talk.closes)
        };
        if closed {
            self.ask_for_comments();
        }
        self.draw_comments();
    }

    fn post(&self) {
        let Some(of) = self.whose() else { return };
        let mut what = None;
        self.page(|_, page| {
            let answers = page.get_answers();
            let answers = (!answers.is_empty()).then(|| answers.to_string());
            what = Some((page.get_text().trim().to_owned(), answers));
        });
        let Some((text, answers)) = what.filter(|(text, _)| rules::comment(text).is_none()) else {
            return;
        };
        {
            let mut talk = self.0.talk.borrow_mut();
            if talk.posting {
                return;
            }
            talk.posting = true;
        }
        self.draw_comments();
        let (api, asked) = (self.0.api.clone(), of.clone());
        let posting = self.0.work.spawn(async move {
            match api.comment(&asked, &text, answers.as_deref()).await {
                // It may be no because they don't take comments any more.
                Err(no @ Problem::Refused(_)) => {
                    let all = api.comments(&asked).await;
                    (Err(no), all.ok().is_some_and(|all| !all.on))
                }
                answer => (answer, false),
            }
        });
        let here = self.clone();
        let answer = async move {
            let (answer, off) = posting.await.unwrap_or((Err(Problem::NotReached), false));
            if here.whose() != Some(of) {
                return;
            }
            here.0.talk.borrow_mut().posting = false;
            match answer {
                Ok(all) => {
                    // What was asked before this says less.
                    here.next_talk();
                    here.0.talk.borrow_mut().has(all);
                    here.page(|_, page| {
                        page.set_writes(false);
                        page.set_answers(SharedString::default());
                    });
                }
                Err(Problem::SignedOut) => here.0.core.session_ended(),
                Err(why) => {
                    let name = here.0.called.borrow().0.clone();
                    let mut talk = here.0.talk.borrow_mut();
                    talk.closes |= off;
                    talk.wrong = if off {
                        format!("{name} turned comments off. This wasn't posted.")
                    } else {
                        words(why, NOT_REACHED)
                    };
                }
            }
            here.draw_comments();
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    /// It goes once the API has it gone.
    fn delete(&self, comment: Code) {
        let (api, asked) = (self.0.api.clone(), comment.clone());
        let deleting = self.0.work.spawn(async move { api.delete_comment(&asked).await });
        let here = self.clone();
        let answer = async move {
            match deleting.await.unwrap_or(Err(Problem::NotReached)) {
                Ok(()) => {
                    here.next_talk();
                    here.0.talk.borrow_mut().forget(&comment);
                    here.page(|_, page| {
                        if page.get_answers() == comment {
                            page.set_answers(SharedString::default());
                        }
                    });
                    here.draw_comments();
                    // What was asked before this was forgotten with it.
                    here.ask_for_comments();
                }
                Err(Problem::SignedOut) => here.0.core.session_ended(),
                Err(why) => here.0.toasts.bad(words(why, NOT_REACHED)),
            }
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn take_comments(&self, on: bool) {
        if std::mem::replace(&mut self.0.talk.borrow_mut().taking, true) {
            return;
        }
        self.draw_comments();
        let Some(mine) = self.whose() else { return };
        let api = self.0.api.clone();
        let taking = self.0.work.spawn(async move { api.take_comments(on).await });
        let here = self.clone();
        let answer = async move {
            let answer = taking.await.unwrap_or(Err(Problem::NotReached));
            if here.whose() != Some(mine) {
                return;
            }
            here.0.talk.borrow_mut().taking = false;
            match answer {
                Ok(all) => {
                    here.next_talk();
                    here.0.talk.borrow_mut().has(all);
                }
                Err(Problem::SignedOut) => here.0.core.session_ended(),
                Err(why) => here.0.toasts.bad(words(why, NOT_REACHED)),
            }
            here.draw_comments();
        };
        slint::spawn_local(answer).expect("the window's thread is this one");
    }

    fn ink(&self, one: &Comment, face: &Image) -> Color {
        let Some(path) = &one.picture else {
            return ink::of_code(&one.author);
        };
        if let Some(ink) = self.0.inks.borrow().get(path) {
            return *ink;
        }
        let Some(picture) = face.to_rgba8().filter(|picture| picture.width() > 0) else {
            return ink::plain();
        };
        let ink = ink::of_picture(&picture);
        self.0.inks.borrow_mut().insert(path.clone(), ink);
        ink
    }

    pub(super) fn draw_comments(&self) {
        if self.whose().is_none() {
            return;
        }
        self.read_pictures();
        let (still, here) = (self.is_still(), self.0.stand.get() == PageStand::Here);
        let talk = self.0.talk.borrow();
        let pictures = self.0.pictures.borrow();
        let row = |one: &Comment, of: &Comment, last: bool| {
            let picture = pictures.get(one.picture.as_ref());
            PageComment {
                code: one.code.as_str().into(),
                of: of.code.as_str().into(),
                last,
                under: one.code != of.code,
                author: one.author.as_str().into(),
                name: one.name.as_str().into(),
                initials: initials(&one.name).into(),
                ink: self.ink(one, &picture),
                picture,
                ago: since::until_now(one.at, ahead()).into(),
                text: one.text.as_str().into(),
                can_delete: one.can_delete,
                answers: one.replies.len() as i32,
                comes: !still && talk.came.contains(&one.code),
                leaves: false,
            }
        };
        let all = talk.all.iter().flat_map(|all| all.all.iter().rev());
        let all = all
            .take(if here { SEVERAL + talk.more } else { 0 })
            .flat_map(|one| {
                let answers = one.replies.iter().enumerate();
                let answers = answers.map(|(at, answer)| row(answer, one, at + 1 == one.replies.len()));
                std::iter::once(row(one, one, one.replies.is_empty())).chain(answers)
            });
        let rows: Vec<_> = all.collect();
        self.page(|_, page| {
            page.set_comments_known(talk.all.is_some());
            page.set_comments_failed(talk.failed);
            page.set_comments_trying(talk.trying);
            page.set_takes_comments(talk.all.as_ref().is_none_or(|all| all.on));
            page.set_taking(talk.taking);
            page.set_count(talk.all.as_ref().map_or(0, |all| all.count as i32));
            let list = page.get_comments();
            // All of them go when the page changes what it says.
            let off = talk.all.as_ref().is_some_and(|all| !all.on);
            let rows = and_who_leaves(&list, rows, still || off);
            arrange(made_here(&list), rows, |one| &one.code);
            let text = page.get_text();
            page.set_letters(rules::about_length(&text) as i32);
            page.set_wrong(talk.wrong.as_str().into());
            page.set_posting(talk.posting);
            page.set_can_post(rules::comment(&text).is_none() && talk.wrong.is_empty());
        });
    }
}
