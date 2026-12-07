//! Macros: `macro swap(name a, name b) { ... }` and `swap!(x, y)`.
//!
//! A pass over the tokens, before the parser: declarations are taken out and
//! every call is replaced by the macro's body with the arguments put in, so
//! the parser, both checkers and both runtimes only see ordinary code.
//! Mirrors `src/parser/macros.clp`.
//!
//! - Parameter kinds: `expr` (put in between parentheses), `name` (one
//!   identifier), `type`, `block` (`{ ... }`, may follow the `)` of the call),
//!   `def` (the only parameter of a macro used by `!derive`).
//! - `macro twice(expr x) => x * 2` is an expression macro: its expansion is
//!   wrapped in parentheses.
//! - Hygiene: a variable the body declares gets a new name in each expansion
//!   (`tmp` -> `tmp__1`), so it never meets a name of the caller.
//! - Expanded tokens take the position of the call, so errors point at it.
//! - `export macro` in a linked file is called as `Alias.name!(...)`; its
//!   calls of the other macros of its file are written `Alias.name` as one
//!   token, which no source text can produce (so those stay private).
//! - `!derive(Name)` above a def puts the body of `macro Name(def T)` at the
//!   end of the def, with `T` the def's name, `fields!(T, f) { ... }` repeated
//!   for each field (`f` is the field's name) and `nameof!(T)` / `nameof!(f)`
//!   as strings.

use crate::lex::{Tk, Token};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const PARAM_KINDS: &[&str] = &["expr", "name", "type", "block", "def"];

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

/// Words that may come between `!derive(...)` and its `def`.
const DEF_MODIFIERS: &[&str] = &["export", "value", "final", "abstract"];

