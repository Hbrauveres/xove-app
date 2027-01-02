//! What a whole room is kept from by one of those who look after Xovê, in the words of the window. Its people know why;
//! who did it is never said, and neither is why to anyone outside it.
#[cfg(test)]
pub mod drawn;
#[cfg(test)]
pub mod tests;

use crate::{RailRoom, RoomKept, clock};
use xove_core::{
    admin::{Kept, Restriction},
    now::Now,
    since::Timestamp,
};

/// What time it is, and how many seconds this PC's clock is ahead of UTC.
pub type When = (Timestamp, i64);

pub fn time() -> When {
    (Timestamp::now(), clock::ahead())
}

/// By itself, on a line: "Until January 8 at 21:13".
pub fn until(one: &Restriction, (now, ahead): When) -> String {
    let words = one.until(now, ahead);
    words
        .strip_prefix('u')
        .map_or(words.clone(), |rest| format!("U{rest}"))
}

/// What the room's row says of it. One that's over by this PC's clock isn't there any more.
pub fn shown(row: RailRoom, restriction: Option<&Restriction>, when: When) -> RailRoom {
    let Some(one) = restriction.filter(|one| one.lasts(when.0)) else {
        return row;
    };
    RailRoom {
        kept: match one.kind {
            Kept::Sharing => RoomKept::Sharing,
            Kept::People => RoomKept::People,
            Kept::Closed => RoomKept::Closed,
            Kept::Other => RoomKept::Other,
        },
        kept_says: format!("{} {}", one.kind.name(), one.until(when.0, when.1)).into(),
        kept_until: until(one, when).into(),
        kept_ends: one.until.is_some(),
        kept_why: one.reason.as_deref().unwrap_or_default().into(),
        ..row
    }
}

/// "No sharing until January 8 at 21:13", for the room I'm in, or nothing.
pub fn no_sharing(now: &Now, when: When) -> String {
    let one = now.no_sharing().filter(|one| one.lasts(when.0));
    one.map(|one| format!("{} {}", one.kind.name(), one.until(when.0, when.1)))
        .unwrap_or_default()
}
