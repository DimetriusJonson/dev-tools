//! The controller: shared state behind an `Arc` plus the DOM nodes it paints into.
//!
//! Every change (typing, an external value, a language switch, new highlights, a search)
//! funnels through [`EditorController::render`], which rebuilds the overlay HTML and
//! assigns it to `.ce-lines` in one shot. The component owns the Leptos signals and the
//! event handlers; this type owns the text model and the decoration on top of it.

use leptos::html::{Div, Textarea};
use leptos::prelude::*;
use std::sync::{Arc, Mutex};

use super::fold::{self, Fold};
use super::highlights::{self, EditorHighlight, LineDecor, add_match_marks, split_highlights};
use super::model::TextModel;
use super::render::{self, FoldButton, LineRender};
use super::search::find_matches;
use super::syntax::{Lexer, LexerState};
use super::view_window::{self, RowWindow, VIRTUAL_MIN_ROWS};
/// Above this an editable editor stops painting tokens, gutter and diff marks and lets
/// the plain textarea show the text: rebuilding an overlay for a huge document on every
/// keystroke would cost more than the highlighting is worth. A read-only editor has no
/// per-keystroke funnel (it repaints on an explicit action only), so size never degrades
/// it; the thresholds are an editing-cost guard, not a rendering limit.
const PLAIN_LINE_THRESHOLD: usize = 20_000;
/// The byte limit counts UTF-8 **bytes**, not characters: multibyte text (Cyrillic, CJK)
/// reaches it sooner than a "1 MB" reading suggests. That is deliberate — the guard is an
/// editing-cost limit over what the browser has to lay out, and bytes are what it lays out.
const PLAIN_BYTE_THRESHOLD: usize = 1_000_000;
/// A read-only editor repaints on explicit actions only, so document size never costs it
/// per keystroke; beyond this hard limit the full-size overlay itself hangs WebKit, and
/// the editor degrades to a plain textarea. Trade-off: past the limit a read-only file
/// loses gutter, tokens and diff marks.
const READ_ONLY_PLAIN_LINE_THRESHOLD: usize = 100_000;
const READ_ONLY_PLAIN_BYTE_THRESHOLD: usize = 5_000_000;
/// Rows painted above and below the viewport on top of the visible ones: a fast scroll
/// outpaces a repaint by more than the visible rows, and the overscan is what keeps the
/// window ahead of it.
const OVERSCAN: usize = 5;

/// Everything the editor paints: the text model plus the decoration on top of it.
pub struct EditorState {
    pub model: TextModel,
    pub lang: String,
    pub highlights: Vec<EditorHighlight>,
    /// Non-overlapping `[from, to)` UTF-16 ranges of the active search query.
    pub matches: Vec<(usize, usize)>,
    /// The active search query; empty means no search decoration.
    pub query: String,
    /// Index of the active match into [`matches`](EditorState::matches).
    pub active: usize,
    /// True between `compositionstart` and `compositionend`.
    pub composing: bool,
    /// True when the value is read-only; the size guard uses different limits for it.
    pub read_only: bool,
    /// The foldable regions of the document, sorted by start and all unfolded; recomputed
    /// with the text and the language.
    pub folds: Vec<Fold>,
    /// `(collapse, expand)` labels for the fold buttons in the current locale; the
    /// component keeps them in sync with the locale.
    pub fold_labels: (String, String),
    /// Whether the overlay has been painted since the last text change; the component
    /// uses it to trigger the initial paint after the mount.
    pub painted: bool,
    /// The lexer state **after** each document line, indexed like the model's lines;
    /// built lazily (see [`ensure_line_states`](EditorState::ensure_line_states)) and
    /// invalidated from the first changed line on an edit. Three bools per line, so a
    /// 100 000-line document costs ~300 KB — and lets a windowed paint restore the
    /// lexing state at its first line instead of scanning the whole document.
    line_states: Vec<LexerState>,
    /// `(root width, root height, textarea content width)` at the last paint or
    /// relayout — the baseline [`relayout`](EditorController::relayout) compares
    /// against, so a resize event that changed nothing in the editor's box is a no-op.
    last_relayout: (i32, i32, i32),
    /// The painted row height in px, measured from the first `.ce-line` after a paint
    /// (fallback: the computed font size times the 1.5 line height); 0 until the first
    /// measurement, which keeps the first paint unwindowed.
    line_h_px: f64,
    /// The window of view rows the overlay currently paints; `None` while the whole
    /// document is painted (small documents, the unmeasured first paint, plain mode).
    window: Option<RowWindow>,
    /// Whether the overlay is painted windowed: the scroll handler repaints only when
    /// the window it computes differs from [`window`](EditorState::window).
    windowed: bool,
    /// The painted row count (the view's rows with collapsed folds, the document's lines
    /// otherwise), cached by the last paint: the scroll handler needs it per event and
    /// must not rebuild the fold plan to get it.
    total_rows: usize,
}

