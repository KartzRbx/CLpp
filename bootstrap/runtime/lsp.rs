//! Language server over stdio (JSON-RPC with Content-Length framing).
//!
//! `clpp-boot lsp` provides diagnostics, document symbols, hover with doc
//! comments, go to definition and completion.

use crate::analysis::{self, Analysis, Sym, SymKind};
use crate::json::{self, Json};
use crate::lex::Tk;
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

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
    let mut out = format!("```clpp\n{}\n```", sym.signature);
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
        Server { docs: HashMap::new(), good: std::cell::RefCell::new(HashMap::new()), shutting_down: false }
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
                    Json::obj(vec![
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
                    ])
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
        Json::Arr(index.symbols.iter().filter(|s| s.pos.line > 0).map(convert).collect())
    }

    fn completion(&self, params: &Json) -> Json {
        let (uri, line, col) = Self::position(params);
        let path = uri_to_path(&uri);
        let Some((_, text)) = self.docs.get(&key(&path)) else { return Json::Arr(Vec::new()) };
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
                items.extend(analysis::typed_members(d, i, &a.linked, &[], &|t, _| t.to_string()).iter().map(|(m, _)| item(m)));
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
                for (f, _) in analysis::typed_members(d, ctx, &a.linked, &args, &|t, _| t.to_string()) {
                    if f.kind == SymKind::Field && !set.contains(&f.name) {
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
                if let Some(linked) = a.linked.get(only.as_str()) {
                    items.extend(linked.symbols.iter().filter(|s| s.exported).map(item));
                    return Json::Arr(items);
                }
            }
            if let Some((ty, from)) = segments_type(&a, line, &segments) {
                let ty = analysis::strip_optional(&ty);
                if let Some((ctx, d)) = analysis::def_in_context(&a, &ty, &from) {
                    let args = crate::types::split_type(&ty).1;
                    items.extend(analysis::typed_members(d, ctx, &a.linked, &args, &|t, _| t.to_string()).iter().map(|(m, _)| item(m)));
                }
            }
            return Json::Arr(items);
        }

        for k in analysis::KEYWORDS {
            items.push(Json::obj(vec![("label", Json::str(*k)), ("kind", Json::num(14))]));
        }
        for (name, sig, doc) in analysis::BUILTINS {
            items.push(Json::obj(vec![
                ("label", Json::str(*name)),
                ("kind", Json::num(3)),
                ("detail", Json::str(*sig)),
                ("documentation", Json::str(*doc)),
            ]));
        }
        if let Some(index) = index {
            items.extend(index.symbols.iter().map(item));
            let mut seen = std::collections::HashSet::new();
            for l in analysis::locals(&a, line).into_iter().rev() {
                if seen.insert(l.name.clone()) {
                    items.push(item(&l));
                }
            }
        }
        Json::Arr(items)
    }

    /// Format Document: one edit that replaces the whole text, or none when
    /// the file is already formatted or does not parse.
    fn formatting(&self, params: &Json) -> Json {
        let uri = params.get("textDocument").get("uri").as_str().unwrap_or("").to_string();
        let Some((_, text)) = self.docs.get(&key(&uri_to_path(&uri))) else { return Json::Arr(Vec::new()) };
        let tab = params.get("options").get("tabSize").as_usize().unwrap_or(4).max(1);
        let spaces = !matches!(params.get("options").get("insertSpaces"), Json::Bool(false));
        let options = crate::fmt::Options { indent: if spaces { " ".repeat(tab) } else { "\t".into() } };
        match crate::fmt::format(text, &options) {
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
        match method {
            "initialize" => out.push(reply(Json::obj(vec![
                (
                    "capabilities",
                    Json::obj(vec![
                        ("textDocumentSync", Json::num(1)),
                        ("hoverProvider", Json::Bool(true)),
                        ("definitionProvider", Json::Bool(true)),
                        ("documentSymbolProvider", Json::Bool(true)),
                        ("documentFormattingProvider", Json::Bool(true)),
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
            "textDocument/documentSymbol" => out.push(reply(self.symbols(params))),
            "textDocument/completion" => out.push(reply(self.completion(params))),
            "textDocument/formatting" => out.push(reply(self.formatting(params))),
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

fn read_message(input: &mut impl BufRead) -> Option<Json> {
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

fn write_message(output: &mut impl Write, msg: &Json) {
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
}