thread_local! {
    /// The folder of the file being expanded: `link` paths start there.
    static DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Runs `f` with `dir` as the folder relative `link` paths start from (to
/// find the macros of linked files).
pub fn in_dir<T>(dir: Option<&Path>, f: impl FnOnce() -> T) -> T {
    let saved = DIR.with(|d| d.replace(dir.map(|p| p.to_path_buf())));
    let out = f();
    DIR.with(|d| *d.borrow_mut() = saved);
    out
}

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
    /// `export macro`: other files may call it.
    exported: bool,
}

impl Macro {
    /// `macro Name(def T)`: used by `!derive`, not called.
    fn derives(&self) -> bool {
        self.params.len() == 1 && self.params[0].0 == "def"
    }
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

/// `Alias.name!(` at `i`.
fn qualified(toks: &[Token], i: usize) -> bool {
    toks[i].kind == Tk::Ident
        && toks.get(i + 1).map(|n| is_sym(n, ".")).unwrap_or(false)
        && toks.get(i + 2).map(|n| n.kind == Tk::Ident).unwrap_or(false)
        && toks.get(i + 3).map(|n| is_sym(n, "!") && n.line == toks[i].line).unwrap_or(false)
        && toks.get(i + 4).map(|n| is_sym(n, "(")).unwrap_or(false)
        && (i == 0 || !is_sym(&toks[i - 1], "."))
}

/// Takes the `macro` declarations out of `tokens`: the macros by name and the
/// other tokens.
fn collect(tokens: &[Token], file: &str, errors: &mut Vec<String>) -> (HashMap<String, Macro>, Vec<Token>) {
    let mut macros: HashMap<String, Macro> = HashMap::new();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        let starts_line = i == 0 || tokens[i - 1].line != t.line;
        let exported = is_word(t, "export") && tokens.get(i + 1).map(|n| is_word(n, "macro")).unwrap_or(false);
        if starts_line && (is_word(t, "macro") || exported) && tokens.get(i + 1 + exported as usize).map(|n| n.kind == Tk::Ident).unwrap_or(false) {
            let (end, result) = declaration(tokens, i + exported as usize, file);
            match result {
                Ok((name, mut m)) => {
                    m.exported = exported;
                    if macros.contains_key(&name) {
                        errors.push(at(file, &tokens[i + 1 + exported as usize], &format!("macro {}! is declared twice", name)));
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
    (macros, rest)
}

/// The macros of the files `tokens` links (only for the aliases in `wanted`),
/// as `Alias.name`.
fn linked(tokens: &[Token], wanted: &HashSet<String>, file: &str) -> HashMap<String, Macro> {
    let mut out = HashMap::new();
    if wanted.is_empty() {
        return out;
    }
    let dir = DIR.with(|d| d.borrow().clone()).or_else(|| {
        let p = Path::new(file);
        crate::stdlib::canonical_path(p).ok().and_then(|_| p.parent().map(|d| d.to_path_buf()))
    });
    for i in 0..tokens.len() {
        if !is_word(&tokens[i], "link") || (i > 0 && tokens[i - 1].line == tokens[i].line) {
            continue;
        }
        let word = |k: usize, w: &str| tokens.get(k).map(|t| is_word(t, w)).unwrap_or(false);
        let (path, next) = match tokens.get(i + 1) {
            Some(t) if t.kind == Tk::Str => (dir.as_ref().map(|d| d.join(&t.text)).unwrap_or_else(|| PathBuf::from(&t.text)), i + 2),
            Some(t) if is_sym(t, "@") && word(i + 2, "clpp") && tokens.get(i + 3).map(|n| is_sym(n, ".")).unwrap_or(false) => match (tokens.get(i + 4), crate::stdlib::std_dir()) {
                (Some(n), Some(std)) if n.kind == Tk::Ident => (std.join(format!("{}.clp", n.text)), i + 5),
                _ => continue,
            },
            _ => continue,
        };
        match tokens.get(next + 1) {
            Some(alias) if word(next, "as") && alias.kind == Tk::Ident && wanted.contains(&alias.text) => out.extend(load(&path, &alias.text)),
            _ => {}
        }
    }
    out
}

/// The macros of the file at `path`, as `Alias.name`; calls of each other in
/// their bodies become the one token `Alias.name`.
fn load(path: &Path, alias: &str) -> Vec<(String, Macro)> {
    let Ok(source) = crate::stdlib::read_file(path) else { return Vec::new() };
    let shown = path.display().to_string();
    let Ok(tokens) = crate::lex::lex(&source, &shown) else { return Vec::new() };
    // Its own errors are reported when that file is checked.
    let (macros, _) = collect(&tokens, &shown, &mut Vec::new());
    let own: HashSet<String> = macros.keys().cloned().collect();
    macros
        .into_iter()
        .map(|(name, mut m)| {
            for j in 0..m.body.len() {
                let call = m.body[j].kind == Tk::Ident && own.contains(&m.body[j].text) && m.body.get(j + 1).map(|n| is_sym(n, "!")).unwrap_or(false) && (j == 0 || !is_sym(&m.body[j - 1], "."));
                if call {
                    m.body[j].text = format!("{}.{}", alias, m.body[j].text);
                }
            }
            (format!("{}.{}", alias, name), m)
        })
        .collect()
}

/// Takes the declarations out of `tokens` and expands every call. Returns the
/// new tokens and the errors ("file:line:col: message").
pub fn expand(tokens: Vec<Token>, file: &str) -> (Vec<Token>, Vec<String>) {
    // Fast path: no macro anywhere.
    let derive_at = |w: &[Token]| is_sym(&w[0], "!") && is_word(&w[1], "derive");
    if !tokens.iter().any(|t| is_word(t, "macro")) && !tokens.windows(2).any(|w| (w[0].kind == Tk::Ident && is_sym(&w[1], "!")) || derive_at(w)) {
        return (tokens, Vec::new());
    }
    let mut errors = Vec::new();
    let (mut macros, rest) = collect(&tokens, file, &mut errors);
    // Linked files are read only for the aliases used as `Alias.name!(` or in
    // `!derive(Alias.name)`.
    let mut wanted = HashSet::new();
    for i in 0..rest.len() {
        if qualified(&rest, i) {
            wanted.insert(rest[i].text.clone());
        }
        if i + 2 < rest.len() && derive_at(&rest[i..]) && is_sym(&rest[i + 2], "(") {
            if let Some(close) = matching(&rest, i + 2) {
                for k in i + 3..close {
                    if rest[k].kind == Tk::Ident && is_sym(&rest[k + 1], ".") {
                        wanted.insert(rest[k].text.clone());
                    }
                }
            }
        }
    }
    macros.extend(linked(&rest, &wanted, file));
    let mut counter = 0;
    let rest = derive(&rest, &macros, file, &mut counter, &mut errors);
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
            return (skip(close), Err(at(file, kind, &format!("unknown macro parameter kind '{}' (expr, name, type, block or def)", kind.text))));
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
    if params.len() > 1 && params.iter().any(|(k, _)| k == "def") {
        return (skip(close), Err(at(file, name_tok, &format!("a def parameter must be the only one: macro {}(def T) {{ ... }}", name))));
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
            if params.iter().any(|(k, _)| k == "def") {
                return (e, Err(at(file, t, &format!("macro {}(def ...) writes members: give it a {{ }} body", name))));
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
    (end, Ok((name, Macro { params, body, expression, locals, breaks, exported: false })))
}

/// The fields a def's body declares (not its methods, their parameters or
/// their locals).
fn fields_of(body: &[Token]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    for j in 0..body.len() {
        let t = &body[j];
        if depth == 0 && declares(body, j) && !body.get(j + 1).map(|n| is_sym(n, "(")).unwrap_or(false) {
            out.push(t.clone());
        }
        if opens(t) {
            depth += 1;
        } else if closes(t) {
            depth -= 1;
        }
    }
    out
}

/// Writes one expansion of a macro at `call`: the parameters replaced by the
/// arguments, the locals renamed and, in a `def` macro, `fields!` and
/// `nameof!` worked out.
struct Writer<'a> {
    m: &'a Macro,
    args: &'a [Vec<Token>],
    /// For a `def` macro: the def's name and its fields.
    def: Option<(&'a Token, &'a [Token])>,
    call: &'a Token,
    counter: usize,
    file: &'a str,
}

impl Writer<'_> {
    fn at_call(&self, mut b: Token) -> Token {
        b.line = self.call.line;
        b.column = self.call.column;
        b.start = self.call.start;
        b.end = self.call.end;
        b
    }

    fn made(&self, kind: Tk, text: &str) -> Token {
        self.at_call(Token { kind, text: text.to_string(), line: 0, column: 0, start: 0, end: 0 })
    }

    fn write(&self, errors: &mut Vec<String>) -> Vec<Token> {
        let mut out = Vec::new();
        if self.m.expression {
            out.push(self.made(Tk::Sym, "("));
        }
        self.part(0, self.m.body.len(), None, &mut out, errors);
        if self.m.expression {
            out.push(self.made(Tk::Sym, ")"));
        }
        out
    }

    /// Body tokens `from..to`; `field` is the loop name of the `fields!` the
    /// tokens are in and the field it stands for.
    fn part(&self, from: usize, to: usize, field: Option<(&str, &Token)>, out: &mut Vec<Token>, errors: &mut Vec<String>) {
        let body = &self.m.body;
        let mut j = from;
        while j < to {
            let b = &body[j];
            if self.m.breaks[j] {
                out.push(self.made(Tk::Sym, ";"));
            }
            if let Some((def_name, fields)) = self.def {
                let builtin = (is_word(b, "fields") || is_word(b, "nameof"))
                    && body.get(j + 1).map(|n| is_sym(n, "!")).unwrap_or(false)
                    && body.get(j + 2).map(|n| is_sym(n, "(")).unwrap_or(false);
                if builtin {
                    let def_param = self.m.params[0].1.as_str();
                    let close = matching(body, j + 2).filter(|&c| c < to);
                    let inner: &[Token] = close.map(|c| &body[j + 3..c]).unwrap_or(&[]);
                    if b.text == "nameof" {
                        let named = match inner {
                            [x] if is_word(x, def_param) => Some(def_name.text.clone()),
                            [x] if field.map(|(n, _)| x.kind == Tk::Ident && x.text == n).unwrap_or(false) => field.map(|(_, f)| f.text.clone()),
                            _ => None,
                        };
                        match named {
                            Some(s) => out.push(self.made(Tk::Str, &s)),
                            None => errors.push(at(self.file, self.call, &format!("nameof!(...) takes {} or the name of a fields! loop", def_param))),
                        }
                        j = close.map(|c| c + 1).unwrap_or(to);
                        continue;
                    }
                    // fields!(T, f) { ... }: the block once per field.
                    let block = close.and_then(|c| body.get(c + 1).filter(|o| is_sym(o, "{")).and_then(|_| matching(body, c + 1)).map(|e| (c + 1, e)));
                    let var = match inner {
                        [d, comma, v] if is_word(d, def_param) && is_sym(comma, ",") && v.kind == Tk::Ident => Some(v.text.as_str()),
                        _ => None,
                    };
                    match (var, block) {
                        (Some(var), Some((open, end))) if end < to => {
                            for f in fields {
                                out.push(self.made(Tk::Sym, ";"));
                                self.part(open + 1, end, Some((var, f)), out, errors);
                            }
                            out.push(self.made(Tk::Sym, ";"));
                            j = end + 1;
                        }
                        _ => {
                            errors.push(at(self.file, self.call, &format!("write fields!({}, field) {{ ... }}: the block is repeated for each field of the def", def_param)));
                            j = close.map(|c| c + 1).unwrap_or(to);
                        }
                    }
                    continue;
                }
            }
            let member = j > 0 && (is_sym(&body[j - 1], ".") || is_sym(&body[j - 1], "@") || is_sym(&body[j - 1], "::"));
            if b.kind == Tk::Ident {
                // The loop name of `fields!` stands for the field, also as a
                // member (`@f`, `other.f`).
                if let Some((var, f)) = field {
                    if b.text == var {
                        out.push(self.at_call(f.clone()));
                        j += 1;
                        continue;
                    }
                }
                if !member {
                    if let Some(p) = self.m.params.iter().position(|(_, n)| *n == b.text) {
                        let expr = self.m.params[p].0 == "expr";
                        if expr {
                            out.push(self.made(Tk::Sym, "("));
                        }
                        out.extend(self.args[p].iter().cloned());
                        if expr {
                            out.push(self.made(Tk::Sym, ")"));
                        }
                        j += 1;
                        continue;
                    }
                    if self.m.locals.contains(&b.text) {
                        let mut renamed = self.at_call(b.clone());
                        renamed.text = format!("{}__{}", b.text, self.counter);
                        out.push(renamed);
                        j += 1;
                        continue;
                    }
                }
            }
            out.push(self.at_call(b.clone()));
            j += 1;
        }
    }
}

/// `!derive(Name, ...)` above a def: the body of each macro (one `def`
/// parameter) goes at the end of the def's body, for that def.
fn derive(toks: &[Token], macros: &HashMap<String, Macro>, file: &str, counter: &mut usize, errors: &mut Vec<String>) -> Vec<Token> {
    if !toks.windows(2).any(|w| is_sym(&w[0], "!") && is_word(&w[1], "derive")) {
        return toks.to_vec();
    }
    let usage = "write !derive(Name, ...) with the names of macros that take a def";
    let mut out = Vec::with_capacity(toks.len());
    // The macros of the last `!derive`, each with its name token.
    let mut pending: Vec<(String, Token)> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        let starts_line = i == 0 || toks[i - 1].line != t.line;
        if starts_line && is_sym(t, "!") && toks.get(i + 1).map(|n| is_word(n, "derive")).unwrap_or(false) {
            let Some(close) = toks.get(i + 2).filter(|o| is_sym(o, "(")).and_then(|_| matching(toks, i + 2)) else {
                errors.push(at(file, t, usage));
                i += 2;
                continue;
            };
            let mut k = i + 3;
            let mut fine = close > k;
            while k < close && fine {
                let first = &toks[k];
                if first.kind != Tk::Ident {
                    fine = false;
                    break;
                }
                if is_sym(&toks[k + 1], ".") && k + 2 < close && toks[k + 2].kind == Tk::Ident {
                    pending.push((format!("{}.{}", first.text, toks[k + 2].text), first.clone()));
                    k += 3;
                } else {
                    pending.push((first.text.clone(), first.clone()));
                    k += 1;
                }
                if k < close {
                    if is_sym(&toks[k], ",") && k + 1 < close {
                        k += 1;
                    } else {
                        fine = false;
                    }
                }
            }
            if !fine {
                errors.push(at(file, t, usage));
                pending.clear();
            }
            i = close + 1;
            continue;
        }
        if !pending.is_empty() && starts_line && !(is_sym(t, "!") || (t.kind == Tk::Ident && (DEF_MODIFIERS.contains(&t.text.as_str()) || t.text == "def"))) {
            errors.push(at(file, &pending[0].1, "!derive(...) must be followed by a def"));
            pending.clear();
        }
        if !pending.is_empty() && is_word(t, "def") && toks.get(i + 1).map(|n| n.kind == Tk::Ident).unwrap_or(false) {
            let name = &toks[i + 1];
            let open = (i + 2..toks.len()).find(|&k| is_sym(&toks[k], "{"));
            if let Some((open, end)) = open.and_then(|o| matching(toks, o).map(|e| (o, e))) {
                let fields = fields_of(&toks[open + 1..end]);
                out.extend(toks[i..end].iter().cloned());
                let args = vec![vec![name.clone()]];
                for (macro_name, at_tok) in std::mem::take(&mut pending) {
                    let found = macros.get(&macro_name);
                    let problem = match found {
                        None => Some(format!("unknown macro '{}' in !derive: declare it with macro {}(def T) {{ ... }}", macro_name, macro_name)),
                        Some(m) if !m.derives() => Some(format!("!derive needs a macro with one def parameter: macro {}(def T) {{ ... }}", macro_name)),
                        Some(m) if macro_name.contains('.') && !m.exported => Some(format!("macro {} is not exported: write export macro in its file", macro_name)),
                        _ => None,
                    };
                    if let Some(p) = problem {
                        errors.push(at(file, &at_tok, &p));
                        continue;
                    }
                    *counter += 1;
                    let w = Writer { m: found.unwrap(), args: &args, def: Some((name, &fields)), call: &at_tok, counter: *counter, file };
                    out.push(w.made(Tk::Sym, ";"));
                    let body = w.write(errors);
                    out.extend(body);
                    out.push(w.made(Tk::Sym, ";"));
                }
                out.push(toks[end].clone());
                i = end + 1;
                continue;
            }
        }
        out.push(t.clone());
        i += 1;
    }
    if let Some((_, t)) = pending.first() {
        errors.push(at(file, t, "!derive(...) must be followed by a def"));
    }
    out
}

fn expand_calls(toks: &[Token], macros: &HashMap<String, Macro>, file: &str, depth: usize, counter: &mut usize, errors: &mut Vec<String>) -> Vec<Token> {
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        let qual = qualified(toks, i);
        // `bang` is the index of the `!`.
        let (name, bang) = if qual { (format!("{}.{}", t.text, toks[i + 2].text), i + 3) } else { (t.text.clone(), i + 1) };
        let is_call = qual || (t.kind == Tk::Ident && toks.get(i + 1).map(|n| is_sym(n, "!") && n.line == t.line).unwrap_or(false) && (i == 0 || !is_sym(&toks[i - 1], ".")));
        let known = macros.get(&name);
        if !is_call || (known.is_none() && !toks.get(bang + 1).map(|n| is_sym(n, "(")).unwrap_or(false)) {
            out.push(t.clone());
            i += 1;
            continue;
        }
        let open = bang + 1;
        if !toks.get(open).map(|n| is_sym(n, "(")).unwrap_or(false) {
            errors.push(at(file, t, &format!("{}! needs its arguments in parentheses: {}!(...)", name, name)));
            i = bang + 1;
            continue;
        }
        let Some(close) = matching(toks, open) else {
            errors.push(at(file, t, &format!("'(' of {}! is never closed", name)));
            return out;
        };
        let Some(m) = known else {
            let message = if qual {
                format!("unknown macro '{}!': {} must be a file linked as {} with export macro {}", name, t.text, t.text, toks[i + 2].text)
            } else if name == "fields" || name == "nameof" {
                format!("{}!(...) can only be used in a macro with a def parameter", name)
            } else {
                format!("unknown macro '{}!': declare it with macro {}(...) {{ ... }}", name, name)
            };
            errors.push(at(file, t, &message));
            i = close + 1;
            continue;
        };
        if qual && !m.exported {
            errors.push(at(file, t, &format!("macro {}! is not exported: write export macro {} in {}'s file", name, toks[i + 2].text, t.text)));
            i = close + 1;
            continue;
        }
        if m.derives() {
            errors.push(at(file, t, &format!("{}! takes a def: write !derive({}) on the line above a def", name, name)));
            i = close + 1;
            continue;
        }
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
        let body = Writer { m, args: &args, def: None, call: t, counter: *counter, file }.write(errors);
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
    fn derive_writes_members_from_the_fields() {
        let src = "macro Show(def T) {
    string Show() {
        string out = nameof!(T)
        fields!(T, f) {
            out = out .: \" \" .: nameof!(f) .: \"=\" .: @f
        }
        return out
    }
}
!derive(Show)
def P {
    number X = 1
    string Name
    void Move(number by) {
        number moved = by
    }
}
";
        let (out, errors) = run(src);
        assert!(errors.is_empty(), "{:?}", errors);
        assert!(out.ends_with("} ; string Show ( ) { string out__1 = P ; ; out__1 = out__1 .:   .: X .: = .: @ X ; out__1 = out__1 .:   .: Name .: = .: @ Name ; return out__1 } ; }"), "{}", out);
        assert!(out.contains("number X = 1 string Name void Move"), "{}", out);
    }

    #[test]
    fn derive_mistakes_are_errors() {
        let src = "macro Show(def T) { }
macro twice(expr x) => x * 2
!derive(twice)
def A {
}
!derive(Show)
number x = 1
Show!(x)
macro bad(def T, expr x) { }
";
        let (_, errors) = run(src);
        let errors: Vec<&str> = errors.iter().map(|e| e.splitn(4, ':').nth(3).unwrap().trim()).collect();
        assert_eq!(
            errors,
            vec![
                "a def parameter must be the only one: macro bad(def T) { ... }",
                "!derive needs a macro with one def parameter: macro twice(def T) { ... }",
                "!derive(...) must be followed by a def",
                "Show! takes a def: write !derive(Show) on the line above a def",
            ]
        );
    }

    #[test]
    fn exported_macros_are_called_through_the_link() {
        let dir = std::env::temp_dir().join(format!("clpp_macros_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("lib.clp"), "macro inner(expr v) => v + 1
export macro outer(expr v) => inner!(v) * 2
").unwrap();
        let src = "link \"./lib.clp\" as Lib
post(Lib.outer!(3))
post(Lib.inner!(3))
";
        let tokens = crate::lex::lex(src, "t").unwrap();
        let (out, errors) = super::in_dir(Some(&dir), || super::expand(tokens, "t"));
        let text = out.iter().filter(|t| t.kind != crate::lex::Tk::Eof).map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
        assert!(text.contains("post ( ( ( ( ( 3 ) ) + 1 ) * 2 ) )"), "{}", text);
        assert_eq!(errors.len(), 1, "{:?}", errors);
        assert!(errors[0].contains("macro Lib.inner! is not exported"), "{:?}", errors);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn wrong_calls_are_errors() {
        let src = "macro swap(name a, name b) { a = b }\nswap!(1, y)\nswap!(x)\nnope!(1)\nmacro loop(expr x) { loop!(x) }\nloop!(1)\nmacro bad(thing x) { }\n";
        let (_, errors) = run(src);
        let errors: Vec<&str> = errors.iter().map(|e| e.splitn(4, ':').nth(3).unwrap().trim()).collect();
        assert_eq!(
            errors,
            vec![
                "unknown macro parameter kind 'thing' (expr, name, type, block or def)",
                "argument 1 of swap!: expected a name, got '1'",
                "swap! takes 2 argument(s), got 1",
                "unknown macro 'nope!': declare it with macro nope(...) { ... }",
                "macro expansion is too deep (over 64 levels): does loop! call itself?",
            ]
        );
    }
}