impl EditorState {
    pub fn new(text: &str, lang: &str, read_only: bool) -> Self {
        Self {
            model: TextModel::new(text),
            lang: lang.to_owned(),
            highlights: Vec::new(),
            matches: Vec::new(),
            active: 0,
            query: String::new(),
            composing: false,
            read_only,
            folds: fold::compute(text, lang),
            fold_labels: (String::new(), String::new()),
            painted: false,
            line_states: Vec::new(),
            last_relayout: (0, 0, 0),
            line_h_px: 0.0,
            window: None,
            windowed: false,
            total_rows: 0,
        }
    }

    /// Clears the lexer state cache: a language switch changes the meaning of every
    /// carried state, so nothing below survives it.
    pub fn clear_line_states(&mut self) {
        self.line_states.clear();
    }

    /// True when the editor degrades to a plain textarea: no tokens, gutter or marks.
    /// An editable editor degrades by input cost; a read-only editor only past the hard
    /// limit where the overlay itself hangs WebKit.
    pub fn is_plain(&self) -> bool {
        if self.read_only {
            self.model.line_count() > READ_ONLY_PLAIN_LINE_THRESHOLD
                || self.model.text().len() > READ_ONLY_PLAIN_BYTE_THRESHOLD
        } else {
            self.model.line_count() > PLAIN_LINE_THRESHOLD
                || self.model.text().len() > PLAIN_BYTE_THRESHOLD
        }
    }

    /// The lexer state **after** document line `i`, building the cache lazily up to it.
    /// The states are carried line to line, so the build always starts from the last
    /// cached one; a full build scans the document once, which is no more work than the
    /// un-windowed paint used to do.
    pub fn ensure_line_states(&mut self, upto: usize) {
        let upto = upto.min(self.model.line_count());
        let mut lexer = Lexer::new();
        if let Some(last) = self.line_states.last() {
            lexer.restore(*last);
        }
        for i in self.line_states.len()..upto {
            lexer.skip_line(&self.lang, self.model.line_text(i));
            self.line_states.push(lexer.state());
        }
    }

    /// Drops the cached states from the first changed line on: an edit changed the text
    /// there, so every state below may differ. The scan stops early (the rule from
    /// `codemirror-rust-port-plan.md` §3.2) where the recomputed state matches the cached
    /// one again **and** every line below is text-identical — then the cached tail was
    /// built under identical conditions and stands. A typical single-line edit keeps the
    /// whole tail below the edit valid; a line-shifting edit rebuilds the cache lazily.
    fn invalidate_line_states(&mut self, old_text: &str) {
        let new_text = self.model.text();
        let first = fold::first_different_line(old_text, new_text);
        if self.line_states.len() <= first {
            return; // nothing cached below the edit
        }
        let old_lines: Vec<&str> = old_text.split('\n').collect();
        let new_lines: Vec<&str> = new_text.split('\n').collect();
        let mut lexer = Lexer::new();
        if first > 0 {
            lexer.restore(self.line_states[first - 1]);
        }
        let mut i = first;
        let stop = self.line_states.len();
        while i < stop && i < new_lines.len() {
            lexer.skip_line(&self.lang, new_lines[i]);
            let state = lexer.state();
            let unchanged = state == self.line_states[i];
            self.line_states[i] = state;
            if unchanged && old_lines.get(i + 1..) == Some(&new_lines[i + 1..]) {
                // The cached tail was built under identical conditions: keep it.
                break;
            }
            i += 1;
        }
        // A document shorter than the cache leaves stale entries past its last line.
        self.line_states.truncate(stop.min(new_lines.len()));
    }
}

/// The controller: shared state behind an `Arc` plus the DOM nodes it paints into.
#[derive(Clone)]
pub struct EditorController {
    pub state: Arc<Mutex<EditorState>>,
    pub lines_ref: NodeRef<leptos::html::Div>,
    pub textarea_ref: NodeRef<Textarea>,
    pub root_ref: NodeRef<leptos::html::Div>,
    /// The fold buttons live in their own absolutely positioned layer above the
    /// textarea; its content is rebuilt by [`render`](EditorController::render).
    pub fold_layer_ref: NodeRef<leptos::html::Div>,
}

