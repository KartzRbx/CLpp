//! Tokenizer for the stage-0 interpreter.
//!
//! Mirrors `src/lexer/lexer.clp`: `<<` line comments, `<<[ ... ]>>` block
//! comments, quoted strings with escapes, decimal/hex/binary/float numbers
//! with `_` separators, and the CL++ symbol table (longest match first).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tk {
    Ident,
    Int,
    Float,
    Str,
    /// `` `text ${expr}` ``: the raw text between the backticks.
    Template,
    Sym,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: Tk,
    /// Decoded text (string literals without quotes and escapes).
    pub text: String,
    pub line: usize,
    pub column: usize,
    /// Character offsets of the original lexeme in the source (end exclusive).
    pub start: usize,
    pub end: usize,
}

/// A `<<`, `<<[ ]>>` or `<<{ }>>` comment, kept for the formatter.
#[derive(Debug, Clone)]
pub struct Comment {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub end_line: usize,
}

const SYMBOLS: &[&str] = &[
    "...", "::", ".:", "..", "=>", "->", "~>", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=",
    "%=", "++", "--", "+", "-", "*", "/", "%", "=", "<", ">", "!", "&", "|", "^", "~", "?", ".",
    ":", "@", "(", ")", "[", "]", "{", "}", ",", ";",
];

/// Types a number literal can carry: `255u8` means `(u8 255)`.
pub const NUMBER_SUFFIXES: &[&str] = &["i16", "i32", "i64", "u16", "u32", "u64", "f16", "f32", "f64", "i8", "u8"];

/// `255u8` -> ("255", Some("u8")); `0xFF` -> ("0xFF", None).
pub fn split_suffix(text: &str) -> (&str, Option<&'static str>) {
    for s in NUMBER_SUFFIXES {
        if let Some(number) = text.strip_suffix(s) {
            let hex = number.starts_with("0x") || number.starts_with("0X");
            if !number.is_empty() && !(hex && s.starts_with('f')) && number.chars().last().map(|c| c.is_ascii_hexdigit() || c == '_').unwrap_or(false) {
                return (number, Some(s));
            }
        }
    }
    (text, None)
}

pub fn lex(source: &str, file: &str) -> Result<Vec<Token>, String> {
    lex_full(source, file).map(|(tokens, _)| tokens)
}

