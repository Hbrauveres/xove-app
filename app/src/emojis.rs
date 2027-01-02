//! The emojis there are to choose from, by what they're of, with the words that find each.
use crate::{AppWindow, EmojiCell, EmojiPart, EmojiPicker};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc};

/// Fills the picker: the chat's, and a comment's. The last ones used are kept until Xovê closes, and are first in both.
pub fn connect(window: &AppWindow) {
    let last = Rc::new(RefCell::new(Vec::new()));
    let picker = window.global::<EmojiPicker>();
    let (known, shown) = (last.clone(), window.as_weak());
    picker.on_search(move |words| {
        let Some(window) = shown.upgrade() else { return };
        let found = self::shown(&words, &known.borrow());
        let picker = window.global::<EmojiPicker>();
        picker.set_emojis(ModelRc::new(VecModel::from(found.cells)));
        picker.set_parts(ModelRc::new(VecModel::from(found.parts)));
        picker.set_rows(found.rows as i32);
    });
    let shown = window.as_weak();
    picker.on_beside(move |at, across, down| {
        let Some(window) = shown.upgrade() else { return -1 };
        let cells: Vec<_> = window.global::<EmojiPicker>().get_emojis().iter().collect();
        beside(&cells, at, across, down)
    });
    picker.on_used(move |emoji| used(&mut last.borrow_mut(), &emoji));
}

/// How many in a row, as in the window's sizes.
pub const COLUMNS: usize = 7;
/// How many of the last ones used are at the top.
const RECENT: usize = 14;
/// What's there before anything was used.
const FIRST: [&str; 7] = ["👍", "😂", "🔥", "❤️", "👏", "😮", "🎉"];

