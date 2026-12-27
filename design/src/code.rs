//! What a code field makes of what's typed or pasted. A code is 8 letters and digits, written `XXXX-XXXX` and kept
//! without its hyphen.

const LENGTH: usize = 8;
const HALF: usize = LENGTH / 2;

/// What's in the boxes after a change, and the box the caret goes to. An empty box between others is a space, so every
/// letter keeps its place. `old` is what was there, `new` what's in the field now, with the caret at this byte.
///
/// What's typed takes the place of what's in the box, and what's deleted leaves its box empty. A whole code pasted
/// anywhere fills them all, also from inside a sentence.
pub fn edited(old: &str, new: &str, caret: usize) -> (String, usize) {
    let (before, after) = new.split_at(new.floor_char_boundary(caret));
    // Where what comes after the caret was, and goes on being.
    let place = old.len().saturating_sub(after.len());
    let same = before
        .bytes()
        .zip(old.bytes().take(place))
        .take_while(|(new, old)| new == old);
    let (kept, added) = before.split_at(before.floor_char_boundary(same.count()));
    if let Some(code) = whole(added) {
        return (code, LENGTH);
    }
    let mut boxes = kept.to_owned() + &tidy(added);
    boxes.truncate(LENGTH);
    let caret = boxes.len();
    boxes.extend(std::iter::repeat_n(' ', place.saturating_sub(caret)));
    boxes.push_str(after.get(caret.saturating_sub(place)..).unwrap_or_default());
    boxes.truncate(LENGTH);
    (boxes.trim_end().into(), caret)
}

/// The code by itself. With an empty box, it's shorter.
pub fn code(boxes: &str) -> String {
    boxes.replace(' ', "")
}

/// What each box shows.
pub fn letters(boxes: &str) -> Vec<String> {
    let letters = boxes.chars();
    letters.map(|letter| letter.to_string().trim().into()).collect()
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
        for skipped in ["-", " ", "ç"] {
            assert_eq!(put("ABCD", 4..4, skipped), is("ABCD", 4));
            assert_eq!(put("ABCD", 2..2, skipped), is("ABCD", 2));
        }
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
    fn typing_takes_the_place_of_what_is_in_the_box() {
        assert_eq!(put("ABCD", 1..1, "x"), is("AXCD", 2));
        assert_eq!(put("ABBC", 2..2, "b"), is("ABBC", 3));
        assert_eq!(put("A CD", 1..1, "b"), is("ABCD", 2));
        assert_eq!(put("ABCDEFGH", 8..8, "x"), is("ABCDEFGH", 8));
    }

    #[test]
    fn a_part_goes_over_the_boxes_from_the_caret() {
        assert_eq!(put("ABGH", 2..2, "cd-ef"), is("ABCDEF", 6));
        assert_eq!(put("ABCDEFGH", 2..4, "xy"), is("ABXYEFGH", 4));
        assert_eq!(put("ABCDEFGH", 6..6, "xyz"), is("ABCDEFXY", 8));
    }

    #[test]
    fn what_is_deleted_leaves_its_box_empty_and_the_rest_in_place() {
        assert_eq!(put("ABCD", 2..3, ""), is("AB D", 2));
        assert_eq!(put("AABB", 1..2, ""), is("A BB", 1));
        assert_eq!(put("ABCDEFGH", 2..5, "x"), is("ABX  FGH", 3));
        assert_eq!(put("ABCD", 3..4, ""), is("ABC", 3));
        assert_eq!(put("ABCD", 0..4, ""), is("", 0));
    }

    #[test]
    fn the_code_skips_the_empty_boxes() {
        assert_eq!(code("AB  EFGH"), "ABEFGH");
        assert_eq!(letters("A B"), ["A", "", "B"]);
    }

    #[test]
    fn its_hyphen_is_only_for_reading() {
        let read = ["", "ABCD", "ABCDE", "ABCDEFGH"].map(written);
        assert_eq!(read, ["", "ABCD", "ABCD-E", "ABCD-EFGH"]);
    }
}
