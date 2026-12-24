//! Ranges the caller asks the editor to paint over the document.
//!
//! `from`/`to` are UTF-16 code unit offsets, the unit the DOM selection APIs and
//! `crate::common::text_diff` speak. A highlight with `line: true` paints whole lines
//! (the compare page's changed-line background), otherwise only the part of the lines the
//! range falls into.

/// A range of the document to paint, with a class from `style/tailwind.css`.
#[derive(Clone, PartialEq)]
pub struct EditorHighlight {
    pub from: usize,
    pub to: usize,
    /// Paint the whole line(s) the range touches instead of a mark inside them.
    pub line: bool,
    /// A static class name (`ce-diff-line-added`, `ce-search-mark`, ...); never user text.
    pub class: &'static str,
}

/// What one overlay line gets painted with: classes on the line box itself plus mark
/// ranges inside it, in UTF-16 offsets relative to the start of the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineDecor {
    pub line_classes: Vec<&'static str>,
    pub marks: Vec<(usize, usize, &'static str)>,
}

/// Splits `highlights` into the decoration of every line, in document order.
///
/// Ranges are clamped to the text; empty or out-of-range ones are dropped, so a stale
/// highlight list after an edit simply paints less instead of panicking.
pub fn split_highlights(
    model: &super::model::TextModel,
    highlights: &[EditorHighlight],
) -> Vec<LineDecor> {
    let mut per_line: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];

    for highlight in highlights {
        if highlight.class.is_empty() {
            continue;
        }

        if highlight.line {
            // A line highlight paints every line its range touches. Clamped and dropped
            // like a mark range, so a stale or empty highlight paints nothing instead of
            // the first or last line.
            let Some((from, to)) = model.clamp_range(highlight.from, highlight.to) else {
                continue;
            };
            let first = model.line_at_utf16(from);
            let last = model.line_at_utf16(to - 1);
            for line in first..=last {
                per_line[line].line_classes.push(highlight.class);
            }
            continue;
        }

        let Some((from, to)) = model.clamp_range(highlight.from, highlight.to) else {
            continue;
        };
        let first = model.line_at_utf16(from);
        let last = model.line_at_utf16(to.saturating_sub(1));

        for line in first..=last {
            let line_start = model.line_start_u16(line);
            let line_end = model.line_end_utf16(line);
            let mark_from = from.max(line_start);
            let mark_to = to.min(line_end);
            if mark_to > mark_from {
                per_line[line].marks.push((
                    mark_from - line_start,
                    mark_to - line_start,
                    highlight.class,
                ));
            }
        }
    }

    per_line
}

/// [`split_highlights`] restricted to a set of document lines: the result has one entry
/// per line of `lines`, in `lines` order (the caller indexes it by position). The
/// windowed paint asks for the rows its window paints, so a highlight list is walked
/// once per repaint but only the lines inside the window are indexed — a 100 000-line
/// document's decoration never materialises whole.
///
/// A highlight touching a line outside `lines` still paints it if `lines` contains it;
/// one whose lines are all outside contributes nothing. Empty or out-of-range highlights
/// are dropped, like the full split.
pub fn split_highlights_in(
    model: &super::model::TextModel,
    highlights: &[EditorHighlight],
    lines: &[usize],
) -> Vec<LineDecor> {
    let mut per_line: Vec<LineDecor> = vec![LineDecor::default(); lines.len()];

    for highlight in highlights {
        if highlight.class.is_empty() {
            continue;
        }
        let Some((from, to)) = model.clamp_range(highlight.from, highlight.to) else {
            continue;
        };
        let first = model.line_at_utf16(from);
        let last = model.line_at_utf16(to.saturating_sub(1));

        for (idx, &line) in lines.iter().enumerate() {
            if line < first || line > last {
                continue;
            }
            if highlight.line {
                per_line[idx].line_classes.push(highlight.class);
                continue;
            }
            let line_start = model.line_start_u16(line);
            let line_end = model.line_end_utf16(line);
            let mark_from = from.max(line_start);
            let mark_to = to.min(line_end);
            if mark_to > mark_from {
                per_line[idx].marks.push((
                    mark_from - line_start,
                    mark_to - line_start,
                    highlight.class,
                ));
            }
        }
    }

    per_line
}

