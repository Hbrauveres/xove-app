//! What a name, an About, an account and a message may hold, checked while they're typed. The API checks them again and has the
//! last word: these are its rules (`NameRules`), in the web app's words.
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

pub const NAME_MAX: usize = 32;
pub const ABOUT_MAX: usize = 160;
pub const DESCRIPTION_MAX: usize = 80;
pub const REASON_MAX: usize = 200;
pub const HANDLE_MAX: usize = 64;
/// What a request to join may say.
const MESSAGE_MAX: usize = 500;
/// What's written to a room.
pub const CHAT_MAX: usize = 500;
pub const CHAT_LINES: usize = 10;
/// What's written on a profile.
pub const COMMENT_MAX: usize = 500;
const NAME_MIN: usize = 2;
const LINK_MAX: usize = 512;
/// An emoji can be made of a few. More than this for each character seen, and the API can't keep it.
const PARTS_OF_ONE: usize = 4;
/// Joins several emoji into one (👩‍💻): the only one that shows nothing and stays.
const JOINER: char = '\u{200D}';
/// They show nothing, and aren't spaces.
const BLANKS: [char; 6] = [
    '\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}', '\u{2800}', '\u{180E}',
];

pub const NAME_LENGTH: &str = "A name needs 2 to 32 characters.";
pub const NAME_ANGLES: &str = "A name can't have < or >.";
pub const NAME_UNSEEN: &str =
    "That name has characters Xovê can't show. Use letters, numbers, spaces, punctuation or emoji.";
pub const ABOUT_LONG: &str = "About holds up to 160 characters.";
pub const ABOUT_ANGLES: &str = "About can't have < or >.";
pub const ABOUT_UNSEEN: &str =
    "About has characters Xovê can't show. Use letters, numbers, spaces, punctuation or emoji.";
pub const DESCRIPTION_LONG: &str = "A description holds up to 80 characters.";
pub const REASON_LONG: &str = "A reason holds up to 200 characters.";
pub const DESCRIPTION_ANGLES: &str = "A description can't have < or >.";
pub const DESCRIPTION_UNSEEN: &str =
    "That description has characters Xovê can't show. Use letters, numbers, spaces, punctuation or emoji.";
pub const MESSAGE_LONG: &str = "A message holds up to 500 characters.";
pub const CHAT_EMPTY: &str = "A message needs some text.";
pub const CHAT_LINES_MANY: &str = "A message holds up to 10 lines.";
pub const COMMENT_EMPTY: &str = "A comment needs some text.";
pub const COMMENT_LONG: &str = "A comment holds up to 500 characters.";
pub const COMMENT_ANGLES: &str = "A comment can't have < or >.";
pub const COMMENT_UNSEEN: &str =
    "That comment has characters Xovê can't show. Use letters, numbers, spaces, punctuation or emoji.";
pub const HANDLE_NEEDED: &str = "Write your name there, up to 64 characters.";
pub const HANDLE_UNSEEN: &str = "That name has characters Xovê can't show.";
pub const LINK_HTTPS: &str = "Only https links, up to 512 characters.";

/// How many characters a person sees: an emoji is one.
pub fn seen(text: &str) -> usize {
    text.graphemes(true).count()
}

/// What's seen as the first letter of a word: an emoji of many parts is one.
pub fn first_seen(word: &str) -> &str {
    word.graphemes(true).next().unwrap_or_default()
}

/// How long a name is as it's kept.
pub fn name_length(typed: &str) -> usize {
    seen(&tidy_line(typed))
}

fn longer(text: &str, most: usize) -> bool {
    seen(text) > most || text.chars().count() > most * PARTS_OF_ONE
}

