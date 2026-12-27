//! What a code field makes of what's typed or pasted. A code is 8 letters and digits, written `XXXX-XXXX` and kept
//! without its hyphen.

const LENGTH: usize = 8;
const HALF: usize = LENGTH / 2;

/// The code after a change, and where the caret goes. `old` is the code before it, `new` what's in the field now, with
/// the caret at this byte.
///
/// A whole code pasted anywhere takes the place of what was there, also from inside a sentence. When it's full already,
/// what's typed takes the place of what follows.
pub fn edited(old: &str, new: &str, caret: usize) -> (String, usize) {
    let caret = new.floor_char_boundary(caret);
    let (before, after) = new.split_at(caret);
    let kept = old.len().saturating_sub(after.len());
    let same = before
        .bytes()
        .zip(old.bytes().take(kept))
        .take_while(|(new, old)| new == old);
    let added = &before[before.floor_char_boundary(same.count())..];
    if let Some(code) = whole(added) {
        return (code, LENGTH);
    }
    let mut code = tidy(before);
    code.truncate(LENGTH);
    let caret = code.len();
    let after = tidy(after);
    let over = (caret + after.len()).saturating_sub(LENGTH);
    code.push_str(&after[over..]);
    (code, caret)
}

/// Each letter by itself.
pub fn letters(code: &str) -> Vec<String> {
    code.chars().map(String::from).collect()
}

/// As it's written for people and screen readers.
pub fn written(code: &str) -> String {
    match code.split_at_checked(HALF) {
        Some((start, end)) if !end.is_empty() => format!("{start}-{end}"),
        _ => code.into(),
    }
}

fn tidy(text: &str) -> String {
    let known = text.chars().filter(char::is_ascii_alphanumeric);
    known.map(|letter| letter.to_ascii_uppercase()).collect()
}

/// A whole code in this text: one with its hyphen, or else all of it when that's just as long.
fn whole(text: &str) -> Option<String> {
    let words = text.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-');
    let hyphened = |word: &&str| {
        let halves: Vec<_> = word.trim_matches('-').split('-').map(str::len).collect();
        halves == [HALF, HALF]
    };
    let found = words.clone().find(hyphened).map(tidy);
    found.or_else(|| Some(tidy(text)).filter(|code| code.len() == LENGTH))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field holds `old`; this is put in place of its letters in `range`.
    fn put(old: &str, range: std::ops::Range<usize>, added: &str) -> (String, usize) {
        let new = format!("{}{added}{}", &old[..range.start], &old[range.end..]);
        edited(old, &new, range.start + added.len())
    }

    fn is(code: &str, caret: usize) -> (String, usize) {
        (code.into(), caret)
    }

    #[test]
    fn typing_goes_in_capitals_and_skips_what_no_code_has() {
        assert_eq!(put("", 0..0, "k"), is("K", 1));
        assert_eq!(put("ABCD", 4..4, "-"), is("ABCD", 4));
        assert_eq!(put("ABCD", 4..4, "ç"), is("ABCD", 4));
        assert_eq!(put("ABEF", 2..2, "c"), is("ABCEF", 3));
    }

    #[test]
    fn a_whole_code_can_be_pasted_in_any_shape() {
        for pasted in [
            "k7qm-2xpa",
            "K7QM2XPA",
            " K7QM 2XPA\n",
            "Your code: K7QM-2XPA, welcome",
            "K7QM–2XPA",
        ] {
            assert_eq!(put("", 0..0, pasted), is("K7QM2XPA", 8), "{pasted}");
        }
    }

    #[test]
    fn a_whole_code_takes_the_place_of_what_was_there() {
        assert_eq!(put("ABC", 3..3, "k7qm-2xpa"), is("K7QM2XPA", 8));
        assert_eq!(put("ABCDEFGH", 2..2, "k7qm-2xpa"), is("K7QM2XPA", 8));
        assert_eq!(put("ABCDEFGH", 0..8, "ABCDEFGX"), is("ABCDEFGX", 8));
    }

    #[test]
    fn a_part_goes_in_where_the_caret_is() {
        assert_eq!(put("ABGH", 2..2, "cd-ef"), is("ABCDEFGH", 6));
        assert_eq!(put("ABCDEFGH", 2..4, "xy"), is("ABXYEFGH", 4));
    }

    #[test]
    fn when_its_full_typing_goes_over_what_follows() {
        assert_eq!(put("ABCDEFGH", 2..2, "x"), is("ABXDEFGH", 3));
        assert_eq!(put("ABCDEFGH", 8..8, "x"), is("ABCDEFGH", 8));
    }

    #[test]
    fn deleting_brings_the_rest_closer() {
        assert_eq!(edited("ABCD", "ABD", 2), is("ABD", 2));
        assert_eq!(edited("AABB", "ABB", 1), is("ABB", 1));
        assert_eq!(edited("ABCD", "", 0), is("", 0));
    }

    #[test]
    fn its_hyphen_is_only_for_reading() {
        let read = ["", "ABCD", "ABCDE", "ABCDEFGH"].map(written);
        assert_eq!(read, ["", "ABCD", "ABCD-E", "ABCD-EFGH"]);
    }
}
