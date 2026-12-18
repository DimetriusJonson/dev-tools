//! Line-oriented syntax highlighting for the languages the app uses: `xml`/`html` (one
//! lexer — HTML is XML-ish enough) and `json`. Unknown languages get no tokens at all.
//!
//! The state carried between lines is whatever opens and does not close on one: an open
//! `<!--` comment block, a `<![CDATA[` section, or a `<?`/`<!` processing instruction /
//! doctype. JSON strings may not span lines.

/// A highlighted span of one line: `[from, to)` in bytes of that line plus a CSS class.
pub struct Token {
    pub from: usize,
    pub to: usize,
    pub class: &'static str,
}

pub const CLS_TAG: &str = "tok-tag";
pub const CLS_ATTR: &str = "tok-attr";
pub const CLS_STRING: &str = "tok-string";
pub const CLS_NUMBER: &str = "tok-number";
pub const CLS_KEYWORD: &str = "tok-keyword";
pub const CLS_COMMENT: &str = "tok-comment";

/// Incremental lexer: one instance per document, `lex_line` per overlay line.
#[derive(Default, Clone)]
pub struct Lexer {
    xml_in_comment: bool,
    xml_in_cdata: bool,
    xml_in_pi: bool,
}

impl Lexer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tokens of `line` for `lang`; empty vec when the language is unknown. Offsets are
    /// byte offsets into `line`.
    pub fn lex_line(&mut self, lang: &str, line: &str) -> Vec<Token> {
        match lang {
            "xml" | "html" => self.lex_xml_line(line),
            "json" => lex_json_line(line),
            _ => Vec::new(),
        }
    }
}

// --------------------------------------------------------------------------- xml / html

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.')
}

impl Lexer {
    fn lex_xml_line(&mut self, line: &str) -> Vec<Token> {
        let bytes = line.as_bytes();
        let mut tokens = Vec::new();
        let mut i = 0usize;

        while i < bytes.len() {
            // Inside a `<!--` block opened on an earlier line.
            if self.xml_in_comment {
                match line[i..].find("-->") {
                    Some(rel) => {
                        let to = i + rel + 3;
                        tokens.push(Token { from: i, to, class: CLS_COMMENT });
                        self.xml_in_comment = false;
                        i = to;
                    }
                    None => {
                        tokens.push(Token { from: i, to: bytes.len(), class: CLS_COMMENT });
                        break;
                    }
                }
                continue;
            }

            // A `<![CDATA[` section opened on an earlier line resumes here: everything
            // up to its `]]>` is content, not markup.
            if self.xml_in_cdata {
                match line[i..].find("]]>") {
                    Some(rel) => {
                        let to = i + rel + 3;
                        tokens.push(Token { from: i, to, class: CLS_STRING });
                        self.xml_in_cdata = false;
                        i = to;
                    }
                    None => {
                        tokens.push(Token { from: i, to: bytes.len(), class: CLS_STRING });
                        break;
                    }
                }
                continue;
            }

            // A processing instruction / doctype opened on an earlier line resumes
            // here: it runs to its `>`, whatever sits in between.
            if self.xml_in_pi {
                match line[i..].find('>') {
                    Some(rel) => {
                        let to = i + rel + 1;
                        tokens.push(Token { from: i, to, class: CLS_COMMENT });
                        self.xml_in_pi = false;
                        i = to;
                    }
                    None => {
                        tokens.push(Token { from: i, to: bytes.len(), class: CLS_COMMENT });
                        break;
                    }
                }
                continue;
            }

            let rest = &line[i..];
            if rest.starts_with("<!--") {
                match rest[4..].find("-->") {
                    Some(rel) => {
                        let to = i + 4 + rel + 3;
                        tokens.push(Token { from: i, to, class: CLS_COMMENT });
                        i = to;
                    }
                    None => {
                        tokens.push(Token { from: i, to: bytes.len(), class: CLS_COMMENT });
                        self.xml_in_comment = true;
                        break;
                    }
                }
            } else if rest.starts_with("<![CDATA[") {
                match rest[9..].find("]]>") {
                    Some(rel) => {
                        let to = i + 9 + rel + 3;
                        tokens.push(Token { from: i, to, class: CLS_STRING });
                        i = to;
                    }
                    None => {
                        tokens.push(Token { from: i, to: bytes.len(), class: CLS_STRING });
                        self.xml_in_cdata = true;
                        break;
                    }
                }
            } else if rest.starts_with("<?") || rest.starts_with("<!") {
                // Processing instruction / doctype: up to the next `>`, which may land
                // on a later line.
                match rest.find('>') {
                    Some(rel) => {
                        let to = i + rel + 1;
                        tokens.push(Token { from: i, to, class: CLS_COMMENT });
                        i = to;
                    }
                    None => {
                        tokens.push(Token { from: i, to: bytes.len(), class: CLS_COMMENT });
                        self.xml_in_pi = true;
                        break;
                    }
                }
            } else if rest.starts_with('<')
                && rest.len() > 1
                && (is_name_byte(rest.as_bytes()[1]) || rest.as_bytes()[1] == b'/')
            {
                i = self.lex_xml_tag(line, i, &mut tokens);
            } else {
                // Text node: skip to the next `<`. A `<` that opens no tag (the `<` of a
                // `<=` in minified script, say) is text too and must be passed over, or
                // the scan would stall on it forever.
                match rest.find('<') {
                    Some(rel) if rel > 0 => i += rel,
                    Some(_) => i += 1,
                    None => break,
                }
            }
        }

        tokens
    }

