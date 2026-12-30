//! Static analysis shared by `clpp-boot check` and the language server:
//! diagnostics, a symbol index per file, and name resolution at a position.

use crate::ast::*;
use crate::lex::{self, Tk, Token};
use crate::parse;
use crate::roblox::{self, Api};
use std::collections::HashMap;
use std::rc::Rc;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Info = 3,
}

#[derive(Debug, Clone)]
pub struct Diag {
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub severity: Severity,
    pub message: String,
    /// What to change, shown under the error.
    pub help: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymKind {
    Function,
    Def,
    Field,
    Method,
    Enum,
    Variant,
    Variable,
    TypeAlias,
    Module,
    Param,
    Local,
    Builtin,
    /// `def Named = { string Describe() }`: a structural contract.
    Interface,
}

#[derive(Debug, Clone)]
pub struct Sym {
    pub name: String,
    pub kind: SymKind,
    pub pos: Pos,
    pub end_line: usize,
    pub signature: String,
    pub docs: Vec<(String, String)>,
    pub exported: bool,
    /// Parameter count for functions and methods.
    pub arity: Option<usize>,
    /// Declared type for variables, fields and parameters.
    pub ty: Option<String>,
    /// Fields and methods of a def, variants of an enum.
    pub children: Vec<Sym>,
    /// Parameter types of functions and methods, as written.
    pub params: Vec<String>,
    /// File that declares the symbol (for links: the linked file).
    pub path: PathBuf,
}

#[derive(Clone)]
pub struct Link {
    pub alias: String,
    pub target: PathBuf,
    pub native: bool,
    pub line: usize,
    pub pos: Pos,
}

#[derive(Clone)]
pub struct FileIndex {
    pub path: PathBuf,
    pub symbols: Vec<Sym>,
    pub links: Vec<Link>,
    /// The Roblox API, when the file belongs to a Cluaupp project. The file's
    /// own names come first.
    pub roblox: Option<std::sync::Arc<Api>>,
    /// "server" or "client" in a Cluaupp script that says so.
    pub side: &'static str,
}

#[derive(Clone)]
pub struct Analysis {
    pub path: PathBuf,
    pub tokens: Vec<Token>,
    pub program: Option<Program>,
    pub index: Option<FileIndex>,
    pub diags: Vec<Diag>,
    /// Indexes of linked files, keyed by alias.
    pub linked: HashMap<String, FileIndex>,
    /// Types worked out for `auto` declarations, keyed by the declared
    /// name's position, written as in this file (`Player`, `Shapes.Shape`).
    pub inferred: HashMap<(usize, usize), String>,
}

pub const BUILTINS: &[(&str, &str, &str)] = &[
    ("post", "void post(any value)", "Prints a value and a line break to standard output."),
    ("warn", "void warn(any value)", "Prints a warning to standard error."),
    ("report", "void report(string message)", "Raises an error. `try`/`catch` can catch it."),
    ("len", "number len(string | array | dictionary value)", "Number of characters, elements or entries."),
    ("push", "void push(array<T> items, T value)", "Appends a value to the end of an array."),
    ("pop", "T pop(array<T> items)", "Removes and returns the last element."),
    ("insert", "void insert(array<T> items, number index, T value)", "Inserts a value at an index."),
    ("remove", "T remove(array<T> items, number index)", "Removes and returns the element at an index (or a dictionary key)."),
    ("find", "number find(array<T> items, T value)", "Index of a value, or -1. With a string, the index of a substring."),
    ("sort", "void sort(array<T> items, func<T, T, bool> before)", "Sorts in place. Numbers and strings need only the array; `before(a, b)` returns true when a goes first."),
    ("args", "array<string> args()", "Command-line arguments passed after the file name."),
    ("freeze", "T freeze(T value)", "Makes an array, dictionary or object read-only and returns it. Changing it afterwards is an error."),
    ("unfreeze", "T unfreeze(T value)", "Makes a frozen array, dictionary or object writable again and returns it."),
    ("isfreeze", "bool isfreeze(any value)", "Whether an array, dictionary or object is frozen."),
    ("assert", "void assert(bool condition, string message)", "Raises an error with the message when the condition is false. For tests (see clpp-boot test)."),
    ("assertEqual", "void assertEqual(T actual, T expected)", "Raises an error showing the expected and the actual value when they differ. Arrays and dictionaries compare by contents."),
];

pub const KEYWORDS: &[&str] = &[
    "if", "else", "while", "do", "for", "in", "guard", "try", "catch", "break", "continue", "return", "defer",
    "link", "as", "export", "extern", "comptime", "def", "enum", "class", "const", "auto", "true", "false", "null", "and",
    "or", "not", "shl", "shr", "typeof", "public", "private", "number", "float", "string", "bool",
    "void", "array", "dictionary",
];

// ==================================================================== loading

pub type Loader<'a> = &'a dyn Fn(&Path) -> Option<String>;

fn error_position(message: &str, file: &str) -> (usize, usize, String) {
    // Messages look like "<file>:<line>:<col>: text".
    let rest = message.strip_prefix(file).and_then(|r| r.strip_prefix(':')).unwrap_or(message);
    let mut parts = rest.splitn(3, ':');
    let line = parts.next().and_then(|p| p.trim().parse().ok());
    let col = parts.next().and_then(|p| p.trim().parse().ok());
    match (line, col, parts.next()) {
        (Some(l), Some(c), Some(text)) => (l, c, text.trim().to_string()),
        _ => (1, 1, message.to_string()),
    }
}

const FILE_TAG: &str = "<source>";

/// Tokens that survive a lexing error: everything up to the bad character.
fn tokens_for(text: &str) -> (Vec<Token>, Option<Diag>) {
    match lex::lex(text, FILE_TAG) {
        Ok(t) => (t, None),
        Err(message) => {
            let (line, col, text_msg) = error_position(&message, FILE_TAG);
            let diag = Diag { line, col, len: 1, severity: Severity::Error, message: text_msg, help: None };
            (vec![Token { kind: Tk::Eof, text: String::new(), line, column: col, start: 0, end: 0 }], Some(diag))
        }
    }
}

/// Every syntax error of the text, not just the first one.
fn syntax_diags(tokens: &[Token], stem: &str) -> Vec<Diag> {
    let (_, errors) = parse::parse_all(tokens.to_vec(), FILE_TAG, stem);
    errors
        .iter()
        .map(|message| {
            let (line, col, text_msg) = error_position(message, FILE_TAG);
            let len = tokens.iter().find(|t| t.line == line && t.column == col).map(|t| t.text.chars().count().max(1)).unwrap_or(1);
            Diag { line, col, len, severity: Severity::Error, message: text_msg, help: None }
        })
        .collect()
}

/// `path` and every file it links, directly or through other files, with
/// their text (for the build cache). Files that cannot be read are skipped.
pub fn linked_files(path: &Path, loader: &dyn Fn(&Path) -> Option<String>) -> Vec<(PathBuf, String)> {
    let mut found: Vec<(PathBuf, String)> = Vec::new();
    let mut queue = vec![path.to_path_buf()];
    while let Some(file) = queue.pop() {
        if found.iter().any(|(p, _)| *p == file) {
            continue;
        }
        let Some(text) = loader(&file) else { continue };
        let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("Module").to_string();
        if let (_, Some(program), _) = parse_text(&text, &stem) {
            queue.extend(build_index(&file, &program, &text).links.iter().filter(|l| !l.native).map(|l| l.target.clone()));
        }
        found.push((file, text));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn parse_text(text: &str, stem: &str) -> (Vec<Token>, Option<Program>, Option<Diag>) {
    let (tokens, lex_error) = tokens_for(text);
    if lex_error.is_some() {
        return (tokens, None, lex_error);
    }
    match parse::parse(tokens.clone(), FILE_TAG, stem) {
        Ok(program) => (tokens, Some(program), None),
        Err(message) => {
            let (line, col, text_msg) = error_position(&message, FILE_TAG);
            let len = tokens
                .iter()
                .find(|t| t.line == line && t.column == col)
                .map(|t| t.text.chars().count().max(1))
                .unwrap_or(1);
            (tokens, None, Some(Diag { line, col, len, severity: Severity::Error, message: text_msg, help: None }))
        }
    }
}

/// After a syntax error: the analysis of the text with the broken line (or
/// two lines) blanked out, without diagnostics on the blanked lines. Lines
/// near the error are tried, closest first; None when nothing parses.
fn recover(path: &Path, text: &str, error: &Diag, loader: Loader) -> Option<Analysis> {
    let lines: Vec<&str> = text.split('\n').collect();
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Main").to_string();
    // Blank with spaces so every other token keeps its line and column.
    let blanked = |from: usize, to: usize| -> String {
        lines
            .iter()
            .enumerate()
            .map(|(i, l)| if i + 1 >= from && i + 1 <= to { " ".repeat(l.chars().count()) } else { l.to_string() })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let last = error.line.min(lines.len()).max(1);
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for back in 0..40 {
        let Some(line) = last.checked_sub(back).filter(|l| *l >= 1) else { break };
        candidates.push((line, line));
        if line > 1 {
            candidates.push((line - 1, line));
        }
    }
    for (from, to) in candidates {
        if lines.get(from - 1).map(|l| l.trim().is_empty()).unwrap_or(true) && from == to {
            continue;
        }
        let candidate = blanked(from, to);
        if parse_text(&candidate, &stem).2.is_some() {
            continue;
        }
        let mut a = analyze(path, &candidate, loader);
        a.diags.retain(|d| d.line < from || d.line > to);
        return Some(a);
    }
    None
}

pub fn analyze(path: &Path, text: &str, loader: Loader) -> Analysis {
    // Macros of linked files are found from the file's folder.
    crate::macros::in_dir(path.parent(), || analyze_here(path, text, loader))
}

fn analyze_here(path: &Path, text: &str, loader: Loader) -> Analysis {
    let project = roblox::project_of(path);
    let api = match &project {
        roblox::Project::None if crate::flare::is_contract(path) => return contract(path, text, None),
        roblox::Project::None => return analyze_in(path, text, loader, None, None),
        roblox::Project::Missing => None,
        roblox::Project::Loaded(api) => Some(api.clone()),
    };
    if crate::flare::is_contract(path) {
        return contract(path, text, api.as_ref());
    }
    let missing = api.is_none();
    let mut a = analyze_in(path, &roblox::without_directives(text), loader, Some(crate::flare::side_of_file(text)), api);
    if missing && a.program.is_some() {
        // Without the list every class would look like a mistake.
        a.diags = vec![Diag {
            line: 1,
            col: 1,
            len: 1,
            severity: Severity::Warning,
            message: "the list of Roblox classes was not found, so names and types are not checked".into(),
            help: Some("run 'cluaupp build' once in this project: it writes .cluaupp/roblox.api".into()),
        }];
    }
    a
}

/// A `.flare` file: it has no CL++ tokens, only names and problems.
fn contract(path: &Path, text: &str, api: Option<&std::sync::Arc<Api>>) -> Analysis {
    let (index, diags) = crate::flare::read(path, text, api);
    Analysis { path: path.to_path_buf(), tokens: Vec::new(), program: None, index: Some(index), diags, linked: HashMap::new(), inferred: HashMap::new() }
}

/// The index of a file that another one links, and its first error.
fn linked_index(target: &Path, text: &str, in_project: bool, api: &Option<std::sync::Arc<Api>>) -> (Option<FileIndex>, Option<Diag>) {
    if crate::flare::is_contract(target) {
        let (index, diags) = crate::flare::read(target, text, api.as_ref());
        return (Some(index), diags.into_iter().next());
    }
    let stem = target.file_stem().and_then(|s| s.to_str()).unwrap_or("Module").to_string();
    let text = if in_project { roblox::without_directives(text) } else { text.into() };
    let (_, program, error) = parse_text(&text, &stem);
    let index = program.map(|p| {
        let mut index = build_index(target, &p, &text);
        index.roblox = api.clone();
        index
    });
    (index, error)
}

/// `side` is None outside a Cluaupp project.
fn analyze_in(path: &Path, text: &str, loader: Loader, side: Option<&'static str>, api: Option<std::sync::Arc<Api>>) -> Analysis {
    let in_project = side.is_some();
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Main").to_string();
    let (tokens, program, error) = parse_text(text, &stem);
    let mut analysis = Analysis {
        path: path.to_path_buf(),
        tokens,
        program: None,
        index: None,
        diags: Vec::new(),
        linked: HashMap::new(),
        inferred: HashMap::new(),
    };
    if let Some(d) = error {
        // While typing, one broken line must not hide every other error:
        // analyze the text without it and show both.
        if let Some(mut recovered) = recover(path, text, &d, loader) {
            recovered.diags.push(d);
            recovered.diags.sort_by_key(|d| (d.line, d.col));
            return recovered;
        }
        // Several broken statements: the parser went on after each one.
        let lexed = tokens_for(text).1.is_none();
        let mut all = if lexed { syntax_diags(&analysis.tokens, &stem) } else { Vec::new() };
        if !all.iter().any(|x| x.line == d.line && x.col == d.col) {
            all.insert(0, d);
        }
        analysis.diags.extend(all);
    }
    let program = match program {
        Some(p) => p,
        None => return analysis,
    };
    let mut index = build_index(path, &program, text);
    index.roblox = api.clone();
    index.side = side.unwrap_or("");
    analysis.diags.extend(annotations(text));
    analysis.diags.extend(style_warnings(&program));

    for link in &index.links {
        // `link @roblox.Players as Players`: the alias is a value, whose type
        // build_index already wrote.
        if let (true, Some(name)) = (in_project, roblox::link_name(&link.target.to_string_lossy())) {
            if let Some(api) = api.as_deref().filter(|r| !r.links().any(|l| l == name)) {
                let alias = roblox::default_alias(name);
                if api.value(&alias).is_some() {
                    analysis.diags.push(Diag {
                        line: link.line,
                        col: 1,
                        len: 4,
                        severity: Severity::Error,
                        help: Some("remove this link".into()),
                        message: format!("{} is already there without a link", alias),
                    });
                    continue;
                }
                analysis.diags.push(Diag {
                    line: link.line,
                    col: 1,
                    len: 4,
                    severity: Severity::Error,
                    help: crate::diag::closest(name, api.links()).map(|c| format!("did you mean '@roblox.{}'?", c)),
                    message: format!("Roblox has no service called '{}'", name),
                });
            }
            continue;
        }
        if link.native {
            if crate::stdlib::module_alias(&link.target.to_string_lossy()).is_none() {
                analysis.diags.push(Diag {
                    line: link.line,
                    col: 1,
                    len: 4,
                    severity: Severity::Error,
                    help: None,
                    message: format!("unknown standard module '{}'", link.target.display()),
                });
            }
            analysis.linked.insert(link.alias.clone(), native_index(&link.target));
            continue;
        }
        // A Luau module (Fusion, React...) is not read: its value is `any`.
        if in_project && luau_module(&link.target, loader) {
            continue;
        }
        match loader(&link.target) {
            None => analysis.diags.push(Diag {
                line: link.line,
                col: 1,
                len: 4,
                severity: Severity::Error,
                help: None,
                message: format!("linked file not found: {}", link.target.display()),
            }),
            Some(linked_text) => {
                let (linked, linked_error) = linked_index(&link.target, &linked_text, in_project, &api);
                if let Some(e) = linked_error {
                    analysis.diags.push(Diag {
                        line: link.line,
                        col: 1,
                        len: 4,
                        severity: Severity::Error,
                        help: None,
                        message: format!(
                            "{} has an error at {}:{}: {}",
                            link.target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                            e.line,
                            e.col,
                            e.message
                        ),
                    });
                }
                if let Some(linked) = linked {
                    analysis.linked.insert(link.alias.clone(), linked);
                }
            }
        }
    }

    // Files linked by linked files (a base def two links away, say): kept
    // under keys that are never an alias, so only path lookups find them.
    // Nearest first. A file with the base of a def is no farther than the def:
    // every ancestor is found, however long the chain.
    let onward = |file: &FileIndex, depth: usize| -> Vec<(PathBuf, usize)> {
        let holds_base = |alias: &str| {
            let base = |s: &Sym| s.kind == SymKind::Def && s.ty.as_deref().and_then(|t| t.split_once('.')).is_some_and(|(a, _)| a == alias);
            file.symbols.iter().any(base)
        };
        let links = file.links.iter().filter(|k| !k.native);
        links.map(|k| (k.target.clone(), if holds_base(&k.alias) { depth } else { depth + 1 })).collect()
    };
    let mut direct: Vec<&FileIndex> = analysis.linked.values().collect();
    direct.sort_by(|a, b| a.path.cmp(&b.path));
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = direct.into_iter().flat_map(|l| onward(l, 0)).collect();
    while let Some((target, depth)) = queue.pop_front() {
        if depth > 4 || analysis.linked.values().any(|l| l.path == target) || target == analysis.path {
            continue;
        }
        let Some(linked_text) = loader(&target) else { continue };
        if let Some(idx) = linked_index(&target, &linked_text, in_project, &api).0 {
            queue.extend(onward(&idx, depth));
            analysis.linked.insert(format!("\0{}", target.display()), idx);
        }
    }

    // Overrides without their own doc comment show the base method's.
    inherit_docs(&mut index, &analysis.linked);
    let linked_snapshot = analysis.linked.clone();
    for linked in analysis.linked.values_mut() {
        inherit_docs(linked, &linked_snapshot);
    }

    let mut checker = Checker { a: &analysis, index: &index, diags: Vec::new(), scopes: Vec::new(), def: None, loops: 0, in_defer: false, program: None, generics: Vec::new(), params: Vec::new(), top_line: None, comptime: None };
    checker.check_program(&program);
    let diags = checker.diags;
    let (type_diags, inferred) = {
        let mut types = crate::types::TypeChecker::new(&analysis, &index);
        types.check(&program);
        (types.diags, types.inferred)
    };
    for (pos, canonical) in inferred {
        analysis.inferred.insert(pos, written_type(&canonical, &index));
    }
    // `auto` globals: the index gets the inferred type too.
    for s in index.symbols.iter_mut().filter(|s| s.kind == SymKind::Variable && s.ty.is_none()) {
        if let Some(t) = analysis.inferred.get(&(s.pos.line, s.pos.col)) {
            s.ty = Some(t.clone());
            s.signature = s.signature.replacen("auto", t, 1);
        }
    }
    analysis.diags.extend(diags);
    analysis.diags.extend(type_diags);
    analysis.diags.sort_by_key(|d| (d.line, d.col));
    analysis.diags.dedup_by(|a, b| a.line == b.line && a.col == b.col && a.message == b.message);
    analysis.index = Some(index);
    analysis.program = Some(program);
    analysis
}

/// A member of a def, looking through its base defs (`def Mage:Entity`).
pub fn member_in_chain<'a>(def: &'a Sym, index: &'a FileIndex, linked: &'a HashMap<String, FileIndex>, name: &str) -> Option<&'a Sym> {
    let mut current = def;
    let mut ctx = index;
    for _ in 0..16 {
        if let Some(m) = current.children.iter().find(|c| c.name == name) {
            return Some(m);
        }
        let (next, base) = base_of(current, ctx, linked)?;
        current = base;
        ctx = next;
    }
    None
}

/// The base def of `def`, with the file that declares it.
pub fn base_of<'a>(def: &Sym, ctx: &'a FileIndex, linked: &'a HashMap<String, FileIndex>) -> Option<(&'a FileIndex, &'a Sym)> {
    // `def Player:Pair<number, string>`: the base is `Pair`.
    let base = def.ty.as_deref()?.split('<').next()?.trim();
    let (next, name) = match base.split_once('.') {
        Some((alias, n)) => {
            let link = ctx.links.iter().find(|l| l.alias == alias)?;
            (linked.values().find(|l| l.path == link.target)?, n)
        }
        None => (ctx, base),
    };
    next.visible(name).filter(|(_, s)| s.kind == SymKind::Def)
}

/// Every member of a def including inherited ones, own members first, with
/// type parameters replaced by type arguments: `args` for the def's own
/// (`Box<number>`), and the ones written in `def Player:Pair<number, string>`
/// for each base. `convert` turns an argument written in a file into the form
/// the caller wants (identity for display, canonical for the type checker).
/// Each member comes with the index of the file that declares it.
pub fn typed_members<'a>(
    def: &'a Sym,
    index: &'a FileIndex,
    linked: &'a HashMap<String, FileIndex>,
    args: &[String],
    convert: &dyn Fn(&str, &FileIndex) -> String,
) -> Vec<(Sym, &'a FileIndex)> {
    let mut out: Vec<(Sym, &FileIndex)> = Vec::new();
    let bind = |params: &[String], args: Vec<String>| -> Vec<(String, String)> {
        if params.len() == args.len() {
            params.iter().cloned().zip(args).collect()
        } else {
            Vec::new()
        }
    };
    let apply = |t: &str, map: &[(String, String)]| -> String {
        if map.is_empty() {
            return t.to_string();
        }
        let (params, values): (Vec<String>, Vec<String>) = map.iter().cloned().unzip();
        crate::types::substitute(t, &params, &values)
    };
    if def.kind == SymKind::Interface {
        return interface_members(def, index, linked, convert, 0);
    }
    let mut map = bind(&def.params, args.to_vec());
    let mut current = def;
    let mut ctx = index;
    for _ in 0..16 {
        for c in &current.children {
            if out.iter().any(|(o, _)| o.name == c.name) {
                continue;
            }
            let mut m = c.clone();
            if !map.is_empty() {
                m.ty = m.ty.as_deref().map(|t| apply(t, &map));
                m.params = m.params.iter().map(|t| apply(t, &map)).collect();
                m.signature = apply(&m.signature, &map);
            }
            out.push((m, ctx));
        }
        let Some((next, base)) = base_of(current, ctx, linked) else { break };
        // The arguments written after the base name, in the current file.
        let written = crate::types::split_type(current.ty.as_deref().unwrap_or("")).1;
        let base_args: Vec<String> = written.iter().map(|a| apply(&convert(a, ctx), &map)).collect();
        map = bind(&base.params, base_args);
        current = base;
        ctx = next;
    }
    out
}

