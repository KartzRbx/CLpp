//! Language server over stdio (JSON-RPC with Content-Length framing).
//!
//! `clpp-boot lsp` provides diagnostics, document symbols, hover with doc
//! comments, go to definition, completion, references, rename, signature
//! help, quick fixes and inlay hints (the last five in lsp_more.rs).

use crate::roblox;
use crate::analysis::{self, Analysis, Sym, SymKind};
use crate::json::{self, Json};
use crate::lex::Tk;
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

#[path = "lsp_more.rs"]
mod more;

pub fn uri_to_path(uri: &str) -> PathBuf {
    let rest = uri.strip_prefix("file://").unwrap_or(uri);
    let mut decoded = Vec::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                decoded.push(v);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let mut text = String::from_utf8_lossy(&decoded).to_string();
    // file:///c:/x -> c:/x on Windows.
    if text.len() > 2 && text.starts_with('/') && text.as_bytes()[2] == b':' {
        text.remove(0);
    }
    PathBuf::from(text)
}

pub fn path_to_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text).to_string();
    let mut out = String::from("file://");
    if !text.starts_with('/') {
        out.push('/');
    }
    for c in text.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            c => out.push(c),
        }
    }
    out
}

/// Normalizes paths so that a linked file and an open document compare equal.
fn key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split('/') {
        match part {
            "." | "" if !parts.is_empty() => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/").to_lowercase()
}

pub struct Server {
    docs: HashMap<String, (String, String)>,
    /// Last analysis of each document that parsed, used while the user types.
    good: std::cell::RefCell<HashMap<String, Analysis>>,
    shutting_down: bool,
    /// The folder VS Code opened (rootUri), where auto-imports look for files.
    root: Option<PathBuf>,
}

fn range(line: usize, col: usize, len: usize) -> Json {
    let l = line.saturating_sub(1) as f64;
    let c = col.saturating_sub(1) as f64;
    Json::obj(vec![
        ("start", Json::obj(vec![("line", Json::num(l)), ("character", Json::num(c))])),
        ("end", Json::obj(vec![("line", Json::num(l)), ("character", Json::num(c + len as f64))])),
    ])
}

fn span(start_line: usize, end_line: usize) -> Json {
    Json::obj(vec![
        ("start", Json::obj(vec![("line", Json::num(start_line.saturating_sub(1) as f64)), ("character", Json::num(0))])),
        ("end", Json::obj(vec![("line", Json::num(end_line.saturating_sub(1) as f64)), ("character", Json::num(1000))])),
    ])
}

fn symbol_kind(kind: SymKind) -> f64 {
    match kind {
        SymKind::Function => 12.0,
        SymKind::Method => 6.0,
        SymKind::Field => 8.0,
        SymKind::Def => 23.0,
        SymKind::Enum => 10.0,
        SymKind::Variant => 22.0,
        SymKind::Variable | SymKind::Local | SymKind::Param => 13.0,
        SymKind::TypeAlias => 26.0,
        SymKind::Module => 2.0,
        SymKind::Builtin => 12.0,
        SymKind::Interface => 11.0,
    }
}

fn completion_kind(kind: SymKind) -> f64 {
    match kind {
        SymKind::Function | SymKind::Builtin => 3.0,
        SymKind::Method => 2.0,
        SymKind::Field => 5.0,
        SymKind::Def => 22.0,
        SymKind::Enum => 13.0,
        SymKind::Variant => 20.0,
        SymKind::Variable | SymKind::Local | SymKind::Param => 6.0,
        SymKind::TypeAlias => 7.0,
        SymKind::Module => 9.0,
        SymKind::Interface => 8.0,
    }
}

/// The def a chain from `initializer_at` creates, with type arguments:
/// `[Player]`, `[Box<number>]`, `[Player, Pos]` (the type of field Pos).
fn chain_def<'a>(a: &'a analysis::Analysis, chain: &[String]) -> Option<(&'a analysis::FileIndex, &'a Sym, Vec<String>)> {
    let ty = analysis::strip_optional(chain.first()?);
    let (mut ctx, mut def) = analysis::def_in_context(a, &ty, &a.path)?;
    let mut args = crate::types::split_type(&ty).1;
    for field in &chain[1..] {
        let m = analysis::typed_member(def, ctx, &a.linked, &args, field)?;
        let ty = analysis::strip_optional(m.ty.as_deref()?);
        let (c, d) = analysis::def_in_context(a, &ty, &m.path)?;
        ctx = c;
        def = d;
        args = crate::types::split_type(&ty).1;
    }
    Some((ctx, def, args))
}

