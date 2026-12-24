//! The controller: shared state behind an `Arc` plus the DOM nodes it paints into.
//!
//! Every change (typing, an external value, a language switch, new highlights, a search)
//! funnels through [`EditorController::render`], which rebuilds the overlay HTML and
//! assigns it to `.ce-lines` in one shot. The component owns the Leptos signals and the
//! event handlers; this type owns the text model and the decoration on top of it.

use leptos::html::{Div, Textarea};
use leptos::prelude::*;
use std::sync::{Arc, Mutex};
use web_sys::wasm_bindgen::JsCast;

use super::fold::{self, Fold};
use super::highlights::{
    self, EditorHighlight, LineDecor, add_match_marks, add_selection_marks, split_highlights,
};
use super::model::TextModel;
use super::render::{self, FoldButton, LineRender};
use super::search::find_matches;
use super::syntax::{Lexer, LexerState};
use super::view_window::{self, RowWindow, VIRTUAL_MIN_ROWS};
/// Above this an editable editor stops painting tokens, gutter and diff marks and lets
/// the plain textarea show the text: rebuilding an overlay for a huge document on every
/// keystroke would cost more than the highlighting is worth. A read-only editor has no
/// per-keystroke funnel (it repaints on an explicit action only), so size never degrades
/// it; the thresholds are an editing-cost guard, not a rendering limit. An editor whose
/// content arrives from a read-only one can raise them through the `plain_limit` prop:
/// the overlay paint is windowed (only the visible rows are rebuilt per repaint), so the
/// per-keystroke funnel no longer scales with the document size.
pub const PLAIN_LINE_THRESHOLD: usize = 20_000;
/// The byte limit counts UTF-8 **bytes**, not characters: multibyte text (Cyrillic, CJK)
/// reaches it sooner than a "1 MB" reading suggests. That is deliberate — the guard is an
/// editing-cost limit over what the browser has to lay out, and bytes are what it lays out.
pub const PLAIN_BYTE_THRESHOLD: usize = 1_000_000;
/// A read-only editor repaints on explicit actions only, so document size never costs it
/// per keystroke; beyond this hard limit the full-size overlay itself hangs WebKit, and
/// the editor degrades to a plain textarea. Trade-off: past the limit a read-only file
/// loses gutter, tokens and diff marks.
pub const READ_ONLY_PLAIN_LINE_THRESHOLD: usize = 100_000;
pub const READ_ONLY_PLAIN_BYTE_THRESHOLD: usize = 5_000_000;
/// Rows painted above and below the viewport on top of the visible ones: a fast scroll
/// outpaces a repaint by more than the visible rows, and the overscan is what keeps the
/// window ahead of it.
const OVERSCAN: usize = 5;
/// Bounds of the edit history (entries, total bytes). The history grows one entry per
/// text change — one per keystroke — so an unbounded stack would hold a whole session's
/// texts on a large document; the oldest entries drop first.
const UNDO_LIMIT: usize = 200;
const UNDO_BUDGET: usize = 8 * 1024 * 1024;

/// The fold plan cached together with the row data derived from it, valid until the
/// folds or the text change ([`ensure_plan`](EditorState::ensure_plan)).
struct PlanCache {
    /// The plan with its hidden entries, for the unwindowed paint; `None` while
    /// nothing is collapsed.
    plan: Option<Vec<fold::ViewLine>>,
    /// The painted rows in view order; `None` while the document lines *are* the rows.
    /// The window slices it by view row.
    painted: Option<Vec<fold::ViewLine>>,
    /// Every fold button with its view row, in row order.
    buttons: Vec<FoldButton>,
    /// The marker rows of the plan — `(start line, view offset of the marker
    /// character)`, in row order; empty while nothing is collapsed. The selection
    /// repaint walks the painted rows in view order to find the covered marker
    /// rows, and a marker's offset is what tells it where the row sits in the
    /// textarea's selection space.
    markers: Vec<(usize, usize)>,
}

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
    /// Whether the lines wrap at the editor's width. The windowed paint stays off in
    /// this mode: a wrapped row stands taller than one `--ce-line-h`, so the row math
    /// (windows, spacers, the fold buttons' fixed row offsets) does not hold, and the
    /// paint measures the rows instead.
    pub wrap: bool,
    /// The plain-mode degradation limits `(lines, bytes)`; defaults from `read_only` in
    /// [`new`](EditorState::new), overridable through the `plain_limit` prop.
    pub plain_limits: (usize, usize),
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
    /// The row height the painted spacer px were computed from, so a repaint whose window
    /// stands still follows a theme change that moved the line height.
    painted_line_h: f64,
    /// The plan and the row data cached while the folds and the text stand (`None`
    /// means stale, see [`ensure_plan`](EditorState::ensure_plan)): the windowed paint
    /// needs them per repaint, and rebuilding them is O(document).
    plan_cache: Option<PlanCache>,
    /// The textarea's selection `[from, to)` in view UTF-16 offsets at the last paint,
    /// `None` while the textarea is unmounted. [`paint_selection`](EditorController::paint_selection)
    /// compares the live selection against it, so a caret move that moves no marker row
    /// costs no repaint.
    selection: Option<(usize, usize)>,
    /// Whether the textarea holds focus at the last paint: the native highlight is
    /// suppressed, so the overlay paints the tint itself — and only while the textarea
    /// is focused ([`paint`](EditorController::paint) records it per paint; the CSS can
    /// no longer see the textarea through `:has`).
    selection_focused: bool,
    /// The start lines of the marker rows the selection covered at the last paint, in
    /// row order ([`covered_starts`](fold::covered_starts)): the repaint trigger's
    /// comparison — a selection that moved but paints the rows the same way repaints
    /// nothing.
    sel_starts: Vec<usize>,
    /// The selection's document UTF-16 range at the last paint, mapped through the fold
    /// plan (`selection_doc_range`) — the range whose marks the overlay paints on the
    /// lines the selection touches. `None` for a collapsed caret, out of focus or a
    /// plain-mode paint: the repaint trigger compares it, so a caret move costs no
    /// repaint and a moved mark does.
    sel_doc: Option<(usize, usize)>,
    /// The document texts before edits, oldest first: the textarea's native undo cannot
    /// survive the programmatic re-projection — a fold toggle, a cut or an external
    /// change rewrites its value and the browser drops its undo stack — so
    /// [`undo`](EditorController::undo) and [`redo`](EditorController::redo) step this
    /// history instead. Bounded by [`UNDO_LIMIT`] entries and [`UNDO_BUDGET`] bytes; a
    /// fresh edit clears the redo stack.
    undo: Vec<String>,
    /// The document texts of undone edits, oldest first: the mirror of
    /// [`undo`](EditorState::undo), re-applied by
    /// [`redo`](EditorController::redo).
    redo: Vec<String>,
}

