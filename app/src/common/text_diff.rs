//! Line diff of two texts with the ranges a code editor needs to paint them.
//!
//! Every offset here is counted in UTF-16 code units, because that is what CodeMirror
//! counts: a byte offset from Rust would place the marks wrong in any text with non-ASCII
//! characters.

use serde::Serialize;

/// Above this the LCS table is not built at all: the differing middle is taken wholesale,
/// which keeps a diff of two huge documents usable instead of exhausting the heap.
const MAX_LCS_CELLS: usize = 4_000_000;
const MAX_TOKEN_CELLS: usize = 250_000;

pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

/// A range of the compared document to paint.
#[derive(Clone, Serialize)]
pub struct DiffHighlight {
    pub from: usize,
    pub to: usize,
    /// A background over the whole line, instead of a mark inside it.
    pub line: bool,
}

pub struct DiffResult {
    pub left: Vec<DiffHighlight>,
    pub right: Vec<DiffHighlight>,
    pub stats: DiffStats,
    pub identical: bool,
}

/// A line of the document, without its line break, with its position in UTF-16 units.
struct Line<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

/// A run of a line, in char indices, with the same run in UTF-16 units.
struct Token {
    from: usize,
    to: usize,
    start: usize,
    end: usize,
}

struct InlineRange {
    start: usize,
    end: usize,
}

enum Op {
    Equal,
    Delete(usize),
    Insert(usize),
}

pub fn diff_texts(left_text: &str, right_text: &str) -> DiffResult {
    let left_lines = split_lines(left_text);
    let right_lines = split_lines(right_text);
    let ops = lcs_ops(&left_lines, &right_lines);

    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut stats = DiffStats { added: 0, removed: 0, changed: 0 };

    let mut index = 0;
    while index < ops.len() {
        if matches!(ops[index], Op::Equal) {
            index += 1;
            continue;
        }

        // One hunk: deletes and inserts between two equal lines. Paired runs of them are
        // changes of the same line, and only the leftovers are a pure add or remove.
        let mut deletes = Vec::new();
        let mut inserts = Vec::new();
        while index < ops.len() && !matches!(ops[index], Op::Equal) {
            match ops[index] {
                Op::Delete(line) => deletes.push(line),
                Op::Insert(line) => inserts.push(line),
                Op::Equal => {}
            }
            index += 1;
        }

        let pairs = deletes.len().min(inserts.len());
        for k in 0..pairs {
            let (inline_left, inline_right) =
                token_diff(left_lines[deletes[k]].text, right_lines[inserts[k]].text);
            push_highlights(&mut left, &left_lines[deletes[k]], &inline_left);
            push_highlights(&mut right, &right_lines[inserts[k]], &inline_right);
            stats.changed += 1;
        }

        for &line in &deletes[pairs..] {
            push_highlights(&mut left, &left_lines[line], &whole_line(left_lines[line].text));
            stats.removed += 1;
        }

        for &line in &inserts[pairs..] {
            push_highlights(&mut right, &right_lines[line], &whole_line(right_lines[line].text));
            stats.added += 1;
        }
    }

    let identical = left.is_empty() && right.is_empty();

    DiffResult { left, right, stats, identical }
}

fn push_highlights(side: &mut Vec<DiffHighlight>, line: &Line, inline: &[InlineRange]) {
    side.push(DiffHighlight { from: line.start, to: line.end, line: true });

    for range in inline {
        if range.end > range.start {
            side.push(DiffHighlight {
                from: line.start + range.start,
                to: line.start + range.end,
                line: false,
            });
        }
    }
}

fn whole_line(line: &str) -> Vec<InlineRange> {
    if line.is_empty() { Vec::new() } else { vec![InlineRange { start: 0, end: utf16_len(line) }] }
}

fn split_lines(text: &str) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let mut chars = text.char_indices().peekable();

    let mut start_byte = 0;
    let mut start16 = 0;
    let mut pos16 = 0;

    while let Some((index, ch)) = chars.next() {
        pos16 += ch.len_utf16();

        if ch != '\n' && ch != '\r' {
            continue;
        }

        lines.push(Line {
            text: &text[start_byte..index],
            start: start16,
            end: pos16 - ch.len_utf16(),
        });

        // CRLF is one break, a lone CR is a break of its own.
        let mut break_bytes = ch.len_utf8();
        if ch == '\r' && chars.peek().is_some_and(|next| next.1 == '\n') {
            chars.next();
            break_bytes += 1;
            pos16 += 1;
        }

        start_byte = index + break_bytes;
        start16 = pos16;
    }

    lines.push(Line { text: &text[start_byte..], start: start16, end: pos16 });
    lines
}

fn lcs_ops(a: &[Line], b: &[Line]) -> Vec<Op> {
    let n = a.len();
    let m = b.len();
    let mut ops = Vec::new();

    if (n + 1) * (m + 1) > MAX_LCS_CELLS {
        let mut prefix = 0;
        while prefix < n && prefix < m && a[prefix].text == b[prefix].text {
            ops.push(Op::Equal);
            prefix += 1;
        }

        let mut suffix = 0;
        while suffix < n - prefix
            && suffix < m - prefix
            && a[n - 1 - suffix].text == b[m - 1 - suffix].text
        {
            suffix += 1;
        }

        for i in prefix..n - suffix {
            ops.push(Op::Delete(i));
        }
        for j in prefix..m - suffix {
            ops.push(Op::Insert(j));
        }
        for _ in 0..suffix {
            ops.push(Op::Equal);
        }

        return ops;
    }

    let width = m + 1;
    let mut dp = vec![0i32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * width + j] = if a[i].text == b[j].text {
                dp[(i + 1) * width + j + 1] + 1
            } else {
                dp[(i + 1) * width + j].max(dp[i * width + j + 1])
            };
        }
    }

    let mut i = 0;
    let mut j = 0;
    while i < n && j < m {
        if a[i].text == b[j].text {
            ops.push(Op::Equal);
            i += 1;
            j += 1;
        } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
            ops.push(Op::Delete(i));
            i += 1;
        } else {
            ops.push(Op::Insert(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Delete(i));
        i += 1;
    }
    while j < m {
        ops.push(Op::Insert(j));
        j += 1;
    }

    ops
}