/// The value before a `.` being typed, split into segments:
/// `p.Bag.` -> [p, Bag], `@Bag.` -> [@Bag], `x.Make().` -> [x, Make()],
/// `party[0].` -> [party[0]].
fn member_chain(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = chars.len();
    let mut depth = 0i32;
    while i > 0 {
        let c = chars[i - 1];
        match c {
            ')' | ']' => depth += 1,
            '(' | '[' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            c if c.is_alphanumeric() || c == '_' || c == '.' || c == '@' => {}
            _ => break,
        }
        i -= 1;
    }
    let owner: String = chars[i..].iter().collect();
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut level = 0i32;
    for c in owner.chars() {
        match c {
            '(' | '[' => level += 1,
            ')' | ']' => level -= 1,
            '.' if level == 0 => {
                segments.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments.retain(|s| !s.is_empty());
    segments
}

/// Type of a value written as `member_chain` segments, with the file its
/// type is written in.
fn segments_type(a: &analysis::Analysis, line: usize, segments: &[String]) -> Option<(String, std::path::PathBuf)> {
    let index = a.index.as_ref()?;
    let (_, enclosing) = index.enclosing(line);
    let name_of = |s: &str| s.split(['(', '[']).next().unwrap_or("").to_string();
    let elements = |s: &str| s.matches('[').count();
    let mut current: Option<(String, std::path::PathBuf)> = None;
    for (i, seg) in segments.iter().enumerate() {
        let name = name_of(seg);
        let sym_ty: Option<(String, std::path::PathBuf)> = if i == 0 {
            if name == "@this" {
                enclosing.map(|d| (d.name.clone(), a.path.clone()))
            } else if let Some(member) = name.strip_prefix('@') {
                enclosing.and_then(|d| analysis::typed_member(d, index, &a.linked, &[], member)).and_then(|m| Some((m.ty?, m.path)))
            } else {
                analysis::locals(a, line)
                    .into_iter()
                    .rev()
                    .find(|l| l.name == name)
                    .and_then(|l| Some((l.ty?, l.path)))
                    .or_else(|| index.find(&name).filter(|g| g.kind == SymKind::Variable || g.kind == SymKind::Function).and_then(|g| Some((g.ty.clone()?, g.path.clone()))))
                    .or_else(|| roblox_segment(index, &name, seg))
            }
        } else {
            let (ty, from) = current.clone()?;
            let ty = analysis::strip_optional(&ty);
            let (ctx, d) = analysis::def_in_context(a, &ty, &from)?;
            let args = crate::types::split_type(&ty).1;
            analysis::typed_member(d, ctx, &a.linked, &args, &name).and_then(|m| Some((m.ty?, m.path)))
        };
        let (mut ty, from) = sym_ty?;
        for _ in 0..elements(seg) {
            let (base, args) = crate::types::split_type(&ty);
            ty = match base.as_str() {
                "array" => args.first()?.clone(),
                "dictionary" => args.get(1)?.clone(),
                _ => return None,
            };
        }
        current = Some((ty, from));
    }
    current
}

/// `Workspace`, `Players` (a link), `Vector3` (its static members) and
/// `Vector3(1, 2, 3)`.
fn roblox_segment(index: &analysis::FileIndex, name: &str, segment: &str) -> Option<(String, std::path::PathBuf)> {
    if segment.contains('(') {
        let (_, def) = index.visible(name).filter(|(_, d)| roblox::has_constructor(d))?;
        return Some((roblox::link_type(&def.name), def.path.clone()));
    }
    index.roblox_value(name).and_then(|v| Some((v.ty.clone()?, v.path.clone())))
}

/// The type written at the end of `head`: `Player`, `Geo.Vec2`,
/// `Box<number>`, `optional<Player>`.
fn type_suffix(head: &str) -> Option<String> {
    let chars: Vec<char> = head.trim_end().chars().collect();
    let mut i = chars.len();
    if i > 0 && chars[i - 1] == '>' {
        let mut depth = 0;
        loop {
            i = i.checked_sub(1)?;
            match chars[i] {
                '>' => depth += 1,
                '<' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    let end = chars.len();
    while i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_' || chars[i - 1] == '.') {
        i -= 1;
    }
    let text: String = chars[i..end].iter().collect();
    let first = text.chars().next()?;
    (first.is_alphabetic() || first == '_').then_some(text)
}

/// What a `{` that ends `head` creates: `[type]` for `Player {` and
/// `Player p = {`, or the outer chain plus a field name for `Pos = {`
/// inside another initializer (`[Player, Pos]`).
fn initializer_chain(head: &str) -> Option<Vec<String>> {
    let head = head.trim_end();
    if let Some(rest) = head.strip_suffix('=') {
        if rest.ends_with(['=', '!', '<', '>', '+', '-', '*', '/']) {
            return None;
        }
        let rest = rest.trim_end();
        let name_len = rest.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').count();
        if name_len == 0 {
            return None;
        }
        let split = rest.char_indices().rev().nth(name_len - 1).map(|(i, _)| i)?;
        let (before_name, name) = (&rest[..split], &rest[split..]);
        let same_line = before_name.rsplit('\n').next().unwrap_or("");
        if !same_line.trim().is_empty() {
            if let Some(ty) = type_suffix(same_line) {
                if ty != "auto" && !same_line.trim_end().ends_with([',', '{']) {
                    return Some(vec![ty]);
                }
            }
        }
        // `Pos = {` inside another initializer.
        let mut outer = initializer_at(before_name)?.0;
        outer.push(name.to_string());
        return Some(outer);
    }
    type_suffix(head).map(|t| vec![t])
}

/// When `prefix` (the text before the cursor, without the word being typed)
/// ends where a field name goes in `Type { Field = value, ... }`, returns the
/// written type and the fields already set.
pub fn initializer_at(prefix: &str) -> Option<(Vec<String>, Vec<String>)> {
    let chars: Vec<char> = prefix.chars().collect();
    // Open brackets: (char, index, index of the last separator inside it).
    let mut stack: Vec<(char, usize, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' | '`' => {
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            '<' if chars.get(i + 1) == Some(&'<') => {
                // `<<{ ... }>>` / `<<[ ... ]>>` blocks, else to the end of the line.
                let close = match chars.get(i + 2) {
                    Some('{') => Some("}>>"),
                    Some('[') => Some("]>>"),
                    _ => None,
                };
                let rest: String = chars[i..].iter().collect();
                let skip = match close {
                    Some(end) => rest.find(end).map(|p| rest[..p + end.len()].chars().count()),
                    None => rest.find('\n').map(|p| rest[..p].chars().count()),
                };
                match skip {
                    Some(n) => i += n.max(1) - 1,
                    None => return None, // the cursor is inside a comment
                }
            }
            '{' | '(' | '[' => stack.push((c, i, i)),
            '}' | ')' | ']' => {
                stack.pop();
            }
            ',' | '\n' => {
                if let Some(top) = stack.last_mut() {
                    top.2 = i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let &(open, at, sep) = stack.last()?;
    if open != '{' {
        return None;
    }
    // Only whitespace since the last separator: a field name goes here.
    if !chars[sep + 1..].iter().all(|c| c.is_whitespace()) {
        return None;
    }
    let head: String = chars[..at].iter().collect();
    // `def Draw {`, `enum class Log {`: a declaration's body, not `Draw { Field = ... }`.
    let header = head.trim_end().rsplit('\n').next().unwrap_or("");
    if header.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| matches!(w, "def" | "enum" | "interface")) {
        return None;
    }
    let chain = initializer_chain(head.trim_end())?;
    let body: String = chars[at + 1..].iter().collect();
    let set = body
        .split([',', '\n'])
        .filter_map(|part| {
            let part = part.trim_start();
            let name: String = part.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            let after = part[name.len()..].trim_start();
            (!name.is_empty() && after.starts_with('=') && !after.starts_with("==")).then_some(name)
        })
        .collect();
    Some((chain, set))
}

pub fn hover_markdown(sym: &Sym) -> String {
    let mut out = format!("```clpp\n{}\n```", crate::ast::show_typeof(&sym.signature));
    let mut tags: Vec<(String, String)> = sym.docs.iter().filter(|(n, _)| n != "name").cloned().collect();
    tags.sort_by_key(|(n, _)| match n.as_str() {
        "value" => 0,
        "deprecated" => 1,
        "desc" => 2,
        "params" => 3,
        "return" => 4,
        "example" => 5,
        "inherited" => 7,
        _ => 6,
    });
    for (name, value) in tags {
        if name == "inherited" {
            out.push_str(&format!("\n\n_Documentation inherited from `{}`_", value));
            continue;
        }
        let label = match name.as_str() {
            "value" => "**Value:** ".into(),
            "desc" => String::new(),
            "params" => "**Parameters:** ".into(),
            "return" => "**Returns:** ".into(),
            "example" => "**Example:** ".into(),
            "deprecated" => "**Deprecated:** ".into(),
            "see" => "**See also:** ".into(),
            other => format!("**{}:** ", other),
        };
        out.push_str(&format!("\n\n{}{}", label, value));
    }
    let kind = match sym.kind {
        SymKind::Local => Some("local variable"),
        SymKind::Param => Some("parameter"),
        SymKind::Builtin => Some("built-in"),
        _ => None,
    };
    if let Some(k) = kind {
        out.push_str(&format!("\n\n_{}_", k));
    }
    out
}

impl Server {
    pub fn new() -> Server {
        Server { docs: HashMap::new(), good: std::cell::RefCell::new(HashMap::new()), shutting_down: false, root: None }
    }

    /// Analysis for navigation: the current text when it parses, else the
    /// last version that did.
    fn usable(&self, uri: &str) -> Option<Analysis> {
        let current = self.analyze_uri(uri)?;
        if current.index.is_some() {
            return Some(current);
        }
        let k = key(&uri_to_path(uri));
        self.good.borrow().get(&k).cloned().or(Some(current))
    }

    /// Analysis for completion: the line being typed is usually incomplete,
    /// so analyze the document without it.
    fn for_completion(&self, uri: &str, line: usize) -> Option<Analysis> {
        let path = uri_to_path(uri);
        let (_, text) = self.docs.get(&key(&path))?;
        let blanked: Vec<&str> = text.split('\n').enumerate().map(|(i, l)| if i + 1 == line { "" } else { l }).collect();
        let loader = |p: &Path| self.load(p);
        let a = analysis::analyze(&path, &blanked.join("\n"), &loader);
        if a.index.is_some() {
            return Some(a);
        }
        self.usable(uri)
    }

    fn load(&self, path: &Path) -> Option<String> {
        if let Some((_, text)) = self.docs.get(&key(path)) {
            return Some(text.clone());
        }
        std::fs::read_to_string(path).ok()
    }

    fn analyze_uri(&self, uri: &str) -> Option<Analysis> {
        let path = uri_to_path(uri);
        let (_, text) = self.docs.get(&key(&path))?;
        let loader = |p: &Path| self.load(p);
        Some(analysis::analyze(&path, text, &loader))
    }

    fn diagnostics(&self, uri: &str) -> Json {
        let analysis = self.analyze_uri(uri);
        if let Some(a) = &analysis {
            if a.index.is_some() {
                self.good.borrow_mut().insert(key(&uri_to_path(uri)), a.clone());
            }
        }
        let text = self.docs.get(&key(&uri_to_path(uri))).map(|(_, t)| t.clone()).unwrap_or_default();
        // A diagnostic without a column underlines its whole line, so it is
        // visible in the editor instead of a zero-width mark.
        let place = |d: &analysis::Diag| -> (usize, usize, usize) {
            if d.col > 0 && d.len > 0 {
                return (d.line, d.col, d.len);
            }
            let line = text.split('\n').nth(d.line.saturating_sub(1)).unwrap_or("").trim_end_matches('\r');
            let indent = line.chars().take_while(|c| c.is_whitespace()).count();
            let len = line.trim().chars().count().max(1);
            (d.line, indent + 1, len)
        };
        let items = match analysis {
            Some(a) => a
                .diags
                .iter()
                .map(|d| {
                    let (line, col, len) = place(d);
                    let mut fields = vec![
                        ("range", range(line, col, len)),
                        ("severity", Json::num(d.severity as i32)),
                        ("source", Json::str("clpp")),
                        // The suggestion goes under the message, as in the terminal.
                        (
                            "message",
                            Json::str(match &d.help {
                                Some(h) => format!("{}\nhelp: {}", d.message, h),
                                None => d.message.clone(),
                            }),
                        ),
                    ];
                    // A call of a `!deprecated` function is drawn struck through.
                    if d.message.contains(" is deprecated") {
                        fields.push(("tags", Json::Arr(vec![Json::num(2)])));
                    }
                    Json::obj(fields)
                })
                .collect(),
            None => Vec::new(),
        };
        Json::obj(vec![
            ("jsonrpc", Json::str("2.0")),
            ("method", Json::str("textDocument/publishDiagnostics")),
            ("params", Json::obj(vec![("uri", Json::str(uri)), ("diagnostics", Json::Arr(items))])),
        ])
    }

    fn position(params: &Json) -> (String, usize, usize) {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let line = params.get("position").get("line").as_usize().unwrap_or(0) + 1;
        let col = params.get("position").get("character").as_usize().unwrap_or(0) + 1;
        (uri, line, col)
    }

    fn location(sym: &Sym, fallback: &Path) -> Json {
        let path = if sym.path.as_os_str().is_empty() { fallback } else { &sym.path };
        let (line, col) = if sym.pos.line == 0 { (1, 1) } else { (sym.pos.line, sym.pos.col) };
        let len = if sym.kind == SymKind::Module { 0 } else { sym.name.chars().count() };
        Json::obj(vec![("uri", Json::str(path_to_uri(path))), ("range", range(line, col, len))])
    }

    fn hover(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let Some(a) = self.usable(&uri) else { return Json::Null };
        let Some(i) = analysis::token_at(&a.tokens, line, col) else { return Json::Null };
        // `swap!(x, y)`: the macro and what the call expands to.
        if let Some((_, _, text)) = crate::macros::hover(&a.tokens, i) {
            return Json::obj(vec![("contents", Json::obj(vec![("kind", Json::str("markdown")), ("value", Json::str(text))]))]);
        }
        match analysis::resolve(&a, i) {
            Some(sym) => Json::obj(vec![(
                "contents",
                Json::obj(vec![("kind", Json::str("markdown")), ("value", Json::str(hover_markdown(&sym)))]),
            )]),
            None => Json::Null,
        }
    }

    fn definition(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let Some(a) = self.usable(&uri) else { return Json::Null };
        let Some(i) = analysis::token_at(&a.tokens, line, col) else { return Json::Null };
        // `link "./file.clp"`: jump to the file.
        if a.tokens[i].kind == Tk::Str {
            if let Some(index) = &a.index {
                if let Some(link) = index.links.iter().find(|l| l.line == line && !l.native) {
                    return Json::obj(vec![("uri", Json::str(path_to_uri(&link.target))), ("range", range(1, 1, 0))]);
                }
            }
            return Json::Null;
        }
        // `swap!(...)`: jump to `macro swap`.
        if let Some((l, c, _)) = crate::macros::hover(&a.tokens, i) {
            let name_len = a.tokens[i].text.chars().count();
            return Json::obj(vec![("uri", Json::str(uri.clone())), ("range", range(l, c, name_len))]);
        }
        match analysis::resolve(&a, i) {
            Some(sym) if sym.kind != SymKind::Builtin && !sym.path.to_string_lossy().starts_with('@') => {
                Self::location(&sym, &a.path)
            }
            _ => Json::Null,
        }
    }

    fn symbols(&self, params: &Json) -> Json {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let Some(a) = self.usable(&uri) else { return Json::Arr(Vec::new()) };
        let Some(index) = &a.index else { return Json::Arr(Vec::new()) };
        fn convert(s: &Sym) -> Json {
            let end = s.end_line.max(s.pos.line);
            Json::obj(vec![
                ("name", Json::str(s.name.clone())),
                ("detail", Json::str(s.signature.lines().next().unwrap_or("").to_string())),
                ("kind", Json::num(symbol_kind(s.kind))),
                ("range", span(s.pos.line, end)),
                ("selectionRange", range(s.pos.line, s.pos.col, s.name.chars().count())),
                ("children", Json::Arr(s.children.iter().map(convert).collect())),
            ])
        }
        Json::Arr(index.symbols.iter().filter(|s| s.pos.line > 0 && !s.name.contains(' ')).map(convert).collect())
    }

    fn completion(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let path = uri_to_path(&uri);
        let Some((_, text)) = self.docs.get(&key(&path)) else { return Json::Arr(Vec::new()) };
        if crate::flare::is_contract(&path) {
            return contract_completion(&path, text, line, col);
        }
        let Some(a) = self.for_completion(&uri, line) else { return Json::Arr(Vec::new()) };
        let line_text: String = text.lines().nth(line - 1).unwrap_or("").chars().take(col - 1).collect();
        // Drop the partial word being typed.
        let before = line_text.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');

        let item = |s: &Sym| {
            let mut pairs = vec![
                ("label", Json::str(s.name.clone())),
                ("kind", Json::num(completion_kind(s.kind))),
                ("detail", Json::str(s.signature.lines().next().unwrap_or("").to_string())),
            ];
            if let Some((_, d)) = s.docs.iter().find(|(n, _)| n == "desc") {
                pairs.push(("documentation", Json::str(d.clone())));
            }
            Json::obj(pairs)
        };
        let mut items: Vec<Json> = Vec::new();

        // The analysis may be from a file that does not parse right now.
        let index = a.index.as_ref();
        let def = index.and_then(|i| i.enclosing(line).1);

        if before.ends_with('@') || before.ends_with("@this.") {
            if let (Some(d), Some(i)) = (def, index) {
                // Inherited members too, with the base's type arguments.
                items.extend(analysis::typed_members(d, i, &a.linked, &[], &|t, _| t.to_string()).iter().filter(|(m, _)| !m.name.starts_with("__")).map(|(m, _)| item(m)));
            }
            if before.ends_with('@') {
                items.push(Json::obj(vec![("label", Json::str("this")), ("kind", Json::num(14))]));
            }
            return Json::Arr(items);
        }
        // `Player { N|`: the fields of the def that are not set yet.
        let prefix: String = {
            let earlier: Vec<&str> = text.split('\n').take(line - 1).collect();
            let mut p = earlier.join("\n");
            if line > 1 {
                p.push('\n');
            }
            p.push_str(before);
            p
        };
        if let Some((chain, set)) = initializer_at(&prefix) {
            if let Some((ctx, d, args)) = chain_def(&a, &chain) {
                let inside = def.map(|here| analysis::all_members(here, index.unwrap_or(ctx), &a.linked).iter().map(|m| m.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
                for (f, _) in analysis::typed_members(d, ctx, &a.linked, &args, &|t, _| t.to_string()) {
                    if f.kind == SymKind::Field && !roblox::is_read_only(&f) && !set.contains(&f.name) && (!analysis::is_private(&f) || inside.contains(&f.name)) {
                        let mut entry = item(&f);
                        if let Json::Obj(pairs) = &mut entry {
                            pairs.push(("insertText".into(), Json::str(format!("{} = ", f.name))));
                        }
                        items.push(entry);
                    }
                }
                return Json::Arr(items);
            }
        }
        if let Some(owner_text) = before.strip_suffix("::") {
            let owner: Vec<&str> = owner_text.rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).next().unwrap_or("").split('.').collect();
            let enum_sym = match owner.as_slice() {
                [alias, name] if index.and_then(|i| i.roblox_enum(alias, name)).is_some() => index.and_then(|i| i.roblox_enum(alias, name)),
                [alias, name] => a.linked.get(*alias).and_then(|l| l.find(name)),
                [name] => index.and_then(|i| i.find(name)),
                _ => None,
            };
            if let Some(e) = enum_sym {
                items.extend(e.children.iter().map(item));
            }
            return Json::Arr(items);
        }
        if let Some(owner_text) = before.strip_suffix('.') {
            let segments = member_chain(owner_text);
            if let [only] = segments.as_slice() {
                if let (Some(api), "Enum", true) = (index.and_then(|i| i.roblox.as_deref()), only.as_str(), index.map(|i| i.find("Enum").is_none()).unwrap_or(false)) {
                    for e in api.enums() {
                        let mut short = e.clone();
                        short.name = e.name.trim_start_matches("Enum.").to_string();
                        items.push(item(&short));
                    }
                    return Json::Arr(items);
                }
                if let Some(linked) = a.linked.get(only.as_str()) {
                    items.extend(linked.symbols.iter().filter(|s| s.exported).map(item));
                    return Json::Arr(items);
                }
            }
            // `Remotes.BuyItem.`: what this side can do with the message.
            if let [alias, message] = segments.as_slice() {
                if let Some(d) = a.linked.get(alias.as_str()).and_then(|l| crate::flare::message_methods(l, message)) {
                    let side = index.map(|i| i.side).unwrap_or("");
                    items.extend(d.children.iter().filter(|m| side.is_empty() || crate::flare::side_of(m) == Some(side)).map(item));
                    return Json::Arr(items);
                }
            }
            if let Some((ty, from)) = segments_type(&a, line, &segments) {
                let ty = analysis::strip_optional(&ty);
                if let Some((ctx, d)) = analysis::def_in_context(&a, &ty, &from) {
                    let args = crate::types::split_type(&ty).1;
                    // `!private` members only show inside the def (or a def that inherits them).
                    let inside = def.map(|here| analysis::all_members(here, index.unwrap_or(ctx), &a.linked).iter().map(|m| m.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
                    items.extend(
                        analysis::typed_members(d, ctx, &a.linked, &args, &|t, _| t.to_string())
                            .iter()
                            .filter(|(m, _)| !m.name.starts_with("__"))
                            .filter(|(m, _)| !analysis::is_private(m) || inside.contains(&m.name))
                            .map(|(m, _)| item(m)),
                    );
                }
            }
            return Json::Arr(items);
        }

        let partial: String = line_text.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<Vec<_>>().into_iter().rev().collect();
        let partial_lower = partial.to_lowercase();
        for k in analysis::KEYWORDS {
            if partial.is_empty() || k.to_lowercase().starts_with(&partial_lower) {
                items.push(Json::obj(vec![("label", Json::str(*k)), ("kind", Json::num(14))]));
            }
        }
        // Every built-in type, so `f` offers f16/f32/f64 and `u` the unsigned ones.
        for (t, detail) in [
            ("i8", "whole number, -128 .. 127"),
            ("i16", "whole number, -32768 .. 32767"),
            ("i32", "whole number, 32 bits"),
            ("i64", "whole number, 64 bits"),
            ("u8", "unsigned whole number, 0 .. 255"),
            ("u16", "unsigned whole number, 0 .. 65535"),
            ("u32", "unsigned whole number, 0 .. 4294967295"),
            ("u64", "unsigned whole number, 64 bits"),
            ("f16", "half-precision float (largest 65504)"),
            ("f32", "single-precision float"),
            ("f64", "double-precision float (same as float)"),
            ("optional", "optional<T>: a T or null"),
            ("func", "any function value"),
        ] {
            if !analysis::KEYWORDS.contains(&t) && (partial.is_empty() || t.starts_with(&partial_lower)) {
                items.push(Json::obj(vec![("label", Json::str(t)), ("kind", Json::num(25.0)), ("detail", Json::str(detail))]));
            }
        }
        for (name, sig, doc) in analysis::BUILTINS {
            if partial.is_empty() || name.to_lowercase().starts_with(&partial_lower) {
                items.push(Json::obj(vec![
                    ("label", Json::str(*name)),
                    ("kind", Json::num(3)),
                    ("detail", Json::str(*sig)),
                    ("documentation", Json::str(*doc)),
                ]));
            }
        }
        if let Some(index) = index {
            items.extend(index.symbols.iter().map(item));
            let mut seen = std::collections::HashSet::new();
            for l in analysis::locals(&a, line).into_iter().rev() {
                if seen.insert(l.name.clone()) {
                    items.push(item(&l));
                }
            }
            items.extend(auto_imports(&path, text, index, self.root.as_deref()));
            if let Some(api) = index.roblox.as_deref() {
                items.extend(roblox_names(api, text, index, &partial_lower));
            }
        }
        Json::Arr(items)
    }

    /// `link "./units.clp"` and `link @clpp.text`: the path is underlined and
    /// opens with Ctrl+click, but only when the link works (the file exists,
    /// the module is known). Standard modules open their tutorial page.
    fn document_links(&self, params: &Json) -> Json {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let path = uri_to_path(&uri);
        let Some((_, text)) = self.docs.get(&key(&path)) else { return Json::Arr(Vec::new()) };
        Json::Arr(link_targets(&path, text).into_iter().map(|(line, col, len, target)| {
            Json::obj(vec![("range", range(line, col, len)), ("target", Json::str(target))])
        }).collect())
    }

    /// Format Document: one edit that replaces the whole text, or none when
    /// the file is already formatted or does not parse.
    fn formatting(&self, params: &Json) -> Json {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let Some((_, text)) = self.docs.get(&key(&uri_to_path(&uri))) else { return Json::Arr(Vec::new()) };
        if crate::flare::is_contract(&uri_to_path(&uri)) {
            return Json::Arr(Vec::new());
        }
        let tab = params.get("options").get("tabSize").as_usize().unwrap_or(4).max(1);
        let spaces = !matches!(params.get("options").get("insertSpaces"), Json::Bool(false));
        let options = crate::fmt::Options { indent: if spaces { " ".repeat(tab) } else { "\t".into() } };
        let folder = uri_to_path(&uri).parent().map(|d| d.to_path_buf());
        match crate::macros::in_dir(folder.as_deref(), || crate::fmt::format(text, &options)) {
            Ok(formatted) if &formatted != text => {
                let lines = text.split('\n').count();
                Json::Arr(vec![Json::obj(vec![
                    (
                        "range",
                        Json::obj(vec![
                            ("start", Json::obj(vec![("line", Json::num(0)), ("character", Json::num(0))])),
                            ("end", Json::obj(vec![("line", Json::num(lines as f64)), ("character", Json::num(0))])),
                        ]),
                    ),
                    ("newText", Json::str(formatted)),
                ])])
            }
            _ => Json::Arr(Vec::new()),
        }
    }

    /// Handles one message; returns the messages to send back.
    pub fn handle(&mut self, msg: &Json) -> (Vec<Json>, bool) {
        let method = msg.get("method").as_str().unwrap_or("");
        let id = msg.get("id").clone();
        let params = msg.get("params");
        let mut out = Vec::new();
        let reply = |result: Json| {
            Json::obj(vec![("jsonrpc", Json::str("2.0")), ("id", id.clone()), ("result", result)])
        };
        if method == "initialize" {
            let uri = params.get("rootUri").as_str().map(String::from).or_else(|| params.get("workspaceFolders").at(0).get("uri").as_str().map(String::from));
            self.root = uri.map(|u| uri_to_path(&u)).filter(|p| p.is_dir());
        }
        match method {
            "initialize" => out.push(reply(Json::obj(vec![
                (
                    "capabilities",
                    Json::obj(vec![
                        ("textDocumentSync", Json::num(1)),
                        ("hoverProvider", Json::Bool(true)),
                        ("definitionProvider", Json::Bool(true)),
                        ("documentLinkProvider", Json::obj(vec![("resolveProvider", Json::Bool(false))])),
                        ("documentSymbolProvider", Json::Bool(true)),
                        ("documentFormattingProvider", Json::Bool(true)),
                        ("referencesProvider", Json::Bool(true)),
                        ("renameProvider", Json::obj(vec![("prepareProvider", Json::Bool(true))])),
                        (
                            "signatureHelpProvider",
                            Json::obj(vec![
                                ("triggerCharacters", Json::Arr(vec![Json::str("("), Json::str(",")])),
                                ("retriggerCharacters", Json::Arr(vec![Json::str(",")])),
                            ]),
                        ),
                        ("codeActionProvider", Json::obj(vec![("codeActionKinds", Json::Arr(vec![Json::str("quickfix")]))])),
                        ("inlayHintProvider", Json::Bool(true)),
                        (
                            "completionProvider",
                            Json::obj(vec![(
                                "triggerCharacters",
                                Json::Arr(vec![Json::str("."), Json::str("@"), Json::str(":")]),
                            )]),
                        ),
                    ]),
                ),
                ("serverInfo", Json::obj(vec![("name", Json::str("clpp-boot")), ("version", Json::str(env!("CARGO_PKG_VERSION")))])),
            ]))),
            "shutdown" => {
                self.shutting_down = true;
                out.push(reply(Json::Null));
            }
            "exit" => return (out, true),
            "textDocument/didOpen" => {
                let doc = params.get("textDocument");
                let uri = doc.get("uri").as_str().unwrap_or("").to_string();
                let text = doc.get("text").as_str().unwrap_or("").to_string();
                self.docs.insert(key(&uri_to_path(&uri)), (uri.clone(), text));
                out.extend(self.refresh_all());
            }
            "textDocument/didChange" => {
                let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
                if let Some(text) = params.get("contentChanges").at(0).get("text").as_str() {
                    self.docs.insert(key(&uri_to_path(&uri)), (uri.clone(), text.to_string()));
                }
                // A change can fix or break files that link this one.
                out.extend(self.refresh_all());
            }
            "textDocument/didClose" => {
                let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
                self.docs.remove(&key(&uri_to_path(&uri)));
                out.push(Json::obj(vec![
                    ("jsonrpc", Json::str("2.0")),
                    ("method", Json::str("textDocument/publishDiagnostics")),
                    ("params", Json::obj(vec![("uri", Json::str(uri)), ("diagnostics", Json::Arr(Vec::new()))])),
                ]));
            }
            "textDocument/hover" => out.push(reply(self.hover(params))),
            "textDocument/definition" => out.push(reply(self.definition(params))),
            "textDocument/documentLink" => out.push(reply(self.document_links(params))),
            "textDocument/documentSymbol" => out.push(reply(self.symbols(params))),
            "textDocument/completion" => out.push(reply(self.completion(params))),
            "textDocument/formatting" => out.push(reply(self.formatting(params))),
            "textDocument/references" => out.push(reply(self.references(params))),
            "textDocument/prepareRename" => out.push(reply(self.prepare_rename(params))),
            "textDocument/rename" => out.push(reply(self.rename(params))),
            "textDocument/signatureHelp" => out.push(reply(self.signature_help(params))),
            "textDocument/codeAction" => out.push(reply(self.code_actions(params))),
            "textDocument/inlayHint" => out.push(reply(self.inlay_hints(params))),
            _ => {
                if !id.is_null() {
                    out.push(Json::obj(vec![
                        ("jsonrpc", Json::str("2.0")),
                        ("id", id.clone()),
                        (
                            "error",
                            Json::obj(vec![("code", Json::num(-32601)), ("message", Json::str(format!("method not found: {}", method)))]),
                        ),
                    ]));
                }
            }
        }
        (out, false)
    }

    fn refresh_all(&self) -> Vec<Json> {
        let uris: Vec<String> = self.docs.values().map(|(u, _)| u.clone()).collect();
        uris.iter().map(|u| self.diagnostics(u)).collect()
    }
}

pub(crate) fn read_message(input: &mut impl BufRead) -> Option<Json> {
    let mut length = None;
    loop {
        let mut header = String::new();
        if input.read_line(&mut header).ok()? == 0 {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some(v) = header.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0u8; length?];
    input.read_exact(&mut body).ok()?;
    json::parse(&String::from_utf8_lossy(&body)).ok()
}

pub(crate) fn write_message(output: &mut impl Write, msg: &Json) {
    let body = msg.to_text();
    let _ = write!(output, "Content-Length: {}\r\n\r\n{}", body.len(), body);
    let _ = output.flush();
}

pub fn run() -> i32 {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut server = Server::new();
    while let Some(msg) = read_message(&mut input) {
        let (replies, exit) = server.handle(&msg);
        for r in &replies {
            write_message(&mut output, r);
        }
        if exit {
            return if server.shutting_down { 0 } else { 1 };
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::initializer_at;

    #[test]
    fn field_positions_in_initializers() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let at = |p: &str| initializer_at(p);
        assert_eq!(at("auto player = Player {
    "), Some((names(&["Player"]), names(&[]))));
        assert_eq!(at("Player p = Player { Name = \"A, b\", "), Some((names(&["Player"]), names(&["Name"]))));
        assert_eq!(at("x = Shapes.Shape {
    Size = f(1, 2)
    "), Some((names(&["Shapes.Shape"]), names(&["Size"]))));
        // After `=` a value goes there, not a field name.
        assert_eq!(at("Player p = Player { Name = "), None);
        // Blocks and calls are not initializers.
        assert_eq!(at("if (x) {
    "), None);
        assert_eq!(at("post("), None);
        assert_eq!(at("auto p = Player { << note {
    "), Some((names(&["Player"]), names(&[]))));
        // The type comes from the declaration.
        assert_eq!(at("Player p = {
    "), Some((names(&["Player"]), names(&[]))));
        assert_eq!(at("Box<number> count = { "), Some((names(&["Box<number>"]), names(&[]))));
        assert_eq!(at("optional<Geo.Vec2> v = { X = 1, "), Some((names(&["optional<Geo.Vec2>"]), names(&["X"]))));
        assert_eq!(at("    Inventory Bag = { "), Some((names(&["Inventory"]), names(&[]))));
        // A field set inside another initializer.
        assert_eq!(at("Player p = { Name = \"A\", Pos = { "), Some((names(&["Player", "Pos"]), names(&[]))));
        assert_eq!(at("Player p = Player {
    Pos = {
        X = 1
        "), Some((names(&["Player", "Pos"]), names(&["X"]))));
        assert_eq!(at("auto p = { "), None);
        assert_eq!(at("if (a == { "), None);
    }

    #[test]
    fn member_chains() {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::member_chain("post(p.Bag"), v(&["p", "Bag"]));
        assert_eq!(super::member_chain("    @Bag"), v(&["@Bag"]));
        assert_eq!(super::member_chain("x = q.Make(1, f(2))"), v(&["q", "Make(1, f(2))"]));
        assert_eq!(super::member_chain("post(party[i + 1]"), v(&["party[i + 1]"]));
    }

    /// End to end: open a document, ask for completion where `|` is, and
    /// return the labels. The document lives in tests/golden so its links to
    /// lib/ files resolve from disk.
    fn complete(text_with_cursor: &str) -> Vec<String> {
        use crate::json::{self, Json};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tests").join("golden").join("lsp_probe.clp");
        let uri = super::path_to_uri(&root);
        let cursor = text_with_cursor.find('|').expect("cursor marker");
        let text = text_with_cursor.replacen('|', "", 1);
        let before = &text[..cursor];
        let line = before.matches('\n').count();
        let character = before.rsplit('\n').next().unwrap_or("").encode_utf16().count();
        let mut server = super::Server::new();
        let open = Json::obj(vec![
            ("jsonrpc", Json::str("2.0")),
            ("method", Json::str("textDocument/didOpen")),
            ("params", Json::obj(vec![("textDocument", Json::obj(vec![("uri", Json::str(uri.clone())), ("languageId", Json::str("clpp")), ("version", Json::num(1.0)), ("text", Json::str(text.clone()))]))])),
        ]);
        server.handle(&open);
        let request = json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"textDocument/completion","params":{{"textDocument":{{"uri":{}}},"position":{{"line":{},"character":{}}}}}}}"#,
            Json::str(uri).to_text(),
            line,
            character
        ))
        .unwrap();
        let (replies, _) = server.handle(&request);
        let reply = replies.iter().find(|r| r.get("id").as_usize() == Some(7)).expect("completion reply");
        let mut labels = Vec::new();
        let mut i = 0;
        loop {
            let item = reply.get("result").at(i);
            match item.get("label").as_str() {
                Some(l) => labels.push(l.to_string()),
                None => break,
            }
            i += 1;
        }
        labels
    }

    const MAGE: &str = "def Entity {
    string Name
    number Health = 100
    array<string> Log = {}
}

def Mage:Entity {
    number Mana = 50

    void Hit(number damage) {
        if (@Mana >= damage) {
            @Mana -= damage
        }
    }
}

enum class Mode { Calm, Angry }
def Wizard = Mage
";

    fn has(labels: &[String], want: &[&str], case: &str) {
        for w in want {
            assert!(labels.iter().any(|l| l == w), "{}: '{}' missing from {:?}", case, w, labels);
        }
    }

    fn lacks(labels: &[String], unwanted: &[&str], case: &str) {
        for w in unwanted {
            assert!(!labels.iter().any(|l| l == w), "{}: '{}' should not be offered, got {:?}", case, w, labels);
        }
    }

    #[test]
    fn completion_offers_link_names() {
        // Typing in a def body: the alias of a link is offered.
        let labels = complete("link \"./lib/heroes.clp\" as Heroes\n\ndef Box {\n    H|\n}\n");
        has(&labels, &["Heroes"], "link alias in a def body");
    }

    #[test]
    fn completion_in_object_construction() {
        // The screenshot case: inherited fields included.
        let l = complete(&format!("{}Mage mage = Mage {{\n    M|\n}}\n", MAGE));
        has(&l, &["Mana", "Health", "Name", "Log"], "Mage {");
        lacks(&l, &["Hit", "mage"], "Mage {");
        // Fields already set are not offered again.
        let l = complete(&format!("{}Mage m = Mage {{ Mana = 1, |\n", MAGE));
        has(&l, &["Health", "Name"], "after Mana");
        lacks(&l, &["Mana"], "after Mana");
        // Target-typed literal.
        let l = complete(&format!("{}Mage m = {{ |\n", MAGE));
        has(&l, &["Mana", "Health"], "Mage m = {");
        // Through an alias.
        let l = complete(&format!("{}Wizard w = {{ |\n", MAGE));
        has(&l, &["Mana", "Health"], "Wizard w = {");
        let l = complete(&format!("{}auto w = Wizard {{ |\n", MAGE));
        has(&l, &["Mana", "Health"], "Wizard {");
        // A value goes after '=': no field names there.
        let l = complete(&format!("{}Mage m = Mage {{ Mana = |\n", MAGE));
        lacks(&l, &["Health"], "after '='");
    }

    #[test]
    fn completion_of_names_bound_by_a_match_case() {
        let src = "enum class Shape { Circle(float radius), Rect(float width, float height) }\nShape s = Shape::Circle(1.0)\nmatch (s) {\n    Shape::Circle(radius) => {\n        post(r|)\n    }\n    Shape::Rect(width, height) => post(width)\n}\n";
        let l = complete(src);
        has(&l, &["radius"], "inside the Circle case");
        lacks(&l, &["width", "height"], "names of the next case");
    }

    #[test]
    fn completion_of_members() {
        let l = complete(&format!("{}Mage mage = {{}}\nmage.|\n", MAGE));
        has(&l, &["Mana", "Hit", "Name", "Health"], "mage.");
        let l = complete(&format!("{}Wizard w = {{}}\nw.|\n", MAGE));
        has(&l, &["Mana", "Hit"], "alias w.");
        let l = complete(&format!("{}Mode m = Mode::|\n", MAGE));
        has(&l, &["Calm", "Angry"], "Mode::");
        let l = complete("def Mage { number Mana\n void Hit() {\n  @|\n }\n}\n");
        has(&l, &["Mana", "Hit"], "@");
    }

    const MOVEMENT: &str = "link \"./lib/movement/settings.clp\" as Settings
link \"./lib/movement/types.clp\" as Types
link @clpp.math as Math
";

    #[test]
    fn completion_across_links() {
        let l = complete(&format!("{}Types.|\n", MOVEMENT));
        has(&l, &["Vec3", "Context", "Raycast", "Round", "HumanoidState"], "Types.");
        // Members of the table the module returns.
        let l = complete(&format!("{}post(Settings.|)\n", MOVEMENT));
        has(&l, &["WalkSpeed", "DashCooldown", "DashingAttribute"], "Settings.");
        let l = complete(&format!("{}Types.HumanoidState s = Types.HumanoidState::|\n", MOVEMENT));
        has(&l, &["Running", "Freefall", "Dead"], "linked enum ::");
        let l = complete(&format!("{}post(Math.|)\n", MOVEMENT));
        has(&l, &["sqrt", "huge", "clamp"], "Math.");
        let l = complete(&format!("{}Types.Wall w = Types.Wall {{ |\n", MOVEMENT));
        has(&l, &["Name", "Point", "Normal"], "linked def {");
        let l = complete(&format!("{}Types.Wall w = {{ Point = {{ |\n", MOVEMENT));
        has(&l, &["X", "Y", "Z"], "nested initializer");
        lacks(&l, &["Normal"], "nested initializer");
        let l = complete(&format!("{}def V = Types.Vec3\nV v = {{ |\n", MOVEMENT));
        has(&l, &["X", "Y", "Z"], "alias of a linked def");
    }

    #[test]
    fn private_members_only_inside_the_def() {
        let vault = "def Vault {
    string Label
    !private number Pin = 1
    !private bool Check() {
        return true
    }
    void Use() {
        @|
    }
}
";
        let l = complete(vault);
        has(&l, &["Pin", "Check", "Label"], "inside the def");
        let l = complete("def Vault {
    string Label
    !private number Pin = 1
}
Vault v = {}
v.|
");
        has(&l, &["Label"], "outside the def");
        lacks(&l, &["Pin"], "outside the def");
        let l = complete("def Vault {
    string Label
    !private number Pin = 1
}
Vault v = { |
");
        lacks(&l, &["Pin"], "initializer outside the def");
        let l = complete("f|
");
        has(&l, &["f32", "f16", "f64", "float"], "number types");
    }

    #[test]
    fn completion_in_programs_like_a_developer_writes() {
        let errors = "def ParseError {
    string Message
    number Position
}
";
        // The binding of a typed catch has the def's members.
        let l = complete(&format!("{}try {{
    post(1)
}} catch (ParseError e) {{
    post(e.|)
}}
", errors));
        has(&l, &["Message", "Position"], "typed catch binding");
        // An untyped catch binding is the message text: no def members.
        let l = complete(&format!("{}try {{
    post(1)
}} catch (e) {{
    post(e.|)
}}
", errors));
        lacks(&l, &["Message", "Position"], "untyped catch binding");
        // Loop variable typed with a def of a linked file.
        let l = complete(&format!("{}array<Types.Wall> walls = {{}}
for (Types.Wall w in walls) {{
    post(w.Normal.|)
}}
", MOVEMENT));
        has(&l, &["X", "Dot", "Flat"], "field of a loop variable");
        // A generic def: the field has the type argument.
        let l = complete("def Box<T> {
    T Value
}
def Gem {
    number Carats
}
Box<Gem> b = {}
post(b.Value.|)
");
        has(&l, &["Carats"], "type argument member");
        // Inside a lambda passed as an argument.
        let l = complete(&format!("{}void Each(array<Types.Wall> walls, auto f) {{
}}
Each({{}}, func (Types.Wall w) -> void {{
    post(w.|)
}})
", MOVEMENT));
        has(&l, &["Normal", "Point"], "lambda argument parameter");
        // A variable typed with a func alias completes like any local.
        let l = complete("def Handler = func
Handler h = null
h|
");
        has(&l, &["h", "Handler"], "func alias in scope");
    }

    #[test]
    fn completion_in_chains_and_scopes() {
        let l = complete(&format!("{}Types.Context ctx = {{}}\nctx.Root.|\n", MOVEMENT));
        has(&l, &["Position", "Look", "Velocity", "Right"], "ctx.Root.");
        let l = complete(&format!("{}Types.Context ctx = {{}}\npost(ctx.Root.Right().|)\n", MOVEMENT));
        has(&l, &["X", "Flat", "Magnitude"], "method result chain");
        let l = complete(&format!("{}Types.Context ctx = {{}}\npost(ctx.Humanoid.MoveDirection.Flat().|)\n", MOVEMENT));
        has(&l, &["Dot", "Z"], "long chain");
        let l = complete(&format!("{}optional<Types.Vec3> m = null\nif (m != null) {{\n    post(m.|)\n}}\n", MOVEMENT));
        has(&l, &["X", "Magnitude"], "optional narrowed");
        let l = complete(&format!("{}auto f = func(Types.Context c) -> void {{\n    c.|\n}}\n", MOVEMENT));
        has(&l, &["Humanoid", "Dashing", "Heartbeat"], "lambda parameter");
        let l = complete(&format!("{}array<Types.Wall> walls = {{}}\nfor (Types.Wall w in walls) {{\n    post(w.|)\n}}\n", MOVEMENT));
        has(&l, &["Normal", "Point"], "loop variable");
        let l = complete(&format!("{}void F(Types.Context ctx) {{\n    Types.Vec3 v = ctx.Root.Look\n    post(v.|)\n}}\n", MOVEMENT));
        has(&l, &["Dot", "X"], "local in function");
    }
}


// ================================================================ auto-import

/// 0-based line where a new `link` goes: after the last `link`, else after
/// the `!as` directive, else at the top.
fn link_line(text: &str) -> usize {
    let lines: Vec<&str> = text.split('\n').collect();
    if let Some(last) = lines.iter().rposition(|l| l.trim_start().starts_with("link ")) {
        return last + 1;
    }
    // After `!as Name` and the directives of Cluaupp (`!server`), which must
    // stay above the code.
    let mut after = 0;
    let mut in_block = false;
    for (i, raw) in lines.iter().enumerate() {
        let l = raw.trim();
        let closes = l.contains("]>>") || l.contains("}>>");
        if in_block {
            in_block = !closes;
        } else if l.starts_with("<<[") || l.starts_with("<<{") {
            in_block = !closes;
        } else if l.starts_with("!as ") || roblox::is_directive(l) {
            after = i + 1;
        } else if !l.is_empty() && !l.starts_with("<<") {
            break;
        }
    }
    after
}

/// Classes, data types, `Workspace` and `Enum`, and the services that are not
/// linked yet (choosing one adds its link).
fn roblox_names(api: &roblox::Api, text: &str, index: &analysis::FileIndex, partial: &str) -> Vec<Json> {
    let mut items = Vec::new();
    let fits = |name: &str| name.to_lowercase().starts_with(partial);
    let line = link_line(text);
    let mut services = std::collections::HashSet::new();
    for name in api.links() {
        let alias = roblox::default_alias(name);
        // `Workspace` is already there without a link.
        if !fits(&alias) || index.find(&alias).is_some() || api.value(&alias).is_some() {
            continue;
        }
        let statement = format!("link @roblox.{} as {}", name, alias);
        if index.links.iter().any(|l| roblox::link_name(&l.target.to_string_lossy()) == Some(name)) {
            continue;
        }
        items.push(Json::obj(vec![
            ("label", Json::str(alias.clone())),
            ("kind", Json::num(9.0)),
            ("detail", Json::str(format!("{} (adds the link)", statement))),
            ("sortText", Json::str(format!("~{}", alias))),
            ("additionalTextEdits", link_edit(line, &statement)),
        ]));
        services.insert(alias);
    }
    let mut add = |name: &str, kind: SymKind, detail: &str| {
        items.push(Json::obj(vec![
            ("label", Json::str(name)),
            ("kind", Json::num(completion_kind(kind))),
            ("detail", Json::str(detail)),
            ("sortText", Json::str(format!("~{}", name))),
        ]));
    };
    for s in api.values().filter(|s| s.kind == SymKind::Variable && api.find(&s.name).map(|d| !d.signature.starts_with("final ")).unwrap_or(true)) {
        if fits(&s.name) && index.find(&s.name).is_none() {
            add(&s.name, SymKind::Variable, &s.signature);
        }
    }
    if fits("Enum") && index.find("Enum").is_none() {
        add("Enum", SymKind::Module, "the enums of Roblox: Enum.Material::Neon");
    }
    for s in api.types() {
        if fits(&s.name) && index.find(&s.name).is_none() && !services.contains(&s.name) && api.value(&s.name).map(|v| v.signature.starts_with("def ")).unwrap_or(true) {
            add(&s.name, SymKind::Def, &s.signature);
        }
    }
    items
}

fn link_edit(line: usize, link: &str) -> Json {
    let at = Json::obj(vec![("line", Json::num(line as f64)), ("character", Json::num(0.0))]);
    Json::Arr(vec![Json::obj(vec![
        ("range", Json::obj(vec![("start", at.clone()), ("end", at)])),
        ("newText", Json::str(format!("{}\n", link))),
    ])])
}

/// `heroes` -> `Heroes`, `my-lib` -> `My_lib`: a valid alias for a file.
fn alias_for(stem: &str) -> String {
    let mut out: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        out.insert(0, 'M');
    }
    let mut chars = out.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => out,
    }
}

fn contract_completion(path: &Path, text: &str, line: usize, col: usize) -> Json {
    let mut before: String = text.split('\n').take(line - 1).map(|l| format!("{}\n", l)).collect();
    before.extend(text.split('\n').nth(line - 1).unwrap_or("").chars().take(col - 1));
    let api = match roblox::project_of(path) {
        roblox::Project::Loaded(api) => Some(api),
        _ => None,
    };
    let offers = crate::flare::offers(&before, text, api.as_deref());
    Json::Arr(
        offers
            .into_iter()
            .map(|(label, kind, detail, insert)| {
                let mut pairs = vec![("label", Json::str(label)), ("kind", Json::num(kind)), ("detail", Json::str(detail))];
                if let Some(insert) = insert {
                    pairs.push(("insertText", Json::str(insert)));
                }
                Json::obj(pairs)
            })
            .collect(),
    )
}

/// `.clp` and `.flare` files under `dir` (a few levels deep, skipping build and hidden
/// folders), for the editor to offer as links.
fn workspace_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 || out.len() >= 200 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                workspace_files(&p, depth + 1, out);
            }
        } else if name.ends_with(".clp") || name.ends_with(".flare") {
            out.push(p);
        }
    }
}

/// Completion items that also add the `link` they need, like Luau's
/// auto-require: standard modules (`Math`), files of the project
/// (`Heroes`) and what those files export (`Hero` -> `Heroes.Hero`).
/// Where auto-imports look for files: the folder with clpp.toml, else the
/// folder the editor opened (when it holds the file), else the file's folder.
fn search_root(path: &Path, root: Option<&Path>) -> Option<PathBuf> {
    let dir = path.parent()?;
    if let Some(project) = crate::packages::project_root(dir) {
        return Some(project);
    }
    if let Some(root) = root {
        let root = analysis::clean_path(root);
        if analysis::clean_path(dir).starts_with(&root) {
            return Some(root);
        }
    }
    Some(dir.to_path_buf())
}

/// `link "..."` text from the folder `from` to `file`: "./lib/a.clp", "../Helps/Kinds.clp".
fn relative_link(from: &Path, file: &Path) -> String {
    let from = analysis::clean_path(from);
    let file = analysis::clean_path(file);
    let a: Vec<_> = from.components().collect();
    let b: Vec<_> = file.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x.as_os_str().to_string_lossy().to_lowercase() == y.as_os_str().to_string_lossy().to_lowercase()).count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..a.len() {
        parts.push("..".into());
    }
    for c in &b[common..] {
        parts.push(c.as_os_str().to_string_lossy().to_string());
    }
    let joined = parts.join("/");
    if joined.starts_with("..") {
        joined
    } else {
        format!("./{}", joined)
    }
}

fn auto_imports(path: &Path, text: &str, index: &analysis::FileIndex, root: Option<&Path>) -> Vec<Json> {
    let mut items = Vec::new();
    let line = link_line(text);
    let taken = |alias: &str| index.links.iter().any(|l| l.alias == alias) || index.find(alias).is_some();

    for (link, alias) in crate::stdlib::all_links() {
        let std_path = crate::stdlib::std_file(link);
        let linked = index.links.iter().any(|l| {
            (l.native && l.target == Path::new(link)) || std_path.as_ref().map(|p| crate::types::path_key(p) == crate::types::path_key(&l.target)).unwrap_or(false)
        });
        if linked || taken(alias) {
            continue;
        }
        let statement = format!("link {} as {}", link, alias);
        items.push(Json::obj(vec![
            ("label", Json::str(alias)),
            ("kind", Json::num(9.0)),
            ("detail", Json::str(format!("{} (adds the link)", statement))),
            ("sortText", Json::str(format!("~{}", alias))),
            ("additionalTextEdits", link_edit(line, &statement)),
        ]));
    }

    let Some(dir) = path.parent() else { return items };
    let Some(search) = search_root(path, root) else { return items };
    let mut files = Vec::new();
    workspace_files(&search, 0, &mut files);
    let me = analysis::clean_path(path);
    for (scanned, file) in files.iter().enumerate() {
        let target = analysis::clean_path(file);
        if target == me || index.links.iter().any(|l| analysis::clean_path(&l.target) == target) {
            continue;
        }
        let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else { continue };
        let alias = alias_for(stem);
        if taken(&alias) {
            continue;
        }
        let statement = format!("link \"{}\" as {}", relative_link(dir, file), alias);
        items.push(Json::obj(vec![
            ("label", Json::str(alias.clone())),
            ("kind", Json::num(9.0)),
            ("detail", Json::str(format!("{} (adds the link)", statement))),
            ("sortText", Json::str(format!("~{}", alias))),
            ("additionalTextEdits", link_edit(line, &statement)),
        ]));
        // What the file exports: offered by name, inserted as Alias.Name.
        if scanned >= 60 {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(file) else { continue };
        let exported = if crate::flare::is_contract(file) {
            crate::flare::read(file, &source, None).0
        } else {
            let Ok(tokens) = crate::lex::lex(&source, "<source>") else { continue };
            let Ok(program) = crate::macros::in_dir(file.parent(), || crate::parse::parse(tokens, "<source>", stem)) else { continue };
            analysis::build_index(file, &program, &source)
        };
        for sym in exported.symbols.iter().filter(|s| s.exported) {
            if !matches!(sym.kind, SymKind::Def | SymKind::Function | SymKind::Enum | SymKind::TypeAlias | SymKind::Interface) || index.find(&sym.name).is_some() {
                continue;
            }
            items.push(Json::obj(vec![
                ("label", Json::str(sym.name.clone())),
                ("kind", Json::num(completion_kind(sym.kind))),
                ("detail", Json::str(format!("{}.{}  ({})", alias, sym.name, statement))),
                ("insertText", Json::str(format!("{}.{}", alias, sym.name))),
                ("filterText", Json::str(sym.name.clone())),
                ("sortText", Json::str(format!("~{}", sym.name))),
                ("additionalTextEdits", link_edit(line, &statement)),
            ]));
        }
    }
    items
}

#[cfg(test)]
mod auto_import_tests {
    use super::*;

    fn items_for(text: &str) -> Vec<Json> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tests").join("golden").join("lsp_probe.clp");
        let tokens = crate::lex::lex(text, "<source>").unwrap();
        let program = crate::parse::parse(tokens, "<source>", "lsp_probe").unwrap();
        let index = analysis::build_index(&path, &program, text);
        auto_imports(&path, text, &index, None)
    }

    fn find<'a>(items: &'a [Json], label: &str) -> Option<&'a Json> {
        items.iter().find(|i| i.get("label").as_str() == Some(label))
    }

    fn edit_text(item: &Json) -> (usize, String) {
        let edit = item.get("additionalTextEdits").at(0);
        (edit.get("range").get("start").get("line").as_usize().unwrap(), edit.get("newText").as_str().unwrap().to_string())
    }

    #[test]
    fn standard_modules_add_their_link() {
        let items = items_for("post(1)\n");
        let math = find(&items, "Math").expect("Math offered");
        assert_eq!(edit_text(math), (0, "link @clpp.math as Math\n".to_string()));
        // Already linked: not offered again.
        let items = items_for("link @clpp.math as Math\npost(Math.pi)\n");
        assert!(find(&items, "Math").is_none());
        let text = find(&items, "Text").expect("Text offered");
        assert_eq!(edit_text(text), (1, "link @clpp.text as Text\n".to_string()));
    }

    #[test]
    fn std_modules_written_in_clpp_are_offered_too() {
        let items = items_for("post(1)\n");
        let vec = find(&items, "Vec").expect("Vec offered");
        assert_eq!(edit_text(vec), (0, "link @clpp.vec as Vec\n".to_string()));
        // Linked (it is a file, std/vec.clp): not offered again.
        let items = items_for("link @clpp.vec as Vec\npost(1)\n");
        assert!(find(&items, "Vec").is_none());
    }

    #[test]
    fn link_goes_after_the_directive_and_existing_links() {
        assert_eq!(link_line("!as Game\n\npost(1)\n"), 1);
        assert_eq!(link_line("<< note\nlink \"./a.clp\" as A\nlink @clpp.math as Math\n\npost(1)\n"), 3);
        assert_eq!(link_line("post(1)\n"), 0);
    }

    #[test]
    fn project_files_and_their_exports() {
        let items = items_for("post(1)\n");
        let heroes = find(&items, "Heroes").expect("heroes.clp offered");
        assert_eq!(edit_text(heroes).1, "link \"./lib/heroes.clp\" as Heroes\n");
        let hero = find(&items, "Hero").expect("exported def offered");
        assert_eq!(hero.get("insertText").as_str(), Some("Heroes.Hero"));
        assert_eq!(edit_text(hero).1, "link \"./lib/heroes.clp\" as Heroes\n");
        // A file that is already linked is not offered again.
        let items = items_for("link \"./lib/heroes.clp\" as Heroes\npost(1)\n");
        assert!(find(&items, "Heroes").is_none());
        assert!(find(&items, "Hero").is_none());
    }

    #[test]
    fn links_to_sibling_folders_go_up() {
        let base = Path::new("C:/game/Mains");
        assert_eq!(relative_link(base, Path::new("C:/game/Helps/Kinds.clp")), "../Helps/Kinds.clp");
        assert_eq!(relative_link(base, Path::new("C:/game/Mains/lib/a.clp")), "./lib/a.clp");
        assert_eq!(relative_link(base, Path::new("C:/game/Mains/b.clp")), "./b.clp");
    }

    #[test]
    fn files_of_the_opened_folder_are_offered() {
        // From tests/golden/lib/geometry, the folder opened is tests/golden:
        // heroes.clp is in a parent folder and needs "../".
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tests").join("golden");
        let path = golden.join("lib").join("geometry").join("probe.clp");
        let text = "post(1)\n";
        let tokens = crate::lex::lex(text, "<source>").unwrap();
        let program = crate::parse::parse(tokens, "<source>", "probe").unwrap();
        let index = analysis::build_index(&path, &program, text);
        let items = auto_imports(&path, text, &index, Some(&golden));
        let heroes = find(&items, "Heroes").expect("heroes.clp offered from a sibling folder");
        assert_eq!(edit_text(heroes).1, "link \"../heroes.clp\" as Heroes\n");
    }

    #[test]
    fn aliases_are_valid_names() {
        assert_eq!(alias_for("heroes"), "Heroes");
        assert_eq!(alias_for("my-lib"), "My_lib");
        assert_eq!(alias_for("2d"), "M2d");
    }
}

/// Tutorial page of a standard module, from the repository's docs when the
/// file sits inside it, else the published site.
fn module_page(link: &str, from: &Path) -> Option<String> {
    let page = match link {
        "@clpp.math" => "math.html",
        "@clpp.text" => "text.html",
        "@clpp.table" => "table_functions.html",
        "@clpp.fs" => "files.html",
        "@clpp.time" => "time.html",
        "@clpp.json" => "json.html",
        "@clpp.vec" => "vectors.html",
        "@clpp.collections" => "collections.html",
        "@clpp.tasks" => "tasks.html",
        other => match crate::stdlib::module_alias(other) {
            // The API reference page of the newer modules.
            Some((_, alias)) => return Some(module_page_api(alias, from)),
            None => return None,
        },
    };
    let mut dir = from.parent();
    while let Some(d) = dir {
        let local = d.join("docs").join("learn").join(page);
        if local.exists() {
            return Some(path_to_uri(&local));
        }
        dir = d.parent();
    }
    Some(format!("https://kartzrbx.github.io/CLpp/learn/{}", page))
}

/// (line, column, length, target) for every working `link` in the text.
fn link_targets(path: &Path, text: &str) -> Vec<(usize, usize, usize, String)> {
    let mut out = Vec::new();
    let dir = path.parent().unwrap_or(Path::new(""));
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("link ") else { continue };
        let indent = line.len() - trimmed.len();
        let start = indent + 5 + (rest.len() - rest.trim_start().len());
        let rest = rest.trim_start();
        let (written, target) = if let Some(quoted) = rest.strip_prefix('"') {
            let Some(end) = quoted.find('"') else { continue };
            let relative = &quoted[..end];
            let file = if crate::packages::is_package_link(relative) {
                match crate::packages::resolve(relative, dir) {
                    Ok(f) => f,
                    Err(_) => continue,
                }
            } else {
                analysis::clean_path(&dir.join(relative))
            };
            if !file.is_file() {
                continue;
            }
            (format!("\"{}\"", relative), path_to_uri(&file))
        } else {
            let name: String = rest.chars().take_while(|c| !c.is_whitespace() && *c != ';').collect();
            match module_page(&name, path) {
                Some(page) => (name, page),
                None => continue,
            }
        };
        let col = line[..start].chars().count() + 1;
        out.push((i + 1, col, written.chars().count(), target));
    }
    out
}

#[cfg(test)]
mod link_tests {
    use super::*;

    #[test]
    fn only_working_links_are_underlined() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tests").join("golden").join("lsp_probe.clp");
        let text = "link @clpp.text as Text\nlink @clpp.nope as Nope\nlink \"./lib/heroes.clp\" as Heroes\nlink \"./missing.clp\" as Missing\n  link @clpp.math\n";
        let links = link_targets(&path, text);
        assert_eq!(links.len(), 3, "{:?}", links);
        assert_eq!((links[0].0, links[0].1, links[0].2), (1, 6, 10));
        assert!(links[0].3.ends_with("docs/learn/text.html"), "{}", links[0].3);
        assert_eq!((links[1].0, links[1].1, links[1].2), (3, 6, 18));
        assert!(links[1].3.ends_with("tests/golden/lib/heroes.clp"), "{}", links[1].3);
        assert_eq!((links[2].0, links[2].1), (5, 8));
    }
}

fn module_page_api(alias: &str, from: &Path) -> String {
    let page = format!("api_{}.html", alias.to_lowercase());
    let mut dir = from.parent();
    while let Some(d) = dir {
        let local = d.join("docs").join("learn").join(&page);
        if local.exists() {
            return path_to_uri(&local);
        }
        dir = d.parent();
    }
    format!("https://kartzrbx.github.io/CLpp/learn/{}", page)
}
