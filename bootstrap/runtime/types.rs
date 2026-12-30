//! Static type checking for `clpp-boot check` and the language server.
//!
//! Gradual: an expression whose type cannot be worked out is `?` and never
//! causes an error, so the checker only reports mistakes it is sure about.
//!
//! Types are strings. Defs and enums are written `Name@path` so the same type
//! reached through different `link` aliases compares equal.

use crate::analysis::{Analysis, Diag, FileIndex, Severity, Sym, SymKind};
use crate::ast::*;
use crate::lex::Tk;
use crate::roblox;
use std::collections::HashMap;

const UNKNOWN: &str = "?";
const INTS: &[&str] = &["number", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"];
const FLOATS: &[&str] = &["float", "f16", "f32", "f64"];

fn is_int(t: &str) -> bool {
    INTS.contains(&t)
}
fn is_float(t: &str) -> bool {
    FLOATS.contains(&t)
}
fn is_numeric(t: &str) -> bool {
    is_int(t) || is_float(t)
}

/// Readable form: `Node@c:/x/ast.clp` -> `Node`.
pub fn show(t: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for c in t.chars() {
        match c {
            '@' => skipping = true,
            '<' | '>' | ',' => {
                skipping = false;
                out.push(c);
                if c == ',' {
                    out.push(' ');
                }
            }
            _ if !skipping => out.push(c),
            _ => {}
        }
    }
    out
}

pub fn path_key(p: &std::path::Path) -> String {
    crate::analysis::clean_path(p).to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Splits `array<x, y>` into ("array", ["x", "y"]), respecting nesting.
pub fn split_type(t: &str) -> (String, Vec<String>) {
    let Some(open) = t.find('<') else { return (t.to_string(), Vec::new()) };
    let inner = &t[open + 1..t.len().saturating_sub(1)];
    let mut args = Vec::new();
    let mut depth = 0;
    let mut current = String::new();
    for c in inner.chars() {
        match c {
            '<' => {
                depth += 1;
                current.push(c);
            }
            '>' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => {
                args.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(c),
        }
    }
    if !current.trim().is_empty() {
        args.push(current.trim().to_string());
    }
    (t[..open].to_string(), args)
}

thread_local! {
    /// Indexes of the linked files of the file being checked, by path key,
    /// so `Alias.Name` can follow an alias declared in the linked file.
    static LINKED: std::cell::RefCell<HashMap<String, FileIndex>> = std::cell::RefCell::new(HashMap::new());
    static ALIAS_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `def Unit = Hero` in a linked file: the target type and that file's index.
fn linked_alias(path: &str, name: &str) -> Option<(String, FileIndex)> {
    LINKED.with(|l| {
        let l = l.borrow();
        let index = l.get(path)?;
        let s = index.find(name)?;
        if s.kind == SymKind::TypeAlias {
            Some((s.ty.clone()?, index.clone()))
        } else {
            None
        }
    })
}

/// Canonical type of a type written in the file `ctx`.
fn canon(written: &str, ctx: &FileIndex) -> String {
    let (base, args) = split_type(written.trim());
    // `typeof:lives`, `typeof:hero.Pos`: the declared type of a global of this
    // file, then of each field along the path.
    if let Some(path) = base.strip_prefix("typeof:") {
        if ALIAS_DEPTH.with(|d| d.get()) >= 8 {
            return UNKNOWN.into();
        }
        let mut parts = path.split('.');
        let first = parts.next().unwrap_or("");
        let Some(var) = ctx.find(first).filter(|s| s.kind == SymKind::Variable) else { return UNKNOWN.into() };
        let Some(mut ty) = var.ty.clone() else { return UNKNOWN.into() };
        ALIAS_DEPTH.with(|d| d.set(d.get() + 1));
        let mut current = canon(&ty, ctx);
        for field in parts {
            let name = current.split_once('@').map(|(n, _)| n.to_string()).unwrap_or_default();
            match ctx.find(&name).filter(|s| s.kind == SymKind::Def).and_then(|d| d.children.iter().find(|c| c.name == field && c.kind == SymKind::Field)) {
                Some(f) => {
                    ty = f.ty.clone().unwrap_or_else(|| UNKNOWN.into());
                    current = canon(&ty, ctx);
                }
                None => {
                    current = UNKNOWN.into();
                    break;
                }
            }
        }
        ALIAS_DEPTH.with(|d| d.set(d.get() - 1));
        return current;
    }
    let args: Vec<String> = args.iter().map(|a| canon(a, ctx)).collect();
    let base = match base.as_str() {
        _ if base.contains('@') => base, // already canonical (substituted type argument)
        "number" | "float" | "string" | "bool" | "void" | "auto" | "array" | "dictionary" | "optional" | "func" | "i8" | "i16" | "i32" | "i64"
        | "u8" | "u16" | "u32" | "u64" | "f16" | "f32" | "f64" => base,
        _ => match base.split_once('.') {
            Some((alias, name)) => match ctx.links.iter().find(|l| l.alias == alias && !l.native) {
                Some(link) => {
                    let key = path_key(&link.target);
                    if args.is_empty() && ALIAS_DEPTH.with(|d| d.get()) < 8 {
                        if let Some((target, index)) = linked_alias(&key, name) {
                            ALIAS_DEPTH.with(|d| d.set(d.get() + 1));
                            let resolved = canon(&target, &index);
                            ALIAS_DEPTH.with(|d| d.set(d.get() - 1));
                            return resolved;
                        }
                    }
                    // A type the linked file does not have, or a file that did
                    // not load, is already an error: no second error as a mismatch.
                    let missing = LINKED.with(|l| l.borrow().get(&key).map(|index| index.find(name).is_none()).unwrap_or(true));
                    if missing {
                        return UNKNOWN.into();
                    }
                    format!("{}@{}", name, key)
                }
                None if ctx.roblox_enum(alias, name).is_some() => roblox::link_type(&base),
                None => return UNKNOWN.into(),
            },
            None => match ctx.visible(&base) {
                Some((owner, s)) if matches!(s.kind, SymKind::Def | SymKind::Enum | SymKind::Interface) => format!("{}@{}", base, path_key(&owner.path)),
                Some((_, s)) if s.kind == SymKind::TypeAlias && s.ty.is_some() && args.is_empty() => {
                    return canon(s.ty.as_deref().unwrap_or("?"), ctx);
                }
                _ => return UNKNOWN.into(),
            },
        },
    };
    if base == "auto" {
        return UNKNOWN.into();
    }
    if args.is_empty() {
        match base.as_str() {
            "array" => "array<?>".into(),
            "dictionary" => "dictionary<?,?>".into(),
            _ => base,
        }
    } else {
        format!("{}<{}>", base, args.join(","))
    }
}

/// Can a value of type `actual` be stored where `target` is expected?
fn optional_inner(t: &str) -> Option<String> {
    let (base, args) = split_type(t);
    if base == "optional" {
        Some(args.first().cloned().unwrap_or_else(|| UNKNOWN.into()))
    } else {
        None
    }
}

pub fn assignable(target: &str, actual: &str) -> bool {
    if target == UNKNOWN || actual == UNKNOWN || target == actual {
        return true;
    }
    if let Some(inner) = optional_inner(target) {
        return actual == "null"
            || assignable(&inner, actual)
            || optional_inner(actual).map(|a| assignable(&inner, &a)).unwrap_or(false);
    }
    if optional_inner(actual).is_some() {
        return false; // may be null: check with `!= null` first
    }
    if is_numeric(target) && is_int(actual) {
        return true; // whole numbers widen and sized types convert
    }

    if is_float(target) && is_float(actual) {
        return true;
    }
    if actual == "null" {
        return !is_numeric(target) && target != "bool";
    }
    let (tb, ta) = split_type(target);
    let (ab, aa) = split_type(actual);
    if tb == ab && (ta.is_empty() || aa.is_empty()) {
        return true; // `Box { }` carries no type arguments: treat them as unknown
    }
    if tb != ab || ta.len() != aa.len() {
        return false;
    }
    ta.iter().zip(&aa).all(|(t, a)| t == UNKNOWN || a == UNKNOWN || t == a)
}

fn conversion_help(target: &str, actual: &str) -> Option<String> {
    if split_type(target).0 == "func" {
        return Some("pass a function: a name like MyFunction, or a lambda: func (number x) -> number { return x }".into());
    }
    if optional_inner(actual).is_some() {
        return Some("the value may be null: check it first, for example: if (value != null) { ... }".into());
    }
    if is_numeric(target) && actual == "string" {
        return Some("convert the text with Text.toNumber(...)".into());
    }
    if target == "string" && is_numeric(actual) {
        return Some("turn the number into text with .: \"\" or Text.format(\"{}\", value)".into());
    }
    if is_int(target) && is_float(actual) {
        return Some("use Math.floor, Math.round or Math.trunc, or declare a float".into());
    }
    if target == "bool" {
        return Some("compare explicitly, for example: value != 0".into());
    }
    None
}

/// Replaces whole-word type parameters (`T` in `array<T>`) by arguments.
pub fn substitute(t: &str, params: &[String], args: &[String]) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            match params.iter().position(|p| p == word) {
                Some(i) => out.push_str(&args[i]),
                None => out.push_str(word),
            }
            word.clear();
        }
    };
    for c in t.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

pub struct TypeChecker<'a> {
    a: &'a Analysis,
    index: &'a FileIndex,
    globals: HashMap<String, String>,
    scopes: Vec<HashMap<String, String>>,
    this_type: Option<String>,
    return_type: Option<String>,
    /// The call written as a statement, whose result is thrown away.
    discarded_call: Option<usize>,
    /// Types returned by each `comptime { }` being checked, innermost last.
    comptime_returns: Vec<Vec<String>>,
    pub diags: Vec<Diag>,
    /// Types worked out for `auto` declarations and untyped loop variables,
    /// keyed by the position of the declared name (canonical form).
    pub inferred: HashMap<(usize, usize), String>,
    /// Checking a match pattern: `Shape::Circle` alone stands for any Circle.
    in_pattern: bool,
}

impl<'a> TypeChecker<'a> {
    pub fn new(a: &'a Analysis, index: &'a FileIndex) -> Self {
        LINKED.with(|l| {
            let mut l = l.borrow_mut();
            l.clear();
            for linked in a.linked.values() {
                l.insert(path_key(&linked.path), linked.clone());
            }
        });
        TypeChecker { a, index, globals: HashMap::new(), scopes: Vec::new(), this_type: None, return_type: None, discarded_call: None, comptime_returns: Vec::new(), diags: Vec::new(), inferred: HashMap::new(), in_pattern: false }
    }

    fn column_of(&self, line: usize, name: &str) -> usize {
        self.a.tokens.iter().find(|t| t.line == line && t.text == name && t.kind != Tk::Eof).map(|t| t.column).unwrap_or(0)
    }

    fn error(&mut self, line: usize, anchor: &str, message: String, help: Option<String>) {
        let col = if anchor.is_empty() { 0 } else { self.column_of(line, anchor) };
        let len = if col == 0 { 0 } else { anchor.chars().count() };
        if self.diags.iter().any(|d| d.line == line && d.message == message) {
            return;
        }
        self.diags.push(Diag { line, col, len, severity: Severity::Error, message, help });
    }

    fn warning(&mut self, line: usize, anchor: &str, message: String, help: Option<String>) {
        let col = if anchor.is_empty() { 0 } else { self.column_of(line, anchor) };
        let len = if col == 0 { 0 } else { anchor.chars().count() };
        if self.diags.iter().any(|d| d.line == line && d.message == message) {
            return;
        }
        self.diags.push(Diag { line, col, len, severity: Severity::Warning, message, help });
    }

    /// `float half = count / 2`: whole numbers divide as whole numbers (7 / 2
    /// is 3) before the result becomes a float, which is rarely meant.
    fn whole_division_into_float(&mut self, target: &str, value: &Expr) {
        if !is_float(target) {
            return;
        }
        if let ExprKind::Binary(op, l, r) = &value.kind {
            if op == "/" {
                let (lt, rt) = (self.quiet_type(l), self.quiet_type(r));
                if is_int(&lt) && is_int(&rt) {
                    self.warning(
                        value.line,
                        "/",
                        format!("this divides two whole numbers, so the fraction is lost before it becomes {}", show(target)),
                        Some("write one side as a float: count / 2.0, or (float count) / 2".into()),
                    );
                }
            }
        }
    }

    /// The type of an expression without reporting anything (literals and paths).
    fn quiet_type(&self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Int(_) => "number".into(),
            ExprKind::Float(_) => "float".into(),
            ExprKind::Typed(t, _) => canon(&t.render(), self.index),
            _ => self.path_type(e).unwrap_or_else(|| UNKNOWN.into()),
        }
    }

    /// `Mage@p` is an `Entity@q` when Mage inherits from Entity.
    fn is_subclass(&self, actual: &str, target: &str) -> bool {
        let target_base = split_type(target).0;
        let Some((mut def, mut index)) = self.def_sym(actual) else { return false };
        for _ in 0..16 {
            let Some((ctx, base)) = crate::analysis::base_of(def, index, &self.a.linked) else { return false };
            if format!("{}@{}", base.name, path_key(&ctx.path)) == target_base {
                return true;
            }
            def = base;
            index = ctx;
        }
        false
    }

    fn mismatch(&mut self, line: usize, anchor: &str, what: &str, target: &str, actual: &str) {
        let inner_target = optional_inner(target).unwrap_or_else(|| target.to_string());
        if self.is_interface(&inner_target) && actual != UNKNOWN && actual != "null" {
            let actual_inner = optional_inner(actual).unwrap_or_else(|| actual.to_string());
            if self.shape_sym(&actual_inner).is_some() && optional_inner(actual).is_none() {
                let missing = self.missing_for(&actual_inner, &inner_target);
                if !missing.is_empty() {
                    let message = format!("{}: {} does not satisfy {}", what, show(actual), show(&inner_target));
                    self.error(line, anchor, message, Some(format!("missing: {}", missing.join(", "))));
                }
                return;
            }
        }
        if !assignable(target, actual) && !self.is_subclass(actual, &inner_target) && !self.is_loose_list(&inner_target, actual) {
            let message = format!("{}: expected {}, got {}", what, show(target), show(actual));
            self.error(line, anchor, message, conversion_help(target, actual));
        }
    }

    /// `array<Player> all = Players.GetPlayers()`: Roblox lists its objects as
    /// Instance, and the program says which class they are.
    fn is_loose_list(&self, target: &str, actual: &str) -> bool {
        match (split_type(target), split_type(actual)) {
            ((tb, ta), (ab, aa)) if tb == "array" && ab == "array" => match (ta.first(), aa.first()) {
                (Some(t), Some(a)) => roblox::type_name(a).is_some() && self.is_subclass(t, a),
                _ => false,
            },
            _ => false,
        }
    }

    /// The type of a Roblox value, or of an alias of `link @roblox.X`.
    fn roblox_value(&self, name: &str) -> Option<String> {
        self.index.roblox_value(name).filter(|s| s.kind == SymKind::Variable).and_then(|s| s.ty.clone())
    }

    /// Is this canonical type a class of Roblox (and not a data type)?
    fn is_instance(&self, t: &str) -> bool {
        roblox::type_name(t) == Some("Instance") || (roblox::type_name(t).is_some() && self.is_subclass(t, &roblox::link_type("Instance")))
    }

    /// `FindFirstChild` and the others that give an Instance: the class comes
    /// from the variable on the left, or from the class name in the call.
    fn child_type(&mut self, line: usize, method: &str, args: &[Expr], expected: Option<&str>) -> Option<String> {
        let wanted = expected.map(|t| optional_inner(t).unwrap_or_else(|| t.to_string())).filter(|t| self.is_instance(t));
        let instance = roblox::link_type("Instance");
        match method {
            "FindFirstChildOfClass" | "FindFirstChildWhichIsA" | "FindFirstAncestorOfClass" | "FindFirstAncestorWhichIsA" => {
                let name = match args.first().map(|a| &a.kind) {
                    Some(ExprKind::Str(s)) => s.to_string(),
                    _ => return Some(format!("optional<{}>", wanted.unwrap_or(instance))),
                };
                let class = roblox::link_type(&name);
                if !self.is_instance(&class) {
                    let help = self.index.roblox.as_deref().and_then(|r| crate::diag::closest(&name, r.types().map(|s| s.name.as_str())).map(|c| format!("did you mean \"{}\"?", c)));
                    self.error(line, "", format!("Roblox has no class called '{}'", name), help);
                    return Some(UNKNOWN.into());
                }
                Some(format!("optional<{}>", class))
            }
            "FindFirstChild" | "FindFirstAncestor" => Some(format!("optional<{}>", wanted.unwrap_or(instance))),
            "WaitForChild" if args.len() > 1 => Some(format!("optional<{}>", wanted.unwrap_or(instance))),
            "WaitForChild" | "Clone" => Some(wanted.unwrap_or(instance)),
            _ => None,
        }
    }

    /// A function given to an event: it may take fewer values than the event
    /// sends, but not more, and each must be able to hold what is sent.
    fn check_handler(&mut self, line: usize, event: &str, handler: &str) {
        if let Some(sent) = self.def_sym(event).map(|(d, _)| d.params.clone()) {
            self.check_sent(line, "this event", &sent, handler);
        }
    }

    /// The values that arrive against the parameters of the function.
    fn check_sent(&mut self, line: usize, what: &str, sent: &[String], handler: &str) {
        let (base, parts) = split_type(handler);
        if base != "func" || parts.is_empty() {
            return;
        }
        let takes = &parts[..parts.len() - 1];
        let open = sent.last().map(|t| t == "any").unwrap_or(false);
        if takes.len() > sent.len() && !open {
            self.error(line, "", format!("{} sends {} value(s), but the function takes {}", what, sent.len(), takes.len()), Some(format!("it sends: {}", sent.iter().map(|t| show(t)).collect::<Vec<_>>().join(", "))));
            return;
        }
        for (i, (take, send)) in takes.iter().zip(sent).enumerate() {
            let send = canon(send, self.index);
            if !assignable(take, &send) && !self.is_subclass(&send, take) && !self.is_subclass(take, &send) {
                self.error(line, "", format!("value {} of {} is {}, but the function takes {}", i + 1, what, show(&send), show(take)), None);
            }
        }
    }

    /// `position * 2.0`, `frame * offset`: the operators of a Roblox type.
    fn roblox_operator(&mut self, line: usize, op: &str, lt: &str, rt: &str) -> Option<String> {
        let (left, _) = split_type(lt);
        let owner = match (roblox::type_name(&left), roblox::type_name(rt)) {
            (Some(_), _) => left,
            (None, Some(_)) if op == "*" && is_numeric(lt) => rt.to_string(),
            _ => return None,
        };
        let method = crate::parse::operator_call(op).map(|(m, ..)| m).filter(|_| matches!(op, "+" | "-" | "*" | "/"))?;
        let other = if owner == rt && is_numeric(lt) { lt } else { rt };
        if other == UNKNOWN {
            return Some(UNKNOWN.into());
        }
        let (def, _) = self.def_sym(&owner)?;
        let choices: Vec<&Sym> = def.children.iter().filter(|c| c.name == method).collect();
        if let Some(m) = choices.iter().find(|m| m.params.first().map(|p| assignable(p, other)).unwrap_or(false)) {
            return Some(m.ty.clone().unwrap_or_else(|| UNKNOWN.into()));
        }
        let help = if choices.is_empty() {
            None
        } else {
            Some(format!("{} {} takes: {}", show(&owner), op, choices.iter().filter_map(|m| m.params.first()).map(|p| show(p)).collect::<Vec<_>>().join(", ")))
        };
        self.error(line, op, format!("cannot use '{}' with {} and {}", op, show(lt), show(rt)), help);
        Some(UNKNOWN.into())
    }

    // ------------------------------------------------------------ lookups

    /// Index of the file that declares a canonical `Name@path` type.
    /// The variant `name` of the enum with this canonical type.
    fn variant_sym(&self, enum_type: &str, name: &str) -> Option<Sym> {
        let index = self.index_for(enum_type)?;
        let enum_name = enum_type.split_once('@')?.0;
        let e = index.find(enum_name).filter(|e| e.kind == SymKind::Enum)?;
        e.children.iter().find(|v| v.name == name).cloned()
    }

    /// `Shape::Circle(2.0)`: one value per field, each of its field's type.
    fn variant_call(&mut self, e: &Expr, base: &Expr, variant: &str, args: &[Expr]) -> Option<String> {
        let saved = std::mem::replace(&mut self.in_pattern, true);
        let et = self.expr(&Expr { kind: ExprKind::Scope(Box::new(base.clone()), variant.to_string()), line: e.line, site: None }, None);
        self.in_pattern = saved;
        let v = self.variant_sym(&et, variant)?;
        let enum_name = et.split_once('@').map(|(n, _)| n.to_string()).unwrap_or_default();
        if v.children.len() != args.len() {
            let message = if v.children.is_empty() {
                format!("{}::{} has no fields: write it without (...)", enum_name, variant)
            } else {
                format!("{}::{} takes {} field(s), got {}", enum_name, variant, v.children.len(), args.len())
            };
            self.error(e.line, variant, message, Some(v.signature.clone()));
        }
        let ctx = self.index_for(&et).unwrap_or(self.index);
        for (field, arg) in v.children.iter().zip(args) {
            let want = canon(field.ty.as_deref().unwrap_or(UNKNOWN), ctx);
            let got = self.expr(arg, Some(&want));
            self.mismatch(arg.line, variant, &format!("field '{}' of {}::{}", field.name, enum_name, variant), &want, &got);
            Self::settle_float(arg, &want, &got);
        }
        for arg in args.iter().skip(v.children.len()) {
            self.expr(arg, None);
        }
        Some(et)
    }

    fn index_for(&self, canonical: &str) -> Option<&'a FileIndex> {
        let path = canonical.split_once('@')?.1;
        let path = split_type(path).0;
        if path_key(&self.index.path) == path {
            return Some(self.index);
        }
        if path == roblox::FILE {
            return self.index.roblox.as_deref().map(|r| &r.index);
        }
        self.a.linked.values().find(|l| path_key(&l.path) == path)
    }

    /// The def or interface a canonical `Name@path` type names.
    fn shape_sym(&self, canonical: &str) -> Option<(&'a Sym, &'a FileIndex)> {
        let name = canonical.split_once('@')?.0;
        let index = self.index_for(canonical)?;
        index.find(name).filter(|s| matches!(s.kind, SymKind::Def | SymKind::Interface)).map(|s| (s, index))
    }

    fn is_interface(&self, canonical: &str) -> bool {
        self.shape_sym(canonical).map(|(s, _)| s.kind == SymKind::Interface).unwrap_or(false)
    }

    /// What `actual` lacks to satisfy the interface `target` (empty: it does).
    fn missing_for(&self, actual: &str, target: &str) -> Vec<String> {
        let Some((iface, ictx)) = self.shape_sym(target) else { return Vec::new() };
        let required = crate::analysis::typed_members(iface, ictx, &self.a.linked, &[], &|t, c| canon(t, c));
        let have = match self.shape_sym(actual) {
            Some((d, dctx)) => crate::analysis::typed_members(d, dctx, &self.a.linked, &split_type(actual).1, &|t, c| canon(t, c)),
            None => Vec::new(),
        };
        let mut missing = Vec::new();
        for (req, rctx) in required {
            let label = match req.kind {
                SymKind::Method => format!("{}({})", req.name, req.params.join(", ")),
                _ => req.name.clone(),
            };
            let Some((found, fctx)) = have.iter().find(|(m, _)| m.name == req.name) else {
                missing.push(label);
                continue;
            };
            let want = canon(req.ty.as_deref().unwrap_or("?"), rctx);
            let got = canon(found.ty.as_deref().unwrap_or("?"), fctx);
            let found_params: Vec<String> = found.params.iter().map(|p| canon(p, fctx)).collect();
            let same_kind = (req.kind == SymKind::Method) == (found.kind == SymKind::Method);
            let fits = assignable(&want, &got) || self.is_subclass(&got, &want);
            let params_fit = req.kind != SymKind::Method
                || (found.arity == req.arity
                    && req.params.iter().zip(&found_params).all(|(w, g)| {
                        let w = canon(w, rctx);
                        assignable(&w, g) || assignable(g, &w)
                    }));
            if !same_kind || !fits || !params_fit {
                missing.push(format!("{} (with other types)", label));
            }
        }
        missing
    }

    fn def_sym(&self, canonical: &str) -> Option<(&'a Sym, &'a FileIndex)> {
        let name = canonical.split_once('@')?.0;
        let index = self.index_for(canonical)?;
        index.find(name).filter(|s| s.kind == SymKind::Def).map(|s| (s, index))
    }

    /// The type a variable was declared with, below what a check proved.
    fn unproven(&self, name: &str) -> Option<String> {
        let proven = self.local(name)?;
        let below = self.scopes.iter().rev().filter_map(|s| s.get(name)).find(|t| **t != proven);
        below.or_else(|| self.globals.get(name)).cloned()
    }

    fn local(&self, name: &str) -> Option<String> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    fn record(&mut self, pos: Pos, ty: &str) {
        if ty != UNKNOWN && ty != "null" && !ty.is_empty() {
            self.inferred.insert((pos.line, pos.col), ty.to_string());
        }
    }

    fn declare(&mut self, name: &str, ty: String) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), ty);
        }
    }

    fn linked_alias(&self, e: &Expr) -> Option<&'a FileIndex> {
        match &e.kind {
            ExprKind::Ident(n) if self.local(n).is_none() => self.a.linked.get(n.as_str()).filter(|l| !l.path.to_string_lossy().starts_with('@')),
            _ => None,
        }
    }

    fn native_alias(&self, e: &Expr) -> Option<&'static str> {
        let ExprKind::Ident(n) = &e.kind else { return None };
        if self.local(n).is_some() {
            return None;
        }
        let link = self.index.links.iter().find(|l| &l.alias == n && l.native)?;
        crate::stdlib::module_alias(&link.target.to_string_lossy()).map(|(k, _)| k)
    }

    // ------------------------------------------------------------ program

    pub fn check(&mut self, program: &Program) {
        self.scopes.push(HashMap::new());
        // Declared global types first: functions may use globals declared later.
        for item in &program.items {
            if let Item::Global { stmt, .. } = item {
                if let StmtKind::Var { name, ty: Some(t), .. } = &stmt.kind {
                    self.globals.insert(name.clone(), canon(&t.render(), self.index));
                }
            }
        }
        for item in &program.items {
            match item {
                Item::Global { stmt, .. } => {
                    if let StmtKind::Var { name, ty, init, pos, .. } = &stmt.kind {
                        let declared = ty.as_ref().map(|t| canon(&t.render(), self.index));
                        if let Some(e) = init {
                            if let Some(d) = &declared {
                                self.whole_division_into_float(&d.clone(), e);
                            }
                            let actual = self.typed_value(e, declared.as_deref());
                            match &declared {
                                Some(d) => self.mismatch(stmt.line, name, &format!("'{}'", name), d, &actual),
                                None => {
                                    self.record(*pos, &actual);
                                    self.globals.insert(name.clone(), actual);
                                }
                            }
                        }
                    }
                }
                Item::Function { decl, .. } => self.function(decl, None),
                Item::Def { decl, .. } => {
                    let self_type = format!("{}@{}", decl.name, path_key(&self.index.path));
                    for f in &decl.fields {
                        if let Some(d) = &f.default {
                            let target = canon(&f.ty.render(), self.index);
                            let actual = self.typed_value(d, Some(&target));
                            self.mismatch(f.pos.line, &f.name, &format!("default of field '{}'", f.name), &target, &actual);
                        }
                    }
                    for m in &decl.methods {
                        self.function(m, Some(self_type.clone()));
                    }
                }
                Item::Stmt(s) => self.stmt(s),
                _ => {}
            }
        }
    }

    fn function(&mut self, f: &FnDecl, this_type: Option<String>) {
        let saved = (self.this_type.take(), self.return_type.take(), std::mem::take(&mut self.scopes));
        self.this_type = this_type;
        self.return_type = Some(canon(&f.ret.render(), self.index));
        let mut scope = HashMap::new();
        for (name, ty) in f.params.iter().zip(&f.param_types) {
            scope.insert(name.clone(), canon(&ty.render(), self.index));
        }
        self.scopes.push(scope);
        self.block(&f.body);
        self.this_type = saved.0;
        self.return_type = saved.1;
        self.scopes = saved.2;
    }

    fn block(&mut self, stmts: &[Stmt]) {
        self.scopes.push(HashMap::new());
        for s in stmts {
            self.stmt(s);
        }
        self.scopes.pop();
    }

    /// Variables that are not null when `cond` is true: `x != null`, joined
    /// by `and`, or `not (x == null or ...)`.
    fn narrowed(&self, cond: &Expr) -> Vec<(String, String)> {
        match &cond.kind {
            ExprKind::Binary(op, a, b) if op == "and" => {
                let mut v = self.narrowed(a);
                v.extend(self.narrowed(b));
                v
            }
            ExprKind::Binary(op, a, b) if op == "!=" => self.null_compared(a, b),
            ExprKind::Unary(op, inner) if op == "not" => self.narrowed_when_false(inner),
            // `if (shape:is<Circle>)`: shape is a Circle inside.
            ExprKind::Is(inner, types, false) => self.narrowed_to(inner, types),
            // `if (ctx)` is `if (ctx != null)`; `if (box.Item)` too.
            ExprKind::Ident(_) | ExprKind::Member(..) => self.null_compared(cond, &Expr { kind: ExprKind::Null, line: cond.line, site: None }),
            _ => Vec::new(),
        }
    }

    /// The type of a function given as a value, without reporting anything.
    fn quiet_handler(&self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Lambda(decl) => {
                let mut parts: Vec<String> = decl.param_types.iter().map(|t| canon(&t.render(), self.index)).collect();
                parts.push(UNKNOWN.into());
                format!("func<{}>", parts.join(","))
            }
            ExprKind::Ident(n) if self.local(n).is_none() && !self.globals.contains_key(n) => {
                self.index.find(n).filter(|s| s.kind == SymKind::Function).map(|s| func_type(s, self.index)).unwrap_or_else(|| UNKNOWN.into())
            }
            _ => self.path_type(e).unwrap_or_else(|| UNKNOWN.into()),
        }
    }

    /// `box.Item`, `@Context`, `a.b.c`: a path that narrowing can remember
    /// (it never collides with a variable name).
    fn path_key(e: &Expr) -> Option<String> {
        match &e.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            ExprKind::This => Some("@this".into()),
            ExprKind::Member(base, field) => Some(format!("{}.{}", Self::path_key(base)?, field)),
            _ => None,
        }
    }

    /// The type of a path, without reporting anything.
    fn path_type(&self, e: &Expr) -> Option<String> {
        if let Some(t) = Self::path_key(e).and_then(|k| self.local(&k)) {
            return Some(t);
        }
        match &e.kind {
            ExprKind::Ident(n) => self.globals.get(n).cloned().or_else(|| self.roblox_value(n)),
            ExprKind::This => self.this_type.clone(),
            ExprKind::Member(base, field) => {
                let bt = self.path_type(base)?;
                self.member_of_quiet(&bt, field).filter(|m| m.kind == SymKind::Field).and_then(|m| m.ty)
            }
            _ => None,
        }
    }

    /// Variables that are not null when `cond` is false: `x == null`, joined
    /// by `or` (`if (x == null or done) { return }` leaves x not null).
    fn narrowed_when_false(&self, cond: &Expr) -> Vec<(String, String)> {
        match &cond.kind {
            ExprKind::Binary(op, a, b) if op == "or" => {
                let mut v = self.narrowed_when_false(a);
                v.extend(self.narrowed_when_false(b));
                v
            }
            ExprKind::Binary(op, a, b) if op == "==" => self.null_compared(a, b),
            ExprKind::Unary(op, inner) if op == "not" => self.narrowed(inner),
            ExprKind::Is(inner, types, true) => self.narrowed_to(inner, types),
            _ => Vec::new(),
        }
    }

    /// `x:is<Circle>` with one type: the path `x` has that type.
    fn narrowed_to(&self, value: &Expr, types: &[TypeName]) -> Vec<(String, String)> {
        match (Self::path_key(value), types) {
            (Some(key), [t]) => vec![(key, canon(&t.render(), self.index))],
            _ => Vec::new(),
        }
    }

    /// Whether a value of type `value` can have the type `target`: NEVER,
    /// MAYBE or ALWAYS (only numbers and bools, which are never null).
    fn is_verdict(&self, value: &str, target: &str) -> u8 {
        if value == UNKNOWN || target == UNKNOWN || value == "null" {
            return MAYBE;
        }
        if let Some(inner) = optional_inner(value) {
            return self.is_verdict(&inner, target).min(MAYBE);
        }
        if let Some(inner) = optional_inner(target) {
            return self.is_verdict(value, &inner);
        }
        let (vk, tk) = (self.type_kind(value), self.type_kind(target));
        if vk.is_empty() || tk.is_empty() {
            return MAYBE;
        }
        if value == target {
            return if matches!(vk, "int" | "float" | "bool") { ALWAYS } else { MAYBE };
        }
        if vk == "def" && tk == "def" {
            return if self.is_subclass(value, target) || self.is_subclass(target, value) { MAYBE } else { NEVER };
        }
        if vk == tk {
            MAYBE
        } else {
            NEVER
        }
    }

    /// "int", "float", "string", "bool", "array", "dictionary", "func",
    /// "def", or "" when the checker does not follow it (enums, interfaces,
    /// type parameters).
    fn type_kind(&self, t: &str) -> &'static str {
        let base = split_type(t).0;
        match base.as_str() {
            "float" | "f64" | "f32" | "f16" => "float",
            b if crate::stdlib::is_numeric_type(b) => "int",
            "string" => "string",
            "bool" => "bool",
            "array" => "array",
            "dictionary" => "dictionary",
            "func" => "func",
            _ if self.def_sym(t).is_some() => "def",
            _ => "",
        }
    }

    /// `x` and its type without `optional` when one side of a comparison is
    /// an optional variable and the other is `null`.
    fn null_compared(&self, a: &Expr, b: &Expr) -> Vec<(String, String)> {
        let value = match (&a.kind, &b.kind) {
            (_, ExprKind::Null) => a,
            (ExprKind::Null, _) => b,
            _ => return Vec::new(),
        };
        let Some(key) = Self::path_key(value) else { return Vec::new() };
        match self.path_type(value).as_deref().and_then(optional_inner) {
            Some(inner) => vec![(key, inner)],
            None => Vec::new(),
        }
    }

    fn condition(&mut self, e: &Expr, what: &str) {
        let t = self.expr(e, None);
        if !usable_as_condition(&t) {
            let help = condition_help(&t).or_else(|| conversion_help("bool", &t));
            self.error(e.line, "", format!("{} needs a bool, got {}", what, show(&t)), help);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Var { name, ty, init, pos, is_const } => {
                let declared = ty.as_ref().map(|t| canon(&t.render(), self.index));
                if let (Some(d), Some(e)) = (&declared, init) {
                    self.whole_division_into_float(&d.clone(), e);
                }
                let actual = match init {
                    Some(e) => self.typed_value(e, declared.as_deref()),
                    None => UNKNOWN.into(),
                };
                if declared.is_none() {
                    self.record(*pos, &actual);
                }
                if let (Some(d), Some(_)) = (&declared, init) {
                    self.mismatch(s.line, name, &format!("'{}'", name), d, &actual);
                }
                self.declare(name, declared.unwrap_or(actual));
                if *is_const {
                    // A marker next to the name, so it follows the same scoping.
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.insert(format!("\0const:{}", name), String::new());
                    }
                }
            }
            StmtKind::Expr(e) => {
                if matches!(e.kind, ExprKind::Call(..)) {
                    self.discarded_call = Some(e as *const Expr as usize);
                }
                self.expr(e, None);
                self.discarded_call = None;
            }
            StmtKind::Block(b) => self.block(b),
            StmtKind::If(c, then, otherwise) => {
                self.condition(c, "if");
                let narrowed = self.narrowed(c);
                self.scopes.push(narrowed.into_iter().collect());
                self.block(then);
                self.scopes.pop();
                let when_false = self.narrowed_when_false(c);
                if let Some(o) = otherwise {
                    self.scopes.push(when_false.iter().cloned().collect());
                    self.block(o);
                    self.scopes.pop();
                }
                // `if (x == null) { return }`: after it, x is not null.
                if otherwise.is_none() && always_leaves(then) {
                    for (name, t) in when_false {
                        self.declare(&name, t);
                    }
                }
            }
            StmtKind::While(c, b) => {
                self.condition(c, "while");
                let narrowed = self.narrowed(c);
                self.scopes.push(narrowed.into_iter().collect());
                self.block(b);
                self.scopes.pop();
            }
            StmtKind::DoWhile(b, c) => {
                self.block(b);
                self.condition(c, "do-while");
            }
            StmtKind::Match(subject, arms) => {
                let st = self.expr(subject, None);
                let mut covered: Vec<String> = Vec::new();
                let mut wildcard = false;
                for arm in arms {
                    let mut bound: HashMap<String, String> = HashMap::new();
                    let binds = arm.patterns.iter().flatten().any(|p| crate::ast::variant_pattern(p).is_some());
                    if binds && arm.patterns.len() > 1 {
                        self.error(arm.line, "", "a pattern that names fields must be alone in its case".into(), Some("write one case per variant: Shape::Circle(r) => ...".into()));
                    }
                    for p in &arm.patterns {
                        match p {
                            None => wildcard = true,
                            Some(p) => {
                                if let Some((base, variant, names)) = crate::ast::variant_pattern(p) {
                                    // `Shape::Circle(r)`: r gets the field's type.
                                    let saved = std::mem::replace(&mut self.in_pattern, true);
                                    let pt = self.expr(&Expr { kind: ExprKind::Scope(Box::new(base.clone()), variant.to_string()), line: p.line, site: None }, Some(&st));
                                    self.in_pattern = saved;
                                    if !assignable(&st, &pt) && !assignable(&pt, &st) {
                                        self.error(p.line, "", format!("match case is {}, but the value is {}", show(&pt), show(&st)), None);
                                    }
                                    if let Some(v) = self.variant_sym(&pt, variant) {
                                        let enum_name = pt.split_once('@').map(|(n, _)| n.to_string()).unwrap_or_default();
                                        if v.children.len() != names.len() {
                                            self.error(
                                                p.line,
                                                variant,
                                                format!("{}::{} has {} field(s), the pattern names {}", enum_name, variant, v.children.len(), names.len()),
                                                Some(v.signature.clone()),
                                            );
                                        }
                                        let ctx = self.index_for(&pt).unwrap_or(self.index);
                                        for (field, n) in v.children.iter().zip(names) {
                                            if let ExprKind::Ident(name) = &n.kind {
                                                if name != "_" {
                                                    bound.insert(name.clone(), canon(field.ty.as_deref().unwrap_or(UNKNOWN), ctx));
                                                }
                                            }
                                        }
                                    }
                                    covered.push(variant.to_string());
                                    continue;
                                }
                                let saved = std::mem::replace(&mut self.in_pattern, true);
                                let pt = self.expr(p, Some(&st));
                                self.in_pattern = saved;
                                if !assignable(&st, &pt) && !assignable(&pt, &st) {
                                    self.error(p.line, "", format!("match case is {}, but the value is {}", show(&pt), show(&st)), None);
                                }
                                if let ExprKind::Scope(_, variant) = &p.kind {
                                    covered.push(variant.clone());
                                }
                            }
                        }
                    }
                    self.scopes.push(bound);
                    self.block(&arm.body);
                    self.scopes.pop();
                }
                // Enums must be covered completely unless there is a `_` case.
                if !wildcard {
                    if let Some(index) = self.index_for(&st) {
                        let name = st.split_once('@').map(|(n, _)| n).unwrap_or("");
                        // The enums of Roblox are long and grow: no need to list them all.
                        if let Some(e) = index.find(name).filter(|e| e.kind == SymKind::Enum && index.path != std::path::Path::new(roblox::FILE)) {
                            let missing: Vec<String> = e.children.iter().filter(|v| !covered.contains(&v.name)).map(|v| format!("{}::{}", name, v.name)).collect();
                            if !missing.is_empty() {
                                self.error(
                                    s.line,
                                    "match",
                                    format!("match does not cover {}", missing.join(", ")),
                                    Some(format!("add the missing cases, or a default case: _ => ...")),
                                );
                            }
                        }
                    }
                }
            }
            StmtKind::Defer(b) => self.block(b),
            StmtKind::Guard(c, b) => {
                self.condition(c, "guard");
                self.block(b);
                // After `guard (x != null) else { ... }`, x is known not to be null.
                for (name, t) in self.narrowed(c) {
                    self.declare(&name, t);
                }
            }
            StmtKind::ForIn { name, ty, iterable, body, pos } => {
                let mut it = self.expr(iterable, None);
                let from_array = split_type(&it).0 == "array";
                // A def with `array<T> Items()` loops over what Items returns.
                if self.def_sym(&it).is_some() {
                    match self.member_of_quiet(&it, "Items") {
                        Some(m) if m.kind == SymKind::Method && m.arity == Some(0) => {
                            // Canonical in the def's own file: `array<Event>` names its Event.
                            let ctx = self.index_for(&it).unwrap_or(self.index);
                            let ret = m.ty.as_deref().map(|t| canon(t, ctx)).unwrap_or_else(|| UNKNOWN.into());
                            if split_type(&ret).0 == "array" || ret == UNKNOWN {
                                it = ret;
                            } else {
                                self.error(
                                    iterable.line,
                                    "",
                                    format!("cannot loop over {}: its Items() returns {}, not an array", show(&it), show(&ret)),
                                    Some("for-in over a def calls its method array<T> Items()".into()),
                                );
                                it = UNKNOWN.into();
                            }
                        }
                        _ => {
                            self.error(
                                iterable.line,
                                "",
                                format!("cannot loop over {}", show(&it)),
                                Some(format!("give {} a method array<T> Items() that returns the values to loop over", show(&it))),
                            );
                            it = UNKNOWN.into();
                        }
                    }
                }
                let (base, args) = split_type(&it);
                let element = match base.as_str() {
                    "array" => args.first().cloned().unwrap_or_else(|| UNKNOWN.into()),
                    "dictionary" => args.first().cloned().unwrap_or_else(|| UNKNOWN.into()),
                    "string" => "string".into(),
                    "range" => "number".into(),
                    _ => UNKNOWN.into(),
                };
                if it != UNKNOWN && !matches!(base.as_str(), "array" | "dictionary" | "string" | "range") {
                    self.error(iterable.line, "", format!("cannot loop over {}", show(&it)), None);
                }
                let declared = ty.as_ref().map(|t| canon(&t.render(), self.index));
                if let Some(d) = &declared {
                    // `for (Player p in Players.GetPlayers())`: Roblox says Instance.
                    if roblox::type_name(&element).is_none() || !self.is_subclass(d, &element) {
                        self.mismatch(s.line, name, &format!("loop variable '{}'", name), d, &element);
                    }
                }
                if let Some(d) = &declared {
                    Self::settle_float(iterable, d, if from_array { &element } else { UNKNOWN });
                }
                if declared.is_none() {
                    self.record(*pos, &element);
                }
                let mut scope = HashMap::new();
                scope.insert(name.clone(), declared.unwrap_or(element));
                self.scopes.push(scope);
                self.block(body);
                self.scopes.pop();
            }
            StmtKind::Try { body, catches } => {
                self.block(body);
                for c in catches {
                    let mut scope = HashMap::new();
                    if let Some(b) = &c.binding {
                        let ty = match &c.ty {
                            Some(t) => canon(&t.render(), self.index),
                            None => "string".to_string(),
                        };
                        scope.insert(b.clone(), ty);
                    }
                    self.scopes.push(scope);
                    self.block(&c.body);
                    self.scopes.pop();
                }
            }
            StmtKind::Return(value) => {
                let expected = self.return_type.clone();
                match (value, expected.as_deref()) {
                    (Some(e), Some("void")) => {
                        self.expr(e, None);
                        self.error(s.line, "return", "a void function cannot return a value".into(), Some("remove the value, or declare a return type".into()));
                    }
                    (Some(e), Some(t)) => {
                        let actual = self.expr(e, Some(t));
                        self.mismatch(s.line, "return", "return value", t, &actual);
                    }
                    (Some(e), None) => {
                        let t = self.expr(e, None);
                        if let Some(returns) = self.comptime_returns.last_mut() {
                            returns.push(t);
                        }
                    }
                    _ => {}
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }

    // ------------------------------------------------------------ expressions

    fn signature_return(signature: &str) -> String {
        let first = signature.split_whitespace().next().unwrap_or("");
        match first {
            "number" | "float" | "string" | "bool" | "void" | "array<string>" | "array<number>" => first.into(),
            _ => UNKNOWN.into(),
        }
    }

    fn signature_params(signature: &str) -> Vec<String> {
        let Some(inside) = signature.split_once('(').map(|(_, r)| r.trim_end_matches(')')) else { return Vec::new() };
        let mut out = Vec::new();
        let mut depth = 0;
        let mut current = String::new();
        for c in inside.chars() {
            match c {
                '<' => {
                    depth += 1;
                    current.push(c)
                }
                '>' => {
                    depth -= 1;
                    current.push(c)
                }
                ',' if depth == 0 => {
                    out.push(current.trim().to_string());
                    current.clear();
                }
                _ => current.push(c),
            }
        }
        if !current.trim().is_empty() {
            out.push(current.trim().to_string());
        }
        out.iter()
            .map(|p| {
                let ty = p.rsplit_once(' ').map(|(t, _)| t).unwrap_or(p);
                match ty {
                    "number" | "float" | "string" | "bool" => ty.to_string(),
                    _ => UNKNOWN.into(),
                }
            })
            .collect()
    }

    fn check_args(&mut self, line: usize, callee: &str, params: &[String], args: &[Expr]) {
        for (i, arg) in args.iter().enumerate() {
            let expected = params.get(i).cloned().unwrap_or_else(|| UNKNOWN.into());
            let actual = self.expr(arg, Some(&expected));
            self.mismatch(line, callee, &format!("argument {} of {}", i + 1, callee), &expected, &actual);
        }
    }

    /// Calling a value of type `func<params..., result>`: the argument count
    /// and types are checked and the result has the declared type. None for
    /// any other type, including a plain `func`, which is not checked.
    fn call_func_value(&mut self, line: usize, name: &str, ty: &str, args: &[Expr]) -> Option<String> {
        let (base, parts) = split_type(ty);
        if base != "func" || parts.is_empty() {
            return None;
        }
        let (result, params) = parts.split_last().unwrap();
        if params.len() != args.len() {
            self.error(
                line,
                name,
                format!("{} expects {} argument(s), got {}", name, params.len(), args.len()),
                Some(format!("its type is {}", show(ty))),
            );
        }
        self.check_args(line, name, params, args);
        Some(if result == "void" { "void".into() } else { result.clone() })
    }

    fn call_sym(&mut self, e: &Expr, sym: &Sym, ctx: &FileIndex, args: &[Expr]) -> String {
        // `!deprecated` and `!mustuse` (or the doc tag !deprecated).
        if let Some((_, why)) = sym.docs.iter().find(|(n, _)| n == "deprecated") {
            self.warning(e.line, &sym.name, format!("{} is deprecated: {}", sym.name, why), None);
        }
        if self.discarded_call == Some(e as *const Expr as usize) && sym.docs.iter().any(|(n, _)| n == "mustuse") {
            self.warning(
                e.line,
                &sym.name,
                format!("the result of {} is not used", sym.name),
                Some(format!("keep it in a variable (auto result = {}(...)) or use it in an expression", sym.name)),
            );
        }
        let params: Vec<String> = sym.params.iter().map(|p| canon(p, ctx)).collect();
        // `zed.Get()` when Get takes a parameter: the count must match too.
        if let Some(n) = sym.arity.filter(|_| matches!(sym.kind, SymKind::Method | SymKind::Function)) {
            if n != args.len() {
                self.error(
                    e.line,
                    &sym.name,
                    format!("{} expects {} argument(s), got {}", sym.name, n, args.len()),
                    Some(crate::analysis::arity_help(sym)),
                );
            }
        }
        self.check_args(e.line, &sym.name, &params, args);
        sym.ty.as_deref().map(|t| canon(t, ctx)).unwrap_or_else(|| UNKNOWN.into())
    }

    /// A member of a def type, without reporting anything.
    fn member_of_quiet(&self, base_type: &str, member: &str) -> Option<Sym> {
        let t = optional_inner(base_type).unwrap_or_else(|| base_type.to_string());
        let (def, index) = self.shape_sym(&t)?;
        let args = split_type(&t).1;
        crate::analysis::typed_members(def, index, &self.a.linked, &args, &|t, ctx| canon(t, ctx))
            .into_iter()
            .find(|(m, _)| m.name == member)
            .map(|(m, _)| m)
    }

    /// `Shape::Circle` without `(...)` outside a match pattern.
    fn variant_needs_fields(&mut self, enum_type: &str, variant: &str, line: usize) {
        if self.in_pattern {
            return;
        }
        if let Some(v) = self.variant_sym(enum_type, variant) {
            if !v.children.is_empty() {
                let enum_name = enum_type.split_once('@').map(|(n, _)| n.to_string()).unwrap_or_default();
                self.error(
                    line,
                    variant,
                    format!("{}::{} has fields: create it with {}::{}(...)", enum_name, variant, enum_name, variant),
                    Some(v.signature.clone()),
                );
            }
        }
    }

    /// `p.X = 1` where p is a `value def`: its fields never change.
    fn value_field_write(&mut self, base: &Expr, field: &str, line: usize) {
        let bt = match &base.kind {
            ExprKind::This => self.this_type.clone().unwrap_or_default(),
            _ => self.path_type(base).unwrap_or_default(),
        };
        if let Some((d, _)) = self.def_sym(&bt) {
            if roblox::type_name(&bt).is_some() {
                if let Some(m) = self.member_of_quiet(&bt, field).filter(|m| roblox::is_read_only(m) || m.kind == SymKind::Method) {
                    let help = if roblox::is_event(&m) { Some(format!("listen to it: .{}.Connect(...)", field)) } else { Some(m.signature.clone()) };
                    self.error(line, field, format!("{}.{} cannot be changed", show(&bt), field), help);
                }
                return;
            }
            if d.signature.starts_with("value ") {
                let name = d.name.clone();
                self.error(
                    line,
                    field,
                    format!("{} is a value def: field '{}' cannot change", name, field),
                    Some(format!("create a new {} with the new value: {} {{ ... }} (a method can return it)", name, name)),
                );
            }
        }
    }

    /// Inside a method of the def that declares a private member (or of a
    /// def that inherits from it).
    fn can_see_private(&self, member: &Sym, ctx: &FileIndex) -> bool {
        let Some(this) = self.this_type.clone() else { return false };
        let Some(owner) = crate::analysis::member_owner(member) else { return true };
        let owner = canon(&owner, ctx);
        this == owner || self.is_subclass(&this, &owner)
    }

    fn member_of(&mut self, base_type: &str, member: &str, line: usize) -> Option<(Sym, &'a FileIndex)> {
        if optional_inner(base_type).is_some() {
            self.error(
                line,
                member,
                format!("'{}' is read from a value that may be null ({})", member, show(base_type)),
                Some("check it first: if (value != null) { ... } or guard (value != null) else { return }".into()),
            );
            return None;
        }
        let (def, index) = self.shape_sym(base_type)?;
        // Inherited members come from the base def's own file; Box<number>.Value
        // and `def Player:Pair<number, string>` replace type parameters.
        let args = split_type(base_type).1;
        let found = crate::analysis::typed_members(def, index, &self.a.linked, &args, &|t, ctx| canon(t, ctx))
            .into_iter()
            .find(|(m, _)| m.name == member);
        match found {
            Some((m, ctx)) if crate::analysis::is_private(&m) && !self.can_see_private(&m, ctx) => {
                let owner = crate::analysis::member_owner(&m).unwrap_or_else(|| def.name.clone());
                let what = if m.kind == SymKind::Method { "method" } else { "field" };
                self.error(
                    line,
                    member,
                    format!("{} '{}' is private in {}", what, member, owner),
                    Some(format!("only methods of {} (and of defs that inherit from it) can use it; mark it !public, or add a public method that does what you need", owner)),
                );
                None
            }
            Some(found) => Some(found),
            None => {
                let api = roblox::type_name(base_type).is_some();
                let all = if api { crate::analysis::all_members(def, index, &self.a.linked) } else { def.children.iter().collect() };
                let help = crate::diag::closest(member, all.iter().map(|c| c.name.as_str()).filter(|n| !n.starts_with("__"))).map(|c| format!("did you mean '{}'?", c));
                let help = help.or_else(|| Some("for a child object, use FindFirstChild or WaitForChild".to_string()).filter(|_| api && self.is_instance(base_type)));
                let name = def.name.strip_prefix("static ").unwrap_or(&def.name);
                self.error(line, member, format!("{} has no member '{}'", name, member), help);
                None
            }
        }
    }

    /// `Type { Field = value }`: checks each value against its field (own or
    /// inherited, with type arguments applied) and returns `ty`.
    fn construct(&mut self, ty: &str, fields: &[(String, Expr)], line: usize) -> String {
        if self.is_interface(ty) {
            let name = show(ty);
            self.error(
                line,
                &name,
                format!("'{}' is an interface: it cannot be created", name),
                Some(format!("create a def that has its members, and use it where {} is expected", name)),
            );
            for (_, v) in fields {
                self.expr(v, None);
            }
            return ty.to_string();
        }
        let def = self.def_sym(ty);
        let args = split_type(ty).1;
        let members = def
            .map(|(d, ctx)| crate::analysis::typed_members(d, ctx, &self.a.linked, &args, &|t, c| canon(t, c)))
            .unwrap_or_default();
        for (name, value) in fields {
            let field = members.iter().find(|(c, _)| &c.name == name && c.kind == SymKind::Field).map(|(f, ctx)| (f.clone(), *ctx));
            if let Some((f, ctx)) = &field {
                if crate::analysis::is_private(f) && !self.can_see_private(f, ctx) {
                    let owner = crate::analysis::member_owner(f).unwrap_or_default();
                    self.error(
                        line,
                        name,
                        format!("field '{}' is private in {}", name, owner),
                        Some(format!("leave it out (it starts with its default) and set it from a method of {}", owner)),
                    );
                }
            }
            // `Children = { ... }` and `Activated = func() { ... }` of an instance.
            if self.is_instance(ty) && (name == "Children" && field.is_none() || field.as_ref().is_some_and(|(f, _)| roblox::is_event(f)) && !matches!(value.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Bool(_))) {
                self.expr(value, None);
                continue;
            }
            if let Some((f, _)) = field.as_ref().filter(|(f, _)| roblox::is_read_only(f)) {
                let help = if roblox::is_event(f) { format!("listen to it after creating the object: .{}.Connect(...)", name) } else { f.signature.clone() };
                self.error(line, name, format!("{}.{} cannot be changed", show(ty), name), Some(help));
                self.expr(value, None);
                continue;
            }
            // The other checker already says it for a class of Roblox.
            if field.is_none() && !(roblox::type_name(ty).is_some() && self.is_instance(ty)) {
                if let Some((d, _)) = def {
                    let help = crate::diag::closest(name, members.iter().filter(|(m, _)| m.kind == SymKind::Field).map(|(m, _)| m.name.as_str()))
                        .map(|c| format!("did you mean '{}'?", c));
                    self.error(line, name, format!("def {} has no field '{}'", d.name, name), help);
                }
            }
            let target = field.and_then(|(f, ctx)| f.ty.as_deref().map(|t| canon(t, ctx))).unwrap_or_else(|| UNKNOWN.into());
            let actual = self.typed_value(value, Some(&target));
            self.mismatch(value.line, name, &format!("field '{}'", name), &target, &actual);
        }
        ty.to_string()
    }

    /// The fields a `{ }` literal sets when it creates a def: `{}` sets none,
    /// `{ Name = "Ada" }` sets Name. None for other literals.
    pub fn literal_fields(e: &Expr) -> Option<Vec<(String, Expr)>> {
        match &e.kind {
            ExprKind::Empty(_) => Some(Vec::new()),
            ExprKind::DictLit(entries) => entries
                .iter()
                .map(|(k, v)| match k {
                    DictKey::Name(n) => Some((n.clone(), v.clone())),
                    DictKey::Expr(_) => None,
                })
                .collect(),
            _ => None,
        }
    }

    /// Marks as dictionaries the `{}` written where `expected` puts one:
    /// `e` itself, a branch of a ternary, an element or a value of a literal.
    /// Also marks the elements that become floats: `{ 1, 3 }` in an `array<float>`.
    /// True when there was a `{}` to look at.
    fn settle(e: &Expr, expected: &str) -> bool {
        let inner = optional_inner(expected);
        let expected = inner.as_deref().unwrap_or(expected);
        match &e.kind {
            ExprKind::Empty(literal) => {
                if split_type(expected).0 == "dictionary" {
                    literal.settle(EmptyKind::Dictionary);
                }
                true
            }
            ExprKind::Ternary(_, a, b) => Self::settle(a, expected) | Self::settle(b, expected),
            ExprKind::ArrayLit(items) => match split_type(expected) {
                (b, args) if b == "array" && args.len() == 1 => items.iter().fold(false, |found, i| {
                    Self::settle_float(i, &args[0], UNKNOWN);
                    Self::settle(i, &args[0]) | found
                }),
                _ => false,
            },
            ExprKind::DictLit(entries) => match split_type(expected) {
                (b, args) if b == "dictionary" && args.len() == 2 => entries.iter().fold(false, |found, (_, v)| {
                    Self::settle_float(v, &args[1], UNKNOWN);
                    Self::settle(v, &args[1]) | found
                }),
                _ => false,
            },
            _ => false,
        }
    }

    /// A value of type `actual` goes where `expected` is: a whole number
    /// becomes a float there when that is a float type (or an optional one).
    /// Nothing to convert when the value is a float already.
    fn settle_float(e: &Expr, expected: &str, actual: &str) {
        let float_place = |t: &str| is_float(optional_inner(t).as_deref().unwrap_or(t));
        if float_place(expected) {
            // A call or a member may give a whole number under a float type
            // (native functions, fields of a generic def).
            let sure = float_place(actual) && !matches!(e.kind, ExprKind::Call(..) | ExprKind::Member(..));
            e.settle_float(!sure);
        }
    }

    /// What a built-in expects for argument `i`, from the type of its first.
    fn builtin_expects(name: &str, i: usize, first: &str) -> Option<String> {
        match (name, i) {
            ("push", 1..) | ("insert", 2) => {
                let (base, args) = split_type(first);
                args.into_iter().next().filter(|_| base == "array")
            }
            ("assertEqual", 1) => Some(first.to_string()),
            _ => None,
        }
    }

    /// A value stored where `expected` is declared: a variable, a field
    /// default or a field set at creation. There a `{ }` literal creates the
    /// declared def (`Box<number> b = {}`, `Player p = { Name = "Ada" }`).
    fn typed_value(&mut self, e: &Expr, expected: Option<&str>) -> String {
        if let (Some(t), Some(fields)) = (expected, Self::literal_fields(e)) {
            if self.def_sym(optional_inner(t).as_deref().unwrap_or(t)).is_some() {
                let t = optional_inner(t).unwrap_or_else(|| t.to_string());
                return self.construct(&t, &fields, e.line);
            }
        }
        self.expr(e, expected)
    }

    fn expr(&mut self, e: &Expr, expected: Option<&str>) -> String {
        match &e.kind {
            ExprKind::Int(_) => "number".into(),
            ExprKind::Float(_) => "float".into(),
            ExprKind::Str(_) => "string".into(),
            ExprKind::Bool(_) => "bool".into(),
            ExprKind::Null => "null".into(),
            ExprKind::Ident(n) => self
                .local(n)
                .or_else(|| self.globals.get(n).cloned())
                .or_else(|| self.index.find(n).filter(|s| s.kind == SymKind::Function).map(|s| func_type(s, self.index)))
                .or_else(|| self.roblox_value(n))
                .unwrap_or_else(|| UNKNOWN.into()),
            ExprKind::This => self.this_type.clone().unwrap_or_else(|| UNKNOWN.into()),
            ExprKind::Member(base, name) => {
                if let Some(linked) = self.linked_alias(base) {
                    return match linked.find(name) {
                        Some(s) if s.kind == SymKind::Variable => s.ty.as_deref().map(|t| canon(t, linked)).unwrap_or_else(|| UNKNOWN.into()),
                        Some(s) if s.kind == SymKind::Function => func_type(s, linked),
                        Some(s) if s.kind == SymKind::Def => crate::flare::value_type(linked, name).unwrap_or_else(|| UNKNOWN.into()),
                        _ => UNKNOWN.into(),
                    };
                }
                if let Some(module) = self.native_alias(base) {
                    return crate::stdlib::members(module)
                        .find(|(_, n, ..)| n == name)
                        .map(|(_, _, sig, _)| Self::signature_return(sig))
                        .unwrap_or_else(|| UNKNOWN.into());
                }
                // `if (box.Item != null) { box.Item + 1 }`: the path was narrowed.
                if let Some(t) = Self::path_key(e).filter(|k| k.contains('.')).and_then(|k| self.local(&k)) {
                    self.expr(base, None);
                    return t;
                }
                let bt = self.expr(base, None);
                match self.member_of(&bt, name, e.line) {
                    Some((m, ctx)) if m.kind == SymKind::Field => m.ty.as_deref().map(|t| canon(t, ctx)).unwrap_or_else(|| UNKNOWN.into()),
                    // `auto f = zed.Get`: methods are not values.
                    Some((m, _)) if m.kind == SymKind::Method => {
                        let call = if m.arity == Some(0) { "()" } else { "(...)" };
                        self.error(e.line, name, format!("method '{}' must be called", name), Some(format!("add the parentheses: .{}{}", name, call)));
                        UNKNOWN.into()
                    }
                    _ => UNKNOWN.into(),
                }
            }

            ExprKind::Scope(base, member) => match &base.kind {
                // `zed::Get()` on a local variable: members are reached with `.`.
                ExprKind::Ident(n) if self.local(n).is_some() => {
                    let t = self.local(n).unwrap_or_default();
                    let help = self.member_of_quiet(&t, member).map(|m| {
                        let call = match (m.kind, m.arity) {
                            (SymKind::Method, Some(0)) => "()",
                            (SymKind::Method, _) => "(...)",
                            _ => "",
                        };
                        format!("'::' is only for enum members; use '.': {}.{}{}", n, member, call)
                    });
                    self.error(e.line, n, format!("'::' needs an enum class, but '{}' is not one", n), help);
                    UNKNOWN.into()
                }
                ExprKind::Ident(n) => {
                    let t = canon(n, self.index);
                    self.variant_needs_fields(&t, member, e.line);
                    t
                }
                ExprKind::Member(inner, n) => match &inner.kind {
                    ExprKind::Ident(alias) => {
                        let t = canon(&format!("{}.{}", alias, n), self.index);
                        self.variant_needs_fields(&t, member, e.line);
                        t
                    }
                    _ => UNKNOWN.into(),
                },
                _ => UNKNOWN.into(),
            },
            
            ExprKind::Index(base, key) => {
                let bt = self.expr(base, None);
                let kt = self.expr(key, None);
                let (b, args) = split_type(&bt);
                match b.as_str() {
                    "string" => "string".into(),
                    "array" if kt == "range" => bt.clone(),
                    "array" => {
                        if kt != UNKNOWN && !is_int(&kt) {
                            self.error(e.line, "", format!("array index must be a number, got {}", show(&kt)), None);
                        }
                        args.first().cloned().unwrap_or_else(|| UNKNOWN.into())
                    }
                    "dictionary" => {
                        if let Some(k) = args.first() {
                            self.mismatch(e.line, "", "dictionary key", k, &kt);
                        }
                        args.get(1).cloned().unwrap_or_else(|| UNKNOWN.into())
                    }
                    _ if is_numeric(&b) || b == "bool" || self.def_sym(&bt).is_some() => {
                        self.error(e.line, "", format!("cannot index {}: only text, arrays and dictionaries have '[ ]'", show(&bt)), None);
                        UNKNOWN.into()
                    }
                    _ => UNKNOWN.into(),
                }
            }
            ExprKind::Call(callee, args) => self.call(e, callee, args, expected),
            ExprKind::Unary(op, inner) => {
                let t = self.expr(inner, None);
                match op.as_str() {
                    "not" => {
                        if !usable_as_condition(&t) {
                            self.error(e.line, "", format!("'not' needs a bool (or an optional), got {}", show(&t)), condition_help(&t));
                        }
                        "bool".into()
                    }
                    "-" if self.def_sym(&t).is_some() => match self.member_of_quiet(&t, "__neg") {
                        Some(m) => {
                            let ctx = self.def_sym(&t).map(|(_, i)| i).unwrap_or(self.index);
                            m.ty.as_deref().map(|ty| canon(ty, ctx)).unwrap_or_else(|| UNKNOWN.into())
                        }
                        None => {
                            self.error(e.line, "", format!("{} has no operator - (negation)", show(&t)), Some(format!("declare it in the def: {} operator -() {{ ... }}", show(&t))));
                            UNKNOWN.into()
                        }
                    },
                    "-" | "+" => {
                        if t != UNKNOWN && !is_numeric(&t) {
                            self.error(e.line, "", format!("'{}' needs a number, got {}", op, show(&t)), None);
                        }
                        t
                    }
                    _ => "number".into(),
                }
            }
            ExprKind::Postfix(op, inner) => {
                if let ExprKind::Member(base, field) = &inner.kind {
                    self.value_field_write(base, field, e.line);
                }
                if let ExprKind::Ident(n) = &inner.kind {
                    if self.is_const(n) {
                        self.error(e.line, n, format!("'{}' is a const and cannot change", n), Some(format!("'{}' changes the value; declare it without 'const' if it must change", op)));
                    }
                }
                self.expr(inner, None)
            }
            ExprKind::Binary(op, l, r) => {
                let lt = self.expr(l, None);
                // `x != null and x.Name`, `x == null or x.Name`: the right side
                // only runs when x is not null.
                let proven = match op.as_str() {
                    "and" => self.narrowed(l),
                    "or" => self.narrowed_when_false(l),
                    _ => Vec::new(),
                };
                let pushed = !proven.is_empty();
                if pushed {
                    self.scopes.push(proven.into_iter().collect());
                }
                let rt = self.expr(r, None);
                if pushed {
                    self.scopes.pop();
                }
                if (op == "/" || op == "%") && matches!(r.kind, ExprKind::Int(0)) {
                    self.error(e.line, op, "division by zero".into(), None);
                }
                if op == ".." {
                    for t in [&lt, &rt] {
                        if t != UNKNOWN && !is_int(t) {
                            self.error(e.line, op, format!("'..' needs two whole numbers, got {}", show(t)), None);
                        }
                    }
                }
                self.binary(e, op, &lt, &rt)
            }
            ExprKind::Assign(op, target, value) => {
                match &target.kind {
                    ExprKind::Ident(n) => {
                        if self.is_const(n) {
                            self.error(e.line, n, format!("'{}' is a const and cannot change", n), Some("declare it without 'const' if it must change".into()));
                        }
                        if self.local(n).is_none() && !self.globals.contains_key(n) {
                            if let Some(s) = self.index.find(n).filter(|s| matches!(s.kind, SymKind::Function | SymKind::Def | SymKind::Enum | SymKind::Module)) {
                                let what = match s.kind {
                                    SymKind::Function => "a function",
                                    SymKind::Def => "a def",
                                    SymKind::Enum => "an enum class",
                                    _ => "a module",
                                };
                                self.error(e.line, n, format!("cannot assign to '{}': it is {}", n, what), None);
                            }
                        }
                    }
                    ExprKind::Member(base, field) => self.value_field_write(base, field, e.line),
                    ExprKind::Index(base, _) => {
                        let bt = self.expr(base, None);
                        if bt == "string" {
                            self.error(
                                e.line,
                                "",
                                "text cannot be changed in place: strings are immutable".into(),
                                Some("build a new string, for example: text = \"z\" .: text[1 .. len(text)]".into()),
                            );
                        }
                    }
                    _ => self.error(e.line, op, format!("the left side of '{}' cannot be assigned to", op), Some("assign to a variable, a field or an element".into())),
                }
                let tt = self.expr(target, None);
                if op == "=" {
                    let vt = self.expr(value, Some(&tt));
                    let anchor = match &target.kind {
                        ExprKind::Ident(n) | ExprKind::Member(_, n) => n.clone(),
                        _ => String::new(),
                    };
                    // `while (item != null) { item = item.Next }`: the check
                    // holds until the variable gets another value.
                    if let ExprKind::Ident(n) = &target.kind {
                        let wide = self.unproven(n).filter(|d| optional_inner(d).is_some_and(|inner| inner == tt));
                        if let Some(wide) = wide {
                            self.mismatch(e.line, &anchor, "assignment", &wide, &vt);
                            if vt != tt {
                                self.declare(n, wide.clone());
                            }
                            return wide;
                        }
                    }
                    self.mismatch(e.line, &anchor, "assignment", &tt, &vt);
                    Self::settle_float(value, &tt, &vt);
                    tt
                } else {
                    let vt = self.expr(value, None);
                    self.binary(e, &op[..op.len() - 1], &tt, &vt);
                    tt
                }
            }
            ExprKind::Ternary(c, a, b) => {
                self.condition(c, "'?'");
                // `who ? who.Name : "none"`: each branch knows what the condition proved.
                let when_true = self.narrowed(c);
                self.scopes.push(when_true.into_iter().collect());
                let at = self.expr(a, expected);
                self.scopes.pop();
                let when_false = self.narrowed_when_false(c);
                self.scopes.push(when_false.into_iter().collect());
                let bt = self.expr(b, expected);
                self.scopes.pop();
                if at == bt {
                    at
                } else {
                    UNKNOWN.into()
                }
            }
            ExprKind::New(type_path, fields) => {
                let written = match &type_path.kind {
                    ExprKind::Ident(n) => n.clone(),
                    ExprKind::Member(inner, n) => match &inner.kind {
                        ExprKind::Ident(alias) => format!("{}.{}", alias, n),
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                let ty = canon(&written, self.index);
                // `Box<Hero> b = Box<Hero> { Value = {} }`: the parser keeps only
                // `Box`, so the arguments come from the declared type.
                let declared = expected.map(|t| optional_inner(t).unwrap_or_else(|| t.to_string()));
                let ty = declared.filter(|t| split_type(&ty).1.is_empty() && split_type(t).0 == ty).unwrap_or(ty);
                self.construct(&ty, fields, e.line)
            }
            ExprKind::Empty(_) => {
                let Some(t) = expected else { return "array<?>".into() };
                Self::settle(e, t);
                let inner = optional_inner(t);
                let t = inner.as_deref().unwrap_or(t);
                match split_type(t) {
                    (b, _) if b == "dictionary" => t.to_string(),
                    (b, args) if b == "array" && !args.is_empty() => format!("array<{}>", args[0]),
                    _ => "array<?>".into(),
                }
            }
            ExprKind::ArrayLit(items) => {
                if let Some(t) = expected {
                    Self::settle(e, t);
                }
                let element = expected
                    .map(split_type)
                    .filter(|(b, _)| b == "array")
                    .and_then(|(_, a)| a.first().cloned());
                let mut first: Option<String> = None;
                for item in items {
                    let t = self.expr(item, element.as_deref());
                    if let Some(el) = &element {
                        self.mismatch(item.line, "", "array element", el, &t);
                        Self::settle_float(item, el, &t);
                    }
                    if first.is_none() {
                        first = Some(t);
                    }
                }
                match (element, first) {
                    (Some(el), _) => format!("array<{}>", el),
                    (None, Some(f)) if items.len() == 1 || f != UNKNOWN => format!("array<{}>", f),
                    _ => "array<?>".into(),
                }
            }
            ExprKind::DictLit(entries) => {
                if let Some(t) = expected {
                    Self::settle(e, t);
                }
                for (k, v) in entries {
                    if let DictKey::Expr(k) = k {
                        self.expr(k, None);
                    }
                    self.expr(v, None);
                }
                expected.filter(|t| t.starts_with("dictionary")).map(String::from).unwrap_or_else(|| "dictionary<?,?>".into())
            }
            ExprKind::TypedCollection(ty, items) => {
                let t = canon(&ty.render(), self.index);
                let element = split_type(&t).1.first().cloned();
                // `array<T>({ ... })`: one literal is the whole collection.
                let whole = match items.as_slice() {
                    [item] if matches!(item.kind, ExprKind::Empty(_) | ExprKind::ArrayLit(_) | ExprKind::DictLit(_)) => {
                        Self::settle(item, &t);
                        true
                    }
                    _ => false,
                };
                for item in items {
                    let it = self.expr(item, element.as_deref().filter(|_| !whole));
                    if !whole {
                        if let Some(el) = &element {
                            if split_type(&t).0 == "array" {
                                Self::settle_float(item, el, &it);
                                self.mismatch(item.line, "", "array element", el, &it);
                            }
                        }
                    }
                }
                t
            }
            ExprKind::Lambda(decl) => {
                let saved = self.return_type.replace(canon(&decl.ret.render(), self.index));
                let mut scope = HashMap::new();
                for (name, ty) in decl.params.iter().zip(&decl.param_types) {
                    scope.insert(name.clone(), canon(&ty.render(), self.index));
                }
                self.scopes.push(scope);
                self.block(&decl.body);
                self.scopes.pop();
                self.return_type = saved;
                let mut parts: Vec<String> = decl.param_types.iter().map(|t| canon(&t.render(), self.index)).collect();
                parts.push(canon(&decl.ret.render(), self.index));
                format!("func<{}>", parts.join(","))
            }
            ExprKind::Comptime(decl) => {
                // Its type is what its returns give, when they all agree.
                let saved = self.return_type.take();
                self.comptime_returns.push(Vec::new());
                self.scopes.push(HashMap::new());
                self.block(&decl.body);
                self.scopes.pop();
                let returns = self.comptime_returns.pop().unwrap_or_default();
                self.return_type = saved;
                match returns.first() {
                    Some(t) if returns.iter().all(|r| r == t) => t.clone(),
                    _ => UNKNOWN.into(),
                }
            }
            ExprKind::Typed(ty, inner) => {
                let t = canon(&ty.render(), self.index);
                Self::settle(inner, &t);
                self.expr(inner, None);
                t
            }
            ExprKind::Is(inner, types, negate) => {
                let value = self.expr(inner, None);
                let verdicts: Vec<u8> = types.iter().map(|t| self.is_verdict(&value, &canon(&t.render(), self.index))).collect();
                let word = if *negate { "isnt" } else { "is" };
                if verdicts.iter().all(|v| *v == NEVER) {
                    self.error(
                        e.line,
                        word,
                        format!("this type test is always {}: the value is a {}", if *negate { "true" } else { "false" }, show(&value)),
                        Some("the value can never have that type; remove the test or check another value".into()),
                    );
                } else if verdicts.iter().any(|v| *v == ALWAYS) {
                    self.warning(
                        e.line,
                        word,
                        format!("this type test is always {}: the value is already a {}", if *negate { "false" } else { "true" }, show(&value)),
                        None,
                    );
                }
                "bool".into()
            }
        }
    }

    fn binary(&mut self, e: &Expr, op: &str, lt: &str, rt: &str) -> String {
        let known = lt != UNKNOWN && rt != UNKNOWN;
        if let Some(t) = self.roblox_operator(e.line, op, lt, rt) {
            return t;
        }
        // `a + b` on a def: its `operator +` decides (`>` and `<=` use the
        // right side's `operator <`).
        if let Some((method, swap, _)) = crate::parse::operator_call(op) {
            let (receiver, argument) = if swap { (rt, lt) } else { (lt, rt) };
            if self.def_sym(receiver).is_some() && !(matches!(op, "==" | "!=") && (argument == "null" || argument == UNKNOWN)) {
                let ctx = self.def_sym(receiver).map(|(_, i)| i).unwrap_or(self.index);
                match self.member_of_quiet(receiver, method) {
                    Some(m) => {
                        if let Some(param) = m.params.first() {
                            let param = canon(param, ctx);
                            if !assignable(&param, argument) && !self.is_subclass(argument, &param) {
                                self.error(e.line, op, format!("operator {} of {} takes {}, got {}", op, show(receiver), show(&param), show(argument)), None);
                            }
                        }
                        return if matches!(op, "==" | "!=" | "<" | ">" | "<=" | ">=") {
                            "bool".into()
                        } else {
                            m.ty.as_deref().map(|t| canon(t, ctx)).unwrap_or_else(|| UNKNOWN.into())
                        };
                    }
                    None if !matches!(op, "==" | "!=") => {
                        let symbol = if matches!(op, ">" | "<=" | ">=") { "<" } else { op };
                        self.error(
                            e.line,
                            op,
                            format!("{} has no operator {}", show(receiver), op),
                            Some(format!("declare it in the def: {} operator {}({} other) {{ ... }}", if symbol == "<" { "bool".to_string() } else { show(receiver) }, symbol, show(receiver))),
                        );
                        return UNKNOWN.into();
                    }
                    None => {}
                }
            }
        }
        match op {
            ".:" => "string".into(),
            "==" | "!=" => {
                // `name == 3`: values of unrelated types are never equal.
                let plain = |t: &str| t != UNKNOWN && t != "null" && optional_inner(t).is_none() && t != "func";
                if plain(lt) && plain(rt) && !assignable(lt, rt) && !assignable(rt, lt) && !self.is_subclass(lt, rt) && !self.is_subclass(rt, lt) {
                    let outcome = if op == "==" { "false" } else { "true" };
                    self.error(
                        e.line,
                        op,
                        format!("comparing {} with {} is always {}", show(lt), show(rt), outcome),
                        Some("compare values of the same type; convert one side first (Text.toNumber(...) or .: \"\")".into()),
                    );
                }
                "bool".into()
            }
            "and" | "or" => {
                for t in [lt, rt] {
                    if !usable_as_condition(t) {
                        self.error(e.line, op, format!("'{}' needs bool values (or optionals), got {}", op, show(t)), condition_help(t));
                    }
                }
                "bool".into()
            }
            "<" | "<=" | ">" | ">=" => {
                let ok = (is_numeric(lt) && is_numeric(rt)) || (lt == "string" && rt == "string");
                if known && !ok {
                    self.error(e.line, op, format!("cannot compare {} with {}", show(lt), show(rt)), None);
                }
                "bool".into()
            }
            ".." => "range".into(),
            "+" | "-" | "*" | "/" | "%" => {
                if known && (lt == "string" || rt == "string") && op == "+" {
                    self.error(e.line, op, "'+' does not join text, use '.:'".into(), Some("join text with '.:', for example: \"total: \" .: score".into()));
                    return "string".into();
                }
                if known && !(is_numeric(lt) && is_numeric(rt)) {
                    self.error(e.line, op, format!("'{}' needs numbers, got {} and {}", op, show(lt), show(rt)), None);
                    return UNKNOWN.into();
                }
                if is_float(lt) || is_float(rt) {
                    "float".into()
                } else if is_int(lt) && is_int(rt) {
                    "number".into()
                } else {
                    UNKNOWN.into()
                }
            }
            "&" | "|" | "^" | "shl" | "shr" => {
                if known && !(is_int(lt) && is_int(rt)) {
                    self.error(e.line, op, format!("'{}' needs whole numbers, got {} and {}", op, show(lt), show(rt)), None);
                }
                "number".into()
            }
            _ => UNKNOWN.into(),
        }
    }

    /// Built-in functions: how many arguments, and what the first must be.
    fn check_builtin(&mut self, line: usize, name: &str, types: &[String]) {
        let (min, max, signature) = match name {
            "post" | "warn" => (1, 1, "post(value)"),
            "report" => (1, 1, "report(message) or report(ErrorDef { ... })"),
            "len" => (1, 1, "len(text or collection)"),
            "push" => (2, usize::MAX, "push(array, value, ...)"),
            "pop" => (1, 1, "pop(array)"),
            "insert" => (3, 3, "insert(array, index, value)"),
            "remove" => (2, 2, "remove(array, index) or remove(dictionary, key)"),
            "find" => (2, 2, "find(collection, value)"),
            "sort" => (1, 2, "sort(array) or sort(array, func(T a, T b) -> bool { ... })"),
            "args" => (0, 0, "args()"),
            "freeze" | "unfreeze" | "isfreeze" => (1, 1, "freeze(table)"),
            "assert" => (2, 2, "assert(condition, message)"),
            "assertEqual" => (2, 2, "assertEqual(actual, expected)"),
            _ => return,
        };
        if types.len() < min || types.len() > max {
            let expected = match max {
                _ if min == max => min.to_string(),
                usize::MAX => format!("at least {}", min),
                _ => format!("{} or {}", min, max),
            };
            self.error(line, name, format!("{} expects {} argument(s), got {}", name, expected, types.len()), Some(format!("call it as {}", signature)));
            return;
        }
        let Some(first) = types.first().filter(|t| t.as_str() != UNKNOWN) else { return };
        let base = split_type(first).0;
        let ok = match name {
            "report" => base == "string" || self.def_sym(first).is_some(),
            "len" | "find" => matches!(base.as_str(), "string" | "array" | "dictionary"),
            "push" | "pop" | "insert" | "sort" => base == "array",
            "remove" => matches!(base.as_str(), "array" | "dictionary"),
            "freeze" | "unfreeze" | "isfreeze" => matches!(base.as_str(), "array" | "dictionary") || first.contains('@'),
            _ => true,
        };
        if !ok {
            let needs = match name {
                "report" => "text or an object of a def",
                "len" | "find" => "text, an array or a dictionary",
                "remove" => "an array or a dictionary",
                "freeze" | "unfreeze" | "isfreeze" => "an array, a dictionary or an object",
                _ => "an array",
            };
            self.error(line, name, format!("{}() needs {}, got {}", name, needs, show(first)), Some(format!("call it as {}", signature)));
            return;
        }
        if name == "assert" {
            if first != "bool" {
                self.error(line, name, format!("assert() needs a bool condition, got {}", show(first)), Some("compare explicitly: assert(count > 0, \"...\")".into()));
            }
            if let Some(m) = types.get(1).filter(|t| t.as_str() != UNKNOWN && t.as_str() != "string") {
                self.error(line, name, format!("assert() needs a text message, got {}", show(m)), None);
            }
        }
        if name == "assertEqual" {
            if let Some(second) = types.get(1).filter(|t| t.as_str() != UNKNOWN) {
                if !assignable(first, second) && !assignable(second, first) {
                    self.error(line, name, format!("assertEqual compares {} with {}: they can never be equal", show(first), show(second)), None);
                }
            }
        }
        if name == "sort" {
            if let Some(el) = split_type(first).1.first().filter(|el| el.as_str() != UNKNOWN) {
                if let Some(before) = types.get(1).filter(|t| t.as_str() != UNKNOWN) {
                    let (base, parts) = split_type(before);
                    let fits = base == "func"
                        && parts.len() == 3
                        && parts[..2].iter().all(|p| assignable(p, el) || self.is_subclass(el, p))
                        && assignable("bool", &parts[2]);
                    if !fits {
                        let wanted = format!("func<{0},{0},bool>", el);
                        self.error(line, name, format!("argument 2 of sort: expected {}, got {}", show(&wanted), show(before)), Some("return true when the first value goes before the second".into()));
                    }
                } else if types.len() == 1 && !is_numeric(el) && el != "string" {
                    let help = format!("say which one goes first: sort(items, func({0} a, {0} b) -> bool {{ return ... }})", show(el));
                    self.error(line, name, format!("sort() needs an array of numbers or of text, got {}", show(first)), Some(help));
                }
            }
        }
    }

    /// `const number LIMIT = 3` at the top level of this file.
    fn is_const(&self, name: &str) -> bool {
        // The nearest declaration wins: a local `const`, or a plain local
        // that hides a global const.
        if let Some(scope) = self.scopes.iter().rev().find(|s| s.contains_key(name)) {
            return scope.contains_key(&format!("\0const:{}", name));
        }
        let Some(s) = self.index.find(name).filter(|s| s.kind == SymKind::Variable) else { return false };
        let toks = &self.a.tokens;
        let Some(i) = toks.iter().position(|t| t.line == s.pos.line && t.column == s.pos.col) else { return false };
        toks[..i].iter().rev().take_while(|t| t.line == s.pos.line).any(|t| t.kind == Tk::Ident && t.text == "const")
    }

    fn call(&mut self, e: &Expr, callee: &Expr, args: &[Expr], expected: Option<&str>) -> String {
        if let ExprKind::Scope(base, variant) = &callee.kind {
            let is_local = matches!(&base.kind, ExprKind::Ident(n) if self.local(n).is_some());
            if !is_local {
                if let Some(t) = self.variant_call(e, base, variant, args) {
                    return t;
                }
            }
        }
        match &callee.kind {
            ExprKind::Ident(n) if self.local(n).is_none() => {
                if let Some(s) = self.index.find(n).filter(|s| s.kind == SymKind::Function) {
                    let s = s.clone();
                    let ctx = self.index;
                    return self.call_sym(e, &s, ctx, args);
                }
                // `wait(1)` in a Cluaupp project.
                if !self.globals.contains_key(n) {
                    if let Some(s) = self.index.roblox_value(n).filter(|s| s.kind == SymKind::Function).cloned() {
                        let ctx = self.index;
                        return self.call_sym(e, &s, ctx, args);
                    }
                }
                // `score(3)` where score is a global number.
                if let Some(t) = self.globals.get(n).cloned() {
                    if let Some(r) = self.call_func_value(e.line, n, &t, args) {
                        return r;
                    }
                    let base = split_type(&t).0;
                    if is_numeric(&base) || matches!(base.as_str(), "string" | "bool" | "array" | "dictionary") || self.def_sym(&t).is_some() {
                        self.error(e.line, n, format!("'{}' has type {}: it is not a function", n, show(&t)), None);
                        for a in args {
                            self.expr(a, None);
                        }
                        return UNKNOWN.into();
                    }
                }
                let mut arg_types: Vec<String> = Vec::with_capacity(args.len());
                for (i, a) in args.iter().enumerate() {
                    // `push(many, {})`: a `{}` takes the type the array holds.
                    let holds = arg_types.first().and_then(|first| Self::builtin_expects(n, i, first));
                    let wanted = holds.as_deref().filter(|t| Self::settle(a, t));
                    let given = self.expr(a, wanted);
                    if let Some(t) = &holds {
                        Self::settle_float(a, t, &given);
                    }
                    arg_types.push(given);
                }
                // `Vector3(1, 2, 3)`
                if self.index.find(n).is_none() {
                    if let Some((_, def)) = self.index.visible(n) {
                        return if roblox::has_constructor(def) { roblox::link_type(n) } else { UNKNOWN.into() };
                    }
                }
                self.check_builtin(e.line, n, &arg_types);
                match n.as_str() {
                    "len" => "number".into(),
                    // find(dictionary, key) tells whether the key exists.
                    "find" if arg_types.first().map(|t| t.starts_with("dictionary")).unwrap_or(false) => "bool".into(),
                    "find" if arg_types.first().map(|t| t == UNKNOWN).unwrap_or(true) => UNKNOWN.into(),
                    "find" => "number".into(),
                    "args" => "array<string>".into(),
                    "pop" | "remove" => split_type(arg_types.first().map(String::as_str).unwrap_or(UNKNOWN)).1.first().cloned().unwrap_or_else(|| UNKNOWN.into()),
                    "push" => {
                        if let Some(el) = split_type(arg_types.first().map(String::as_str).unwrap_or(UNKNOWN)).1.first() {
                            if split_type(&arg_types[0]).0 == "array" {
                                for t in &arg_types[1..] {
                                    self.mismatch(e.line, "push", "pushed value", el, t);
                                }
                            }
                        }
                        "void".into()
                    }
                    "post" | "warn" | "report" | "insert" | "sort" | "assert" | "assertEqual" => "void".into(),
                    // freeze(t) gives t back, with its type.
                    "freeze" | "unfreeze" => arg_types.first().cloned().unwrap_or_else(|| UNKNOWN.into()),
                    "isfreeze" => "bool".into(),
                    _ => UNKNOWN.into(),
                }
            }
            ExprKind::Member(base, name) => {
                if let Some(linked) = self.linked_alias(base) {
                    if let Some(s) = linked.find(name).filter(|s| s.kind == SymKind::Function) {
                        let s = s.clone();
                        return self.call_sym(e, &s, linked, args);
                    }
                    // A variable of the other file that holds a function.
                    if let Some(t) = linked.find(name).filter(|s| s.kind == SymKind::Variable).and_then(|s| s.ty.as_deref()) {
                        let (base, params) = split_type(&canon(t, linked));
                        if base == "func" {
                            for (a, p) in args.iter().zip(params.split_last().map(|(_, p)| p).unwrap_or_default()) {
                                Self::settle(a, p);
                            }
                        }
                    }
                    for a in args {
                        self.expr(a, None);
                    }
                    return UNKNOWN.into();
                }
                if let Some(module) = self.native_alias(base) {
                    if let Some((_, _, sig, _)) = crate::stdlib::members(module).find(|(_, n, ..)| n == name) {
                        let params = Self::signature_params(sig);
                        self.check_args(e.line, name, &params, args);
                        return Self::signature_return(sig);
                    }
                    return UNKNOWN.into();
                }
                let bt = self.expr(base, None);
                match self.member_of(&bt, name, e.line) {
                    Some((mut m, ctx)) if m.kind == SymKind::Method => {
                        if let Some(side) = crate::flare::side_of(&m).map(String::from) {
                            let message = show(&bt).trim_start_matches("static ").to_string();
                            if !self.index.side.is_empty() && self.index.side != side {
                                self.error(e.line, name, format!("{}.{} only works on the {}", message, name, side), Some(format!("this file is !{}", self.index.side)));
                            }
                            // The function may take fewer values than are sent.
                            if m.params.first().map(|p| p.starts_with("func<")).unwrap_or(false) {
                                let sent = split_type(&canon(&m.params[0], ctx)).1;
                                if let Some(handler) = args.first() {
                                    let given = self.quiet_handler(handler);
                                    self.check_sent(e.line, "this message", &sent[..sent.len() - 1], &given);
                                }
                                m.params = vec!["func".into()];
                            }
                        }
                        let ty = self.call_sym(e, &m, ctx, args);
                        if ctx.path != std::path::Path::new(roblox::FILE) {
                            return ty;
                        }
                        // The last parameter `any` takes any number of values.
                        if args.len() > m.params.len() && m.params.last().map(|p| p != "any").unwrap_or(true) {
                            let takes = m.params.len();
                            self.error(e.line, name, format!("{} takes at most {} argument(s), got {}", name, takes, args.len()), Some(m.signature.clone()));
                        }
                        if roblox::type_name(&bt).map(|t| t.starts_with("event(")).unwrap_or(false) {
                            if let (Some(handler), true) = (args.first(), m.params.len() == 1) {
                                let given = self.quiet_handler(handler);
                                self.check_handler(e.line, &bt, &given);
                            }
                        }
                        if self.is_instance(&bt) {
                            if let Some(t) = self.child_type(e.line, name, args, expected) {
                                return t;
                            }
                        }
                        ty
                    }
                    // `button.OnClick(3)`: a field that holds a typed function.
                    Some((m, ctx)) if m.kind == SymKind::Field && split_type(&canon(m.ty.as_deref().unwrap_or("?"), ctx)).1.len() > 0
                        && split_type(&canon(m.ty.as_deref().unwrap_or("?"), ctx)).0 == "func" =>
                    {
                        let ft = canon(m.ty.as_deref().unwrap_or("?"), ctx);
                        self.call_func_value(e.line, name, &ft, args).unwrap_or_else(|| UNKNOWN.into())
                    }
                    // `player.Name()`: a field that does not hold a function.
                    Some((m, ctx)) if m.kind == SymKind::Field && {
                        let ft = canon(m.ty.as_deref().unwrap_or("?"), ctx);
                        let base = split_type(&ft).0;
                        is_numeric(&base) || matches!(base.as_str(), "string" | "bool" | "array" | "dictionary") || self.def_sym(&ft).is_some()
                    } =>
                    {
                        self.error(
                            e.line,
                            name,
                            format!("'{}' is a field, not a method", name),
                            Some(format!("read it without parentheses: .{}", name)),
                        );
                        for a in args {
                            self.expr(a, None);
                        }
                        UNKNOWN.into()
                    }
                    _ => {
                        for a in args {
                            self.expr(a, None);
                        }
                        UNKNOWN.into()
                    }
                }
            }
            _ => {
                let ct = self.expr(callee, None);
                let label = match &callee.kind {
                    ExprKind::Ident(n) => n.clone(),
                    _ => "the function".into(),
                };
                if let Some(r) = self.call_func_value(e.line, &label, &ct, args) {
                    return r;
                }
                let base = split_type(&ct).0;
                if is_numeric(&base) || matches!(base.as_str(), "string" | "bool" | "array" | "dictionary") || self.def_sym(&ct).is_some() {
                    let name = match &callee.kind {
                        ExprKind::Ident(n) => format!("'{}'", n),
                        _ => "this value".into(),
                    };
                    self.error(e.line, "", format!("{} has type {}: it is not a function", name, show(&ct)), None);
                }
                for a in args {
                    self.expr(a, None);
                }
                UNKNOWN.into()
            }
        }
    }
}

/// The type of a named function used as a value: `func<params..., result>`.
/// Plain `func` when its parameters are not known.
fn func_type(sym: &Sym, ctx: &FileIndex) -> String {
    if sym.arity != Some(sym.params.len()) || sym.params.iter().any(|p| p.contains("...")) {
        return "func".into();
    }
    let mut parts: Vec<String> = sym.params.iter().map(|p| canon(p, ctx)).collect();
    parts.push(sym.ty.as_deref().map(|t| canon(t, ctx)).unwrap_or_else(|| UNKNOWN.into()));
    format!("func<{}>", parts.join(","))
}

/// Does the block always leave (return, break, continue or report) at its end?
fn always_leaves(block: &[Stmt]) -> bool {
    match block.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue) => true,
        Some(StmtKind::Expr(Expr { kind: ExprKind::Call(callee, _), .. })) => matches!(&callee.kind, ExprKind::Ident(n) if n == "report"),
        Some(StmtKind::Block(inner)) => always_leaves(inner),
        Some(StmtKind::If(_, then, Some(otherwise))) => always_leaves(then) && always_leaves(otherwise),
        _ => false,
    }
}

/// A condition takes a bool, or an optional (`if (ctx)` means ctx != null).
fn usable_as_condition(t: &str) -> bool {
    // Objects too: after `if (not player) { return }` the variable is a
    // Player, and testing it again is allowed (it is always true).
    t == UNKNOWN || t == "bool" || optional_inner(t).is_some() || t.contains('@')
}

/// What to write instead of a value that is not a bool.
fn condition_help(t: &str) -> Option<String> {
    let (base, _) = split_type(t);
    if is_numeric(t) {
        Some("compare it: (count != 0)".into())
    } else if t == "string" {
        Some("compare it: (text != \"\")".into())
    } else if base == "array" || base == "dictionary" {
        Some("check the size: (len(items) > 0)".into())
    } else {
        None
    }
}

/// What `value:is<T>` can give, as the checker sees it.
const NEVER: u8 = 0;
const MAYBE: u8 = 1;
const ALWAYS: u8 = 2;
