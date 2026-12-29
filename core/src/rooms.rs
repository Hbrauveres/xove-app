//! The rooms I'm in, as the bar on the left shows them.
use crate::room::Code;
use serde::Deserialize;

/// What I am in a room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Role {
    Owner,
    Moderator,
    /// Or a word from a newer API: whoever isn't known to be more is this.
    #[default]
    #[serde(other)]
    Member,
}

/// A room I'm a member of, seen from outside it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MyRoom {
    pub code: Code,
    pub name: String,
    pub picture: Option<String>,
    #[serde(default)]
    pub role: Role,
    /// I marked it. Nobody else knows.
    #[serde(default)]
    pub favorite: bool,
    /// People can ask to join it.
    #[serde(default)]
    pub asking: bool,
    /// How many are in it now, and whether one of them is live.
    #[serde(default)]
    pub people: u32,
    #[serde(default)]
    pub live: bool,
}

impl MyRoom {
    /// What stands for its picture when it has none: the name's first two letters.
    pub fn letters(&self) -> String {
        let mut letters = self.name.chars().filter(|c| c.is_alphanumeric());
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters.next()).collect()
    }
}

/// Favorites first, then the ones I own, then the rest. Inside each, the order I came into them.
pub fn in_order(rooms: &[MyRoom]) -> Vec<&MyRoom> {
    let mut rooms: Vec<_> = rooms.iter().collect();
    rooms.sort_by_key(|room| match (room.favorite, room.role) {
        (true, _) => 0,
        (false, Role::Owner) => 1,
        (false, _) => 2,
    });
    rooms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(name: &str, role: &str, favorite: bool) -> MyRoom {
        let data = serde_json::json!({ "code": name, "name": name, "picture": null, "role": role, "favorite": favorite });
        serde_json::from_value(data).unwrap()
    }

    #[test]
    fn favorites_come_first_then_mine_then_the_rest() {
        let rooms = [
            room("Estudos", "MEMBER", false),
            room("Sofá", "OWNER", false),
            room("Games night", "MODERATOR", true),
            room("Work", "SOMETHING NEW", false),
            room("Filmes", "OWNER", true),
        ];
        let names: Vec<_> = in_order(&rooms).iter().map(|room| room.name.as_str()).collect();
        assert_eq!(names, ["Games night", "Filmes", "Sofá", "Estudos", "Work"]);
    }

    #[test]
    fn two_letters_stand_for_a_room_without_a_picture() {
        for (name, letters) in [
            ("Sofá", "So"),
            ("élan", "Él"),
            ("🎮 games", "Ga"),
            ("X", "X"),
            ("1º de maio", "1º"),
            ("🎮", ""),
        ] {
            assert_eq!(room(name, "MEMBER", false).letters(), letters, "{name}");
        }
    }
}
