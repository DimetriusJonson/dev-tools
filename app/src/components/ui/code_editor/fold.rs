//! Foldable regions of a document and the projection of the collapsed view.
//!
//! A fold is an inclusive range of document lines (`start..=end`) that can be collapsed:
//! while collapsed, the lines `start + 1..=end` leave the view and a single marker line —
//! one [`FOLD_MARKER`] character — stands in for them. Only `xml`/`html` and `json` fold;
//! any other language reports no folds.
//!
//! The model always keeps the full document; the view is derived from it. A commit of the
//! textarea value maps the edited view back to the document by splicing the hidden lines
//! at the marker lines ([`expand`]); when the edit broke the marker structure the text is
//! taken as-is, which unfolds everything. There is no caret mapping.

use super::model::TextModel;

/// Stands in for a collapsed fold inside the textarea's value. It sits in the Unicode
/// private use area, so it never collides with document text.
pub const FOLD_MARKER: char = '\u{E000}';

/// The marker line as it appears in the textarea's value: exactly one [`FOLD_MARKER`].
const MARKER_LINE: &str = "\u{E000}";

/// One foldable region: document lines `start..=end` (inclusive). Regions with
/// `start == end` fold nothing and are never produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fold {
    pub start: usize,
    pub end: usize,
    pub collapsed: bool,
}

impl Fold {
    fn new(start: usize, end: usize) -> Option<Self> {
        (end > start).then_some(Self { start, end, collapsed: false })
    }

    /// The document lines the fold hides while collapsed.
    pub fn hidden(&self) -> std::ops::RangeInclusive<usize> {
        (self.start + 1)..=self.end
    }
}

/// Whether `lang` offers folding at all.
pub fn supports(lang: &str) -> bool {
    matches!(lang, "xml" | "html" | "json")
}

/// The foldable regions of `text`: opening constructs matched to closing counterparts,
/// spanning more than one line, with at most one fold per start line (the one reaching
/// furthest wins, so the view has exactly one marker per collapsed fold). Sorted by start.
pub fn compute(text: &str, lang: &str) -> Vec<Fold> {
    if !supports(lang) {
        return Vec::new();
    }
    let mut folds = if lang == "json" { json(text) } else { xml(text) };
    // One fold per start line: sort so the furthest-reaching fold of a start comes first.
    folds.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut out: Vec<Fold> = Vec::with_capacity(folds.len());
    for fold in folds {
        if out.last().is_none_or(|last: &Fold| last.start != fold.start) {
            out.push(fold);
        }
    }
    out
}

/// Collapses the fold starting at line `line`, or expands it when it is already
/// collapsed; returns whether a fold was found. A line hosting no fold changes nothing
/// and returns `false`.
pub fn toggle(folds: &mut Vec<Fold>, start: usize) -> bool {
    match folds.iter_mut().find(|f| f.start == start) {
        Some(fold) => {
            fold.collapsed = !fold.collapsed;
            true
        }
        None => false,
    }
}

/// Whether any fold is collapsed, i.e. the view differs from the document.
pub fn any_collapsed(folds: &[Fold]) -> bool {
    folds.iter().any(|f| f.collapsed)
}

/// The collapsed folds that actually show in the view, in view order: a collapsed fold
/// nested inside another collapsed fold's hidden region has no marker of its own there.
fn visible_collapsed(folds: &[Fold]) -> Vec<&Fold> {
    let mut out: Vec<&Fold> = Vec::new();
    // The first line hidden by the previous visible collapsed fold: a fold whose start
    // falls inside that region is nested within it and has no marker of its own.
    let mut hidden_until = 0usize;
    for fold in folds {
        if fold.collapsed && (out.is_empty() || fold.start > hidden_until) {
            out.push(fold);
            hidden_until = fold.end + 1;
        }
    }
    out
}

// --------------------------------------------------------------------------- projection

/// One entry of the overlay plan: a painted document line, a line hidden by a collapsed
/// fold (lexed for state, not painted), or the marker line standing in for a collapsed
/// fold's start and hidden lines — one painted row for the whole fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewLine {
    Doc(usize),
    Hidden(usize),
    /// The fold's start and end line: the marker paints the start line, an ellipsis and
    /// the closing tag in its single row.
    Marker(usize, usize),
}