const PARTS: [(&str, &str); 7] = [
    (
        "Faces",
        "😀 grin happy smile|😃 smile happy|😄 smile happy laugh|😁 beam grin|😆 laugh haha|😅 sweat nervous|🤣 rofl laugh|😂 tears joy laugh lol|🙂 smile|🙃 upside down|😉 wink|😊 blush smile|😇 angel halo|🥰 love hearts|😍 heart eyes love|🤩 star wow|😘 kiss|😗 kiss|😋 yum tasty|😛 tongue|😜 tongue wink|🤪 crazy silly|🤑 money rich|🤗 hug|🤭 oops giggle|🤫 quiet shh|🤔 think hmm|🫡 salute yes sir|🤨 eyebrow doubt|😐 neutral|😑 blank|😶 no words|😏 smirk|😒 bored annoyed|🙄 eyes roll|😬 awkward grimace|🤥 lie|😌 calm relief|😔 sad|😪 sleepy|🤤 drool|😴 sleep zzz|😷 mask sick|🤒 sick fever|🤕 hurt|🤢 sick ew|🤮 vomit|🥵 hot|🥶 cold|🥴 dizzy drunk|😵 dead dizzy|🤯 mind blown|🤠 cowboy|🥳 party|😎 cool sunglasses|🤓 nerd|🧐 monocle|😕 confused|😟 worried|🙁 sad|😮 wow surprised|😲 shocked|😳 flushed|🥺 please puppy|🥹 touched tears|😦 frown|😨 scared|😰 anxious|😢 cry sad|😭 cry sob|😱 scream fear|😖 ugh|😞 sad disappointed|😓 sweat|😩 tired|😫 tired|🥱 yawn bored|😤 proud angry|😡 angry mad|😠 angry|🤬 swear angry|😈 devil|👿 devil angry|💀 skull dead|💩 poop|🤡 clown|👻 ghost boo|👽 alien|🤖 robot|😺 cat smile|😹 cat laugh|🙀 cat shock|🙈 monkey see|🙉 monkey hear|🙊 monkey speak",
    ),
    (
        "Hands",
        "👍 thumbs up yes good|👎 thumbs down no bad|👌 ok perfect|🤌 pinched italian|🤏 little small|✌️ peace two|🤞 luck fingers crossed|🤟 love you|🤘 rock|🤙 call shaka|👈 left|👉 right|👆 up|👇 down|☝️ one up|✋ stop hand|👋 wave hi bye|🖖 vulcan|👏 clap bravo|🙌 hands up yay|🫶 heart hands love|🤝 deal handshake|🙏 please thanks pray|💪 strong arm|👊 fist bump|✊ fist|🤛 fist|🤜 fist|🫰 money fingers|✍️ write|🤷 shrug dunno|🤦 facepalm|👀 eyes look|🧠 brain|👂 ear|🫠 melt",
    ),
    (
        "Hearts",
        "❤️ heart love red|🧡 heart orange|💛 heart yellow|💚 heart green|💙 heart blue|💜 heart purple|🖤 heart black|🤍 heart white|🤎 heart brown|💔 broken heart|💕 hearts love|💖 heart sparkle|💯 hundred perfect|💢 angry|💥 boom|💫 dizzy star|💦 sweat water|💨 fast wind|💤 sleep zzz|💬 chat message",
    ),
    (
        "Games",
        "🎮 game controller|🕹️ joystick arcade|🎲 dice|🎯 target bullseye|🏆 trophy win|🥇 gold first|🥈 silver second|🥉 bronze third|🏅 medal|⚔️ swords fight|🛡️ shield|🗡️ dagger|🏹 bow|🔫 gun water|💣 bomb|🧨 dynamite|💎 gem diamond|👑 crown king|🪙 coin money|🗝️ key|🧩 puzzle|🃏 joker card|♟️ chess|🎰 slots|🏁 finish flag race|🚩 flag red|⚽ football soccer|🏀 basketball|🏈 american football|⚾ baseball|🎾 tennis|🏐 volleyball|🎳 bowling|🥊 boxing|🏎️ race car|🐉 dragon|🧙 wizard|🧟 zombie|🧛 vampire|🥷 ninja",
    ),
    (
        "Animals",
        "🐶 dog|🐱 cat|🐭 mouse|🐹 hamster|🐰 rabbit|🦊 fox|🐻 bear|🐼 panda|🐨 koala|🐯 tiger|🦁 lion|🐮 cow|🐷 pig|🐸 frog|🐵 monkey|🐔 chicken|🐧 penguin|🦆 duck|🦅 eagle|🦉 owl|🐺 wolf|🐗 boar|🐴 horse|🦄 unicorn|🐝 bee|🐛 bug|🦋 butterfly|🐌 snail slow|🐢 turtle slow|🐍 snake|🦖 dinosaur|🐙 octopus|🦀 crab|🐠 fish|🐬 dolphin|🐳 whale|🦈 shark|🐊 crocodile|🐘 elephant|🦥 sloth lazy|🐐 goat best|🦭 seal",
    ),
    (
        "Food",
        "🍕 pizza|🍔 burger|🍟 fries|🌭 hot dog|🌮 taco|🌯 burrito|🥪 sandwich|🍝 pasta spaghetti|🍜 noodles ramen|🍣 sushi|🍚 rice|🍗 chicken|🥩 meat steak|🥓 bacon|🍳 egg|🧀 cheese|🥖 bread|🥐 croissant|🥑 avocado|🌽 corn|🍎 apple|🍌 banana|🍉 watermelon|🍇 grapes|🍓 strawberry|🍍 pineapple|🥥 coconut|🍫 chocolate|🍪 cookie|🍩 donut|🍰 cake|🎂 birthday cake|🍿 popcorn movie|🍦 ice cream|☕ coffee|🍵 tea|🧉 mate|🧃 juice|🥤 soda drink|🍺 beer|🍻 beers cheers|🥂 cheers toast|🍷 wine|🥃 whisky|🍹 drink cocktail",
    ),
    (
        "Things",
        "🔥 fire hot lit|✨ sparkles|⭐ star|🌟 star glow|⚡ lightning fast|🌈 rainbow|☀️ sun|🌙 moon night|☁️ cloud|🌧️ rain|❄️ snow cold|🌊 wave sea|🎉 party tada|🎊 party confetti|🎁 gift present|🎈 balloon|🚀 rocket go|✈️ plane trip|🚗 car|🏠 home house|🏖️ beach|🎬 movie film|📺 tv|🎥 camera film|📷 camera photo|🎧 headphones music|🎤 microphone sing|🎵 music note|🎸 guitar|🥁 drum|💻 laptop computer|🖥️ computer screen|⌨️ keyboard|🖱️ mouse|📱 phone|🔋 battery|🪫 low battery|🔌 plug|💡 idea light|🔧 wrench fix|🔨 hammer|⚙️ gear settings|📌 pin|📎 clip|📝 note write|📅 calendar date|⏰ alarm clock|⏳ wait time|🔔 bell|🔕 quiet|🔒 lock|🔑 key|💰 money|💸 money gone|🛒 cart|🎓 graduation|✅ check yes done|❌ no cross wrong|❓ question|❗ important|⚠️ warning|🚫 no forbidden|🆗 ok|🆒 cool|🔴 red live|🟢 green|🔵 blue|🟡 yellow",
    ),
];