impl EditorState {
    pub fn new(text: &str, lang: &str, read_only: bool) -> Self {
        let plain_limits = if read_only {
            (READ_ONLY_PLAIN_LINE_THRESHOLD, READ_ONLY_PLAIN_BYTE_THRESHOLD)
        } else {
            (PLAIN_LINE_THRESHOLD, PLAIN_BYTE_THRESHOLD)
        };
        Self {
            model: TextModel::new(text),
            lang: lang.to_owned(),
            highlights: Vec::new(),
            matches: Vec::new(),
            active: 0,
            query: String::new(),
            composing: false,
            wrap: false,
            plain_limits,
            folds: fold::compute(text, lang),
            fold_labels: (String::new(), String::new()),
            painted: false,
            line_states: Vec::new(),
            last_relayout: (0, 0, 0),
            line_h_px: 0.0,
            window: None,
            windowed: false,
            total_rows: 0,
            painted_line_h: 0.0,
            plan_cache: None,
            selection: None,
            selection_focused: false,
            sel_starts: Vec::new(),
            sel_doc: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Clears the lexer state cache: a language switch changes the meaning of every
    /// carried state, so nothing below survives it.
    pub fn clear_line_states(&mut self) {
        self.line_states.clear();
    }

    /// Switches the language. Folds and lexer states are per-language, so both caches
    /// drop with the switch; the caller re-projects the textarea and repaints.
    pub fn set_lang(&mut self, lang: &str) {
        self.lang = lang.to_owned();
        self.folds = fold::compute(self.model.text(), lang);
        self.clear_line_states();
        self.plan_cache = None;
    }

    /// True when the editor degrades to a plain textarea: no tokens, gutter or marks.
    /// An editable editor degrades by input cost; a read-only editor only past the hard
    /// limit where the overlay itself hangs WebKit.
    pub fn is_plain(&self) -> bool {
        let (lines, bytes) = self.plain_limits;
        self.model.line_count() > lines || self.model.text().len() > bytes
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

    /// Rebuilds the plan cache after the folds or the text invalidated it, refreshing
    /// [`total_rows`](EditorState::total_rows) from it. The plan and the fold rows are
    /// O(document) to build while the windowed paint needs their data on every repaint:
    /// the cache turns a scroll repaint into slicing the painted rows.
    fn ensure_plan(&mut self) {
        if self.plan_cache.is_some() {
            return;
        }
        let plan = fold::view_plan(&self.folds, self.model.line_count());
        let painted = plan.as_ref().map(|plan| view_window::painted_rows(plan));
        let markers =
            plan.as_deref().map(|plan| fold::marker_offsets(&self.model, plan)).unwrap_or_default();
        let buttons: Vec<FoldButton> = fold::fold_rows(&self.folds, self.model.line_count())
            .into_iter()
            .map(|(row, start)| FoldButton {
                row,
                start,
                collapsed: self
                    .folds
                    .binary_search_by(|f| f.start.cmp(&start))
                    .is_ok_and(|i| self.folds[i].collapsed),
            })
            .collect();
        self.total_rows =
            plan.as_deref().map(fold::view_row_count).unwrap_or(self.model.line_count());
        self.plan_cache = Some(PlanCache { plan, painted, buttons, markers });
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

/// Records `text` on a history stack's end, dropping the oldest entries past the entry
/// and byte budgets: the stacks grow one entry per text change, and a long session on a
/// large document would otherwise hold the whole session's texts.
fn push_history(stack: &mut Vec<String>, text: String) {
    stack.push(text);
    while stack.len() > UNDO_LIMIT {
        stack.remove(0);
    }
    let mut bytes: usize = stack.iter().map(String::len).sum();
    while bytes > UNDO_BUDGET && !stack.is_empty() {
        bytes -= stack.remove(0).len();
    }
}

/// Swaps the model onto `text`: the folds carry across the shifted lines, the lexer state
/// cache drops from the first changed line, and an active search re-runs. The history
/// stacks belong to the caller: [`set_text`](EditorController::set_text) records the undo
/// entry, undo and redo shuffle their own stacks before applying.
fn apply_text(state: &mut EditorState, text: &str) {
    let old = state.model.text().to_owned();
    state.model = TextModel::new(text);
    state.painted = false;
    state.plan_cache = None;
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

/// The selection's document UTF-16 range mapped through the cached fold plan: the marks
/// follow the selection's document characters, not the view's rows — a selection over a
/// collapsed fold's marker row maps onto the fold's bounds and the lines around it, and
/// the hidden lines inside the fold map onto nothing the renderer paints. `None` when the
/// mapped range is empty: a collapsed caret paints no marks.
fn selection_doc_range(
    model: &TextModel,
    plan: Option<&[fold::ViewLine]>,
    from: usize,
    to: usize,
) -> Option<(usize, usize)> {
    match plan {
        Some(plan) => {
            let from = fold::view_to_doc_in_plan(model, plan, from);
            let to = fold::view_to_doc_in_plan(model, plan, to);
            model.clamp_range(from, to)
        }
        None => model.clamp_range(from, to),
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
    /// lines the edit shifted; the language switch keeps its own funnel. The text before
    /// the change is recorded as the undo entry and the redo stack drops — every text
    /// change funnels here (a keystroke commit, a cut, an external replacement). The
    /// textarea is re-projected onto the new view: the model is the source of truth here,
    /// and a textarea still holding an old collapsed view (with its markers) must not keep
    /// them — the next commit would read the markers as document text.
    pub fn set_text(&self, text: &str) {
        {
            let mut state = self.state.lock().unwrap();
            if state.model.text() == text {
                return;
            }
            let old = state.model.text().to_owned();
            push_history(&mut state.undo, old);
            state.redo.clear();
            apply_text(&mut state, text);
        }
        self.project_textarea();
    }

    /// Steps the edit history back one entry: the current text goes to the redo stack,
    /// the previous text is applied without a new history entry, and the caret and the
    /// scroll are put back on the re-projected view. The textarea's native undo cannot
    /// serve here — every programmatic re-projection of its value (a fold toggle, a cut,
    /// an external change) drops the browser's undo stack — so the editor keeps its own
    /// history. A no-op while nothing stands to undo.
    pub fn undo(&self) {
        self.step_history(true);
    }

    /// Steps the edit history forward one entry: the mirror of
    /// [`undo`](EditorController::undo). A no-op while nothing stands to redo.
    pub fn redo(&self) {
        self.step_history(false);
    }

    fn step_history(&self, undoing: bool) {
        let prev = {
            let mut state = self.state.lock().unwrap();
            let current = state.model.text().to_owned();
            let prev = if undoing { state.undo.pop() } else { state.redo.pop() };
            let Some(prev) = prev else { return };
            // The step's other stack takes the text the step replaces; the two stacks
            // are touched one at a time (a field borrow through the guard cannot coexist
            // with another).
            if undoing {
                push_history(&mut state.redo, current);
            } else {
                push_history(&mut state.undo, current);
            }
            prev
        };
        {
            let mut state = self.state.lock().unwrap();
            apply_text(&mut state, &prev);
        }
        // The re-projection rewrites the textarea's value, which drops the selection to
        // the end and reflows the scroll range: both are put back (clamped to the new
        // view — the stacks carry texts only, so the caret stays where it was and only
        // clamps), the same restore a rejected edit or a fold toggle does.
        if let Some(textarea) = self.textarea_ref.get_untracked() {
            let sel = (
                textarea.selection_start().ok().flatten().map(|v| v as usize),
                textarea.selection_end().ok().flatten().map(|v| v as usize),
            );
            let scroll_top = textarea.scroll_top();
            self.project_textarea();
            let limit = {
                let state = self.state.lock().unwrap();
                let projected = fold::project(&state.model, &state.folds)
                    .unwrap_or_else(|| state.model.text().to_owned());
                projected.encode_utf16().count()
            };
            if let (Some(from), Some(to)) = (sel.0, sel.1) {
                let (from, to) = fold::clamp_selection(from, to, limit);
                let _ = textarea.set_selection_start(Some(from as u32));
                let _ = textarea.set_selection_end(Some(to as u32));
            }
            let max_top =
                textarea.scroll_height().max(textarea.client_height()) - textarea.client_height();
            textarea.set_scroll_top(scroll_top.clamp(0, max_top));
        }
        self.render();
    }

    /// Re-projects the textarea onto the view of the current text: the model is the
    /// source of truth here, and a textarea still holding an old collapsed view (with its
    /// markers) must not keep them — the next commit would read the markers as document
    /// text.
    fn project_textarea(&self) {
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
                // The painted spacer px were computed from the row height the *paint*
                // measured; a theme change moves that height without moving the editor's
                // box or the window, so the scroll handler measures it too.
                let line_h = self.measure_line_h();
                match self.current_window(&state) {
                    Some(w) => state.window != Some(w) || state.painted_line_h != line_h,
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

    /// The selection-change repaint: the textarea's native `::selection` highlight is
    /// suppressed, so the overlay paints the selection itself — the tint of the covered
    /// marker rows, and on the lines the selection touches the amber marks of its
    /// document range. A repaint happens when the painted result would differ: the
    /// covered marker rows moved, the marks' document range moved, or the focus flipped
    /// (the tint follows it). A collapsed caret paints neither tint nor marks, so caret
    /// moves cost nothing; the comparison walks the covered rows' marker offsets
    /// (O(markers)) and the cached plan's rows (O(rows)) — never rebuilding the plan.
    pub fn paint_selection(&self) {
        let repaint = {
            let mut state = self.state.lock().unwrap();
            let mut repaint = false;
            // Mid-composition the overlay stands hidden and the textarea holds the
            // in-flight text: its selection is not the view's yet. Plain mode paints
            // no overlay and no marker rows.
            if state.composing || state.is_plain() {
                repaint = false;
            } else {
                let live = self.live_selection();
                let focused = self.textarea_focused();
                // The focus flipped: the tint drops with it (out of focus the native
                // highlight is gone), so the paint must follow.
                if focused != state.selection_focused {
                    state.selection = live;
                    state.selection_focused = focused;
                    repaint = true;
                } else if let Some(live) = live {
                    if state.selection != Some(live) {
                        state.selection = Some(live);
                        // Out of focus the overlay paints nothing, so a selection change
                        // there changes no paint: no comparison, no repaint.
                        if focused {
                            match state.plan_cache.as_ref() {
                                // The paint rebuilds the cache and stores the fresh
                                // coverage anyway: repaint unconditionally.
                                None => repaint = true,
                                Some(cache) => {
                                    let covered =
                                        fold::covered_starts(&cache.markers, live.0, live.1);
                                    let doc = selection_doc_range(
                                        &state.model,
                                        cache.plan.as_deref(),
                                        live.0,
                                        live.1,
                                    );
                                    repaint = covered != state.sel_starts || doc != state.sel_doc;
                                }
                            }
                        }
                    }
                }
            }
            repaint
        };
        if repaint {
            self.render();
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
            // Plain mode paints no overlay and no marker rows: the selection is still
            // recorded (the trigger skips plain mode), with nothing covered and no marks.
            state.selection = self.live_selection();
            state.sel_starts.clear();
            state.sel_doc = None;
            state.selection_focused = self.textarea_focused();
            state.last_relayout = self.layout_metrics();
            // Repainting reflows the layers' content, so the scroll position is copied
            // back here too: a repaint while scrolled would otherwise reset the layers.
            self.sync_scroll();
            return;
        }
        let _ = root.class_list().remove_1("ce-plain");

        // The row height, refreshed before the window math: a theme or zoom change moves
        // it without moving the editor's box, and the window and the spacer px follow it.
        // Only a *painted* line's height is trusted here — an estimate below the real one
        // would leave the viewport partly unpainted until the next scroll — so the first
        // paint, with nothing painted yet, keeps the full paint as its fallback.
        if let Some(h) = self.measured_line_h() {
            state.line_h_px = h;
        }

        // The plan, the painted rows and the fold buttons, cached until the folds or
        // the text change: a window repaint slices them in O(window) instead of
        // rebuilding the plan and walking the fold rows per repaint.
        state.ensure_plan();
        let total_rows = state.total_rows;

        // The selection the overlay is painted under: the textarea's live range, whether
        // it holds focus, the marker rows the range covers, and the range's document
        // mapping. The native highlight is suppressed, so the overlay paints the selection
        // itself: the tint of every covered row — a collapsed fold's marker row is one
        // character in the textarea while the overlay paints that row wide (start line,
        // ellipsis, closing tag) — and, on the lines the selection touches, the amber
        // marks of its document range. A selection out of focus paints nothing — the
        // native highlight is gone with it — and the paint follows focus: the CSS can no
        // longer see the textarea through `:has`.
        // [`paint_selection`](EditorController::paint_selection) compares the next
        // selection and focus against these.
        let selection = self.live_selection();
        let focused = self.textarea_focused();
        let sel_starts: Vec<usize> = match selection {
            Some((from, to)) if focused => {
                let cache = state.plan_cache.as_ref().expect("ensure_plan built the cache");
                fold::covered_starts(&cache.markers, from, to)
            }
            _ => Vec::new(),
        };
        let sel_doc: Option<(usize, usize)> = match selection {
            Some((from, to)) if focused => {
                let cache = state.plan_cache.as_ref().expect("ensure_plan built the cache");
                selection_doc_range(&state.model, cache.plan.as_deref(), from, to)
            }
            _ => None,
        };
        state.selection = selection;
        state.selection_focused = focused;
        state.sel_starts = sel_starts.clone();
        state.sel_doc = sel_doc;

        // The window to paint: the whole document while it is small (the window machinery
        // would cost more than it saves — and is the one-constant rollback), while the
        // line height is still unmeasured (the first paint: a full paint is its fallback)
        // or while the editor has no box (a hidden root measures zero, and a zero-height
        // viewport would paint an empty window).
        let window = if !state.wrap && total_rows > VIRTUAL_MIN_ROWS && state.line_h_px > 0.0 {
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
            let cache = state.plan_cache.as_ref().expect("ensure_plan built the cache");
            let buttons = match window {
                Some(w) => view_window::fold_buttons_in_window(&cache.buttons, w),
                None => cache.buttons.as_slice(),
            };
            render::render_fold_layer(
                buttons,
                &state.fold_labels.0,
                &state.fold_labels.1,
                total_rows,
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
                // The selection's marks on the lines it touches: the suppressed native
                // highlight cannot reach the overlay's text, so the amber the global
                // `::selection` would paint is painted here instead — spans inside the
                // lines. The covered marker rows keep the whole-row tint instead (the
                // skip set), so the two tints never stack.
                add_selection_marks(&state.model, sel_doc, "ce-sel-mark", &sel_starts, &mut decor);
                let mut lexer = Lexer::new();
                let mut line_renders: Vec<LineRender> =
                    render::build_line_renders(&state.model, &decor);
                // The covered marker rows' start lines carry the tint: the plan paints
                // a collapsed fold's start line as its marker row, and that is the row
                // the textarea's one-cell highlight cannot reach.
                for (i, line_render) in line_renders.iter_mut().enumerate() {
                    if sel_starts.contains(&i) {
                        line_render.sel = true;
                    }
                }
                let html = render::render_lines_html(
                    &state.model,
                    &state.lang,
                    &mut lexer,
                    &line_renders,
                    state.plan_cache.as_ref().expect("ensure_plan built the cache").plan.as_deref(),
                );
                lines_el.set_inner_html(&html);
                state.window = None;
                state.windowed = false;
            }
            Some(w) => {
                // The decoration only for the document lines the window paints: a window
                // is a few dozen rows, the document can be tens of thousands of lines.
                // The cached painted rows are indexed by view row, so the window is a
                // slice — no plan rebuild per repaint — and it always holds the rows the
                // viewport shows.
                let entries: Vec<fold::ViewLine> = {
                    let cache = state.plan_cache.as_ref().expect("ensure_plan built the cache");
                    match cache.painted.as_deref() {
                        Some(painted) => view_window::rows_in_window(painted, w).to_vec(),
                        None => (w.first..w.last.min(state.model.line_count()))
                            .map(fold::ViewLine::Doc)
                            .collect(),
                    }
                };
                // The document lines those rows paint: a marker row paints its start
                // line; the window never carries a hidden row.
                let doc_lines: Vec<usize> = entries
                    .iter()
                    .map(|entry| match entry {
                        fold::ViewLine::Doc(i) => *i,
                        fold::ViewLine::Marker(start, _) => *start,
                        fold::ViewLine::Hidden(_) => {
                            unreachable!("the window paints no hidden rows")
                        }
                    })
                    .collect();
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
                // The selection's marks, resolved through `doc_lines` like the windowed
                // match marks; the covered marker rows keep the whole-row tint instead
                // (the skip set), so the two tints never stack.
                highlights::add_selection_marks_in(
                    &state.model,
                    sel_doc,
                    "ce-sel-mark",
                    &doc_lines,
                    &sel_starts,
                    &mut decor,
                );
                let renders: Vec<(usize, LineRender)> =
                    render::build_line_renders_for(&state.model, &decor, &doc_lines);

                // `entries`, `doc_lines` and `renders` share one order, so the rows pair
                // up by position. A marker row paints its start line's decoration and
                // carries the tint when the selection covers its marker character.
                let rows: Vec<(fold::ViewLine, LineRender)> = entries
                    .into_iter()
                    .zip(renders.into_iter())
                    .map(|(entry, (_, mut line_render))| {
                        match entry {
                            fold::ViewLine::Marker(start, _) => {
                                if sel_starts.contains(&start) {
                                    line_render.sel = true;
                                }
                            }
                            fold::ViewLine::Doc(_) | fold::ViewLine::Hidden(_) => {}
                        }
                        (entry, line_render)
                    })
                    .collect();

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

        // Wrap mode: the overlay's lines wrap at the textarea's client width and the
        // fold buttons plus the layer sizer follow the measured rows — a wrapped row
        // stands taller than one `--ce-line-h`, so the fixed row math would drift.
        // Unwrapping clears the narrowed width so the layer spans the root again.
        if state.wrap {
            self.apply_wrap_geometry();
        } else if let Some(lines) = self.lines_ref.get_untracked() {
            let _ = (*lines).style().remove_property("width");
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

        // The row height the painted spacer px were computed from, recorded for the scroll
        // handler's comparison; re-measured here so the estimate for a document with no
        // painted line (the font size) still reaches the next window math.
        state.line_h_px = self.measure_line_h();
        state.painted_line_h = state.line_h_px;

        state.painted = true;
        state.last_relayout = self.layout_metrics();
        // The overlay HTML was just replaced, which resets both layers' scroll; copy the
        // textarea's position back so a repaint while scrolled keeps the painted lines
        // and the fold buttons under the caret.
        self.sync_scroll();
    }

    /// Wrap mode geometry: the lines layer is narrowed to the textarea's client width
    /// (the textarea wraps inside its own box, which its vertical scrollbar makes
    /// narrower than the root), and every fold button plus the layer sizer takes its
    /// position from the painted rows' measured offsets — a wrapped row stands taller
    /// than one `--ce-line-h`, so the fixed row offsets would drift. Each button
    /// carries its view row in `data-row`; the painted rows are the layer's children
    /// in row order (a hidden row paints no child), so the button sits at the measured
    /// top of the child its fold stands on.
    fn apply_wrap_geometry(&self) {
        let (Some(lines), Some(layer), Some(textarea)) = (
            self.lines_ref.get_untracked(),
            self.fold_layer_ref.get_untracked(),
            self.textarea_ref.get_untracked(),
        ) else {
            return;
        };
        let width = textarea.client_width();
        if width > 0 {
            let _ = (*lines).style().set_property("width", &format!("{width}px"));
        } else {
            let _ = (*lines).style().remove_property("width");
        }

        let Ok(buttons) = layer.query_selector_all("button.ce-fold-btn") else {
            return;
        };
        let children = lines.children();
        // Every top is read before any is written: interleaving the two would thrash
        // the layout between every button.
        let tops: Vec<Option<f64>> = (0..buttons.length())
            .map(|i| {
                buttons.item(i).and_then(|el| {
                    let el = el.unchecked_into::<web_sys::HtmlElement>();
                    let row = el.get_attribute("data-row")?.parse::<usize>().ok()?;
                    children
                        .item(row as u32)
                        .map(|c| c.unchecked_into::<web_sys::HtmlElement>().offset_top() as f64)
                })
            })
            .collect();
        for (i, top) in tops.into_iter().enumerate() {
            let Some(top) = top else { continue };
            if let Some(el) = buttons.item(i as u32) {
                let el = el.unchecked_into::<web_sys::HtmlElement>();
                let _ = el.style().set_property("top", &format!("{top}px"));
            }
        }
        // The sizer keeps the layer's scroll range at the document's full painted
        // height, which the wrapped rows measure rather than multiply out.
        if let Some(el) = layer.last_element_child() {
            let el = el.unchecked_into::<web_sys::HtmlElement>();
            let _ = el.style().set_property("height", &format!("{}px", lines.scroll_height()));
        }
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

    /// The textarea's live selection `[from, to)` in view UTF-16 offsets, `None` while
    /// the textarea is unmounted: read per repaint and per selection event, so the
    /// stored selection never goes stale between events.
    fn live_selection(&self) -> Option<(usize, usize)> {
        let textarea = self.textarea_ref.get_untracked()?;
        let from = textarea.selection_start().ok().flatten()? as usize;
        let to = textarea.selection_end().ok().flatten()? as usize;
        Some((from, to))
    }

    /// Whether the textarea holds focus: the overlay paints the selection tint only
    /// while it does — out of focus the native highlight is gone with it, and the tint
    /// must go too (a covered row would stay amber while every other row stands clear).
    fn textarea_focused(&self) -> bool {
        let Some(textarea) = self.textarea_ref.get_untracked() else {
            return false;
        };
        let Some(active) =
            web_sys::window().and_then(|window| window.document()).and_then(|doc| doc.active_element())
        else {
            return false;
        };
        active.dyn_ref::<web_sys::HtmlTextAreaElement>() == Some(&textarea)
    }

    /// The height of a painted line in px, `None` while no line is painted yet: the
    /// trustworthy source for a repaint's window, because an estimate below the real row
    /// height would leave the viewport partly unpainted until the next scroll.
    fn measured_line_h(&self) -> Option<f64> {
        let lines = self.lines_ref.get_untracked()?;
        let first = lines.query_selector(".ce-line").ok().flatten()?;
        let h = first.get_bounding_client_rect().height();
        if h > 0.0 { Some(h) } else { None }
    }

    /// The painted row height in px: the first `.ce-line`'s measured height, or the
    /// textarea's computed font size times the 1.5 line height (the `--ce-line-h` formula)
    /// while no line is painted yet. 0 when neither answers — the window stays off.
    fn measure_line_h(&self) -> f64 {
        if let Some(h) = self.measured_line_h() {
            return h;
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

    /// Toggles wrap mode: the root carries the `ce-wrap` class (the CSS flips the
    /// textarea and the painted lines to wrapping at the editor's width), the windowed
    /// paint stands down — its row math assumes a fixed row height — and the overlay
    /// repaints at the new mode. A no-op while the mode stands.
    pub fn set_wrap(&self, wrap: bool) {
        {
            let mut state = self.state.lock().unwrap();
            if state.wrap == wrap {
                return;
            }
            state.wrap = wrap;
            state.window = None;
            state.windowed = false;
        }
        if let Some(root) = self.root_ref.get_untracked() {
            if wrap {
                let _ = root.class_list().add_1("ce-wrap");
            } else {
                let _ = root.class_list().remove_1("ce-wrap");
            }
        }
        self.paint(true);
    }

    /// Re-applies the overlay geometry after the container was resized (a panel drag, a
    /// tab switch, a window resize): the fold layer's sizer follows the textarea's
    /// content width, and the layers re-align and re-sync with the textarea. A windowed
    /// overlay repaints too — its window follows the new viewport. A no-op when the
    /// metrics stand since the last paint — a resize event that changed nothing in the
    /// editor's box costs nothing here.
    pub fn relayout(&self) {
        let metrics = self.layout_metrics();
        // A wrapped overlay repaints too: the resize moves the width its lines wrap at.
        let repaint = {
            let mut state = self.state.lock().unwrap();
            if state.last_relayout == metrics {
                return;
            }
            state.last_relayout = metrics;
            state.windowed || state.wrap
        };
        if let (Some(layer), Some(textarea)) =
            (self.fold_layer_ref.get_untracked(), self.textarea_ref.get_untracked())
        {
            // `(*layer)` reaches the inherent `web_sys` `style()`, as in `render`.
            let _ = (*layer)
                .style()
                .set_property("--ce-fold-w", &format!("{}px", textarea.scroll_width()));
        }
        if repaint {
            self.paint(true);
        } else {
            self.sync_scroll();
        }
    }

    /// Toggles the fold starting at document line `line`. The textarea value follows the
    /// new view; an edited view is mapped back to the document by the commit funnel.
    /// Returns whether the view changed.
    pub fn toggle_fold(&self, start: usize) -> bool {
        let (changed, before) = {
            let mut state = self.state.lock().unwrap();
            if state.is_plain() {
                return false;
            }
            // The textarea holds the view of the folds as they stood before the toggle, so
            // the caret below is mapped out of that view and into the new one.
            let before = state.folds.clone();
            let changed = fold::toggle(&mut state.folds, start);
            if changed {
                state.plan_cache = None;
            }
            (changed, before)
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
            // where the user was and put it back on the same document position, so a fold
            // toggle neither throws the caret across the document nor slides it forward by
            // the text the new fold hid.
            let sel = (
                textarea.selection_start().ok().flatten().map(|v| v as usize),
                textarea.selection_end().ok().flatten().map(|v| v as usize),
            );
            let scroll_top = textarea.scroll_top();
            let _ = textarea.set_value(&view);
            // The view's markers are BMP characters, so its UTF-16 length is the clamp
            // bound for the selection offsets web-sys reports.
            let limit = view.encode_utf16().count();
            if let (Some(from), Some(to)) = (sel.0, sel.1) {
                let (from, to) =
                    fold::remap_selection(&state.model, &before, &state.folds, from, to);
                let _ = textarea.set_selection_start(Some(from.min(limit) as u32));
                let _ = textarea.set_selection_end(Some(to.min(limit) as u32));
            }
            // Swapping the value reflows the textarea's scroll range, and the caret the
            // toggle just placed may sit far from the viewport the user scrolled to: the
            // scroll the user was looking at is put back (clamped to the new range) rather
            // than left to wherever the caret lands.
            let max_top =
                textarea.scroll_height().max(textarea.client_height()) - textarea.client_height();
            textarea.set_scroll_top(scroll_top.clamp(0, max_top));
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
        let (range, row) = {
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
            let range = fold::map_doc_range(&state.model, &state.folds, from, to);
            let row = fold::view_row_of(&state.model, &state.folds, from, to);
            (range, row)
        };
        let Some((from, to)) = range else { return };

        if let Some(textarea) = self.textarea_ref.get_untracked() {
            let _ = textarea.focus();
            let _ = textarea.set_selection_start(Some(from as u32));
            let _ = textarea.set_selection_end(Some(to as u32));
            // The textarea does not scroll a programmatic selection into view (WebKit
            // keeps the viewport put), so the match's view row is revealed here: the
            // minimum scroll that puts the row inside the viewport. The scroll event the
            // move fires repaints the overlay's window for the new position, and the
            // repaint below draws the match marks over it.
            if let Some(row) = row {
                let max_top = textarea.scroll_height().max(textarea.client_height())
                    - textarea.client_height();
                let wrapped = { self.state.lock().unwrap().wrap };
                if wrapped {
                    // The row arithmetic assumes every row stands one `--ce-line-h` tall:
                    // the matched row's measured box reveals it here instead.
                    let row_box = self.lines_ref.get_untracked().and_then(|lines| {
                        lines.children().item(row as u32).and_then(|el| {
                            el.dyn_ref::<web_sys::HtmlElement>()
                                .map(|el| (el.offset_top() as f64, el.offset_height() as f64))
                        })
                    });
                    if let Some((top, height)) = row_box {
                        let bottom = top + height;
                        let scroll_top = textarea.scroll_top() as f64;
                        let client_h = textarea.client_height() as f64;
                        let mut target = scroll_top;
                        if top < scroll_top {
                            target = top;
                        }
                        if bottom > scroll_top + client_h {
                            target = bottom - client_h;
                        }
                        let _ = textarea.set_scroll_top((target as i32).clamp(0, max_top));
                    }
                } else {
                    let target = view_window::reveal_row(
                        textarea.scroll_top() as f64,
                        self.measure_line_h(),
                        textarea.client_height() as f64,
                        row,
                    );
                    let _ = textarea.set_scroll_top((target as i32).clamp(0, max_top));
                }
            }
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

    /// A controller whose DOM refs stand empty (the host has no nodes): the text model
    /// and the history stacks work, the textarea side is skipped.
    fn bare_controller(state: Arc<Mutex<EditorState>>) -> EditorController {
        EditorController::new(
            state,
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        )
    }

    #[test]
    fn set_text_records_the_history_and_undo_redo_step_it() {
        let state = Arc::new(Mutex::new(EditorState::new("a", "text", false)));
        let controller = bare_controller(state.clone());

        controller.set_text("ab");
        controller.set_text("abc");
        assert_eq!(state.lock().unwrap().model.text(), "abc");

        controller.undo();
        assert_eq!(state.lock().unwrap().model.text(), "ab");
        controller.undo();
        assert_eq!(state.lock().unwrap().model.text(), "a");
        // Nothing left to undo: the text stands and the empty stack changes nothing.
        controller.undo();
        assert_eq!(state.lock().unwrap().model.text(), "a");

        controller.redo();
        assert_eq!(state.lock().unwrap().model.text(), "ab");
        controller.redo();
        assert_eq!(state.lock().unwrap().model.text(), "abc");
        controller.redo();
        assert_eq!(state.lock().unwrap().model.text(), "abc");
    }

    #[test]
    fn a_fresh_edit_clears_the_redo_stack() {
        let state = Arc::new(Mutex::new(EditorState::new("a", "text", false)));
        let controller = bare_controller(state.clone());

        controller.set_text("ab");
        controller.undo();
        assert_eq!(state.lock().unwrap().model.text(), "a");
        controller.set_text("ac");
        // The fresh edit replaced the undone text: the redo stack has nothing to reapply.
        controller.redo();
        assert_eq!(state.lock().unwrap().model.text(), "ac");
    }

    #[test]
    fn the_history_stacks_drop_the_oldest_entries_past_their_budgets() {
        // The entry cap: after the push the oldest entry goes first.
        let mut stack: Vec<String> = Vec::new();
        for _ in 0..UNDO_LIMIT + 5 {
            push_history(&mut stack, "x".to_owned());
            assert!(stack.len() <= UNDO_LIMIT);
        }
        assert_eq!(stack.len(), UNDO_LIMIT);

        // The byte budget: four entries over the total leave the last three standing.
        let mut stack: Vec<String> = Vec::new();
        let big = "x".repeat(UNDO_BUDGET / 4 + 1);
        for _ in 0..4 {
            push_history(&mut stack, big.clone());
        }
        assert_eq!(stack.len(), 3);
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
    fn an_edit_above_the_whole_cache_rebuilds_from_the_top() {
        // The cache covers only two lines and the edit lands on line 0: there is no
        // state above the edit to restore from, so the rebuild starts with a fresh lexer.
        let text = "<!-- open\ncomment\nplain\nplain\n";
        let mut state = EditorState::new(text, "xml", false);
        state.ensure_line_states(2);
        assert_eq!(state.line_states.len(), 2);

        let edited = "-->\ncomment\nplain\nplain\n";
        state.model = TextModel::new(edited);
        state.invalidate_line_states(text);
        // The comment closes on line 0 now: every cached state below the edit differs.
        state.ensure_line_states(usize::MAX);
        let expected = full_lex_states(edited, "xml");
        assert_eq!(state.line_states.len(), expected.len());
        assert_eq!(state.line_states, expected);
    }

    #[test]
    fn a_multiline_insertion_above_a_comment_retracks_its_state() {
        // A two-line insertion above the comment shifts it down; the states from the
        // insertion point on must be recomputed under the new line numbering.
        let text = "a\n<!-- open\nstill comment\n";
        let mut state = EditorState::new(text, "xml", false);
        state.ensure_line_states(usize::MAX);

        let edited = "a\nnew1\nnew2\n<!-- open\nstill comment\n";
        state.model = TextModel::new(edited);
        state.invalidate_line_states(text);
        state.ensure_line_states(usize::MAX);
        let expected = full_lex_states(edited, "xml");
        assert_eq!(state.line_states.len(), expected.len());
        assert_eq!(state.line_states, expected);
    }

    #[test]
    fn an_edit_on_an_empty_old_document_starts_the_cache_from_scratch() {
        // The document grew from empty: there is no state above the edit to restore,
        // and the stale single entry is replaced by the new document's lexing.
        let mut state = EditorState::new("", "xml", false);
        state.ensure_line_states(usize::MAX);
        assert_eq!(state.line_states.len(), 1);

        let edited = "<!-- open\ncomment\n";
        state.model = TextModel::new(edited);
        state.invalidate_line_states("");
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

    #[test]
    fn the_plan_cache_serves_the_view_rows_and_the_fold_buttons() {
        let mut state =
            EditorState::new("<a>\n  <b>1</b>\n</a>\n<c>\n  <d>2</d>\n</c>", "xml", false);
        state.ensure_plan();
        // Nothing collapsed: the rows are the document's lines, no plan is needed, and
        // every fold carries a button.
        assert_eq!(state.total_rows, state.model.line_count());
        let cache = state.plan_cache.as_ref().expect("ensure_plan built the cache");
        assert!(cache.plan.is_none());
        assert_eq!(cache.buttons.len(), state.folds.len());

        // Collapsing the outer fold replaces its lines with one marker row: the cached
        // rows, the row count and the button rows follow the *view*, not the plan's entry
        // positions. This is what the window slices, so a scroll repaint reads O(window).
        state.folds[0].collapsed = true;
        state.plan_cache = None; // what `set_text` and `toggle_fold` do
        state.ensure_plan();
        let view = fold::project(&state.model, &state.folds)
            .expect("a collapsed fold projects a view")
            .lines()
            .count();
        assert_eq!(state.total_rows, view);

        let cache = state.plan_cache.as_ref().expect("ensure_plan built the cache");
        let painted = cache.painted.as_ref().expect("a collapsed fold needs painted rows");
        assert_eq!(painted.len(), state.total_rows);
        assert_eq!(painted[0], fold::ViewLine::Marker(0, 2));
        // A window is a slice of the cached rows and never runs past the view.
        assert_eq!(view_window::rows_in_window(painted, RowWindow { first: 1, last: 3 }).len(), 2);
        assert_eq!(
            view_window::rows_in_window(painted, RowWindow { first: 0, last: 99 }).len(),
            state.total_rows
        );
        // A button sits on its fold's view row: the collapsed fold's button on its marker
        // row, the other fold's on its start line's row.
        assert_eq!(cache.buttons.len(), 2);
        for button in &cache.buttons {
            let entry = &painted[button.row];
            assert_eq!(button.collapsed, matches!(entry, fold::ViewLine::Marker(_, _)));
            let line = match entry {
                fold::ViewLine::Doc(i) => *i,
                fold::ViewLine::Marker(i, _) => *i,
                fold::ViewLine::Hidden(_) => unreachable!("the view paints no hidden row"),
            };
            assert_eq!(line, button.start);
        }

        // The cache is reused while nothing changed.
        state.ensure_plan();
        assert_eq!(state.total_rows, view);
    }

    #[test]
    fn a_fold_toggle_an_edit_and_a_language_switch_drop_the_plan_cache() {
        let state = Arc::new(Mutex::new(EditorState::new("<a>\n  x\n</a>", "xml", false)));
        let controller = EditorController::new(
            state.clone(),
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        );
        state.lock().unwrap().ensure_plan();
        assert!(state.lock().unwrap().plan_cache.is_some());

        let start = state.lock().unwrap().folds[0].start;
        assert!(controller.toggle_fold(start));
        assert!(state.lock().unwrap().plan_cache.is_none());

        state.lock().unwrap().ensure_plan();
        controller.set_text("<a>\n  x\n</a>\n<b>\n  y\n</b>");
        assert!(state.lock().unwrap().plan_cache.is_none());

        state.lock().unwrap().ensure_plan();
        state.lock().unwrap().set_lang("json");
        assert!(state.lock().unwrap().plan_cache.is_none());
        // A language switch drops the lexer states with it.
        assert!(state.lock().unwrap().line_states.is_empty());
    }

    #[test]
    fn the_search_lifecycle_counts_wraps_and_re_runs_on_an_edit() {
        let state = Arc::new(Mutex::new(EditorState::new("foo bar foo\nfoo", "text", false)));
        let controller = EditorController::new(
            state.clone(),
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        );

        // Nothing searched yet, then a query with three matches.
        assert_eq!(controller.search_stats(), (0, 0));
        assert_eq!(controller.run_search("foo"), (1, 3));
        assert_eq!(controller.search_stats(), (1, 3));

        // Navigation wraps at both ends of the match list.
        controller.goto_match(1);
        assert_eq!(controller.search_stats(), (2, 3));
        controller.goto_match(1);
        assert_eq!(controller.search_stats(), (3, 3));
        controller.goto_match(1); // wraps around to the first
        assert_eq!(controller.search_stats(), (1, 3));
        controller.goto_match(-1); // wraps back to the last
        assert_eq!(controller.search_stats(), (3, 3));

        // An edit under the query re-runs it against the new text and restarts the
        // navigation at the first match.
        controller.set_text("foo\nbar foo");
        assert_eq!(controller.search_stats(), (1, 2));
        controller.goto_match(1);
        assert_eq!(controller.search_stats(), (2, 2));

        // An empty query clears the decoration; navigation without matches is a no-op.
        assert_eq!(controller.run_search(""), (0, 0));
        assert!(state.lock().unwrap().matches.is_empty());
        controller.goto_match(1);
        assert_eq!(controller.search_stats(), (0, 0));
    }

    #[test]
    fn search_navigation_steps_over_matches_inside_a_collapsed_fold() {
        // The first `foo` sits on a line the collapsed fold hides: the view has no
        // characters there, so it cannot be selected and navigation steps over it.
        let text = "<a>\n  foo\n</a>\nfoo";
        let state = Arc::new(Mutex::new(EditorState::new(text, "xml", false)));
        state.lock().unwrap().folds[0].collapsed = true;
        let controller = EditorController::new(
            state.clone(),
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        );
        assert_eq!(controller.run_search("foo"), (1, 2));

        // Forward from the hidden first match lands on the visible one...
        controller.goto_match(1);
        assert_eq!(controller.search_stats(), (2, 2));
        // ...and stepping further stays on it: every other match is hidden.
        controller.goto_match(1);
        assert_eq!(controller.search_stats(), (2, 2));

        // A query whose every match is hidden leaves the active match put.
        {
            let mut s = state.lock().unwrap();
            s.model = TextModel::new("<a>\n  foo\n</a>");
            s.folds = fold::compute(s.model.text(), "xml");
            s.folds[0].collapsed = true;
        }
        assert_eq!(controller.run_search("foo"), (1, 1));
        controller.goto_match(1);
        controller.goto_match(-1);
        assert_eq!(controller.search_stats(), (1, 1));
    }

    #[test]
    fn a_fold_toggle_and_the_plain_mode_limits() {
        // The `plain_limit` prop raises the degradation thresholds: a document past the
        // editable defaults keeps its overlay when the caller raised them.
        let big = "x\n".repeat(PLAIN_LINE_THRESHOLD + 1);
        let mut state = EditorState::new(&big, "xml", false);
        assert!(state.is_plain());
        state.plain_limits = (READ_ONLY_PLAIN_LINE_THRESHOLD, READ_ONLY_PLAIN_BYTE_THRESHOLD);
        assert!(!state.is_plain());

        // A plain editor has no fold buttons: a toggle changes nothing and reports it.
        let state = Arc::new(Mutex::new(EditorState::new("<a>\n  x\n</a>", "xml", false)));
        state.lock().unwrap().plain_limits = (0, 0);
        let controller = EditorController::new(
            state.clone(),
            NodeRef::<Div>::new(),
            NodeRef::<Textarea>::new(),
            NodeRef::<Div>::new(),
            NodeRef::<Div>::new(),
        );
        assert!(state.lock().unwrap().is_plain());
        assert!(!controller.toggle_fold(0));
        assert!(state.lock().unwrap().folds.iter().all(|f| !f.collapsed));
    }
}