/// The overlay plan for `folds`: a [`ViewLine::Marker`] replaces each visible collapsed
/// fold's lines with its single row, the fold's other lines become [`ViewLine::Hidden`]
/// (lexed for state, not painted), every other line is [`ViewLine::Doc`]. Returns `None`
/// when nothing is collapsed (the view is the document).
pub fn view_plan(folds: &[Fold], line_count: usize) -> Option<Vec<ViewLine>> {
    if !any_collapsed(folds) {
        return None;
    }
    let mut plan = Vec::with_capacity(line_count);
    let mut i = 0usize;
    while i < line_count {
        if let Some(fold) = fold_at(folds, i).filter(|f| f.collapsed) {
            plan.push(ViewLine::Marker(fold.start, fold.end));
            for hidden in fold.hidden() {
                plan.push(ViewLine::Hidden(hidden));
            }
            i = fold.end + 1;
        } else {
            plan.push(ViewLine::Doc(i));
            i += 1;
        }
    }
    Some(plan)
}

/// The fold starting at document line `line`, if any. Folds are sorted by start with one
/// per start line, so a binary search finds it.
fn fold_at(folds: &[Fold], line: usize) -> Option<Fold> {
    folds.binary_search_by(|f| f.start.cmp(&line)).ok().map(|idx| folds[idx])
}

/// The view row of every fold whose start line is visible in the view: `(row, start)`
/// pairs. A fold hidden inside another collapsed fold has no row — its start line is not
/// painted and carries no button.
pub fn fold_rows(folds: &[Fold], line_count: usize) -> Vec<(usize, usize)> {
    let mut rows = Vec::new();
    let mut row = 0usize;
    let mut i = 0usize;
    while i < line_count {
        if let Some(fold) = fold_at(folds, i) {
            rows.push((row, fold.start));
            if fold.collapsed {
                row += 1; // the fold's single marker row
                i = fold.end + 1;
            } else {
                row += 1;
                i += 1;
            }
        } else {
            row += 1;
            i += 1;
        }
    }
    rows
}

/// The textarea's view text for `folds`: visible document lines plus one marker line per
/// collapsed fold. `None` when nothing is collapsed and the document text stands as-is.
pub fn project(model: &TextModel, folds: &[Fold]) -> Option<String> {
    let plan = view_plan(folds, model.line_count())?;
    let mut out = String::with_capacity(model.text().len());
    let mut first = true;
    for entry in plan {
        match entry {
            ViewLine::Doc(i) => {
                if !first {
                    out.push('\n');
                }
                first = false;
                out.push_str(model.line_text(i));
            }
            ViewLine::Marker(..) => {
                if !first {
                    out.push('\n');
                }
                first = false;
                out.push(FOLD_MARKER);
            }
            ViewLine::Hidden(_) => {}
        }
    }
    Some(out)
}

/// Maps an edited view back to the document: the hidden lines of the collapsed folds are
/// spliced in at the marker lines. `None` when the marker lines no longer match the
/// collapsed folds one-for-one — the edit broke the structure, and the caller takes the
/// text as-is (which unfolds everything).
pub fn expand(model: &TextModel, folds: &[Fold], view: &str) -> Option<String> {
    let collapsed = visible_collapsed(folds);
    if collapsed.is_empty() {
        return Some(view.to_owned());
    }
    let view_lines: Vec<&str> = view.split('\n').collect();
    let markers = view_lines.iter().filter(|l| *l == &MARKER_LINE).count();
    if markers != collapsed.len() {
        return None;
    }

    let mut out = String::with_capacity(view.len());
    let mut first = true;
    let mut next = 0usize;
    for line in view_lines {
        if line == MARKER_LINE {
            let fold = collapsed[next];
            next += 1;
            // The marker stands for the whole fold: its start line and the hidden lines.
            for hidden in fold.start..=fold.end {
                if !first {
                    out.push('\n');
                }
                first = false;
                out.push_str(model.line_text(hidden));
            }
        } else {
            if !first {
                out.push('\n');
            }
            first = false;
            out.push_str(line);
        }
    }
    Some(out)
}

