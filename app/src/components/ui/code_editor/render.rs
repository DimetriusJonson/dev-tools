//! Rendering of the overlay lines as one HTML string.
//!
//! The editor assigns the result to `.ce-lines` in one shot, which keeps the overlay
//! cheap to rebuild on every keystroke: no per-node DOM bookkeeping, just escaping and
//! span wrapping. Everything here is pure string work, so it is unit-testable off-wasm.

use super::fold;
use super::fold::ViewLine;
use super::highlights::LineDecor;
use super::model::TextModel;
use super::syntax::{Lexer, LexerState, Token};

/// A painted range of one overlay line, in byte offsets of the line.
pub type LineMark = (usize, usize, &'static str);

/// What one overlay line is painted with: classes for the line box itself and marks
/// inside it, both in byte offsets of the line.
#[derive(Clone)]
pub struct LineRender {
    pub classes: String,
    pub marks: Vec<LineMark>,
    /// Whether the textarea's selection covers this row. A collapsed fold's marker row
    /// is a single character in the textarea, so the native `::selection` highlight
    /// reaches only that one char cell of the row the overlay paints wide; the
    /// controller marks the covered rows and the paint tints them like the selection.
    pub sel: bool,
    /// The character cells the native highlight reaches on a covered row — the marker
    /// character's, plus the row's newline when the selection runs past it. The tint
    /// yields exactly these cells to the native highlight (emitted as `--ce-native`);
    /// meaningless while [`sel`](LineRender::sel) is false.
    pub sel_native: u8,
}

/// Renders every overlay line as `<div class="ce-line">…</div>` blocks.
///
/// `lines` holds the per-line decoration (diff line classes, diff and search marks), one
/// entry per line of `model`; `lexer` is re-used across lines so multi-line XML comments
/// survive. `plan` is the fold view ([`super::fold::view_plan`]): hidden lines are lexed
/// for state but not painted, and a [`ViewLine::Marker`] paints the fold's single row —
/// its start line, a grey `...`, the closing tag and the end line's tail. `None` paints
/// the document as-is.
pub fn render_lines_html(
    model: &TextModel,
    lang: &str,
    lexer: &mut Lexer,
    lines: &[LineRender],
    plan: Option<&[ViewLine]>,
) -> String {
    let mut out = String::with_capacity(model.text().len() + model.line_count() * 32);

    match plan {
        None => {
            for (line_idx, line_render) in lines.iter().enumerate() {
                paint_line(&mut out, model, lang, lexer, line_idx, line_render);
            }
        }
        Some(plan) => {
            for entry in plan {
                match entry {
                    ViewLine::Doc(i) => {
                        paint_line(&mut out, model, lang, lexer, *i, &lines[*i]);
                    }
                    ViewLine::Hidden(i) => {
                        // Lexed for the multi-line state, not painted.
                        let _ = lexer.lex_line(lang, model.line_text(*i));
                    }
                    ViewLine::Marker(start, end) => {
                        paint_line_with(
                            &mut out,
                            model,
                            lang,
                            lexer,
                            *start,
                            &lines[*start],
                            &marker_suffix(model, lang, *start, *end),
                        );
                    }
                }
            }
        }
    }

    out
}

/// Renders one window of the overlay: a top spacer, the window's rows, a bottom
/// spacer — the spacers keep the layer's `scrollHeight` at the document's full
/// height so the synced scroll does not move.
///
/// `rows` pairs every painted row's plan entry with its decoration, in row order;
/// hidden rows never appear here. `states` is the per-document-line lexer state
/// cache (the state **after** line `i`), so every row restores the state its
/// document line is lexed under instead of lexing everything before the window:
/// the lines outside the window are not touched at all.
pub fn render_window_html(
    model: &TextModel,
    lang: &str,
    lexer: &mut Lexer,
    rows: &[(ViewLine, LineRender)],
    top_h: f64,
    bottom_h: f64,
    states: &[LexerState],
) -> String {
    let mut out = String::with_capacity((rows.len() + 2) * 96);
    push_spacer(&mut out, top_h);
    for (entry, line_render) in rows {
        let (line_idx, suffix) = match entry {
            ViewLine::Doc(i) => (*i, String::new()),
            ViewLine::Marker(start, end) => (*start, marker_suffix(model, lang, *start, *end)),
            // A hidden row is not a painted row; `rows` never carries one.
            ViewLine::Hidden(_) => continue,
        };
        // The state the document line is lexed under: the cache's state after the
        // line before it — the default at the document start. The cache is exact
        // (built by the same scan the unwindowed paint runs), so restoring per row
        // paints the same tokens the full path would.
        let before =
            line_idx.checked_sub(1).and_then(|prev| states.get(prev)).copied().unwrap_or_default();
        lexer.restore(before);
        paint_line_with(&mut out, model, lang, lexer, line_idx, line_render, &suffix);
    }
    push_spacer(&mut out, bottom_h);
    out
}

/// The ellipsis and the fold's closing token appended to its single marker row:
/// the JSON closing bracket, or the XML closing tag in the tag colour — followed by
/// the end line's remainder after that closing token ([`fold::fold_tail`]): on the
/// shared-line shape (`</a> <b>`) the next fold's opener, lexed like code.
fn marker_suffix(model: &TextModel, lang: &str, start: usize, end: usize) -> String {
    let mut suffix = String::from("<span class=\"ce-fold-marker\">...</span>");
    let start_line = model.line_text(start);
    let end_line = model.line_text(end);
    if lang == "json" {
        if let Some(close) = fold::json_close(end_line) {
            suffix.push_str(&escape_to_string(&close.to_string()));
        }
    } else if let Some(close) = fold::close_tag(start_line) {
        suffix.push_str("<span class=\"");
        suffix.push_str(super::syntax::CLS_TAG);
        suffix.push_str("\">");
        suffix.push_str(&escape_to_string(&close));
        suffix.push_str("</span>");
    }
    // The tail sits after the fold's closer, so it is top-level markup: a fresh lexer
    // paints the same tokens the in-context scan would. The windowed and unwindowed
    // paths share this suffix, and the textarea's marker stays the single marker char.
    if let Some(tail) = fold::fold_tail(lang, start_line, end_line) {
        let mut lexer = Lexer::new();
        let tokens = lexer.lex_line(lang, tail);
        suffix.push_str(&render_line_content(tail, &tokens, &[]));
    }
    suffix
}

/// A spacer div holding the rows above or below the window; nothing to hold for a
/// zero height (the document edge).
fn push_spacer(out: &mut String, height: f64) {
    if height > 0.0 {
        out.push_str("<div class=\"ce-spacer\" style=\"height: ");
        out.push_str(&height.to_string());
        out.push_str("px\"></div>");
    }
}

/// One `<div class="ce-line">…</div>`: the gutter number and the lexed, decorated line.
fn paint_line(
    out: &mut String,
    model: &TextModel,
    lang: &str,
    lexer: &mut Lexer,
    line_idx: usize,
    line_render: &LineRender,
) {
    paint_line_with(out, model, lang, lexer, line_idx, line_render, "");
}

/// [`paint_line`] with `suffix` HTML appended inside the line's code span — the fold
/// marker's ellipsis, closing tag and the end line's tail ride the start line's row.
fn paint_line_with(
    out: &mut String,
    model: &TextModel,
    lang: &str,
    lexer: &mut Lexer,
    line_idx: usize,
    line_render: &LineRender,
    suffix: &str,
) {
    let line = model.line_text(line_idx);
    let tokens = lexer.lex_line(lang, line);

    out.push_str("<div class=\"ce-line");
    if !line_render.classes.is_empty() {
        out.push(' ');
        out.push_str(&line_render.classes);
    }
    if line_render.sel {
        out.push_str(" ce-sel");
    }
    out.push('"');
    if line_render.sel && line_render.sel_native > 1 {
        out.push_str(" style=\"--ce-native: ");
        out.push_str(&line_render.sel_native.to_string());
        out.push('"');
    }
    out.push('>');
    out.push_str("<span class=\"ce-gutter\">");
    out.push_str(&(line_idx + 1).to_string());
    out.push_str("</span><span class=\"ce-code\">");
    out.push_str(&render_line_content(line, &tokens, &line_render.marks));
    out.push_str(suffix);
    out.push_str("</span></div>");
}

/// A fold button of the `.ce-fold-layer`: the view row it sits on (row 0 is the first
/// painted line), the document line it folds and its collapsed state.
pub struct FoldButton {
    pub row: usize,
    pub start: usize,
    pub collapsed: bool,
}

/// Renders the fold-button layer: one absolutely positioned button per fold button row,
/// offset by the line height through the `--ce-line-h` custom property, plus a sizer whose
/// height matches the document so the layer scrolls in lockstep with the textarea — without
/// it the layer's scroll range ends at the last button and the buttons drift over the wrong
/// lines once the textarea is scrolled past that point.
pub fn render_fold_layer(
    buttons: &[FoldButton],
    collapse_label: &str,
    expand_label: &str,
    line_count: usize,
) -> String {
    let mut out = String::with_capacity(buttons.len() * 96 + 64);
    for button in buttons {
        let label = if button.collapsed { expand_label } else { collapse_label };
        let glyph = if button.collapsed { '▸' } else { '▾' };
        out.push_str("<button type=\"button\" class=\"ce-fold-btn\" data-row=\"");
        out.push_str(&button.row.to_string());
        out.push_str("\" data-start=\"");
        out.push_str(&button.start.to_string());
        out.push_str("\" style=\"top: calc(var(--ce-line-h) * ");
        out.push_str(&button.row.to_string());
        out.push_str(")\" aria-label=\"");
        out.push_str(&escape_to_string(label));
        out.push_str("\" title=\"");
        out.push_str(&escape_to_string(label));
        out.push_str("\">");
        out.push_str(&glyph.to_string());
        out.push_str("</button>");
    }
    // The sizer gives the layer the document's full scrollable height; the buttons are
    // absolutely positioned and would otherwise leave the layer shorter than the text.
    out.push_str("<div style=\"height: calc(var(--ce-line-h) * ");
    out.push_str(&line_count.to_string());
    out.push_str(")\"></div>");
    out
}

/// Escapes `text` into an owned string.
fn escape_to_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape_into(&mut out, text);
    out
}

