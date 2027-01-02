//! Who belongs to the room that shows and isn't in it now.
use super::outside::Answer;
use std::collections::HashSet;
use tokio::{runtime::Handle, sync::mpsc};
use xove_core::{
    api::Api,
    now::{Link, Now},
    people::{People, Row},
    room::Code,
    rooms::{Member, Role},
};

/// What was asked: the room, and after which of its changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    code: Code,
    news: u32,
    connection: u32,
}

pub struct Away {
    work: Handle,
    api: Api,
    tell: mpsc::UnboundedSender<Answer>,
    connection: u32,
    link: Link,
    asked: Option<Asked>,
    /// The room, and everyone in it for good once they're known.
    code: Code,
    members: Vec<Member>,
    /// The last time it was asked there was no answer.
    pub failed: bool,
}

impl Away {
    pub fn new(work: &Handle, api: &Api, tell: mpsc::UnboundedSender<Answer>) -> Self {
        Self {
            work: work.clone(),
            api: api.clone(),
            tell,
            connection: 0,
            link: Link::Connecting,
            asked: None,
            code: Code::new(),
            members: Vec::new(),
            failed: false,
        }
    }

    /// Asks when this room shows and there's something new to know. What's known stays meanwhile.
    pub fn ask(&mut self, now: &Now, code: &str) {
        if now.link == Link::Live && self.link != Link::Live {
            self.connection += 1;
        }
        self.link = now.link;
        if self.code != code {
            self.code = code.into();
            (self.members, self.asked, self.failed) = (Vec::new(), None, false);
        }
        let asks = Asked {
            code: self.code.clone(),
            news: now.members_news,
            connection: self.connection,
        };
        let is_mine = now.rooms.iter().any(|room| room.code == self.code);
        if !is_mine || self.link != Link::Live || self.asked.as_ref() == Some(&asks) {
            return;
        }
        (self.asked, self.failed) = (Some(asks.clone()), false);
        let (api, tell) = (self.api.clone(), self.tell.clone());
        self.work.spawn(async move {
            let members = api.members(&asks.code).await.ok();
            let _ = tell.send(Answer::Members(asks, members));
        });
    }

    /// What wasn't answered is something new to know, if nothing newer was asked meanwhile.
    pub fn ask_again(&mut self) {
        if std::mem::take(&mut self.failed) {
            self.asked = None;
        }
    }

    /// Of several that were asked only the last one counts.
    pub fn answered(&mut self, asked: &Asked, members: Option<Vec<Member>>) {
        if self.asked.as_ref() != Some(asked) {
            return;
        }
        self.failed = members.is_none();
        if let Some(members) = members {
            self.members = members;
        }
    }

    /// Who isn't among these: whom to turn to first, and then by name.
    pub fn of(&self, here: &People) -> Vec<Row> {
        let here = here.live.iter().chain(&here.others).chain([&here.me]);
        let here: HashSet<&Code> = here.map(|row| &row.code).collect();
        let mut away: Vec<&Member> = self
            .members
            .iter()
            .filter(|one| !here.contains(&one.code))
            .collect();
        away.sort_by_cached_key(|one| (first(one.role), one.name.to_lowercase(), one.code.clone()));
        let row = |one: &Member| Row {
            code: one.code.clone(),
            name: one.name.clone(),
            picture: one.picture.clone(),
            lines: vec![said(one.role).into()],
        };
        away.into_iter().map(row).collect()
    }

    /// The pictures it shows, for whoever reads them.
    pub fn faces(&self) -> impl Iterator<Item = &String> {
        self.members.iter().filter_map(|one| one.picture.as_ref())
    }
}

fn first(role: Role) -> u8 {
    match role {
        Role::Owner => 0,
        Role::Moderator => 1,
        Role::Member => 2,
    }
}

fn said(role: Role) -> &'static str {
    match role {
        Role::Owner => "Owner",
        Role::Moderator => "Moderator",
        Role::Member => "Member",
    }
}
