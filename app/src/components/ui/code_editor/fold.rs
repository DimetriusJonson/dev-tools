//! Foldable regions of a document and the projection of the collapsed view.
//!
//! A fold is an inclusive range of document lines (`start..=end`) that can be collapsed:
//! while collapsed, the lines `start + 1..=end` leave the view and a single marker line —
//! one [`FOLD_MARKER`] character — stands in for them. Only `xml`/`html` and `json` fold;
//! any other language reports no folds.
//!
//! The model always keeps the full document; the view is derived from it. A commit of the
//! textarea value maps the edited view back to the document by splicing the hidden lines
//! at the marker lines ([`expand`]); an edit that broke the marker structure is rejected
//! and the view restored, so markers never leak into the document. There is no caret
//! mapping; [`map_doc_range`] maps a document range (a search selection) onto the view.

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

/// Recomputes the folds after an edit and carries the collapsed state over the lines the
/// edit shifted. A recomputation alone would drop every collapse, which replaces the
/// textarea's view with the whole document and throws the caret to its end: carrying the
/// state keeps a folded block folded when the user types above it, so the projected view
/// stays equal to what the textarea already holds and the caret stays put. A fold the edit
/// restructured no longer matches its shifted region and comes back unfolded.
pub fn compute_after_edit(prev: &[Fold], old_text: &str, new_text: &str, lang: &str) -> Vec<Fold> {
    let mut folds = compute(new_text, lang);
    if prev.iter().all(|f| !f.collapsed) {
        return folds;
    }
    // Everything from the first differing line on travels by the document's line delta;
    // a fold wholly before the edit keeps its lines.
    let first_changed = first_different_line(old_text, new_text);
    let delta = new_text.split('\n').count() as isize - old_text.split('\n').count() as isize;
    let shift = |line: usize| {
        if line >= first_changed { (line as isize + delta).max(0) as usize } else { line }
    };
    let kept: Vec<(usize, usize)> = prev
        .iter()
        .filter(|f| f.collapsed)
        .map(|f| (shift(f.start), shift(f.end)))
        .filter(|(start, end)| end > start)
        .collect();
    for fold in &mut folds {
        if kept.contains(&(fold.start, fold.end)) {
            fold.collapsed = true;
        }
    }
    folds
}

