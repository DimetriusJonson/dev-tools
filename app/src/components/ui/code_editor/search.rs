//! Search inside the editor text: case-insensitive literal matching with UTF-16 offsets.

/// All non-overlapping matches of `query` in `text`, as `[from, to)` UTF-16 ranges in
/// document order. An empty query matches nothing.
pub fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }

    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }

    // The haystack is the lowercased fold of the text: every char contributes its full
    // fold, so a char that folds to several units (e.g. `İ` → `i` + combining dot) can
    // match a query containing the same char. Each folded unit remembers the UTF-16
    // range of the char it came from, so a match maps back to real text offsets.
    let mut haystack: Vec<char> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut utf16 = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16();
        for lowered in ch.to_lowercase() {
            haystack.push(lowered);
            starts.push(utf16);
            ends.push(utf16 + len);
        }
        utf16 += len;
    }

    let mut matches = Vec::new();
    let mut i = 0usize;
    while i + needle.len() <= haystack.len() {
        if haystack[i..i + needle.len()].iter().eq(needle.iter()) {
            matches.push((starts[i], ends[i + needle.len() - 1]));
            i += needle.len();
        } else {
            i += 1;
        }
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_case_insensitive_non_overlapping_matches() {
        assert_eq!(find_matches("Hello hello HELLO", "hello"), vec![(0, 5), (6, 11), (12, 17)]);
    }

    #[test]
    fn offsets_are_utf16() {
        // The emoji is two UTF-16 units, so the match starts at 3 (not 2) and ends at 8.
        assert_eq!(find_matches("a\u{1F600}Hello", "hello"), vec![(3, 8)]);
    }

    #[test]
    fn empty_query_or_no_match_is_empty() {
        assert!(find_matches("text", "").is_empty());
        assert!(find_matches("text", "zzz").is_empty());
    }

    #[test]
    fn chars_that_fold_to_several_units_still_match() {
        // `İ` folds to `i` + a combining dot: an exact query for it must find it, and
        // the fold pair matches too.
        assert_eq!(find_matches("İstanbul", "İ"), vec![(0, 1)]);
        assert_eq!(find_matches("İstanbul", "i\u{0307}"), vec![(0, 1)]);
        // `ß` is already lowercase (its *uppercase* is `SS`), so it matches its own
        // query as-is.
        assert_eq!(find_matches("straße", "ß"), vec![(4, 5)]);
    }

    #[test]
    fn a_match_inside_a_folded_char_maps_to_the_whole_char() {
        // The query starts at the second unit of `İ`'s fold; the match still maps to
        // whole chars (the `İ` from offset 1 through the `b` at offset 3).
        assert_eq!(find_matches("aİb", "\u{0307}b"), vec![(1, 3)]);
        assert!(find_matches("İİ", "zz").is_empty());
    }
}