impl EditorController {
    pub fn new(
        state: Arc<Mutex<EditorState>>,
        lines_ref: NodeRef<Div>,
        textarea_ref: NodeRef<Textarea>,
        root_ref: NodeRef<Div>,
        fold_layer_ref: NodeRef<Div>,
    ) -> Self {
        Self { state, lines_ref, textarea_ref, root_ref, fold_layer_ref }
    }

    /// Replaces the text of the model and re-runs an active search against the new text.
    /// The folds are recomputed for the new text, carrying the collapsed state across the
    /// lines the edit shifted; the language switch keeps its own funnel. The textarea is
    /// re-projected onto the new view: the model is the source of truth here, and a
    /// textarea still holding an old collapsed view (with its markers) must not keep them
    /// — the next commit would read the markers as document text.
    pub fn set_text(&self, text: &str) {
        {
            let mut state = self.state.lock().unwrap();
            if state.model.text() == text {
                return;
            }
            let old = state.model.text().to_owned();
            state.model = TextModel::new(text);
            state.painted = false;
            state.invalidate_line_states(&old);
            state.folds =
                fold::compute_after_edit(&state.folds, &old, state.model.text(), &state.lang);
            // Plain mode paints no overlay and no fold buttons, so a collapsed fold would
            // hide lines the user can neither see nor unfold: there the view is the plain
            // document, with no marker lines.
            if state.is_plain() {
                for fold in &mut state.folds {
                    fold.collapsed = false;
                }
            }
            if !state.query.is_empty() {
                state.matches = find_matches(state.model.text(), &state.query);
                // The document changed under the query: the active match is stale, so the
                // navigation restarts at the first one (the count reflects the new text).
                state.active = 0;
            } else {
                state.matches = Vec::new();
            }
        }
        if let Some(textarea) = self.textarea_ref.get_untracked() {
            let view = {
                let state = self.state.lock().unwrap();
                fold::project(&state.model, &state.folds)
                    .unwrap_or_else(|| state.model.text().to_owned())
            };
            if textarea.value() != view {
                let _ = textarea.set_value(&view);
            }
        }
    }

    /// Rebuilds the overlay HTML from the current state and assigns it to `.ce-lines`,
    /// and rebuilds the fold-button layer. Full repaint: the fold plan and the whole
    /// decoration are rebuilt, and the painted rows are the current scroll window (or
    /// the whole document while it is small or the line height is unmeasured).
    pub fn render(&self) {
        self.paint(true);
    }

    /// The scroll handler's repaint: the layers follow the textarea's scroll, and when
    /// the computed row window moved, the overlay repaints for it. The window comparison
    /// is what keeps a scroll inside the painted window from touching `innerHTML` at all
    /// — a repaint resets the layers' scroll, so it must stay rare. Mid-composition the
    /// overlay is hidden, so only the scroll sync runs.
    pub fn paint_window(&self) {
        let windowed = { self.state.lock().unwrap().windowed };
        if !windowed {
            self.sync_scroll();
            return;
        }
        let repaint = {
            let state = self.state.lock().unwrap();
            if state.composing {
                false
            } else {
                match self.current_window(&state) {
                    Some(w) => state.window != Some(w),
                    None => false,
                }
            }
        };
        if repaint {
            self.paint(false);
        } else {
            self.sync_scroll();
        }
    }

