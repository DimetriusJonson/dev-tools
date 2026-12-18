//! The painted-row window: which view rows the overlay paints for the current scroll
//! position, and the spacer heights that keep the overlay's scroll range at the
//! document's full height.
//!
//! Everything here is pure arithmetic over view rows (the rows of the projected view,
//! not document lines: a collapsed fold is a single row), so it is unit-tested on the
//! host. `line_h == 0` means "not measured yet": the window then covers everything.

use super::fold::ViewLine;
use super::render::FoldButton;

/// Below this many view rows the overlay is painted in full: the window machinery
/// (spacers, state restore) would cost more than it saves, and a full paint is the
/// instant rollback of the virtualization by one constant.
pub const VIRTUAL_MIN_ROWS: usize = 300;

/// A half-open range `[first, last)` of painted view rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowWindow {
    pub first: usize,
    pub last: usize,
}

/// The rows to paint for `scroll_top`: the rows intersecting `[scroll_top,
/// scroll_top + client_h)` plus `overscan` rows on each side, clamped to
/// `[0, total_rows)`. With `line_h == 0` (unmeasured) or a degenerate viewport the
/// window covers everything, so the first paint is always complete.
pub fn row_window(
    scroll_top: f64,
    line_h: f64,
    client_h: f64,
    overscan: usize,
    total_rows: usize,
) -> RowWindow {
    if line_h <= 0.0 || total_rows == 0 {
        return RowWindow { first: 0, last: total_rows };
    }
    let scroll_top = scroll_top.max(0.0);
    let first_visible = (scroll_top / line_h).floor() as usize;
    let first = first_visible.saturating_sub(overscan).min(total_rows);
    // The first row *below* the viewport: the last painted row is one past it, plus
    // the overscan below.
    let below = ((scroll_top + client_h) / line_h).ceil() as usize;
    let last = below.saturating_add(overscan).min(total_rows).max(first);
    RowWindow { first, last }
}

/// The spacer heights in px: the rows above and below the window. Their sum plus the
/// window's own rows is the document's full height, so the overlay's `scrollHeight`
/// (and with it the synced scroll) stays at the document's range.
pub fn spacer_heights(w: RowWindow, total_rows: usize, line_h: f64) -> (f64, f64) {
    let top = w.first.min(total_rows) as f64 * line_h;
    let bottom = total_rows.saturating_sub(w.last.min(total_rows)) as f64 * line_h;
    (top, bottom)
}

/// The plan's painted entries in view order: the plan without its [`ViewLine::Hidden`]
/// entries, so a position in the result *is* a view row. A [`RowWindow`] ranges view rows,
/// which is why the window works on this projection and not on the plan itself: indexing
/// the plan by its entry positions would shift the painted content below a fold's hidden
/// entries. Its length is the plan's [`crate::components::ui::code_editor::fold::view_row_count`].
pub fn painted_rows(plan: &[ViewLine]) -> Vec<ViewLine> {
    plan.iter().filter(|entry| !matches!(entry, ViewLine::Hidden(_))).copied().collect()
}

/// The rows a window paints: the painted rows clamped to `[first, last)`, so the result
/// holds `last - first` entries whenever the window lies inside the view, and the spacers
/// plus those entries keep the layer at the document's full height.
pub fn rows_in_window(painted: &[ViewLine], w: RowWindow) -> &[ViewLine] {
    let first = w.first.min(painted.len());
    let last = w.last.min(painted.len()).max(first);
    &painted[first..last]
}

/// The scroll position that reveals view row `row`: the smallest move from `scroll_top`
/// that puts the whole row inside `[top, top + client_h)`. A row already fully visible
/// keeps the scroll where it is. The caller clamps the result to the textarea's own
/// scroll range; a degenerate input (unmeasured row height, zero-height viewport) leaves
/// the scroll alone, like [`row_window`] leaves the window complete.
pub fn reveal_row(scroll_top: f64, line_h: f64, client_h: f64, row: usize) -> f64 {
    if line_h <= 0.0 || client_h <= 0.0 {
        return scroll_top;
    }
    let top = scroll_top.max(0.0);
    let row_top = row as f64 * line_h;
    let row_bottom = row_top + line_h;
    let mut target = top;
    if row_top < top {
        target = row_top;
    }
    if row_bottom > target + client_h {
        target = row_bottom - client_h;
    }
    target.max(0.0)
}