/// The index of the first line whose content differs; a document that only grew or
/// shrank at its end reports the length of the shorter one.
pub fn first_different_line(old_text: &str, new_text: &str) -> usize {
    let mut old = old_text.split('\n');
    let mut new = new_text.split('\n');
    let mut idx = 0usize;
    loop {
        match (old.next(), new.next()) {
            (Some(a), Some(b)) if a == b => idx += 1,
            _ => return idx,
        }
    }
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
    // falls inside that region is nested within it and has no marker of its own. A fold
    // starting right at `hidden_until` follows the previous one and is its own marker.
    let mut hidden_until = 0usize;
    for fold in folds {
        if fold.collapsed && (out.is_empty() || fold.start >= hidden_until) {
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

/// The number of painted view rows the plan produces: every entry but the hidden
/// ones — a collapsed fold's lines leave the view and its marker is the single row
/// that stands in for them. This is the row count the window math and the textarea's
/// value agree on (`project` emits exactly these rows, one per line).
pub fn view_row_count(plan: &[ViewLine]) -> usize {
    plan.iter().filter(|e| !matches!(e, ViewLine::Hidden(_))).count()
}

/// The marker rows of a view plan, in row order: `(start line, view offset of the
/// marker character)`. The offset is the UTF-16 offset the textarea's selection
/// reports for the marker row's single [`FOLD_MARKER`] character: the view text is
/// the plan's painted rows joined by `\n`, so a row's first character sits at the
/// sum of the rows above it — their text width plus one per break. The overlay
/// paints a marker row wide (start line, ellipsis, closing tag) while the textarea
/// holds one character of it, so this is where the two widths diverge.
pub fn marker_offsets(model: &TextModel, plan: &[ViewLine]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut view_off = 0usize;
    for entry in plan {
        match entry {
            ViewLine::Doc(i) => view_off += text_width(model.line_text(*i)) + 1,
            ViewLine::Marker(start, _) => {
                out.push((*start, view_off));
                view_off += 2;
            }
            ViewLine::Hidden(_) => {}
        }
    }
    out
}

/// The start lines of the marker rows the selection `[from, to)` covers. A marker row
/// holds exactly one character — the [`FOLD_MARKER`] at the offset [`marker_offsets`]
/// reports — so a selection covers a marker row when it contains that offset (the range
/// may be given in either order). The overlay paints a marker row wide (start line,
/// ellipsis, closing tag) while the textarea holds one character of it, so the overlay
/// tints the covered rows like the selection instead.
pub fn covered_starts(markers: &[(usize, usize)], from: usize, to: usize) -> Vec<usize> {
    let (from, to) = (from.min(to), from.max(to));
    markers
        .iter()
        .filter(|&&(_, off)| from <= off && off < to)
        .map(|&(start, _)| start)
        .collect()
}

/// The fold starting at document line `line`, if any. Folds are sorted with one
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
/// `selection_start`/`selection_end` report). With nothing collapsed the view *is* the
/// document and the selection's range slices it as-is — the handlers still write this
/// text themselves, so a visual wrap never lets the browser's serialization (which may
/// carry soft-wrap breaks) into the clipboard.
pub fn selection_text(model: &TextModel, folds: &[Fold], start: usize, end: usize) -> String {
    let plan = match view_plan(folds, model.line_count()) {
        Some(plan) => plan,
        None => return utf16_slice(model.text(), start, end).to_owned(),
    };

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
        return model.text().to_owned();
    }

    // Walk the painted view rows in order, in the selection's direction: the slice of
    // every touched row is appended as-is and a row break is appended exactly when the
    // selection covers it, so partial multi-line selections keep their leading and
    // trailing `\n` instead of losing them at the row boundaries.
    let (from, to) = (start.min(end), end.max(start));
    let mut out = String::new();
    let mut view_off = 0usize; // the UTF-16 offset of the current view row's first char
    let painted: Vec<ViewLine> =
        plan.into_iter().filter(|e| !matches!(e, ViewLine::Hidden(_))).collect();
    let last = painted.len().saturating_sub(1);
    for (idx, entry) in painted.into_iter().enumerate() {
        let row_end = match entry {
            ViewLine::Doc(i) => {
                let text = model.line_text(i);
                let width = text_width(text);
                let from = from.max(view_off);
                let to = to.min(view_off + width);
                if from < to {
                    out.push_str(utf16_slice(text, from - view_off, to - view_off));
                }
                view_off + width
            }
            ViewLine::Marker(line_start, line_end) => {
                if from < view_off + 1 && to > view_off {
                    // The marker stands for the whole fold: its rows are appended, the
                    // inner breaks included; the row's own break follows below.
                    for line in line_start..=line_end {
                        out.push_str(model.line_text(line));
                        out.push('\n');
                    }
                    out.truncate(out.len() - 1);
                }
                view_off + 1
            }
            ViewLine::Hidden(_) => continue, // hidden content is unreachable in the view
        };
        // The break after the row sits at `row_end` in the view; the selection carries
        // it when it covers that offset (but not past the last painted row).
        if idx < last && row_end >= from && row_end < to {
            out.push('\n');
        }
        view_off = row_end + 1;
    }
    out
}

/// Maps a UTF-16 range of the document onto the view. `None` when either end falls
/// inside a collapsed fold's hidden lines: the view has no character there, so the
/// textarea cannot select it (a search match inside a hidden line). With nothing
/// collapsed the view *is* the document and the range maps to itself.
pub fn map_doc_range(
    model: &TextModel,
    folds: &[Fold],
    from: usize,
    to: usize,
) -> Option<(usize, usize)> {
    let Some(plan) = view_plan(folds, model.line_count()) else {
        return Some((from, to)); // nothing collapsed: the view is the document
    };
    map_doc_span(model, &plan, from, to).map(|(_, a, b)| (a, b))
}

/// The view row that carries a UTF-16 range of the document: the painted row whose text
/// holds the range — the row a search match scrolls into view. `None` exactly when
/// [`map_doc_range`] is: the range falls in a collapsed fold's hidden lines. With
/// nothing collapsed the view *is* the document and the row is the document line.
pub fn view_row_of(model: &TextModel, folds: &[Fold], from: usize, to: usize) -> Option<usize> {
    let Some(plan) = view_plan(folds, model.line_count()) else {
        return Some(model.line_at_utf16(from)); // nothing collapsed: the view is the document
    };
    map_doc_span(model, &plan, from, to).map(|(row, _, _)| row)
}

/// The shared walk behind [`map_doc_range`] and [`view_row_of`]: the view row and the
/// view UTF-16 range `[from, to)` that carry a document range, or `None` when the range
/// starts or ends outside one painted line. A range maps only when it lies inside a
/// single painted document line, so the row it maps to is that line's painted row.
fn map_doc_span(
    model: &TextModel,
    plan: &[ViewLine],
    from: usize,
    to: usize,
) -> Option<(usize, usize, usize)> {
    let mut doc = 0usize; // the document UTF-16 offset of the current line's first char
    let mut view = 0usize; // the view UTF-16 offset of the current line's first char
    let mut row = 0usize; // the painted rows above the current entry: its view row
    for entry in plan {
        match entry {
            ViewLine::Doc(i) => {
                let len = model.line_text(*i).encode_utf16().count();
                // A range inside one painted line maps by its offset within the row; a
                // range that starts or ends elsewhere (another line, a fold) has no view
                // representation and stays unmapped.
                if from >= doc && to <= doc + len {
                    return Some((row, view + from - doc, view + to - doc));
                }
                doc += len + 1;
                view += len + 1;
                row += 1;
            }
            // The marker row and the hidden lines carry no document text: the doc
            // cursor advances over the fold's lines, the view cursor only over the
            // marker's painted row and the break after it.
            ViewLine::Marker(start, _) => {
                doc += model.line_text(*start).encode_utf16().count() + 1;
                view += 2;
                row += 1;
            }
            ViewLine::Hidden(start) => {
                doc += model.line_text(*start).encode_utf16().count() + 1;
            }
        }
    }
    None
}

/// The document UTF-16 span of a collapsed fold: its lines with the breaks between them,
/// plus the break after the fold when another document line follows.
fn fold_span(model: &TextModel, start: usize, end: usize) -> usize {
    let mut span = 0usize;
    for line in start..=end {
        span += text_width(model.line_text(line));
        if line + 1 < model.line_count() {
            span += 1;
        }
    }
    span
}

/// The document UTF-16 offset a view offset points at. The marker row has no document
/// characters of its own, so an offset on it maps onto the fold's bounds: the marker's
/// character onto the fold's first line, the offset right after it onto the break the
/// fold's last line ends with (or onto the document's end for a fold closing it). With
/// nothing collapsed the view *is* the document and the offset maps to itself.
pub fn view_to_doc(model: &TextModel, folds: &[Fold], view_offset: usize) -> usize {
    match view_plan(folds, model.line_count()) {
        Some(plan) => view_to_doc_in_plan(model, &plan, view_offset),
        None => view_offset,
    }
}

/// [`view_to_doc`] that walks a pre-built view plan ([`view_plan`]) instead of rebuilding
/// one: the controller's selection funnel runs on every selection event, and there the
/// plan is cached — the mapping must not pay for the plan's O(rows) rebuild per event.
pub fn view_to_doc_in_plan(model: &TextModel, plan: &[ViewLine], view_offset: usize) -> usize {
    let last = model.len_utf16();
    let mut doc = 0usize; // the document UTF-16 offset of the current line's first char
    let mut view = 0usize; // the view UTF-16 offset of the current painted row's first char
    for entry in plan {
        match entry {
            ViewLine::Doc(i) => {
                let width = text_width(model.line_text(*i));
                if view_offset <= view + width {
                    return doc + (view_offset - view);
                }
                doc += width + 1;
                view += width + 1;
            }
            ViewLine::Marker(start, end) => {
                if view_offset <= view {
                    return doc;
                }
                let span = fold_span(model, *start, *end);
                if view_offset == view + 1 {
                    return if *end + 1 < model.line_count() {
                        (doc + span - 1).min(last)
                    } else {
                        (doc + span).min(last)
                    };
                }
                doc += span;
                view += 2;
            }
            // The fold's hidden lines carry no view row: the marker's span covers them.
            ViewLine::Hidden(_) => {}
        }
    }
    doc.min(last) // past the last painted row: the document's end
}

/// The view UTF-16 offset of a document offset. An offset inside a collapsed fold — its
/// marker line or its hidden lines — has no view character, so it clamps onto the marker;
/// the offset right past the fold is the next row's start (or, for a fold closing the
/// document, the view's own end). With nothing collapsed the offsets stand as-is.
pub fn doc_to_view(model: &TextModel, folds: &[Fold], doc_offset: usize) -> usize {
    let Some(plan) = view_plan(folds, model.line_count()) else {
        return doc_offset;
    };
    let mut doc = 0usize;
    let mut view = 0usize;
    for entry in &plan {
        match entry {
            ViewLine::Doc(i) => {
                let width = text_width(model.line_text(*i));
                if doc_offset <= doc + width {
                    return view + (doc_offset - doc);
                }
                doc += width + 1;
                view += width + 1;
            }
            ViewLine::Marker(start, end) => {
                let span = fold_span(model, *start, *end);
                if doc_offset < doc + span {
                    return view;
                }
                if doc_offset == doc + span {
                    // The document line following the fold starts a row of its own; a fold
                    // closing the document ends at the view's own end.
                    return if *end + 1 < model.line_count() { view + 2 } else { view + 1 };
                }
                doc += span;
                view += 2;
            }
            ViewLine::Hidden(_) => {}
        }
    }
    view.saturating_sub(1) // past the last painted row: the view's end
}

/// The selection of `before`'s view carried onto `after`'s view (a fold toggle replaces
/// the textarea's value, and the offsets web-sys reports belong to the old one). Both
/// ends follow the document position they point at, so a fold above the caret does not
/// slide it forward by the text it hides; a caret inside a fold lands on its marker.
pub fn remap_selection(
    model: &TextModel,
    before: &[Fold],
    after: &[Fold],
    from: usize,
    to: usize,
) -> (usize, usize) {
    let doc_from = view_to_doc(model, before, from);
    let doc_to = view_to_doc(model, before, to);
    (doc_to_view(model, after, doc_from), doc_to_view(model, after, doc_to))
}

/// A selection's two UTF-16 offsets clamped to a text's length; their order stands, so
/// clamping never inverts a reversed selection.
pub fn clamp_selection(from: usize, to: usize, len: usize) -> (usize, usize) {
    (from.min(len), to.min(len))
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

/// The document text with the view's `start..end` UTF-16 range removed: the range is mapped
/// through the fold plan, so a selection touching a marker line removes the fold's hidden
/// lines too — exactly the characters [`selection_text`] puts on the clipboard, which a
/// plain view splice ([`remove_view_range`]) cannot do: the marker character leaves the
/// view but the hidden lines were never in it, and the commit funnel would reject the
/// broken marker structure and revert the whole cut. With nothing collapsed the view *is*
/// the document and the plain splice ([`remove_view_range`]) is the removal — the handler
/// still runs it itself, so the cut removes exactly what the clipboard carried.
pub fn remove_view_range_doc(
    model: &TextModel,
    folds: &[Fold],
    start: usize,
    end: usize,
) -> String {
    let plan = match view_plan(folds, model.line_count()) {
        Some(plan) => plan,
        None => return remove_view_range(model.text(), start, end),
    };
    let (from, to) = (start.min(end), end.max(start));
    let mut doc_from: Option<usize> = None;
    let mut doc_to = 0usize;
    let mut view_off = 0usize; // the UTF-16 offset of the current view row's first char
    let painted: Vec<ViewLine> =
        plan.into_iter().filter(|e| !matches!(e, ViewLine::Hidden(_))).collect();
    let last = painted.len().saturating_sub(1);
    for (idx, entry) in painted.into_iter().enumerate() {
        // The row's painted extent and the document offset its trailing break sits at.
        let (row_end, doc_break) = match entry {
            ViewLine::Doc(i) => {
                let width = text_width(model.line_text(i));
                let lo = from.max(view_off);
                let hi = to.min(view_off + width);
                if lo < hi {
                    let line_start = model.line_start_u16(i);
                    doc_from.get_or_insert(line_start + (lo - view_off));
                    doc_to = doc_to.max(line_start + (hi - view_off));
                }
                (view_off + width, model.line_end_utf16(i))
            }
            ViewLine::Marker(line_start, line_end) => {
                if from < view_off + 1 && to > view_off {
                    // The marker stands for the whole fold: the document range of its
                    // lines, the inner breaks included — the same text the clipboard got.
                    doc_from.get_or_insert(model.line_start_u16(line_start));
                    doc_to = doc_to.max(model.line_end_utf16(line_end));
                }
                (view_off + 1, model.line_end_utf16(line_end))
            }
            ViewLine::Hidden(_) => continue, // hidden content is unreachable in the view
        };
        // The break after the row sits at `row_end` in the view; the selection carries it
        // when it covers that offset (but not past the last painted row), and the
        // document's break after the row goes with it.
        if idx < last && row_end >= from && row_end < to {
            doc_from.get_or_insert(doc_break);
            doc_to = doc_to.max(doc_break + 1);
        }
        view_off = row_end + 1;
    }
    let Some(doc_from) = doc_from else {
        return model.text().to_owned(); // the selection carries no document text
    };
    let text = model.text();
    let from_byte = utf16_to_byte(text, doc_from);
    let to_byte = utf16_to_byte(text, doc_to);
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..from_byte]);
    out.push_str(&text[to_byte..]);
    out
}

/// Replaces the view selection with `replacement` in the document text. The selection is
/// mapped through the fold plan first, so replacing a marker row replaces the fold's source
/// lines rather than breaking the view's marker structure. Returns the new document and the
/// document UTF-16 offset immediately after the inserted replacement; the caller maps that
/// offset back to the view with [`doc_to_view`] after [`EditorController::set_text`].
pub fn replace_view_range_doc(
    model: &TextModel,
    folds: &[Fold],
    start: usize,
    end: usize,
    replacement: &str,
) -> (String, usize) {
    let (from, to) = (start.min(end), end.max(start));
    let caret_at = view_to_doc(model, folds, from);
    let mut next = remove_view_range_doc(model, folds, from, to);
    let byte = utf16_to_byte(&next, caret_at);
    next.insert_str(byte, replacement);
    let caret = (caret_at + replacement.encode_utf16().count()).min(next.encode_utf16().count());
    (next, caret)
}

/// The closing tag of `line`'s fold — `</a>` — or `None` when the line carries no
/// foldable opening construct. Self-closing tags on the line are skipped (they open no
/// region), a tag whose `>` lands on a later line still names its fold, and a line whose
/// fold is a `<!--` comment mirrors `-->`. When the line opens several regions (`<a><b>`),
/// the fold is the outermost one — the first opener still unmatched — because
/// [`compute`] keeps the furthest-reaching fold of a start line. The marker row paints
/// it after the ellipsis.
pub fn close_tag(line: &str) -> Option<String> {
    // The opening tags still unmatched on the line: a closer pops its opener, so a
    // line like `<a></a><b>...` folds `<b>` and mirrors `</b>`.
    let mut open: Vec<&str> = Vec::new();
    let mut i = 0usize;
    while i < line.len() {
        let rest = &line[i..];
        if !rest.starts_with('<') {
            match rest.find('<') {
                Some(rel) => i += rel,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<!--") {
            match rest[4..].find("-->") {
                // A comment closed on the line folds nothing; keep scanning after it.
                Some(rel) => i += 4 + rel + 3,
                // The fold is the comment: its mirror is `-->`.
                None => return Some("-->".to_owned()),
            }
            continue;
        }
        if let Some((end, name, closing, _)) = scan_tag(line, i) {
            if !name.is_empty() {
                if closing {
                    if let Some(idx) = open.iter().rposition(|n| *n == name) {
                        open.remove(idx);
                    }
                } else {
                    // A self-closing tag opens no region; the check is byte-based
                    // because `end - 2` need not be a char boundary (`<a é>`).
                    let self_closing =
                        end.is_some_and(|end| end >= 2 && &line.as_bytes()[end - 2..end] == b"/>");
                    if !self_closing {
                        open.push(name);
                    }
                }
            }
            match end {
                Some(end) => i = end,
                // The tag runs past the line end: the rest of the line belongs to it.
                None => break,
            }
            continue;
        }
        i += 1;
    }
    open.first().map(|name| format!("</{name}>"))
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

/// The tail of the fold's end line: the text after the closer that ends the fold — the
/// `</name>` matching the fold's opener (or the comment's `-->`) in XML/HTML, the closing
/// bracket in JSON. On a shared line (`</a> <b>` — the end line closes this fold and opens
/// the next one on the same line) the tail is the next fold's opener; the marker row paints
/// it after the closing token. `None` when the end line carries no such closer or the
/// closer ends the line — nothing to paint.
pub fn fold_tail<'a>(lang: &str, start_line: &str, end_line: &'a str) -> Option<&'a str> {
    if lang == "json" { json_tail(end_line) } else { xml_tail(start_line, end_line) }
}

/// The XML/HTML tail: the text after the first closing tag whose name matches the fold's
/// opener ([`close_tag`] of the start line), or after the comment's `-->`. A `</name>`
/// inside an attribute value, a comment or a CDATA section is not a closer; a tag whose
/// `>` lands on a later line owns the rest of the line, so no closer follows it here.
fn xml_tail<'a>(start_line: &str, end_line: &'a str) -> Option<&'a str> {
    let close = close_tag(start_line)?;
    if close == "-->" {
        return tail(end_line, end_line.find("-->")? + "-->".len());
    }
    let name = close.strip_prefix("</")?.strip_suffix('>')?;
    let mut i = 0usize;
    while i < end_line.len() {
        let rest = &end_line[i..];
        if !rest.starts_with('<') {
            i += rest.find('<')?; // no `<` left: the closer is not on this line
            continue;
        }
        if rest.starts_with("<!--") {
            i += 4 + rest[4..].find("-->")? + 3;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i += 9 + rest[9..].find("]]>")? + 3;
            continue;
        }
        match scan_tag(end_line, i) {
            Some((Some(end), closer, true, _)) if closer == name => return tail(end_line, end),
            Some((Some(end), ..)) => i = end,
            // The tag runs past the line end: the rest of the line belongs to it.
            Some((None, ..)) => return None,
            // A `<` that opens no tag is text.
            None => i += 1,
        }
    }
    None
}