    /// The core repaint. `force` (a `render()` call) always repaints; a window repaint
    /// (`force == false`) is a no-op while the computed window stands, so the scroll
    /// handler can call it per event cheaply.
    fn paint(&self, force: bool) {
        let Some(root) = self.root_ref.get_untracked() else { return };
        let Some(lines_el) = self.lines_ref.get_untracked() else { return };

        let mut state = self.state.lock().unwrap();

        // The gutter is sized by the digit count of the last line number; the textarea's
        // padding follows through the same attribute.
        let digits = state.model.line_count().max(1).ilog10() as usize + 1;
        let _ = root.set_attribute("data-digits", &digits.to_string());

        if state.is_plain() {
            let _ = root.class_list().add_1("ce-plain");
            state.painted = true;
            state.window = None;
            state.windowed = false;
            state.last_relayout = self.layout_metrics();
            // Repainting reflows the layers' content, so the scroll position is copied
            // back here too: a repaint while scrolled would otherwise reset the layers.
            self.sync_scroll();
            return;
        }
        let _ = root.class_list().remove_1("ce-plain");

        // The plan and the row count every window computation follows.
        let plan = fold::view_plan(&state.folds, state.model.line_count());
        state.total_rows =
            plan.as_deref().map(fold::view_row_count).unwrap_or(state.model.line_count());

        // The window to paint: the whole document while it is small (the window machinery
        // would cost more than it saves — and is the one-constant rollback), while the
        // line height is still unmeasured (the first paint: a full paint is its fallback)
        // or while the editor has no box (a hidden root measures zero, and a zero-height
        // viewport would paint an empty window).
        let window = if state.total_rows > VIRTUAL_MIN_ROWS && state.line_h_px > 0.0 {
            self.current_window(&state)
        } else {
            None
        };
        let window = match (&window, force) {
            // A window repaint whose window stands changes nothing: keep the painted rows.
            (Some(w), false) if state.window == Some(*w) => return,
            _ => window,
        };

        // The fold buttons live in their own layer; plain mode has no fold layer. The
        // windowed layer carries only the buttons whose row is painted — they position
        // themselves by the row, so the filtered set stays aligned — while the sizer keeps
        // the document's full height, so the layer's scroll range does not change.
        let fold_layer_html = {
            let buttons: Vec<FoldButton> = fold::fold_rows(&state.folds, state.model.line_count())
                .into_iter()
                .map(|(row, start)| FoldButton {
                    row,
                    start,
                    collapsed: state.folds.iter().any(|f| f.start == start && f.collapsed),
                })
                .collect();
            let buttons = window
                .map(|w| view_window::fold_buttons_in_window(&buttons, w))
                .unwrap_or(buttons.as_slice());
            render::render_fold_layer(
                buttons,
                &state.fold_labels.0,
                &state.fold_labels.1,
                state.total_rows,
            )
        };
        if let Some(layer) = self.fold_layer_ref.get_untracked() {
            layer.set_inner_html(&fold_layer_html);
        }

        match window {
            None => {
                let mut decor: Vec<LineDecor> = split_highlights(&state.model, &state.highlights);
                if !state.query.is_empty() {
                    add_match_marks(&state.model, &state.matches, state.active, &mut decor);
                }
                let mut lexer = Lexer::new();
                let line_renders: Vec<LineRender> =
                    render::build_line_renders(&state.model, &decor);
                let html = render::render_lines_html(
                    &state.model,
                    &state.lang,
                    &mut lexer,
                    &line_renders,
                    plan.as_deref(),
                );
                lines_el.set_inner_html(&html);
                state.window = None;
                state.windowed = false;
            }
            Some(w) => {
                // The decoration only for the document lines the window paints: a window
                // is a few dozen rows, the document can be tens of thousands of lines.
                // The document lines the window paints: with a plan, the rows' own lines
                // (a marker row paints its start line); without one, the window's rows
                // are the document lines themselves.
                let doc_lines: Vec<usize> = match plan.as_deref() {
                    Some(plan) => plan
                        .iter()
                        .enumerate()
                        .filter(|(row, _)| *row >= w.first && *row < w.last)
                        .filter_map(|(_, entry)| match entry {
                            fold::ViewLine::Doc(i) => Some(*i),
                            fold::ViewLine::Marker(start, _) => Some(*start),
                            fold::ViewLine::Hidden(_) => None,
                        })
                        .collect(),
                    None => (w.first..w.last.min(state.model.line_count())).collect(),
                };
                let last_doc = doc_lines.iter().copied().max().unwrap_or(0);
                // The lexer state the window's rows restore from: the cache must reach
                // the last line the window paints (built lazily up to it).
                state.ensure_line_states(last_doc + 1);

                let mut decor =
                    highlights::split_highlights_in(&state.model, &state.highlights, &doc_lines);
                if !state.query.is_empty() {
                    // The windowed decor is indexed by position in `doc_lines`, not by
                    // document line: the windowed match marks resolve a match's lines
                    // through `doc_lines` and mark only the ones the window paints.
                    highlights::add_match_marks_in(
                        &state.model,
                        &state.matches,
                        state.active,
                        &doc_lines,
                        &mut decor,
                    );
                }
                let renders: Vec<(usize, LineRender)> =
                    render::build_line_renders_for(&state.model, &decor, &doc_lines);

                let rows: Vec<(fold::ViewLine, LineRender)> = match plan.as_deref() {
                    Some(plan) => plan
                        .iter()
                        .enumerate()
                        .filter(|(row, _)| *row >= w.first && *row < w.last)
                        .filter_map(|(_row, entry)| {
                            let line = match entry {
                                fold::ViewLine::Doc(i) => *i,
                                fold::ViewLine::Marker(start, _) => *start,
                                fold::ViewLine::Hidden(_) => return None,
                            };
                            renders
                                .iter()
                                .find(|(l, _)| *l == line)
                                .map(|(_, r)| (*entry, r.clone()))
                        })
                        .collect(),
                    None => (w.first..w.last.min(state.model.line_count()))
                        .map(|i| (fold::ViewLine::Doc(i), renders[i - w.first].1.clone()))
                        .collect(),
                };

                let (top_h, bottom_h) =
                    view_window::spacer_heights(w, state.total_rows, state.line_h_px);
                let mut lexer = Lexer::new();
                let html = render::render_window_html(
                    &state.model,
                    &state.lang,
                    &mut lexer,
                    &rows,
                    top_h,
                    bottom_h,
                    &state.line_states,
                );
                lines_el.set_inner_html(&html);
                state.window = Some(w);
                state.windowed = true;
            }
        }

        // The fold layer only scrolls horizontally while its content is wider than the
        // layer itself: give the sizer the textarea's content width (through the
        // `--ce-fold-w` variable), so the synced `scrollLeft` has the same range to
        // travel and the buttons follow the text instead of staying pinned.
        if let (Some(layer), Some(textarea)) =
            (self.fold_layer_ref.get_untracked(), self.textarea_ref.get_untracked())
        {
            // `(*layer)` reaches the inherent `web_sys` `style()`, as in `align_overlay`.
            let _ = (*layer)
                .style()
                .set_property("--ce-fold-w", &format!("{}px", textarea.scroll_width()));
        }

        // The painted row height, re-measured on every paint: a theme or zoom change moves
        // it without moving the editor's box, and the window math follows it.
        state.line_h_px = self.measure_line_h();

        state.painted = true;
        state.last_relayout = self.layout_metrics();
        // The overlay HTML was just replaced, which resets both layers' scroll; copy the
        // textarea's position back so a repaint while scrolled keeps the painted lines
        // and the fold buttons under the caret.
        self.sync_scroll();
    }