    /// Scans the tag starting at `<` (byte offset `start`) and emits its tokens; returns
    /// the byte offset just past the closing `>` (or the end of the line).
    fn lex_xml_tag(&self, line: &str, start: usize, tokens: &mut Vec<Token>) -> usize {
        let bytes = line.as_bytes();
        let len = bytes.len();
        let mut j = start + 1;

        // Closing tags keep their `/` inside the tag token.
        let name_from = j;
        if j < len && bytes[j] == b'/' {
            j += 1;
        }
        let name_start = j;
        while j < len && is_name_byte(bytes[j]) {
            j += 1;
        }
        if j > name_start {
            tokens.push(Token { from: name_from, to: j, class: CLS_TAG });
        }

        while j < len {
            match bytes[j] {
                b'>' => {
                    j += 1;
                    break;
                }
                b'"' | b'\'' => {
                    let quote = bytes[j];
                    let value_start = j;
                    j += 1;
                    while j < len && bytes[j] != quote {
                        j += 1;
                    }
                    if j < len {
                        j += 1;
                    }
                    tokens.push(Token { from: value_start, to: j, class: CLS_STRING });
                }
                b if is_name_byte(b) => {
                    let name_from = j;
                    while j < len && is_name_byte(bytes[j]) {
                        j += 1;
                    }
                    tokens.push(Token { from: name_from, to: j, class: CLS_ATTR });
                }
                _ => j += 1,
            }
        }

        j
    }
}

// --------------------------------------------------------------------------- json

