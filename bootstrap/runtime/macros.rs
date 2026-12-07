//! Macros: `macro swap(name a, name b) { ... }` and `swap!(x, y)`.
//!
//! A pass over the tokens, before the parser: declarations are taken out and
//! every call is replaced by the macro's body with the arguments put in, so
//! the parser, both checkers and both runtimes only see ordinary code.
//! Mirrors `src/parser/macros.clp`.
//!
//! - Parameter kinds: `expr` (put in between parentheses), `name` (one
//!   identifier), `type`, `block` (`{ ... }`, may follow the `)` of the call).
//! - `macro twice(expr x) => x * 2` is an expression macro: its expansion is
//!   wrapped in parentheses.
//! - Hygiene: a variable the body declares gets a new name in each expansion
//!   (`tmp` -> `tmp__1`), so it never meets a name of the caller.
//! - Expanded tokens take the position of the call, so errors point at it.

use crate::lex::{Tk, Token};
use std::collections::{HashMap, HashSet};

pub const PARAM_KINDS: &[&str] = &["expr", "name", "type", "block"];

/// Calls inside expansions go at most this deep (a macro that calls itself).
pub const MAX_DEPTH: usize = 64;

/// Words that cannot come right before a declared name (`return x`, `not x`).
const NOT_TYPES: &[&str] = &[
    "and", "as", "break", "catch", "class", "comptime", "const", "continue", "def", "defer", "do", "else", "enum", "export", "extern",
    "false", "for", "guard", "if", "in", "link", "macro", "match", "not", "null", "or", "post", "private", "public", "report", "return",
    "shl", "shr", "template", "true", "try", "typename", "typeof", "warn", "while",
];

/// Words that are not names, even where a name may stand (`name` arguments).
const NOT_NAMES: &[&str] = &["number", "string", "bool", "float", "void", "auto", "func"];

#[derive(Clone)]
struct Macro {
    params: Vec<(String, String)>,
    body: Vec<Token>,
    expression: bool,
    /// Names the body declares: renamed in each expansion.
    locals: HashSet<String>,
    /// Where the body starts a new statement on a new line: the expansion is
    /// on the line of the call, so a `;` goes there instead.
    breaks: Vec<bool>,
}

/// Before which body tokens a `;` goes (see `Macro::breaks`): a new line, not
/// inside ( ) or [ ], after a token that can end a statement and before one
/// that does not continue it.
fn statement_breaks(body: &[Token]) -> Vec<bool> {
    let mut out = vec![false; body.len()];
    let mut depth = 0i32;
    for j in 0..body.len() {
        let t = &body[j];
        if j > 0 && depth == 0 && t.line != body[j - 1].line {
            let p = &body[j - 1];
            let ends = matches!(p.kind, Tk::Ident | Tk::Int | Tk::Float | Tk::Str | Tk::Template) || is_sym(p, ")") || is_sym(p, "]") || is_sym(p, "++") || is_sym(p, "--");
            let continues = t.kind == Tk::Sym && !matches!(t.text.as_str(), "(" | "@" | "[" | "{" | "-" | "!") || is_word(t, "else") || is_word(t, "catch") || is_word(t, "and") || is_word(t, "or");
            out[j] = ends && !continues;
        }
        if is_sym(t, "(") || is_sym(t, "[") {
            depth += 1;
        } else if is_sym(t, ")") || is_sym(t, "]") {
            depth -= 1;
        }
    }
    out
}

fn is_sym(t: &Token, s: &str) -> bool {
    t.kind == Tk::Sym && t.text == s
}

fn is_word(t: &Token, s: &str) -> bool {
    t.kind == Tk::Ident && t.text == s
}

fn opens(t: &Token) -> bool {
    t.kind == Tk::Sym && matches!(t.text.as_str(), "(" | "[" | "{")
}

fn closes(t: &Token) -> bool {
    t.kind == Tk::Sym && matches!(t.text.as_str(), ")" | "]" | "}")
}

