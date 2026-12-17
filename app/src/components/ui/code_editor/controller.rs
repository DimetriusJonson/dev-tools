//! The controller: shared state behind an `Arc` plus the DOM nodes it paints into.
//!
//! Every change (typing, an external value, a language switch, new highlights, a search)
//! funnels through [`EditorController::render`], which rebuilds the overlay HTML and
//! assigns it to `.ce-lines` in one shot. The component owns the Leptos signals and the
//! event handlers; this type owns the text model and the decoration on top of it.

use leptos::html::{Div, Textarea};
use leptos::prelude::*;
use std::sync::{Arc, Mutex};

use super::highlights::{EditorHighlight, LineDecor, add_match_marks, split_highlights};
use super::model::TextModel;
use super::render::{self, LineRender};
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
}

impl EditorState {
    pub fn new(text: &str, lang: &str, read_only: bool) -> Self {
        Self {
            model: TextModel::new(text),
            lang: lang.to_owned(),
            highlights: Vec::new(),
            matches: Vec::new(),
            query: String::new(),
            active: 0,
            composing: false,
            read_only,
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
}

impl EditorController {
    pub fn new(
        state: Arc<Mutex<EditorState>>,
        lines_ref: NodeRef<Div>,
        textarea_ref: NodeRef<Textarea>,
        root_ref: NodeRef<Div>,
    ) -> Self {
        Self { state, lines_ref, textarea_ref, root_ref }
    }

    /// Replaces the text of the model and re-runs an active search against the new text.
    /// Does not touch the textarea: the DOM is the source of truth for what the user
    /// typed, so this only keeps the model in step with it.
    pub fn set_text(&self, text: &str) {
        let mut state = self.state.lock().unwrap();
        if state.model.text() == text {
            return;
        }
        state.model = TextModel::new(text);
        if !state.query.is_empty() {
            state.matches = find_matches(state.model.text(), &state.query);
            state.active = 0;
        } else {
            state.matches = Vec::new();
        }
    }

    /// Rebuilds the overlay HTML from the current state and assigns it to `.ce-lines`.
    ///
    /// The lexer is fresh per pass: multi-line state (an open XML comment) is rebuilt with
    /// the document, so a stale cache would only add work.
    pub fn render(&self) {
        let Some(root) = self.root_ref.get_untracked() else { return };
        let Some(lines_el) = self.lines_ref.get_untracked() else { return };

        let state = self.state.lock().unwrap();

        // The gutter is sized by the digit count of the last line number; the textarea's
        // padding follows through the same attribute.
        let digits = state.model.line_count().max(1).ilog10() as usize + 1;
        let _ = root.set_attribute("data-digits", &digits.to_string());

        if state.is_plain() {
            let _ = root.class_list().add_1("ce-plain");
            return;
        }
        let _ = root.class_list().remove_1("ce-plain");

        let mut decor: Vec<LineDecor> = split_highlights(&state.model, &state.highlights);
        if !state.query.is_empty() {
            add_match_marks(&state.model, &state.matches, state.active, &mut decor);
        }

        let mut lexer = Lexer::new();
        let line_renders: Vec<LineRender> = render::build_line_renders(&state.model, &decor);
        let html = render::render_lines_html(&state.model, &state.lang, &mut lexer, &line_renders);
        lines_el.set_inner_html(&html);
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

    /// Copies the textarea's scroll position to the overlay, so the painted lines travel
    /// with the caret's viewport.
    pub fn sync_scroll(&self) {
        let (Some(textarea), Some(lines)) =
            (self.textarea_ref.get_untracked(), self.lines_ref.get_untracked())
        else {
            return;
        };
        let _ = lines.set_scroll_top(textarea.scroll_top());
        let _ = lines.set_scroll_left(textarea.scroll_left());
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