/// The document text a copy or cut of the textarea's selection must carry: every visible
/// document line as-is, and each marker line yields the hidden lines of its collapsed
/// fold, so the clipboard carries source text, never a [`FOLD_MARKER`]. `start` and
/// `end` are UTF-16 code unit offsets into the view text (the textarea's value, the unit
/// `selection_start`/`selection_end` report). `None` when nothing is collapsed: the view
/// then *is* the document and the browser's default copy is already correct.
pub fn selection_text(model: &TextModel, folds: &[Fold], start: usize, end: usize) -> Option<String> {
    if !any_collapsed(folds) {
        return None;
    }
    let plan = view_plan(folds, model.line_count())?;

    // The whole view selected: the document text stands as-is. `project` joins the view
    // lines with `\n`, so the view's UTF-16 length is the content plus the breaks.
    let breaks = plan.iter().filter(|e| !matches!(e, ViewLine::Hidden(_))).count();
    let view_len = plan
        .iter()
        .map(|entry| match entry {
            ViewLine::Doc(i) => model.line_text(*i).encode_utf16().count(),
            ViewLine::Marker(..) => 1,
            ViewLine::Hidden(_) => 0,
        })
        .sum::<usize>()
        + breaks.saturating_sub(1);
    if start == 0 && end >= view_len {
        return Some(model.text().to_owned());
    }

    let mut out: Vec<&str> = Vec::new();
    let mut offset = 0usize; // the UTF-16 offset of the current view line's first char
    for entry in plan {
        match entry {
            ViewLine::Doc(i) => {
                let text = model.line_text(i);
                let width = text_width(text);
                if offset < end && start < offset + width {
                    let from = start.saturating_sub(offset);
                    let to = (end - offset).min(width);
                    out.push(utf16_slice(text, from, to));
                }
                offset += width + 1; // the content and its line break
            }
            ViewLine::Marker(line_start, line_end) => {
                if offset < end && start < offset + 1 {
                    // The marker stands for the whole fold: start line and hidden lines.
                    for line in line_start..=line_end {
                        out.push(model.line_text(line));
                    }
                }
                offset += 2; // the marker char and its line break
            }
            ViewLine::Hidden(_) => {} // hidden content is unreachable in the view
        }
    }
    Some(out.join("\n"))
}

/// The `start..end` UTF-16 code unit range of `text` removed; offsets clamp to the text's
/// ends and may be given in either order. A cut cancels the browser's default removal, so
/// the collapsed view is edited here instead.
pub fn remove_view_range(text: &str, start: usize, end: usize) -> String {
    let (from, to) = (start.min(end), end.max(start));
    let from_byte = utf16_to_byte(text, from);
    let to_byte = utf16_to_byte(text, to);
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..from_byte]);
    out.push_str(&text[to_byte..]);
    out
}

/// The closing tag of `line`'s first opening tag — `</a>` — or `None` when the line
/// carries no opening tag (a JSON object fold, a comment, malformed input). The marker
/// row paints it after the ellipsis, in the tag colour.
pub fn close_tag(line: &str) -> Option<String> {
    for (pos, ch) in line.char_indices() {
        if ch != '<' {
            continue;
        }
        if let Some((Some(_), name, false, _)) = scan_tag(line, pos) {
            if name.is_empty() {
                continue; // not a tag: a comment, a PI, a doctype
            }
            return Some(format!("</{name}>"));
        }
    }
    None
}

/// The closing bracket of a JSON fold's end line — `}` or `]` — or `None` when the end
/// line doesn't close with one (malformed input). A trailing comma after the bracket is
/// not part of it. The marker row paints the bracket after the ellipsis.
pub fn json_close(end_line: &str) -> Option<char> {
    let trimmed = end_line.trim_end();
    let trimmed = trimmed.strip_suffix(',').unwrap_or(trimmed).trim_end();
    match trimmed.chars().last() {
        Some(c @ ('}' | ']')) => Some(c),
        _ => None,
    }
}

/// The UTF-16 code unit width of `text`.
fn text_width(text: &str) -> usize {
    text.chars().map(|c| if u32::from(c) > 0xFFFF { 2 } else { 1 }).sum()
}

/// The `from..end` UTF-16 code unit range of `text` as a `&str`; out-of-range offsets
/// clamp to the text's ends.
fn utf16_slice(text: &str, from: usize, end: usize) -> &str {
    let from_byte = utf16_to_byte(text, from);
    let end_byte = utf16_to_byte(text, end);
    &text[from_byte.min(end_byte)..end_byte.max(from_byte)]
}

