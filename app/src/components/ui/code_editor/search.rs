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

    // The haystack keeps the original chars (for their UTF-16 lengths) next to their
    // lowercased forms (for comparison), so a match reports offsets of the real text.
    let haystack: Vec<(char, char)> = text
        .chars()
        .flat_map(|ch| {
            let lowered: Vec<char> = ch.to_lowercase().collect();
            // Only single-char folds can align 1:1 with the needle; a char that folds to
            // several (e.g. `İ`) is compared as-is and simply never matches a fold.
            if lowered.len() == 1 { vec![(ch, lowered[0])] } else { vec![(ch, ch)] }
        })
        .collect();

    let mut matches = Vec::new();
    let mut utf16 = 0usize;
    let mut offsets: Vec<usize> = Vec::new();
    for (ch, _) in &haystack {
        offsets.push(utf16);
        utf16 += ch.len_utf16();
    }

    let mut i = 0usize;
    while i < haystack.len() {
        if haystack[i].1 == needle[0]
            && i + needle.len() <= haystack.len()
            && haystack[i..i + needle.len()].iter().zip(needle.iter()).all(|((_, h), n)| h == n)
        {
            let from = offsets[i];
            let to = offsets[i + needle.len() - 1] + haystack[i + needle.len() - 1].0.len_utf16();
            matches.push((from, to));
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
}
