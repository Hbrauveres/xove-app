//! Names, letter by letter as they're seen.
use unicode_segmentation::UnicodeSegmentation;

/// The first letters of a name, or all of it when it has fewer. An emoji of many parts is one.
pub fn first(name: &str, many: i32) -> &str {
    let many = usize::try_from(many).unwrap_or(0);
    let end = name.grapheme_indices(true).nth(many);
    &name[..end.map_or(name.len(), |(at, _)| at)]
}

#[cfg(test)]
mod tests {
    use super::first;

    #[test]
    fn a_name_is_cut_between_letters_and_never_inside_one() {
        for (many, left) in [(-1, ""), (0, ""), (1, "É"), (2, "É👨‍👩‍👧"), (3, "É👨‍👩‍👧a"), (9, "É👨‍👩‍👧a")]
        {
            assert_eq!(first("É👨‍👩‍👧a", many), left, "{many}");
        }
    }
}