/// A line as it's kept: spaces side by side are one, and none is at its ends.
pub fn tidy_line(text: &str) -> String {
    let space = |c: char| c == '\t' || get_general_category(c) == GeneralCategory::SpaceSeparator;
    let words: Vec<_> = text.split(space).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// An About as it's kept: each line tidied, and no empty ones at its ends.
pub fn tidy_about(text: &str) -> String {
    let lines: Vec<_> = text.lines().map(tidy_line).collect();
    lines.join("\n").trim().to_owned()
}

/// Shows nothing or turns the text around. One that's newer than this list is left for the API to judge.
fn is_unseen(c: char) -> bool {
    use GeneralCategory::{Control, Format, LineSeparator, ParagraphSeparator, PrivateUse};
    c != JOINER
        && (BLANKS.contains(&c)
            || matches!(
                get_general_category(c),
                Control | Format | PrivateUse | LineSeparator | ParagraphSeparator
            ))
}

fn has_unseen(text: &str) -> bool {
    text.chars().any(is_unseen)
}

/// Any of the ways to end a line.
fn ends_line(c: char) -> bool {
    matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// What's written to a room, as the API passes it on, or what's wrong with it. What can't be seen is taken out, at most
/// one empty line stays between two others, and `<` and `>` are only text.
pub fn chat(typed: &str) -> Result<String, &'static str> {
    let stays = |c: &char| *c == '\t' || ends_line(*c) || !is_unseen(*c);
    let shown: String = typed.chars().filter(stays).collect();
    let lines: Vec<_> = shown
        .replace("\r\n", "\n")
        .split(ends_line)
        .map(tidy_line)
        .collect();
    let mut text = lines.join("\n").trim().to_owned();
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    if text.chars().all(|c| c == JOINER || c.is_whitespace()) {
        Err(CHAT_EMPTY)
    } else if longer(&text, CHAT_MAX) {
        Err(MESSAGE_LONG)
    } else if text.lines().count() > CHAT_LINES {
        Err(CHAT_LINES_MANY)
    } else {
        Ok(text)
    }
}

/// What's wrong with the message of a request to join. The API counts it in halves of a wide character, as Java does.
pub fn message(typed: &str) -> Option<&'static str> {
    (typed.trim().encode_utf16().count() > MESSAGE_MAX).then_some(MESSAGE_LONG)
}

/// What's wrong with a name, or nothing.
pub fn name(typed: &str) -> Option<&'static str> {
    let name = tidy_line(typed);
    if name.contains(['<', '>']) {
        Some(NAME_ANGLES)
    } else if has_unseen(&name) {
        Some(NAME_UNSEEN)
    } else {
        (seen(&name) < NAME_MIN || longer(&name, NAME_MAX)).then_some(NAME_LENGTH)
    }
}

/// What's wrong with a comment.
pub fn comment(typed: &str) -> Option<&'static str> {
    let comment = tidy_about(typed);
    if comment.is_empty() {
        Some(COMMENT_EMPTY)
    } else if comment.contains(['<', '>']) {
        Some(COMMENT_ANGLES)
    } else if has_unseen(&comment.replace('\n', "")) {
        Some(COMMENT_UNSEEN)
    } else {
        longer(&comment, COMMENT_MAX).then_some(COMMENT_LONG)
    }
}

/// How long an About or a comment is as it's kept.
pub fn about_length(typed: &str) -> usize {
    seen(&tidy_about(typed))
}

/// What's wrong with an About. It may be empty.
pub fn about(typed: &str) -> Option<&'static str> {
    let about = tidy_about(typed);
    if about.contains(['<', '>']) {
        Some(ABOUT_ANGLES)
    } else if has_unseen(&about.replace('\n', "")) {
        Some(ABOUT_UNSEEN)
    } else {
        longer(&about, ABOUT_MAX).then_some(ABOUT_LONG)
    }
}

/// What's wrong with what a room is for, in one line. It may be empty.
pub fn description(typed: &str) -> Option<&'static str> {
    let description = tidy_line(typed);
    if description.contains(['<', '>']) {
        Some(DESCRIPTION_ANGLES)
    } else if has_unseen(&description) {
        Some(DESCRIPTION_UNSEEN)
    } else {
        longer(&description, DESCRIPTION_MAX).then_some(DESCRIPTION_LONG)
    }
}