    /// The row window for the textarea's current scroll position, or `None` while the
    /// textarea is unmounted or has no box (a hidden root measures zero, and a
    /// zero-height viewport would paint an empty window): the caller paints in full.
    fn current_window(&self, state: &EditorState) -> Option<RowWindow> {
        let textarea = self.textarea_ref.get_untracked()?;
        let client_h = textarea.client_height();
        if client_h <= 0 {
            return None;
        }
        Some(view_window::row_window(
            textarea.scroll_top() as f64,
            state.line_h_px,
            client_h as f64,
            OVERSCAN,
            state.total_rows,
        ))
    }

    /// The painted row height in px: the first `.ce-line`'s measured height, or the
    /// textarea's computed font size times the 1.5 line height (the `--ce-line-h` formula)
    /// while no line is painted yet. 0 when neither answers — the window stays off.
    fn measure_line_h(&self) -> f64 {
        if let Some(lines) = self.lines_ref.get_untracked() {
            if let Ok(Some(first)) = lines.query_selector(".ce-line") {
                let h = first.get_bounding_client_rect().height();
                if h > 0.0 {
                    return h;
                }
            }
        }
        // The custom property itself is unreadable text (`calc(...)`): the font size is
        // the number behind it, and the line height is exactly 1.5 of it.
        let Some(textarea) = self.textarea_ref.get_untracked() else { return 0.0 };
        let Some(window) = web_sys::window() else { return 0.0 };
        let computed = window
            .get_computed_style(&textarea)
            .ok()
            .flatten()
            .and_then(|style| style.get_property_value("font-size").ok());
        let size = computed
            .as_deref()
            .and_then(|s| s.strip_suffix("px"))
            .and_then(|s| s.parse::<f64>().ok());
        size.map(|s| s * 1.5).filter(|s| *s > 0.0).unwrap_or(0.0)
    }

    /// `(root width, root height, textarea content width)` — the metrics the overlay
    /// geometry follows; zeros while the nodes are not mounted.
    fn layout_metrics(&self) -> (i32, i32, i32) {
        let (root_w, root_h) = self
            .root_ref
            .get_untracked()
            .map(|root| (root.client_width() as i32, root.client_height() as i32))
            .unwrap_or((0, 0));
        let content_w = self
            .textarea_ref
            .get_untracked()
            .map(|textarea| textarea.scroll_width() as i32)
            .unwrap_or(0);
        (root_w, root_h, content_w)
    }

    /// Re-applies the overlay geometry after the container was resized (a panel drag, a
    /// tab switch, a window resize): the fold layer's sizer follows the textarea's
    /// content width, and the layers re-align and re-sync with the textarea. A windowed
    /// overlay repaints too — its window follows the new viewport. A no-op when the
    /// metrics stand since the last paint — a resize event that changed nothing in the
    /// editor's box costs nothing here.
    pub fn relayout(&self) {
        let metrics = self.layout_metrics();
        let windowed = {
            let mut state = self.state.lock().unwrap();
            if state.last_relayout == metrics {
                return;
            }
            state.last_relayout = metrics;
            state.windowed
        };
        if let (Some(layer), Some(textarea)) =
            (self.fold_layer_ref.get_untracked(), self.textarea_ref.get_untracked())
        {
            // `(*layer)` reaches the inherent `web_sys` `style()`, as in `render`.
            let _ = (*layer)
                .style()
                .set_property("--ce-fold-w", &format!("{}px", textarea.scroll_width()));
        }
        if windowed {
            self.paint(true);
        } else {
            self.sync_scroll();
        }
    }