/// The byte offset of the char that starts at UTF-16 offset `target`, clamped to the text.
fn utf16_to_byte(text: &str, target: usize) -> usize {
    let mut unit = 0usize;
    for (idx, ch) in text.char_indices() {
        if unit >= target {
            return idx;
        }
        unit += if u32::from(ch) > 0xFFFF { 2 } else { 1 };
    }
    text.len()
}

// --------------------------------------------------------------------------- xml / html

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.')
}

/// Scans the tag starting at `line[start]` and returns `(end, name, closing, open_quote)`:
/// `end` is the offset just past the `>` that closes the tag, or `None` when the tag does
/// not close on this line; `open_quote` is the quote character left open at the end of the
/// line (only meaningful when `end` is `None`). Quote-aware, so an attribute value
/// containing `>` does not end the tag. `None` when the `<` at `start` opens no tag.
fn scan_tag(line: &str, start: usize) -> Option<(Option<usize>, &str, bool, Option<u8>)> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut j = start + 1;

    let closing = j < len && bytes[j] == b'/';
    if closing {
        j += 1;
    }
    let name_start = j;
    while j < len && is_name_byte(bytes[j]) {
        j += 1;
    }
    if j == name_start {
        return None; // `<` followed by no name: not a tag.
    }
    let name = &line[name_start..j];

    while j < len {
        match bytes[j] {
            b'"' | b'\'' => {
                let quote = bytes[j];
                j += 1;
                while j < len && bytes[j] != quote {
                    j += 1;
                }
                if j == len {
                    return Some((None, name, closing, Some(quote)));
                }
                j += 1;
            }
            b'>' => return Some((Some(j + 1), name, closing, None)),
            _ => j += 1,
        }
    }
    Some((None, name, closing, None))
}

/// Opening tags matched to closing tags, plus multi-line `<!--` comments. A tag whose `>`
/// lands on a later line (attributes wrapped across lines) is tracked across the lines it
/// spans: `open_tag` holds its name, the line it started on and whether it closes, and
/// `in_quote` the attribute quote left open at a line break.
fn xml(text: &str) -> Vec<Fold> {
    let mut folds = Vec::new();
    let mut stack: Vec<(&str, usize)> = Vec::new();
    let mut in_comment = false;
    let mut comment_start = 0usize;
    let mut open_tag: Option<(&str, usize, bool)> = None;
    let mut in_quote: Option<u8> = None;

    for (line_idx, line) in text.split('\n').enumerate() {
        let len = line.len();
        let bytes = line.as_bytes();
        let mut i = 0usize;

        // A tag opened on an earlier line resumes here: scan for its `>`, quote-aware.
        if let Some((name, start, closing)) = open_tag {
            while i < len {
                let b = bytes[i];
                match in_quote {
                    Some(quote) => {
                        if b == quote {
                            in_quote = None;
                        }
                    }
                    None => {
                        if b == b'>' {
                            open_tag = None;
                            if closing {
                                if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                                    let (_, opener) = stack.remove(pos);
                                    push(&mut folds, opener, line_idx);
                                }
                            } else if !(i > 0 && bytes[i - 1] == b'/') {
                                stack.push((name, start));
                            }
                            i += 1;
                            break;
                        } else if matches!(b, b'"' | b'\'') {
                            in_quote = Some(b);
                        }
                    }
                }
                i += 1;
            }
            if open_tag.is_some() {
                continue; // still open: the rest of the line belongs to the tag
            }
        }

        while i < len {
            if in_comment {
                match line[i..].find("-->") {
                    Some(rel) => {
                        push(&mut folds, comment_start, line_idx);
                        in_comment = false;
                        i += rel + 3;
                    }
                    None => break,
                }
                continue;
            }

            let rest = &line[i..];
            if rest.starts_with("<!--") {
                match rest[4..].find("-->") {
                    Some(rel) => i += 4 + rel + 3, // same-line comment: folds nothing
                    None => {
                        in_comment = true;
                        comment_start = line_idx;
                        break;
                    }
                }
            } else if rest.starts_with("<![CDATA[") {
                match rest[9..].find("]]>") {
                    Some(rel) => i += 9 + rel + 3,
                    None => break,
                }
            } else if rest.starts_with("<?") || rest.starts_with("<!") {
                // Processing instruction / doctype: skip to its `>`.
                match rest.find('>') {
                    Some(rel) => i += rel + 1,
                    None => break,
                }
            } else if rest.starts_with('<')
                && rest.len() > 1
                && (is_name_byte(rest.as_bytes()[1]) || rest.as_bytes()[1] == b'/')
            {
                match scan_tag(line, i) {
                    Some((Some(end), name, closing, _)) => {
                        let self_closing = end >= 2 && line[end - 2..end] == *"/>";
                        if closing {
                            // Pop to a matching name; an unmatched closer is ignored.
                            if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                                let (_, start) = stack.remove(pos);
                                push(&mut folds, start, line_idx);
                            }
                        } else if !self_closing {
                            stack.push((name, line_idx));
                        }
                        i = end;
                        in_quote = None;
                    }
                    Some((None, name, closing, quote)) => {
                        // The tag spans lines: resume on the next one.
                        open_tag = Some((name, line_idx, closing));
                        in_quote = quote;
                        break;
                    }
                    None => break, // `<` opens no tag here
                }
            } else {
                // Text: step to the next `<`; a lone `<` opens nothing and steps over.
                match rest.find('<') {
                    Some(rel) if rel > 0 => i += rel,
                    Some(_) => i += 1,
                    None => break,
                }
            }
        }
    }

    folds
}