/// Escapes `line` and wraps it in spans so that `tokens` (byte ranges of the line) and
/// `marks` (byte ranges of the line) show through.
fn render_line_content(line: &str, tokens: &[Token], marks: &[LineMark]) -> String {
    let len = line.len();

    // Every offset where the set of active classes can change.
    let mut bounds: Vec<usize> = Vec::with_capacity(tokens.len() * 2 + marks.len() * 2 + 2);
    for t in tokens {
        bounds.push(t.from.min(len));
        bounds.push(t.to.min(len));
    }
    for &(from, to, _) in marks {
        bounds.push(from.min(len));
        bounds.push(to.min(len));
    }
    bounds.sort_unstable();
    bounds.dedup();

    let mut out = String::with_capacity(len);
    let mut pos = 0usize;
    let mut next = 0usize; // index into `bounds`
    let mut token_cursor = 0usize;

    while pos < len {
        let seg_end = bounds.get(next).copied().unwrap_or(len).max(pos);
        if seg_end > pos {
            let classes = classes_at(tokens, marks, pos, &mut token_cursor);
            if classes.is_empty() {
                escape_into(&mut out, &line[pos..seg_end]);
            } else {
                out.push_str("<span class=\"");
                out.push_str(&classes);
                out.push_str("\">");
                escape_into(&mut out, &line[pos..seg_end]);
                out.push_str("</span>");
            }
        }
        pos = seg_end;
        while bounds.get(next).copied().is_some_and(|b| b <= pos) {
            next += 1;
        }
    }

    if out.is_empty() {
        // An empty line still needs a box so the gutter number keeps the line aligned.
        out.push('\u{200B}');
    }

    out
}