/// Adds search match marks on top of the highlight decoration: every match gets the
/// plain search class, the active one gets the active class.
pub fn add_match_marks(
    model: &super::model::TextModel,
    matches: &[(usize, usize)],
    active: usize,
    decor: &mut [LineDecor],
) {
    for (idx, &(from, to)) in matches.iter().enumerate() {
        let class = if idx == active { "ce-search-mark-active" } else { "ce-search-mark" };
        let Some((from, to)) = model.clamp_range(from, to) else { continue };

        let last = model.len_utf16().saturating_sub(1);
        let first = model.line_at_utf16(from.min(last));
        let last_line = model.line_at_utf16(to.saturating_sub(1).min(last));
        for line in first..=last_line {
            let line_start = model.line_start_u16(line);
            let mark_from = from.max(line_start) - line_start;
            let mark_to = to.min(model.line_end_utf16(line)) - line_start;
            if mark_to > mark_from {
                decor[line].marks.push((mark_from, mark_to, class));
            }
        }
    }
}

/// [`add_match_marks`] restricted to a set of document lines: `decor` has one entry per
/// line of `lines`, in `lines` order (as [`split_highlights_in`] returns), and only the
/// matches touching a line of `lines` mark anything.
pub fn add_match_marks_in(
    model: &super::model::TextModel,
    matches: &[(usize, usize)],
    active: usize,
    lines: &[usize],
    decor: &mut [LineDecor],
) {
    debug_assert_eq!(lines.len(), decor.len());
    let mut marks: Vec<Vec<(usize, usize, &'static str)>> = vec![Vec::new(); lines.len()];

    for (idx, &(from, to)) in matches.iter().enumerate() {
        let class = if idx == active { "ce-search-mark-active" } else { "ce-search-mark" };
        let Some((from, to)) = model.clamp_range(from, to) else { continue };

        let last = model.len_utf16().saturating_sub(1);
        let first = model.line_at_utf16(from.min(last));
        let last_line = model.line_at_utf16(to.saturating_sub(1).min(last));
        for line in first..=last_line {
            let Some(pos) = lines.iter().position(|&l| l == line) else { continue };
            let line_start = model.line_start_u16(line);
            let mark_from = from.max(line_start) - line_start;
            let mark_to = to.min(model.line_end_utf16(line)) - line_start;
            if mark_to > mark_from {
                marks[pos].push((mark_from, mark_to, class));
            }
        }
    }

    for (d, m) in decor.iter_mut().zip(marks) {
        d.marks.extend(m);
    }
}

/// Adds the selection's marks on top of the decoration: the document range the
/// textarea's selection covers (the controller maps the view selection through the fold
/// plan first), painted with `class` like the global `::selection` highlight. Lines in
/// `skip` — the covered marker rows, whose whole-row tint stands in for the marks — get
/// no marks, so the two tints never stack into a darker amber. Hidden lines are skipped
/// naturally: the renderer never paints them. Empty, stale or `None` ranges paint nothing.
pub fn add_selection_marks(
    model: &super::model::TextModel,
    range: Option<(usize, usize)>,
    class: &'static str,
    skip: &[usize],
    decor: &mut [LineDecor],
) {
    let Some((from, to)) = range.and_then(|(from, to)| model.clamp_range(from, to)) else {
        return;
    };
    let last = model.len_utf16().saturating_sub(1);
    let first = model.line_at_utf16(from.min(last));
    let last_line = model.line_at_utf16(to.saturating_sub(1).min(last));
    for line in first..=last_line {
        if skip.contains(&line) {
            continue;
        }
        let line_start = model.line_start_u16(line);
        let mark_from = from.max(line_start) - line_start;
        let mark_to = to.min(model.line_end_utf16(line)) - line_start;
        if mark_to > mark_from {
            decor[line].marks.push((mark_from, mark_to, class));
        }
    }
}

/// [`add_selection_marks`] restricted to a set of document lines: `decor` has one entry
/// per line of `lines`, in `lines` order (as [`split_highlights_in`] returns), and only
/// the lines of `lines` the range touches are marked. The windowed paint asks for the
/// rows its window paints, so the selection's marks resolve through `doc_lines`.
pub fn add_selection_marks_in(
    model: &super::model::TextModel,
    range: Option<(usize, usize)>,
    class: &'static str,
    lines: &[usize],
    skip: &[usize],
    decor: &mut [LineDecor],
) {
    debug_assert_eq!(lines.len(), decor.len());
    let Some((from, to)) = range.and_then(|(from, to)| model.clamp_range(from, to)) else {
        return;
    };
    let last = model.len_utf16().saturating_sub(1);
    let first = model.line_at_utf16(from.min(last));
    let last_line = model.line_at_utf16(to.saturating_sub(1).min(last));
    for (idx, &line) in lines.iter().enumerate() {
        if line < first || line > last_line || skip.contains(&line) {
            continue;
        }
        let line_start = model.line_start_u16(line);
        let mark_from = from.max(line_start) - line_start;
        let mark_to = to.min(model.line_end_utf16(line)) - line_start;
        if mark_to > mark_from {
            decor[idx].marks.push((mark_from, mark_to, class));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_highlight_is_split_per_line() {
        let model = super::super::model::TextModel::new("hello\nworld");
        let decor = split_highlights(
            &model,
            &[EditorHighlight { from: 4, to: 9, line: false, class: "m" }],
        );
        assert_eq!(decor[0].line_classes, Vec::<&str>::new());
        assert_eq!(decor[0].marks, vec![(4, 5, "m")]);
        assert_eq!(decor[1].marks, vec![(0, 3, "m")]);
    }

    #[test]
    fn line_highlight_paints_whole_lines() {
        let model = super::super::model::TextModel::new("one\ntwo\nthree");
        let decor = split_highlights(
            &model,
            &[EditorHighlight { from: 4, to: 9, line: true, class: "ce-diff-line-added" }],
        );
        assert_eq!(decor[0].line_classes, Vec::<&str>::new());
        assert_eq!(decor[1].line_classes, vec!["ce-diff-line-added"]);
        assert_eq!(decor[2].line_classes, vec!["ce-diff-line-added"]);
        assert!(decor[1].marks.is_empty());
    }

    #[test]
    fn out_of_range_and_empty_highlights_are_dropped() {
        let model = super::super::model::TextModel::new("ab");
        let decor = split_highlights(
            &model,
            &[
                EditorHighlight { from: 50, to: 99, line: false, class: "m" },
                EditorHighlight { from: 2, to: 2, line: false, class: "m" },
            ],
        );
        assert_eq!(decor, vec![LineDecor::default()]);
    }

    #[test]
    fn line_highlights_are_clamped_and_dropped_like_marks() {
        let model = super::super::model::TextModel::new("one\ntwo");
        let decor = split_highlights(
            &model,
            &[
                // Stale: entirely past the text — dropped, the last line stays clean.
                EditorHighlight { from: 50, to: 99, line: true, class: "stale" },
                // Empty: touches no range — dropped, the first line stays clean.
                EditorHighlight { from: 0, to: 0, line: true, class: "empty" },
                // Inverted — dropped.
                EditorHighlight { from: 3, to: 1, line: true, class: "inverted" },
            ],
        );
        assert_eq!(decor, vec![LineDecor::default(); model.line_count()]);

        // A range running past the end clamps to the text instead of painting past it.
        let decor = split_highlights(
            &model,
            &[EditorHighlight { from: 6, to: 99, line: true, class: "edge" }],
        );
        assert_eq!(decor[1].line_classes, vec!["edge"]);
        assert_eq!(decor[0].line_classes, Vec::<&str>::new());
    }

    #[test]
    fn range_split_restricted_to_lines_indexes_by_position() {
        let model = super::super::model::TextModel::new("one\ntwo\nthree\nfour");
        let decor = split_highlights_in(
            &model,
            &[
                EditorHighlight { from: 4, to: 9, line: false, class: "m" },
                EditorHighlight { from: 0, to: 3, line: true, class: "line" },
            ],
            // Out of order and non-contiguous: the entries follow `lines`, not the lines.
            &[2, 0],
        );
        // `lines` = [2, 0]: entry 0 is line 2, entry 1 is line 0.
        // h1 (4..9, `two\nt`) touches doc lines 1 and 2: only line 2 is in `lines`, at
        // entry 0, and only its `t` overlaps the range — the mark is `(0, 1)`.
        assert_eq!(decor[0].line_classes, Vec::<&str>::new());
        assert_eq!(decor[0].marks, vec![(0, 1, "m")]);
        // h2 (0..3, `one`, line: true) touches doc line 0, entry 1.
        assert_eq!(decor[1].line_classes, vec!["line"]);
        assert_eq!(decor[1].marks, Vec::<(usize, usize, &str)>::new());
    }

    #[test]
    fn range_split_in_paints_only_the_lines_it_is_asked_for() {
        let model = super::super::model::TextModel::new("a\nb\nc");
        let decor = split_highlights_in(
            &model,
            &[EditorHighlight { from: 0, to: 1, line: true, class: "x" }],
            &[0],
        );
        assert_eq!(decor.len(), 1);
        assert_eq!(decor[0].line_classes, vec!["x"]);
        // Empty class never paints; a stale range is dropped.
        let decor = split_highlights_in(
            &model,
            &[EditorHighlight { from: 5, to: 9, line: false, class: "stale" }],
            &[0, 1, 2],
        );
        assert_eq!(decor, vec![LineDecor::default(); 3]);
    }

    #[test]
    fn match_marks_restricted_to_lines_paint_only_those() {
        let model = super::super::model::TextModel::new("one two\nthree two");
        let mut decor = vec![LineDecor::default(); 1];
        add_match_marks_in(&model, &[(4, 7), (14, 17)], 1, &[0], &mut decor);
        assert_eq!(
            decor[0].marks,
            vec![(4, 7, "ce-search-mark")],
            "match 0 on line 0, marked; the active one (match 1, line 1) is outside"
        );
        // The active match lands on a painted line too.
        let mut decor = vec![LineDecor::default(); 2];
        add_match_marks_in(&model, &[(4, 7), (14, 17)], 1, &[0, 1], &mut decor);
        assert_eq!(decor[1].marks, vec![(6, 9, "ce-search-mark-active")]);
        // A match outside the requested lines contributes nothing.
        let mut decor = vec![LineDecor::default(); 1];
        add_match_marks_in(&model, &[(14, 17)], 0, &[0], &mut decor);
        assert_eq!(decor[0].marks, Vec::<(usize, usize, &str)>::new());
    }

    #[test]
    fn the_active_match_is_marked_apart_from_the_others() {
        let model = super::super::model::TextModel::new("one two\nthree two");
        let mut decor = split_highlights(
            &model,
            &[EditorHighlight { from: 4, to: 7, line: false, class: "ce-diff-line-added" }],
        );
        // Offsets are UTF-16 units of the whole document, relative marks come out per line.
        add_match_marks(&model, &[(4, 7), (14, 17)], 1, &mut decor);
        assert_eq!(decor[0].marks, vec![(4, 7, "ce-diff-line-added"), (4, 7, "ce-search-mark")]);
        assert_eq!(decor[1].marks, vec![(6, 9, "ce-search-mark-active")]);

        // A stale match offset after an edit paints nothing.
        let mut decor = vec![LineDecor::default(); 2];
        add_match_marks(&model, &[(90, 95)], 0, &mut decor);
        assert_eq!(decor, vec![LineDecor::default(); 2]);
    }

    #[test]
    fn selection_marks_split_per_line_and_skip_their_lines() {
        let model = super::super::model::TextModel::new("hello\nworld");
        let mut decor = split_highlights(&model, &[]);
        add_selection_marks(&model, Some((4, 9)), "ce-sel-mark", &[], &mut decor);
        assert_eq!(decor[0].marks, vec![(4, 5, "ce-sel-mark")]);
        assert_eq!(decor[1].marks, vec![(0, 3, "ce-sel-mark")]);

        // The skip set keeps the tinted rows clear: no mark stacks under the tint.
        let mut decor = split_highlights(&model, &[]);
        add_selection_marks(&model, Some((4, 9)), "ce-sel-mark", &[0], &mut decor);
        assert_eq!(decor[0].marks, Vec::<(usize, usize, &str)>::new());
        assert_eq!(decor[1].marks, vec![(0, 3, "ce-sel-mark")]);

        // `None`, empty and stale ranges paint nothing.
        let mut decor = split_highlights(&model, &[]);
        add_selection_marks(&model, None, "ce-sel-mark", &[], &mut decor);
        add_selection_marks(&model, Some((2, 2)), "ce-sel-mark", &[], &mut decor);
        add_selection_marks(&model, Some((50, 99)), "ce-sel-mark", &[], &mut decor);
        assert_eq!(decor, vec![LineDecor::default(); 2]);
    }

    #[test]
    fn selection_marks_in_paint_only_the_lines_and_skip_their_positions() {
        let model = super::super::model::TextModel::new("one\ntwo\nthree");
        // `lines` = [1, 0]: entry 0 is line 1, entry 1 is line 0. The range (2, 10)
        // touches lines 0 and 1 (line 2 is outside `lines`, so nothing resolves to it).
        let mut decor = vec![LineDecor::default(); 2];
        add_selection_marks_in(&model, Some((2, 10)), "ce-sel-mark", &[1, 0], &[], &mut decor);
        // Line 0: mark from max(2, 0) = 2 to min(10, 3) = 3 → (2, 3).
        // Line 1: mark from max(2, 4) - 4 = 0 to min(10, 7) - 4 = 3 → (0, 3).
        assert_eq!(decor[0].marks, vec![(0, 3, "ce-sel-mark")]);
        assert_eq!(decor[1].marks, vec![(2, 3, "ce-sel-mark")]);

        // The skip set keeps the tinted rows clear.
        let mut decor = vec![LineDecor::default(); 2];
        add_selection_marks_in(&model, Some((2, 10)), "ce-sel-mark", &[1, 0], &[1], &mut decor);
        assert_eq!(decor[0].marks, Vec::<(usize, usize, &str)>::new());
        assert_eq!(decor[1].marks, vec![(2, 3, "ce-sel-mark")]);

        // `None` paints nothing.
        let mut decor = vec![LineDecor::default(); 2];
        add_selection_marks_in(&model, None, "ce-sel-mark", &[0, 1], &[], &mut decor);
        assert_eq!(decor, vec![LineDecor::default(); 2]);
    }
}