/// Index of the bracket closing the one at `open`, if any.
fn matching(toks: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, t) in toks.iter().enumerate().skip(open) {
        if opens(t) {
            depth += 1;
        } else if closes(t) {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn at(file: &str, t: &Token, message: &str) -> String {
    format!("{}:{}:{}: {}", file, t.line, t.column, message)
}

/// Is `toks[j]` a name the code declares (`number x = ...`, `auto x in`,
/// `func(number x)`, `catch (x)`)?
fn declares(toks: &[Token], j: usize) -> bool {
    let t = &toks[j];
    if t.kind != Tk::Ident || NOT_TYPES.contains(&t.text.as_str()) || j == 0 {
        return false;
    }
    let p = &toks[j - 1];
    if p.line != t.line {
        return false;
    }
    if is_sym(p, "(") && j >= 2 && is_word(&toks[j - 2], "catch") {
        return true;
    }
    let typed = if p.kind == Tk::Ident {
        !NOT_TYPES.contains(&p.text.as_str())
    } else if is_sym(p, ">") {
        // `array<number> x`: the `>` closes a type's `<`.
        let mut depth = 0i32;
        let mut k = j - 1;
        loop {
            let q = &toks[k];
            if is_sym(q, ">") {
                depth += 1;
            } else if is_sym(q, "<") {
                depth -= 1;
                if depth == 0 {
                    break k > 0 && toks[k - 1].kind == Tk::Ident;
                }
            } else if !(q.kind == Tk::Ident || is_sym(q, ",")) {
                break false;
            }
            if k == 0 {
                break false;
            }
            k -= 1;
        }
    } else {
        false
    };
    if !typed {
        return false;
    }
    match toks.get(j + 1) {
        None => true,
        Some(n) => n.line != t.line || is_word(n, "in") || (n.kind == Tk::Sym && matches!(n.text.as_str(), "=" | "," | ")" | ";")),
    }
}

/// Takes the declarations out of `tokens` and expands every call. Returns the
/// new tokens and the errors ("file:line:col: message").
pub fn expand(tokens: Vec<Token>, file: &str) -> (Vec<Token>, Vec<String>) {
    // Fast path: no macro anywhere.
    if !tokens.iter().any(|t| is_word(t, "macro")) && !tokens.windows(2).any(|w| w[0].kind == Tk::Ident && is_sym(&w[1], "!")) {
        return (tokens, Vec::new());
    }
    let mut errors = Vec::new();
    let mut macros: HashMap<String, Macro> = HashMap::new();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        let starts_line = i == 0 || tokens[i - 1].line != t.line;
        let exported = is_word(t, "export") && tokens.get(i + 1).map(|n| is_word(n, "macro")).unwrap_or(false);
        if starts_line && (is_word(t, "macro") || exported) && tokens.get(i + 1 + exported as usize).map(|n| n.kind == Tk::Ident).unwrap_or(false) {
            let (end, result) = declaration(&tokens, i + exported as usize, file);
            match result {
                Ok((name, m)) => {
                    if exported {
                        errors.push(at(file, t, "macros cannot be exported yet: declare the macro in the file that uses it"));
                    } else if macros.contains_key(&name) {
                        errors.push(at(file, &tokens[i + 1], &format!("macro {}! is declared twice", name)));
                    } else {
                        macros.insert(name, m);
                    }
                }
                Err(e) => errors.push(e),
            }
            i = end;
            continue;
        }
        rest.push(t.clone());
        i += 1;
    }
    let mut counter = 0;
    let out = expand_calls(&rest, &macros, file, 0, &mut counter, &mut errors);
    (out, errors)
}

/// `macro name(kind p, ...) { body }` or `=> expression` at `i`: the index
/// after it and the macro.
fn declaration(toks: &[Token], i: usize, file: &str) -> (usize, Result<(String, Macro), String>) {
    let name_tok = &toks[i + 1];
    let name = name_tok.text.clone();
    // Where the declaration ends if it is broken: the next line.
    let skip = |from: usize| -> usize {
        let line = toks[from.min(toks.len() - 1)].line;
        let mut k = from;
        while k < toks.len() && toks[k].kind != Tk::Eof && toks[k].line == line {
            k += 1;
        }
        k
    };
    let Some(open) = toks.get(i + 2).filter(|t| is_sym(t, "(")).map(|_| i + 2) else {
        return (skip(i), Err(at(file, name_tok, &format!("expected '(' after macro {}", name))));
    };
    let Some(close) = matching(toks, open) else {
        return (skip(i), Err(at(file, &toks[open], &format!("'(' of macro {} is never closed", name))));
    };
    let mut params: Vec<(String, String)> = Vec::new();
    let mut k = open + 1;
    while k < close {
        let kind = &toks[k];
        let Some(pname) = toks.get(k + 1).filter(|t| t.kind == Tk::Ident && k + 1 < close) else {
            return (skip(close), Err(at(file, kind, &format!("a macro parameter is a kind and a name, for example: expr {}", kind.text))));
        };
        if !PARAM_KINDS.contains(&kind.text.as_str()) {
            return (skip(close), Err(at(file, kind, &format!("unknown macro parameter kind '{}' (expr, name, type or block)", kind.text))));
        }
        if params.iter().any(|(_, n)| *n == pname.text) {
            return (skip(close), Err(at(file, pname, &format!("macro {} has two parameters named '{}'", name, pname.text))));
        }
        params.push((kind.text.clone(), pname.text.clone()));
        k += 2;
        if k < close {
            if !is_sym(&toks[k], ",") {
                return (skip(close), Err(at(file, &toks[k], "expected ',' between macro parameters")));
            }
            k += 1;
        }
    }
    let after = close + 1;
    let (body, end, expression) = match toks.get(after) {
        Some(t) if is_sym(t, "{") => match matching(toks, after) {
            Some(e) => (toks[after + 1..e].to_vec(), e + 1, false),
            None => return (toks.len() - 1, Err(at(file, t, &format!("'{{' of macro {} is never closed", name)))),
        },
        Some(t) if is_sym(t, "=>") => {
            // The expression: to the end of the line, or of its brackets.
            let mut e = after + 1;
            let mut depth = 0i32;
            while e < toks.len() && toks[e].kind != Tk::Eof && (depth > 0 || toks[e].line == toks[e - 1].line || e == after + 1) {
                if opens(&toks[e]) {
                    depth += 1;
                } else if closes(&toks[e]) {
                    depth -= 1;
                }
                e += 1;
            }
            if e == after + 1 {
                return (e, Err(at(file, t, &format!("macro {} => needs an expression", name))));
            }
            (toks[after + 1..e].to_vec(), e, true)
        }
        Some(t) => return (skip(close), Err(at(file, t, &format!("expected '{{' or '=>' after macro {}(...)", name)))),
        None => return (toks.len(), Err(at(file, name_tok, "expected a macro body"))),
    };
    if let Some(t) = body.iter().find(|t| t.kind == Tk::Template) {
        return (end, Err(at(file, t, "a template string cannot be used inside a macro yet: join text with .:")));
    }
    if let Some(t) = body.iter().find(|t| is_word(t, "macro")) {
        return (end, Err(at(file, t, "a macro cannot declare another macro")));
    }
    let param_names: HashSet<&str> = params.iter().map(|(_, n)| n.as_str()).collect();
    let locals = (0..body.len()).filter(|&j| declares(&body, j) && !param_names.contains(body[j].text.as_str())).map(|j| body[j].text.clone()).collect();
    let breaks = if expression { vec![false; body.len()] } else { statement_breaks(&body) };
    (end, Ok((name, Macro { params, body, expression, locals, breaks })))
}

fn expand_calls(toks: &[Token], macros: &HashMap<String, Macro>, file: &str, depth: usize, counter: &mut usize, errors: &mut Vec<String>) -> Vec<Token> {
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        let is_call = t.kind == Tk::Ident && toks.get(i + 1).map(|n| is_sym(n, "!") && n.line == t.line).unwrap_or(false) && (i == 0 || !is_sym(&toks[i - 1], "."));
        let known = macros.get(&t.text);
        if !is_call || (known.is_none() && !toks.get(i + 2).map(|n| is_sym(n, "(")).unwrap_or(false)) {
            out.push(t.clone());
            i += 1;
            continue;
        }
        let name = &t.text;
        let open = i + 2;
        if !toks.get(open).map(|n| is_sym(n, "(")).unwrap_or(false) {
            errors.push(at(file, t, &format!("{}! needs its arguments in parentheses: {}!(...)", name, name)));
            i += 2;
            continue;
        }
        let Some(close) = matching(toks, open) else {
            errors.push(at(file, t, &format!("'(' of {}! is never closed", name)));
            return out;
        };
        let Some(m) = known else {
            errors.push(at(file, t, &format!("unknown macro '{}!': declare it with macro {}(...) {{ ... }}", name, name)));
            i = close + 1;
            continue;
        };
        // The arguments: split at the commas outside brackets.
        let mut args: Vec<Vec<Token>> = Vec::new();
        if close > open + 1 {
            let mut current = Vec::new();
            let mut d = 0i32;
            for a in &toks[open + 1..close] {
                if opens(a) {
                    d += 1;
                } else if closes(a) {
                    d -= 1;
                }
                if d == 0 && is_sym(a, ",") {
                    args.push(std::mem::take(&mut current));
                } else {
                    current.push(a.clone());
                }
            }
            args.push(current);
        }
        let mut end = close + 1;
        // `repeat!(3) { ... }`: a last `block` parameter after the parentheses.
        if args.len() + 1 == m.params.len() && m.params.last().map(|(k, _)| k == "block").unwrap_or(false) {
            if let Some(b) = toks.get(end).filter(|b| is_sym(b, "{")).and_then(|_| matching(toks, end)) {
                args.push(toks[end..=b].to_vec());
                end = b + 1;
            }
        }
        i = end;
        if args.len() != m.params.len() {
            errors.push(at(file, t, &format!("{}! takes {} argument(s), got {}", name, m.params.len(), args.len())));
            continue;
        }
        let mut bad = false;
        for (n, ((kind, _), arg)) in m.params.iter().zip(&args).enumerate() {
            let shown = arg.iter().map(|a| a.text.as_str()).collect::<Vec<_>>().join(" ");
            let problem = match kind.as_str() {
                _ if arg.is_empty() => Some("nothing".to_string()),
                "name" if arg.len() != 1 || arg[0].kind != Tk::Ident || NOT_TYPES.contains(&arg[0].text.as_str()) || NOT_NAMES.contains(&arg[0].text.as_str()) => {
                    Some(format!("'{}'", shown))
                }
                "block" if !(is_sym(&arg[0], "{") && matching(arg, 0) == Some(arg.len() - 1)) => Some(format!("'{}'", shown)),
                _ => None,
            };
            if let Some(got) = problem {
                let wanted = match kind.as_str() {
                    "expr" => "an expression",
                    "name" => "a name",
                    "type" => "a type",
                    _ => "a block { ... }",
                };
                errors.push(at(file, t, &format!("argument {} of {}!: expected {}, got {}", n + 1, name, wanted, got)));
                bad = true;
            }
        }
        if bad {
            continue;
        }
        if depth >= MAX_DEPTH {
            errors.push(at(file, t, &format!("macro expansion is too deep (over {} levels): does {}! call itself?", MAX_DEPTH, name)));
            continue;
        }
        *counter += 1;
        let at_call = |mut b: Token| {
            b.line = t.line;
            b.column = t.column;
            b.start = t.start;
            b.end = t.end;
            b
        };
        let paren = |s: &str| at_call(Token { kind: Tk::Sym, text: s.to_string(), line: 0, column: 0, start: 0, end: 0 });
        let mut body = Vec::new();
        if m.expression {
            body.push(paren("("));
        }
        for (j, b) in m.body.iter().enumerate() {
            if m.breaks[j] {
                body.push(paren(";"));
            }
            let member = j > 0 && (is_sym(&m.body[j - 1], ".") || is_sym(&m.body[j - 1], "@") || is_sym(&m.body[j - 1], "::"));
            if b.kind == Tk::Ident && !member {
                if let Some(p) = m.params.iter().position(|(_, n)| *n == b.text) {
                    let expr = m.params[p].0 == "expr";
                    if expr {
                        body.push(paren("("));
                    }
                    body.extend(args[p].iter().cloned());
                    if expr {
                        body.push(paren(")"));
                    }
                    continue;
                }
                if m.locals.contains(&b.text) {
                    let mut renamed = at_call(b.clone());
                    renamed.text = format!("{}__{}", b.text, counter);
                    body.push(renamed);
                    continue;
                }
            }
            body.push(at_call(b.clone()));
        }
        if m.expression {
            body.push(paren(")"));
        }
        out.extend(expand_calls(&body, macros, file, depth + 1, counter, errors));
    }
    out
}