/// Appends `text` to `out`, escaping the HTML-sensitive characters.
fn escape_into(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

/// The classes active at byte offset `offset` of a line: the covering token (tokens do
/// not overlap, so a monotonic cursor walks them) and every covering mark.
fn classes_at(tokens: &[Token], marks: &[LineMark], offset: usize, cursor: &mut usize) -> String {
    let mut classes: Vec<&str> = Vec::new();
    while *cursor + 1 < tokens.len() && tokens[*cursor + 1].from <= offset {
        *cursor += 1;
    }
    if let Some(token) = tokens.get(*cursor) {
        if token.from <= offset && offset < token.to {
            classes.push(token.class);
        }
    }
    for &(from, to, class) in marks {
        if from <= offset && offset < to {
            classes.push(class);
        }
    }
    classes.join(" ")
}

/// Builds the [`LineRender`]s of the whole document from its [`LineDecor`]s.
pub fn build_line_renders(model: &TextModel, decor: &[LineDecor]) -> Vec<LineRender> {
    decor
        .iter()
        .enumerate()
        .map(|(line_idx, d)| LineRender {
            classes: d.line_classes.join(" "),
            marks: decor_marks(model, line_idx, d),
            sel: false,
            sel_native: 0,
        })
        .collect()
}

/// Builds the [`LineRender`]s of the document lines `lines`, in `lines` order: the
/// windowed paint asks for the document lines its window paints and pairs each result
/// with its line, so the rows' decoration stays indexable by position. `decor` has one
/// entry per line of `lines`, as [`super::highlights::split_highlights_in`] returns.
pub fn build_line_renders_for(
    model: &TextModel,
    decor: &[LineDecor],
    lines: &[usize],
) -> Vec<(usize, LineRender)> {
    debug_assert_eq!(lines.len(), decor.len());
    lines
        .iter()
        .zip(decor)
        .map(|(&line, d)| {
            (
                line,
                LineRender {
                    classes: d.line_classes.join(" "),
                    marks: decor_marks(model, line, d),
                    sel: false,
                    sel_native: 0,
                },
            )
        })
        .collect()
}

/// Turns a [`LineDecor`] (UTF-16 marks relative to the line start) into byte-offset
/// [`LineMark`]s of the line.
pub fn decor_marks(model: &TextModel, line_idx: usize, decor: &LineDecor) -> Vec<LineMark> {
    let line_start_byte = model.line_start_byte(line_idx);
    let line_start_u16 = model.line_start_u16(line_idx);

    decor
        .marks
        .iter()
        .map(|&(from, to, class)| {
            let from_byte = model.utf16_to_byte(line_start_u16 + from) - line_start_byte;
            let to_byte = model.utf16_to_byte(line_start_u16 + to) - line_start_byte;
            (from_byte, to_byte, class)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> LineRender {
        LineRender { classes: String::new(), marks: vec![], sel: false, sel_native: 0 }
    }

    #[test]
    fn escapes_text() {
        let model = TextModel::new("<a> & \"x\"</a>");
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "text", &mut lexer, &[plain()], None);
        assert!(html.contains("&lt;a&gt;"));
        assert!(html.contains("&amp;"));
        assert!(html.contains("&quot;x&quot;"));
    }

    #[test]
    fn empty_line_gets_zero_width_space() {
        let model = TextModel::new("");
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "text", &mut lexer, &[plain()], None);
        assert!(html.contains('\u{200B}'));
    }

    #[test]
    fn xml_document_gets_token_spans_on_every_line() {
        let text = "<?xml version=\"1.0\"?>\n<root attr=\"1\">\n  <child/>\n</root>\n";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let line_renders = build_line_renders(&model, &decor);
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "xml", &mut lexer, &line_renders, None);
        assert!(html.contains("<span class=\"tok-tag\">"));
        assert!(html.contains("<span class=\"tok-attr\">"));
        assert!(html.contains("<span class=\"tok-string\">"));
        // One painted line per document line (the trailing `\n` adds an empty last one).
        assert_eq!(html.matches("class=\"ce-line\"").count(), 5);
        assert!(html.contains("<span class=\"ce-gutter\">1</span>"));
    }

    #[test]
    fn plan_paints_the_fold_as_one_row_with_the_closing_tag() {
        let text = "<root>\n  hidden\n</root>";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let line_renders = build_line_renders(&model, &decor);
        let plan = vec![
            super::super::fold::ViewLine::Marker(0, 2),
            super::super::fold::ViewLine::Hidden(1),
            super::super::fold::ViewLine::Hidden(2),
        ];
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "xml", &mut lexer, &line_renders, Some(&plan));
        // One painted row for the whole fold: the hidden line never reaches the overlay.
        assert_eq!(html.matches("class=\"ce-line").count(), 1);
        assert!(!html.contains("hidden"));
        // The row carries the start line, the grey ellipsis and the closing tag.
        assert!(html.contains("<span class=\"ce-fold-marker\">...</span>"));
        assert!(html.contains("<span class=\"tok-tag\">&lt;/root&gt;</span>"));
    }

    #[test]
    fn plan_paints_json_folds_with_the_closing_bracket() {
        let text = "{\n  \"a\": [\n    1\n  ]\n}";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let line_renders = build_line_renders(&model, &decor);
        // Collapse the outer object (0, 4): its one row shows `{`, the grey ellipsis, `}`.
        let plan = vec![
            super::super::fold::ViewLine::Marker(0, 4),
            super::super::fold::ViewLine::Hidden(1),
            super::super::fold::ViewLine::Hidden(2),
            super::super::fold::ViewLine::Hidden(3),
            super::super::fold::ViewLine::Hidden(4),
        ];
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "json", &mut lexer, &line_renders, Some(&plan));
        assert_eq!(html.matches("class=\"ce-line").count(), 1);
        assert!(html.contains("<span class=\"ce-fold-marker\">...</span>}"));
        assert!(!html.contains("hidden"));
    }

    #[test]
    fn the_selected_marker_row_carries_the_selection_class() {
        let text = "<root>\n  hidden\n</root>";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let mut line_renders = build_line_renders(&model, &decor);
        // The selection covers the fold's marker character: the row the overlay paints
        // wide for it carries the tint the textarea's one-char-cell highlight cannot reach.
        line_renders[0].sel = true;
        let plan = vec![
            fold::ViewLine::Marker(0, 2),
            fold::ViewLine::Hidden(1),
            fold::ViewLine::Hidden(2),
        ];
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "xml", &mut lexer, &line_renders, Some(&plan));
        assert!(html.contains("class=\"ce-line ce-sel\""));
    }

    #[test]
    fn a_covered_row_yields_the_newline_cell_to_the_native_highlight() {
        let text = "<root>\n  hidden\n</root>";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let mut line_renders = build_line_renders(&model, &decor);
        // The selection runs past the marker character, so the native highlight reaches
        // the row's newline cell too: the tint yields both cells to it.
        line_renders[0].sel = true;
        line_renders[0].sel_native = 2;
        let plan = vec![
            fold::ViewLine::Marker(0, 2),
            fold::ViewLine::Hidden(1),
            fold::ViewLine::Hidden(2),
        ];
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "xml", &mut lexer, &line_renders, Some(&plan));
        assert!(html.contains("class=\"ce-line ce-sel\" style=\"--ce-native: 2\""));
    }

    #[test]
    fn an_unselected_row_carries_no_selection_class() {
        let text = "<root>\n  hidden\n</root>";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let line_renders = build_line_renders(&model, &decor);
        let plan = vec![
            fold::ViewLine::Marker(0, 2),
            fold::ViewLine::Hidden(1),
            fold::ViewLine::Hidden(2),
        ];
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "xml", &mut lexer, &line_renders, Some(&plan));
        assert!(!html.contains("ce-sel"));
    }

    #[test]
    fn the_windowed_selected_marker_row_carries_the_selection_class() {
        let model = TextModel::new("<root>\n  hidden\n</root>");
        let rows = vec![(
            fold::ViewLine::Marker(0, 2),
            LineRender { classes: String::new(), marks: vec![], sel: true, sel_native: 0 },
        )];
        let mut lexer = Lexer::new();
        let html = render_window_html(&model, "xml", &mut lexer, &rows, 0.0, 0.0, &[]);
        assert!(html.contains("class=\"ce-line ce-sel\""));
    }

    #[test]
    fn fold_layer_positions_buttons_by_row() {
        let buttons = vec![
            FoldButton { row: 0, start: 1, collapsed: false },
            super::FoldButton { row: 4, start: 4, collapsed: true },
        ];
        let html = render_fold_layer(&buttons, "fold", "unfold", 10);
        assert!(html.contains("data-start=\"1\""));
        assert!(html.contains("style=\"top: calc(var(--ce-line-h) * 0)\""));
        assert!(html.contains("data-start=\"4\""));
        // Collapsed buttons offer the expand glyph and label.
        assert!(html.contains(">▾</button>"));
        assert!(html.contains(">▸</button>"));
        // The sizer spans the document so the layer scrolls with the textarea.
        assert!(html.contains("style=\"height: calc(var(--ce-line-h) * 10)\""));
    }

    #[test]
    fn fold_layer_escapes_labels() {
        let buttons = vec![
            super::FoldButton { row: 0, start: 0, collapsed: false },
            super::FoldButton { row: 1, start: 1, collapsed: true },
        ];
        let html = render_fold_layer(&buttons, "<fold>", "&", 5);
        assert!(html.contains("aria-label=\"&lt;fold&gt;\""));
        assert!(html.contains("title=\"&amp;\""));
        assert!(!html.contains("aria-label=\"<fold>\""));
    }

    #[test]
    fn line_classes_and_marks_wrap_their_ranges() {
        let model = TextModel::new("hello");
        let mut lexer = Lexer::new();
        let lines = [LineRender {
            classes: "ce-diff-line-added".to_owned(),
            marks: vec![(0, 2, "m1"), (3, 5, "m2")],
            sel: false,
            sel_native: 0,
        }];
        let html = render_lines_html(&model, "text", &mut lexer, &lines, None);
        assert!(html.contains("class=\"ce-line ce-diff-line-added\""));
        assert!(html.contains("<span class=\"m1\">he</span>"));
        assert!(html.contains("<span class=\"m2\">lo</span>"));
    }

    #[test]
    fn tokens_and_marks_combine_at_the_same_offset() {
        let model = TextModel::new(r#"{"a":1}"#);
        let mut lexer = Lexer::new();
        // The mark covers the key token exactly, so the span carries both classes; the
        // quote characters are escaped in the overlay HTML.
        let lines =
            [LineRender {
                classes: String::new(),
                marks: vec![(1, 4, "m")],
                sel: false,
                sel_native: 0,
            }];
        let html = render_lines_html(&model, "json", &mut lexer, &lines, None);
        assert!(html.contains("<span class=\"tok-keyword m\">&quot;a&quot;</span>"));
    }

    #[test]
    fn window_paints_the_spacers_bracketing_the_rows() {
        let model = TextModel::new("<!-- a\n<!-- b\nx\ny");
        let rows = vec![(fold::ViewLine::Doc(1), plain()), (fold::ViewLine::Doc(2), plain())];
        // The states the full scan leaves after lines 0 and 1: the window restores
        // row 1 under the state line 0 left, row 2 under the state line 1 left.
        let states = {
            let mut s = vec![];
            let mut lexer = Lexer::new();
            for line in ["<!-- a", "<!-- b"] {
                lexer.skip_line("xml", line);
                s.push(lexer.state());
            }
            s
        };
        let mut lexer = Lexer::new();
        let html = render_window_html(&model, "xml", &mut lexer, &rows, 48.0, 96.0, &states);
        // The spacers keep the layer's scroll range at the document's full height.
        assert!(html.starts_with("<div class=\"ce-spacer\" style=\"height: 48px\"></div>"));
        assert!(html.ends_with("<div class=\"ce-spacer\" style=\"height: 96px\"></div>"));
        // Only the window's rows are painted, with their own gutter numbers.
        assert_eq!(html.matches("class=\"ce-line\"").count(), 2);
        assert!(html.contains("<span class=\"ce-gutter\">2</span>"));
        assert!(html.contains("<span class=\"ce-gutter\">3</span>"));
        // The restored state makes row 1's `<!-- b` a comment, exactly as the full
        // scan lexes it: the window paints the same tokens the unwindowed path would.
        assert!(html.contains("<span class=\"tok-comment\">"));
    }

    #[test]
    fn window_paints_the_marker_row_with_its_suffix() {
        let model = TextModel::new("<root>\n  hidden\n</root>");
        let rows = vec![(fold::ViewLine::Marker(0, 2), plain())];
        let mut lexer = Lexer::new();
        let html = render_window_html(&model, "xml", &mut lexer, &rows, 0.0, 0.0, &[]);
        assert_eq!(html.matches("class=\"ce-line").count(), 1);
        assert!(html.contains("<span class=\"ce-gutter\">1</span>"));
        assert!(html.contains("<span class=\"ce-fold-marker\">...</span>"));
        assert!(html.contains("<span class=\"tok-tag\">&lt;/root&gt;</span>"));
        // A zero-height spacer is not painted at all.
        assert!(!html.contains("ce-spacer"));
    }

    #[test]
    fn the_marker_row_carries_the_shared_end_lines_remainder() {
        // The shared-line shape: the end line closes this fold and opens the next one
        // on the same line. The marker row must carry that remainder — the next fold's
        // opener — after the closing tag, not drop it.
        let text = "<Row>\n  hidden\n</Row>   <Row>\n  shown\n</Row>";
        let model = TextModel::new(text);
        let decor: Vec<LineDecor> = vec![LineDecor::default(); model.line_count()];
        let line_renders = build_line_renders(&model, &decor);
        let mut folds = fold::compute(text, "xml");
        folds[0].collapsed = true;
        let plan = fold::view_plan(&folds, model.line_count()).unwrap();
        let mut lexer = Lexer::new();
        let html = render_lines_html(&model, "xml", &mut lexer, &line_renders, Some(&plan));
        // One marker row: start line, ellipsis, closing tag, then the tail — the end
        // line's `<Row>` opener, lexed like the start line's.
        assert_eq!(html.matches("class=\"ce-fold-marker\"").count(), 1);
        assert!(html.contains(
            "<span class=\"ce-fold-marker\">...</span><span class=\"tok-tag\">&lt;/Row&gt;</span>   &lt;<span class=\"tok-tag\">Row</span>&gt;"
        ));
        // The first fold's hidden line stays out; the lines after the fold paint.
        assert!(!html.contains("hidden"));
        assert!(html.contains("shown"));
    }

    #[test]
    fn the_windowed_marker_row_carries_the_tail_too() {
        let model = TextModel::new("<a>\n  x\n</a>   <b>\n  y\n</b>");
        let rows = vec![(fold::ViewLine::Marker(0, 2), plain())];
        let mut lexer = Lexer::new();
        let html = render_window_html(&model, "xml", &mut lexer, &rows, 0.0, 0.0, &[]);
        assert!(html.contains(
            "<span class=\"ce-fold-marker\">...</span><span class=\"tok-tag\">&lt;/a&gt;</span>   &lt;<span class=\"tok-tag\">b</span>&gt;"
        ));
    }

    #[test]
    fn window_row_restores_the_state_of_the_line_before_it() {
        let model = TextModel::new("a\n<!-- c\nb");
        // Row 1 paints line 2: the cache restores from `states[1]`, the state line 1
        // left — the comment that opened there still swallows the plain `b`.
        let states = {
            let mut s = vec![];
            let mut lexer = Lexer::new();
            for line in ["a", "<!-- c"] {
                lexer.skip_line("xml", line);
                s.push(lexer.state());
            }
            s
        };
        let rows = vec![(fold::ViewLine::Doc(2), plain())];
        let mut lexer = Lexer::new();
        let html = render_window_html(&model, "xml", &mut lexer, &rows, 0.0, 24.0, &states);
        assert!(html.contains("<span class=\"tok-comment\">b</span>"));
    }

    #[test]
    fn decor_marks_convert_utf16_to_bytes() {
        let model = TextModel::new("a\u{1F600}b");
        let decor = LineDecor { line_classes: Vec::new(), marks: vec![(1, 3, "m")] };
        let marks = decor_marks(&model, 0, &decor);
        assert_eq!(marks, vec![(1, 5, "m")]); // the emoji is 4 bytes
    }
}
