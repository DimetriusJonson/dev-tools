//! Text model of the editor: the text itself plus a line index with byte offsets.
//!
//! Every offset that crosses the component boundary (highlights, search matches,
//! selections) is a UTF-16 code unit count, because that is what the DOM reports and
//! what `text_diff` produces. Inside the model, text is stored as a plain `String`,
//! so the conversions below are the single place where the two units meet.

/// The text of the document and the byte offsets of its lines.
///
/// Lines are separated by `\n` only: the textarea normalises `\r\n` and `\r` to `\n`
/// when its value is read, and [`TextModel::new`] normalises a stray `\r` as well, so
/// the model never has to think about carriage returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextModel {
    text: String,
    /// Byte offset of the first char of every line; the first entry is always `0`.
    line_starts: Vec<usize>,
    /// UTF-16 length of every line's content, excluding its `\n`; same length as
    /// `line_starts`, so `line_starts_u16[i]` is the UTF-16 offset of line `i`.
    line_starts_u16: Vec<usize>,
    utf16_len: usize,
}

impl Default for TextModel {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextModel {
    pub fn new(text: &str) -> Self {
        // A lone `\r` can only arrive from an external value that bypassed the
        // textarea; normalising once here keeps the line index honest.
        let owned;
        let text = if text.contains('\r') {
            owned = text.replace("\r\n", "\n").replace('\r', "\n");
            &owned
        } else {
            text
        };

        let mut line_starts = vec![0usize];
        let mut line_starts_u16 = vec![0usize];
        let mut utf16_len = 0usize;

        for (byte_idx, ch) in text.char_indices() {
            utf16_len += ch.len_utf16();
            if ch == '\n' {
                line_starts.push(byte_idx + 1);
                line_starts_u16.push(utf16_len); // the `\n` is already counted above
            }
        }

        Self { text: text.to_owned(), line_starts, line_starts_u16, utf16_len }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Total length of the text in UTF-16 code units.
    pub fn len_utf16(&self) -> usize {
        self.utf16_len
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// UTF-16 offset of the first char of line `line`.
    pub fn line_start_u16(&self, line: usize) -> usize {
        self.line_starts_u16[line]
    }

    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line];
        &self.text[start..self.line_end_byte(line)]
    }

    /// Index of the line the byte offset falls into; out-of-range offsets clamp to the
    /// last line.
    pub fn line_at_byte(&self, byte_idx: usize) -> usize {
        let line = match self.line_starts.binary_search(&byte_idx) {
            Ok(line) => line,
            Err(insert) => insert.saturating_sub(1),
        };
        line.min(self.line_count() - 1)
    }

    /// Index of the line the UTF-16 offset falls into; out-of-range offsets clamp to
    /// the last line.
    pub fn line_at_utf16(&self, utf16_idx: usize) -> usize {
        match self.line_starts_u16.binary_search(&utf16_idx) {
            Ok(line) => line,
            Err(insert) => insert.saturating_sub(1),
        }
        .min(self.line_count() - 1)
    }

    /// Byte offset of the start of line `line`.
    pub fn line_start_byte(&self, line: usize) -> usize {
        self.line_starts[line]
    }

    /// UTF-16 offset of the start of line `line`.
    pub fn byte_to_utf16(&self, byte_idx: usize) -> usize {
        let line = self.line_at_byte(byte_idx);
        let mut utf16 = self.line_starts_u16[line];
        // Snap to a char boundary so callers may pass offsets in the middle of a char.
        let byte_idx = floor_char_boundary(&self.text, byte_idx.min(self.text.len()));
        for ch in self.text[self.line_starts[line]..byte_idx].chars() {
            utf16 += ch.len_utf16();
        }
        utf16
    }

    /// UTF-16 offset of the end of line `line`, not counting its `\n`.
    pub fn line_end_utf16(&self, line: usize) -> usize {
        self.byte_to_utf16(self.line_end_byte(line))
    }

