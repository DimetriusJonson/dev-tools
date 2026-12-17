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
use super::highlights::{EditorHighlight, LineDecor, add_match_marks, split_highlights};
use super::model::TextModel;
use super::render::{self, FoldButton, LineRender};
use super::search::find_matches;
use super::syntax::Lexer;

/// Above this an editable editor stops painting tokens, gutter and diff marks and lets
/// the plain textarea show the text: rebuilding an overlay for a huge document on every
/// keystroke would cost more than the highlighting is worth. A read-only editor has no
/// per-keystroke funnel (it repaints on an explicit action only), so size never degrades
/// it; the thresholds are an editing-cost guard, not a rendering limit.
const PLAIN_LINE_THRESHOLD: usize = 20_000;
const PLAIN_BYTE_THRESHOLD: usize = 1_000_000;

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
    /// A read-only editor repaints on explicit actions only, so document size never
    /// degrades it to the plain textarea.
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
        }
    }

    /// True when the editor degrades to a plain textarea: no tokens, gutter or marks.
    /// Only an editable editor over the size thresholds degrades; a read-only editor
    /// repaints on explicit actions only, so size never degrades it.
    pub fn is_plain(&self) -> bool {
        !self.read_only
            && (self.model.line_count() > PLAIN_LINE_THRESHOLD
                || self.model.text().len() > PLAIN_BYTE_THRESHOLD)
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
    /// The folds are recomputed for the new text (and unfolded); the language switch
    /// keeps its own funnel. Does not touch the textarea: the DOM is the source of truth
    /// for what the user typed, so this only keeps the model in step with it.
    pub fn set_text(&self, text: &str) {
        let mut state = self.state.lock().unwrap();
        if state.model.text() == text {
            return;
        }
        state.model = TextModel::new(text);
        state.painted = false;
        state.folds = fold::compute(text, &state.lang);
        if !state.query.is_empty() {
            state.matches = find_matches(state.model.text(), &state.query);
            state.active = 0;
        } else {
            state.matches = Vec::new();
        }
    }

    /// Rebuilds the overlay HTML from the current state and assigns it to `.ce-lines`,
    /// and rebuilds the fold-button layer.
    ///
    /// The lexer is fresh per pass: multi-line state (an open XML comment) is rebuilt with
    /// the document, so a stale cache would only add work. Hidden lines of collapsed folds
    /// are lexed for state but not painted; a marker line stands in for them.
    pub fn render(&self) {
        let Some(root) = self.root_ref.get_untracked() else { return };
        let Some(lines_el) = self.lines_ref.get_untracked() else { return };

        let mut state = self.state.lock().unwrap();

        // The gutter is sized by the digit count of the last line number; the textarea's
        // padding follows through the same attribute.
        let digits = state.model.line_count().max(1).ilog10() as usize + 1;
        let _ = root.set_attribute("data-digits", &digits.to_string());

        // The fold buttons live in their own layer; plain mode has no fold layer.
        let fold_layer_html = if state.is_plain() {
            String::new()
        } else {
            let buttons: Vec<FoldButton> = fold::fold_rows(&state.folds, state.model.line_count())
                .into_iter()
                .map(|(row, start)| FoldButton {
                    row,
                    start,
                    collapsed: state.folds.iter().any(|f| f.start == start && f.collapsed),
                })
                .collect();
            render::render_fold_layer(
                &buttons,
                &state.fold_labels.0,
                &state.fold_labels.1,
                state.model.line_count(),
            )
        };
        if let Some(layer) = self.fold_layer_ref.get_untracked() {
            layer.set_inner_html(&fold_layer_html);
        }

        if state.is_plain() {
            let _ = root.class_list().add_1("ce-plain");
            state.painted = true;
            return;
        }
        let _ = root.class_list().remove_1("ce-plain");

        let mut decor: Vec<LineDecor> = split_highlights(&state.model, &state.highlights);
        if !state.query.is_empty() {
            add_match_marks(&state.model, &state.matches, state.active, &mut decor);
        }

        let mut lexer = Lexer::new();
        let line_renders: Vec<LineRender> = render::build_line_renders(&state.model, &decor);
        let plan = fold::view_plan(&state.folds, state.model.line_count());
        let html = render::render_lines_html(
            &state.model,
            &state.lang,
            &mut lexer,
            &line_renders,
            plan.as_deref(),
        );
        lines_el.set_inner_html(&html);
        self.align_overlay();
        state.painted = true;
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
            let _ = textarea.set_value(&view);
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
    /// scrolls it into view.
    pub fn goto_match(&self, delta: isize) {
        let range = {
            let mut state = self.state.lock().unwrap();
            if state.matches.is_empty() {
                return;
            }
            state.active =
                (state.active as isize + delta).rem_euclid(state.matches.len() as isize) as usize;
            state.matches[state.active]
        };

        if let Some(textarea) = self.textarea_ref.get_untracked() {
            // Focus first: a focused textarea scrolls its selection into view itself, so
            // the caret and the view stay together.
            let _ = textarea.focus();
            let (from, to) = range;
            let _ = textarea.set_selection_start(Some(from as u32));
            let _ = textarea.set_selection_end(Some(to as u32));
        }
        self.render();
    }

    /// Height of the textarea's horizontal scrollbar in px, or 0 while the content fits.
    /// The textarea has no bottom border or padding, so the difference between the root's
    /// and the textarea's client height is exactly the scrollbar.
    fn scrollbar_height(&self) -> i32 {
        let (Some(root), Some(textarea)) = (
            self.root_ref.get_untracked(),
            self.textarea_ref.get_untracked(),
        ) else {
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
        let layers =
            [self.lines_ref.get_untracked(), self.fold_layer_ref.get_untracked()];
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
    fn oversized_editable_degrades_but_read_only_never_does() {
        // More than `PLAIN_LINE_THRESHOLD` lines trips the size guard.
        let big = "x\n".repeat(PLAIN_LINE_THRESHOLD + 1);
        assert!(EditorState::new(&big, "text", false).is_plain());
        // The read-only editor repaints on explicit actions only, so it keeps its overlay.
        assert!(!EditorState::new(&big, "text", true).is_plain());
    }
}