/// Token diff of the two sides of a changed line, so only the words that really moved are
/// marked and not the whole line.
fn token_diff(left_line: &str, right_line: &str) -> (Vec<InlineRange>, Vec<InlineRange>) {
    // One tokenizer for the whole pair: mixed tokenizers make the two sides of a changed
    // line highlight differently, an asymmetry the UI cannot explain.
    let xml = looks_like_markup(left_line) || looks_like_markup(right_line);

    let left_chars: Vec<char> = left_line.chars().collect();
    let right_chars: Vec<char> = right_line.chars().collect();
    let left = tokenize(&left_chars, xml);
    let right = tokenize(&right_chars, xml);

    let n = left.len();
    let m = right.len();

    if n == 0 || m == 0 || (n + 1) * (m + 1) > MAX_TOKEN_CELLS {
        return (whole_line(left_line), whole_line(right_line));
    }

    let width = m + 1;
    let mut dp = vec![0i32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * width + j] = if left_chars[left[i].from..left[i].to]
                == right_chars[right[j].from..right[j].to]
            {
                dp[(i + 1) * width + j + 1] + 1
            } else {
                dp[(i + 1) * width + j].max(dp[i * width + j + 1])
            };
        }
    }

    let mut left_ranges = Vec::new();
    let mut right_ranges = Vec::new();
    let mut i = 0;
    let mut j = 0;
    while i < n && j < m {
        if left_chars[left[i].from..left[i].to] == right_chars[right[j].from..right[j].to] {
            i += 1;
            j += 1;
        } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
            left_ranges.push(InlineRange { start: left[i].start, end: left[i].end });
            i += 1;
        } else {
            right_ranges.push(InlineRange { start: right[j].start, end: right[j].end });
            j += 1;
        }
    }
    while i < n {
        left_ranges.push(InlineRange { start: left[i].start, end: left[i].end });
        i += 1;
    }
    while j < m {
        right_ranges.push(InlineRange { start: right[j].start, end: right[j].end });
        j += 1;
    }

    let left_merged = merge_ranges(left_ranges);
    let right_merged = merge_ranges(right_ranges);

    if left_merged.is_empty() && right_merged.is_empty() && left_line != right_line {
        return (whole_line(left_line), whole_line(right_line));
    }

    (left_merged, right_merged)
}

fn merge_ranges(mut ranges: Vec<InlineRange>) -> Vec<InlineRange> {
    ranges.sort_by_key(|range| range.start);

    let mut merged: Vec<InlineRange> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => {
                last.end = last.end.max(range.end);
            }
            _ => merged.push(range),
        }
    }

    merged
}

fn looks_like_markup(line: &str) -> bool {
    let mut opened = false;
    for ch in line.chars() {
        if ch == '<' {
            opened = true;
        } else if ch == '>' && opened {
            return true;
        }
    }
    false
}

/// `/<[^>]*>|[^<]+/` for markup, `/"(?:[^"\\]|\\.)*"|\s+|[{}[\],:]+|[^\s{}[\],"]+/` for JSON.
fn tokenize(chars: &[char], xml: bool) -> Vec<Token> {
    let mut offsets = Vec::with_capacity(chars.len() + 1);
    let mut offset = 0;
    for ch in chars {
        offsets.push(offset);
        offset += ch.len_utf16();
    }
    offsets.push(offset);

    let mut tokens = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        if xml {
            if ch == '<' {
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '>' {
                    j += 1;
                }

                if j < chars.len() {
                    tokens.push(token(i, j + 1, &offsets));
                    i = j + 1;
                } else {
                    // An unclosed tag matches nothing here, so the scan only steps over it.
                    i += 1;
                }
                continue;
            }

            let mut j = i;
            while j < chars.len() && chars[j] != '<' {
                j += 1;
            }
            tokens.push(token(i, j, &offsets));
            i = j;
            continue;
        }

        if ch == '"' {
            let mut j = i + 1;
            let mut closed = false;
            while j < chars.len() {
                if chars[j] == '\\' {
                    if j + 1 < chars.len() {
                        j += 2;
                    } else {
                        break;
                    }
                } else if chars[j] == '"' {
                    closed = true;
                    j += 1;
                    break;
                } else {
                    j += 1;
                }
            }

            if closed {
                tokens.push(token(i, j, &offsets));
                i = j;
                continue;
            }

            i += 1;
            continue;
        }

        let mut j = i;
        if ch.is_whitespace() {
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
        } else if is_json_punct(ch) {
            while j < chars.len() && is_json_punct(chars[j]) {
                j += 1;
            }
        } else {
            while j < chars.len()
                && !chars[j].is_whitespace()
                && !is_json_punct(chars[j])
                && chars[j] != '"'
            {
                j += 1;
            }
        }

        tokens.push(token(i, j, &offsets));
        i = j;
    }

    tokens
}

fn token(from: usize, to: usize, offsets: &[usize]) -> Token {
    Token { from, to, start: offsets[from], end: offsets[to] }
}

fn is_json_punct(ch: char) -> bool {
    matches!(ch, '{' | '}' | '[' | ']' | ',' | ':')
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(|ch| ch.len_utf16()).sum()
}