/// The JSON tail: the text after the closing bracket of the end line — the same bracket
/// [`json_close`] finds, with the same trailing comma skipped over.
fn json_tail<'a>(end_line: &'a str) -> Option<&'a str> {
    let bytes = end_line.as_bytes();
    let mut i = bytes.len();
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i > 0 && bytes[i - 1] == b',' {
        i -= 1;
        while i > 0 && bytes[i - 1].is_ascii_whitespace() {
            i -= 1;
        }
    }
    if i == 0 || !matches!(bytes[i - 1], b'}' | b']') {
        return None;
    }
    tail(end_line, i)
}

/// The text of `line` after byte `offset`, without its trailing whitespace; `None` when
/// nothing is left — the marker row paints nothing after the closing token then.
fn tail<'a>(line: &'a str, offset: usize) -> Option<&'a str> {
    let rest = line.get(offset..)?.trim_end();
    (!rest.is_empty()).then_some(rest)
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
pub(super) fn utf16_to_byte(text: &str, target: usize) -> usize {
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

/// What may appear between a tag's name and its `>`: whitespace, name characters and the
/// `=` of an attribute. Anything else means the `<` was text, not markup — `if (a < b) {`
/// inside a `<script>` body must not swallow the next line's `</script>`.
fn is_attribute_byte(b: u8) -> bool {
    b.is_ascii_whitespace() || is_name_byte(b) || b == b'='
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
/// `in_quote` the attribute quote left open at a line break. Multi-line CDATA sections and
/// processing instructions / doctypes carry `in_cdata` / `in_pi` so their content is never
/// mistaken for markup.
fn xml(text: &str) -> Vec<Fold> {
    let mut folds = Vec::new();
    let mut stack: Vec<(&str, usize)> = Vec::new();
    let mut in_comment = false;
    let mut comment_start = 0usize;
    let mut open_tag: Option<(&str, usize, bool)> = None;
    let mut in_quote: Option<u8> = None;
    let mut in_cdata = false;
    let mut in_pi = false;

    for (line_idx, line) in text.split('\n').enumerate() {
        let len = line.len();
        let bytes = line.as_bytes();
        let mut i = 0usize;

        // A CDATA section or a PI / doctype opened on an earlier line resumes here:
        // skip past its terminator, the content in between is not markup.
        if in_cdata {
            match line[i..].find("]]>") {
                Some(rel) => {
                    in_cdata = false;
                    i += rel + 3;
                }
                None => continue,
            }
        }
        if in_pi {
            match line[i..].find('>') {
                Some(rel) => {
                    in_pi = false;
                    i += rel + 1;
                }
                None => continue,
            }
        }

        // A tag opened on an earlier line resumes here: scan for its `>`, quote-aware.
        let resume_from = i;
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
                                    let (_, opener) = stack[pos].clone();
                                    // Malformed nesting (`<a><b></a>`): the tags opened
                                    // after `a` are implied closed, so they cannot pair
                                    // with a later closer and create a false fold.
                                    stack.truncate(pos + 1);
                                    stack.remove(pos);
                                    push(&mut folds, opener, line_idx);
                                }
                            } else if !(i > 0 && bytes[i - 1] == b'/') {
                                stack.push((name, start));
                            }
                            i += 1;
                            break;
                        } else if matches!(b, b'"' | b'\'') {
                            in_quote = Some(b);
                        } else if b == b'/' {
                            // A `/` ends the tag only when a `>` follows it (`/>`); a bare
                            // `/` is attribute content (`href=/x`) and the line keeps
                            // belonging to the tag until something else ends it.
                            let mut k = i + 1;
                            while k < len && bytes[k].is_ascii_whitespace() {
                                k += 1;
                            }
                            if k < len && bytes[k] == b'>' {
                                open_tag = None; // self-closing: it opens no region
                                i = k + 1;
                                break;
                            }
                        } else if !is_attribute_byte(b) {
                            // Not attribute content: the `<` was text (`if (a < b) {`),
                            // so the line is scanned as markup again and the closer
                            // still matches the opener it belongs to.
                            open_tag = None;
                            i = resume_from;
                            break;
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
                    None => {
                        in_cdata = true; // the section runs past the end of the line
                        break;
                    }
                }
            } else if rest.starts_with("<?") || rest.starts_with("<!") {
                // A processing instruction / doctype: skip to its `>`, which may land
                // on a later line.
                match rest.find('>') {
                    Some(rel) => i += rel + 1,
                    None => {
                        in_pi = true;
                        break;
                    }
                }
            } else if rest.starts_with('<')
                && rest.len() > 1
                && (is_name_byte(rest.as_bytes()[1]) || rest.as_bytes()[1] == b'/')
            {
                match scan_tag(line, i) {
                    Some((Some(end), name, closing, _)) => {
                        // The check is byte-based: `end - 2` need not be a char
                        // boundary (`<a é>`).
                        let self_closing = end >= 2 && &line.as_bytes()[end - 2..end] == b"/>";
                        if closing {
                            // Pop to a matching name; an unmatched closer is ignored.
                            // Malformed nesting (`<a><b></a>`): the tags opened after
                            // `a` are implied closed, so they cannot pair with a
                            // later closer and create a false fold.
                            if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                                let (_, start) = stack[pos].clone();
                                stack.truncate(pos + 1);
                                stack.remove(pos);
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
    fn a_wrapped_tag_with_a_slashed_attribute_keeps_its_fold() {
        // A `/` inside a wrapped attribute value is content; only a `/` right before the
        // `>` (whitespace allowed) closes the tag, so `<a>` still folds to `</a>`.
        let text = "<a\n  href=/x>\n  text\n</a>";
        assert_eq!(folds_of(&compute(text, "xml")), vec![(0, 3)]);
    }

    #[test]
    fn a_wrapped_self_closing_slash_closes_the_tag() {
        let text = "<a x=\"1\n\" />\n<b>\n</b>";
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

    #[test]
    fn adjacent_collapsed_folds_keep_their_own_markers() {
        // Two folds back to back: the second starts right at the first one's hidden
        // region's end, so it is its own marker, not a nested one.
        let text = "<a>\n  x\n</a>\n<b>\n  y\n</b>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2), (3, 5)]);
        folds[0].collapsed = true;
        folds[1].collapsed = true;
        let view = project(&model, &folds).unwrap();
        assert_eq!(view.matches(FOLD_MARKER).count(), 2);
        // The edit still round-trips: both markers expand back to their own lines.
        assert_eq!(expand(&model, &folds, &view).unwrap(), text);
    }

    #[test]
    fn xml_self_closing_check_is_byte_safe() {
        // `<a é>`: `end - 2` lands inside the two-byte `é`; the byte-based check must
        // not panic on the char boundary.
        let folds = compute("<a é>\n<b>\n</b>", "xml");
        assert_eq!(folds_of(&folds), vec![(1, 2)]);
    }

    #[test]
    fn xml_malformed_nesting_does_not_create_false_folds() {
        // `</a>` implies the inner `<b>` closed: the later `</b>` matches nothing
        // instead of pairing with the abandoned opener.
        let folds = compute("<a>\n<b>\n</a>\n</b>", "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2)]);
    }

    #[test]
    fn xml_cdata_content_is_not_markup() {
        // The `</a>` inside the CDATA section is content, not the fold's closer.
        let text = "<a>\n<![CDATA[\n</a>\n]]>\n<b>\n</b>";
        let folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(4, 5)]);
    }

    #[test]
    fn xml_processing_instruction_may_span_lines() {
        // The PI's `>` lands on the next line: the `</a>` inside it is not markup.
        let text = "<a>\n<?pi\n</a>?>\n<b>\n</b>";
        let folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(3, 4)]);
    }

    #[test]
    fn xml_doctype_may_span_lines() {
        let text = "<a>\n<!DOCTYPE html\n  PUBLIC \"x\">\n</a>";
        let folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 3)]);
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
    fn marker_offsets_count_utf16_and_point_at_the_view_markers() {
        // Cyrillic above the fold: the offset must count UTF-16 units, not bytes.
        let text = "привет\n<root>\n  hidden\n</root>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);
        folds[0].collapsed = true;
        let plan = view_plan(&folds, model.line_count()).unwrap();
        // Six Cyrillic units plus the break above the marker row.
        assert_eq!(marker_offsets(&model, &plan), vec![(1, 7)]);
        let view = project(&model, &folds).unwrap();
        let units: Vec<u16> = view.encode_utf16().collect();
        assert_eq!(units[7], u32::from(FOLD_MARKER) as u16);
    }

    #[test]
    fn every_visible_marker_row_reports_its_own_offset() {
        // Two folds back to back, both collapsed: each marker row carries its own
        // offset — the second sits after the first marker and the break between them.
        let text = "<a>\n  x\n</a>\n<b>\n  y\n</b>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        folds[1].collapsed = true;
        let plan = view_plan(&folds, model.line_count()).unwrap();
        assert_eq!(marker_offsets(&model, &plan), vec![(0, 0), (3, 2)]);
        let view = project(&model, &folds).unwrap();
        let units: Vec<u16> = view.encode_utf16().collect();
        assert_eq!(units[0], u32::from(FOLD_MARKER) as u16);
        assert_eq!(units[2], u32::from(FOLD_MARKER) as u16);
    }

    #[test]
    fn covered_starts_follow_the_selection_range() {
        let markers = vec![(0, 0usize), (3, 2)];
        // A selection holding a marker character covers its row.
        assert_eq!(covered_starts(&markers, 0, 1), vec![0]);
        assert_eq!(covered_starts(&markers, 1, 3), vec![3]);
        // A selection stopping right before a marker's character does not cover it.
        assert_eq!(covered_starts(&markers, 0, 2), vec![0]);
        // A caret covers nothing, in either order.
        assert!(covered_starts(&markers, 0, 0).is_empty());
        assert!(covered_starts(&markers, 2, 2).is_empty());
        // A range given in either order covers the same rows.
        assert_eq!(covered_starts(&markers, 3, 1), vec![3]);
        // Running past a marker character covers its row too.
        assert_eq!(covered_starts(&markers, 0, 3), vec![0, 3]);
    }

    /// The window math counts painted view rows; the textarea's value carries exactly
    /// those rows (one per line). If the two counts ever diverged, the spacers and the
    /// synced scroll would drift apart — this is the invariant that must not break.
    #[test]
    fn the_plan_rows_and_the_projected_view_lines_always_agree() {
        let texts = [
            "<?xml version=\"1.0\"?>\n<root>\n  <child/>\n  text\n</root>\n",
            "<a>\n<b>\nx\n</b>\n</a>",
            "{\n  \"a\": [\n    1\n  ]\n}",
            "plain\ntext\nno folds here",
        ];
        for text in texts {
            for lang in ["xml", "json"] {
                let model = TextModel::new(text);
                let folds = compute(text, lang);
                // Collapsed and unfolded alike: the painted rows are the view's lines.
                for collapsed in [false, true] {
                    let folds: Vec<Fold> = folds.iter().map(|f| Fold { collapsed, ..*f }).collect();
                    let painted = view_plan(&folds, model.line_count())
                        .map(|plan| view_row_count(&plan))
                        .unwrap_or(model.line_count());
                    let lines = project(&model, &folds)
                        .map(|view| view.split('\n').count())
                        .unwrap_or(model.line_count());
                    assert_eq!(painted, lines, "{lang}: {text:?}");
                }
            }
        }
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
        // A duplicated marker stands for more folds than there are.
        assert_eq!(expand(&model, &folds, "a\n\u{E000}\n\u{E000}"), None);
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
    fn map_doc_range_maps_visible_lines_and_skips_hidden_ones() {
        let text = "<a>\n  x\n</a>\nrest";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2)]);

        // Nothing collapsed: the view is the document, ranges map as-is.
        assert_eq!(map_doc_range(&model, &folds, 13, 17), Some((13, 17)));

        folds[0].collapsed = true;
        // The view is `<marker>\nrest`: `rest` sits at view offset 2.
        assert_eq!(project(&model, &folds).unwrap(), "\u{E000}\nrest");
        assert_eq!(map_doc_range(&model, &folds, 13, 17), Some((2, 6)));

        // Matches inside the hidden lines — or spanning them — have no view characters.
        assert_eq!(map_doc_range(&model, &folds, 4, 7), None); // `  x`
        assert_eq!(map_doc_range(&model, &folds, 8, 12), None); // `</a>`
        assert_eq!(map_doc_range(&model, &folds, 12, 13), None); // the fold's closing break
        assert_eq!(map_doc_range(&model, &folds, 8, 17), None); // spanning the fold
    }

    #[test]
    fn view_row_of_points_at_the_rows_the_range_lands_on() {
        let text = "<a>\n  x\n</a>\nmid\n<b>\n  y\n</b>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2), (4, 6)]);

        // Nothing collapsed: every document line is a view row, so the row is the line.
        assert_eq!(view_row_of(&model, &folds, 0, 3), Some(0)); // `<a>`
        assert_eq!(view_row_of(&model, &folds, 4, 7), Some(1)); // `  x`
        assert_eq!(view_row_of(&model, &folds, 13, 16), Some(3)); // `mid`
        assert_eq!(view_row_of(&model, &folds, 21, 24), Some(5)); // `  y`

        // Both folds collapsed: the view is `<marker>\nmid\n<marker>` — `mid` sits on
        // view row 1, the second fold's hidden lines carry no row.
        folds[0].collapsed = true;
        folds[1].collapsed = true;
        assert_eq!(project(&model, &folds).unwrap(), "\u{E000}\nmid\n\u{E000}");
        assert_eq!(view_row_of(&model, &folds, 13, 16), Some(1)); // `mid`
        // The hidden lines have no row — exactly when `map_doc_range` maps to None.
        assert_eq!(view_row_of(&model, &folds, 0, 3), None); // `<a>`
        assert_eq!(view_row_of(&model, &folds, 4, 7), None); // `  x`
        assert_eq!(view_row_of(&model, &folds, 21, 24), None); // `  y`
        assert_eq!(view_row_of(&model, &folds, 0, 17), None); // spanning both folds
    }

    #[test]
    fn a_toggle_carries_the_caret_onto_the_same_document_text() {
        let text = "head\n<a>\nmid\n</a>\ntail";
        let model = TextModel::new(text);
        let folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);

        // Nothing collapsed: both views are the document, so the offsets stand.
        assert_eq!(remap_selection(&model, &folds, &folds, 2, 4), (2, 4));

        let open = folds.clone();
        let mut collapsed = folds;
        collapsed[0].collapsed = true;
        assert_eq!(project(&model, &collapsed).unwrap(), "head\n\u{E000}\ntail");

        // A caret above the fold stays put; one below it slides back by the text the fold
        // hid, so it keeps pointing at the same characters (`tail` starts at view offset 7).
        assert_eq!(remap_selection(&model, &open, &collapsed, 0, 4), (0, 4));
        assert_eq!(remap_selection(&model, &open, &collapsed, 18, 22), (7, 11));
        // A caret inside the fold lands on its marker, one at the document's end on the
        // view's end — never forward past the text that left the view.
        assert_eq!(remap_selection(&model, &open, &collapsed, 9, 9), (5, 5));
        assert_eq!(remap_selection(&model, &open, &collapsed, 22, 22), (11, 11));

        // Unfolding returns the offsets to the document's own numbers.
        assert_eq!(remap_selection(&model, &collapsed, &open, 7, 11), (18, 22));
        assert_eq!(remap_selection(&model, &collapsed, &open, 5, 5), (5, 5));
    }

    #[test]
    fn a_caret_between_or_past_collapsed_folds_follows_the_document() {
        let text = "<a>\n1\n</a>\nmid\n<b>\n2\n</b>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2), (4, 6)]);
        for fold in &mut folds {
            fold.collapsed = true;
        }
        let open = compute(text, "xml");
        // View: `<marker>\nmid\n<marker>`, so `mid` starts at offset 2 and the second
        // marker at 6.
        assert_eq!(project(&model, &folds).unwrap(), "\u{E000}\nmid\n\u{E000}");

        assert_eq!(remap_selection(&model, &open, &folds, 11, 14), (2, 5)); // `mid`
        assert_eq!(remap_selection(&model, &open, &folds, 15, 18), (6, 6)); // the fold's start
        // The fold closing the document: its document end and the view's end agree.
        assert_eq!(remap_selection(&model, &open, &folds, 20, 25), (6, 7));
        assert_eq!(doc_to_view(&model, &folds, 25), 7);
        assert_eq!(view_to_doc(&model, &folds, 7), 25);
    }

    #[test]
    fn the_caret_offsets_count_utf16_units() {
        let text = "a😀\n<b>\nx\n</b>\nend";
        let model = TextModel::new(text);
        let open = compute(text, "xml");
        let mut folds = open.clone();
        folds[0].collapsed = true;
        // `a😀` is three code units wide, so the fold starts at document offset 4.
        assert_eq!(view_to_doc(&model, &folds, 2), 2);
        assert_eq!(remap_selection(&model, &open, &folds, 15, 18), (6, 9));
    }

    #[test]
    fn the_plan_based_mapping_agrees_with_the_folds_based_one() {
        let text = "head\n<a>\nmid\n</a>\ntail";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        let plan = view_plan(&folds, model.line_count()).unwrap();
        // The view is `head\n<marker>\ntail`: the marker at offset 5, its break at 6.
        assert_eq!(view_to_doc_in_plan(&model, &plan, 5), 5); // the fold's first line
        assert_eq!(view_to_doc_in_plan(&model, &plan, 6), 17); // the break after the fold's last line
        assert_eq!(view_to_doc_in_plan(&model, &plan, 7), 18); // `tail`'s first character
        for offset in 0..=7 {
            assert_eq!(
                view_to_doc_in_plan(&model, &plan, offset),
                view_to_doc(&model, &folds, offset)
            );
        }
    }

    #[test]
    fn clamp_selection_bounds_the_offsets_to_the_text() {
        // Inside the text: the offsets stand.
        assert_eq!(clamp_selection(2, 5, 10), (2, 5));
        // Past the end: both ends clamp, the span keeps its shape.
        assert_eq!(clamp_selection(8, 12, 10), (8, 10));
        assert_eq!(clamp_selection(0, 99, 3), (0, 3));
        // A reversed selection keeps its order — clamping never inverts it.
        assert_eq!(clamp_selection(9, 4, 10), (9, 4));
    }

    #[test]
    fn selection_text_yields_source_never_markers() {
        let text = "head\n<a>\nmid\n</a>\ntail";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);

        // Nothing collapsed: the view is the document and the slice is the clipboard
        // text — the handler takes it from the model instead of the browser's view
        // serialization, so a visual wrap never puts soft breaks into it.
        assert_eq!(selection_text(&model, &folds, 0, 10), "head\n<a>\nm");

        folds[0].collapsed = true;
        let view = project(&model, &folds).unwrap();
        assert!(view.contains(FOLD_MARKER));
        let view_len = view.encode_utf16().count();

        // Select-all copy: the full document, never the marker.
        let full = selection_text(&model, &folds, 0, view_len);
        assert_eq!(full, text);

        // A selection over the marker line yields the fold's whole source range.
        let marker_at = view.find(FOLD_MARKER).unwrap();
        let hidden = selection_text(&model, &folds, marker_at, marker_at + 1);
        assert_eq!(hidden, "<a>\nmid\n</a>");
        assert!(!hidden.contains(FOLD_MARKER));

        // A selection ending inside a line slices that line from the selection's start.
        assert_eq!(selection_text(&model, &folds, 1, 4), "ead");
    }

    #[test]
    fn selection_text_keeps_the_breaks_at_the_selection_edges() {
        let text = "abc\ndef\n<g>\nx\n</g>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(2, 4)]);
        folds[0].collapsed = true;
        // View: `abc\ndef\n\u{E000}`.
        let view = project(&model, &folds).unwrap();
        assert_eq!(view, "abc\ndef\n\u{E000}");

        // A selection ending at the start of the next line keeps its trailing `\n`.
        assert_eq!(selection_text(&model, &folds, 2, 5), "c\nd");
        // One that starts on the break keeps its leading `\n`.
        assert_eq!(selection_text(&model, &folds, 3, 7), "\ndef");
        // A selection of only the break after a line yields just that break.
        assert_eq!(selection_text(&model, &folds, 7, 8), "\n");
        // A selection covering the marker yields the fold's whole source range, and a
        // selection ending on the marker's own break keeps that break.
        assert_eq!(selection_text(&model, &folds, 8, 9), "<g>\nx\n</g>");
        assert_eq!(selection_text(&model, &folds, 5, 9), "ef\n<g>\nx\n</g>");
        // Reversed offsets select the same span.
        assert_eq!(selection_text(&model, &folds, 7, 3), "\ndef");
    }

    #[test]
    fn selection_text_counts_utf16_units_and_never_splits_a_pair() {
        let text = "\u{1F600}x\n<g>\ny\n</g>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);
        folds[0].collapsed = true;
        // The emoji is two UTF-16 units, so the marker row starts at view offset 4.
        assert_eq!(project(&model, &folds).unwrap(), "\u{1F600}x\n\u{E000}");

        // A selection ending on the line break carries the whole emoji; a start in the
        // middle of the pair, which no caret can reach, snaps forward to the next char.
        assert_eq!(selection_text(&model, &folds, 0, 3), "\u{1F600}x");
        assert_eq!(selection_text(&model, &folds, 1, 3), "x");
        // The marker row yields the fold's source lines.
        assert_eq!(selection_text(&model, &folds, 4, 5), "<g>\ny\n</g>");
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
    fn remove_view_range_doc_removes_the_document_span_the_view_selection_carry() {
        let text = "head\n<a>\nmid\n</a>\ntail";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);

        // Nothing collapsed: the view is the document and the plain splice removes the
        // range — the handler runs it itself, so the removal matches the clipboard text.
        assert_eq!(remove_view_range_doc(&model, &folds, 0, 10), "id\n</a>\ntail");

        folds[0].collapsed = true;
        // View: `head\n\u{E000}\ntail` — the marker sits at view offset 5, `tail` at 7.
        let view = project(&model, &folds).unwrap();
        assert_eq!(view, "head\n\u{E000}\ntail");

        // A selection over the marker line alone removes the fold's whole document range
        // — the very text the clipboard got — and leaves the surrounding breaks standing.
        let clip = selection_text(&model, &folds, 5, 6);
        assert_eq!(clip, "<a>\nmid\n</a>");
        let removed = remove_view_range_doc(&model, &folds, 5, 6);
        assert_eq!(removed, "head\n\ntail");
        assert_eq!(utf16_slice(text, 5, 17), clip); // the cut document span == the clipboard

        // The selection over the marker and its break takes the break with it.
        assert_eq!(selection_text(&model, &folds, 5, 7), "<a>\nmid\n</a>\n");
        assert_eq!(remove_view_range_doc(&model, &folds, 5, 7), "head\ntail");

        // A selection spanning from inside `head` across the marker into `tail` removes
        // one contiguous document range.
        assert_eq!(remove_view_range_doc(&model, &folds, 2, 9), "heil");

        // Select-all removes the whole document.
        let view_len = view.encode_utf16().count();
        assert_eq!(remove_view_range_doc(&model, &folds, 0, view_len), "");

        // A selection inside one line leaves the fold and its hidden lines untouched.
        assert_eq!(remove_view_range_doc(&model, &folds, 1, 4), "h\n<a>\nmid\n</a>\ntail");

        // Reversed offsets remove the same span.
        assert_eq!(remove_view_range_doc(&model, &folds, 6, 5), "head\n\ntail");
    }

    #[test]
    fn remove_view_range_doc_maps_utf16_units_of_a_wide_line() {
        let text = "\u{1F600}x\n<g>\ny\n</g>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(1, 3)]);
        folds[0].collapsed = true;
        // The emoji is two UTF-16 units, so the marker row sits at view offset 4 and the
        // fold's document range starts at 4, past the wide line and its break.
        assert_eq!(project(&model, &folds).unwrap(), "\u{1F600}x\n\u{E000}");
        assert_eq!(remove_view_range_doc(&model, &folds, 4, 5), "\u{1F600}x\n");
        // A cut starting inside the wide pair never splits it: it starts at the next
        // char boundary, so the pair stands and `x` goes.
        assert_eq!(remove_view_range_doc(&model, &folds, 1, 3), "\u{1F600}\n<g>\ny\n</g>");
    }

    #[test]
    fn replace_view_range_doc_replaces_source_not_the_marker_view() {
        let text = "<a>\nx\n</a>\ntail";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        assert_eq!(project(&model, &folds).unwrap(), "\u{E000}\ntail");

        // Selecting the marker and its break removes the whole source fold; the tab is
        // inserted at the document start and the commit funnel accepts the new document.
        let (next, caret) = replace_view_range_doc(&model, &folds, 0, 2, "\t");
        assert_eq!(next, "\ttail");
        assert_eq!(caret, 1);
        let next_model = TextModel::new(&next);
        let next_folds = compute_after_edit(&folds, text, &next, "xml");
        let view =
            project(&next_model, &next_folds).unwrap_or_else(|| next_model.text().to_owned());
        assert_eq!(view, next);
        assert_eq!(expand(&next_model, &next_folds, &view), Some(next.clone()));

        // Selecting only the marker still removes the fold's source lines.
        let (next, caret) = replace_view_range_doc(&model, &folds, 0, 1, "\t");
        assert_eq!(next, "\t\ntail");
        assert_eq!(caret, 1);
    }

    #[test]
    fn replace_view_range_doc_handles_plain_text_and_reversed_ranges() {
        let model = TextModel::new("abc");
        let folds = compute("abc", "xml");
        assert_eq!(replace_view_range_doc(&model, &folds, 1, 2, "\t"), ("a\tc".to_owned(), 2));
        assert_eq!(replace_view_range_doc(&model, &folds, 2, 1, "\t"), ("a\tc".to_owned(), 2));
        assert_eq!(replace_view_range_doc(&model, &folds, 1, 1, "\t"), ("a\tbc".to_owned(), 2));
    }

    #[test]
    fn copy_and_cut_ignore_the_visual_wrap_and_the_document_stands() {
        // A long line the wrap mode breaks visually: the clipboard text is the source
        // slice — one line, no soft break the browser's serialization could add — and
        // the cut removes exactly the source range.
        let line = "abcdefghij".repeat(50);
        let model = TextModel::new(&line);
        let folds = compute(&line, "xml");
        assert!(!any_collapsed(&folds));

        assert_eq!(selection_text(&model, &folds, 0, 100), "abcdefghij".repeat(10));
        assert_eq!(selection_text(&model, &folds, 10, 30), "abcdefghij".repeat(2));
        // Reversed offsets select the same span.
        assert_eq!(selection_text(&model, &folds, 30, 10), "abcdefghij".repeat(2));
        // The cut removes exactly the range the clipboard carried.
        assert_eq!(remove_view_range_doc(&model, &folds, 10, 30), remove_view_range(&line, 10, 30));

        // Surrogate pairs count as two units and are never split without folds either.
        let wide = "a\u{1F600}bc";
        let wide_model = TextModel::new(wide);
        let wide_folds = compute(wide, "xml");
        assert_eq!(selection_text(&wide_model, &wide_folds, 1, 3), "\u{1F600}");
        assert_eq!(remove_view_range_doc(&wide_model, &wide_folds, 1, 3), "abc");
    }

    #[test]
    fn a_cut_across_a_marker_survives_the_commit_funnel() {
        let text = "<a>\nx\n</a>\n<b>\ny\n</b>";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2), (3, 5)]);
        folds[0].collapsed = true;
        folds[1].collapsed = true;
        // View: two marker rows, `"\u{E000}\n\u{E000}"`.
        let view = project(&model, &folds).unwrap();
        assert_eq!(view, "\u{E000}\n\u{E000}");

        // Cut the first marker and the break after it: the clipboard carries the first
        // fold's source lines, and the document loses them — the second fold stands.
        let clip = selection_text(&model, &folds, 0, 2);
        assert_eq!(clip, "<a>\nx\n</a>\n");
        let next = remove_view_range_doc(&model, &folds, 0, 2);
        assert_eq!(next, "<b>\ny\n</b>");

        // The commit funnel accepts the cut: the shifted second fold stays collapsed and
        // the new model's view expands back to the very document the cut produced. A cut
        // that spliced the view instead would leave one marker for two collapsed folds,
        // `expand` would reject it and the whole cut would revert.
        let next_model = TextModel::new(&next);
        let next_folds = compute_after_edit(&folds, text, &next, "xml");
        assert_eq!(folds_of(&next_folds), vec![(0, 2)]);
        assert!(next_folds[0].collapsed);
        let next_view = project(&next_model, &next_folds).unwrap_or_else(|| next.clone());
        assert_eq!(expand(&next_model, &next_folds, &next_view).as_deref(), Some(next.as_str()));
    }

    #[test]
    fn first_different_line_finds_the_first_changed_row() {
        // Identical prefixes: the first differing row is reported.
        assert_eq!(first_different_line("a\nb\nc", "a\nx\nc"), 1);
        // Divergence on the zeroth row.
        assert_eq!(first_different_line("a\nb", "x\nb"), 0);
        // One document is the other's prefix: the shorter one's length stands, the edit
        // only grew or shrank the document at its end.
        assert_eq!(first_different_line("a\nb", "a\nb\nc"), 2);
        assert_eq!(first_different_line("a\nb\nc", "a\nb"), 2);
        // Identical documents report the row count.
        assert_eq!(first_different_line("a\nb", "a\nb"), 2);
        // A trailing newline makes the split count one row more; the shorter side wins.
        assert_eq!(first_different_line("a\nb", "a\nb\n"), 2);
        // Empty documents: the empty side's single (empty) row diverges at 0, or both
        // empty sides agree on one row.
        assert_eq!(first_different_line("", "x"), 0);
        assert_eq!(first_different_line("x", ""), 0);
        assert_eq!(first_different_line("", ""), 1);
    }

    #[test]
    fn close_tag_extracts_the_opening_tags_closing_pair() {
        // A namespaced element: the closing tag travels with the opening one.
        assert_eq!(
            close_tag("<ns2:EndUserData attr=\"1\">"),
            Some("</ns2:EndUserData>".to_owned())
        );
        // Indentation before the tag is not part of it.
        assert_eq!(close_tag("  <a href=\"x\">"), Some("</a>".to_owned()));
        // No opening tag: nothing to mirror, the marker falls back to the plain ellipsis.
        assert_eq!(close_tag("{ \"key\": 1 }"), None);
        assert_eq!(close_tag("<!-- comment -->"), None);
    }

    #[test]
    fn close_tag_handles_the_fold_shapes_the_scanner_produces() {
        // A self-closing tag opens no region: the fold belongs to `<b>`.
        assert_eq!(close_tag("<a/><b>"), Some("</b>".to_owned()));
        // A closer pops its opener: the unmatched `<b>` is the fold's start.
        assert_eq!(close_tag("<a></a><b>"), Some("</b>".to_owned()));
        // A comment left open at the line end is the fold; its mirror is `-->`.
        assert_eq!(close_tag("  <!-- one"), Some("-->".to_owned()));
        // A tag whose `>` lands on a later line still names its fold.
        assert_eq!(close_tag("<ns:Tag"), Some("</ns:Tag>".to_owned()));
        // A same-line comment before a tag does not shadow the tag.
        assert_eq!(close_tag("<!-- c --> <a>"), Some("</a>".to_owned()));
        // The byte-based self-closing check does not panic mid-character: `<a é>` is
        // an ordinary opening tag, so it still names its fold.
        assert_eq!(close_tag("<a é>"), Some("</a>".to_owned()));
    }

    #[test]
    fn the_fold_marker_names_the_outermost_opener() {
        // The fold of line 0 is `<a>`'s, so the marker mirrors `</a>` even though `<b>`
        // opens after it; a construct closed on the line contributes nothing.
        assert_eq!(close_tag("<a><b>"), Some("</a>".to_owned()));
        assert_eq!(close_tag("<a></a><b>"), Some("</b>".to_owned()));
        assert_eq!(folds_of(&compute("<a><b>\nx\n</b>\n</a>", "xml")), vec![(0, 3)]);
    }

    #[test]
    fn angle_brackets_in_text_do_not_break_folds() {
        // `if (a < b) {` is program text, not markup: an opener whose continuation is not
        // attribute content is abandoned, so `</script>` still ends `<script>`.
        let text = "<script>\nif (a < b) { x = 1 }\n</script>";
        assert_eq!(folds_of(&compute(text, "xml")), vec![(0, 2)]);
    }

    #[test]
    fn a_dangling_angle_bracket_yields_to_the_real_closer() {
        // `<y` runs past the line end, but the `</a>` below belongs to `<a>`: the
        // dangling opener must not swallow the closer.
        let text = "<a>\nx <y\n</a>";
        assert_eq!(folds_of(&compute(text, "xml")), vec![(0, 2)]);
    }

    #[test]
    fn an_edit_above_a_collapsed_fold_keeps_it_folded() {
        let text = "<a>\n  x\n</a>\nrest";
        let model = TextModel::new(text);
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        assert_eq!(project(&model, &folds).unwrap(), format!("{FOLD_MARKER}\nrest"));

        // Pressing Enter above the fold inserts a line: the fold shifts by one and stays
        // collapsed, and the projected view is the text the textarea already holds, so
        // the commit does not reset the value (and with it the caret).
        let edited = "line\n<a>\n  x\n</a>\nrest";
        let next = compute_after_edit(&folds, text, edited, "xml");
        assert_eq!(folds_of(&next), vec![(1, 3)]);
        assert!(next[0].collapsed);
        assert_eq!(
            project(&TextModel::new(edited), &next).unwrap(),
            format!("line\n{FOLD_MARKER}\nrest")
        );
    }

    #[test]
    fn an_edit_inside_a_visible_line_keeps_the_fold() {
        let text = "head\n<a>\n  x\n</a>";
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        // Typing within a line changes no line count: the fold keeps its lines.
        let next = compute_after_edit(&folds, text, "headx\n<a>\n  x\n</a>", "xml");
        assert_eq!(folds_of(&next), vec![(1, 3)]);
        assert!(next[0].collapsed);
    }

    #[test]
    fn an_edit_that_destroys_a_fold_unfolds_it() {
        let text = "<a>\n  x\n</a>";
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        // Closing the element on its start line leaves nothing spanning lines.
        let next = compute_after_edit(&folds, text, "<a></a>\n  x\n</a>", "xml");
        assert!(next.is_empty());
    }

    #[test]
    fn a_deleted_line_at_a_fold_boundary_retracks_the_fold() {
        let text = "head\n<a>\n  x\n</a>\nrest\nend";
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;

        // Deleting the line right after the fold's end keeps the fold and its collapse:
        // the edit sits below the fold, so its lines stand.
        let after_end = compute_after_edit(&folds, text, "head\n<a>\n  x\n</a>\nend", "xml");
        assert_eq!(folds_of(&after_end), vec![(1, 3)]);
        assert!(after_end[0].collapsed);

        // Deleting the fold's start line destroys the fold — nothing is left to retrack.
        let at_start = compute_after_edit(&folds, text, "head\n  x\n</a>\nrest\nend", "xml");
        assert!(at_start.is_empty());
    }

    #[test]
    fn an_inserted_line_at_a_fold_boundary_shifts_the_fold() {
        let text = "head\n<a>\n  x\n</a>\nrest";
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;

        // Inserting right above the fold's start line shifts it down by one; the
        // recomputed fold on the shifted lines keeps the collapse.
        let above = compute_after_edit(&folds, text, "head\nnew\n<a>\n  x\n</a>\nrest", "xml");
        assert_eq!(folds_of(&above), vec![(2, 4)]);
        assert!(above[0].collapsed);

        // Inserting right below the fold's end line leaves the fold's own lines alone.
        let below = compute_after_edit(&folds, text, "head\n<a>\n  x\n</a>\nnew\nrest", "xml");
        assert_eq!(folds_of(&below), vec![(1, 3)]);
        assert!(below[0].collapsed);
    }

    #[test]
    fn consecutive_edits_carry_the_fold_step_by_step() {
        let text = "head\n<a>\n  x\n</a>\nrest";
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;

        // Two insertions above the fold in a row: each edit retracks the fold from the
        // state the previous edit left, and the collapse survives both.
        let edited1 = "head\nup\n<a>\n  x\n</a>\nrest";
        let folds1 = compute_after_edit(&folds, text, edited1, "xml");
        assert_eq!(folds_of(&folds1), vec![(2, 4)]);
        assert!(folds1[0].collapsed);

        let edited2 = "head\nup2\nup\n<a>\n  x\n</a>\nrest";
        let folds2 = compute_after_edit(&folds1, edited1, edited2, "xml");
        assert_eq!(folds_of(&folds2), vec![(3, 5)]);
        assert!(folds2[0].collapsed);
    }

    #[test]
    fn adjacent_collapsed_folds_both_shift_over_an_inserted_line() {
        let text = "<a>\nx\n</a>\n<b>\ny\n</b>";
        let mut folds = compute(text, "xml");
        folds[0].collapsed = true;
        folds[1].collapsed = true;

        // An insertion above both folds shifts each of them; both keep their collapse.
        let next = compute_after_edit(&folds, text, "up\n<a>\nx\n</a>\n<b>\ny\n</b>", "xml");
        assert_eq!(folds_of(&next), vec![(1, 3), (4, 6)]);
        assert!(next[0].collapsed && next[1].collapsed);
    }

    #[test]
    fn fold_buttons_follow_the_view_rows() {
        let text = "<a>\n<b>\n  x\n</b>\n</a>\nrest";
        let folds = compute(text, "xml");
        assert_eq!(folds_of(&folds), vec![(0, 4), (1, 3)]);
        // Nothing collapsed: every fold keeps a button on its own line's row.
        assert_eq!(fold_rows(&folds, 6), vec![(0, 0), (1, 1)]);

        // Collapsing the outer fold hides the inner start line, so the inner fold loses
        // its button: the view has the marker row and `rest`.
        let mut outer = folds.clone();
        outer[0].collapsed = true;
        assert_eq!(fold_rows(&outer, 6), vec![(0, 0)]);

        // Collapsing only the inner fold keeps both buttons: the marker sits on row 1.
        let mut inner = folds.clone();
        inner[1].collapsed = true;
        assert_eq!(fold_rows(&inner, 6), vec![(0, 0), (1, 1)]);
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

    #[test]
    fn fold_tail_returns_the_end_lines_remainder_after_the_closer() {
        // The shared-line shape: the end line closes this fold and opens the next one.
        assert_eq!(fold_tail("xml", "<Row>", "</Row>   <Row>"), Some("   <Row>"));
        // Nothing after the closer: nothing to paint.
        assert_eq!(fold_tail("xml", "<a>", "</a>"), None);
        assert_eq!(fold_tail("xml", "<a>", "  </a>  "), None);
        // A `</name>` inside an attribute value is not the fold's closer.
        assert_eq!(fold_tail("xml", "<Row>", "<a x=\"</Row>\">"), None);
        // A comment fold's mirror is `-->`.
        assert_eq!(fold_tail("xml", "  <!-- one", "  --> after"), Some(" after"));
        // JSON: the comma after the closing bracket is part of the tail.
        assert_eq!(fold_tail("json", "{", "  },  "), Some(","));
        assert_eq!(fold_tail("json", "{", "}"), None);
        // No closer on the end line at all.
        assert_eq!(fold_tail("xml", "<a>", "oops"), None);
    }

    #[test]
    fn a_shared_end_line_gives_the_tail_fold_no_button_while_collapsed() {
        // The shared-line shape: the end line closes this fold and opens the next one.
        let mut folds = compute("<a>\n  x\n</a>   <b>\n  y\n</b>", "xml");
        assert_eq!(folds_of(&folds), vec![(0, 2), (2, 4)]);
        // Collapsing the first fold hides the shared line: the tail fold starts inside
        // the hidden region, so it gets no button of its own — its opener is painted on
        // the marker row instead, and the button returns when the fold expands.
        folds[0].collapsed = true;
        assert_eq!(fold_rows(&folds, 5), vec![(0, 0)]);
    }
}