/// Members an interface requires: its own, then those of each part
/// (`def Hero = Named & Movable & { ... }`), which may be defs or interfaces.
fn interface_members<'a>(
    iface: &'a Sym,
    index: &'a FileIndex,
    linked: &'a HashMap<String, FileIndex>,
    convert: &dyn Fn(&str, &FileIndex) -> String,
    depth: usize,
) -> Vec<(Sym, &'a FileIndex)> {
    let mut out: Vec<(Sym, &FileIndex)> = iface.children.iter().map(|c| (c.clone(), index)).collect();
    if depth > 16 {
        return out;
    }
    for part in iface.ty.as_deref().unwrap_or("").split(" & ").filter(|p| !p.is_empty()) {
        let (base, args) = crate::types::split_type(part);
        let found = match base.split_once('.') {
            Some((alias, n)) => index
                .links
                .iter()
                .find(|l| l.alias == alias)
                .and_then(|link| linked.values().find(|l| l.path == link.target))
                .and_then(|l| l.find(n).map(|s| (l, s))),
            None => index.find(&base).map(|s| (index, s)),
        };
        let members = match found {
            Some((ctx, s)) if s.kind == SymKind::Interface => interface_members(s, ctx, linked, convert, depth + 1),
            Some((ctx, s)) if s.kind == SymKind::Def => {
                let args: Vec<String> = args.iter().map(|a| convert(a, index)).collect();
                typed_members(s, ctx, linked, &args, convert)
            }
            _ => Vec::new(),
        };
        for (m, ctx) in members {
            if !out.iter().any(|(o, _)| o.name == m.name) {
                out.push((m, ctx));
            }
        }
    }
    out
}

/// One member of `typed_members`, for display: the type is written as in
/// the source (`number Pair.Key` for `def Player:Pair<number, string>`).
pub fn typed_member(def: &Sym, index: &FileIndex, linked: &HashMap<String, FileIndex>, args: &[String], name: &str) -> Option<Sym> {
    typed_members(def, index, linked, args, &|t, _| t.to_string()).into_iter().find(|(m, _)| m.name == name).map(|(m, _)| m)
}

/// Every member of a def including inherited ones, own members first.
pub fn all_members<'a>(def: &'a Sym, index: &'a FileIndex, linked: &'a HashMap<String, FileIndex>) -> Vec<&'a Sym> {
    let mut out: Vec<&Sym> = Vec::new();
    let mut current = def;
    let mut ctx = index;
    for _ in 0..16 {
        for c in &current.children {
            if !out.iter().any(|o| o.name == c.name) {
                out.push(c);
            }
        }
        match base_of(current, ctx, linked) {
            Some((next, base)) => {
                current = base;
                ctx = next;
            }
            None => break,
        }
    }
    out
}

/// Doc tags of the first method or field called `name` in the base chain
/// of `def` that has a doc comment, with the def that declares it.
fn inherited_docs(def: &Sym, ctx: &FileIndex, linked: &HashMap<String, FileIndex>, name: &str) -> Option<(String, Vec<(String, String)>)> {
    let (mut ctx, mut current) = base_of(def, ctx, linked)?;
    for _ in 0..16 {
        if let Some(m) = current.children.iter().find(|c| c.name == name && !c.docs.is_empty()) {
            return Some((current.name.clone(), m.docs.clone()));
        }
        let (next, base) = base_of(current, ctx, linked)?;
        current = base;
        ctx = next;
    }
    None
}

/// Copies doc comments from base defs onto overriding methods and fields
/// that have none of their own.
pub fn inherit_docs(index: &mut FileIndex, linked: &HashMap<String, FileIndex>) {
    let mut updates = Vec::new();
    for (di, def) in index.symbols.iter().enumerate() {
        if def.kind != SymKind::Def || def.ty.is_none() {
            continue;
        }
        for (ci, member) in def.children.iter().enumerate() {
            if !member.docs.is_empty() || !matches!(member.kind, SymKind::Method | SymKind::Field) {
                continue;
            }
            if let Some((owner, mut docs)) = inherited_docs(def, index, linked, &member.name) {
                docs.retain(|(n, _)| n != "inherited");
                docs.push(("inherited".into(), format!("{}.{}", owner, member.name)));
                updates.push((di, ci, docs));
            }
        }
    }
    for (di, ci, docs) in updates {
        index.symbols[di].children[ci].docs = docs;
    }
}

/// A canonical type from the type checker (`Player@c:/x/a.clp`) written the
/// way the file `index` would write it (`Player`, or `Alias.Player`).
pub fn written_type(canonical: &str, index: &FileIndex) -> String {
    let own = crate::types::path_key(&index.path);
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        match word.split_once('@') {
            Some((name, path)) if path == own => out.push_str(name),
            Some((name, path)) => match index.links.iter().find(|l| !l.native && crate::types::path_key(&l.target) == path) {
                Some(link) => out.push_str(&format!("{}.{}", link.alias, name)),
                None => out.push_str(name),
            },
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in canonical.chars() {
        match c {
            '<' | '>' => {
                flush(&mut word, &mut out);
                out.push(c);
            }
            ',' => {
                flush(&mut word, &mut out);
                out.push_str(", ");
            }
            _ => word.push(c),
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `optional<Player>` -> `Player`; other types unchanged.
pub fn strip_optional(ty: &str) -> String {
    let (outer, args) = crate::types::split_type(ty.trim());
    if outer == "optional" && args.len() == 1 {
        args[0].clone()
    } else {
        ty.trim().to_string()
    }
}

/// The def that a type written in the file `from` refers to, with the index
/// of the file that declares it.
pub fn def_in_context<'a>(analysis: &'a Analysis, ty: &str, from: &Path) -> Option<(&'a FileIndex, &'a Sym)> {
    def_through_aliases(analysis, ty, from, 0)
}

/// `def Wizard = Mage`: a type written with an alias finds the def it names.
fn def_through_aliases<'a>(analysis: &'a Analysis, ty: &str, from: &Path, depth: usize) -> Option<(&'a FileIndex, &'a Sym)> {
    let main = analysis.index.as_ref()?;
    let ctx: &FileIndex = if from.as_os_str().is_empty() || from == analysis.path {
        main
    } else {
        analysis.linked.values().find(|l| l.path == from).unwrap_or(main)
    };
    // `optional<Player>`: members of Player.
    let ty = strip_optional(ty);
    let base = ty.split('<').next().unwrap_or(&ty).trim().to_string();
    let base = base.as_str();
    if let Some(name) = roblox::type_name(base) {
        let api = main.roblox.as_deref()?;
        return api.find(name).filter(|s| s.kind == SymKind::Def).map(|s| (&api.index, s));
    }
    let lookup = |ctx: &'a FileIndex| -> Option<(&'a FileIndex, &'a Sym)> {
        match base.split_once('.') {
            Some((alias, name)) => {
                let link = ctx.links.iter().find(|l| l.alias == alias)?;
                let target = analysis.linked.values().find(|l| l.path == link.target)?;
                target.find(name).filter(|s| matches!(s.kind, SymKind::Def | SymKind::Interface)).map(|s| (target, s))
            }
            None => ctx.visible(base).filter(|(_, s)| matches!(s.kind, SymKind::Def | SymKind::Interface)),
        }
    };
    let alias = |ctx: &'a FileIndex| -> Option<(&'a FileIndex, &'a Sym)> {
        if depth >= 8 {
            return None;
        }
        let (owner, sym) = match base.split_once('.') {
            Some((link_alias, name)) => {
                let link = ctx.links.iter().find(|l| l.alias == link_alias)?;
                let target = analysis.linked.values().find(|l| l.path == link.target)?;
                (target, target.find(name)?)
            }
            None => (ctx, ctx.find(base)?),
        };
        if sym.kind != SymKind::TypeAlias {
            return None;
        }
        def_through_aliases(analysis, sym.ty.as_deref()?, &owner.path, depth + 1)
    };
    lookup(ctx).or_else(|| lookup(main)).or_else(|| alias(ctx)).or_else(|| alias(main))
}

/// Does running `stmts` always leave the enclosing block (for `guard`)?
/// `return`, `break`, `continue`, or a call that never comes back.
fn leaves(stmts: &[Stmt], program: &Program) -> bool {
    ends(stmts, program, true, 0)
}

/// `report(...)`, or a function/method whose body always ends in one
/// (like a `Fail(...)` helper): the call never comes back.
fn ends(stmts: &[Stmt], program: &Program, jumps: bool, depth: usize) -> bool {
    if depth > 8 {
        return false;
    }
    match stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue) => jumps,
        Some(StmtKind::Expr(Expr { kind: ExprKind::Call(callee, _), .. })) => never_returns(callee, program, depth),
        Some(StmtKind::Block(b)) => ends(b, program, jumps, depth),
        Some(StmtKind::If(_, a, Some(b))) => ends(a, program, jumps, depth) && ends(b, program, jumps, depth),
        Some(StmtKind::Try { body, catches }) => ends(body, program, jumps, depth) && catches.iter().all(|c| ends(&c.body, program, jumps, depth)),
        Some(StmtKind::Match(_, arms)) => {
            always_matches(arms) && arms.iter().all(|a| ends(&a.body, program, jumps, depth))
        }
        _ => false,
    }
}

/// Does one of the cases always run? With `_`, or when every case is a variant
/// of an enum: a variant left out is already an error ("match does not cover").
/// The enums of Roblox are not checked for that, so they need the `_`.
fn always_matches(arms: &[MatchArm]) -> bool {
    let is_variant = |p: &Expr| {
        let scope = match &p.kind {
            ExprKind::Call(callee, _) => callee,
            _ => p,
        };
        let ExprKind::Scope(base, _) = &scope.kind else { return false };
        !matches!(&base.kind, ExprKind::Member(root, _) if matches!(&root.kind, ExprKind::Ident(n) if n == "Enum"))
    };
    arms.iter().any(|a| a.patterns.iter().any(Option::is_none)) || (!arms.is_empty() && arms.iter().all(|a| a.patterns.iter().flatten().all(is_variant)))
}

/// Does every path through `stmts` end in `return` (or an error)? Loops
/// like `while (true)` without a `break` never fall through either.
fn always_returns(stmts: &[Stmt], program: &Program) -> bool {
    // Any statement of the block that always returns ends it (what follows
    // is unreachable, which is a separate warning).
    stmts.iter().any(|s| returns(s, program))
}

fn returns(stmt: &Stmt, program: &Program) -> bool {
    match Some(&stmt.kind) {
        Some(StmtKind::Return(_)) => true,
        Some(StmtKind::Expr(Expr { kind: ExprKind::Call(callee, _), .. })) => never_returns(callee, program, 0),
        Some(StmtKind::Block(b)) => always_returns(b, program),
        Some(StmtKind::If(_, a, Some(b))) => always_returns(a, program) && always_returns(b, program),
        Some(StmtKind::Try { body, catches }) => always_returns(body, program) && catches.iter().all(|c| always_returns(&c.body, program)),
        Some(StmtKind::Match(_, arms)) => {
            always_matches(arms) && arms.iter().all(|a| always_returns(&a.body, program))
        }
        Some(StmtKind::While(Expr { kind: ExprKind::Bool(true), .. }, body)) => !breaks(body),
        Some(StmtKind::Guard(..)) | None => false,
        _ => false,
    }
}

/// A `break` that leaves this loop (not one of an inner loop).
fn breaks(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Break => true,
        StmtKind::Block(b) => breaks(b),
        StmtKind::If(_, a, b) => breaks(a) || b.as_ref().map(|b| breaks(b)).unwrap_or(false),
        StmtKind::Try { body, catches } => breaks(body) || catches.iter().any(|c| breaks(&c.body)),
        StmtKind::Match(_, arms) => arms.iter().any(|a| breaks(&a.body)),
        StmtKind::Guard(_, b) => breaks(b),
        _ => false,
    })
}

fn never_returns(callee: &Expr, program: &Program, depth: usize) -> bool {
    let name = match &callee.kind {
        ExprKind::Ident(n) if n == "report" => return true,
        ExprKind::Ident(n) => n,
        ExprKind::Member(_, n) => n,
        _ => return false,
    };
    let method = matches!(callee.kind, ExprKind::Member(..));
    // It never comes back only when it ends in an error and has no `return`
    // anywhere (a `return` inside a loop is a way out).
    let never = |f: &FnDecl| !has_return(&f.body) && ends(&f.body, program, false, depth + 1);
    program.items.iter().any(|item| match item {
        Item::Function { decl, .. } if !method && &decl.name == name => never(decl),
        Item::Def { decl, .. } if method => decl.methods.iter().any(|m| &m.name == name && never(m)),
        _ => false,
    })
}

fn has_return(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Return(_) => true,
        StmtKind::Block(b) | StmtKind::While(_, b) | StmtKind::DoWhile(b, _) | StmtKind::Guard(_, b) => has_return(b),
        StmtKind::ForIn { body, .. } => has_return(body),
        StmtKind::If(_, a, b) => has_return(a) || b.as_ref().map(|b| has_return(b)).unwrap_or(false),
        StmtKind::Try { body, catches } => has_return(body) || catches.iter().any(|c| has_return(&c.body)),
        StmtKind::Match(_, arms) => arms.iter().any(|a| has_return(&a.body)),
        _ => false,
    })
}

/// `def A:B` and `def B:A`: the chain of names when a def inherits from
/// itself, through its bases.
fn inheritance_loop(def: &Sym, index: &FileIndex, linked: &HashMap<String, FileIndex>) -> Option<String> {
    let mut names = vec![def.name.clone()];
    let mut current = def;
    let mut ctx = index;
    for _ in 0..32 {
        let (next, base) = base_of(current, ctx, linked)?;
        names.push(base.name.clone());
        if base.name == def.name && next.path == index.path {
            return Some(names.join(" -> "));
        }
        current = base;
        ctx = next;
    }
    None
}

/// Hint for a call with the wrong number of arguments: the signature.
pub fn arity_help(s: &Sym) -> String {
    let signature = s.signature.lines().next().unwrap_or("");
    if s.arity == Some(0) {
        format!("call it without arguments: {}", signature)
    } else {
        format!("pass {} argument(s): {}", s.arity.unwrap_or(0), signature)
    }
}

/// `<< TODO: ...` style notes inside comments, listed as information.
pub fn annotations(text: &str) -> Vec<Diag> {
    const MARKERS: &[&str] = &["TODO", "FIXME", "BUG", "HACK", "XXX"];
    let Ok((_, comments)) = lex::lex_full(text, FILE_TAG) else { return Vec::new() };
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for c in comments {
        for line in c.line..=c.end_line {
            let Some(source) = lines.get(line - 1) else { continue };
            let chars: Vec<char> = source.chars().collect();
            for marker in MARKERS {
                let m: Vec<char> = marker.chars().collect();
                let mut i = 0;
                while i + m.len() <= chars.len() {
                    let boundary_before = i == 0 || !chars[i - 1].is_alphanumeric();
                    let boundary_after = i + m.len() == chars.len() || !chars[i + m.len()].is_alphanumeric();
                    if chars[i..i + m.len()] == m[..] && boundary_before && boundary_after {
                        let rest: String = chars[i + m.len()..].iter().collect();
                        let rest = rest.trim_start_matches([':', ' ']).trim_end_matches("]>>").trim_end_matches("}>>").trim();
                        out.push(Diag {
                            line,
                            col: i + 1,
                            len: m.len(),
                            severity: Severity::Info,
                            message: if rest.is_empty() { marker.to_string() } else { format!("{}: {}", marker, rest) },
                            help: None,
                        });
                        break;
                    }
                    i += 1;
                }
            }
        }
    }
    out
}

/// `link "./Fusion.luau"`, or a folder with an init.luau.
fn luau_module(target: &Path, loader: &dyn Fn(&Path) -> Option<String>) -> bool {
    match target.extension().and_then(|e| e.to_str()) {
        Some("luau" | "lua") => loader(target).is_some(),
        Some("clp" | "flare") => false,
        _ => ["init.luau", "init.lua"].iter().any(|init| loader(&target.join(init)).is_some()),
    }
}

fn native_index(name: &Path) -> FileIndex {
    let key = crate::stdlib::module_alias(&name.to_string_lossy()).map(|(k, _)| k).unwrap_or("");
    let symbols = crate::stdlib::members(key)
        .map(|(_, member, signature, doc)| {
            let constant = crate::stdlib::is_constant(signature);
            Sym {
                name: member.to_string(),
                kind: if constant { SymKind::Variable } else { SymKind::Function },
                pos: Pos::default(),
                end_line: 0,
                signature: signature.to_string(),
                docs: vec![("desc".into(), doc.to_string())],
                exported: true,
                arity: if constant { None } else { crate::stdlib::arity(signature) },
                ty: None,
                children: Vec::new(),
        params: Vec::new(),
                path: name.to_path_buf(),
            }
        })
        .collect();
    FileIndex { path: name.to_path_buf(), symbols, links: Vec::new(), roblox: None, side: "" }
}

// ==================================================================== index

/// Removes `.` and resolves `..` without touching the file system.
/// Does `name` follow a `!style` convention? (src/checker/naming.clp)
pub fn matches_convention(name: &str, convention: &str) -> bool {
    let Some(first) = name.chars().next() else { return false };
    let upper_start = matches!(convention, "PascalCase" | "UPPERCASE" | "UPPER_SNAKE_CASE");
    if (convention == "camelCase" && !first.is_ascii_lowercase()) || (upper_start && !first.is_ascii_uppercase()) {
        return false;
    }
    let chars: Vec<char> = name.chars().collect();
    let mut previous_separator = false;
    for (i, c) in chars.iter().enumerate() {
        match convention {
            "UPPERCASE" => {
                if !(c.is_ascii_uppercase() || c.is_ascii_digit()) {
                    return false;
                }
            }
            "UPPER_SNAKE_CASE" => {
                if *c == '_' {
                    if i == 0 || i == chars.len() - 1 || previous_separator {
                        return false;
                    }
                    previous_separator = true;
                } else {
                    if !(c.is_ascii_uppercase() || c.is_ascii_digit()) {
                        return false;
                    }
                    previous_separator = false;
                }
            }
            _ => {
                if !c.is_ascii_alphanumeric() {
                    return false;
                }
            }
        }
    }
    true
}

/// Warnings for names that break the file's `!style`: functions and methods,
/// variables (global, local, loop) and parameters (of lambdas too).
fn style_warnings(program: &Program) -> Vec<Diag> {
    let mut out = Vec::new();
    if program.styles.is_empty() {
        return out;
    }
    let rule = |target: &str| program.styles.iter().find(|(t, _)| t == target).map(|(_, c)| c.clone());
    let mut check = |target: &str, name: &str, line: usize, out: &mut Vec<Diag>| {
        if let Some(convention) = rule(target) {
            if !matches_convention(name, &convention) {
                out.push(Diag {
                    line,
                    col: 0,
                    len: 0,
                    severity: Severity::Warning,
                    message: format!("naming style warning: {} name '{}' should use {}", target, name, convention),
                    help: None,
                });
            }
        }
    };
    fn walk(stmts: &[Stmt], vars: &mut Vec<(String, usize)>) {
        for s in stmts {
            match &s.kind {
                StmtKind::Var { name, .. } => vars.push((name.clone(), s.line)),
                StmtKind::ForIn { name, body, .. } => {
                    vars.push((name.clone(), s.line));
                    walk(body, vars);
                }
                StmtKind::If(_, a, b) => {
                    walk(a, vars);
                    if let Some(b) = b {
                        walk(b, vars);
                    }
                }
                StmtKind::While(_, b) | StmtKind::DoWhile(b, _) | StmtKind::Guard(_, b) | StmtKind::Block(b) | StmtKind::Defer(b) => walk(b, vars),
                StmtKind::Try { body, catches } => {
                    walk(body, vars);
                    for c in catches {
                        walk(&c.body, vars);
                    }
                }
                StmtKind::Match(_, arms) => {
                    for a in arms {
                        walk(&a.body, vars);
                    }
                }
                _ => {}
            }
        }
    }
    let mut vars = Vec::new();
    let mut top = Vec::new();
    for item in &program.items {
        match item {
            Item::Function { decl, .. } => {
                check("functions", &decl.name, decl.line, &mut out);
                for p in &decl.params {
                    check("parameters", p, decl.line, &mut out);
                }
                walk(&decl.body, &mut vars);
            }
            Item::Def { decl, .. } => {
                for m in &decl.methods {
                    check("functions", &m.name, m.line, &mut out);
                    for p in &m.params {
                        check("parameters", p, m.line, &mut out);
                    }
                    walk(&m.body, &mut vars);
                }
            }
            Item::Global { stmt, .. } | Item::Stmt(stmt) => top.push(stmt.clone()),
            _ => {}
        }
    }
    walk(&top, &mut vars);
    // Lambdas anywhere: their parameters and the variables inside them.
    let mut lambdas: Vec<std::rc::Rc<FnDecl>> = Vec::new();
    each_expr(program, &mut |e| {
        if let ExprKind::Lambda(decl) = &e.kind {
            lambdas.push(decl.clone());
        }
    });
    for l in &lambdas {
        for p in &l.params {
            check("parameters", p, l.line, &mut out);
        }
        walk(&l.body, &mut vars);
    }
    for (name, line) in vars {
        check("variables", &name, line, &mut out);
    }
    out.sort_by_key(|d| d.line);
    out
}