/// What's wrong with why someone is timed out or banned. It may be empty, and what can't be seen in it is taken out by the
/// API.
pub fn reason(typed: &str) -> Option<&'static str> {
    longer(&tidy_line(typed), REASON_MAX).then_some(REASON_LONG)
}

/// What's wrong with the name of an account somewhere else.
pub fn handle(typed: &str) -> Option<&'static str> {
    let handle = tidy_line(typed);
    if handle.contains(['<', '>']) || has_unseen(&handle) {
        Some(HANDLE_UNSEEN)
    } else {
        (handle.is_empty() || longer(&handle, HANDLE_MAX)).then_some(HANDLE_NEEDED)
    }
}

/// What's wrong with an account's link. It may be empty.
pub fn link(typed: &str) -> Option<&'static str> {
    let link = typed.trim();
    let good = link.is_empty()
        || link.starts_with("https://")
            && link.chars().count() <= LINK_MAX
            && !link.contains(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
            && Url::parse(link).is_ok_and(|url| url.has_host());
    (!good).then_some(LINK_HTTPS)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The web app's own cases (`name-check.util.test.ts`): the two never disagree.

    #[test]
    fn a_name_takes_any_language_and_emoji_and_counts_them_as_seen() {
        for good in ["Zé", "Мария 🎮", "👩‍💻👩‍💻", &"👩‍💻".repeat(32)] {
            assert_eq!(name(good), None, "{good}");
        }
        for (typed, wrong) in [
            ("V", NAME_LENGTH),
            ("  A  ", NAME_LENGTH),
            (&"a".repeat(33), NAME_LENGTH),
            ("<b>Ana", NAME_ANGLES),
            ("Ana\u{202E}moc", NAME_UNSEEN),
            ("Ana\u{200B}", NAME_UNSEEN),
            ("\u{3164}\u{3164}", NAME_UNSEEN),
        ] {
            assert_eq!(name(typed), Some(wrong), "{typed:?}");
        }
        assert_eq!(tidy_line("  Ana \u{A0}\t Lu  "), "Ana Lu");
        assert_eq!(seen("👩‍💻a"), 2);
    }

    #[test]
    fn an_about_may_be_empty_and_have_lines() {
        for good in ["", "Line one\nline two", &"a".repeat(160)] {
            assert_eq!(about(good), None);
        }
        assert_eq!(tidy_about(" a  \r\n  b \n\n"), "a\nb");
        assert_eq!(about(&"a".repeat(161)), Some(ABOUT_LONG));
        assert_eq!(about("a > b"), Some(ABOUT_ANGLES));
        assert_eq!(about("a\u{200B}b"), Some(ABOUT_UNSEEN));
    }

    #[test]
    fn a_rooms_description_is_one_line_and_may_be_empty() {
        for good in ["", "  ", "Anything, any night 🎮", &"a".repeat(80)] {
            assert_eq!(description(good), None, "{good}");
        }
        for (typed, wrong) in [
            (&*"a".repeat(81), DESCRIPTION_LONG),
            ("a > b", DESCRIPTION_ANGLES),
            ("a\u{200B}b", DESCRIPTION_UNSEEN),
            ("one\ntwo", DESCRIPTION_UNSEEN),
        ] {
            assert_eq!(description(typed), Some(wrong), "{typed:?}");
        }
    }

    #[test]
    fn a_reason_may_be_empty_and_holds_two_hundred() {
        for good in ["", "Spoilers <3", &"🎮".repeat(200)] {
            assert_eq!(reason(good), None, "{good}");
        }
        assert_eq!(reason(&"a".repeat(201)), Some(REASON_LONG));
    }

    #[test]
    fn an_account_needs_a_name_and_takes_only_an_https_link() {
        assert_eq!(handle("veres"), None);
        assert_eq!(handle("  "), Some(HANDLE_NEEDED));
        assert_eq!(handle("<veres>"), Some(HANDLE_UNSEEN));
        for good in ["", "https://twitch.tv/veres", " https://twitch.tv/veres "] {
            assert_eq!(link(good), None, "{good}");
        }
        let long = format!("https://twitch.tv/{}", "a".repeat(512));
        for bad in [
            "http://twitch.tv/veres",
            "javascript:alert(1)",
            "twitch.tv/veres",
            "https://",
            "https://twitch.tv/a b",
            &long,
        ] {
            assert_eq!(link(bad), Some(LINK_HTTPS), "{bad}");
        }
    }

    #[test]
    fn a_message_is_counted_as_the_api_counts_it() {
        assert_eq!(message(&format!("  {}\n", "a".repeat(500))), None);
        assert_eq!(message(&"a".repeat(501)), Some(MESSAGE_LONG));
        assert_eq!(message(&"🎮".repeat(251)), Some(MESSAGE_LONG));
    }

    #[test]
    fn what_is_written_to_a_room_is_tidied_as_the_api_does() {
        for (typed, kept) in [
            ("  oi  \t gente ", "oi gente"),
            (" a \r\n b\u{2028}c\u{B}d\n", "a\nb\nc\nd"),
            ("a\n\n \n\n\n\nb\n\nc", "a\n\nb\n\nc"),
            ("a\u{200B}b\u{202E}c\u{7}\u{3164}", "abc"),
            ("a\r\u{200B}\nb", "a\nb"),
            ("<b> 1 > 0 https://xove.app 👩‍💻", "<b> 1 > 0 https://xove.app 👩‍💻"),
        ] {
            assert_eq!(chat(typed).as_deref(), Ok(kept), "{typed:?}");
        }
        for nothing in ["", " \n\t ", "\u{200B}", "\u{200D} \u{200D}"] {
            assert_eq!(chat(nothing), Err(CHAT_EMPTY), "{nothing:?}");
        }
    }

    #[test]
    fn what_is_written_to_a_room_is_counted_as_seen_and_has_ten_lines() {
        let most = "👩‍💻".repeat(500);
        assert_eq!(chat(&format!(" {most}\n")).as_deref(), Ok(&*most));
        assert_eq!(chat(&"a".repeat(501)), Err(MESSAGE_LONG));
        let heavy = format!("a{}", "\u{301}".repeat(2000));
        assert_eq!(
            chat(&heavy),
            Err(MESSAGE_LONG),
            "one character, and too much to send"
        );
        let lines = ["a"; 10].join("\n");
        assert_eq!(chat(&format!("\n{lines}\n\n")).as_deref(), Ok(&*lines));
        assert_eq!(chat(&format!("{lines}\nb")), Err(CHAT_LINES_MANY));
    }

    #[test]
    fn what_the_api_cant_keep_is_refused_even_when_it_looks_short() {
        let heavy = format!("a{}", "\u{301}".repeat(100)).repeat(2);
        assert_eq!(name(&heavy), Some(NAME_LENGTH));
        assert_eq!(about(&heavy.repeat(4)), Some(ABOUT_LONG));
        assert_eq!(handle(&heavy.repeat(2)), Some(HANDLE_NEEDED));
    }

    #[test]
    fn a_comment_needs_text_and_counts_an_emoji_as_one() {
        for good in ["ok", "two\nlines", &"👩‍💻".repeat(500)] {
            assert_eq!(comment(good), None);
        }
        for (typed, wrong) in [
            (" \n ", COMMENT_EMPTY),
            ("a <b>", COMMENT_ANGLES),
            ("a\u{202E}b", COMMENT_UNSEEN),
            (&"a".repeat(501), COMMENT_LONG),
        ] {
            assert_eq!(comment(typed), Some(wrong));
        }
        assert_eq!(about_length(" 👩‍💻  a \n"), 3);
    }
}