    /// Toggles the fold starting at document line `line`. The textarea value follows the
    /// new view; an edited view is mapped back to the document by the commit funnel.
    /// Returns whether the view changed.
    pub fn toggle_fold(&self, start: usize) -> bool {
        let changed = {
            let mut state = self.state.lock().unwrap();
            !state.is_plain() && fold::toggle(&mut state.folds, start)
        };
        if !changed {
            return false;
        }
        if let Some(textarea) = self.textarea_ref.get_untracked() {
            let state = self.state.lock().unwrap();
            // Unfolding the last fold makes `project` return `None`; then the document text
            // stands as the view — restore it, otherwise the textarea would keep the
            // collapsed view with its marker line.
            let view = fold::project(&state.model, &state.folds)
                .unwrap_or_else(|| state.model.text().to_owned());
            // Setting the value programmatically drops the selection to the end; remember
            // where the user was and put it (clamped to the new view) back, so a fold
            // toggle does not throw the caret across the document.
            let sel = (
                textarea.selection_start().ok().flatten().map(|v| v as usize),
                textarea.selection_end().ok().flatten().map(|v| v as usize),
            );
            let _ = textarea.set_value(&view);
            // The view's markers are BMP characters, so its UTF-16 length is the clamp
            // bound for the selection offsets web-sys reports.
            let limit = view.encode_utf16().count();
            if let (Some(from), Some(to)) = (sel.0, sel.1) {
                let _ = textarea.set_selection_start(Some(from.min(limit) as u32));
                let _ = textarea.set_selection_end(Some(to.min(limit) as u32));
            }
        }
        self.render();
        // Swapping the value reflows the textarea's scroll range and re-rendering the fold
        // layer resets the layer's scroll, and neither fires a `scroll` event, so copy the
        // scroll position back onto the layers here.
        self.sync_scroll();
        true
    }

    /// Re-runs the search over the current text. Returns `(active, total)` for the panel.
    pub fn run_search(&self, query: &str) -> (usize, usize) {
        let mut state = self.state.lock().unwrap();
        state.query = query.to_owned();
        state.matches = find_matches(state.model.text(), &state.query);
        state.active = 0;
        if state.matches.is_empty() { (0, 0) } else { (state.active + 1, state.matches.len()) }
    }

    /// `(active, total)` of the current search, `(0, 0)` when nothing matches.
    pub fn search_stats(&self) -> (usize, usize) {
        let state = self.state.lock().unwrap();
        if state.matches.is_empty() { (0, 0) } else { (state.active + 1, state.matches.len()) }
    }

    /// Moves the active match by `delta` (wrapping around), selects it in the textarea and
    /// scrolls it into view. A match inside a collapsed fold's hidden lines has no
    /// characters in the view and cannot be selected, so navigation steps over it to the
    /// next match the view can show; when none can, the active match stays put.
    pub fn goto_match(&self, delta: isize) {
        let range = {
            let mut state = self.state.lock().unwrap();
            if state.matches.is_empty() {
                return;
            }
            let count = state.matches.len() as isize;
            let mut idx = state.active as isize;
            let mut found = None;
            for _ in 0..state.matches.len() {
                idx = (idx + delta).rem_euclid(count);
                let (from, to) = state.matches[idx as usize];
                if fold::map_doc_range(&state.model, &state.folds, from, to).is_some() {
                    found = Some(idx as usize);
                    break;
                }
            }
            let Some(found) = found else { return };
            state.active = found;
            let (from, to) = state.matches[found];
            fold::map_doc_range(&state.model, &state.folds, from, to)
        };
        let Some((from, to)) = range else { return };

        if let Some(textarea) = self.textarea_ref.get_untracked() {
            // Focus first: a focused textarea scrolls its selection into view itself, so
            // the caret and the view stay together.
            let _ = textarea.focus();
            let _ = textarea.set_selection_start(Some(from as u32));
            let _ = textarea.set_selection_end(Some(to as u32));
        }
        self.render();
    }