pub fn lex_full(source: &str, file: &str) -> Result<(Vec<Token>, Vec<Comment>), String> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut comments = Vec::new();
    let mut pos = 0usize;
    let mut line = 1usize;
    let mut column = 1usize;

    macro_rules! err {
        ($l:expr, $c:expr, $($arg:tt)*) => {
            return Err(format!("{}:{}:{}: {}", file, $l, $c, format!($($arg)*)))
        };
    }

    let starts = |pos: usize, text: &str| -> bool {
        let mut i = pos;
        for ch in text.chars() {
            if i >= chars.len() || chars[i] != ch {
                return false;
            }
            i += 1;
        }
        true
    };

    while pos < chars.len() {
        let ch = chars[pos];
        // Trivia.
        if ch == '\n' {
            pos += 1;
            line += 1;
            column = 1;
            continue;
        }
        if ch == '\r' {
            pos += 1;
            if pos >= chars.len() || chars[pos] != '\n' {
                line += 1;
                column = 1;
            }
            continue;
        }
        if ch == ' ' || ch == '\t' || ch == '\u{feff}' {
            pos += 1;
            column += 1;
            continue;
        }
        if starts(pos, "<<{") {
            // Doc comments only matter to the self-hosted parser and tooling.
            let (start_line, start_column) = (line, column);
            let comment_start = pos;
            pos += 3;
            column += 3;
            let mut quoted = false;
            loop {
                if pos >= chars.len() {
                    err!(start_line, start_column, "unterminated doc comment");
                }
                // `!desc = "use }>> to close"`: quoted values may hold anything.
                if chars[pos] == '"' && (pos == 0 || chars[pos - 1] != '\\') {
                    quoted = !quoted;
                }
                if chars[pos] == '\n' {
                    quoted = false;
                }
                if !quoted && starts(pos, "}>>") {
                    // Every line is a `!tag` (or the rest of a quoted value).
                    // Anything else usually means a missing `}>>` above, and
                    // the code that follows would silently become a comment.
                    let body: String = chars[comment_start + 3..pos].iter().collect();
                    let mut in_quote = false;
                    for (i, text) in body.split('\n').enumerate() {
                        let t = text.trim();
                        if !t.is_empty() && !in_quote && !t.starts_with('!') {
                            let indent = text.chars().count() - text.trim_start().chars().count();
                            let col = indent + if i == 0 { start_column + 3 } else { 1 };
                            err!(
                                start_line + i,
                                col,
                                "doc comment line is not a tag: '{}' (a doc comment holds only '!tag value' lines; is the '}}>>' that closes the doc comment on line {} missing?)",
                                t.chars().take(40).collect::<String>(),
                                start_line
                            );
                        }
                        if t.matches('"').count() % 2 == 1 {
                            in_quote = !in_quote;
                        }
                    }
                    pos += 3;
                    column += 3;
                    comments.push(Comment { start: comment_start, end: pos, line: start_line, end_line: line });
                    break;
                }
                if chars[pos] == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                pos += 1;
            }
            continue;
        }
        if starts(pos, "<<[") {
            let (start_line, start_column) = (line, column);
            let comment_start = pos;
            pos += 3;
            column += 3;
            loop {
                if pos >= chars.len() {
                    err!(start_line, start_column, "unterminated block comment");
                }
                if starts(pos, "]>>") {
                    pos += 3;
                    column += 3;
                    comments.push(Comment { start: comment_start, end: pos, line: start_line, end_line: line });
                    break;
                }
                if chars[pos] == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                pos += 1;
            }
            continue;
        }
        if starts(pos, "<<") {
            let comment_start = pos;
            while pos < chars.len() && chars[pos] != '\n' && chars[pos] != '\r' {
                pos += 1;
                column += 1;
            }
            comments.push(Comment { start: comment_start, end: pos, line, end_line: line });
            continue;
        }

        let start = pos;
        let (start_line, start_column) = (line, column);

        if ch.is_ascii_alphabetic() || ch == '_' {
            while pos < chars.len() && (chars[pos].is_ascii_alphanumeric() || chars[pos] == '_') {
                pos += 1;
            }
            column += pos - start;
            tokens.push(Token {
                kind: Tk::Ident,
                text: chars[start..pos].iter().collect(),
                line: start_line,
                column: start_column,
                start,
                end: pos,
            });
            continue;
        }

        if ch.is_ascii_digit() {
            let mut kind = Tk::Int;
            let radix_prefix = ch == '0'
                && pos + 1 < chars.len()
                && matches!(chars[pos + 1], 'x' | 'X' | 'b' | 'B');
            if radix_prefix {
                let hex = matches!(chars[pos + 1], 'x' | 'X');
                pos += 2;
                while pos < chars.len()
                    && (chars[pos] == '_'
                        || (hex && chars[pos].is_ascii_hexdigit())
                        || (!hex && (chars[pos] == '0' || chars[pos] == '1')))
                {
                    pos += 1;
                }
            } else {
                while pos < chars.len() && (chars[pos].is_ascii_digit() || chars[pos] == '_') {
                    pos += 1;
                }
                if pos + 1 < chars.len() && chars[pos] == '.' && chars[pos + 1].is_ascii_digit() {
                    kind = Tk::Float;
                    pos += 1;
                    while pos < chars.len() && (chars[pos].is_ascii_digit() || chars[pos] == '_') {
                        pos += 1;
                    }
                }
                if pos < chars.len() && (chars[pos] == 'e' || chars[pos] == 'E') {
                    kind = Tk::Float;
                    pos += 1;
                    if pos < chars.len() && (chars[pos] == '+' || chars[pos] == '-') {
                        pos += 1;
                    }
                    while pos < chars.len() && chars[pos].is_ascii_digit() {
                        pos += 1;
                    }
                }
            }
            // `255u8`, `-5i32`, `0.5f32`: the type written on the literal.
            // A hex literal takes only i/u (f is a hex digit).
            let rest: String = chars[pos..chars.len().min(pos + 4)].iter().collect();
            if let Some(suffix) = NUMBER_SUFFIXES.iter().find(|s| {
                rest.starts_with(**s)
                    && !(radix_prefix && s.starts_with('f'))
                    && !chars.get(pos + s.len()).map(|c| c.is_ascii_alphanumeric() || *c == '_').unwrap_or(false)
            }) {
                pos += suffix.len();
            } else if pos < chars.len() && (chars[pos].is_ascii_alphanumeric() || chars[pos] == '_') {
                err!(
                    line,
                    column + (pos - start),
                    "invalid character after numeric literal (a type suffix is one of {})",
                    NUMBER_SUFFIXES.join(", ")
                );
            }
            column += pos - start;
            tokens.push(Token {
                kind,
                text: chars[start..pos].iter().collect(),
                line: start_line,
                column: start_column,
                start,
                end: pos,
            });
            continue;
        }

        if ch == '"' || ch == '\'' {
            let quote = ch;
            pos += 1;
            let mut value = String::new();
            loop {
                if pos >= chars.len() {
                    err!(start_line, start_column, "unterminated string");
                }
                let c = chars[pos];
                if c == quote {
                    pos += 1;
                    break;
                }
                if c == '\n' || c == '\r' {
                    err!(start_line, start_column, "newline in quoted string");
                }
                if c == '\\' {
                    pos += 1;
                    if pos >= chars.len() {
                        err!(start_line, start_column, "unterminated escape sequence");
                    }
                    match chars[pos] {
                        'n' => value.push('\n'),
                        't' => value.push('\t'),
                        'r' => value.push('\r'),
                        '0' => value.push('\0'),
                        '\\' => value.push('\\'),
                        '"' => value.push('"'),
                        '\'' => value.push('\''),
                        other => err!(line, column + (pos - start), "invalid escape sequence '\\{}'", other),
                    }
                    pos += 1;
                    continue;
                }
                value.push(c);
                pos += 1;
            }
            column += pos - start;
            tokens.push(Token { kind: Tk::Str, text: value, line: start_line, column: start_column, start, end: pos });
            continue;
        }

        if ch == '`' {
            // Raw content up to the closing backtick; `${...}` may nest braces,
            // strings and other templates. The parser splits it.
            let (start_line, start_column) = (line, column);
            pos += 1;
            column += 1;
            let content_start = pos;
            let mut depth = 0usize;
            loop {
                if pos >= chars.len() {
                    err!(start_line, start_column, "unterminated template string");
                }
                let c = chars[pos];
                if c == '\\' && pos + 1 < chars.len() {
                    pos += 2;
                    column += 2;
                    continue;
                }
                if depth == 0 && c == '`' {
                    break;
                }
                if c == '$' && pos + 1 < chars.len() && chars[pos + 1] == '{' {
                    depth += 1;
                    pos += 2;
                    column += 2;
                    continue;
                }
                if depth > 0 && c == '{' {
                    depth += 1;
                } else if depth > 0 && c == '}' {
                    depth -= 1;
                }
                if c == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                pos += 1;
            }
            let content: String = chars[content_start..pos].iter().collect();
            pos += 1;
            column += 1;
            tokens.push(Token { kind: Tk::Template, text: content, line: start_line, column: start_column, start, end: pos });
            continue;
        }

        // Habits from other languages: say what CL++ writes instead.
        for (written, instead) in [
            ("//", "comments start with '<<' in CL++: << a comment  (or <<[ ... ]>> for several lines)"),
            ("/*", "comments start with '<<' in CL++: <<[ several lines ]>>"),
            ("===", "CL++ compares with '==' (there is no '===')"),
            ("!==", "CL++ compares with '!=' (there is no '!==')"),
            ("&&", "CL++ writes 'and': if (a and b)"),
            ("||", "CL++ writes 'or': if (a or b)"),
            ("**", "CL++ has no '**': use Math.pow(base, exponent) from link @clpp.math as Math"),
            ("#", "comments start with '<<' in CL++: << a comment"),
        ] {
            if starts(pos, written) {
                err!(line, column, "'{}' is not CL++ syntax: {}", written, instead);
            }
        }

        let mut matched = None;
        for symbol in SYMBOLS {
            if starts(pos, symbol) {
                matched = Some(*symbol);
                break;
            }
        }
        match matched {
            Some(symbol) => {
                let width = symbol.chars().count();
                pos += width;
                column += width;
                tokens.push(Token {
                    kind: Tk::Sym,
                    text: symbol.to_string(),
                    line: start_line,
                    column: start_column,
                    start,
                    end: pos,
                });
            }
            None => err!(line, column, "unexpected character '{}'", ch),
        }
    }

    tokens.push(Token { kind: Tk::Eof, text: String::new(), line, column, start: pos, end: pos });
    Ok((tokens, comments))
}