// --------------------------------------------------------------------------- json

/// `{`/`[` openers matched to their closers, string-aware (a `"` toggles string state,
/// `\` escapes the next byte), so braces inside strings never fold.
fn json(text: &str) -> Vec<Fold> {
    let mut folds = Vec::new();
    let mut stack: Vec<(u8, usize)> = Vec::new();
    // A string value left open at a line break (a formatted document never has one, but a
    // hand-wrapped one may); its closing quote is looked for on the following lines.
    let mut in_string = false;

    for (line_idx, line) in text.split('\n').enumerate() {
        let bytes = line.as_bytes();
        let mut i = 0usize;

        if in_string {
            // Resume the string opened on an earlier line: scan for its closing quote.
            while i < bytes.len() {
                match bytes[i] {
                    b'\\' => i += 2,
                    b'"' => {
                        in_string = false;
                        i += 1;
                        break;
                    }
                    _ => i += 1,
                }
            }
            if in_string {
                continue; // the string is still open: the rest of the line is its content
            }
        }

        while i < bytes.len() {
            match bytes[i] {
                b'"' => {
                    let mut j = i + 1;
                    let mut closed = false;
                    while j < bytes.len() {
                        match bytes[j] {
                            b'\\' if j + 1 < bytes.len() => j += 2,
                            b'"' => {
                                j += 1;
                                closed = true;
                                break; // the closing quote: stop here, the line continues
                            }
                            _ => j += 1,
                        }
                    }
                    if !closed {
                        in_string = true; // the string runs past the end of the line
                    }
                    i = j;
                }
                b'{' | b'[' => {
                    stack.push((bytes[i], line_idx));
                    i += 1;
                }
                b'}' | b']' => {
                    let want = if bytes[i] == b'}' { b'{' } else { b'[' };
                    if stack.last().is_some_and(|(opener, _)| *opener == want) {
                        let (_, start) = stack.pop().unwrap();
                        push(&mut folds, start, line_idx);
                    }
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }

    folds
}

fn push(folds: &mut Vec<Fold>, start: usize, end: usize) {
    if let Some(fold) = Fold::new(start, end) {
        folds.push(fold);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(start: usize, end: usize) -> Fold {
        Fold { start, end, collapsed: false }
    }

    #[test]
    fn only_xml_html_and_json_fold() {
        assert!(supports("xml") && supports("html") && supports("json"));
        assert!(!supports("rust"));
        assert!(compute("<a>\n</a>", "text").is_empty());
    }

    #[test]
    fn xml_matches_open_and_close_tags() {
        let text = "<?xml version=\"1.0\"?>\n<root>\n  <child/>\n  text\n</root>";
        let folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 4)]);
    }

    #[test]
    fn xml_self_closing_tags_never_fold() {
        assert!(compute("<a/>\n<b/>\n", "xml").is_empty());
    }

    #[test]
    fn xml_comments_fold_when_they_span_lines() {
        let folds = compute("a\n<!-- one\ntwo -->\nx", "xml");
        assert_eq!(folds_of(&folds), vec![(1, 2)]);
    }

    #[test]
    fn one_fold_per_start_line() {
        // `<a>` and `<b>` both open on line 0; only the outer fold survives, reaching
        // furthest (its `</a>` on line 3).
        let folds = compute("<a><b>\nx\n</b>\n</a>", "xml");
        assert_eq!(folds_of(&folds), vec![(0, 3)]);
    }

    #[test]
    fn xml_attribute_values_may_contain_gt() {
        let text = "<Workbook xmlns=\"a>b\">\n  <a/>\n</Workbook>";
        assert_eq!(folds_of(&compute(text, "xml")), vec![(0, 2)]);
    }

    #[test]
    fn xml_tags_spanning_lines_fold() {
        // Attributes wrapped across lines: the tag opens on line 0 and its `>` lands on
        // line 4; the fold must still match it to its closer.
        let text = "<Workbook xmlns=\"urn:a\"\n xmlns:b=\"urn:b\"\n xmlns:c=\"urn:c\"\n xmlns:d=\"urn:d\"> \n<test>\n</test>\n</Workbook>";
        assert_eq!(folds_of(&compute(text, "xml")), vec![(0, 6), (4, 5)]);
    }

    #[test]
    fn xml_multiline_self_closing_tag_folds_nothing() {
        let text = "<a x=\"1\n\"/>\n<b>\n</b>";
        assert_eq!(folds_of(&compute(text, "xml")), vec![(2, 3)]);
    }

    #[test]
    fn json_matches_braces_and_ignores_string_braces() {
        let text = "{\n  \"a\": [1, \"}\"],\n  \"n\": 1\n}";
        assert_eq!(folds_of(&compute(text, "json")), vec![(0, 3)]);
    }

    #[test]
    fn json_bracket_after_key_string_folds() {
        // The scanner must stop at the closing quote of the key: the `[` that follows it
        // on the same line opens a fold.
        let text = "{\n  \"recordings\": [\n    1\n  ]\n}";
        assert_eq!(folds_of(&compute(text, "json")), vec![(0, 4), (1, 3)]);
    }

    #[test]
    fn json_string_spanning_lines_hides_brackets() {
        // A string value wrapped across lines: brackets inside it are string content.
        let text = "{\n  \"a\": \"x[\n  ]\",\n  \"b\": 1\n}";
        assert_eq!(folds_of(&compute(text, "json")), vec![(0, 4)]);
    }

    fn folds_of(folds: &[Fold]) -> Vec<(usize, usize)> {
        folds.iter().map(|f| (f.start, f.end)).collect()
    }

    #[test]
    fn toggle_and_any_collapsed() {
        let mut folds = vec![fold(0, 2), fold(3, 5)];
        assert!(!any_collapsed(&folds));
        assert!(toggle(&mut folds, 0));
        assert!(any_collapsed(&folds));
        // Toggling again expands the fold; a line hosting no fold changes nothing.
        assert!(toggle(&mut folds, 0));
        assert!(!any_collapsed(&folds));
        assert!(!toggle(&mut folds, 99));
    }

    #[test]
    fn project_and_expand_round_trip() {
        let text = "<?xml version=\"1.0\"?>\n<root>\n  <child/>\n  text\n</root>\n";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 4)]);

        // Nothing collapsed: the plan is absent and the document is its own view.
        assert!(view_plan(&folds, model.line_count()).is_none());
        assert_eq!(expand(&model, &folds, text).as_deref(), Some(text));

        folds[0].collapsed = true;
        let plan = view_plan(&folds, model.line_count()).unwrap();
        assert_eq!(
            plan,
            vec![
                ViewLine::Doc(0),
                // The fold's one row: its start line paints with the marker appended.
                ViewLine::Marker(1, 4),
                ViewLine::Hidden(2),
                ViewLine::Hidden(3),
                ViewLine::Hidden(4),
                ViewLine::Doc(5),
            ]
        );
        let view = project(&model, &folds).unwrap();
        assert_eq!(view.matches(FOLD_MARKER).count(), 1);
        assert_eq!(expand(&model, &folds, &view).unwrap(), text);
    }

    #[test]
    fn nested_collapsed_folds_show_one_marker() {
        let text = "<a>\n<b>\nx\n</b>\n</a>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        // Collapse the inner fold first, then the outer one: the inner start line is
        // hidden, so only the outer marker reaches the view.
        folds[1].collapsed = true;
        folds[0].collapsed = true;
        let view = project(&model, &folds).unwrap();
        assert_eq!(view.matches(FOLD_MARKER).count(), 1);
        // The edit still round-trips: the hidden lines come back from the model.
        assert_eq!(expand(&model, &folds, &view).unwrap(), text);
    }

    #[test]
    fn broken_marker_structure_takes_the_text_as_is() {
        let text = "a\nb\nc";
        let model = TextModel::new(text);
        let folds = vec![Fold { start: 0, end: 2, collapsed: true }];
        // A deleted marker: the marker count no longer matches the collapsed folds.
        assert_eq!(expand(&model, &folds, "a\nc"), None);
        // A marker the user typed next to is no longer a marker line.
        assert_eq!(expand(&model, &folds, "ax\nb\nc"), None);
    }

    #[test]
    fn expand_splices_hidden_lines_at_markers() {
        let text = "a\nb\nc\nrest";
        let model = TextModel::new(text);
        let folds = vec![Fold { start: 0, end: 2, collapsed: true }];
        // The fold's one view row is the marker; it expands back to lines 0..=2.
        assert_eq!(expand(&model, &folds, "\u{E000}\nrest").unwrap(), text);
    }

    #[test]
    fn selection_text_yields_source_never_markers() {
        let text = "head\n<a>\nmid\n</a>\ntail";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);

        // Nothing collapsed: the view is the document and the browser's default copy
        // is already correct.
        assert!(selection_text(&model, &folds, 0, 10).is_none());

        folds[0].collapsed = true;
        let view = project(&model, &folds).unwrap();
        assert!(view.contains(FOLD_MARKER));
        let view_len = view.encode_utf16().count();

        // Select-all copy: the full document, never the marker.
        let full = selection_text(&model, &folds, 0, view_len).unwrap();
        assert_eq!(full, text);

        // A selection over the marker line yields the fold's whole source range.
        let marker_at = view.find(FOLD_MARKER).unwrap();
        let hidden = selection_text(&model, &folds, marker_at, marker_at + 1).unwrap();
        assert_eq!(hidden, "<a>\nmid\n</a>");
        assert!(!hidden.contains(FOLD_MARKER));

        // A selection ending inside a line slices that line from the selection's start.
        assert_eq!(selection_text(&model, &folds, 1, 4).unwrap(), "ead");
    }

    #[test]
    fn remove_view_range_drops_the_utf16_span() {
        // Plain removal; offsets clamp to the text's ends.
        assert_eq!(remove_view_range("hello world", 6, 11), "hello ");
        assert_eq!(remove_view_range("hello", 0, 99), "");
        // Reversed offsets remove the same span.
        assert_eq!(remove_view_range("hello world", 11, 6), "hello ");
        // Surrogate pairs count as two units and are never split: the pair occupies
        // units 1..3 and removing exactly that span takes the one char.
        assert_eq!(remove_view_range("a😀x", 1, 3), "ax");
        assert_eq!(remove_view_range("a😀x", 0, 1), "😀x");
        // An empty span removes nothing.
        assert_eq!(remove_view_range("abc", 1, 1), "abc");
    }

    #[test]
    fn close_tag_extracts_the_opening_tags_closing_pair() {
        // A namespaced element: the closing tag travels with the opening one.
        assert_eq!(close_tag("<ns2:EndUserData attr=\"1\">"), Some("</ns2:EndUserData>".to_owned()));
        // Indentation before the tag is not part of it.
        assert_eq!(close_tag("  <a href=\"x\">"), Some("</a>".to_owned()));
        // No opening tag: nothing to mirror, the marker falls back to the plain ellipsis.
        assert_eq!(close_tag("{ \"key\": 1 }"), None);
        assert_eq!(close_tag("<!-- comment -->"), None);
    }

    #[test]
    fn json_close_takes_the_bracket_from_the_end_line() {
        assert_eq!(json_close("  }"), Some('}'));
        // A trailing comma after the bracket stays out of it.
        assert_eq!(json_close("      ],"), Some(']'));
        assert_eq!(json_close("      ]"), Some(']'));
        // No closing bracket: the marker shows just the ellipsis.
        assert_eq!(json_close("oops"), None);
    }
}