    /// Height of the textarea's horizontal scrollbar in px, or 0 while the content fits.
    /// The textarea has no bottom border or padding, so the difference between the root's
    /// and the textarea's client height is exactly the scrollbar.
    fn scrollbar_height(&self) -> i32 {
        let (Some(root), Some(textarea)) =
            (self.root_ref.get_untracked(), self.textarea_ref.get_untracked())
        else {
            return 0;
        };
        (root.client_height() as i32 - textarea.client_height()).max(0)
    }

    /// The overlay layers span the whole root (`inset: 0`), so while the textarea shows a
    /// horizontal scrollbar they reach under it and the last line is painted under the
    /// scrollbar. Trimming the layers by the scrollbar's height keeps the painted view
    /// equal to the textarea's content box.
    fn align_overlay(&self) {
        let bar = self.scrollbar_height();
        let layers = [self.lines_ref.get_untracked(), self.fold_layer_ref.get_untracked()];
        for layer in layers.into_iter().flatten() {
            // `(*layer)` reaches the inherent `web_sys` `style()`; the bare call would
            // resolve to the tachys `ElementExt::style` attribute helper instead.
            if bar > 0 {
                let _ = (*layer).style().set_property("bottom", &format!("{bar}px"));
            } else {
                let _ = (*layer).style().remove_property("bottom");
            }
        }
    }