fn lex_json_line(line: &str) -> Vec<Token> {
    let bytes = line.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let mut j = i + 1;
                while j < bytes.len() {
                    match bytes[j] {
                        b'\\' if j + 1 < bytes.len() => j += 2,
                        b'"' => {
                            j += 1;
                            break;
                        }
                        _ => j += 1,
                    }
                }
                // A string followed (ignoring spaces) by `:` is a key.
                let rest = line[j..].trim_start();
                let class = if rest.starts_with(':') { CLS_KEYWORD } else { CLS_STRING };
                tokens.push(Token { from: i, to: j.min(bytes.len()), class });
                i = j;
            }
            b'-' | b'0'..=b'9' => {
                let mut j = i + 1;
                while j < bytes.len()
                    && matches!(bytes[j], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    j += 1;
                }
                tokens.push(Token { from: i, to: j, class: CLS_NUMBER });
                i = j;
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let mut j = i + 1;
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'$'))
                {
                    j += 1;
                }
                if matches!(&line[i..j], "true" | "false" | "null") {
                    tokens.push(Token { from: i, to: j, class: CLS_KEYWORD });
                }
                i = j;
            }
            _ => i += 1,
        }
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_language_has_no_tokens() {
        let mut lexer = Lexer::new();
        assert!(lexer.lex_line("rust", "fn main() {}").is_empty());
        assert!(lexer.lex_line("text", "<not> <a tag>").is_empty());
    }

    #[test]
    fn a_lone_less_than_makes_no_stall() {
        // The `<` of `a <= b` in minified script opens no tag; the text skip must step
        // over it instead of re-finding the same offset forever.
        let mut lexer = Lexer::new();
        let tokens = lexer.lex_line("xml", "if(a<=b){x=1}");
        assert!(tokens.iter().all(|t| t.from < t.to));
        let tokens = lexer.lex_line("xml", "a < b");
        assert!(tokens.iter().all(|t| t.from < t.to));
    }

    #[test]
    fn xml_tags_attrs_and_text() {
        let mut lexer = Lexer::new();
        let line = r#"<book id="7"><title>x</title></book>"#;
        let tokens = lexer.lex_line("xml", line);
        let slice = |t: &Token| &line[t.from..t.to];

        assert!(tokens.iter().any(|t| t.class == CLS_TAG && slice(t) == "book"));
        assert!(tokens.iter().any(|t| t.class == CLS_ATTR && slice(t) == "id"));
        assert!(tokens.iter().any(|t| t.class == CLS_STRING && slice(t) == "\"7\""));
        assert!(tokens.iter().any(|t| t.class == CLS_TAG && slice(t) == "title"));
        assert!(tokens.iter().any(|t| t.class == CLS_TAG && slice(t) == "/title"));
        // Plain text between tags gets no tokens.
        assert!(!tokens.iter().any(|t| slice(t).contains('x') && t.class != CLS_TAG));
    }

    #[test]
    fn comment_spanning_lines_keeps_state() {
        let mut lexer = Lexer::new();
        let l1 = lexer.lex_line("xml", "a <!-- start");
        assert!(l1.iter().any(|t| t.class == CLS_COMMENT && t.from == 2));
        let l2 = lexer.lex_line("xml", "still <!-- inner --> end");
        // The open block is a comment to its closing `-->`; the new `<!--` opens one again.
        assert!(l2.iter().any(|t| t.class == CLS_COMMENT && t.from == 0));
        assert!(!l2.iter().any(|t| t.from >= "still ".len() && t.class != CLS_COMMENT));
    }

    #[test]
    fn cdata_and_doctype() {
        let mut lexer = Lexer::new();
        let line = r#"<!DOCTYPE html><a><![CDATA[x]]></a>"#;
        let tokens = lexer.lex_line("html", line);
        assert!(tokens.iter().any(|t| t.class == CLS_COMMENT));
        assert!(tokens.iter().any(|t| t.class == CLS_STRING));
    }

    #[test]
    fn cdata_spanning_lines_is_content_not_markup() {
        let mut lexer = Lexer::new();
        lexer.lex_line("xml", "<root>");
        let l1 = lexer.lex_line("xml", "<![CDATA[");
        assert!(!l1.is_empty() && l1.iter().all(|t| t.class == CLS_STRING));
        // The line below is CDATA content: its `<fake>` must not tokenize as a tag.
        let l2 = lexer.lex_line("xml", "<fake> still content");
        assert!(l2.iter().all(|t| t.class == CLS_STRING));
        // The closing `]]>` ends the section; markup after it is markup again.
        let l3 = lexer.lex_line("xml", "]]> <a>");
        assert!(l3.iter().any(|t| t.class == CLS_STRING && t.from == 0 && t.to == 3));
        assert!(l3.iter().any(|t| t.class == CLS_TAG));
    }

    #[test]
    fn processing_instruction_and_doctype_may_span_lines() {
        let mut lexer = Lexer::new();
        lexer.lex_line("xml", "<root>");
        lexer.lex_line("xml", "<?pi version=");
        // The PI runs to its `>` on this line; the tag after it is markup again.
        let l2 = lexer.lex_line("xml", "\"1.0\"?> <a>");
        assert!(l2.iter().any(|t| t.class == CLS_COMMENT && t.from == 0));
        assert!(l2.iter().any(|t| t.class == CLS_TAG));

        let mut lexer = Lexer::new();
        lexer.lex_line("html", "<!DOCTYPE html");
        // The doctype's internal subset runs past the line's end.
        let l2 = lexer.lex_line("html", "  PUBLIC \"x\">");
        assert!(l2.iter().all(|t| t.class == CLS_COMMENT));
        let l3 = lexer.lex_line("html", "<a>");
        assert!(l3.iter().any(|t| t.class == CLS_TAG));
    }

    #[test]
    fn json_keys_values_numbers_and_literals() {
        let mut lexer = Lexer::new();
        let line = r#"{"a": 1.5, "s": "x\"q", "b": true, "n": null}"#;
        let tokens = lexer.lex_line("json", line);
        let slice = |t: &Token| &line[t.from..t.to];

        assert!(tokens.iter().any(|t| t.class == CLS_KEYWORD && slice(t) == "\"a\""));
        assert!(tokens.iter().any(|t| t.class == CLS_NUMBER && slice(t) == "1.5"));
        assert!(tokens.iter().any(|t| t.class == CLS_STRING && slice(t) == "\"x\\\"q\""));
        assert!(tokens.iter().any(|t| t.class == CLS_KEYWORD && slice(t) == "true"));
        assert!(tokens.iter().any(|t| t.class == CLS_KEYWORD && slice(t) == "null"));
    }
}