/// The fold buttons whose row falls inside the window; buttons are positioned by
/// their absolute row, so filtering keeps them aligned without any offset math.
pub fn fold_buttons_in_window(buttons: &[FoldButton], w: RowWindow) -> &[FoldButton] {
    let from = buttons.partition_point(|b| b.row < w.first).min(buttons.len());
    let to = from + buttons[from..].iter().take_while(|b| b.row < w.last).count();
    buttons[from..to].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn btn(row: usize) -> FoldButton {
        FoldButton { row, start: row, collapsed: false }
    }

    #[test]
    fn a_document_shorter_than_the_screen_paints_everything() {
        // 10 rows, a 1000px viewport at 20px/row: everything is visible.
        let w = row_window(0.0, 20.0, 1000.0, 5, 10);
        assert_eq!(w, RowWindow { first: 0, last: 10 });
        assert_eq!(spacer_heights(w, 10, 20.0), (0.0, 0.0));
    }

    #[test]
    fn an_unmeasured_line_height_paints_everything() {
        let w = row_window(1234.0, 0.0, 600.0, 5, 10_000);
        assert_eq!(w, RowWindow { first: 0, last: 10_000 });
        assert_eq!(spacer_heights(w, 10_000, 0.0), (0.0, 0.0));
    }

    #[test]
    fn scrolling_to_the_end_clamps_and_keeps_the_height() {
        let total = 10_000;
        let line_h = 20.0;
        // Past the end: the window clamps to the document and the spacers still add
        // up to the full height.
        let w = row_window(1e9, 20.0, 600.0, 5, total);
        assert_eq!(w.last, total);
        assert!(w.first > 0);
        let (top, bottom) = spacer_heights(w, total, line_h);
        assert_eq!(top + bottom + (w.last - w.first) as f64 * line_h, total as f64 * line_h);
        // A window at the very end has no rows below it.
        assert_eq!(bottom, 0.0);
    }

    #[test]
    fn the_window_covers_the_viewport_and_grows_with_overscan() {
        let line_h = 20.0;
        let w = row_window(1000.0, line_h, 600.0, 5, 10_000);
        // Visible rows: 50..80; with overscan 5: 45..85.
        assert_eq!(w, RowWindow { first: 45, last: 85 });
        // Monotonic in the scroll position.
        let prev = row_window(980.0, line_h, 600.0, 5, 10_000);
        assert!(w.first >= prev.first && w.last >= prev.last);
        // A bigger viewport paints at least as much.
        let big = row_window(1000.0, line_h, 5000.0, 5, 10_000);
        assert!(big.first <= w.first && big.last >= w.last);
    }

    #[test]
    fn the_spacers_plus_the_window_rows_are_the_full_height() {
        for scroll in [0.0, 137.5, 1000.0, 99_999.0] {
            let w = row_window(scroll, 20.0, 601.0, 7, 5000);
            let (top, bottom) = spacer_heights(w, 5000, 20.0);
            assert_eq!(top + bottom + (w.last - w.first) as f64 * 20.0, 5000.0 * 20.0);
            assert!(w.first <= w.last);
        }
    }

    #[test]
    fn the_window_indexes_the_plans_painted_rows_not_its_entries() {
        // A fold collapsed at line 1 hides lines 2..3: the plan carries two hidden
        // entries that consume no view row, so every row after the fold sits at a lower
        // index in the plan than in the view.
        let plan = vec![
            ViewLine::Doc(0),
            ViewLine::Marker(1, 3),
            ViewLine::Hidden(2),
            ViewLine::Hidden(3),
            ViewLine::Doc(4),
            ViewLine::Doc(5),
            ViewLine::Doc(6),
            ViewLine::Doc(7),
        ];
        assert_eq!(super::super::fold::view_row_count(&plan), 6);

        let painted = painted_rows(&plan);
        assert_eq!(painted.len(), super::super::fold::view_row_count(&plan));
        // The whole view paints every painted entry — the marker but no hidden rows.
        assert_eq!(painted[1], ViewLine::Marker(1, 3));
        assert!(!painted.iter().any(|e| matches!(e, ViewLine::Hidden(_))));

        // View rows [2, 5) are lines 4, 5, 6 — not the plan entries at positions 2..5,
        // which would paint the hidden lines and stop one row short of the viewport.
        let rows = rows_in_window(&painted, RowWindow { first: 2, last: 5 });
        assert_eq!(rows, &[ViewLine::Doc(4), ViewLine::Doc(5), ViewLine::Doc(6)]);

        // Every window paints exactly its own row count, so the spacers plus its rows
        // keep the layer at the full document height.
        for w in [
            RowWindow { first: 0, last: 6 },
            RowWindow { first: 1, last: 3 },
            RowWindow { first: 4, last: 6 },
            RowWindow { first: 5, last: 6 },
        ] {
            assert_eq!(rows_in_window(&painted, w).len(), w.last - w.first);
        }

        // A window past the end of the view is clamped, never out of bounds.
        assert!(rows_in_window(&painted, RowWindow { first: 4, last: 99 }).len() <= 6);
        assert_eq!(rows_in_window(&painted, RowWindow { first: 6, last: 9 }).len(), 0);
    }

    #[test]
    fn reveal_row_moves_the_minimum_to_make_the_row_visible() {
        // 20px rows, a 100px viewport: rows sit at [row*20, row*20+20).
        // A row below the viewport: scroll until its bottom edge meets the viewport's.
        assert_eq!(reveal_row(0.0, 20.0, 100.0, 6), 40.0); // row [120,140) → top 40
        // A row above it: scroll up until its top edge meets the viewport's.
        assert_eq!(reveal_row(200.0, 20.0, 100.0, 3), 60.0); // row [60,80) → top 60
        // A row already fully visible: the scroll stands.
        assert_eq!(reveal_row(100.0, 20.0, 100.0, 5), 100.0); // row [100,120) ⊂ [100,200)
        assert_eq!(reveal_row(30.0, 20.0, 100.0, 5), 30.0); // row [100,120) ⊂ [30,130)
        // A row straddling an edge is pulled fully into view — the minimum move that
        // reveals the whole row, not the whole viewport jump.
        assert_eq!(reveal_row(110.0, 20.0, 100.0, 5), 100.0); // row [100,120), 10px cut off
    }

    #[test]
    fn reveal_row_clamps_and_ignores_degenerate_input() {
        // Row 0 and a negative scroll never go above the top.
        assert_eq!(reveal_row(500.0, 20.0, 100.0, 0), 0.0);
        assert_eq!(reveal_row(-50.0, 20.0, 100.0, 0), 0.0);
        // An unmeasured row height or a hidden (zero-height) viewport leaves the scroll.
        assert_eq!(reveal_row(123.0, 0.0, 100.0, 7), 123.0);
        assert_eq!(reveal_row(123.0, 20.0, 0.0, 7), 123.0);
    }

    #[test]
    fn fold_buttons_are_filtered_by_their_row() {
        let buttons = vec![btn(0), btn(3), btn(9), btn(50), btn(51)];
        let w = RowWindow { first: 4, last: 51 };
        let in_window = fold_buttons_in_window(&buttons, w);
        assert_eq!(in_window.iter().map(|b| b.row).collect::<Vec<_>>(), vec![9, 50]);
        // The full window keeps everything; an empty window keeps nothing.
        assert_eq!(fold_buttons_in_window(&buttons, RowWindow::default()).len(), 0);
        assert_eq!(fold_buttons_in_window(&buttons, RowWindow { first: 0, last: 100 }).len(), 5);
    }
}
