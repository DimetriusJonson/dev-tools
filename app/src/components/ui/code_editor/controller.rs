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
            // Repainting reflows the layers' content, so the scroll position is copied
            // back here too: a repaint while scrolled would otherwise reset the layers.
            self.sync_scroll();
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

        state.painted = true;
        // The overlay HTML was just replaced, which resets both layers' scroll; copy the
        // textarea's position back so a repaint while scrolled keeps the painted lines
        // and the fold buttons under the caret.
        self.sync_scroll();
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
}