/// What the picker shows: every emoji with its place, the parts' names with theirs, and how many rows in all.
pub struct Shown {
    pub cells: Vec<EmojiCell>,
    pub parts: Vec<EmojiPart>,
    pub rows: usize,
}

fn all<'a>() -> impl Iterator<Item = (&'a str, &'a str, &'a str)> {
    PARTS.iter().flat_map(|(part, list)| {
        list.split('|').map(move |one| {
            let (emoji, words) = one.split_once(' ').unwrap_or((one, ""));
            (*part, emoji, words)
        })
    })
}

/// The ones that `words` find, or all of them with the last ones used first.
pub fn shown(words: &str, used: &[String]) -> Shown {
    let looked = words.trim().to_lowercase();
    let mut list: Vec<(&str, &str, &str)> = Vec::new();
    if looked.is_empty() {
        let used = used.iter().map(String::as_str);
        let rest = FIRST
            .into_iter()
            .filter(|one| !used.clone().any(|used| used == *one));
        for emoji in used.clone().chain(rest).take(RECENT.max(FIRST.len())) {
            let name = all()
                .find(|one| xove_core::chat::same_emoji(one.1, emoji))
                .map_or("", |one| one.2);
            list.push(("Recent", emoji, name));
        }
        // Whole rows only, so that nothing is alone in one.
        list.truncate(list.len() / COLUMNS * COLUMNS);
        list.extend(all());
    } else {
        // Each word typed begins one of the emoji's.
        let found = |name: &str| {
            looked
                .split_whitespace()
                .all(|typed| name.split(' ').any(|word| word.starts_with(typed)))
        };
        list.extend(all().filter(|one| found(one.2) || one.1 == looked));
    }
    place(&list)
}

fn place(list: &[(&str, &str, &str)]) -> Shown {
    let (mut cells, mut parts): (Vec<EmojiCell>, Vec<EmojiPart>) = Default::default();
    let (mut row, mut column) = (0, 0);
    for (part, emoji, words) in list {
        if parts.last().is_none_or(|last| last.name != *part) {
            row += usize::from(column > 0);
            column = 0;
            parts.push(EmojiPart {
                name: (*part).into(),
                row: row as i32,
                parts: parts.len() as i32,
            });
        } else if column == COLUMNS {
            (row, column) = (row + 1, 0);
        }
        cells.push(EmojiCell {
            emoji: (*emoji).into(),
            name: words.split(' ').next().unwrap_or_default().into(),
            column: column as i32,
            row: row as i32,
            parts: parts.len() as i32,
        });
        column += 1;
    }
    Shown {
        cells,
        parts,
        rows: row + usize::from(column > 0),
    }
}