    /// Copies the textarea's scroll position to the overlay, so the painted lines travel
    /// with the caret's viewport.
    pub fn sync_scroll(&self) {
        self.align_overlay();
        let (Some(textarea), Some(lines), Some(layer)) = (
            self.textarea_ref.get_untracked(),
            self.lines_ref.get_untracked(),
            self.fold_layer_ref.get_untracked(),
        ) else {
            return;
        };
        let _ = lines.set_scroll_top(textarea.scroll_top());
        let _ = lines.set_scroll_left(textarea.scroll_left());
        let _ = layer.set_scroll_top(textarea.scroll_top());
        let _ = layer.set_scroll_left(textarea.scroll_left());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_documents_are_never_plain() {
        assert!(!EditorState::new("<a/>", "xml", false).is_plain());
        assert!(!EditorState::new("<a/>", "xml", true).is_plain());
    }

    #[test]
    fn oversized_editable_degrades_but_read_only_keeps_its_overlay_below_the_hard_limit() {
        // More than `PLAIN_LINE_THRESHOLD` lines trips the editable size guard.
        let big = "x\n".repeat(PLAIN_LINE_THRESHOLD + 1);
        assert!(EditorState::new(&big, "text", false).is_plain());
        // The byte limit counts UTF-8 bytes: a single line of multibyte text over the
        // limit is already plain, long before any character count would suggest it.
        let multibyte = "я".repeat(PLAIN_BYTE_THRESHOLD / 2 + 1);
        assert!(EditorState::new(&multibyte, "text", false).is_plain());
        // The read-only editor repaints on explicit actions only, so it keeps its overlay
        // well past the editable limits.
        assert!(!EditorState::new(&big, "text", true).is_plain());
    }

    #[test]
    fn oversized_read_only_degrades_past_the_hard_limit() {
        // Past `READ_ONLY_PLAIN_LINE_THRESHOLD` the full-size overlay itself hangs WebKit,
        // so the read-only editor degrades too.
        let huge = "x\n".repeat(READ_ONLY_PLAIN_LINE_THRESHOLD + 1);
        assert!(EditorState::new(&huge, "text", true).is_plain());
        let multibyte = "я".repeat(READ_ONLY_PLAIN_BYTE_THRESHOLD / 2 + 1);
        assert!(EditorState::new(&multibyte, "text", true).is_plain());
        // Just below the line limit the overlay is kept. A trailing `\n` counts as one
        // more (empty) line, so one repetition under the limit lands exactly on it.
        let ok = "x\n".repeat(READ_ONLY_PLAIN_LINE_THRESHOLD - 1);
        assert_eq!(
            EditorState::new(&ok, "text", true).model.line_count(),
            READ_ONLY_PLAIN_LINE_THRESHOLD
        );
        assert!(!EditorState::new(&ok, "text", true).is_plain());
    }

    #[test]
    fn a_fold_cannot_stay_collapsed_in_plain_mode() {
        let state = Arc::new(Mutex::new(EditorState::new("<a>\n  x\n</a>", "xml", false)));
        state.lock().unwrap().folds[0].collapsed = true;
        let controller = EditorController::new(
            state.clone(),
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        );

        // An edit that pushes the document over the editable size guard degrades it to the
        // plain textarea, which paints no fold buttons: the carried-over collapse would
        // hide lines the user can neither see nor unfold, so it is dropped.
        let grown = format!("{}\n<a>\n  x\n</a>", "x\n".repeat(PLAIN_LINE_THRESHOLD));
        controller.set_text(&grown);
        let state = state.lock().unwrap();
        assert!(state.is_plain());
        assert!(state.folds.iter().all(|f| !f.collapsed));
    }

    #[test]
    fn a_read_only_fold_cannot_stay_collapsed_past_the_hard_limit() {
        let state = Arc::new(Mutex::new(EditorState::new("<a>\n  x\n</a>", "xml", true)));
        state.lock().unwrap().folds[0].collapsed = true;
        let controller = EditorController::new(
            state.clone(),
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        );

        // Same story past the read-only hard limit: the degraded plain view has no fold
        // buttons, so a carried-over collapse would hide lines the user cannot unfold.
        let grown = format!("{}\n<a>\n  x\n</a>", "x\n".repeat(READ_ONLY_PLAIN_LINE_THRESHOLD));
        controller.set_text(&grown);
        let state = state.lock().unwrap();
        assert!(state.is_plain());
        assert!(state.folds.iter().all(|f| !f.collapsed));
    }

    /// The states a from-scratch full lexing carries after every line.
    fn full_lex_states(text: &str, lang: &str) -> Vec<LexerState> {
        let mut lexer = Lexer::new();
        let mut out = Vec::new();
        for line in text.split('\n') {
            lexer.lex_line(lang, line);
            out.push(lexer.state());
        }
        out
    }

    #[test]
    fn the_lazy_state_cache_matches_a_full_lexing() {
        let text = "<!-- open\nstill comment\n<b attr=\"1\">x</b>\n<![CDATA[\ny\n]]>\n<?pi\n?>\n<b>tail</b>";
        let mut state = EditorState::new(text, "xml", false);
        let expected = full_lex_states(text, "xml");

        // Built in two steps: the cache resumes from the last state, so a lazy build
        // must land on the same states as one full pass.
        state.ensure_line_states(3);
        assert_eq!(state.line_states.len(), 3);
        state.ensure_line_states(text.split('\n').count());
        assert_eq!(state.line_states, expected);
        // Asking for more than the document has clamps to the last line.
        state.ensure_line_states(usize::MAX);
        assert_eq!(state.line_states.len(), expected.len());
    }

    #[test]
    fn an_edit_inside_a_comment_invalidates_the_states_below_it() {
        // The comment stays open to the end, so every line's state is `in_comment`;
        // closing it on line 1 changes the states of all lines below.
        let text = "a\n<!-- open\nstill comment\nmore\n";
        let mut state = EditorState::new(text, "xml", false);
        state.ensure_line_states(usize::MAX);

        let edited = "a\n-->\nstill comment\nmore\n";
        state.model = TextModel::new(edited);
        state.invalidate_line_states(text);
        let expected = full_lex_states(edited, "xml");
        assert_eq!(state.line_states.len(), expected.len());
        assert_eq!(state.line_states, expected);
    }

    #[test]
    fn a_state_neutral_single_line_edit_keeps_the_cached_tail() {
        // Plain text lines carry no state: editing one mid-document changes nothing
        // below it, so the early stop must keep the whole tail.
        let text = "aaa\nbbb\nccc\nddd\neee\n";
        let mut state = EditorState::new(text, "text", false);
        state.ensure_line_states(usize::MAX);
        let tail_len = state.line_states.len();

        let edited = "aaa\nBXX\nccc\nddd\neee\n";
        state.model = TextModel::new(edited);
        state.invalidate_line_states(text);
        assert_eq!(state.line_states.len(), tail_len);
        assert!(state.line_states.iter().all(|s| *s == LexerState::default()));
    }

    #[test]
    fn a_growing_edit_rebuilds_the_cache_on_demand() {
        let text = "<a>\nx\n</a>";
        let mut state = EditorState::new(text, "xml", false);
        state.ensure_line_states(usize::MAX);

        let edited = "<a>\nx\n<b>\ny\n</b>\n</a>";
        state.model = TextModel::new(edited);
        state.invalidate_line_states(text);
        // The stale tail is gone (or rebuilt in place); a lazy build lands on the full
        // lexing of the new document either way.
        state.ensure_line_states(usize::MAX);
        let expected = full_lex_states(edited, "xml");
        assert_eq!(state.line_states.len(), expected.len());
        assert_eq!(state.line_states, expected);
    }

    #[test]
    fn clearing_the_cache_drops_every_state() {
        let mut state = EditorState::new("<a>\nx\n</a>", "xml", false);
        state.ensure_line_states(usize::MAX);
        assert!(!state.line_states.is_empty());
        state.clear_line_states();
        assert!(state.line_states.is_empty());
    }
}