    /// Byte offset of the `\n` that ends line `line` (or of the text end for the last
    /// line).
    pub fn line_end_byte(&self, line: usize) -> usize {
        match self.line_starts.get(line + 1) {
            Some(&next) => next - 1,
            None => self.text.len(),
        }
    }

    /// Byte offset of a UTF-16 offset, clamped to the text length.
    pub fn utf16_to_byte(&self, utf16_idx: usize) -> usize {
        let utf16_idx = utf16_idx.min(self.utf16_len);
        let line = self.line_at_utf16(utf16_idx);
        let mut counted = self.line_starts_u16[line];
        let mut byte = self.line_starts[line];

        for (offset, ch) in self.text[byte..].char_indices() {
            if counted >= utf16_idx {
                break;
            }
            counted += ch.len_utf16();
            byte = self.line_starts[line] + offset + ch.len_utf8();
        }

        byte.min(self.text.len())
    }

    /// Clamps a `[from, to)` range to the text, dropping empty or inverted ranges.
    pub fn clamp_range(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let len = self.utf16_len;
        let from = from.min(len);
        let to = to.clamp(from, len);
        (to > from).then_some((from, to))
    }
}

/// The largest offset `<= idx` that lies on a char boundary; `text.len()` always is one.
fn floor_char_boundary(text: &str, idx: usize) -> usize {
    let mut idx = idx.min(text.len());
    while !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_one_empty_line() {
        let model = TextModel::new("");
        assert_eq!(model.line_count(), 1);
        assert_eq!(model.len_utf16(), 0);
        assert_eq!(model.line_text(0), "");
        assert_eq!(model.clamp_range(0, 0), None);
    }

    #[test]
    fn counts_lines_and_offsets() {
        let model = TextModel::new("ab\ncd\ne");
        assert_eq!(model.line_count(), 3);
        assert_eq!(model.line_text(0), "ab");
        assert_eq!(model.line_text(1), "cd");
        assert_eq!(model.line_text(2), "e");
        assert_eq!(model.len_utf16(), 7); // 2 + 1 + 2 + 1 + 1 + 1 + 1
        assert_eq!(model.line_at_utf16(0), 0);
        assert_eq!(model.line_at_utf16(2), 0); // the `\n` of line 0 belongs to line 0
        assert_eq!(model.line_at_utf16(3), 1);
        assert_eq!(model.line_at_utf16(100), 2);
        assert_eq!(model.utf16_to_byte(3), 3);
        assert_eq!(model.byte_to_utf16(3), 3);
    }

    #[test]
    fn utf16_offsets_count_surrogate_pairs_as_two() {
        // "a\u{1F600}b": the emoji is one char but two UTF-16 units.
        let model = TextModel::new("a\u{1F600}b");
        assert_eq!(model.len_utf16(), 4);
        assert_eq!(model.line_at_utf16(1), 0);
        assert_eq!(model.utf16_to_byte(1), 1);
        // A UTF-16 offset inside a surrogate pair snaps to the next char boundary.
        assert_eq!(model.utf16_to_byte(2), 5);
        // Bytes inside a char snap down to the start of that char.
        assert_eq!(model.byte_to_utf16(3), 1);
        assert_eq!(model.byte_to_utf16(5), 3);
        assert_eq!(model.byte_to_utf16(6), 4);
        // Clamping keeps offsets inside the text.
        assert_eq!(model.utf16_to_byte(99), 6);
        assert_eq!(model.clamp_range(0, 99), Some((0, 4)));
        assert_eq!(model.clamp_range(99, 3), None);
    }

    #[test]
    fn normalises_carriage_returns() {
        let model = TextModel::new("a\r\nb\rc");
        assert_eq!(model.line_count(), 3);
        assert_eq!(model.line_text(0), "a");
        assert_eq!(model.line_text(2), "c");
        assert!(!model.text().contains('\r'));
    }

    #[test]
    fn no_trailing_newline_does_not_add_an_empty_line() {
        let model = TextModel::new("a\nb");
        assert_eq!(model.line_count(), 2);
        let model = TextModel::new("a\nb\n");
        assert_eq!(model.line_count(), 3);
        assert_eq!(model.line_text(2), "");
    }
}