/// The text of expanded tokens, one statement per line (for the editor).
fn render(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut indent = 0usize;
    let mut fresh = true;
    for t in tokens.iter().filter(|t| t.kind != Tk::Eof) {
        if is_sym(t, ";") {
            out.push('\n');
            fresh = true;
            continue;
        }
        if is_sym(t, "}") {
            indent = indent.saturating_sub(1);
            if !fresh {
                out.push('\n');
            }
            fresh = true;
        }
        if fresh {
            out.push_str(&"    ".repeat(indent));
        } else if !(is_sym(t, ")") || is_sym(t, ",") || is_sym(t, ".") || out.ends_with('(') || out.ends_with('.')) && !(is_sym(t, "(") && out.ends_with(|c: char| c.is_alphanumeric() || c == '_')) {
            out.push(' ');
        }
        match t.kind {
            Tk::Str => out.push_str(&format!("{:?}", t.text)),
            Tk::Template => out.push_str(&format!("`{}`", t.text)),
            _ => out.push_str(&t.text),
        }
        fresh = false;
        if is_sym(t, "{") {
            indent += 1;
            out.push('\n');
            fresh = true;
        }
    }
    out.trim_end().to_string()
}

/// For the editor, on `name!` or on the name of `macro name(...)`: the
/// macro's declaration line and column, and a Markdown text with its
/// signature and, on a call, what the call expands to.
pub fn hover(tokens: &[Token], i: usize) -> Option<(usize, usize, String)> {
    let t = tokens.get(i)?;
    let (name_at, call) = if t.kind == Tk::Ident && tokens.get(i + 1).map(|n| is_sym(n, "!")).unwrap_or(false) {
        (i, true)
    } else if is_sym(t, "!") && i > 0 && tokens[i - 1].kind == Tk::Ident {
        (i - 1, true)
    } else if t.kind == Tk::Ident && i > 0 && is_word(&tokens[i - 1], "macro") {
        (i, false)
    } else {
        return None;
    };
    let name = tokens[name_at].text.clone();
    // Every declaration of the file (a call may use other macros).
    let mut decls: Vec<Token> = Vec::new();
    let mut found: Option<(usize, usize, Macro)> = None;
    let mut k = 0;
    while k < tokens.len() {
        let starts_line = k == 0 || tokens[k - 1].line != tokens[k].line;
        if starts_line && is_word(&tokens[k], "macro") && tokens.get(k + 1).map(|n| n.kind == Tk::Ident).unwrap_or(false) {
            let (end, result) = declaration(tokens, k, "");
            if let Ok((n, m)) = result {
                if n == name && found.is_none() {
                    found = Some((tokens[k + 1].line, tokens[k + 1].column, m));
                }
            }
            decls.extend(tokens[k..end.min(tokens.len())].iter().cloned());
            k = end.max(k + 1);
            continue;
        }
        k += 1;
    }
    let (line, column, m) = found?;
    let params: Vec<String> = m.params.iter().map(|(k, n)| format!("{} {}", k, n)).collect();
    let mut text = format!("```clpp
macro {}({})
```", name, params.join(", "));
    if call {
        let open = name_at + 2;
        if tokens.get(open).map(|o| is_sym(o, "(")).unwrap_or(false) {
            if let Some(close) = matching(tokens, open) {
                let mut end = close + 1;
                if m.params.last().map(|(k, _)| k == "block").unwrap_or(false) && tokens.get(end).map(|b| is_sym(b, "{")).unwrap_or(false) {
                    if let Some(b) = matching(tokens, end) {
                        end = b + 1;
                    }
                }
                let mut program = decls;
                program.extend(tokens[name_at..end].iter().cloned());
                let (out, errors) = expand(program, "");
                text.push_str("

");
                match errors.first() {
                    Some(e) => text.push_str(&format!("This call is wrong: {}", e.splitn(4, ':').nth(3).unwrap_or(e).trim())),
                    None => text.push_str(&format!("Expands to:
```clpp
{}
```", render(&out))),
                }
            }
        }
    }
    Some((line, column, text))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_editor_shows_what_a_call_expands_to() {
        let src = "macro swap(name a, name b) {
    auto tmp = a
    a = b
    b = tmp
}
swap!(x, y)
";
        let tokens = crate::lex::lex(src, "t").unwrap();
        let call = tokens.iter().position(|t| t.line == 6).unwrap();
        let (line, column, text) = super::hover(&tokens, call).unwrap();
        assert_eq!((line, column), (1, 7));
        assert!(text.contains("macro swap(name a, name b)"), "{}", text);
        assert!(text.contains("auto tmp__1 = x
x = y
y = tmp__1"), "{}", text);
    }

    fn run(src: &str) -> (String, Vec<String>) {
        let tokens = crate::lex::lex(src, "t").unwrap();
        let (out, errors) = super::expand(tokens, "t");
        (out.iter().filter(|t| t.kind != crate::lex::Tk::Eof).map(|t| t.text.as_str()).collect::<Vec<_>>().join(" "), errors)
    }

    #[test]
    fn a_statement_macro_is_put_in_with_its_locals_renamed() {
        let (out, errors) = run("macro swap(name a, name b) {\n    auto tmp = a\n    a = b\n    b = tmp\n}\nswap!(x, y)\nswap!(y, x)\n");
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(out, "auto tmp__1 = x ; x = y ; y = tmp__1 auto tmp__2 = y ; y = x ; x = tmp__2");
    }

    #[test]
    fn an_expression_macro_is_wrapped_in_parentheses() {
        let (out, errors) = run("macro twice(expr x) => x * 2\npost(twice!(1 + 2))\n");
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(out, "post ( ( ( 1 + 2 ) * 2 ) )");
    }

    #[test]
    fn a_block_may_follow_the_call_and_calls_nest() {
        let (out, errors) = run("macro twice(expr x) => x * 2\nmacro repeat(expr n, block body) {\n    for (number i in 0 .. n) body\n}\nrepeat!(twice!(2)) { post(i) }\n");
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(out, "for ( number i__1 in 0 .. ( ( ( 2 ) * 2 ) ) ) { post ( i ) }");
    }

    #[test]
    fn wrong_calls_are_errors() {
        let src = "macro swap(name a, name b) { a = b }\nswap!(1, y)\nswap!(x)\nnope!(1)\nmacro loop(expr x) { loop!(x) }\nloop!(1)\nmacro bad(thing x) { }\n";
        let (_, errors) = run(src);
        let errors: Vec<&str> = errors.iter().map(|e| e.splitn(4, ':').nth(3).unwrap().trim()).collect();
        assert_eq!(
            errors,
            vec![
                "unknown macro parameter kind 'thing' (expr, name, type or block)",
                "argument 1 of swap!: expected a name, got '1'",
                "swap! takes 2 argument(s), got 1",
                "unknown macro 'nope!': declare it with macro nope(...) { ... }",
                "macro expansion is too deep (over 64 levels): does loop! call itself?",
            ]
        );
    }
}