/// The `!as Name` a file starts with (after blank lines and comments).
pub fn module_name_in(text: &str) -> Option<String> {
    let mut in_block = false;
    for raw in text.lines() {
        let line = raw.trim();
        if in_block {
            if line.contains("]>>") || line.contains("}>>") {
                in_block = false;
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if line.starts_with("<<[") || line.starts_with("<<{") {
            in_block = !(line.contains("]>>") || line.contains("}>>"));
            continue;
        }
        if line.starts_with("<<") {
            continue;
        }
        let rest = line.strip_prefix("!as")?;
        let name: String = rest.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        return (!name.is_empty() && rest.starts_with(char::is_whitespace)).then_some(name);
    }
    None
}

pub fn clean_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Reads `<<{ !tag = "value" }>>` written right above `line`.
pub fn doc_tags(text: &str, line: usize) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    if line < 2 || line - 2 >= lines.len() {
        return Vec::new();
    }
    let mut end = line - 2;
    while end > 0 && lines[end].trim().is_empty() {
        end -= 1;
    }
    // A doc block opens with `<<{` at the start of a line; text inside a
    // `<<` line comment (like an example of the syntax) is not a doc block.
    let is_line_comment = |l: &str| {
        let t = l.trim_start();
        t.starts_with("<<") && !t.starts_with("<<{") && !t.starts_with("<<[")
    };
    if !lines[end].trim_end().ends_with("}>>") || is_line_comment(lines[end]) {
        return Vec::new();
    }
    let mut start = end;
    while !lines[start].trim_start().starts_with("<<{") {
        if start == 0 || is_line_comment(lines[start]) {
            return Vec::new();
        }
        start -= 1;
    }
    let block = lines[start..=end].join("\n");
    let mut tags = Vec::new();
    let chars: Vec<char> = block.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '!' {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let name: String = chars[i + 1..j].iter().collect();
            let mut k = j;
            while k < chars.len() && (chars[k] == ' ' || chars[k] == '\t') {
                k += 1;
            }
            if k < chars.len() && chars[k] == '=' {
                k += 1;
                while k < chars.len() && (chars[k] == ' ' || chars[k] == '\t') {
                    k += 1;
                }
            }
            if k < chars.len() && chars[k] != '"' {
                // `!desc Some text`: an unquoted value is the rest of the line.
                let mut m = k;
                while m < chars.len() && chars[m] != '\n' {
                    m += 1;
                }
                let raw: String = chars[k..m].iter().collect();
                let value = raw.trim_end().trim_end_matches("}>>").trim();
                if !name.is_empty() && !value.is_empty() {
                    tags.push((name, value.to_string()));
                }
                i = m;
                continue;
            }
            if k < chars.len() && chars[k] == '"' {
                let mut value = String::new();
                let mut m = k + 1;
                while m < chars.len() && chars[m] != '"' {
                    if chars[m] == '\\' && m + 1 < chars.len() {
                        m += 1;
                    }
                    value.push(chars[m]);
                    m += 1;
                }
                if !name.is_empty() {
                    tags.push((name, value));
                }
                i = m + 1;
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    tags
}

fn function_sym(f: &FnDecl, owner: Option<&str>, text: &str, path: &Path, exported: bool, kind: SymKind) -> Sym {
    let params: Vec<String> = f
        .param_types
        .iter()
        .zip(&f.params)
        .map(|(t, n)| format!("{} {}", t.render(), n))
        .collect();
    let qualified = match owner {
        Some(o) => format!("{}.{}", o, f.name),
        None => f.name.clone(),
    };
    Sym {
        name: f.name.clone(),
        kind,
        pos: f.pos,
        end_line: f.end_line,
        signature: format!("{} {}({})", f.ret.render(), qualified, params.join(", ")),
        docs: {
            let mut docs = doc_tags(text, f.pos.line);
            for (name, value) in &f.attrs {
                let value = match (name.as_str(), value) {
                    (_, Some(v)) => v.clone(),
                    ("deprecated", None) => "do not use it any more".into(),
                    ("mustuse", None) => "the result must be used".into(),
                    _ => "run by clpp-boot test".into(),
                };
                if !docs.iter().any(|(n, _)| n == name) {
                    docs.push((name.clone(), value));
                }
            }
            docs
        },
        exported,
        arity: Some(f.params.len()),
        ty: Some(f.ret.render()),
        children: Vec::new(),
        params: f.param_types.iter().map(TypeName::render).collect(),
        path: path.to_path_buf(),
    }
}

pub fn build_index(path: &Path, program: &Program, text: &str) -> FileIndex {
    let base_dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut symbols = Vec::new();
    let mut links = Vec::new();
    let leaf = |pos: Pos, name: &str, kind: SymKind, signature: String, exported: bool, ty: Option<String>| Sym {
        name: name.to_string(),
        kind,
        pos,
        end_line: pos.line,
        signature,
        docs: doc_tags(text, pos.line),
        exported,
        arity: None,
        ty,
        children: Vec::new(),
        params: Vec::new(),
        path: path.to_path_buf(),
    };
    for item in &program.items {
        match item {
            Item::Link { path: target, alias, line, pos } => {
                // `@clpp.vec` and other std modules written in CL++ are files.
                let std_file = if target.starts_with('@') { crate::stdlib::std_file(target) } else { None };
                let native = target.starts_with('@') && std_file.is_none();
                let target_path = match &std_file {
                    Some(f) => clean_path(f),
                    None if native => PathBuf::from(target),
                    None if crate::packages::is_package_link(target) => {
                        crate::packages::resolve(target, &base_dir).unwrap_or_else(|_| clean_path(&base_dir.join(target)))
                    }
                    None => clean_path(&base_dir.join(target)),
                };
                let alias_name = alias.clone().unwrap_or_else(|| {
                    if let Some(a) = crate::stdlib::std_alias(target).filter(|_| std_file.is_some()) {
                        a.to_string()
                    } else if let Some(name) = roblox::link_name(target) {
                        roblox::default_alias(name)
                    } else if native {
                        crate::stdlib::module_alias(target).map(|(_, a)| a.to_string()).unwrap_or_else(|| "Std".to_string())
                    } else {
                        // `!as Name` at the top of the linked file names it, as in
                        // the interpreter; else the file name.
                        crate::stdlib::read_file(&target_path)
                            .ok()
                            .and_then(|text| module_name_in(&text))
                            .unwrap_or_else(|| target_path.file_stem().and_then(|s| s.to_str()).unwrap_or("Module").to_string())
                    }
                });
                let mut sym = leaf(*pos, &alias_name, SymKind::Module, format!("link \"{}\" as {}", target, alias_name), false, None);
                sym.path = target_path.clone();
                if let Some(name) = roblox::link_name(target) {
                    sym.kind = SymKind::Variable;
                    sym.signature = format!("link {} as {}", target, sym.name);
                    sym.ty = Some(roblox::link_type(name));
                }
                symbols.push(sym);
                links.push(Link { alias: alias_name, target: target_path, native, line: *line, pos: *pos });
            }
            Item::Function { decl, exported } => {
                symbols.push(function_sym(decl, None, text, path, *exported, SymKind::Function));
            }
            Item::Def { decl, exported } => {
                let mut sym = leaf(decl.pos, &decl.name, SymKind::Def, String::new(), *exported, decl.base.as_ref().map(TypeName::render));
                sym.end_line = decl.end_line;
                sym.params = decl.type_params.clone();
                let generic = if decl.type_params.is_empty() { String::new() } else { format!("<{}>", decl.type_params.join(", ")) };
                let base = decl.base.as_ref().map(|b| format!(":{}", b.render())).unwrap_or_default();
                let abstract_word = if decl.is_extern {
                    "extern "
                } else if decl.is_abstract {
                    "abstract "
                } else if decl.is_final {
                    "final "
                } else if decl.is_value {
                    "value "
                } else {
                    ""
                };
                let mut lines = vec![format!("{}def {}{}{} {{", abstract_word, decl.name, generic, base)];
                for f in &decl.fields {
                    match &f.default {
                        Some(d) => lines.push(format!("    {} {} = {}", f.ty.render(), f.name, render_expr(d))),
                        None => lines.push(format!("    {} {}", f.ty.render(), f.name)),
                    }
                    let mut field = leaf(
                        f.pos,
                        &f.name,
                        SymKind::Field,
                        match &f.default { Some(d) => format!("{} {}.{} = {}", f.ty.render(), decl.name, f.name, render_expr(d)), None => format!("{} {}.{}", f.ty.render(), decl.name, f.name) },
                        true,
                        Some(f.ty.render()),
                    );
                    if f.visibility == Visibility::Private {
                        field.signature = format!("!private {}", field.signature);
                    }
                    sym.children.push(field);
                }
                for m in &decl.methods {
                    let mut method = function_sym(m, Some(&decl.name), text, path, true, SymKind::Method);
                    if m.visibility == Visibility::Private {
                        method.signature = format!("!private {}", method.signature);
                    }
                    lines.push(format!("    {}", method.signature.replacen(&format!("{}.", decl.name), "", 1)));
                    sym.children.push(method);
                }
                lines.push("}".into());
                sym.signature = lines.join("\n");
                symbols.push(sym);
            }
            Item::Enum { decl, exported } => {
                let variant_names: Vec<&str> = decl.variants.iter().map(|v| v.name.as_str()).collect();
                let mut sym = leaf(
                    decl.pos,
                    &decl.name,
                    SymKind::Enum,
                    format!("enum class {} {{ {} }}", decl.name, variant_names.join(", ")),
                    *exported,
                    None,
                );
                for v in &decl.variants {
                    // `Circle(float r)`: arity and field types for the checker.
                    let fields: Vec<String> = v.fields.iter().map(|f| format!("{} {}", f.ty.render(), f.name)).collect();
                    let signature = if fields.is_empty() {
                        format!("{}::{}", decl.name, v.name)
                    } else {
                        format!("{}::{}({})", decl.name, v.name, fields.join(", "))
                    };
                    let mut variant = leaf(v.pos, &v.name, SymKind::Variant, signature, true, None);
                    if !v.fields.is_empty() {
                        variant.arity = Some(v.fields.len());
                        for f in &v.fields {
                            variant.children.push(leaf(f.pos, &f.name, SymKind::Field, format!("{} {}", f.ty.render(), f.name), true, Some(f.ty.render())));
                        }
                    }
                    sym.children.push(variant);
                }
                symbols.push(sym);
            }
            Item::TypeAlias { name, exported, pos, shape } => {
                let builtin = |t: &TypeName| {
                    matches!(t.base.as_str(), "number" | "float" | "string" | "bool" | "array" | "dictionary" | "optional" | "void")
                        || crate::stdlib::is_numeric_type(&t.base)
                };
                match shape {
                    // `def Named = Base & { string Describe() }`
                    Some(sh) if !sh.members.is_empty() || (sh.parts.len() > 1 && sh.parts.iter().any(|p| !builtin(p))) => {
                        let parts: Vec<String> = sh.parts.iter().map(TypeName::render).collect();
                        let mut sym = leaf(*pos, name, SymKind::Interface, String::new(), *exported, (!parts.is_empty()).then(|| parts.join(" & ")));
                        let head = if parts.is_empty() { format!("def {} = {{", name) } else { format!("def {} = {} & {{", name, parts.join(" & ")) };
                        let mut lines = vec![head];
                        for m in &sh.members {
                            let member = match &m.params {
                                Some(params) => {
                                    let list: Vec<String> = params.iter().map(|(t, n)| format!("{} {}", t.render(), n)).collect();
                                    let mut f = leaf(m.pos, &m.name, SymKind::Method, format!("{} {}.{}({})", m.ty.render(), name, m.name, list.join(", ")), true, Some(m.ty.render()));
                                    f.arity = Some(params.len());
                                    f.params = params.iter().map(|(t, _)| t.render()).collect();
                                    f
                                }
                                None => leaf(m.pos, &m.name, SymKind::Field, format!("{} {}.{}", m.ty.render(), name, m.name), true, Some(m.ty.render())),
                            };
                            lines.push(format!("    {}", member.signature.replacen(&format!("{}.", name), "", 1)));
                            sym.children.push(member);
                        }
                        lines.push("}".into());
                        sym.signature = lines.join("\n");
                        symbols.push(sym);
                    }
                    // `def Id = number`: another name for a type.
                    Some(sh) if sh.parts.len() == 1 => {
                        let target = sh.parts[0].render();
                        symbols.push(leaf(*pos, name, SymKind::TypeAlias, format!("def {} = {}", name, target), *exported, Some(target)));
                    }
                    _ => symbols.push(leaf(*pos, name, SymKind::TypeAlias, format!("def {} = ...", name), *exported, None)),
                }
            }
            Item::Global { stmt, exported } => {
                if let StmtKind::Var { name, ty, pos, init, .. } = &stmt.kind {
                    let ty_text = ty.as_ref().map(TypeName::render).unwrap_or_else(|| "auto".into());
                    let signature = var_signature(&ty_text, name, init.as_ref());
                    symbols.push(leaf(*pos, name, SymKind::Variable, signature, *exported, ty.as_ref().map(TypeName::render)));
                }
            }
            // `return { Teste = func() -> void { ... }, Version = 2 }` at the
            // top level: the table's keys are members of the module.
            Item::Stmt(Stmt { kind: StmtKind::Return(Some(Expr { kind: ExprKind::DictLit(entries), line, .. })), .. }) => {
                for (key, value) in entries {
                    let name = match key {
                        DictKey::Name(n) => n.clone(),
                        DictKey::Expr(Expr { kind: ExprKind::Str(s), .. }) => s.to_string(),
                        _ => continue,
                    };
                    if symbols.iter().any(|s| s.name == name) {
                        continue;
                    }
                    let sym = match &value.kind {
                        ExprKind::Lambda(decl) => {
                            let mut f = function_sym(decl, None, text, path, true, SymKind::Function);
                            f.signature = f.signature.replacen(&decl.name, &name, 1);
                            f.name = name;
                            f
                        }
                        _ => {
                            let pos = Pos { line: value.line.max(*line), col: 1 };
                            leaf(pos, &name, SymKind::Variable, format!("{} = {}", name, render_expr(value)), true, literal_type(value))
                        }
                    };
                    symbols.push(sym);
                }
            }
            Item::Stmt(_) => {}
        }
    }
    FileIndex { path: path.to_path_buf(), symbols, links, roblox: None, side: "" }
}

impl FileIndex {
    pub fn find(&self, name: &str) -> Option<&Sym> {
        self.symbols.iter().find(|s| s.name == name)
    }

    /// A name written without a module: one of this file, else a class, data
    /// type or enum of Roblox. With the index that declares it.
    pub fn visible(&self, name: &str) -> Option<(&FileIndex, &Sym)> {
        match self.find(name) {
            Some(s) => Some((self, s)),
            None => self.roblox.as_deref().and_then(|r| r.find(name).map(|s| (&r.index, s))),
        }
    }

    /// The type of a Roblox value: `Workspace`, `Vector3` (its static
    /// members) or the alias of `link @roblox.Players as Players`.
    pub fn roblox_value(&self, name: &str) -> Option<&Sym> {
        let api = self.roblox.as_deref()?;
        match self.find(name) {
            Some(s) => Some(s).filter(|s| s.kind == SymKind::Variable && s.ty.as_deref().and_then(roblox::type_name).is_some()),
            None => api.value(name),
        }
    }

    /// `Enum.Material`, unless the file has something else called Enum.
    pub fn roblox_enum(&self, owner: &str, name: &str) -> Option<&Sym> {
        if owner != "Enum" || self.find("Enum").is_some() {
            return None;
        }
        self.roblox.as_deref()?.find(&format!("Enum.{}", name)).filter(|s| s.kind == SymKind::Enum)
    }

    /// Innermost function or method containing `line`, with its def if any.
    pub fn enclosing(&self, line: usize) -> (Option<&Sym>, Option<&Sym>) {
        for s in &self.symbols {
            if s.kind == SymKind::Function && s.pos.line <= line && line <= s.end_line {
                return (Some(s), None);
            }
            if s.kind == SymKind::Def && s.pos.line <= line && line <= s.end_line {
                let method = s.children.iter().find(|m| m.kind == SymKind::Method && m.pos.line <= line && line <= m.end_line);
                return (method, Some(s));
            }
        }
        (None, None)
    }
}

// ==================================================================== checker

struct Checker<'a> {
    a: &'a Analysis,
    index: &'a FileIndex,
    diags: Vec<Diag>,
    scopes: Vec<HashMap<String, Option<String>>>,
    def: Option<&'a Sym>,
    /// Loops around the statement being checked (for `break`/`continue`).
    loops: usize,
    /// Inside the body of a `defer`: return, and break/continue of an outer
    /// loop, cannot leave it.
    in_defer: bool,
    /// Inside `comptime { }`: how many scopes were open outside it (their
    /// variables do not exist yet while compiling).
    comptime: Option<usize>,
    program: Option<&'a Program>,
    /// Type parameters in scope: `def Box<T>`, `template<typename T>`.
    generics: Vec<String>,
    /// Parameters of the function being checked (a local must not hide them).
    params: Vec<String>,
    /// Line of the top-level statement being checked; None inside functions
    /// and lambdas, whose code runs later.
    top_line: Option<usize>,
}

impl<'a> Checker<'a> {
    fn column_of(&self, line: usize, name: &str) -> usize {
        self.a
            .tokens
            .iter()
            .find(|t| t.line == line && t.kind == Tk::Ident && t.text == name)
            .map(|t| t.column)
            .unwrap_or(1)
    }

    fn error(&mut self, line: usize, name: &str, message: String) {
        self.error_help(line, name, message, None);
    }

    fn error_help(&mut self, line: usize, name: &str, message: String, help: Option<String>) {
        let col = self.column_of(line, name);
        self.diags.push(Diag { line, col, len: name.chars().count().max(1), severity: Severity::Error, message, help });
    }

    /// Names visible here, for "did you mean" suggestions.
    fn visible_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.scopes.iter().flat_map(|s| s.keys().cloned()).collect();
        names.extend(self.index.symbols.iter().map(|s| s.name.clone()));
        names.extend(BUILTINS.iter().map(|(b, _, _)| b.to_string()));
        names.extend(self.a.linked.keys().filter(|k| !k.starts_with('\0')).cloned());
        if let Some(api) = self.index.roblox.as_deref() {
            names.extend(api.values().map(|s| s.name.clone()));
        }
        names
    }

    fn is_local(&self, name: &str) -> bool {
        self.scopes.iter().rev().any(|s| s.contains_key(name))
    }

    fn declare(&mut self, name: &str, ty: Option<String>, line: usize) {
        if let Some(scope) = self.scopes.last_mut() {
            if scope.contains_key(name) {
                let msg = format!("'{}' is already declared in this scope", name);
                self.error(line, name, msg);
                return;
            }
            scope.insert(name.to_string(), ty);
        }
    }

    fn check_program(&mut self, program: &'a Program) {
        self.program = Some(program);
        // Top-level names may be declared twice by mistake.
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for s in &self.index.symbols {
            if let Some(first) = seen.insert(&s.name, s.pos.line) {
                let msg = format!("'{}' is already declared on line {}", s.name, first);
                self.diags.push(Diag { line: s.pos.line, col: s.pos.col, len: s.name.len(), severity: Severity::Error, message: msg, help: None });
            }
        }
        // `<<{ !name X }>>` must name what it documents (the compiler refuses
        // it otherwise, so say it here too).
        let mut documented: Vec<&Sym> = self.index.symbols.iter().collect();
        documented.extend(self.index.symbols.iter().flat_map(|s| s.children.iter()));
        for s in documented {
            if let Some((_, named)) = s.docs.iter().find(|(tag, _)| tag == "name") {
                if named != &s.name {
                    self.diags.push(Diag {
                        line: s.pos.line,
                        col: s.pos.col,
                        len: s.name.chars().count(),
                        severity: Severity::Error,
                        message: format!("doc comment names '{}' but documents '{}'", named, s.name),
                        help: Some(format!("write !name {} (a longer title goes in !desc)", s.name)),
                    });
                }
            }
        }
        self.scopes.push(HashMap::new());
        for item in &program.items {
            match item {
                Item::Function { decl, .. } => self.check_function(decl, None),
                Item::Def { decl, .. } => {
                    if decl.is_extern {
                        for field in &decl.fields {
                            let fine = field.ty.args.is_empty() && crate::ffi::CType::from_name(&field.ty.base).map(|c| c.is_number()).unwrap_or(false);
                            if !fine {
                                let col = self.column_of(field.pos.line, &field.name);
                                self.diags.push(Diag {
                                    line: field.pos.line,
                                    col,
                                    len: field.name.chars().count(),
                                    severity: Severity::Error,
                                    message: format!("field {} of extern def {} must be a C number, not {}", field.name, decl.name, field.ty.render()),
                                    help: Some("a C struct holds i8 to u64, number, float, f32 and bool fields".into()),
                                });
                            }
                        }
                        if let Some(b) = &decl.base {
                            let col = self.column_of(decl.pos.line, &decl.name);
                            self.diags.push(Diag {
                                line: decl.pos.line,
                                col,
                                len: decl.name.chars().count(),
                                severity: Severity::Error,
                                message: format!("extern def {} cannot inherit from {}", decl.name, b.render()),
                                help: Some("an extern def is laid out as a C struct, which has no base".into()),
                            });
                        }
                    }
                    let def_sym = self.index.find(&decl.name);
                    // `def Orphan:Missing`: the base must be a def.
                    if let (Some(d), Some(written)) = (def_sym, decl.base.as_ref()) {
                        let qualified_unknown_alias = written.base.split_once('.').map(|(a, _)| !self.a.linked.contains_key(a)).unwrap_or(false);
                        let base_name = written.base.rsplit('.').next().unwrap_or(&written.base);
                        let same_file = if written.base.contains('.') { None } else { self.index.find(base_name) };
                        if let Some(other) = same_file.filter(|o| o.kind != SymKind::Def) {
                            let col = self.column_of(decl.pos.line, base_name);
                            self.diags.push(Diag {
                                line: decl.pos.line,
                                col,
                                len: base_name.chars().count(),
                                severity: Severity::Error,
                                message: format!("'{}' is not a def, so {} cannot inherit from it", other.name, decl.name),
                                help: Some("a def can only inherit from another def".into()),
                            });
                        } else if let Some((_, base)) = base_of(d, self.index, &self.a.linked).filter(|(_, b)| (b.signature.starts_with("final ") || b.signature.starts_with("extern "))) {
                            let col = self.column_of(decl.pos.line, base_name);
                            self.diags.push(Diag {
                                line: decl.pos.line,
                                col,
                                len: base_name.chars().count(),
                                severity: Severity::Error,
                                message: format!("{} is final, so {} cannot inherit from it", base.name, decl.name),
                                help: Some(format!("remove 'final' from def {}, or make {} a separate def", base.name, decl.name)),
                            });
                        } else if let Some(cycle) = inheritance_loop(d, self.index, &self.a.linked) {
                            let col = self.column_of(decl.pos.line, base_name);
                            self.diags.push(Diag {
                                line: decl.pos.line,
                                col,
                                len: base_name.chars().count(),
                                severity: Severity::Error,
                                message: format!("def inheritance loops: {}", cycle),
                                help: Some("one of these defs must not inherit from the others".into()),
                            });
                        } else if base_of(d, self.index, &self.a.linked).is_none() && !qualified_unknown_alias {
                            let name = written.base.rsplit('.').next().unwrap_or(&written.base).to_string();
                            let defs = self.index.symbols.iter().filter(|s| s.kind == SymKind::Def && s.name != decl.name).map(|s| s.name.as_str());
                            let help = crate::diag::closest(&name, defs).map(|c| format!("did you mean '{}'?", c));
                            let msg = format!("unknown base def '{}' for def {}", written.base, decl.name);
                            let col = self.column_of(decl.pos.line, &name);
                            self.diags.push(Diag { line: decl.pos.line, col, len: name.chars().count(), severity: Severity::Error, message: msg, help });
                        }
                    }
                    // `def Player:Pair` where Pair is `def Pair<K, V>`: K and V stay open.
                    if let (Some(d), Some(written)) = (def_sym, decl.base.as_ref()) {
                        if let Some((_, base)) = base_of(d, self.index, &self.a.linked) {
                            if !base.params.is_empty() && written.args.len() != base.params.len() {
                                let name = written.base.rsplit('.').next().unwrap_or(&written.base).to_string();
                                let col = self.column_of(decl.pos.line, &name);
                                let example = format!("{}<{}>", written.base, vec!["number"; base.params.len()].join(", "));
                                self.diags.push(Diag {
                                    line: decl.pos.line,
                                    col,
                                    len: name.chars().count(),
                                    severity: Severity::Warning,
                                    message: format!(
                                        "def {} has type parameters <{}>: without them, its members keep the types {}",
                                        base.name,
                                        base.params.join(", "),
                                        base.params.join(", ")
                                    ),
                                    help: Some(format!("give the types, for example: def {}:{}", decl.name, example)),
                                });
                            }
                        }
                    }
                    let saved_generics = std::mem::replace(&mut self.generics, decl.type_params.clone());
                    for f in &decl.fields {
                        self.check_type(&f.ty, f.pos.line);
                        if let Some(d) = &f.default {
                            self.expr(d);
                        }
                    }
                    for m in &decl.methods {
                        self.check_function(m, def_sym);
                    }
                    self.generics = saved_generics;
                }
                Item::Global { stmt, .. } => {
                    if let StmtKind::Var { init, ty, pos, .. } = &stmt.kind {
                        if let Some(e) = init {
                            self.top_line = Some(stmt.line);
                            self.expr(e);
                            self.top_line = None;
                        }
                        if let Some(t) = ty {
                            self.check_type(t, pos.line);
                            if let (Some(e), true) = (init, crate::stdlib::is_numeric_type(&t.base)) {
                                self.check_typed(t, e, pos.line);
                            }
                            if let Some(e) = init {
                                self.check_abstract_literal(t, e, pos.line);
                            }
                        }
                    }
                }
                Item::Stmt(stmt) => {
                    self.top_line = Some(stmt.line);
                    self.stmt(stmt);
                    self.top_line = None;
                }
                _ => {}
            }
        }
        self.scopes.pop();
    }

    /// The C field types of the `extern def` called `name` in this file.
    fn extern_fields(&self, name: &str) -> Option<Vec<crate::ffi::CType>> {
        self.program?.items.iter().find_map(|item| match item {
            Item::Def { decl, .. } if decl.is_extern && decl.name == name => {
                Some(decl.fields.iter().filter_map(|f| crate::ffi::CType::from_name(&f.ty.base)).collect())
            }
            _ => None,
        })
    }

    /// Adds to `wrong` each part of `t` that cannot cross into C as a
    /// `what` ("parameter", "result", "callback parameter", "callback result").
    fn extern_type(&self, t: &TypeName, what: &'static str, wrong: &mut Vec<(String, &'static str)>) {
        use crate::ffi::CType;
        let plain = if t.args.is_empty() { CType::from_name(&t.base) } else { None };
        let ok = match what {
            "parameter" => {
                if t.base == "func" && !t.args.is_empty() {
                    let (last, params) = t.args.split_last().unwrap();
                    if params.len() > crate::ffi::MAX_CALLBACK_ARGS {
                        wrong.push((format!("callback with {} parameters (at most {})", params.len(), crate::ffi::MAX_CALLBACK_ARGS), what));
                    }
                    for p in params {
                        self.extern_type(p, "callback parameter", wrong);
                    }
                    self.extern_type(last, "callback result", wrong);
                    return;
                }
                plain.map(|c| c != CType::Void).unwrap_or(false)
                    || (t.base == "array" && t.args.len() == 1 && t.args[0].args.is_empty() && CType::from_name(&t.args[0].base).map(|c| c.is_number()).unwrap_or(false))
                    || (t.args.is_empty() && self.extern_fields(&t.base).is_some())
            }
            "result" => {
                plain.is_some()
                    || (t.args.is_empty()
                        && self.extern_fields(&t.base).map(|f| !f.is_empty() && crate::ffi::Layout::new(&t.base, f).fits_register()).unwrap_or(false))
            }
            "callback parameter" => plain.map(|c| !c.is_float() && c != CType::Void).unwrap_or(false) || (t.args.is_empty() && self.extern_fields(&t.base).is_some()),
            _ => plain.map(|c| !c.is_float()).unwrap_or(false),
        };
        if !ok {
            wrong.push((t.render(), what));
        }
    }

    fn check_function(&mut self, f: &'a FnDecl, def: Option<&'a Sym>) {
        let saved = self.def;
        let saved_loops = std::mem::take(&mut self.loops);
        let saved_generics = self.generics.clone();
        self.generics.extend(f.type_params.iter().cloned());
        self.def = def;
        let saved_params = std::mem::replace(&mut self.params, f.params.clone());
        let saved_top = self.top_line.take();
        self.check_type(&f.ret, f.pos.line);
        let mut scope = HashMap::new();
        for (name, ty) in f.params.iter().zip(&f.param_types) {
            self.check_type(ty, f.pos.line);
            scope.insert(name.clone(), Some(ty.render()));
        }
        self.scopes.push(scope);
        self.block(&f.body);
        self.scopes.pop();
        // `number Half(number x) { if (x > 0) { return x / 2 } }`: some path
        // reaches the end without a value.
        for (attr, _) in &f.attrs {
            let col = self.column_of(f.pos.line, &f.name);
            let problem = match attr.as_str() {
                "mustuse" if f.ret.base == "void" => Some((
                    format!("!mustuse on {}, which returns nothing", f.name),
                    "remove !mustuse, or give the function a result type",
                )),
                "test" if def.is_some() => Some((format!("!test on the method {}: only functions can be tests", f.name), "move the test out of the def")),
                "test" if !f.params.is_empty() => Some((
                    format!("!test function {} cannot take parameters", f.name),
                    "clpp-boot test calls it without arguments",
                )),
                _ => None,
            };
            if let Some((message, help)) = problem {
                self.diags.push(Diag { line: f.pos.line, col, len: f.name.chars().count(), severity: Severity::Error, message, help: Some(help.into()) });
            }
        }
        // `extern "c" i32 abs(i32 x)`: only types C understands cross over.
        if f.ext.is_some() {
            let col = self.column_of(f.pos.line, &f.name);
            let mut wrong = Vec::new();
            for t in &f.param_types {
                self.extern_type(t, "parameter", &mut wrong);
            }
            self.extern_type(&f.ret, "result", &mut wrong);
            for (ty, what) in wrong {
                self.diags.push(Diag {
                    line: f.pos.line,
                    col,
                    len: f.name.chars().count(),
                    severity: Severity::Error,
                    message: format!("extern {} cannot take a {} as a {}", f.name, ty, what),
                    help: Some(EXTERN_TYPES_HELP.into()),
                });
            }
        }
        let returns_value = !matches!(f.ret.base.as_str(), "void" | "auto") && f.ext.is_none();
        if returns_value {
            if let Some(program) = self.program {
                if !always_returns(&f.body, program) {
                    let col = self.column_of(f.pos.line, &f.name);
                    self.diags.push(Diag {
                        line: f.pos.line,
                        col,
                        len: f.name.chars().count(),
                        severity: Severity::Error,
                        message: format!("{} can reach its end without returning a {}", f.name, f.ret.render()),
                        help: Some("end every path with return (add a return after the last if, or an else), or report(...) an error".into()),
                    });
                }
            }
        }
        self.def = saved;
        self.loops = saved_loops;
        self.generics = saved_generics;
        self.params = saved_params;
        self.top_line = saved_top;
    }

    fn block(&mut self, stmts: &'a [Stmt]) {
        self.scopes.push(HashMap::new());
        let mut warned = false;
        for (i, s) in stmts.iter().enumerate() {
            // A `return` after `report(...)` is a harmless habit; only code
            // that does something is worth a warning.
            let jump = matches!(s.kind, StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue);
            if !warned && i > 0 && !jump {
                if let Some(program) = self.program {
                    if ends(std::slice::from_ref(&stmts[i - 1]), program, true, 0) {
                        warned = true;
                        self.diags.push(Diag {
                            line: s.line,
                            col: 1,
                            len: 0,
                            severity: Severity::Warning,
                            message: "this code never runs: the statement before it always leaves".into(),
                            help: Some("remove it, or move it before the return/break/continue/report".into()),
                        });
                    }
                }
            }
            self.stmt(s);
        }
        self.scopes.pop();
    }

    fn stmt(&mut self, s: &'a Stmt) {
        match &s.kind {
            StmtKind::Var { name, ty, init, pos, .. } => {
                if self.params.contains(name) && self.scopes.len() >= 2 {
                    let col = self.column_of(pos.line, name);
                    self.diags.push(Diag {
                        line: pos.line,
                        col,
                        len: name.chars().count(),
                        severity: Severity::Warning,
                        message: format!("'{}' hides the parameter '{}'", name, name),
                        help: Some(format!("give it another name, or assign the parameter: {} = ...", name)),
                    });
                }
                if let Some(e) = init {
                    self.expr(e);
                }
                if let Some(t) = ty {
                    self.check_type(t, pos.line);
                    if let (Some(e), true) = (init, crate::stdlib::is_numeric_type(&t.base)) {
                        self.check_typed(t, e, pos.line);
                    }
                    if let Some(e) = init {
                        self.check_abstract_literal(t, e, pos.line);
                    }
                }
                self.declare(name, ty.as_ref().map(TypeName::render), pos.line);
            }
            StmtKind::Expr(e) => self.expr(e),
            StmtKind::Block(b) => self.block(b),
            StmtKind::If(c, then, otherwise) => {
                self.expr(c);
                self.block(then);
                if let Some(o) = otherwise {
                    self.block(o);
                }
            }
            StmtKind::While(c, b) => {
                self.expr(c);
                self.loops += 1;
                self.block(b);
                self.loops -= 1;
            }
            StmtKind::DoWhile(b, c) => {
                self.loops += 1;
                self.block(b);
                self.loops -= 1;
                self.expr(c);
            }
            StmtKind::ForIn { name, iterable, body, .. } => {
                self.expr(iterable);
                let mut scope = HashMap::new();
                scope.insert(name.clone(), None);
                self.scopes.push(scope);
                self.loops += 1;
                self.block(body);
                self.loops -= 1;
                self.scopes.pop();
            }
            StmtKind::Match(subject, arms) => {
                self.expr(subject);
                for arm in arms {
                    // `Shape::Circle(r) =>`: r is a name the case declares.
                    let mut bound = HashMap::new();
                    for p in arm.patterns.iter().flatten() {
                        match crate::ast::variant_pattern(p) {
                            Some((_, _, names)) => {
                                if let ExprKind::Call(callee, _) = &p.kind {
                                    self.expr(callee);
                                }
                                for n in names {
                                    match &n.kind {
                                        ExprKind::Ident(name) => {
                                            if name != "_" {
                                                bound.insert(name.clone(), None);
                                            }
                                        }
                                        _ => self.error_help(
                                            n.line,
                                            "",
                                            "a match pattern takes names for the fields: write a name or _".into(),
                                            Some("for example: Shape::Circle(radius) => ...".into()),
                                        ),
                                    }
                                }
                            }
                            None => self.expr(p),
                        }
                    }
                    self.scopes.push(bound);
                    self.block(&arm.body);
                    self.scopes.pop();
                }
            }
            StmtKind::Guard(c, b) => {
                self.expr(c);
                self.block(b);
                if !self.program.map(|p| leaves(b, p)).unwrap_or(true) {
                    self.error_help(
                        s.line,
                        "guard",
                        "the else block of 'guard' must leave: end it with return, break, continue or report(...)".into(),
                        Some("for example: guard (value != null) else { return }".into()),
                    );
                }
            }
            StmtKind::Try { body, catches } => {
                self.block(body);
                for c in catches {
                    let mut scope = HashMap::new();
                    if let Some(b) = &c.binding {
                        scope.insert(b.clone(), Some(c.ty.as_ref().map(TypeName::render).unwrap_or_else(|| "string".into())));
                    }
                    if let Some(t) = &c.ty {
                        self.check_catch_type(t, c.line);
                    }
                    self.scopes.push(scope);
                    self.block(&c.body);
                    self.scopes.pop();
                }
            }
            StmtKind::Defer(b) => {
                let saved_loops = std::mem::take(&mut self.loops);
                let saved_defer = std::mem::replace(&mut self.in_defer, true);
                self.block(b);
                self.loops = saved_loops;
                self.in_defer = saved_defer;
            }
            StmtKind::Return(value) if self.in_defer => {
                if let Some(e) = value {
                    self.expr(e);
                }
                self.error_help(
                    s.line,
                    "return",
                    "'return' cannot leave a defer".into(),
                    Some("a defer runs while its block is ending; it cannot return or jump out (put the return before it)".into()),
                );
            }
            StmtKind::Break | StmtKind::Continue if self.loops == 0 && self.in_defer => {
                let word = if matches!(s.kind, StmtKind::Break) { "break" } else { "continue" };
                self.error_help(
                    s.line,
                    word,
                    format!("'{}' cannot leave a defer", word),
                    Some("a defer runs while its block is ending; only a loop inside the defer can use break/continue".into()),
                );
            }
            StmtKind::Return(Some(e)) => self.expr(e),
            StmtKind::Break | StmtKind::Continue if self.loops == 0 => {
                let word = if matches!(s.kind, StmtKind::Break) { "break" } else { "continue" };
                self.error_help(s.line, word, format!("'{}' outside of a loop", word), Some("use it inside while, do or for".into()));
            }
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => {}
        }
    }

    /// `(Type value)` and `Type name = literal`: the type must exist and a
    /// literal must fit in a sized number type.
    /// The type of `value:is<T>` must exist.
    fn check_type_word(&mut self, ty: &TypeName, line: usize) {
        let name = ty.base.as_str();
        let builtin = matches!(name, "string" | "bool" | "array" | "dictionary" | "optional" | "func") || crate::stdlib::is_numeric_type(name);
        if !builtin && !name.contains('.') && !self.is_local(name) {
            match self.global(name) {
                Some(s) if matches!(s.kind, SymKind::Def | SymKind::Enum | SymKind::TypeAlias | SymKind::Interface) => {}
                Some(s) => {
                    let msg = format!("'{}' is not a type", s.name);
                    self.error(line, name, msg);
                }
                None => {
                    let mut types: Vec<String> = crate::stdlib::NUMERIC_TYPES.iter().map(|t| t.to_string()).collect();
                    types.extend(["string", "bool", "array", "dictionary", "optional", "func"].iter().map(|t| t.to_string()));
                    types.extend(self.index.symbols.iter().filter(|s| matches!(s.kind, SymKind::Def | SymKind::Enum)).map(|s| s.name.clone()));
                    let help = crate::diag::closest(name, types.iter().map(String::as_str)).map(|c| format!("did you mean '{}'?", c));
                    self.error_help(line, name, format!("unknown type '{}'", name), help);
                }
            }
        } else {
            self.check_type(ty, line);
        }
    }

    fn check_typed(&mut self, ty: &TypeName, value: &Expr, line: usize) {
        let name = ty.base.as_str();
        let builtin = matches!(name, "string" | "bool" | "array" | "dictionary") || crate::stdlib::is_numeric_type(name);
        if !builtin && !name.contains('.') && !self.is_local(name) {
            match self.global(name) {
                Some(s) if matches!(s.kind, SymKind::Def | SymKind::Enum | SymKind::TypeAlias | SymKind::Interface) => {}
                Some(s) => {
                    let msg = format!("'{}' is not a type", s.name);
                    self.error(line, name, msg);
                }
                None => {
                    let mut types: Vec<String> = crate::stdlib::NUMERIC_TYPES.iter().map(|t| t.to_string()).collect();
                    types.extend(["string", "bool", "array", "dictionary"].iter().map(|t| t.to_string()));
                    types.extend(
                        self.index.symbols.iter().filter(|s| matches!(s.kind, SymKind::Def | SymKind::Enum)).map(|s| s.name.clone()),
                    );
                    let help = crate::diag::closest(name, types.iter().map(String::as_str)).map(|c| format!("did you mean '{}'?", c));
                    self.error_help(line, name, format!("unknown type '{}'", name), help);
                }
            }
        } else {
            self.check_type(ty, line);
        }
        if crate::stdlib::is_numeric_type(name) {
            let literal = match &value.kind {
                ExprKind::Int(i) => Some(crate::stdlib::SVal::Int(*i)),
                ExprKind::Float(f) => Some(crate::stdlib::SVal::Float(*f)),
                ExprKind::Unary(op, inner) if op == "-" => match inner.kind {
                    ExprKind::Int(i) => Some(crate::stdlib::SVal::Int(-i)),
                    ExprKind::Float(f) => Some(crate::stdlib::SVal::Float(-f)),
                    _ => None,
                },
                _ => None,
            };
            if let Some(v) = literal {
                if let Err(message) = crate::stdlib::coerce(name, &v, true) {
                    let help = if message.contains("whole number") {
                        Some(format!("use a whole number, or a float type: (f32 {})", v.text()))
                    } else {
                        Some("use a wider type such as i32, i64 or f64".to_string())
                    };
                    self.error_help(line, name, message, help);
                }
            }
        }
    }

    /// Checks that a written type refers to something real: a built-in type,
    /// a type parameter, a def/enum/alias/interface here, or `Module.Type`.
    fn check_type(&mut self, t: &TypeName, line: usize) {
        let name = t.base.as_str();
        // `typeof(lives)`: the first name must exist.
        if let Some(path) = name.strip_prefix("typeof:") {
            let first = path.split('.').next().unwrap_or("");
            if self.global(first).is_none() && !self.is_local(first) {
                self.error_help(line, first, format!("'{}' is not defined", first), Some("typeof takes a variable declared before it".into()));
            }
            return;
        }
        let builtin = matches!(
            name,
            "number" | "float" | "string" | "bool" | "void" | "auto" | "array" | "dictionary" | "optional" | "func" | "any" | "null"
        ) || crate::stdlib::is_numeric_type(name);
        if !name.contains('.') && !builtin && !self.generics.iter().any(|g| g == name) {
            match self.global(name) {
                Some(s) if matches!(s.kind, SymKind::Def | SymKind::Enum | SymKind::TypeAlias | SymKind::Interface) => {}
                Some(s) => {
                    let msg = format!("'{}' is not a type", s.name);
                    self.error_help(line, name, msg, Some("a type is a def, an enum class, an alias (def X = ...) or a built-in type".into()));
                }
                None => {
                    let mut types: Vec<String> = crate::stdlib::NUMERIC_TYPES.iter().map(|t| t.to_string()).collect();
                    types.extend(["number", "float", "string", "bool", "void", "array", "dictionary", "optional", "func"].iter().map(|t| t.to_string()));
                    types.extend(self.generics.iter().cloned());
                    types.extend(
                        self.index
                            .symbols
                            .iter()
                            .filter(|s| matches!(s.kind, SymKind::Def | SymKind::Enum | SymKind::TypeAlias | SymKind::Interface))
                            .map(|s| s.name.clone()),
                    );
                    if let Some(api) = self.index.roblox.as_deref() {
                        types.extend(api.types().map(|s| s.name.clone()));
                    }
                    let habit = match name {
                        "let" | "var" | "val" => Some("CL++ declares with a type or auto: auto x = 5, number x = 5".to_string()),
                        "function" | "fn" | "fun" | "def" => Some("write the return type first: number Add(number a, number b) { ... } (void when it returns nothing)".to_string()),
                        "int" | "integer" | "long" => Some("whole numbers are 'number' (or i32, i64, u8, ...)".to_string()),
                        "double" | "real" => Some("fractions are 'float' (or f32, f64)".to_string()),
                        "str" | "String" => Some("text is 'string'".to_string()),
                        "boolean" | "Bool" => Some("true/false is 'bool'".to_string()),
                        _ => None,
                    };
                    let help = habit.or_else(|| {
                        crate::diag::closest(name, types.iter().map(String::as_str))
                            .map(|c| format!("did you mean '{}'?", c))
                            .or_else(|| Some(format!("declare it first: def {} {{ ... }}, or link the file that exports it", name)))
                    });
                    self.error_help(line, name, format!("unknown type '{}'", name), help);
                }
            }
        }
        if let Some((alias, member)) = t.base.split_once('.') {
            if self.is_local(alias) {
                return;
            }
            if self.index.roblox_enum(alias, member).is_some() {
                return;
            }
            if let (Some(api), "Enum", None) = (self.index.roblox.as_deref(), alias, self.index.find("Enum")) {
                self.unknown_roblox_enum(api, member, line);
                return;
            }
            if !self.a.linked.contains_key(alias) {
                let help = crate::diag::closest(alias, self.a.linked.keys().filter(|k| !k.starts_with('\0')).map(String::as_str)).map(|c| format!("did you mean '{}.{}'?", c, member));
                self.error_help(line, alias, format!("unknown module '{}' in type '{}'", alias, t.base), help.or_else(|| Some(format!("link it first: link \"./file.clp\" as {}", alias))));
            }
            if let Some(linked) = self.a.linked.get(alias) {
                match linked.find(member) {
                    None => {
                        let msg = format!("module {} has no type '{}'", alias, member);
                        let help = crate::diag::closest(member, linked.symbols.iter().filter(|s| s.exported && matches!(s.kind, SymKind::Def | SymKind::Enum | SymKind::TypeAlias | SymKind::Interface)).map(|s| s.name.as_str()))
                            .map(|c| format!("did you mean '{}.{}'?", alias, c));
                        self.error_help(line, member, msg, help);
                    }
                    Some(s) if !s.exported => {
                        let msg = format!("'{}' is not exported by {}", member, alias);
                        self.error(line, member, msg);
                    }
                    _ => {}
                }
            }
        }
        for arg in &t.args {
            self.check_type(arg, line);
        }
    }

    fn global(&self, name: &str) -> Option<&'a Sym> {
        self.index.visible(name).map(|(_, s)| s)
    }

    fn unknown_roblox_enum(&mut self, api: &Api, name: &str, line: usize) {
        let help = crate::diag::closest(name, api.enums().filter_map(|s| s.name.strip_prefix("Enum."))).map(|c| format!("did you mean 'Enum.{}'?", c));
        self.error_help(line, name, format!("Roblox has no enum called '{}'", name), help);
    }

    fn linked_member(&mut self, alias: &str, member: &str, line: usize) -> Option<&'a Sym> {
        let linked = self.a.linked.get(alias)?;
        match linked.find(member) {
            None => {
                let msg = format!("module {} has no member '{}'", alias, member);
                let help = crate::diag::closest(member, linked.symbols.iter().filter(|s| s.exported).map(|s| s.name.as_str()))
                    .map(|c| format!("did you mean '{}.{}'?", alias, c));
                self.error_help(line, member, msg, help);
                None
            }
            Some(s) if !s.exported => {
                let msg = format!("'{}' is not exported by {} (add 'export' to its declaration)", member, alias);
                self.error(line, member, msg);
                None
            }
            Some(s) => Some(s),
        }
    }

    /// `Shape s = { ... }` where Shape is abstract: the literal would create it.
    fn check_abstract_literal(&mut self, ty: &TypeName, init: &Expr, line: usize) {
        if crate::types::TypeChecker::literal_fields(init).is_none() {
            return;
        }
        let base = if ty.base == "optional" { ty.args.first().map(|a| a.base.as_str()).unwrap_or("") } else { ty.base.as_str() };
        let sym = match base.split_once('.') {
            Some((alias, n)) => self.a.linked.get(alias).and_then(|l| l.find(n)),
            None => self.global(base),
        };
        if let Some(def) = sym.filter(|s| s.kind == SymKind::Def && s.signature.starts_with("abstract ")) {
            let msg = format!("{} is abstract: it is only a base, it cannot be created", def.name);
            self.error_help(line, &def.name.clone(), msg, Some("declare the variable with a def that inherits from it, or give it an existing object".into()));
        }
    }

    fn is_module_alias(&self, name: &str) -> bool {
        !self.is_local(name) && self.a.linked.contains_key(name)
    }

    fn this_member(&mut self, name: &str, line: usize) -> Option<&'a Sym> {
        match self.def {
            None => {
                self.error(line, name, "'@' members can only be used inside a def method".into());
                None
            }
            Some(def) => match member_in_chain(def, self.index, &self.a.linked, name) {
                Some(m) => Some(m),
                None => {
                    let msg = format!("def {} has no member '{}'", def.name, name);
                    let members = all_members(def, self.index, &self.a.linked);
                    let help = crate::diag::closest(name, members.iter().map(|c| c.name.as_str()))
                        .map(|c| format!("did you mean '@{}'?", c))
                        .or_else(|| Some(format!("declare it in def {}, for example: number {}", def.name, name)));
                    self.error_help(line, name, msg, help);
                    None
                }
            },
        }
    }

    /// `catch (NotFound e)`: the type must be a def, or `any` for everything.
    fn check_catch_type(&mut self, t: &TypeName, line: usize) {
        if t.base == "any" {
            return;
        }
        let name = t.base.rsplit('.').next().unwrap_or(&t.base).to_string();
        let found = match t.base.split_once('.') {
            Some((alias, n)) => self.a.linked.get(alias).and_then(|l| l.find(n)).map(|s| s.kind),
            None => self.index.find(&t.base).map(|s| s.kind),
        };
        // `def Lost = NotFound`: an alias of a def is fine too.
        let alias_of_def = found == Some(SymKind::TypeAlias) && {
            // Follow the alias (here or in a linked file) until it names a def.
            let mut written = t.base.clone();
            let mut ok = false;
            for _ in 0..8 {
                let sym = match written.split_once('.') {
                    Some((alias, n)) => self.a.linked.get(alias).and_then(|l| l.find(n)),
                    None => self.index.find(&written),
                };
                match sym {
                    Some(s) if s.kind == SymKind::Def => {
                        ok = true;
                        break;
                    }
                    Some(s) if s.kind == SymKind::TypeAlias && s.ty.is_some() => written = s.ty.clone().unwrap_or_default(),
                    _ => break,
                }
            }
            ok
        };
        match found {
            Some(SymKind::Def) => {}
            _ if alias_of_def => {}
            Some(_) => self.error_help(
                line,
                &name,
                format!("catch needs a def, but '{}' is not one", t.base),
                Some("report an object, for example: report(NotFound { Path = path }), and catch (NotFound e)".into()),
            ),
            None if t.base.contains('.') => {}
            None => {
                let defs = self.index.symbols.iter().filter(|s| s.kind == SymKind::Def).map(|s| s.name.as_str());
                let help = crate::diag::closest(&name, defs).map(|c| format!("did you mean '{}'?", c));
                self.error_help(line, &name, format!("unknown error type '{}'", t.base), help);
            }
        }
    }

    /// `zed::Get()`: members of objects are reached with `.`, not `::`.
    fn dot_help(&self, s: &Sym, member: &str) -> Option<String> {
        let (def, ctx, args, owner) = match s.kind {
            SymKind::Variable => {
                let ty = strip_optional(s.ty.as_deref()?);
                let (base, args) = crate::types::split_type(&ty);
                let (ctx, def): (&FileIndex, &Sym) = match base.split_once('.') {
                    Some((alias, name)) => {
                        let l = self.a.linked.get(alias)?;
                        (l, l.find(name)?)
                    }
                    None => self.index.visible(&base)?,
                };
                (def, ctx, args, s.name.clone())
            }
            SymKind::Def => (s, self.index, Vec::new(), format!("a {}", s.name)),
            _ => return None,
        };
        let m = typed_member(def, ctx, &self.a.linked, &args, member)?;
        let call = match (m.kind, m.arity) { (SymKind::Method, Some(0)) => "()", (SymKind::Method, _) => "(...)", _ => "" };
        Some(if s.kind == SymKind::Def {
            format!("'::' is only for enum members; '{}' belongs to each object: use '.' on {}, for example value.{}{}", member, owner, member, call)
        } else {
            format!("'::' is only for enum members; use '.': {}.{}{}", owner, member, call)
        })
    }

    /// Resolves an expression to the def it names, for `Type { ... }`.
    fn def_of(&mut self, e: &Expr) -> Option<&'a Sym> {
        match &e.kind {
            ExprKind::Ident(n) if !self.is_local(n) => self.global(n).filter(|s| s.kind == SymKind::Def),
            ExprKind::Member(base, member) => match &base.kind {
                ExprKind::Ident(alias) if self.is_module_alias(alias) => {
                    self.a.linked.get(alias.as_str())?.find(member).filter(|s| s.kind == SymKind::Def)
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn comptime_blocks(&self, name: &str) -> bool {
        let Some(base) = self.comptime else { return false };
        if self.scopes[base..].iter().any(|s| s.contains_key(name)) {
            return false;
        }
        ["post", "warn", "report", "args"].contains(&name)
            || self.is_local(name)
            || self.global(name).map(|g| g.kind == SymKind::Variable).unwrap_or(false)
    }

    /// `comptime { }` runs while compiling: no variables, no `@this`, no output.
    fn comptime_use(&mut self, line: usize, name: &str) {
        let Some(base) = self.comptime else { return };
        let inner = self.scopes[base..].iter().any(|s| s.contains_key(name));
        if name == "this" {
            let msg = "comptime cannot use @this: it runs before any object exists".to_string();
            self.error(line, "this", msg);
        } else if inner {
        } else if ["post", "warn", "report", "args"].contains(&name) && !self.is_local(name) {
            let msg = format!("comptime cannot call {}: it runs while the program is compiled", name);
            self.error(line, name, msg);
        } else if self.is_local(name) || self.global(name).map(|g| g.kind == SymKind::Variable).unwrap_or(false) {
            let msg = format!("comptime cannot use the variable '{}': it runs before the program starts", name);
            self.error_help(line, name, msg, Some("compute the value inside the block, or move it into a function".into()));
        }
    }

    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::Ident(name) if self.comptime.is_some() && self.comptime_blocks(name) => {
                self.comptime_use(e.line, name);
            }
            // `Part` alone: a class is a type, not a value like Vector3.
            ExprKind::Ident(name)
                if !self.is_local(name)
                    && self.index.find(name).is_none()
                    && self.index.roblox_value(name).is_none()
                    && self.global(name).is_some() =>
            {
                let help = format!("create one with {} {{ ... }}, or write it as the type of a variable", name);
                self.error_help(e.line, name, format!("'{}' is a Roblox class, not a value", name), Some(help));
            }
            ExprKind::Ident(name) if !self.is_local(name) && self.index.roblox_value(name).is_some() => {}
            ExprKind::Ident(name) => {
                if !self.is_local(name)
                    && self.global(name).is_none()
                    && !BUILTINS.iter().any(|(b, _, _)| b == name)
                    && !self.a.linked.contains_key(name)
                {
                    let msg = format!("'{}' is not defined", name);
                    let names = self.visible_names();
                    let standard = crate::stdlib::all_links().into_iter().find(|(_, a)| *a == name.as_str()).map(|(l, _)| l);
                    let habit = match name.as_str() {
                        "print" | "println" | "printf" | "puts" | "echo" | "console" => Some("CL++ prints with post(value)".to_string()),
                        "len" | "size" | "length" | "count" => None,
                        "self" | "this" => Some("inside a method write @Name (or @this)".to_string()),
                        "nil" | "None" | "undefined" | "NULL" | "nullptr" => Some("CL++ writes null".to_string()),
                        "True" | "False" => Some("CL++ writes true and false".to_string()),
                        _ => None,
                    };
                    let help = match standard {
                        _ if habit.is_some() => habit,
                        Some(link) => Some(format!("{} is a standard module: add  link {} as {}  at the top", name, link, name)),
                        None => crate::diag::closest(name, names.iter().map(String::as_str))
                            .map(|c| format!("did you mean '{}'?", c))
                            .or_else(|| Some(format!("declare it before using it, for example: auto {} = ...", name))),
                    };
                    self.error_help(e.line, name, msg, help);
                } else if let (Some(line), false) = (self.top_line, self.is_local(name)) {
                    // Top-level code runs in order: a global is not there yet
                    // before the line that declares it.
                    if let Some(g) = self.global(name).filter(|g| g.kind == SymKind::Variable && g.pos.line > line) {
                        let msg = format!("'{}' is used before it is declared (line {})", name, g.pos.line);
                        self.error_help(e.line, name, msg, Some(format!("move the declaration of '{}' above this line", name)));
                    }
                }
            }
            ExprKind::This if self.comptime.is_some() => self.comptime_use(e.line, "this"),
            ExprKind::This => {
                if self.def.is_none() {
                    self.diags.push(Diag {
                        line: e.line,
                        col: self.column_of(e.line, "this"),
                        len: 4,
                        severity: Severity::Error,
                        message: "'@this' can only be used inside a def method".into(),
                        help: None,
                    });
                }
            }
            ExprKind::Member(base, member) => match &base.kind {
                ExprKind::Ident(alias) if self.is_module_alias(alias) => {
                    self.linked_member(alias, member, e.line);
                }
                ExprKind::This if self.comptime.is_some() => self.comptime_use(e.line, "this"),
                ExprKind::This => {
                    self.this_member(member, e.line);
                }
                _ => self.expr(base),
            },
            ExprKind::Scope(base, variant) => {
                let enum_sym = match &base.kind {
                    ExprKind::Ident(n) if !self.is_local(n) => self.global(n),
                    ExprKind::Member(inner, n) => match &inner.kind {
                        ExprKind::Ident(alias) if self.is_module_alias(alias) => self.linked_member(alias, n, e.line),
                        ExprKind::Ident(alias) if !self.is_local(alias) && self.index.roblox.is_some() && alias == "Enum" && self.index.find("Enum").is_none() => {
                            let found = self.index.roblox_enum(alias, n);
                            if let (None, Some(api)) = (found, self.index.roblox.as_deref()) {
                                self.unknown_roblox_enum(api, n, e.line);
                                return;
                            }
                            found
                        }
                        _ => None,
                    },
                    _ => None,
                };
                match enum_sym {
                    Some(s) if s.kind == SymKind::Enum => {
                        if !s.children.iter().any(|v| &v.name == variant) {
                            let msg = format!("enum class {} has no member '{}'", s.name, variant);
                            let help = crate::diag::closest(variant, s.children.iter().map(|v| v.name.as_str())).map(|c| format!("did you mean '{}::{}'?", s.name, c));
                            self.error_help(e.line, variant, msg, help);
                        }
                    }
                    Some(s) => {
                        let msg = format!("'::' needs an enum class, but '{}' is not one", s.name);
                        let help = self.dot_help(s, variant);
                        self.error_help(e.line, &s.name.clone(), msg, help);
                    }
                    None => self.expr(base),
                }
            }
            ExprKind::Call(callee, args) => {
                let target: Option<&Sym> = match &callee.kind {
                    ExprKind::Ident(n) if !self.is_local(n) => {
                        self.expr(callee);
                        self.global(n)
                    }
                    ExprKind::Member(base, m) => match &base.kind {
                        ExprKind::Ident(alias) if self.is_module_alias(alias) => self.linked_member(alias, m, e.line),
                        ExprKind::This if self.comptime.is_some() => {
                            self.comptime_use(e.line, "this");
                            None
                        }
                        ExprKind::This => self.this_member(m, e.line),
                        _ => {
                            self.expr(callee);
                            None
                        }
                    },
                    _ => {
                        self.expr(callee);
                        None
                    }
                };
                if let Some(s) = target {
                    if let Some(n) = s.arity {
                        if n != args.len() {
                            let msg = format!("{} expects {} argument(s), got {}", s.name, n, args.len());
                            self.error_help(e.line, &s.name.clone(), msg, Some(arity_help(s)));
                        }
                    } else if s.kind == SymKind::Def && s.path != Path::new(roblox::FILE) {
                        let msg = format!("use '{} {{ Field = value }}' to create a {}", s.name, s.name);
                        self.error(e.line, &s.name.clone(), msg);
                    }
                }
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::New(type_path, fields) => {
                match self.def_of(type_path) {
                    Some(def) => {
                        if roblox::is_abstract(def) {
                            let msg = format!("{} cannot be created: Roblox does not let scripts make one", def.name);
                            self.error(e.line, &def.name.clone(), msg);
                        } else if def.path == Path::new(roblox::FILE) && def.signature.starts_with("final ") {
                            let msg = format!("{} is not created with {{ }}", def.name);
                            let help = if roblox::has_constructor(def) { Some(format!("call it: {}(...)", def.name)) } else { None };
                            self.error_help(e.line, &def.name.clone(), msg, help);
                            for (_, v) in fields {
                                self.expr(v);
                            }
                            return;
                        } else if def.signature.starts_with("abstract ") {
                            let heirs: Vec<String> = self
                                .index
                                .symbols
                                .iter()
                                .filter(|s| s.kind == SymKind::Def && s.ty.as_deref().map(|b| b.split('<').next() == Some(def.name.as_str())).unwrap_or(false))
                                .map(|s| s.name.clone())
                                .collect();
                            let help = if heirs.is_empty() {
                                format!("declare a def that inherits from it, for example: def My{}:{} {{ }}", def.name, def.name)
                            } else {
                                format!("create one of the defs that inherit from it: {}", heirs.join(", "))
                            };
                            self.error_help(e.line, &def.name.clone(), format!("{} is abstract: it is only a base, it cannot be created", def.name), Some(help));
                        }
                        // Bases are resolved from the file that declares the def.
                        let ctx = match &type_path.kind {
                            ExprKind::Member(base, _) => match &base.kind {
                                ExprKind::Ident(alias) => self.a.linked.get(alias.as_str()).unwrap_or(self.index),
                                _ => self.index,
                            },
                            _ => self.index,
                        };
                        for (name, _) in fields {
                            // The children of an instance, in Cluaupp.
                            if name == "Children" && def.path == Path::new(roblox::FILE) {
                                continue;
                            }
                            let members = all_members(def, ctx, &self.a.linked);
                            if !members.iter().any(|c| c.kind == SymKind::Field && &c.name == name) {
                                let msg = format!("def {} has no field '{}'", def.name, name);
                                let help = crate::diag::closest(name, members.iter().filter(|c| c.kind == SymKind::Field).map(|c| c.name.as_str()))
                                    .map(|c| format!("did you mean '{}'?", c));
                                self.error_help(e.line, name, msg, help);
                            }
                        }
                    }
                    None => self.expr(type_path),
                }
                for (_, v) in fields {
                    self.expr(v);
                }
            }
            ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) | ExprKind::Assign(_, a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Unary(_, a) | ExprKind::Postfix(_, a) => self.expr(a),
            ExprKind::Ternary(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            ExprKind::Lambda(decl) => {
                let mut scope = HashMap::new();
                for (name, ty) in decl.params.iter().zip(&decl.param_types) {
                    scope.insert(name.clone(), Some(ty.render()));
                }
                self.scopes.push(scope);
                let saved_loops = std::mem::take(&mut self.loops);
                let saved_defer = std::mem::replace(&mut self.in_defer, false);
                let saved_top = self.top_line.take();
                let saved_params = std::mem::replace(&mut self.params, decl.params.clone());
                self.block(&decl.body);
                self.top_line = saved_top;
                self.params = saved_params;
                self.loops = saved_loops;
                self.in_defer = saved_defer;
                self.scopes.pop();
            }
            ExprKind::Comptime(decl) => {
                let saved = self.comptime.replace(self.scopes.len());
                self.scopes.push(HashMap::new());
                let saved_loops = std::mem::take(&mut self.loops);
                let saved_defer = std::mem::replace(&mut self.in_defer, false);
                let saved_top = self.top_line.take();
                let saved_params = std::mem::take(&mut self.params);
                self.block(&decl.body);
                self.top_line = saved_top;
                self.params = saved_params;
                self.loops = saved_loops;
                self.in_defer = saved_defer;
                self.scopes.pop();
                self.comptime = saved;
            }
            ExprKind::Typed(ty, inner) => {
                self.expr(inner);
                self.check_typed(ty, inner, e.line);
            }
            ExprKind::Is(inner, types, _) => {
                self.expr(inner);
                for ty in types {
                    self.check_type_word(ty, e.line);
                }
            }
            ExprKind::Empty(_) => {}
            ExprKind::ArrayLit(items) | ExprKind::TypedCollection(_, items) => {
                for i in items {
                    self.expr(i);
                }
            }
            ExprKind::DictLit(entries) => {
                let mut seen: Vec<String> = Vec::new();
                for (k, v) in entries {
                    let literal = match k {
                        DictKey::Name(n) => Some(n.clone()),
                        DictKey::Expr(Expr { kind: ExprKind::Str(t), .. }) => Some(t.to_string()),
                        DictKey::Expr(Expr { kind: ExprKind::Int(i), .. }) => Some(i.to_string()),
                        _ => None,
                    };
                    if let Some(key) = literal {
                        if seen.contains(&key) {
                            let msg = format!("duplicate dictionary key {}", key);
                            self.error_help(e.line, &key, msg, Some("each key may appear once".into()));
                        }
                        seen.push(key);
                    }
                    if let DictKey::Expr(k) = k {
                        self.expr(k);
                    }
                    self.expr(v);
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Null => {}
        }
    }
}

// ==================================================================== locals

/// Parameters and variables visible in the function around `line`.
pub fn locals_at(program: &Program, index: &FileIndex, line: usize) -> Vec<Sym> {
    let (function, def) = index.enclosing(line);
    let mut out = Vec::new();
    let decl: Option<&FnDecl> = function.and_then(|f| {
        program.items.iter().find_map(|item| match item {
            Item::Function { decl, .. } if decl.pos == f.pos => Some(decl.as_ref()),
            Item::Def { decl, .. } if def.map(|d| d.pos == decl.pos).unwrap_or(false) => {
                decl.methods.iter().find(|m| m.pos == f.pos).map(|m| m.as_ref())
            }
            _ => None,
        })
    });
    let make = |name: &str, kind: SymKind, pos: Pos, ty: Option<String>, init: Option<&Expr>| Sym {
        name: name.to_string(),
        kind,
        pos,
        end_line: pos.line,
        signature: var_signature(&ty.clone().unwrap_or_else(|| "auto".into()), name, init),
        docs: Vec::new(),
        exported: false,
        arity: None,
        ty,
        children: Vec::new(),
        params: Vec::new(),
        path: index.path.clone(),
    };
    let stmts: &[Stmt] = match decl {
        Some(f) => {
            for (n, t) in f.params.iter().zip(&f.param_types) {
                out.push(make(n, SymKind::Param, f.pos, Some(t.render()), None));
            }
            &f.body
        }
        None => &[],
    };
    /// Lambdas written in an expression whose body spans `line`.
    fn lambdas_at(e: &Expr, line: usize, found: &mut Vec<Rc<FnDecl>>) {
        let mut each = |x: &Expr| lambdas_at(x, line, found);
        match &e.kind {
            ExprKind::Lambda(decl) | ExprKind::Comptime(decl) => {
                if decl.line <= line && line <= decl.end_line {
                    found.push(decl.clone());
                }
            }
            ExprKind::Member(a, _) | ExprKind::Scope(a, _) | ExprKind::Unary(_, a) | ExprKind::Postfix(_, a) | ExprKind::Typed(_, a) | ExprKind::Is(a, _, _) => each(a),
            ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) | ExprKind::Assign(_, a, b) => {
                each(a);
                each(b);
            }
            ExprKind::Ternary(a, b, c) => {
                each(a);
                each(b);
                each(c);
            }
            ExprKind::Call(callee, args) => {
                each(callee);
                args.iter().for_each(each);
            }
            ExprKind::New(path, fields) => {
                each(path);
                fields.iter().for_each(|(_, v)| each(v));
            }
            ExprKind::ArrayLit(items) | ExprKind::TypedCollection(_, items) => items.iter().for_each(each),
            ExprKind::DictLit(entries) => entries.iter().for_each(|(_, v)| each(v)),
            _ => {}
        }
    }
    fn exprs_of(s: &Stmt) -> Vec<&Expr> {
        match &s.kind {
            StmtKind::Var { init: Some(e), .. } | StmtKind::Expr(e) | StmtKind::Return(Some(e)) => vec![e],
            StmtKind::If(c, ..) | StmtKind::While(c, _) | StmtKind::DoWhile(_, c) | StmtKind::Guard(c, _) | StmtKind::Match(c, _) => vec![c],
            StmtKind::ForIn { iterable, .. } => vec![iterable],
            _ => Vec::new(),
        }
    }
    fn walk(stmts: &[Stmt], line: usize, out: &mut Vec<Sym>, make: &dyn Fn(&str, SymKind, Pos, Option<String>, Option<&Expr>) -> Sym) {
        for s in stmts {
            if s.line > line {
                break;
            }
            // Inside `func (Type a) -> T { ... }`: its parameters and locals.
            let mut found = Vec::new();
            for e in exprs_of(s) {
                lambdas_at(e, line, &mut found);
            }
            for decl in found {
                for (n, t) in decl.params.iter().zip(&decl.param_types) {
                    out.push(make(n, SymKind::Param, decl.pos, Some(t.render()), None));
                }
                walk(&decl.body, line, out, make);
            }
            match &s.kind {
                StmtKind::Var { name, ty, pos, init, .. } => out.push(make(name, SymKind::Local, *pos, ty.as_ref().map(TypeName::render), init.as_ref())),
                StmtKind::ForIn { name, ty, body, pos, .. } => {
                    out.push(make(name, SymKind::Local, *pos, ty.as_ref().map(TypeName::render), None));
                    walk(body, line, out, make);
                }
                StmtKind::Block(b) | StmtKind::While(_, b) | StmtKind::DoWhile(b, _) | StmtKind::Guard(_, b) | StmtKind::Defer(b) => walk(b, line, out, make),
                StmtKind::Match(_, arms) => {
                    for (k, arm) in arms.iter().enumerate() {
                        // `Shape::Circle(r) =>`: r is a local of its own case only.
                        let next_case = arms.get(k + 1).map(|a| a.line).unwrap_or(usize::MAX);
                        if arm.line <= line && line < next_case {
                            for p in arm.patterns.iter().flatten() {
                                if let Some((_, _, names)) = crate::ast::variant_pattern(p) {
                                    for n in names {
                                        if let ExprKind::Ident(name) = &n.kind {
                                            if name != "_" {
                                                out.push(make(name, SymKind::Local, Pos { line: n.line, col: 0 }, None, None));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        walk(&arm.body, line, out, make);
                    }
                }
                StmtKind::If(_, a, b) => {
                    walk(a, line, out, make);
                    if let Some(b) = b {
                        walk(b, line, out, make);
                    }
                }
                StmtKind::Try { body, catches } => {
                    walk(body, line, out, make);
                    for c in catches {
                        // The binding is visible only inside its own clause.
                        if c.line <= line && line <= c.end_line {
                            if let Some(b) = &c.binding {
                                let ty = c.ty.as_ref().map(TypeName::render).unwrap_or_else(|| "string".into());
                                out.push(make(b, SymKind::Local, Pos { line: c.line, col: 1 }, Some(ty), None));
                            }
                            walk(&c.body, line, out, make);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    walk(stmts, line, &mut out, &make);
    if decl.is_none() {
        // Top-level statements: globals are already in the index.
        let top: Vec<Stmt> = program
            .items
            .iter()
            .filter_map(|i| if let Item::Stmt(s) = i { Some(s.clone()) } else { None })
            .collect();
        walk(&top, line, &mut out, &make);
        // `auto f = func (Type a) -> T { ... }` at the top level.
        for item in &program.items {
            if let Item::Global { stmt, .. } = item {
                let mut found = Vec::new();
                for e in exprs_of(stmt) {
                    lambdas_at(e, line, &mut found);
                }
                for decl in found {
                    for (n, t) in decl.params.iter().zip(&decl.param_types) {
                        out.push(make(n, SymKind::Param, decl.pos, Some(t.render()), None));
                    }
                    walk(&decl.body, line, &mut out, &make);
                }
            }
        }
    }
    out
}

/// `Type name`, plus ` = Type { Field = value, ... }` when the variable is
/// created from a def, so hovers show the values it starts with.
pub fn var_signature(ty: &str, name: &str, init: Option<&Expr>) -> String {
    let collection = ["auto", "array", "dictionary"].iter().any(|c| ty == *c || ty.starts_with(&format!("{}<", c)));
    match init {
        Some(e @ Expr { kind: ExprKind::New(..), .. }) => format!("{} {} = {}", ty, name, render_new(e, 0)),
        // `Player p = { Name = "Ada" }`: the literal creates the declared def.
        Some(e) if !collection => match crate::types::TypeChecker::literal_fields(e) {
            Some(fields) => {
                let fake = Expr { kind: ExprKind::New(Box::new(Expr { kind: ExprKind::Ident(String::new()), line: e.line, site: None }), fields), line: e.line, site: None };
                format!("{} {} = {}", ty, name, render_new(&fake, 0).trim_start())
            }
            None => format!("{} {}", ty, name),
        },
        _ => format!("{} {}", ty, name),
    }
}

/// `Type { Field = value }` laid out one field per line.
fn render_new(e: &Expr, depth: usize) -> String {
    let ExprKind::New(path, fields) = &e.kind else { return render_expr(e) };
    if fields.is_empty() {
        return format!("{} {{}}", render_expr(path));
    }
    let pad = "    ".repeat(depth + 1);
    let mut out = format!("{} {{", render_expr(path));
    for (i, (name, value)) in fields.iter().enumerate() {
        let v = match &value.kind {
            ExprKind::New(..) => render_new(value, depth + 1),
            _ => render_expr(value),
        };
        out.push_str(&format!("\n{}{} = {}{}", pad, name, v, if i + 1 < fields.len() { "," } else { "" }));
    }
    out.push_str(&format!("\n{}}}", "    ".repeat(depth)));
    out
}

/// Source-like text of an expression, for hovers.
pub fn render_expr(e: &Expr) -> String {
    let list = |items: &[Expr]| items.iter().map(render_expr).collect::<Vec<_>>().join(", ");
    match &e.kind {
        ExprKind::Int(i) => i.to_string(),
        ExprKind::Float(f) => {
            let t = f.to_string();
            if t.contains('.') || t.contains('e') || t.contains("inf") || t.contains("NaN") { t } else { format!("{}.0", t) }
        }
        ExprKind::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Null => "null".into(),
        ExprKind::Ident(n) => n.clone(),
        ExprKind::This => "@this".into(),
        ExprKind::Member(base, m) => match base.kind {
            ExprKind::This => format!("@{}", m),
            _ => format!("{}.{}", render_expr(base), m),
        },
        ExprKind::Scope(base, v) => format!("{}::{}", render_expr(base), v),
        ExprKind::Index(a, b) => format!("{}[{}]", render_expr(a), render_expr(b)),
        ExprKind::Call(f, args) => format!("{}({})", render_expr(f), list(args)),
        ExprKind::Unary(op, a) => {
            if op.chars().all(char::is_alphabetic) {
                format!("{} {}", op, render_expr(a))
            } else {
                format!("{}{}", op, render_expr(a))
            }
        }
        ExprKind::Postfix(op, a) => format!("{}{}", render_expr(a), op),
        ExprKind::Binary(op, a, b) | ExprKind::Assign(op, a, b) => format!("{} {} {}", render_expr(a), op, render_expr(b)),
        ExprKind::Ternary(a, b, c) => format!("{} ? {} : {}", render_expr(a), render_expr(b), render_expr(c)),
        ExprKind::New(path, fields) => {
            let inner: Vec<String> = fields.iter().map(|(n, v)| format!("{} = {}", n, render_expr(v))).collect();
            if inner.is_empty() {
                format!("{} {{}}", render_expr(path))
            } else {
                format!("{} {{ {} }}", render_expr(path), inner.join(", "))
            }
        }
        ExprKind::ArrayLit(items) => format!("{{ {} }}", list(items)),
        ExprKind::Empty(_) => format!("{{ {} }}", ""),
        ExprKind::DictLit(entries) => {
            let inner: Vec<String> = entries
                .iter()
                .map(|(k, v)| match k {
                    DictKey::Name(n) => format!("{} = {}", n, render_expr(v)),
                    DictKey::Expr(k) => format!("[{}] = {}", render_expr(k), render_expr(v)),
                })
                .collect();
            format!("{{ {} }}", inner.join(", "))
        }
        ExprKind::TypedCollection(t, items) => format!("{}({})", t.render(), list(items)),
        ExprKind::Typed(t, inner) => format!("({} {})", t.render(), render_expr(inner)),
        ExprKind::Is(inner, types, negate) => {
            let types: Vec<String> = types.iter().map(TypeName::render).collect();
            format!("{}:{}<{}>", render_expr(inner), if *negate { "isnt" } else { "is" }, types.join(" | "))
        }
        ExprKind::Lambda(_) => "func (...) { ... }".into(),
        ExprKind::Comptime(_) => "comptime { ... }".into(),
    }
}

/// Each `{}` of the program, in the order they were written.
fn empties(program: &Program) -> Vec<Rc<EmptyLiteral>> {
    let mut found: Vec<Rc<EmptyLiteral>> = Vec::new();
    each_expr(program, &mut |e| {
        if let ExprKind::Empty(literal) = &e.kind {
            found.push(literal.clone());
        }
    });
    found.sort_by_key(|l| l.order);
    found.dedup_by_key(|l| l.order);
    found
}

/// Each site of the program (see `ast::Site`), in the order they were written.
fn sites(program: &Program) -> Vec<Rc<Site>> {
    let mut found: Vec<Rc<Site>> = Vec::new();
    each_expr(program, &mut |e| found.extend(e.site.clone()));
    found.sort_by_key(|s| s.order);
    found.dedup_by_key(|s| s.order);
    found
}

/// Whether the file, or one it links, writes a float type or a float: without
/// one no site is a float place, and most files need no type check for it.
fn mentions_floats(path: &Path, text: &str, loader: Loader) -> bool {
    type Found = (bool, Vec<PathBuf>);
    thread_local! {
        static LINKED_FILES: std::cell::RefCell<HashMap<PathBuf, Found>> = std::cell::RefCell::new(HashMap::new());
    }
    let look = |file: &Path, text: &str| -> Found {
        let (tokens, program, _) = crate::macros::in_dir(file.parent(), || parse_text(text, "Module"));
        let float = |t: &Token| t.kind == Tk::Float || t.kind == Tk::Ident && matches!(t.text.as_str(), "float" | "f16" | "f32" | "f64");
        match program {
            Some(p) if !tokens.iter().any(float) => {
                let links = build_index(file, &p, text).links;
                (false, links.into_iter().filter(|l| !l.native).map(|l| l.target).collect())
            }
            _ => (true, Vec::new()),
        }
    };
    let (mut floats, mut queue) = look(path, text);
    let mut seen = vec![path.to_path_buf()];
    while let (false, Some(file)) = (floats, queue.pop()) {
        if seen.contains(&file) {
            continue;
        }
        let known = LINKED_FILES.with(|l| l.borrow().get(&file).cloned());
        let (found, links) = known.unwrap_or_else(|| {
            let found = loader(&file).map(|t| look(&file, &t)).unwrap_or((false, Vec::new()));
            LINKED_FILES.with(|l| l.borrow_mut().insert(file.clone(), found.clone()));
            found
        });
        floats = found;
        queue.extend(links);
        seen.push(file);
    }
    floats
}

/// What only the types around them decide, in the order they were written.
pub struct Settled {
    /// Whether each `{}` of the file creates a dictionary.
    pub dictionaries: Vec<bool>,
    /// Whether a whole number becomes a float in each site (`ast::Site`).
    pub floats: Vec<bool>,
}

/// The type checker knows what is expected where each `{}` and each site is.
/// Problems in the file are not reported; what they hide stays an array, or
/// a whole number. The interpreter (`settle`) and the compiler written in
/// CL++ (`Sys.emptyLiterals`, `Sys.floatSites`) both ask here, so they never
/// disagree.
pub fn settled(path: &Path, text: &str, loader: Loader) -> Settled {
    let program = analyze(path, text, loader).program;
    Settled {
        dictionaries: program.iter().flat_map(empties).map(|l| l.kind() == EmptyKind::Dictionary).collect(),
        floats: program.iter().flat_map(sites).map(|s| s.float.get()).collect(),
    }
}

/// The `floats` of `settled`, without a type check when the file has no floats.
pub fn float_sites(path: &Path, text: &str, loader: Loader) -> Vec<bool> {
    if mentions_floats(path, text, loader) {
        return settled(path, text, loader).floats;
    }
    let program = crate::macros::in_dir(path.parent(), || parse_text(text, "Module").1);
    program.iter().flat_map(sites).map(|_| false).collect()
}

/// Decides every `{}` and every site of a program about to run, read from
/// `text`. The file is only type checked when a literal is not next to its
/// declared type, or a site may be a float place.
/// `text` may cover more than `program` (a REPL session): the last ones count.
pub fn settle(program: &Program, path: &Path, text: &str, loader: Loader) {
    let literals = empties(program);
    let sites = sites(program);
    if literals.iter().all(|l| l.kind() != EmptyKind::Open) && (sites.is_empty() || !mentions_floats(path, text, loader)) {
        return;
    }
    let Settled { dictionaries, floats } = settled(path, text, loader);
    if let Some(before) = dictionaries.len().checked_sub(literals.len()) {
        for (literal, dictionary) in literals.iter().zip(&dictionaries[before..]) {
            literal.settle(if *dictionary { EmptyKind::Dictionary } else { EmptyKind::Array });
        }
    }
    if let Some(before) = floats.len().checked_sub(sites.len()) {
        for (site, float) in sites.iter().zip(&floats[before..]) {
            site.float.set(*float);
        }
    }
}

/// Every expression in the program, outermost first.
pub fn each_expr<'p>(program: &'p Program, f: &mut dyn FnMut(&'p Expr)) {
    fn expr<'p>(e: &'p Expr, f: &mut dyn FnMut(&'p Expr)) {
        f(e);
        match &e.kind {
            ExprKind::Member(a, _) | ExprKind::Scope(a, _) | ExprKind::Unary(_, a) | ExprKind::Postfix(_, a) | ExprKind::Typed(_, a) | ExprKind::Is(a, _, _) => expr(a, f),
            ExprKind::Index(a, b) | ExprKind::Binary(_, a, b) | ExprKind::Assign(_, a, b) => {
                expr(a, f);
                expr(b, f);
            }
            ExprKind::Ternary(a, b, c) => {
                expr(a, f);
                expr(b, f);
                expr(c, f);
            }
            ExprKind::Call(callee, args) => {
                expr(callee, f);
                args.iter().for_each(|a| expr(a, f));
            }
            ExprKind::New(path, fields) => {
                expr(path, f);
                fields.iter().for_each(|(_, v)| expr(v, f));
            }
            ExprKind::ArrayLit(items) | ExprKind::TypedCollection(_, items) => items.iter().for_each(|i| expr(i, f)),
            ExprKind::DictLit(entries) => {
                for (k, v) in entries {
                    if let DictKey::Expr(k) = k {
                        expr(k, f);
                    }
                    expr(v, f);
                }
            }
            ExprKind::Lambda(decl) | ExprKind::Comptime(decl) => stmts(&decl.body, f),
            _ => {}
        }
    }
    fn stmts<'p>(list: &'p [Stmt], f: &mut dyn FnMut(&'p Expr)) {
        for s in list {
            stmt(s, f);
        }
    }
    fn stmt<'p>(s: &'p Stmt, f: &mut dyn FnMut(&'p Expr)) {
        match &s.kind {
            StmtKind::Var { init, .. } => {
                if let Some(e) = init {
                    expr(e, f);
                }
            }
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => expr(e, f),
            StmtKind::If(c, a, b) => {
                expr(c, f);
                stmts(a, f);
                if let Some(b) = b {
                    stmts(b, f);
                }
            }
            StmtKind::While(c, b) | StmtKind::DoWhile(b, c) | StmtKind::Guard(c, b) => {
                expr(c, f);
                stmts(b, f);
            }
            StmtKind::ForIn { iterable, body, .. } => {
                expr(iterable, f);
                stmts(body, f);
            }
            StmtKind::Defer(body) => stmts(body, f),
            StmtKind::Try { body, catches } => {
                stmts(body, f);
                for c in catches {
                    stmts(&c.body, f);
                }
            }
            StmtKind::Block(b) => stmts(b, f),
            StmtKind::Match(subject, arms) => {
                expr(subject, f);
                for arm in arms {
                    arm.patterns.iter().flatten().for_each(|p| expr(p, f));
                    stmts(&arm.body, f);
                }
            }
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => {}
        }
    }
    for item in &program.items {
        match item {
            Item::Function { decl, .. } => stmts(&decl.body, f),
            Item::Def { decl, .. } => {
                decl.fields.iter().filter_map(|fd| fd.default.as_ref()).for_each(|d| expr(d, f));
                decl.methods.iter().for_each(|m| stmts(&m.body, f));
            }
            Item::Global { stmt: s, .. } | Item::Stmt(s) => stmt(s, f),
            _ => {}
        }
    }
}

/// Locals visible at `line`, with the types of `auto` variables filled in
/// from the type checker.
pub fn locals(analysis: &Analysis, line: usize) -> Vec<Sym> {
    let (Some(program), Some(index)) = (analysis.program.as_ref(), analysis.index.as_ref()) else { return Vec::new() };
    let mut out = locals_at(program, index, line);
    for l in out.iter_mut().filter(|l| l.ty.is_none()) {
        if let Some(t) = analysis.inferred.get(&(l.pos.line, l.pos.col)) {
            l.ty = Some(t.clone());
            l.signature = l.signature.replacen("auto", t, 1);
        }
    }
    out
}

/// The def a type name refers to, looking through linked modules.
pub fn def_for_type<'a>(analysis: &'a Analysis, ty: &str) -> Option<&'a Sym> {
    let base = ty.split('<').next().unwrap_or(ty);
    match base.split_once('.') {
        Some((alias, name)) => analysis.linked.get(alias)?.find(name).filter(|s| s.kind == SymKind::Def),
        None => analysis.index.as_ref()?.visible(base).map(|(_, s)| s).filter(|s| s.kind == SymKind::Def),
    }
}

/// The type written by the tokens that end at `end`: `Player`, `Geo.Vec2`,
/// `Box<number>`, `optional<Player>`. Returns the text and its first token.
fn type_before(toks: &[Token], end: usize) -> Option<(String, usize)> {
    let is = |i: usize, s: &str| toks[i].kind == Tk::Sym && toks[i].text == s;
    let mut i = end;
    let mut args = String::new();
    if is(i, ">") {
        let mut depth = 0i32;
        let mut j = i;
        loop {
            if is(j, ">") {
                depth += 1;
            } else if is(j, "<") {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            j = j.checked_sub(1)?;
        }
        for t in &toks[j + 1..i] {
            if t.kind == Tk::Sym && t.text == "," {
                args.push_str(", ");
            } else {
                args.push_str(&t.text);
            }
        }
        args = format!("<{}>", args);
        i = j.checked_sub(1)?;
    }
    if toks[i].kind != Tk::Ident {
        return None;
    }
    let mut start = i;
    let mut base = toks[i].text.clone();
    if i >= 2 && is(i - 1, ".") && toks[i - 2].kind == Tk::Ident {
        base = format!("{}.{}", toks[i - 2].text, base);
        start = i - 2;
    }
    Some((format!("{}{}", base, args), start))
}

/// The def created by the `{` at token `open`, with the type arguments of
/// the declared type: `Player { ... }`, `Box<number> { ... }`, and where the
/// type comes from the declaration, `Player p = { ... }`, a field default
/// `Bag Items = { ... }`, or a field set inside another one, `Pos = { ... }`.
fn initializer_def(analysis: &Analysis, open: usize, depth: usize) -> Option<(&FileIndex, &Sym, Vec<String>)> {
    if depth > 16 || open == 0 {
        return None;
    }
    let toks = &analysis.tokens;
    let is = |i: usize, s: &str| toks[i].kind == Tk::Sym && toks[i].text == s;
    let prev = open - 1;
    let (ty, from) = if is(prev, "=") {
        let name_i = prev.checked_sub(1)?;
        if toks[name_i].kind != Tk::Ident {
            return None;
        }
        let declared = name_i
            .checked_sub(1)
            .filter(|&t| toks[t].line == toks[name_i].line && (toks[t].kind == Tk::Ident || is(t, ">")))
            .and_then(|t| type_before(toks, t));
        match declared {
            Some((ty, _)) => (ty, analysis.path.clone()),
            None => {
                // `Pos = { X = 1 }` inside another initializer.
                let field = initializer_field_at(analysis, name_i, depth + 1)?;
                (field.ty.clone()?, field.path.clone())
            }
        }
    } else {
        // `Player { ... }` / `Geo.Vec2 { ... }` / `Box<number> { ... }`.
        (type_before(toks, prev)?.0, analysis.path.clone())
    };
    let ty = strip_optional(&ty);
    let (ctx, def) = def_in_context(analysis, &ty, &from)?;
    Some((ctx, def, crate::types::split_type(&ty).1))
}

/// `Player { Name = "Ada" }` or `Player p = { Name = "Ada" }`: the field
/// that the name before `=` at `token_index` sets, with the value it is given.
fn initializer_field(analysis: &Analysis, token_index: usize) -> Option<Sym> {
    initializer_field_at(analysis, token_index, 0)
}

fn initializer_field_at(analysis: &Analysis, token_index: usize, depth: usize) -> Option<Sym> {
    let toks = &analysis.tokens;
    let is = |i: usize, s: &str| toks[i].kind == Tk::Sym && toks[i].text == s;
    if !(token_index + 1 < toks.len() && is(token_index + 1, "=")) {
        return None;
    }
    // The unmatched `{` before the name.
    let mut level = 0usize;
    let mut open = None;
    for j in (0..token_index).rev() {
        if is(j, "}") || is(j, ")") || is(j, "]") {
            level += 1;
        } else if is(j, "{") || is(j, "(") || is(j, "[") {
            if level == 0 {
                if is(j, "{") {
                    open = Some(j);
                }
                break;
            }
            level -= 1;
        }
    }
    let open = open?;
    // The name must start an entry: right after `{`, `,` or a line break.
    let before = token_index - 1;
    if !(before == open || is(before, ",") || toks[before].line < toks[token_index].line) {
        return None;
    }
    let (ctx, def, args) = initializer_def(analysis, open, depth)?;
    let name = toks[token_index].text.as_str();
    let mut field = typed_member(def, ctx, &analysis.linked, &args, name).filter(|m| m.kind == SymKind::Field)?;
    // The value given here, from the syntax tree.
    if let Some(program) = analysis.program.as_ref() {
        let line = toks[open].line;
        let mut value = None;
        each_expr(program, &mut |e| {
            if value.is_some() || e.line != line {
                return;
            }
            let found = match &e.kind {
                ExprKind::New(_, fields) => fields.iter().find(|(n, _)| n == name).map(|(_, v)| v),
                ExprKind::DictLit(entries) => entries.iter().find(|(k, _)| matches!(k, DictKey::Name(n) if n == name)).map(|(_, v)| v),
                _ => None,
            };
            value = found.map(render_expr);
        });
        if let Some(v) = value {
            field.docs.insert(0, ("value".into(), format!("`{}`", v)));
        }
    }
    Some(field)
}

/// The type of the value that ends at token `end` (right before a `.`),
/// with the file its type is written in: a variable or field, a call
/// `x.Make()` (the return type) or an element `party[0]`.
fn value_type(analysis: &Analysis, end: usize, depth: usize) -> Option<(String, PathBuf)> {
    if depth > 16 {
        return None;
    }
    let toks = &analysis.tokens;
    let is = |i: usize, s: &str| toks[i].kind == Tk::Sym && toks[i].text == s;
    let matching = |close: usize, open_s: &str, close_s: &str| -> Option<usize> {
        let mut level = 0i32;
        let mut j = close;
        loop {
            if is(j, close_s) {
                level += 1;
            } else if is(j, open_s) {
                level -= 1;
                if level == 0 {
                    return Some(j);
                }
            }
            j = j.checked_sub(1)?;
        }
    };
    if toks[end].kind == Tk::Ident {
        let s = resolve_at(analysis, end, depth)?;
        if !matches!(s.kind, SymKind::Local | SymKind::Param | SymKind::Variable | SymKind::Field) {
            return None;
        }
        return Some((s.ty?, s.path));
    }
    if is(end, ")") {
        let open = matching(end, "(", ")")?;
        let callee = open.checked_sub(1)?;
        if toks[callee].kind != Tk::Ident {
            return None;
        }
        let s = resolve_at(analysis, callee, depth)?;
        // `Vector3(1, 2, 3).`
        if roblox::has_constructor(&s) {
            return Some((roblox::link_type(&s.name), s.path));
        }
        if !matches!(s.kind, SymKind::Method | SymKind::Function) {
            return None;
        }
        return Some((s.ty?, s.path));
    }
    if is(end, "]") {
        let open = matching(end, "[", "]")?;
        let (ty, from) = value_type(analysis, open.checked_sub(1)?, depth + 1)?;
        let (base, args) = crate::types::split_type(&ty);
        let element = match base.as_str() {
            "array" => args.first()?.clone(),
            "dictionary" => args.get(1)?.clone(),
            _ => return None,
        };
        return Some((element, from));
    }
    None
}

/// Resolves the identifier token at `token_index` to its declaration.
pub fn resolve(analysis: &Analysis, token_index: usize) -> Option<Sym> {
    resolve_at(analysis, token_index, 0)
}

fn resolve_at(analysis: &Analysis, token_index: usize, depth: usize) -> Option<Sym> {
    if depth > 16 {
        return None;
    }
    let index = analysis.index.as_ref()?;
    let toks = &analysis.tokens;
    let tok = toks.get(token_index)?;
    if tok.kind != Tk::Ident {
        return None;
    }
    let name = tok.text.as_str();
    let sym_at = |i: usize, s: &str| i < toks.len() && toks[i].kind == Tk::Sym && toks[i].text == s;
    let word_at = |i: usize| if i < toks.len() && toks[i].kind == Tk::Ident { Some(toks[i].text.as_str()) } else { None };
    let line = tok.line;
    let (_, def) = index.enclosing(line);
    let in_def = |name: &str| def.and_then(|d| typed_member(d, index, &analysis.linked, &[], name));

    if token_index >= 1 && sym_at(token_index - 1, "@") {
        return in_def(name);
    }
    if token_index >= 2 && sym_at(token_index - 1, ".") {
        if word_at(token_index - 2) == Some("this") && token_index >= 3 && sym_at(token_index - 3, "@") {
            return in_def(name);
        }
        if let Some(e) = word_at(token_index - 2).and_then(|owner| index.roblox_enum(owner, name)) {
            return Some(e.clone());
        }
        if let Some(owner_sym) = resolve_at(analysis, token_index - 2, depth + 1).filter(|s| s.kind == SymKind::Module) {
            return analysis.linked.get(&owner_sym.name)?.find(name).cloned();
        }
        // `Remotes.BuyItem.Fire`: a method of a message of a contract.
        if token_index >= 4 && sym_at(token_index - 3, ".") {
            let methods = word_at(token_index - 4).and_then(|alias| analysis.linked.get(alias)).zip(word_at(token_index - 2)).and_then(|(l, m)| crate::flare::message_methods(l, m));
            if let Some(d) = methods {
                return d.children.iter().find(|m| m.name == name).cloned();
            }
        }
        let (ty, from) = value_type(analysis, token_index - 2, depth + 1)?;
        let ty = strip_optional(&ty);
        let (ctx, d) = def_in_context(analysis, &ty, &from)?;
        let args = crate::types::split_type(&ty).1;
        return typed_member(d, ctx, &analysis.linked, &args, name);
    }
    if token_index >= 2 && sym_at(token_index - 1, "::") {
        let enum_name = word_at(token_index - 2)?;
        let outside = if token_index >= 4 && sym_at(token_index - 3, ".") { index.roblox_enum(word_at(token_index - 4)?, enum_name) } else { None };
        let enum_sym = if let Some(e) = outside {
            e
        } else if token_index >= 4 && sym_at(token_index - 3, ".") {
            analysis.linked.get(word_at(token_index - 4)?)?.find(enum_name)?
        } else {
            index.find(enum_name)?
        };
        return enum_sym.children.iter().find(|c| c.name == name).cloned();
    }
    // `Player { Name = ... }`: the field being set.
    if sym_at(token_index + 1, "=") {
        if let Some(field) = initializer_field(analysis, token_index) {
            return Some(field);
        }
    }
    // The name of a field or method where it is declared.
    for s in index.symbols.iter().filter(|s| s.kind == SymKind::Def) {
        if let Some(c) = s.children.iter().find(|c| c.pos.line == line && c.pos.col == tok.column && c.name == name) {
            return Some(c.clone());
        }
    }
    if let Some(l) = locals(analysis, line).into_iter().rev().find(|l| l.name == name) {
        return Some(l);
    }
    // `T` inside `def Box<T>`.
    if let Some(d) = def.filter(|d| d.params.iter().any(|p| p == name)) {
        let mut s = d.clone();
        s.name = name.to_string();
        s.kind = SymKind::TypeAlias;
        s.signature = format!("type parameter {} of def {}<{}>", name, d.name, d.params.join(", "));
        s.docs = Vec::new();
        s.children = Vec::new();
        s.ty = None;
        return Some(s);
    }
    if let Some(s) = index.find(name) {
        return Some(s.clone());
    }
    // `Vector3.zero` and `Workspace` are values; `Vector3 up` is a type.
    let type_here = index.visible(name).map(|(_, s)| s);
    let is_member = sym_at(token_index + 1, ".");
    let is_type = type_here.is_some() && !is_member && (word_at(token_index + 1).is_some() || sym_at(token_index + 1, "(") || sym_at(token_index + 1, "{") || sym_at(token_index + 1, ">"));
    if let Some(s) = index.roblox_value(name).filter(|_| !is_type).or(type_here) {
        return Some(s.clone());
    }
    BUILTINS.iter().find(|(b, _, _)| *b == name).map(|(b, sig, doc)| Sym {
        name: b.to_string(),
        kind: SymKind::Builtin,
        pos: Pos::default(),
        end_line: 0,
        signature: sig.to_string(),
        docs: vec![("desc".into(), doc.to_string())],
        exported: true,
        arity: None,
        ty: None,
        children: Vec::new(),
        params: Vec::new(),
        path: PathBuf::new(),
    })
}

/// Token under a 1-based line and 1-based column.
pub fn token_at(tokens: &[Token], line: usize, col: usize) -> Option<usize> {
    let width = |t: &Token| t.text.chars().count().max(1);
    // Prefer the token that contains the cursor; else the one that ends right before it.
    tokens
        .iter()
        .position(|t| t.line == line && t.kind != Tk::Eof && t.column <= col && col < t.column + width(t))
        .or_else(|| {
            tokens
                .iter()
                .position(|t| t.line == line && t.kind == Tk::Ident && col == t.column + width(t))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"def Base {
    string Name
    number Health = 100

    <<{
        !name GetValue
        !desc Aki cria uma breve descriÃ§Ã£o
        !params Aki insere os parametros
        !return Insere o return da funÃ§Ã£o
        !example Aki insere exemplo
    }>>
    number GetValue() {
        return @Health
    }
}

def Derived:Base {
    number GetValue() {
        return 2
    }
}

def Player {
    string Name
    number Health
    Base Pet
}

Player p = Player { Name = "Ada", Health = 50 }
auto x = Player { Name = "Bob", Health = 10 }
post(x.Name)
auto d = Derived { Name = "Zed" }
post(d.GetValue())
post(d.Health)
post(x.Pet.Health)

void Run() {
    auto y = Player { Name = "Cy" }
    post(y.Health)
}
"#;

    fn analyzed() -> Analysis {
        let a = analyze(Path::new("C:/x/main.clp"), SOURCE, &|_: &Path| None);
        let errors: Vec<String> = a.diags.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}:{} {}", d.line, d.col, d.message)).collect();
        assert!(errors.is_empty(), "unexpected errors: {:?}", errors);
        a
    }

    fn line_of(needle: &str) -> usize {
        SOURCE.lines().position(|l| l.contains(needle)).expect(needle) + 1
    }

    /// The `nth` token spelled `text` on the line containing `needle`.
    fn token(a: &Analysis, needle: &str, text: &str, nth: usize) -> usize {
        let line = line_of(needle);
        a.tokens.iter().enumerate().filter(|(_, t)| t.line == line && t.text == text).nth(nth).map(|(i, _)| i).expect(text)
    }

    #[test]
    fn auto_variable_member_resolves_to_field() {
        let a = analyzed();
        let s = resolve(&a, token(&a, "post(x.Name)", "Name", 0)).expect("x.Name");
        assert_eq!(s.kind, SymKind::Field);
        assert_eq!(s.pos.line, line_of("def Player") + 1);
    }

    #[test]
    fn auto_local_in_function_and_chained_members() {
        let a = analyzed();
        let s = resolve(&a, token(&a, "post(y.Health)", "Health", 0)).expect("y.Health");
        assert_eq!((s.kind, s.pos.line), (SymKind::Field, line_of("def Player") + 2));
        let x = resolve(&a, token(&a, "post(x.Name)", "x", 0)).expect("x");
        assert_eq!(x.ty.as_deref(), Some("Player"));
        assert!(x.signature.starts_with("Player x = Player {"), "{}", x.signature);
        // Inherited field through an auto variable.
        let h = resolve(&a, token(&a, "post(d.Health)", "Health", 0)).expect("d.Health");
        assert_eq!(h.pos.line, line_of("number Health = 100"));
        // x.Pet.Health: the field's type is followed.
        let ph = resolve(&a, token(&a, "post(x.Pet.Health)", "Health", 0)).expect("x.Pet.Health");
        assert_eq!(ph.pos.line, line_of("number Health = 100"));
    }

    #[test]
    fn initializer_field_names_resolve_with_values() {
        let a = analyzed();
        let s = resolve(&a, token(&a, "Player p = Player", "Name", 0)).expect("Name in initializer");
        assert_eq!((s.kind, s.pos.line), (SymKind::Field, line_of("def Player") + 1));
        assert!(s.docs.iter().any(|(n, v)| n == "value" && v == "`\"Ada\"`"), "{:?}", s.docs);
        let h = resolve(&a, token(&a, "Player p = Player", "Health", 0)).expect("Health in initializer");
        assert!(h.docs.iter().any(|(n, v)| n == "value" && v == "`50`"), "{:?}", h.docs);
        // Inherited field set in a derived def's initializer.
        let n = resolve(&a, token(&a, "auto d = Derived", "Name", 0)).expect("Name in Derived initializer");
        assert_eq!(n.pos.line, line_of("string Name"));
        let p = resolve(&a, token(&a, "Player p = Player", "p", 0)).expect("p");
        assert!(p.signature.contains("Name = \"Ada\",") && p.signature.contains("Health = 50"), "{}", p.signature);
    }

    #[test]
    fn override_inherits_doc_comment() {
        let a = analyzed();
        let s = resolve(&a, token(&a, "post(d.GetValue())", "GetValue", 0)).expect("d.GetValue");
        assert_eq!(s.pos.line, line_of("def Derived") + 1);
        let tag = |n: &str| s.docs.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        assert_eq!(tag("desc").as_deref(), Some("Aki cria uma breve descriÃ§Ã£o"));
        assert_eq!(tag("return").as_deref(), Some("Insere o return da funÃ§Ã£o"));
        assert_eq!(tag("example").as_deref(), Some("Aki insere exemplo"));
        assert_eq!(tag("inherited").as_deref(), Some("Base.GetValue"));
        // Hover on the overriding declaration itself.
        let decl = resolve(&a, token(&a, "def Derived", "Derived", 0) + 0).map(|s| s.kind);
        assert_eq!(decl, Some(SymKind::Def));
        let own = resolve(&a, a.tokens.iter().position(|t| t.line == line_of("def Derived") + 1 && t.text == "GetValue").unwrap()).unwrap();
        assert_eq!(tag("desc"), own.docs.iter().find(|(k, _)| k == "desc").map(|(_, v)| v.clone()));
    }

    #[test]
    fn quoted_doc_values_still_work() {
        let text = "<<{\n    !desc = \"Quoted\"\n    !return \"Also quoted\"\n}>>\nnumber F() {\n    return 1\n}\n";
        let tags = doc_tags(text, 5);
        assert_eq!(tags, vec![("desc".to_string(), "Quoted".to_string()), ("return".to_string(), "Also quoted".to_string())]);
        assert_eq!(doc_tags("<<{ !desc Inline text }>>\nnumber G() {\n}\n", 2), vec![("desc".to_string(), "Inline text".to_string())]);
    }
}

#[cfg(test)]
mod generic_base_tests {
    use super::*;

    const SOURCE: &str = r#"def Pair<K, V> {
    K Key
    V Value

    V Get(K key) {
        return @Value
    }
}

def Player:Pair<number, string> {
    string Name

    void Show() {
        post(@Key)
    }
}

def Loose:Pair {
    string Name
}

Player player = Player { Name = "Teste", Key = 100, Value = "Teste" }
post(player.Key + 1)
post(player.Get(1))
"#;

    fn token(a: &Analysis, line_needle: &str, text: &str) -> usize {
        let line = SOURCE.lines().position(|l| l.contains(line_needle)).unwrap() + 1;
        a.tokens.iter().position(|t| t.line == line && t.text == text).expect(text)
    }

    /// `L0` in l0.clp, `L1:L0` in l1.clp and so on: a base is found however
    /// many files away.
    #[test]
    fn members_come_from_bases_many_files_away() {
        let load = |p: &Path| -> Option<String> {
            let n: usize = p.file_stem()?.to_str()?.strip_prefix('l')?.parse().ok()?;
            Some(match n {
                0 => "!as L0\nexport abstract def L0 {\n    number First = 1\n}\n".to_string(),
                _ => format!("!as L{n}\nlink \"./l{m}.clp\" as L{m}\nexport abstract def L{n}:L{m}.L{m} {{\n    number N{n} = 1\n}}\n", m = n - 1),
            })
        };
        let src = "link \"./l12.clp\" as L12\ndef Last:L12.L12 {\n    number Sum() {\n        return @First + @N1 + @N12\n    }\n}\npost(Last {}.Sum())\n";
        let a = analyze(Path::new("C:/x/last.clp"), src, &load);
        let messages: Vec<&String> = a.diags.iter().map(|d| &d.message).collect();
        assert!(messages.is_empty(), "{messages:?}");
    }

    #[test]
    fn generic_base_arguments_apply_to_inherited_members() {
        let a = analyze(Path::new("C:/x/pair.clp"), SOURCE, &|_: &Path| None);
        let errors: Vec<String> = a.diags.iter().filter(|d| d.severity == Severity::Error).map(|d| d.message.clone()).collect();
        assert!(errors.is_empty(), "{:?}", errors);
        // Only `def Loose:Pair` (no arguments) is warned about.
        let warnings: Vec<&Diag> = a.diags.iter().filter(|d| d.severity == Severity::Warning).collect();
        assert_eq!(warnings.len(), 1, "{:?}", warnings.iter().map(|d| &d.message).collect::<Vec<_>>());
        assert_eq!(warnings[0].line, 18);

        let key = resolve(&a, token(&a, "post(player.Key", "Key")).unwrap();
        assert_eq!((key.ty.as_deref(), key.signature.as_str()), (Some("number"), "number Pair.Key"));
        let get = resolve(&a, token(&a, "post(player.Get", "Get")).unwrap();
        assert_eq!(get.signature, "string Pair.Get(number key)");
        let init = resolve(&a, token(&a, "Player player =", "Value")).unwrap();
        assert_eq!(init.signature, "string Pair.Value");
        let inside = resolve(&a, token(&a, "post(@Key)", "Key")).unwrap();
        assert_eq!(inside.ty.as_deref(), Some("number"));
    }

    #[test]
    fn generic_base_arguments_are_type_checked() {
        let bad = SOURCE.replace("Key = 100", "Key = \"oops\"");
        let a = analyze(Path::new("C:/x/pair.clp"), &bad, &|_: &Path| None);
        assert!(a.diags.iter().any(|d| d.severity == Severity::Error && d.message.contains("field 'Key'")), "{:?}", a.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod def_qa_tests {
    use super::*;

    fn diags(src: &str) -> Vec<(Severity, String, Option<String>)> {
        analyze(Path::new("C:/x/qa.clp"), src, &|_: &Path| None).diags.into_iter().map(|d| (d.severity, d.message, d.help)).collect()
    }

    const DEFS: &str = "def Box<T> {\n    T Value\n}\ndef Pair<K, V> {\n    K Key\n    V Value\n}\ndef Player:Pair<number, string> {\n    string Name\n    number Health = 100\n}\n";

    #[test]
    fn target_typed_literals_create_the_declared_def() {
        let ok = format!("{}Box<number> a = {{}}\nBox<string> b = {{ Value = \"x\" }}\nPlayer p = {{ Name = \"Ada\", Key = 1 }}\noptional<Player> q = {{ Name = \"Bo\" }}\npost(a.Value + 1)\npost(p.Key + 1)\n", DEFS);
        let errors: Vec<_> = diags(&ok).into_iter().filter(|d| d.0 == Severity::Error).collect();
        assert!(errors.is_empty(), "{:?}", errors);

        let bad = format!("{}Box<number> a = {{ Value = \"x\" }}\nPlayer p = {{ Nmae = \"Ada\" }}\nPlayer q = {{ 1, 2 }}\n", DEFS);
        let d = diags(&bad);
        assert!(d.iter().any(|x| x.1 == "field 'Value': expected number, got string"), "{:?}", d);
        assert!(d.iter().any(|x| x.1 == "def Player has no field 'Nmae'" && x.2.as_deref() == Some("did you mean 'Name'?")), "{:?}", d);
        assert!(d.iter().any(|x| x.1 == "'q': expected Player, got array<number>"), "{:?}", d);
    }

    #[test]
    fn def_mistakes_are_reported() {
        let src = format!(
            "{}def Loose:Pair {{\n    number X\n}}\ndef Orphan:Mising {{\n    number X\n}}\nPlayer p = {{}}\np.Name()\npost(p.Helth)\n",
            DEFS
        );
        let d = diags(&src);
        assert!(d.iter().any(|x| x.0 == Severity::Warning && x.1.starts_with("def Pair has type parameters <K, V>")), "{:?}", d);
        assert!(d.iter().any(|x| x.1 == "unknown base def 'Mising' for def Orphan"), "{:?}", d);
        assert!(d.iter().any(|x| x.1 == "'Name' is a field, not a method"), "{:?}", d);
        assert!(d.iter().any(|x| x.1 == "Player has no member 'Helth'" && x.2.as_deref() == Some("did you mean 'Health'?")), "{:?}", d);
    }

    #[test]
    fn def_hover_shows_base_and_defaults() {
        let a = analyze(Path::new("C:/x/qa.clp"), DEFS, &|_: &Path| None);
        let player = a.index.as_ref().unwrap().find("Player").unwrap();
        assert!(player.signature.starts_with("def Player:Pair<number, string> {"), "{}", player.signature);
        assert!(player.signature.contains("number Health = 100"), "{}", player.signature);
        let health = player.children.iter().find(|c| c.name == "Health").unwrap();
        assert_eq!(health.signature, "number Player.Health = 100");
    }

    #[test]
    fn swapped_letters_count_as_one_edit() {
        assert_eq!(crate::diag::distance("Nmae", "Name"), 1);
        assert_eq!(crate::diag::closest("Nmae", ["Name", "Health"]), Some("Name".to_string()));
    }
}

#[cfg(test)]
mod scope_on_objects_tests {
    use super::*;

    #[test]
    fn double_colon_on_an_object_suggests_a_dot() {
        let src = "def Pair<K, V> {\n    K Key\n    V Value\n    V Get() {\n        return @Value\n    }\n}\ndef Hero:Pair<number, string> {\n    string Name\n}\nHero zed = { Name = \"Zed\", Key = 9 }\nzed::Get()\npost(zed::Name)\nvoid Run() {\n    Hero bo = {}\n    bo::Get()\n}\n";
        let d: Vec<(String, Option<String>)> = analyze(Path::new("C:/x/s.clp"), src, &|_: &Path| None).diags.into_iter().map(|d| (d.message, d.help)).collect();
        let has = |help: &str| d.iter().any(|(m, h)| m.starts_with("'::' needs an enum class") && h.as_deref() == Some(help));
        assert!(has("'::' is only for enum members; use '.': zed.Get()"), "{:?}", d);
        assert!(has("'::' is only for enum members; use '.': zed.Name"), "{:?}", d);
        assert!(has("'::' is only for enum members; use '.': bo.Get()"), "{:?}", d);
    }
}

#[cfg(test)]
mod method_arity_tests {
    use super::*;

    #[test]
    fn method_calls_on_objects_check_the_argument_count() {
        let src = "def Pair<K, V> {\n    K Key\n    V Value\n    V Get(string IncrementeValue) {\n        return @Value\n    }\n}\ndef Player:Pair<number, string> {\n    string Name\n}\ndef Hero:Player {\n    number Level = 1\n}\nHero zed = { Name = \"Zed\" }\nzed.Get()\nzed.Get(\"a\", \"b\")\nzed.Get(\"ok\")\nvoid Run() {\n    Hero h = {}\n    h.Get()\n}\n";
        let d: Vec<(usize, String, Option<String>)> =
            analyze(Path::new("C:/x/m.clp"), src, &|_: &Path| None).diags.into_iter().filter(|d| d.severity == Severity::Error).map(|d| (d.line, d.message, d.help)).collect();
        let at = |line: usize, msg: &str| d.iter().any(|(l, m, h)| *l == line && m == msg && h.as_deref() == Some("pass 1 argument(s): string Pair.Get(string IncrementeValue)"));
        assert!(at(15, "Get expects 1 argument(s), got 0"), "{:?}", d);
        assert!(at(16, "Get expects 1 argument(s), got 2"), "{:?}", d);
        assert!(at(20, "Get expects 1 argument(s), got 0"), "{:?}", d);
        assert!(!d.iter().any(|(l, _, _)| *l == 17), "{:?}", d);
    }
}

#[cfg(test)]
mod static_runtime_errors_tests {
    use super::*;

    fn messages(src: &str) -> Vec<(usize, String)> {
        analyze(Path::new("C:/x/r.clp"), src, &|_: &Path| None)
            .diags
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| (d.line, d.message))
            .collect()
    }

    #[test]
    fn errors_that_used_to_appear_only_when_running() {
        let src = "def Hero {\n    string Name\n    string Get() {\n        return @Name\n    }\n}\nenum class Kind {\n    A\n}\ndef Loop1:Loop2 {\n    number X\n}\ndef Loop2:Loop1 {\n    number Y\n}\ndef FromEnum:Kind {\n    number Z\n}\nconst number LIMIT = 3\nHero zed = { Name = \"Zed\" }\nstring text = \"abc\"\nvoid Cases() {\n    break\n    guard (true) else {\n        post(1)\n    }\n    LIMIT = 4\n    dictionary<string, number> dup = { a = 1, a = 2 }\n    auto m = zed.Get\n    5 = 3\n    auto n = 5\n    n()\n    post(len(5))\n    push(5, 1)\n    pop(text)\n    sort(text)\n    text[0] = \"z\"\n    post(n[0])\n    post(\"a\" .. 3)\n    post(n / 0)\n    post(len())\n    while (true) {\n        break\n    }\n    guard (true) else {\n        return\n    }\n}\n";
        let m = messages(src);
        let has = |line: usize, text: &str| m.iter().any(|(l, msg)| *l == line && msg.contains(text));
        let expected = [
            (10, "def inheritance loops: Loop1 -> Loop2 -> Loop1"),
            (16, "'Kind' is not a def"),
            (23, "'break' outside of a loop"),
            (24, "the else block of 'guard' must leave"),
            (27, "'LIMIT' is a const and cannot change"),
            (28, "duplicate dictionary key a"),
            (29, "method 'Get' must be called"),
            (30, "the left side of '=' cannot be assigned to"),
            (32, "'n' has type number: it is not a function"),
            (33, "len() needs text, an array or a dictionary"),
            (34, "push() needs an array"),
            (35, "pop() needs an array"),
            (36, "sort() needs an array"),
            (37, "strings are immutable"),
            (38, "cannot index number"),
            (39, "'..' needs two whole numbers"),
            (40, "division by zero"),
            (41, "len expects 1 argument(s), got 0"),
        ];
        for (line, text) in expected {
            assert!(has(line, text), "missing line {}: {}\n{:?}", line, text, m);
        }
        // The valid loop and guard at the end are fine.
        assert!(!m.iter().any(|(l, _)| *l >= 42), "{:?}", m);
    }

    #[test]
    fn a_syntax_error_does_not_hide_the_other_errors() {
        let src = "def Hero {\n    string Name\n    string Get(string x) {\n        return x\n    }\n}\nHero zed = { Name = \"Zed\" }\nzed.Get()\nzed.Levl = 2\npost(zed.Name\n";
        let m = messages(src);
        assert!(m.iter().any(|(l, msg)| *l == 8 && msg.starts_with("Get expects 1 argument(s)")), "{:?}", m);
        assert!(m.iter().any(|(l, msg)| *l == 9 && msg.contains("no member 'Levl'")), "{:?}", m);
        assert!(m.iter().any(|(_, msg)| msg.contains("expected ')'")), "{:?}", m);
    }
}

#[cfg(test)]
mod guard_helper_tests {
    use super::*;

    #[test]
    fn guard_accepts_helpers_that_always_report() {
        let src = "def Gen {\n    void Fail(string m) {\n        report(m)\n    }\n    void Run(bool ok) {\n        guard (ok) else {\n            @Fail(\"no\")\n        }\n        guard (ok) else {\n            Stop()\n        }\n        guard (ok) else {\n            Soft()\n        }\n    }\n}\nvoid Stop() {\n    report(\"stop\")\n}\nvoid Soft() {\n    return\n}\n";
        let d: Vec<usize> = analyze(Path::new("C:/x/g.clp"), src, &|_: &Path| None)
            .diags
            .into_iter()
            .filter(|d| d.message.contains("guard"))
            .map(|d| d.line)
            .collect();
        assert_eq!(d, vec![12], "only the guard that calls Soft() (which returns) is wrong");
    }
}

#[cfg(test)]
mod const_tests {
    use super::*;

    #[test]
    fn consts_cannot_change_anywhere() {
        let src = "const number LIMIT = 3\nLIMIT = 4\nLIMIT += 1\nvoid F() {\n    const number x = 1\n    x = 2\n    x++\n    number LIMIT = 9\n    LIMIT = 10\n    number y = 1\n    y = 2\n}\n";
        let lines: Vec<usize> = analyze(Path::new("C:/x/c.clp"), src, &|_: &Path| None)
            .diags
            .into_iter()
            .filter(|d| d.message.contains("is a const"))
            .map(|d| d.line)
            .collect();
        // A local that hides the global const (line 8) can change.
        assert_eq!(lines, vec![2, 3, 6, 7], "{:?}", lines);
    }
}

#[cfg(test)]
mod interface_tests {
    use super::*;

    const IFACES: &str = "def Named = {\n    string Name\n    string Describe()\n}\ndef Movable = Named & {\n    void Move(number steps)\n}\ndef Rock {\n    string Name\n    string Describe() {\n        return \"rock\"\n    }\n}\ndef Wrong {\n    number Name\n    string Describe(number x) {\n        return \"w\"\n    }\n}\n";

    fn errors(src: &str) -> Vec<(String, Option<String>)> {
        analyze(Path::new("C:/x/i.clp"), src, &|_: &Path| None)
            .diags
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| (d.message, d.help))
            .collect()
    }

    #[test]
    fn a_def_with_the_members_satisfies_the_interface() {
        let src = format!("{}Rock rock = {{ Name = \"Stone\" }}\nNamed n = rock\npost(n.Describe())\narray<Named> all = {{ rock }}\n", IFACES);
        assert!(errors(&src).is_empty(), "{:?}", errors(&src));
    }

    #[test]
    fn missing_or_different_members_are_reported() {
        let src = format!("{}Rock rock = {{}}\nMovable m = rock\nNamed w = Wrong {{}}\nNamed made = Named {{}}\nNamed n = rock\nn.Fly()\n", IFACES);
        let e = errors(&src);
        let has = |m: &str, h: Option<&str>| e.iter().any(|(msg, help)| msg == m && (h.is_none() || help.as_deref() == h));
        assert!(has("'m': Rock does not satisfy Movable", Some("missing: Move(number)")), "{:?}", e);
        assert!(has("'w': Wrong does not satisfy Named", Some("missing: Name (with other types), Describe() (with other types)")), "{:?}", e);
        assert!(has("'Named' is an interface: it cannot be created", None), "{:?}", e);
        assert!(has("Named has no member 'Fly'", None), "{:?}", e);
    }

    #[test]
    fn interface_members_resolve_in_the_editor() {
        let src = format!("{}string Show(Movable thing) {{\n    thing.Move(1)\n    return thing.Name\n}}\n", IFACES);
        let a = analyze(Path::new("C:/x/i.clp"), &src, &|_: &Path| None);
        let line = src.lines().position(|l| l.contains("return thing.Name")).unwrap() + 1;
        let i = a.tokens.iter().position(|t| t.line == line && t.text == "Name").unwrap();
        let s = resolve(&a, i).expect("thing.Name");
        assert_eq!((s.signature.as_str(), s.pos.line), ("string Named.Name", 2));
        let named = a.index.as_ref().unwrap().find("Named").unwrap();
        assert_eq!(named.kind, SymKind::Interface);
        assert!(named.signature.contains("string Describe()"), "{}", named.signature);
        // `def Id = number` is just another name for number.
        let alias = errors("def Id = number\nId count = 5\nstring s = count\n");
        assert!(alias.iter().any(|(m, _)| m == "'s': expected string, got number"), "{:?}", alias);
    }
}

/// Type of a literal value, for members of a table a module returns.
fn literal_type(e: &Expr) -> Option<String> {
    Some(match &e.kind {
        ExprKind::Int(_) => "number".into(),
        ExprKind::Float(_) => "float".into(),
        ExprKind::Str(_) => "string".into(),
        ExprKind::Bool(_) => "bool".into(),
        _ => return None,
    })
}

/// Members marked `!private` are reached only from methods of the def that
/// declares them and of the defs that inherit from it.
pub fn is_private(member: &Sym) -> bool {
    member.signature.starts_with("!private ")
}

/// The def that declares a member, read from its signature (`number Bank.Pin`).
pub fn member_owner(member: &Sym) -> Option<String> {
    let sig = member.signature.strip_prefix("!private ").unwrap_or(&member.signature);
    let head = sig.split(['(', '=']).next()?.trim();
    let qualified = head.rsplit(' ').next()?;
    let (owner, _) = qualified.rsplit_once('.')?;
    Some(owner.to_string())
}

#[cfg(test)]
mod style_tests {
    use super::*;

    #[test]
    fn style_directive_gives_naming_warnings() {
        let text = "!style functions=camelCase, variables=UPPER_SNAKE_CASE, parameters=PascalCase\n\nnumber GetValue(number bad_name) {\n    number wrong_name = bad_name\n    return wrong_name\n}\nnumber MAX_HP = 3\npost(GetValue(MAX_HP))\n";
        let a = analyze(Path::new("C:/x/style.clp"), text, &|_: &Path| None);
        let warnings: Vec<&str> = a.diags.iter().filter(|d| d.severity == Severity::Warning).map(|d| d.message.as_str()).collect();
        assert!(warnings.contains(&"naming style warning: functions name 'GetValue' should use camelCase"), "{:?}", warnings);
        assert!(warnings.contains(&"naming style warning: parameters name 'bad_name' should use PascalCase"), "{:?}", warnings);
        assert!(warnings.contains(&"naming style warning: variables name 'wrong_name' should use UPPER_SNAKE_CASE"), "{:?}", warnings);
        assert!(!warnings.iter().any(|w| w.contains("MAX_HP")), "{:?}", warnings);
        assert!(matches_convention("MAX_HP", "UPPER_SNAKE_CASE") && !matches_convention("MAX__HP", "UPPER_SNAKE_CASE"));
        assert!(matches_convention("itemCount", "camelCase") && !matches_convention("ItemCount", "camelCase"));
    }
}

const EXTERN_TYPES_HELP: &str = "native code takes number, i8 to u64, float, f32, bool, string, array<i32> (and other numbers), an extern def and func<...> callbacks; results may be void or a small extern def";
