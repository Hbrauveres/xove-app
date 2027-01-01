//! What a message is made of, for the screen: its links, and whether it's only emojis.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

/// With more than these, they're as small as words.
const FEW: usize = 6;

/// A link in a text: where it is, and what opens. What's shown is always what was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub at: Range<usize>,
    pub opens: Url,
}

/// The web addresses in it, and nothing else: no file, no other program.
pub fn links(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = starts(&text[from..]).map(|at| from + at) {
        let rest = &text[start..];
        let end = rest.find(|c: char| c.is_whitespace() || "<>\"".contains(c));
        let whole = without_its_end(&rest[..end.unwrap_or(rest.len())]);
        // At least past what it began with.
        from = start + whole.len().max("http".len());
        if let Ok(opens) = Url::parse(whole)
            && opens.has_host()
        {
            let at = start..start + whole.len();
            found.push(Link { at, opens });
        }
    }
    found
}

/// Where the next one begins: not in the middle of a word.
fn starts(text: &str) -> Option<usize> {
    let small = text.to_ascii_lowercase();
    let begins = |word: &str| {
        small.match_indices(word).map(|(at, _)| at).find(|at| {
            !small[..*at]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
        })
    };
    begins("http://").into_iter().chain(begins("https://")).min()
}

/// The full stop after an address ends the sentence, and a bracket that didn't open in it isn't its own.
fn without_its_end(mut link: &str) -> &str {
    while let Some(last) = link.chars().next_back() {
        let pairs = |open| link.matches(open).count() >= link.matches(last).count();
        let its_own = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '…' | '”' | '’' => false,
            ')' => pairs('('),
            ']' => pairs('['),
            '}' => pairs('{'),
            _ => true,
        };
        if its_own {
            break;
        }
        link = &link[..link.len() - last.len_utf8()];
    }
    link
}

/// A few emojis, and nothing else.
pub fn only_emojis(text: &str) -> bool {
    let mut all = text.graphemes(true).filter(|one| !one.trim().is_empty());
    let first = all.by_ref().take(FEW).collect::<Vec<_>>();
    !first.is_empty() && first.iter().all(|one| is_emoji(one)) && all.next().is_none()
}

/// One sign that's drawn as a picture.
fn is_emoji(sign: &str) -> bool {
    sign.chars().next().is_some_and(|first| match first {
        '\u{1F000}'..='\u{1FAFF}' => true,
        // A number in a box.
        '0'..='9' | '#' | '*' => sign.contains('\u{20E3}'),
        // These are text unless what follows says otherwise, but for the ones that are always pictures.
        '\u{A9}' | '\u{AE}' | '\u{203C}'..='\u{3299}' => {
            sign.contains('\u{FE0F}') || PICTURES.contains(&first)
        }
        _ => false,
    })
}

#[rustfmt::skip]
const PICTURES: [char; 52] = [
    '⌚', '⌛', '⏩', '⏪', '⏫', '⏬', '⏰', '⏳', '☔', '☕', '♈', '♉', '♊', '♋', '♌', '♍', '♎', '♏', '♐', '♑',
    '♒', '♓', '♿', '⚓', '⚡', '⚪', '⚫', '⚽', '⚾', '⛄', '⛅', '⛔', '⛪', '⛲', '⛳', '⛵', '⛺', '⛽', '✅', '✊',
    '✋', '✨', '❌', '❎', '❓', '❔', '❕', '❗', '➕', '➖', '⭐', '⭕',
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_what_was_written_without_what_ends_the_sentence() {
        for (text, shown) in [
            ("see https://xove.app/a?b=1#c.", vec!["https://xove.app/a?b=1#c"]),
            ("(HTTP://Xove.app), ok", vec!["HTTP://Xove.app"]),
            (
                "https://pt.wikipedia.org/wiki/Java_(ilha)!",
                vec!["https://pt.wikipedia.org/wiki/Java_(ilha)"],
            ),
            ("https://a.b\nhttps://c.d/é", vec!["https://a.b", "https://c.d/é"]),
            ("<https://a.b>\"https://c.d\"", vec!["https://a.b", "https://c.d"]),
            (
                "xhttps://a.b file:///c:/x javascript:alert(1) www.a.b https:// http://",
                vec![],
            ),
            ("nothing", vec![]),
        ] {
            let found = links(text);
            let found: Vec<_> = found.iter().map(|link| &text[link.at.clone()]).collect();
            assert_eq!(found, shown, "{text:?}");
        }
        assert_eq!(links("https://a.b/<é>")[0].opens.scheme(), "https");
    }

    #[test]
    fn a_few_emojis_alone_are_big() {
        for big in ["😂", "😂 😂\n🔥", "👩‍💻👍🏽", "❤️", "1️⃣", "⭐", "🇧🇷", "😂😂😂😂😂😂"]
        {
            assert!(only_emojis(big), "{big}");
        }
        for not in ["", " ", "a", "😂 a", "1", "✓", "❤", "é", "…", "😂😂😂😂😂😂😂"] {
            assert!(!only_emojis(not), "{not}");
        }
    }
}
