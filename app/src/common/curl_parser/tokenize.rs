//! Shell tokenizer ported from the Svelte reference (`utils/curl/tokenize.ts`).

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quote {
    None,
    Single,
    Double,
    Ansi,
}

/// Bash ANSI-C escape (`$'…'`) decoded into the text it stands for, together with the
/// index of the first character after it.
fn decode_ansi_c_escape(input: &[char], start: usize) -> (String, usize) {
    let character = input[start];
    if character == '\n' || character == '\r' {
        return (String::new(), start + 1);
    }

    let hex_length = match character {
        'x' => 2,
        'u' => 4,
        'U' => 8,
        _ => 0,
    };
    if hex_length > 0 {
        // Bash takes one to N hex digits, so `\u41` and `\x4A` name a character, and no
        // digits at all leaves the escape literal.
        let mut digits = String::new();
        let mut index = start + 1;
        while index < input.len() && digits.len() < hex_length && input[index].is_ascii_hexdigit() {
            digits.push(input[index]);
            index += 1;
        }
        if !digits.is_empty()
            && let Ok(code) = u32::from_str_radix(&digits, 16)
            && code <= 0x10_ffff
            // A lone surrogate names no character.
            && !(0xd800..=0xdfff).contains(&code)
            && let Some(decoded) = char::from_u32(code)
        {
            return (decoded.to_string(), index);
        }
        return (format!("\\{}", character), start + 1);
    }

    if ('0'..='7').contains(&character) {
        let mut digits = String::new();
        let mut index = start;
        while index < input.len() && digits.len() < 3 && ('0'..='7').contains(&input[index]) {
            digits.push(input[index]);
            index += 1;
        }
        let code = u32::from_str_radix(&digits, 8).unwrap_or_default();
        // Bash drops a NUL byte instead of putting it in the argument.
        let text = if code == 0 {
            String::new()
        } else {
            char::from_u32(code).map(String::from).unwrap_or_default()
        };
        return (text, index);
    }

    let text = match character {
        'n' => "\n",
        'r' => "\r",
        't' => "\t",
        'a' => "\u{7}",
        'b' => "\u{8}",
        'f' => "\u{c}",
        'v' => "\u{b}",
        'e' => "\u{1b}",
        '\\' => "\\",
        '\'' => "'",
        '"' => "\"",
        '?' => "?",
        '$' => "$",
        // An escape Bash does not know keeps its backslash.
        other => return (format!("\\{}", other), start + 1),
    };
    (text.to_owned(), start + 1)
}

/// Splits a command into arguments the way a POSIX shell, bash ANSI-C quoting or the
/// cmd.exe export of a browser would.
pub fn tokenize_curl(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    // A quoted argument is a token even when it is empty, so `-H ''` does not shift
    // the following argument into its place.
    let mut started = false;
    let mut quote = Quote::None;
    let mut index = 0;

    while index < chars.len() {
        let character = chars[index];

        match quote {
            Quote::Single => {
                if character == '\'' {
                    quote = Quote::None;
                } else {
                    current.push(character);
                }
            }
            Quote::Ansi => {
                if character == '\'' {
                    quote = Quote::None;
                } else if character == '\\' && index + 1 < chars.len() {
                    let (text, next) = decode_ansi_c_escape(&chars, index + 1);
                    current.push_str(&text);
                    index = next;
                    continue;
                } else {
                    current.push(character);
                }
            }
            Quote::Double => {
                if character == '"' {
                    quote = Quote::None;
                } else if character == '\\'
                    && index + 1 < chars.len()
                    // POSIX double quotes keep the backslash except in front of these.
                    && matches!(chars[index + 1], '$' | '`' | '"' | '\\' | '\n' | '\r')
                {
                    index += 1;
                    let next = chars[index];
                    // `\<newline>` inside quotes is a line continuation, not a character.
                    if next != '\n' && next != '\r' {
                        current.push(next);
                    }
                } else {
                    current.push(character);
                }
            }
            Quote::None => {
                if character == '\'' {
                    quote = Quote::Single;
                    started = true;
                } else if character == '"' {
                    quote = Quote::Double;
                    started = true;
                } else if character == '$'
                    && index + 1 < chars.len()
                    && (chars[index + 1] == '\'' || chars[index + 1] == '"')
                {
                    // `$'…'` is bash ANSI-C quoting; `$"…"` is locale quoting and escapes
                    // like a double-quoted Windows argument.
                    quote = if chars[index + 1] == '\'' { Quote::Ansi } else { Quote::Double };
                    started = true;
                    index += 1;
                } else if character == '\\' && index + 1 < chars.len() {
                    index += 1;
                    current.push(chars[index]);
                    started = true;
                } else if character.is_whitespace() || character == '\u{feff}' {
                    if started {
                        tokens.push(std::mem::take(&mut current));
                        started = false;
                    }
                } else {
                    current.push(character);
                    started = true;
                }
            }
        }

        index += 1;
    }

    if started {
        tokens.push(current);
    }
    tokens
}