/// From one of them to another, `across` or `down`. Less than 0 is none, and then it goes to the first.
pub fn beside(cells: &[EmojiCell], at: i32, across: i32, down: i32) -> i32 {
    let last = cells.len() as i32 - 1;
    let Some(from) = usize::try_from(at).ok().and_then(|at| cells.get(at)) else {
        return if down > 0 { 0.min(last) } else { -1 };
    };
    if across != 0 {
        return (at + across).clamp(0, last);
    }
    // The nearest one in the next row: a part's last row may be short.
    let row = from.row + down;
    let there = cells.iter().enumerate().filter(|(_, one)| one.row == row);
    let nearest = there.min_by_key(|(_, one)| (one.column - from.column).abs());
    // Up from the first row is back to the words.
    nearest.map_or(if row < 0 { -1 } else { at }, |(at, _)| at as i32)
}

/// Another one was used: it's the first of them.
pub fn used(last: &mut Vec<String>, emoji: &str) {
    last.retain(|one| !xove_core::chat::same_emoji(one, emoji));
    last.insert(0, emoji.to_owned());
    last.truncate(RECENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emojis(shown: &Shown) -> Vec<&str> {
        shown.cells.iter().map(|one| one.emoji.as_str()).collect()
    }

    #[test]
    fn each_is_one_emoji_that_has_a_name_and_is_there_once() {
        let mut seen = std::collections::HashSet::new();
        for (_, emoji, words) in all() {
            assert!(xove_core::written::only_emojis(emoji), "{emoji}");
            assert_eq!(xove_core::rules::seen(emoji), 1, "{emoji}");
            assert!(!words.is_empty() && seen.insert(emoji), "{emoji}");
        }
        assert!(FIRST.iter().all(|one| seen.contains(one)));
    }

    #[test]
    fn they_go_in_rows_under_their_parts() {
        let shown = shown("", &[]);
        assert_eq!(shown.parts[0].name, "Recent");
        assert_eq!(shown.parts.len(), PARTS.len() + 1);
        for pair in shown.cells.windows(2) {
            let (one, next) = (&pair[0], &pair[1]);
            let beside = next.row == one.row && next.column == one.column + 1;
            let under = next.row == one.row + 1 && next.column == 0;
            assert!(beside || under);
        }
        assert!(shown.cells.iter().all(|one| (one.column as usize) < COLUMNS));
        assert_eq!(shown.cells.last().unwrap().row as usize + 1, shown.rows);
    }

    #[test]
    fn words_find_them_by_how_they_begin() {
        assert!(emojis(&shown("fire", &[])).contains(&"🔥"));
        assert!(emojis(&shown(" FIR ", &[])).contains(&"🔥"));
        assert_eq!(emojis(&shown("heart bro", &[])), ["🤎", "💔"]);
        assert!(emojis(&shown("🔥", &[])).contains(&"🔥"));
        let none = shown("zzzz", &[]);
        assert!(none.cells.is_empty() && none.parts.is_empty() && none.rows == 0);
    }

    #[test]
    fn the_last_ones_used_are_first() {
        let mut last = Vec::new();
        for emoji in ["🐙", "🔥", "🐙"] {
            used(&mut last, emoji);
        }
        assert_eq!(last, ["🐙", "🔥"]);
        let shown = shown("", &last);
        assert_eq!(emojis(&shown)[..3], ["🐙", "🔥", "👍"]);
        let recent = shown.cells.iter().filter(|one| one.parts == 1).count();
        assert_eq!(recent % COLUMNS, 0);
    }

    #[test]
    fn the_keyboard_goes_through_all_of_them() {
        let cells = shown("", &[]).cells;
        assert_eq!(beside(&cells, -1, 0, 1), 0);
        assert_eq!(beside(&cells, -1, 0, -1), -1);
        assert_eq!(beside(&cells, 3, 0, -1), -1, "back to the words");
        assert_eq!(beside(&cells, 0, -1, 0), 0);
        let (mut at, mut rows) = (0, 1);
        loop {
            let next = beside(&cells, at, 0, 1);
            if next == at {
                break;
            }
            assert_eq!(cells[next as usize].row, cells[at as usize].row + 1);
            (at, rows) = (next, rows + 1);
        }
        assert_eq!(rows, shown("", &[]).rows);
        assert_eq!(beside(&[], -1, 0, 1), -1);
    }
}
