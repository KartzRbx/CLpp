//! Tree-walking interpreter for the stage-0 bootstrap.
//!
//! Semantics follow the CL++ reference: `def` objects, arrays and
//! dictionaries are reference values (assigning one shares it), strings are
//! immutable text indexed by Unicode character, `number` is a 64-bit integer
//! and `float` a 64-bit IEEE value. `report` raises an error that
//! `try`/`catch` can catch. Types are not checked here: that is the job of the
//! self-hosted checker.

use crate::ast::*;
use crate::stdlib::{self, SVal};
use crate::{lex, parse};
use std::cell::RefCell;
use std::collections::HashSet;

/// Variables are looked up by name all the time: a fast hash (FxHash) for
/// these maps instead of the default one, which is built to resist attacks.
type HashMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<FastHash>>;

#[derive(Default, Clone, Copy)]
pub struct FastHash(u64);

impl std::hash::Hasher for FastHash {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        for &b in chunks.remainder() {
            self.add(b as u64);
        }
    }
    fn write_u8(&mut self, b: u8) {
        self.add(b as u64);
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

impl FastHash {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

// ==================================================================== heap

thread_local! {
    /// `comptime { }` values by block.
    static COMPTIME: RefCell<std::collections::HashMap<usize, Value>> = RefCell::new(std::collections::HashMap::new());
}

thread_local! {
    /// Every array, dictionary, object and lambda environment, for the
    /// cycle collector.
    static HEAP: RefCell<crate::cycles::Collector> = RefCell::new(crate::cycles::Collector::default());
}

/// A new container, registered with the cycle collector.
fn tracked<T: crate::cycles::Node + 'static>(value: T) -> Rc<T> {
    // Anything Rust code still holds counts as used from outside, so
    // collecting here never frees a value that is being built.
    collect_cycles_if_due();
    let rc = Rc::new(value);
    let weak: std::rc::Weak<dyn crate::cycles::Node> = Rc::downgrade(&rc) as std::rc::Weak<dyn crate::cycles::Node>;
    HEAP.with(|h| h.borrow_mut().track(weak));
    rc
}

/// Runs the cycle collector when enough containers were made.
fn collect_cycles_if_due() {
    if HEAP.with(|h| h.borrow().due()) {
        HEAP.with(|h| h.borrow_mut().collect());
    }
}

/// Collects now; returns how many containers were freed (for tests).
#[allow(dead_code)]
pub fn collect_cycles() -> usize {
    HEAP.with(|h| h.borrow_mut().collect())
}

/// Containers still alive (for tests).
#[allow(dead_code)]
pub fn live_containers() -> usize {
    HEAP.with(|h| h.borrow().len())
}

fn value_edges(v: &Value, out: &mut Vec<usize>) {
    use crate::cycles::address;
    match v {
        Value::Array(rc) => out.push(address(rc)),
        Value::Dict(rc) => out.push(address(rc)),
        Value::Object(rc) => out.push(address(rc)),
        Value::Closure(_, _, env, this) => {
            out.push(address(env));
            if let Some(t) = this {
                out.push(address(t));
            }
        }
        _ => {}
    }
}

impl crate::cycles::Node for RefCell<Vec<Value>> {
    fn edges(&self, out: &mut Vec<usize>) -> bool {
        let Ok(items) = self.try_borrow() else { return false };
        items.iter().for_each(|v| value_edges(v, out));
        true
    }
    fn clear(&self) {
        let old = self.try_borrow_mut().map(|mut b| std::mem::take(&mut *b));
        drop(old);
    }
}

use crate::dict::Dict;

impl crate::dict::Key for Value {
    fn key_hash(&self) -> Option<u64> {
        use crate::dict::{hash_number, hash_text, mix};
        match self {
            Value::Int(i) => Some(hash_number(Some(*i), None)),
            Value::Float(f) => Some(hash_number(None, Some(*f))),
            Value::Str(t) => Some(hash_text(&t.text)),
            Value::Bool(b) => Some(mix(4, *b as u64)),
            Value::Null => Some(5),
            _ => None,
        }
    }
}

impl crate::cycles::Node for RefCell<Dict<Value>> {
    fn edges(&self, out: &mut Vec<usize>) -> bool {
        let Ok(entries) = self.try_borrow() else { return false };
        for (k, v) in entries.iter() {
            value_edges(k, out);
            value_edges(v, out);
        }
        true
    }
    fn clear(&self) {
        let old = self.try_borrow_mut().map(|mut b| std::mem::take(&mut *b));
        drop(old);
    }
}

impl crate::cycles::Node for Object {
    fn edges(&self, out: &mut Vec<usize>) -> bool {
        let Ok(fields) = self.fields.try_borrow() else { return false };
        fields.iter().for_each(|v| value_edges(v, out));
        true
    }
    fn clear(&self) {
        // Keep the slots (an object always has all its fields), drop the values.
        let old = self.fields.try_borrow_mut().map(|mut b| {
            let n = b.len();
            std::mem::replace(&mut *b, vec![Value::Null; n])
        });
        drop(old);
    }
}

impl crate::cycles::Node for RefCell<HashMap<String, Value>> {
    fn edges(&self, out: &mut Vec<usize>) -> bool {
        let Ok(vars) = self.try_borrow() else { return false };
        vars.values().for_each(|v| value_edges(v, out));
        true
    }
    fn clear(&self) {
        let old = self.try_borrow_mut().map(|mut b| std::mem::take(&mut *b));
        drop(old);
    }
}

// ==================================================================== values

pub struct Str {
    text: String,
    ascii: bool,
    /// Byte offset of every character (plus the end), built on first index of
    /// a non-ASCII string so indexing stays O(1).
    offsets: std::cell::OnceCell<Vec<usize>>,
}

impl Str {
    fn new(text: String) -> Rc<Str> {
        let ascii = text.is_ascii();
        Rc::new(Str { text, ascii, offsets: std::cell::OnceCell::new() })
    }

    fn offsets(&self) -> &Vec<usize> {
        self.offsets.get_or_init(|| {
            let mut v: Vec<usize> = self.text.char_indices().map(|(i, _)| i).collect();
            v.push(self.text.len());
            v
        })
    }

    fn char_len(&self) -> usize {
        if self.ascii {
            self.text.len()
        } else {
            self.offsets().len() - 1
        }
    }

    fn slice(&self, start: usize, end: usize) -> String {
        if self.ascii {
            self.text[start..end].to_string()
        } else {
            let o = self.offsets();
            self.text[o[start]..o[end]].to_string()
        }
    }
}

pub struct DefInfo {
    /// Fields include the inherited ones, base fields first.
    decl: Rc<DefDecl>,
    module: Rc<Module>,
    field_index: HashMap<String, usize>,
    /// Methods with the module they were written in (inherited ones keep theirs).
    methods: HashMap<String, (Rc<FnDecl>, Rc<Module>)>,
    /// Module of each field, for evaluating its default value.
    field_modules: Vec<Rc<Module>>,
    base: Option<Rc<DefInfo>>,
}

impl DefInfo {
    fn is_a(self: &Rc<Self>, other: &Rc<DefInfo>) -> bool {
        let mut current = Some(self.clone());
        while let Some(d) = current {
            if Rc::ptr_eq(&d, other) {
                return true;
            }
            current = d.base.clone();
        }
        false
    }
}

pub struct EnumInfo {
    decl: Rc<EnumDecl>,
}

pub struct Object {
    def: Rc<DefInfo>,
    fields: RefCell<Vec<Value>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Post,
    Warn,
    Report,
    Len,
    Push,
    Pop,
    Insert,
    Remove,
    Find,
    Sort,
    Args,
    Freeze,
    Unfreeze,
    IsFreeze,
    Assert,
    AssertEqual,
    /// `@clpp.<module>` member from stdlib.rs.
    Native(&'static str, &'static str),
}

impl Builtin {
    fn from_name(name: &str) -> Option<Builtin> {
        Some(match name {
            "post" => Builtin::Post,
            "warn" => Builtin::Warn,
            "report" => Builtin::Report,
            "len" => Builtin::Len,
            "push" => Builtin::Push,
            "pop" => Builtin::Pop,
            "insert" => Builtin::Insert,
            "remove" => Builtin::Remove,
            "find" => Builtin::Find,
            "sort" => Builtin::Sort,
            "args" => Builtin::Args,
            "freeze" => Builtin::Freeze,
            "unfreeze" => Builtin::Unfreeze,
            "isfreeze" => Builtin::IsFreeze,
            "assert" => Builtin::Assert,
            "assertEqual" => Builtin::AssertEqual,
            _ => return None,
        })
    }
}

#[derive(Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<Str>),
    Array(Rc<RefCell<Vec<Value>>>),
    Dict(Rc<RefCell<Dict<Value>>>),
    Object(Rc<Object>),
    Enum(Rc<EnumInfo>, usize, Vec<Value>),
    EnumType(Rc<EnumInfo>),
    Type(Rc<DefInfo>),
    Func(Rc<FnDecl>, Rc<Module>),
    Builtin(Builtin),
    Module(Rc<Module>),
    Range(i64, i64),
    /// A lambda with the variables it captured. The captured copies belong to
    /// the lambda: what a call changes is kept for the next call.
    Closure(Rc<FnDecl>, Rc<Module>, Rc<RefCell<HashMap<String, Value>>>, Option<Rc<Object>>),
}

impl Value {
    fn str(text: impl Into<String>) -> Value {
        Value::Str(Str::new(text.into()))
    }

    fn array(items: Vec<Value>) -> Value {
        Value::Array(tracked(RefCell::new(items)))
    }

    fn dict(entries: Vec<(Value, Value)>) -> Value {
        Value::Dict(tracked(RefCell::new(Dict::new(entries))))
    }

    fn type_name(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(_) => "bool".into(),
            Value::Int(_) => "number".into(),
            Value::Float(_) => "float".into(),
            Value::Str(_) => "string".into(),
            Value::Array(_) => "array".into(),
            Value::Dict(_) => "dictionary".into(),
            Value::Object(o) => o.def.decl.name.clone(),
            Value::Enum(e, _, _) => e.decl.name.clone(),
            Value::EnumType(e) => format!("enum class {}", e.decl.name),
            Value::Type(d) => format!("def {}", d.decl.name),
            Value::Func(f, _) => format!("function {}", f.name),
            Value::Builtin(_) => "built-in function".into(),
            Value::Module(m) => format!("module {}", m.name),
            Value::Range(_, _) => "range".into(),
            Value::Closure(..) => "function".into(),
        }
    }
}

fn display(value: &Value, out: &mut String, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => {
            let _ = write!(out, "{}", i);
        }
        Value::Float(f) => out.push_str(&crate::stdlib::float_text(*f)),
        Value::Str(s) => {
            if depth > 0 {
                let _ = write!(out, "{:?}", s.text);
            } else {
                out.push_str(&s.text);
            }
        }

        Value::Array(items) => {
            if depth > 4 {
                out.push_str("{...}");
                return;
            }
            out.push('{');
            for (i, item) in items.borrow().iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                display(item, out, depth + 1);
            }
            out.push('}');
        }

        Value::Dict(entries) => {
            if depth > 4 {
                out.push_str("{...}");
                return;
            }
            out.push('{');
            for (i, (k, v)) in entries.borrow().iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push('[');
                display(k, out, depth + 1);
                out.push_str("] = ");
                display(v, out, depth + 1);
            }
            out.push('}');
        }

        Value::Object(o) => {
            let _ = write!(out, "{} {{...}}", o.def.decl.name);
        }

        Value::Enum(e, i, fields) => {
            let variant = &e.decl.variants[*i];
            if fields.is_empty() {
                let _ = write!(out, "{}::{}", e.decl.name, variant.name);
            } else {
                let _ = write!(out, "{}::{}(", e.decl.name, variant.name);
                for (idx, f) in fields.iter().enumerate() {
                    if idx > 0 {
                        let _ = write!(out, ", ");
                    }
                    display(f, out, depth + 1);
                }
                let _ = write!(out, ")");
            }
        }

        Value::Range(a, b) => {
            let _ = write!(out, "{} .. {}", a, b);
        }
        
        other => out.push_str(&other.type_name()),
    }
}

/// `assertEqual`: equal values, or arrays and dictionaries with the same
/// contents (compared by how they print).
fn same_for_tests(a: &Value, b: &Value) -> bool {
    values_equal(a, b)
        || (matches!((a, b), (Value::Array(_), Value::Array(_)) | (Value::Dict(_), Value::Dict(_))) && to_text(a) == to_text(b))
}

/// A value in an assertEqual message: text in quotes, so "5" and 5 differ.
fn shown_for_tests(v: &Value) -> String {
    match v {
        Value::Str(s) => format!("\"{}\"", s.text),
        other => to_text(other),
    }
}

/// Runs a file, then each function named Test... (no parameters) on its
/// own: the name and how it ended, in the order they are declared.
pub fn run_test_functions(interp: &mut Interp, path: &Path) -> Result<Vec<(String, Result<(), String>)>, String> {
    let module = match interp.load_module(path) {
        Ok(m) => m,
        Err(Flow::Error(e)) => return Err(render_error(&e)),
        Err(_) => return Err("error: 'break' or 'continue' outside of a loop".into()),
    };
    let mut tests: Vec<(usize, String, Rc<FnDecl>)> = module
        .globals
        .borrow()
        .iter()
        .filter_map(|(name, v)| match v {
            Value::Func(decl, _) if (name.starts_with("Test") || decl.attrs.iter().any(|(a, _)| a == "test")) && decl.params.is_empty() => {
                Some((decl.line, name.clone(), decl.clone()))
            }
            _ => None,
        })
        .collect();
    tests.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut results = Vec::new();
    for (_, name, decl) in tests {
        let outcome = match interp.call_function(&decl, module.clone(), None, Vec::new(), &name) {
            Ok(_) => Ok(()),
            Err(Flow::Error(e)) => Err(render_error(&e)),
            Err(_) => Err("error: 'break' or 'continue' outside of a loop".into()),
        };
        results.push((name, outcome));
    }
    Ok(results)
}

pub fn to_text(value: &Value) -> String {
    let mut out = String::new();
    display(value, &mut out, 0);
    out
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Int(x), Value::Float(y)) | (Value::Float(y), Value::Int(x)) => (*x as f64) == *y,
        (Value::Str(x), Value::Str(y)) => x.text == y.text,
        (Value::Enum(e1, i1, f1), Value::Enum(e2, i2, f2)) => {
            Rc::ptr_eq(e1, e2) && i1 == i2 && f1.len() == f2.len() && f1.iter().zip(f2.iter()).all(|(a, b)| values_equal(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            // A value def is equal to another with the same fields.
            Rc::ptr_eq(x, y)
                || (x.def.decl.is_value
                    && Rc::ptr_eq(&x.def, &y.def)
                    && x.fields.borrow().iter().zip(y.fields.borrow().iter()).all(|(a, b)| values_equal(a, b)))
        }
        (Value::Array(x), Value::Array(y)) => Rc::ptr_eq(x, y),
        (Value::Dict(x), Value::Dict(y)) => Rc::ptr_eq(x, y),
        (Value::Type(x), Value::Type(y)) => Rc::ptr_eq(x, y),
        (Value::EnumType(x), Value::EnumType(y)) => Rc::ptr_eq(x, y),
        (Value::Module(x), Value::Module(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

// ==================================================================== control flow

pub struct RtError {
    pub message: String,
    pub location: Option<String>,
    pub trace: Vec<String>,
    /// `report(NotFound { ... })`: the object, for `catch (NotFound e)`.
    pub value: Option<Value>,
}

pub enum Flow {
    Break,
    Continue,
    Return(Value),
    Error(RtError),
}

type R<T> = Result<T, Flow>;

thread_local! {
    /// Native functions already looked up, by declaration.
    static EXTERNS: RefCell<HashMap<*const FnDecl, Rc<crate::ffi::Extern>>> = RefCell::new(HashMap::default());
}

/// A CL++ value as native code gets it: arrays as their items, objects (of
/// an `extern def`) as their fields.
fn to_c(v: &Value, label: &str) -> Result<crate::ffi::CValue, String> {
    use crate::ffi::CValue;
    Ok(match v {
        Value::Int(n) => CValue::Int(*n),
        Value::Float(f) => CValue::Float(*f),
        Value::Bool(b) => CValue::Bool(*b),
        Value::Null => CValue::Null,
        Value::Str(s) => CValue::Str(s.text.clone()),
        Value::Array(items) => CValue::List(items.borrow().iter().map(|i| to_c(i, label)).collect::<Result<_, _>>()?),
        Value::Object(o) => CValue::List(o.fields.borrow().iter().map(|i| to_c(i, label)).collect::<Result<_, _>>()?),
        other => return Err(format!("{}: a {} cannot be passed to native code", label, other.type_name())),
    })
}

fn from_c(v: &crate::ffi::CValue) -> Value {
    use crate::ffi::CValue;
    match v {
        CValue::Int(n) => Value::Int(*n),
        CValue::Float(f) => Value::Float(*f),
        CValue::Bool(b) => Value::Bool(*b),
        CValue::Str(s) => Value::str(s.clone()),
        CValue::Null => Value::Null,
        CValue::List(items) => Value::Array(tracked(RefCell::new(items.iter().map(from_c).collect()))),
    }
}

/// The `extern def` called `name`, seen from `module`.
fn extern_def(name: &str, module: &Rc<Module>) -> Option<Rc<DefInfo>> {
    match module.globals.borrow().get(name) {
        Some(Value::Type(info)) if info.decl.is_extern => Some(info.clone()),
        _ => None,
    }
}

/// What a parameter or result type of an extern function is to C.
fn c_param(t: &TypeName, module: &Rc<Module>, label: &str) -> Result<crate::ffi::CParam, String> {
    use crate::ffi::{CParam, CType, CallbackType, Layout};
    let wrong = || format!("{}: '{}' is not a C type", label, t.render());
    if let Some(c) = CType::from_name(&t.base).filter(|_| t.args.is_empty()) {
        return Ok(CParam::Plain(c));
    }
    if t.base == "array" && t.args.len() == 1 {
        return CType::from_name(&t.args[0].base).filter(|c| c.is_number()).map(CParam::Array).ok_or_else(wrong);
    }
    if t.base == "func" && !t.args.is_empty() {
        let (last, params) = t.args.split_last().unwrap();
        let ret = CType::from_name(&last.base).ok_or_else(wrong)?;
        let params = params.iter().map(|p| c_param(p, module, label)).collect::<Result<Vec<_>, _>>()?;
        return Ok(CParam::Callback(Rc::new(CallbackType { ret, params })));
    }
    let info = extern_def(&t.base, module).ok_or_else(wrong)?;
    let fields = info.decl.fields.iter().map(|f| CType::from_name(&f.ty.base).ok_or_else(wrong)).collect::<Result<Vec<_>, _>>()?;
    Ok(CParam::Struct(Rc::new(Layout::new(&info.decl.name, fields))))
}

impl Interp {
    /// Calls an `extern "lib"` function in its native library.
    fn call_extern(&mut self, decl: &Rc<FnDecl>, module: &Rc<Module>, lib: &str, args: Vec<Value>, label: &str) -> R<Value> {
        use crate::ffi::{Arg, CParam, CValue, Extern};
        let key = Rc::as_ptr(decl);
        let found = EXTERNS.with(|map| map.borrow().get(&key).cloned());
        let ext = match found {
            Some(e) => e,
            None => {
                let ret = c_param(&decl.ret, module, label).map_err(|e| fail::<()>(e).unwrap_err())?;
                let mut params = Vec::new();
                for t in &decl.param_types {
                    params.push(c_param(t, module, label).map_err(|e| fail::<()>(e).unwrap_err())?);
                }
                let e = Rc::new(Extern::new(lib, &decl.name, ret, params));
                EXTERNS.with(|map| map.borrow_mut().insert(key, e.clone()));
                e
            }
        };
        let me: *mut Interp = self;
        let mut native = Vec::with_capacity(args.len());
        for (v, p) in args.iter().zip(&ext.params) {
            native.push(match (p, v) {
                (CParam::Callback(ty), f) if !matches!(f, Value::Null) => {
                    let (f, ty, module) = (f.clone(), ty.clone(), module.clone());
                    // Runs while `ext.call` runs, when nothing else uses the
                    // interpreter: C calls back into it.
                    Arg::Callback(Box::new(move |cargs: &mut Vec<CValue>| unsafe { (*me).run_callback(&f, cargs, &ty, &module) }))
                }
                _ => Arg::Value(to_c(v, label).map_err(|e| fail::<()>(e).unwrap_err())?),
            });
        }
        let (ret, after) = ext.call(native).map_err(|e| fail::<()>(e).unwrap_err())?;
        // What C wrote into arrays and structs goes back into them.
        for ((v, p), c) in args.iter().zip(&ext.params).zip(&after) {
            match (v, p, c) {
                (Value::Array(items), CParam::Array(_), CValue::List(new)) if !crate::frozen::is_frozen(items) => {
                    *items.borrow_mut() = new.iter().map(from_c).collect();
                }
                (Value::Object(o), CParam::Struct(_), CValue::List(new)) => {
                    for (slot, n) in o.fields.borrow_mut().iter_mut().zip(new) {
                        *slot = from_c(n);
                    }
                }
                _ => {}
            }
        }
        Ok(match (&ext.ret, ret) {
            (CParam::Struct(l), CValue::List(fields)) => match extern_def(&l.name, module) {
                Some(info) => Value::Object(tracked(Object { def: info, fields: RefCell::new(fields.iter().map(from_c).collect()) })),
                None => return fail(format!("{}: unknown extern def {}", label, l.name)),
            },
            (_, v) => from_c(&v),
        })
    }

    /// C called a callback: run `f` with the arguments (a struct pointer as
    /// an object of its `extern def`, whose fields go back to C after).
    fn run_callback(&mut self, f: &Value, cargs: &mut Vec<crate::ffi::CValue>, ty: &crate::ffi::CallbackType, module: &Rc<Module>) -> Result<crate::ffi::CValue, String> {
        use crate::ffi::{CParam, CValue};
        let mut values = Vec::with_capacity(cargs.len());
        for (c, p) in cargs.iter().zip(&ty.params) {
            values.push(match (p, c) {
                (CParam::Struct(l), CValue::List(fields)) => match extern_def(&l.name, module) {
                    Some(info) => Value::Object(tracked(Object { def: info, fields: RefCell::new(fields.iter().map(from_c).collect()) })),
                    None => return Err(format!("unknown extern def {}", l.name)),
                },
                _ => from_c(c),
            });
        }
        let result = match self.call_value(f.clone(), values.clone()) {
            Ok(v) => v,
            Err(Flow::Error(e)) => return Err(e.message),
            Err(Flow::Return(v)) => v,
            Err(_) => Value::Null,
        };
        for (c, v) in cargs.iter_mut().zip(&values) {
            if let Value::Object(o) = v {
                *c = to_c(&Value::Object(o.clone()), "callback")?;
            }
        }
        to_c(&result, "callback")
    }
}

fn fail<T>(message: impl Into<String>) -> R<T> {
    Err(Flow::Error(RtError { message: message.into(), location: None, trace: Vec::new(), value: None }))
}

impl RtError {
    pub fn render(&self) -> String {
        let mut out = format!("error: {}", self.message);
        if let Some(loc) = &self.location {
            let _ = write!(out, "\n  at {}", loc);
        }
        for frame in &self.trace {
            let _ = write!(out, "\n  in {}", frame);
        }
        out
    }
}

// ==================================================================== modules

/// What a REPL session keeps between entries.
pub struct ReplSession {
    module: Rc<Module>,
}

impl ReplSession {
    /// Names declared so far, with the kind of value each holds.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.module.globals.borrow().iter().map(|(n, v)| format!("{} ({})", n, v.type_name())).collect();
        names.sort();
        names
    }
}

pub struct Module {
    pub name: String,
    pub path: PathBuf,
    /// Path for messages, without the Windows `\?\` verbatim prefix.
    pub shown: String,
    globals: RefCell<HashMap<String, Value>>,
    exports: RefCell<HashSet<String>>,
    /// Declared numeric types of globals (`u8 count`), enforced on assignment.
    types: RefCell<HashMap<String, String>>,
    /// Globals declared with `const`.
    consts: RefCell<HashSet<String>>,
    /// What the module's top level returned (`return { Teste = func ... }`);
    /// its members are reachable through the link alias like exports.
    returned: RefCell<Option<Value>>,
}

struct Frame {
    scopes: Vec<HashMap<String, Value>>,
    /// Declared numeric types of locals, innermost declaration wins.
    types: HashMap<String, String>,
    this: Option<Rc<Object>>,
    module: Rc<Module>,
}

impl Frame {
    fn new(module: Rc<Module>, this: Option<Rc<Object>>) -> Frame {
        Frame { scopes: vec![HashMap::default()], types: HashMap::default(), this, module }
    }
}

pub struct Interp {
    /// Variables of the lambda about to be called.
    captured: Option<Rc<RefCell<HashMap<String, Value>>>>,
    modules: HashMap<PathBuf, Rc<Module>>,
    loading: Vec<PathBuf>,
    pub args: Vec<String>,
    depth: usize,
    /// `clpp-boot debug`: asked before each statement whether to pause.
    pub(crate) debug: Option<Box<dyn crate::dap::Hook>>,
    /// While debugging: (function or file, file path, current line) per call.
    call_stack: Vec<(String, String, usize)>,
}

/// What the debugger sees when the program pauses.
pub struct Snapshot {
    /// Innermost last: (name, file, line).
    pub stack: Vec<(String, String, usize)>,
    pub locals: Vec<(String, Value)>,
    pub globals: Vec<(String, Value)>,
}

/// A value as the debugger shows it: text in quotes, collections and
/// objects with their contents.
pub fn debug_text(v: &Value) -> String {
    shown_for_tests(v)
}

pub fn debug_type(v: &Value) -> String {
    v.type_name()
}

/// What can be expanded under a value: elements, entries or fields.
pub fn debug_children(v: &Value) -> Vec<(String, Value)> {
    match v {
        Value::Array(a) => a.borrow().iter().enumerate().map(|(i, x)| (format!("[{}]", i), x.clone())).collect(),
        Value::Dict(d) => d.borrow().iter().map(|(k, x)| (format!("[{}]", shown_for_tests(k)), x.clone())).collect(),
        Value::Object(o) => {
            let mut names: Vec<(&String, &usize)> = o.def.field_index.iter().collect();
            names.sort_by_key(|(_, i)| **i);
            let fields = o.fields.borrow();
            names.into_iter().filter_map(|(n, i)| fields.get(*i).map(|x| (n.clone(), x.clone()))).collect()
        }
        Value::Enum(e, i, fields) => e.decl.variants[*i].fields.iter().zip(fields).map(|(f, x)| (f.name.clone(), x.clone())).collect(),
        _ => Vec::new(),
    }
}

/// Same limit as the VM, so a program recurses equally deep on both.
#[cfg(not(target_arch = "wasm32"))]
const MAX_CALL_DEPTH: usize = 20_000;
/// In the browser the engine's own stack holds about 350 nested calls; stop
/// before it does, with a CL++ error instead of a crash.
#[cfg(target_arch = "wasm32")]
const MAX_CALL_DEPTH: usize = 250;

impl Interp {
    pub fn new(args: Vec<String>) -> Interp {
        Interp { captured: None, modules: HashMap::default(), loading: Vec::new(), args, depth: 0, debug: None, call_stack: Vec::new() }
    }

    /// A module that lives for a whole REPL session.
    pub fn repl_session(&mut self, path: &Path) -> ReplSession {
        let module = Rc::new(Module {
            name: "repl".into(),
            path: path.to_path_buf(),
            shown: "<repl>".into(),
            globals: RefCell::new(HashMap::default()),
            exports: RefCell::new(HashSet::new()),
            types: RefCell::new(HashMap::default()),
            consts: RefCell::new(HashSet::new()),
            returned: RefCell::new(None),
        });
        ReplSession { module }
    }

    /// Runs one REPL entry in the session's module. A bare expression gives
    /// its value back (text in quotes); declarations replace earlier ones.
    /// `whole` is the session's text followed by this entry, for the types.
    pub fn repl_run(&mut self, session: &ReplSession, text: &str, whole: &str) -> Result<Option<String>, String> {
        let tokens = lex::lex(text, "<repl>")?;
        let program = parse::parse(tokens, "<repl>", "repl")?;
        let module = session.module.clone();
        crate::analysis::settle(&program, &module.path, whole, &|p: &Path| stdlib::read_file(p).ok());
        if let [Item::Stmt(Stmt { kind: StmtKind::Expr(e), .. })] = program.items.as_slice() {
            let prints = matches!(&e.kind, ExprKind::Call(c, _) if matches!(&c.kind, ExprKind::Ident(n) if n == "post" || n == "warn"));
            let mut frame = Frame::new(module, None);
            return match self.eval(&mut frame, e) {
                Ok(Value::Null) => Ok(None),
                Ok(_) if prints => Ok(None),
                Ok(v) => Ok(Some(shown_for_tests(&v))),
                Err(Flow::Error(err)) => Err(render_error(&err)),
                Err(_) => Err("error: 'break', 'continue' or 'return' outside of a function".into()),
            };
        }
        // Declaring a name again replaces it.
        for item in &program.items {
            let name = match item {
                Item::Function { decl, .. } => Some(decl.name.clone()),
                Item::Def { decl, .. } => Some(decl.name.clone()),
                Item::Enum { decl, .. } => Some(decl.name.clone()),
                Item::TypeAlias { name, .. } => Some(name.clone()),
                Item::Global { stmt, .. } => match &stmt.kind {
                    StmtKind::Var { name, .. } => Some(name.clone()),
                    _ => None,
                },
                Item::Link { path, alias, .. } => alias.clone().or_else(|| {
                    stdlib::module_alias(path)
                        .map(|(_, a)| a.to_string())
                        .or_else(|| stdlib::std_alias(path).map(str::to_string))
                        .or_else(|| Path::new(path).file_stem().and_then(|s| s.to_str()).map(str::to_string))
                }),
                Item::Stmt(_) => None,
            };
            if let Some(n) = name {
                module.globals.borrow_mut().remove(&n);
                module.consts.borrow_mut().remove(&n);
            }
        }
        match self.init_module(&module, program, "<repl>") {
            Ok(()) => Ok(None),
            Err(Flow::Error(e)) => Err(render_error(&e)),
            Err(_) => Err("error: 'break' or 'continue' outside of a loop".into()),
        }
    }

    pub fn run_file(&mut self, path: &Path) -> Result<(), String> {
        match self.load_module(path) {
            Ok(_) => Ok(()),
            Err(Flow::Error(e)) => Err(render_error(&e)),
            Err(Flow::Return(_)) => Ok(()),
            Err(_) => Err("error: 'break' or 'continue' outside of a loop".into()),
        }
    }

    pub(crate) fn load_module(&mut self, path: &Path) -> R<Rc<Module>> {
        let canonical = match stdlib::canonical_path(path) {
            Ok(p) => p,
            Err(e) => return fail(format!("cannot open '{}': {}", path.display(), e)),
        };
        if let Some(m) = self.modules.get(&canonical) {
            return Ok(m.clone());
        }
        if self.loading.contains(&canonical) {
            return fail(format!("circular link: '{}' links back to itself", path.display()));
        }
        let source = match stdlib::read_file(&canonical) {
            Ok(s) => s,
            Err(e) => return fail(format!("cannot read '{}': {}", path.display(), e)),
        };
        let display_name = path.display().to_string();
        let stem = canonical.file_stem().and_then(|s| s.to_str()).unwrap_or("Main").to_string();
        let tokens = lex::lex(&source, &display_name).map_err(|m| Flow::Error(RtError {
            message: m,
            location: None,
            trace: Vec::new(),
            value: None,
        }))?;
        let program = parse::parse(tokens, &display_name, &stem).map_err(|m| Flow::Error(RtError {
            message: m,
            location: None,
            trace: Vec::new(),
            value: None,
        }))?;

        crate::analysis::settle(&program, Path::new(&shown_path(&canonical)), &source, &|p: &Path| stdlib::read_file(p).ok());

        let module = Rc::new(Module {
            name: program.module_name.clone(),
            path: canonical.clone(),
            shown: shown_path(&canonical),
            globals: RefCell::new(HashMap::default()),
            exports: RefCell::new(HashSet::new()),
            types: RefCell::new(HashMap::default()),
            consts: RefCell::new(HashSet::new()),
            returned: RefCell::new(None),
        });

        self.loading.push(canonical.clone());
        let debugging = self.debug.is_some();
        if debugging {
            self.call_stack.push((format!("{} (top level)", module.name), module.shown.clone(), 1));
        }
        let result = self.init_module(&module, program, &display_name);
        if debugging {
            self.call_stack.pop();
        }
        self.loading.pop();
        result?;
        self.modules.insert(canonical, module.clone());
        Ok(module)
    }

    fn init_module(&mut self, module: &Rc<Module>, program: Program, file: &str) -> R<()> {
        let base_dir = module.path.parent().map(Path::to_path_buf).unwrap_or_default();

        // Pass 1: declarations become visible before any statement runs.
        for item in &program.items {
            let (name, value, exported) = match item {
                Item::Link { path, alias, .. } if path.starts_with('@') && stdlib::std_file(path).is_none() => {
                    let native = match native_module(path) {
                        Some(m) => m,
                        None => return fail(format!("{}: unknown standard module '{}'", file, path)),
                    };
                    let name = alias.clone().unwrap_or_else(|| native.name.clone());
                    (name, Value::Module(native), false)
                }
                Item::Link { path, alias, line, .. } => {
                    let std_file = if path.starts_with('@') { stdlib::std_file(path) } else { None };
                    let target = if crate::packages::is_package_link(path) {
                        match crate::packages::resolve(path, &base_dir) {
                            Ok(file) => file,
                            Err(message) => return fail(format!("{}:{}: {}", file, line, message)),
                        }
                    } else {
                        std_file.clone().unwrap_or_else(|| base_dir.join(path))
                    };
                    let linked = self.load_module(&target).map_err(|flow| match flow {
                        Flow::Error(mut e) => {
                            if e.location.is_none() {
                                e.location = Some(format!("{}:{}", file, line));
                            } else {
                                e.trace.push(format!("link \"{}\" ({}:{})", path, file, line));
                            }
                            Flow::Error(e)
                        }
                        other => other,
                    })?;
                    let name = alias
                        .clone()
                        .or_else(|| std_file.as_ref().and_then(|_| stdlib::std_alias(path)).map(str::to_string))
                        .unwrap_or_else(|| linked.name.clone());
                    (name, Value::Module(linked), false)
                }
                Item::Function { decl, exported } => {
                    (decl.name.clone(), Value::Func(decl.clone(), module.clone()), *exported)
                }
                Item::Def { decl, exported } => {
                    let mut field_index = HashMap::default();
                    for (i, f) in decl.fields.iter().enumerate() {
                        field_index.insert(f.name.clone(), i);
                    }
                    let mut methods = HashMap::default();
                    for m in &decl.methods {
                        methods.insert(m.name.clone(), (m.clone(), module.clone()));
                    }
                    let field_modules = vec![module.clone(); decl.fields.len()];
                    let info = Rc::new(DefInfo { decl: decl.clone(), module: module.clone(), field_index, methods, field_modules, base: None });
                    (decl.name.clone(), Value::Type(info), *exported)
                }
                Item::Enum { decl, exported } => {
                    (decl.name.clone(), Value::EnumType(Rc::new(EnumInfo { decl: decl.clone() })), *exported)
                }
                Item::TypeAlias { name, exported, .. } => (name.clone(), Value::Null, *exported),
                Item::Global { .. } | Item::Stmt(_) => continue,
            };
            if module.globals.borrow().contains_key(&name) {
                return fail(format!("{}: '{}' is declared more than once", file, name));
            }
            module.globals.borrow_mut().insert(name.clone(), value);
            if exported {
                module.exports.borrow_mut().insert(name);
            }
        }

        // Inheritance: `def Mage:Entity` copies the base fields and methods
        // (own members override). Repeat so chains resolve in any order.
        let mut pending: Vec<Rc<DefDecl>> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Def { decl, .. } if decl.base.is_some() => Some(decl.clone()),
                _ => None,
            })
            .collect();
        let mut rounds = 0;
        while !pending.is_empty() {
            rounds += 1;
            if rounds > 64 {
                return fail(format!("{}: def inheritance does not resolve (a def inherits from itself?)", file));
            }
            let mut still = Vec::new();
            for decl in pending {
                let base_type = decl.base.as_ref().unwrap();
                let base_value = match base_type.base.split_once('.') {
                    Some((alias, name)) => match module.globals.borrow().get(alias) {
                        Some(Value::Module(m)) => m.globals.borrow().get(name).cloned(),
                        _ => None,
                    },
                    None => module.globals.borrow().get(&base_type.base).cloned(),
                };
                let base = match base_value {
                    Some(Value::Type(b)) => b,
                    Some(_) => return fail(format!("{}: '{}' is not a def, so {} cannot inherit from it", file, base_type.base, decl.name)),
                    None => return fail(format!("{}: base def '{}' of {} not found", file, base_type.base, decl.name)),
                };
                if base.decl.is_final {
                    return fail(format!("{}: {} is final, so {} cannot inherit from it", file, base.decl.name, decl.name));
                }
                // Wait for a base that inherits from a def not merged yet.
                if base.decl.base.is_some() && base.base.is_none() {
                    still.push(decl);
                    continue;
                }
                let mut fields: Vec<FieldDecl> = Vec::new();
                let mut field_modules = Vec::new();
                for (f, m) in base.decl.fields.iter().zip(&base.field_modules) {
                    if !decl.fields.iter().any(|own| own.name == f.name) {
                        fields.push(f.clone());
                        field_modules.push(m.clone());
                    }
                }
                for f in &decl.fields {
                    fields.push(f.clone());
                    field_modules.push(module.clone());
                }
                let mut methods = base.methods.clone();
                for m in &decl.methods {
                    methods.insert(m.name.clone(), (m.clone(), module.clone()));
                }
                let field_index = fields.iter().enumerate().map(|(i, f)| (f.name.clone(), i)).collect();
                let merged = Rc::new(DefDecl {
                    name: decl.name.clone(),
                    base: decl.base.clone(),
                    type_params: decl.type_params.clone(),
                    pos: decl.pos,
                    end_line: decl.end_line,
                    fields,
                    methods: decl.methods.clone(),
                    is_abstract: decl.is_abstract,
                    is_final: decl.is_final,
                    is_value: decl.is_value,
                    is_extern: decl.is_extern,
                });
                let info = Rc::new(DefInfo { decl: merged, module: module.clone(), field_index, methods, field_modules, base: Some(base) });
                module.globals.borrow_mut().insert(decl.name.clone(), Value::Type(info));
            }
            pending = still;
        }

        // `def Hero = Units.Player`: another name for a def or enum, usable
        // everywhere the def is (creation, `{ }` literals, typed values).
        // Repeat so aliases of aliases resolve in any order.
        let mut aliases: Vec<(&String, &TypeName)> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::TypeAlias { name, shape: Some(sh), .. } if sh.members.is_empty() && sh.parts.len() == 1 => Some((name, &sh.parts[0])),
                _ => None,
            })
            .collect();
        for _ in 0..8 {
            let mut still = Vec::new();
            for (name, target) in aliases {
                let found = match target.base.split_once('.') {
                    Some((alias, member)) => match module.globals.borrow().get(alias) {
                        Some(Value::Module(m)) => m.globals.borrow().get(member).cloned(),
                        _ => None,
                    },
                    None => module.globals.borrow().get(&target.base).cloned(),
                };
                match found {
                    Some(v @ (Value::Type(_) | Value::EnumType(_))) => {
                        module.globals.borrow_mut().insert(name.clone(), v);
                    }
                    Some(Value::Null) => still.push((name, target)),
                    _ => {}
                }
            }
            if still.is_empty() {
                break;
            }
            aliases = still;
        }

        // `comptime { }` blocks run now, before any statement of the module,
        // as the compiler does for the VM.
        let mut blocks: Vec<Rc<FnDecl>> = Vec::new();
        crate::analysis::each_expr(&program, &mut |e| {
            if let ExprKind::Comptime(decl) = &e.kind {
                blocks.push(decl.clone());
            }
        });
        for decl in &blocks {
            self.comptime(module, decl)?;
        }

        // Pass 2: top-level statements run in order.
        let mut frame = Frame::new(module.clone(), None);
        for item in &program.items {
            match item {
                Item::Global { stmt, exported } => {
                    if let StmtKind::Var { name, ty, init, is_const, .. } = &stmt.kind {
                        if *is_const {
                            module.consts.borrow_mut().insert(name.clone());
                        }
                        let value = self
                            .init_value(&mut frame, ty.as_ref(), init.as_ref())
                            .map_err(|f| locate(f, file, stmt.line))?;
                        if module.globals.borrow().contains_key(name) {
                            return fail(format!("{}:{}: '{}' is declared more than once", file, stmt.line, name));
                        }
                        module.globals.borrow_mut().insert(name.clone(), value);
                        if let Some(t) = ty.as_ref().and_then(converted_type) {
                            module.types.borrow_mut().insert(name.clone(), t.to_string());
                        }
                        if *exported {
                            module.exports.borrow_mut().insert(name.clone());
                        }
                    }
                }
                Item::Stmt(stmt) => match self.exec(&mut frame, stmt) {
                    Ok(()) => {}
                    Err(Flow::Return(v)) => {
                        if !matches!(v, Value::Null) {
                            *module.returned.borrow_mut() = Some(v);
                        }
                        return Ok(());
                    }
                    Err(Flow::Error(mut e)) => {
                        if e.location.is_none() {
                            e.location = Some(format!("{}:{}", file, stmt.line));
                        }
                        return Err(Flow::Error(e));
                    }
                    Err(_) => return fail(format!("{}:{}: 'break' or 'continue' outside of a loop", file, stmt.line)),
                },
                _ => {}
            }
        }
        Ok(())
    }

    // ================================================================ statements

    fn exec_block(&mut self, frame: &mut Frame, stmts: &[Stmt]) -> R<()> {
        frame.scopes.push(HashMap::default());
        let result = self.run_stmts(frame, stmts);
        frame.scopes.pop();
        result
    }

    /// Runs statements in the current scope. A `defer` is kept and runs when
    /// they end, however they end, the last one first. An error in a defer
    /// replaces how the block was ending.
    fn run_stmts(&mut self, frame: &mut Frame, stmts: &[Stmt]) -> R<()> {
        let mut deferred: Vec<&Stmt> = Vec::new();
        let mut result = Ok(());
        for stmt in stmts {
            if let StmtKind::Defer(_) = stmt.kind {
                deferred.push(stmt);
                continue;
            }
            if let Err(flow) = self.exec(frame, stmt) {
                result = Err(flow);
                break;
            }
        }
        for stmt in deferred.into_iter().rev() {
            let StmtKind::Defer(body) = &stmt.kind else { continue };
            let file = frame.module.shown.clone();
            match self.exec_block(frame, body).map_err(|f| locate(f, &file, stmt.line)) {
                Ok(()) => {}
                Err(Flow::Error(e)) => result = Err(Flow::Error(e)),
                Err(_) => {
                    result = fail("a defer cannot leave with return, break or continue").map_err(|f| locate(f, &file, stmt.line));
                }
            }
        }
        result
    }

    /// A match pattern naming an enum variant: `Shape::Circle(r)` or
    /// `Shape::Circle` (any Circle, whatever its fields). None when the
    /// pattern is not one; Some(None) when the value is another variant.
    fn variant_test(&mut self, frame: &mut Frame, pattern: &Expr, value: &Value) -> R<Option<Option<HashMap<String, Value>>>> {
        let (base, variant, names) = match crate::ast::variant_pattern(pattern) {
            Some((b, v, n)) => (b, v, Some(n)),
            None => match &pattern.kind {
                ExprKind::Scope(b, v) => (&**b, v.as_str(), None),
                _ => return Ok(None),
            },
        };
        let Ok(Value::EnumType(info)) = self.eval(frame, base) else { return Ok(None) };
        let Some(index) = info.decl.variants.iter().position(|v| v.name == variant) else {
            return fail(format!("enum class {} has no member '{}'", info.decl.name, variant));
        };
        let Value::Enum(e, i, fields) = value else { return Ok(Some(None)) };
        if !Rc::ptr_eq(e, &info) || *i != index {
            return Ok(Some(None));
        }
        let mut bound = HashMap::default();
        if let Some(names) = names {
            if names.len() != fields.len() {
                return fail(format!("{}::{} has {} field(s), the pattern names {}", info.decl.name, variant, fields.len(), names.len()));
            }
            for (n, v) in names.iter().zip(fields) {
                match &n.kind {
                    ExprKind::Ident(name) if name == "_" => {}
                    ExprKind::Ident(name) => {
                        bound.insert(name.clone(), v.clone());
                    }
                    _ => return fail("a match pattern takes names for the fields: write a name or _"),
                }
            }
        }
        Ok(Some(Some(bound)))
    }

    /// Debugging: note where the program is, and pause when the debugger
    /// wants to (a breakpoint, a step).
    fn debug_hook(&mut self, frame: &Frame, line: usize) -> R<()> {
        let Some(mut dbg) = self.debug.take() else { return Ok(()) };
        let file = frame.module.shown.clone();
        if let Some(top) = self.call_stack.last_mut() {
            top.1 = file.clone();
            top.2 = line;
        }
        let depth = self.call_stack.len();
        let result = if dbg.should_pause(&file, line, depth) {
            let mut locals: Vec<(String, Value)> = Vec::new();
            for scope in &frame.scopes {
                let mut names: Vec<(&String, &Value)> = scope.iter().collect();
                names.sort_by(|a, b| a.0.cmp(b.0));
                for (n, v) in names {
                    locals.retain(|(m, _)| m != n);
                    locals.push((n.clone(), v.clone()));
                }
            }
            if let Some(o) = &frame.this {
                locals.insert(0, ("@this".into(), Value::Object(o.clone())));
            }
            let mut globals: Vec<(String, Value)> = frame
                .module
                .globals
                .borrow()
                .iter()
                .filter(|(_, v)| !matches!(v, Value::Func(..) | Value::Type(_) | Value::EnumType(_) | Value::Module(_)))
                .map(|(n, v)| (n.clone(), v.clone()))
                .collect();
            globals.sort_by(|a, b| a.0.cmp(&b.0));
            dbg.paused(Snapshot { stack: self.call_stack.clone(), locals, globals })
        } else {
            Ok(())
        };
        self.debug = Some(dbg);
        result.or_else(|m| fail(m))
    }

    fn exec(&mut self, frame: &mut Frame, stmt: &Stmt) -> R<()> {
        if self.debug.is_some() {
            self.debug_hook(frame, stmt.line)?;
        }
        let file = frame.module.shown.clone();
        self.exec_inner(frame, stmt).map_err(|f| locate(f, &file, stmt.line))
    }

    fn exec_inner(&mut self, frame: &mut Frame, stmt: &Stmt) -> R<()> {
        match &stmt.kind {
            StmtKind::Var { name, ty, init, is_const, .. } => {
                let value = self.init_value(frame, ty.as_ref(), init.as_ref())?;
                let scope = frame.scopes.last_mut().unwrap();
                if scope.contains_key(name) {
                    return fail(format!("'{}' is already declared in this scope", name));
                }
                scope.insert(name.clone(), value);
                // A marker next to the name, so const-ness follows its scope.
                if *is_const {
                    scope.insert(const_marker(name), Value::Null);
                } else {
                    with_const_marker(name, |marker| scope.remove(marker));
                }
                match ty.as_ref().and_then(converted_type) {
                    Some(t) => frame.types.insert(name.clone(), t.to_string()),
                    None => frame.types.remove(name),
                };
                Ok(())
            }
            StmtKind::Expr(e) => {
                self.eval(frame, e)?;
                Ok(())
            }
            StmtKind::Block(body) => self.exec_block(frame, body),
            StmtKind::If(cond, then, otherwise) => {
                if self.condition(frame, cond)? {
                    self.exec_block(frame, then)
                } else if let Some(body) = otherwise {
                    self.exec_block(frame, body)
                } else {
                    Ok(())
                }
            }
            StmtKind::While(cond, body) => {
                while self.condition(frame, cond)? {
                    match self.exec_block(frame, body) {
                        Ok(()) | Err(Flow::Continue) => {}
                        Err(Flow::Break) => break,
                        Err(other) => return Err(other),
                    }
                }
                Ok(())
            }
            StmtKind::DoWhile(body, cond) => {
                loop {
                    match self.exec_block(frame, body) {
                        Ok(()) | Err(Flow::Continue) => {}
                        Err(Flow::Break) => break,
                        Err(other) => return Err(other),
                    }
                    if !self.condition(frame, cond)? {
                        break;
                    }
                }
                Ok(())
            }
            StmtKind::ForIn { name, ty, iterable, body, .. } => {
                let items: Vec<Value> = match self.eval(frame, iterable)? {
                    Value::Array(a) => a.borrow().clone(),
                    Value::Dict(d) => d.borrow().iter().map(|(k, _)| k.clone()).collect(),
                    Value::Str(s) => s.text.chars().map(|c| Value::str(c.to_string())).collect(),
                    Value::Range(a, b) => (a..b).map(Value::Int).collect(),
                    // A def with `array<T> Items()` iterates what it returns.
                    Value::Object(obj) => match obj.def.methods.get("Items").cloned() {
                        Some((decl, module)) => {
                            let label = format!("{}.Items", obj.def.decl.name);
                            match self.call_function(&decl, module, Some(obj.clone()), Vec::new(), &label)? {
                                Value::Array(a) => a.borrow().clone(),
                                other => return fail(format!("{} must return an array, got {}", label, other.type_name())),
                            }
                        }
                        None => return fail(format!("cannot iterate over {}: give it a method array<T> Items()", obj.def.decl.name)),
                    },
                    other => return fail(format!("cannot iterate over {}", other.type_name())),
                };
                let float = ty.as_ref().and_then(float_place);
                let outer = match (float, ty.as_ref()) {
                    (Some(place), Some(t)) => frame.types.insert(name.clone(), converted_type(t).unwrap_or(place).to_string()),
                    _ => frame.types.remove(name),
                };
                let mut ended = Ok(());
                for mut item in items {
                    if let Some(place) = float.filter(|_| iterable.becomes_float()) {
                        item = coerce_number(place, item, false)?;
                    }
                    let mut scope = HashMap::default();
                    scope.insert(name.clone(), item);
                    frame.scopes.push(scope);
                    let result = self.exec_block(frame, body);
                    frame.scopes.pop();
                    match result {
                        Ok(()) | Err(Flow::Continue) => {}
                        Err(Flow::Break) => break,
                        Err(other) => {
                            ended = Err(other);
                            break;
                        }
                    }
                }
                // A variable with the same name outside of the loop.
                match outer {
                    Some(t) => frame.types.insert(name.clone(), t),
                    None => frame.types.remove(name),
                };
                ended
            }
            StmtKind::Match(subject, arms) => {
                let value = self.eval(frame, subject)?;
                for arm in arms {
                    let mut hit = false;
                    let mut bound = HashMap::default();
                    for pattern in &arm.patterns {
                        hit = match pattern {
                            None => true,
                            Some(p) => match self.variant_test(frame, p, &value)? {
                                // `Shape::Circle(r)`: the names get the fields.
                                Some(Some(names)) => {
                                    bound = names;
                                    true
                                }
                                Some(None) => false,
                                None => {
                                    let candidate = self.eval(frame, p)?;
                                    values_equal(&value, &candidate)
                                }
                            },
                        };
                        if hit {
                            break;
                        }
                    }
                    if hit {
                        frame.scopes.push(bound);
                        let result = self.exec_block(frame, &arm.body);
                        frame.scopes.pop();
                        return result;
                    }
                }
                Ok(())
            }
            StmtKind::Guard(cond, body) => {
                if self.condition(frame, cond)? {
                    return Ok(());
                }
                self.exec_block(frame, body)?;
                fail("guard else block must leave the scope (return, break, continue or report)")
            }
            StmtKind::Try { body, catches } => {
                let depth = frame.scopes.len();
                match self.exec_block(frame, body) {
                    Err(Flow::Error(e)) => {
                        frame.scopes.truncate(depth);
                        for c in catches {
                            let bound = match &c.ty {
                                None => Some(Value::str(e.message.clone())),
                                // `catch (any e)`: everything, as it was reported.
                                Some(t) if t.base == "any" => Some(e.value.clone().unwrap_or_else(|| Value::str(e.message.clone()))),
                                Some(t) => {
                                    let path = type_path_expr(t, stmt.line);
                                    match (&e.value, self.eval(frame, &path)?) {
                                        (Some(v @ Value::Object(o)), Value::Type(info)) if inherits(&o.def, &info) => Some(v.clone()),
                                        _ => None,
                                    }
                                }
                            };
                            let Some(value) = bound else { continue };
                            let mut scope = HashMap::default();
                            if let Some(name) = &c.binding {
                                scope.insert(name.clone(), value);
                            }
                            frame.scopes.push(scope);
                            let result = self.exec_block(frame, &c.body);
                            frame.scopes.pop();
                            return result;
                        }
                        // No clause matches: the error goes on.
                        Err(Flow::Error(e))
                    }
                    other => other,
                }
            }
            // Blocks keep their defers (run_stmts); one reaching here has no block.
            StmtKind::Defer(_) => fail("'defer' belongs inside a function or a block { ... }"),
            StmtKind::Break => Err(Flow::Break),
            StmtKind::Continue => Err(Flow::Continue),
            StmtKind::Return(value) => {
                let v = match value {
                    Some(e) => self.eval(frame, e)?,
                    None => Value::Null,
                };
                Err(Flow::Return(v))
            }
        }
    }

    fn condition(&mut self, frame: &mut Frame, cond: &Expr) -> R<bool> {
        let v = self.eval(frame, cond)?;
        Ok(truthy(&v))
    }

    fn init_value(&mut self, frame: &mut Frame, ty: Option<&TypeName>, init: Option<&Expr>) -> R<Value> {
        // `typeof(x)` only matters to the checker: at run time it is `auto`.
        let ty = ty.filter(|t| !t.base.starts_with("typeof:"));
        match init {
            Some(e) => {
                let v = self.eval_typed(frame, e, ty)?;
                match ty.and_then(converted_type) {
                    Some(t) => coerce_number(t, v, is_literal(e)),
                    None => Ok(v),
                }
            }
            None => Ok(match ty {
                Some(t) => default_for(t),
                None => Value::Null,
            }),
        }
    }

    /// Target typing: an empty `{}` becomes a dictionary when the declared
    /// type is `dictionary<...>`.
    fn eval_typed(&mut self, frame: &mut Frame, e: &Expr, ty: Option<&TypeName>) -> R<Value> {
        if let ExprKind::Empty(literal) = &e.kind {
            match ty.map(|t| t.base.as_str()) {
                Some("dictionary") => return Ok(Value::dict(Vec::new())),
                Some("array") => return Ok(Value::array(Vec::new())),
                _ if literal.kind() == EmptyKind::Dictionary => return Ok(Value::dict(Vec::new())),
                _ => {}
            }
        }
        // `Box<number> b = {}` / `Player p = { Name = "Ada" }`: a `{ }` literal
        // creates the declared def.
        if let (Some(t), Some(fields)) = (ty, crate::types::TypeChecker::literal_fields(e)) {
            let t = if t.base == "optional" { t.args.first().unwrap_or(t) } else { t };
            let path = match t.base.split_once('.') {
                Some((alias, name)) => Expr {
                    kind: ExprKind::Member(Box::new(Expr { kind: ExprKind::Ident(alias.to_string()), line: e.line, site: None }), name.to_string()),
                    line: e.line, site: None,
                },
                None => Expr { kind: ExprKind::Ident(t.base.clone()), line: e.line, site: None },
            };
            let is_def = !matches!(t.base.as_str(), "array" | "dictionary" | "string" | "bool" | "number" | "float")
                && matches!(self.eval(frame, &path), Ok(Value::Type(_)));
            if is_def {
                return self.eval(frame, &Expr { kind: ExprKind::New(Box::new(path), fields), line: e.line, site: None });
            }
        }
        if let (ExprKind::ArrayLit(_), Some(t)) = (&e.kind, ty) {
            if t.base == "dictionary" {
                return fail("an array literal cannot initialize a dictionary");
            }
        }
        if let (ExprKind::DictLit(_), Some(t)) = (&e.kind, ty) {
            if t.base == "array" {
                return fail("a dictionary literal cannot initialize an array");
            }
        }
        self.eval(frame, e)
    }

    // ================================================================ expressions

    fn lookup(&self, frame: &Frame, name: &str) -> R<Value> {
        for scope in frame.scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return Ok(v.clone());
            }
        }
        if let Some(v) = frame.module.globals.borrow().get(name) {
            return Ok(v.clone());
        }
        if let Some(b) = Builtin::from_name(name) {
            return Ok(Value::Builtin(b));
        }
        fail(format!("'{}' is not defined", name))
    }

    fn assign_name(&self, frame: &mut Frame, name: &str, value: Value) -> R<()> {
        let found = frame.scopes.iter().rposition(|s| s.contains_key(name));
        let constant = match found {
            Some(i) => with_const_marker(name, |marker| frame.scopes[i].contains_key(marker)),
            None => frame.module.consts.borrow().contains(name),
        };
        if constant {
            return fail(format!("'{}' is a const and cannot change", name));
        }
        let value = if found.is_some() {
            match frame.types.get(name) {
                Some(t) => coerce_number(t, value, false)?,
                None => value,
            }
        } else {
            match frame.module.types.borrow().get(name) {
                Some(t) => coerce_number(t, value, false)?,
                None => value,
            }
        };
        if let Some(i) = found {
            if let Some(slot) = frame.scopes[i].get_mut(name) {
                *slot = value;
                return Ok(());
            }
        }
        let mut globals = frame.module.globals.borrow_mut();
        if let Some(slot) = globals.get_mut(name) {
            if matches!(slot, Value::Func(..) | Value::Type(_) | Value::EnumType(_) | Value::Module(_)) {
                return fail(format!("cannot assign to '{}'", name));
            }
            *slot = value;
            return Ok(());
        }
        fail(format!("'{}' is not defined", name))
    }

    /// A value that goes into a collection or an enum field: a whole number
    /// becomes a float where the type checker said so (see `ast::Site`).
    fn eval_placed(&mut self, frame: &mut Frame, e: &Expr) -> R<Value> {
        let v = self.eval(frame, e)?;
        Ok(match v {
            Value::Int(i) if e.becomes_float() => Value::Float(i as f64),
            v => v,
        })
    }

    fn eval(&mut self, frame: &mut Frame, e: &Expr) -> R<Value> {
        match &e.kind {
            ExprKind::Int(i) => Ok(Value::Int(*i)),
            ExprKind::Float(f) => Ok(Value::Float(*f)),
            ExprKind::Str(s) => Ok(Value::str(s.to_string())),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Null => Ok(Value::Null),
            ExprKind::Ident(name) => self.lookup(frame, name),
            ExprKind::This => match &frame.this {
                Some(o) => Ok(Value::Object(o.clone())),
                None => fail("'@this' used outside of a method"),
            },
            ExprKind::Member(base, name) => {
                let target = self.eval(frame, base)?;
                self.get_member(&target, name, frame.this.as_ref())
            }
            ExprKind::Scope(base, name) => match self.eval(frame, base)? {
                Value::EnumType(info) => match info.decl.variants.iter().position(|v| v.name == *name) {
                    Some(i) => {
                        let variant = &info.decl.variants[i];
                        if !variant.fields.is_empty() {
                            return fail(format!(
                                "enum variant {}::{} requires {} field(s); use {}::{}(...)",
                                info.decl.name, variant.name, variant.fields.len(), info.decl.name, variant.name
                            ));
                        }
                        Ok(Value::Enum(info.clone(), i, Vec::new()))
                    }
                    None => fail(format!("enum class {} has no member '{}'", info.decl.name, name)),
                },
                other => fail(format!("'::' needs an enum class, got {}", other.type_name())),
            },
            ExprKind::Index(base, index) => {
                let target = self.eval(frame, base)?;
                let key = self.eval(frame, index)?;
                get_index(&target, &key)
            }
            ExprKind::Call(callee, args) => self.call_expr(frame, callee, args),
            ExprKind::Unary(op, operand) => {
                let v = self.eval(frame, operand)?;
                if let (true, Value::Object(obj)) = (op == "-", &v) {
                    if let Some((decl, module)) = obj.def.methods.get("__neg").cloned() {
                        let label = format!("{}.operator -", obj.def.decl.name);
                        return self.call_function(&decl, module, Some(obj.clone()), Vec::new(), &label);
                    }
                }
                match (op.as_str(), v) {
                    ("not", v) => Ok(Value::Bool(!truthy(&v))),
                    ("-", Value::Int(i)) => Ok(Value::Int(i.wrapping_neg())),
                    ("-", Value::Float(f)) => Ok(Value::Float(-f)),
                    ("+", v @ (Value::Int(_) | Value::Float(_))) => Ok(v),
                    ("~", Value::Int(i)) => Ok(Value::Int(!i)),
                    (op, v) => fail(format!("operator '{}' cannot be applied to {}", op, v.type_name())),
                }
            }
            ExprKind::Postfix(op, target) => {
                let delta = if op == "++" { 1 } else { -1 };
                let mut old = Value::Null;
                self.update(frame, target, &mut |current| {
                    old = current.clone();
                    match current {
                        Value::Int(i) => Ok(Value::Int(i.wrapping_add(delta))),
                        Value::Float(f) => Ok(Value::Float(f + delta as f64)),
                        other => fail(format!("'{}' needs a number, got {}", op, other.type_name())),
                    }
                })?;
                Ok(old)
            }
            ExprKind::Binary(op, left, right) => {
                if op == "and" || op == "or" {
                    // `ctx and ctx.Ready`: an optional operand means "not null".
                    let l = truthy(&self.eval(frame, left)?);
                    if (op == "and" && !l) || (op == "or" && l) {
                        return Ok(Value::Bool(l));
                    }
                    let r = self.eval(frame, right)?;
                    return Ok(Value::Bool(truthy(&r)));
                }
                let l = self.eval(frame, left)?;
                let r = self.eval(frame, right)?;
                self.operate(op, l, r)
            }
            ExprKind::Assign(op, target, value) => {
                if op == "=" {
                    let v = self.eval_placed(frame, value)?;
                    self.store(frame, target, v.clone())?;
                    return Ok(v);
                }
                let rhs = self.eval(frame, value)?;
                let bin = &op[..op.len() - 1];
                // `position += step` on a def with `operator +`.
                let current = self.eval(frame, target)?;
                if matches!(current, Value::Object(_)) {
                    let v = self.operate(bin, current, rhs)?;
                    self.store(frame, target, v.clone())?;
                    return Ok(v);
                }
                let mut result = Value::Null;
                self.update(frame, target, &mut |current| {
                    let v = binary(bin, &current, &rhs)?;
                    result = v.clone();
                    Ok(v)
                })?;
                Ok(result)
            }
            ExprKind::Ternary(cond, yes, no) => {
                if self.condition(frame, cond)? {
                    self.eval(frame, yes)
                } else {
                    self.eval(frame, no)
                }
            }
            ExprKind::New(type_path, fields) => {
                let info = match self.eval(frame, type_path)? {
                    Value::Type(info) => info,
                    other => return fail(format!("'{{ }}' construction needs a def type, got {}", other.type_name())),
                };
                if info.decl.is_abstract {
                    return fail(format!("{} is abstract: create a def that inherits from it", info.decl.name));
                }
                let mut provided: Vec<Option<Value>> = vec![None; info.decl.fields.len()];
                for (name, expr) in fields {
                    let index = match info.field_index.get(name) {
                        Some(i) => *i,
                        None => return fail(format!("def {} has no field '{}'", info.decl.name, name)),
                    };
                    let ty = info.decl.fields[index].ty.clone();
                    let mut v = self.eval_typed(frame, expr, Some(&ty))?;
                    if let Some(t) = converted_type(&ty) {
                        v = coerce_number(t, v, is_literal(expr))?;
                    }
                    provided[index] = Some(v);
                }
                let mut values = Vec::with_capacity(provided.len());
                for (i, slot) in provided.into_iter().enumerate() {
                    let v = match slot {
                        Some(v) => v,
                        None => {
                            let field = &info.decl.fields[i];
                            match &field.default {
                                Some(expr) => {
                                    let mut def_frame = Frame::new(info.field_modules[i].clone(), None);
                                    let v = self.eval_typed(&mut def_frame, expr, Some(&field.ty))?;
                                    match converted_type(&field.ty) {
                                        Some(t) => coerce_number(t, v, is_literal(expr))?,
                                        None => v,
                                    }
                                }
                                None => default_for(&field.ty),
                            }
                        }
                    };
                    values.push(v);
                }
                Ok(Value::Object(tracked(Object { def: info, fields: RefCell::new(values) })))
            }
            ExprKind::ArrayLit(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval_placed(frame, item)?);
                }
                Ok(Value::array(values))
            }
            ExprKind::Empty(literal) => Ok(match literal.kind() {
                EmptyKind::Dictionary => Value::dict(Vec::new()),
                _ => Value::array(Vec::new()),
            }),
            ExprKind::DictLit(entries) => {
                let mut values: Dict<Value> = Dict::new(Vec::with_capacity(entries.len()));
                for (key, expr) in entries {
                    let k = match key {
                        DictKey::Name(n) => Value::str(n.clone()),
                        DictKey::Expr(k) => self.eval(frame, k)?,
                    };
                    let v = self.eval_placed(frame, expr)?;
                    if values.position(&k, values_equal).is_some() {
                        return fail(format!("duplicate dictionary key {}", to_text(&k)));
                    }
                    values.push(k, v);
                }
                Ok(Value::Dict(tracked(RefCell::new(values))))
            }
            ExprKind::TypedCollection(ty, args) => self.typed_collection(frame, ty, args),
            ExprKind::Lambda(decl) => {
                // Capture every visible local by value; objects stay shared.
                let mut captured = HashMap::default();
                for scope in &frame.scopes {
                    for (k, v) in scope {
                        captured.insert(k.clone(), v.clone());
                    }
                }
                Ok(Value::Closure(decl.clone(), frame.module.clone(), tracked(RefCell::new(captured)), frame.this.clone()))
            }
            ExprKind::Comptime(decl) => self.comptime(&frame.module.clone(), decl),
            ExprKind::Typed(ty, inner) => {
                let v = self.eval(frame, inner)?;
                self.check_type(frame, ty, v, is_literal(inner))
            }
            ExprKind::Is(inner, types, negate) => {
                let v = self.eval(frame, inner)?;
                let mut any = false;
                for ty in types {
                    if self.value_is(frame, ty, &v)? {
                        any = true;
                        break;
                    }
                }
                Ok(Value::Bool(any != *negate))
            }
        }
    }

    /// The value of a `comptime { }` block: computed once, without the
    /// variables around it, and kept.
    fn comptime(&mut self, module: &Rc<Module>, decl: &Rc<FnDecl>) -> R<Value> {
        let key = Rc::as_ptr(decl) as usize;
        if let Some(v) = COMPTIME.with(|c| c.borrow().get(&key).cloned()) {
            return Ok(v);
        }
        let captured = self.captured.take();
        let result = self.call_function(decl, module.clone(), None, Vec::new(), "comptime");
        self.captured = captured;
        let value = match result {
            Ok(v) => v,
            Err(Flow::Error(mut e)) => {
                e.message = format!("comptime failed: {}", e.message);
                if e.location.is_none() {
                    e.location = Some(format!("{}:{}", module.shown, decl.line));
                }
                return Err(Flow::Error(e));
            }
            Err(other) => return Err(other),
        };
        // Arrays of these are allowed too, frozen: every use shares the value.
        fn fixed(value: &Value) -> Result<(), String> {
            match value {
                Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Str(_) => Ok(()),
                Value::Array(items) => {
                    for item in items.borrow().iter() {
                        fixed(item)?;
                    }
                    crate::frozen::freeze(items);
                    Ok(())
                }
                other => Err(other.type_name()),
            }
        }
        if let Err(kind) = fixed(&value) {
            return Err(Flow::Error(RtError {
                message: format!("comptime failed: {}", crate::vm::comptime_kind_error(&kind)),
                location: Some(format!("{}:{}", module.shown, decl.line)),
                trace: Vec::new(),
                value: None,
            }));
        }
        COMPTIME.with(|c| c.borrow_mut().insert(key, value.clone()));
        Ok(value)
    }

    /// `(Type value)`: the value must have exactly this type; numbers are
    /// converted to sized types.
    /// `value:is<ty>`: built-in types by their kind (a sized number must fit,
    /// the items of `array<T>` must be T), defs with their heirs, enums.
    fn value_is(&mut self, frame: &mut Frame, ty: &TypeName, v: &Value) -> R<bool> {
        let name = ty.base.as_str();
        if stdlib::is_numeric_type(name) {
            let float = matches!(name, "float" | "f64" | "f32" | "f16");
            return Ok(match v {
                Value::Int(_) if !float => coerce_number(name, v.clone(), true).is_ok(),
                Value::Float(_) => float,
                _ => false,
            });
        }
        Ok(match name {
            "string" => matches!(v, Value::Str(_)),
            "bool" => matches!(v, Value::Bool(_)),
            "func" => matches!(v, Value::Func(..) | Value::Closure(..) | Value::Builtin(_)),
            "optional" => match (v, ty.args.first()) {
                (Value::Null, _) | (_, None) => true,
                (_, Some(t)) => self.value_is(frame, t, v)?,
            },
            "array" => match v {
                Value::Array(items) => {
                    let items = items.borrow().clone();
                    if let Some(t) = ty.args.first() {
                        for item in &items {
                            if !self.value_is(frame, t, item)? {
                                return Ok(false);
                            }
                        }
                    }
                    true
                }
                _ => false,
            },
            "dictionary" => match v {
                Value::Dict(d) => {
                    let entries: Vec<(Value, Value)> = d.borrow().iter().map(|(k, x)| (k.clone(), x.clone())).collect();
                    if let (Some(kt), Some(vt)) = (ty.args.first(), ty.args.get(1)) {
                        for (k, x) in &entries {
                            if !self.value_is(frame, kt, k)? || !self.value_is(frame, vt, x)? {
                                return Ok(false);
                            }
                        }
                    }
                    true
                }
                _ => false,
            },
            _ => {
                let declared = match name.split_once('.') {
                    Some((alias, member)) => match self.lookup(frame, alias)? {
                        Value::Module(m) => self.get_member(&Value::Module(m), member, None)?,
                        other => return fail(format!("'{}' is not a module, got {}", alias, other.type_name())),
                    },
                    None => self.lookup(frame, name)?,
                };
                match (&declared, v) {
                    (Value::Type(d), Value::Object(o)) => o.def.is_a(d),
                    (Value::EnumType(e), Value::Enum(ev, _, _)) => Rc::ptr_eq(e, ev),
                    // Interfaces (`def Named = { ... }`) are not tested.
                    (Value::Type(_) | Value::EnumType(_) | Value::Null, _) => false,
                    (other, _) => return fail(format!("'{}' is not a type, it is a {}", name, other.type_name())),
                }
            }
        })
    }

    fn check_type(&mut self, frame: &mut Frame, ty: &TypeName, v: Value, exact: bool) -> R<Value> {
        let name = ty.base.as_str();
        if stdlib::is_numeric_type(name) {
            return coerce_number(name, v, exact);
        }
        let ok = match name {
            "string" => matches!(v, Value::Str(_)),
            "bool" => matches!(v, Value::Bool(_)),
            "array" => matches!(v, Value::Array(_)),
            "dictionary" => matches!(v, Value::Dict(_)),
            _ => {
                let declared = match name.split_once('.') {
                    Some((alias, member)) => match self.lookup(frame, alias)? {
                        Value::Module(m) => self.get_member(&Value::Module(m), member, None)?,
                        other => return fail(format!("'{}' is not a module, got {}", alias, other.type_name())),
                    },
                    None => self.lookup(frame, name)?,
                };
                match (&declared, &v) {
                    (Value::Type(d), Value::Object(o)) => o.def.is_a(d),
                    (Value::EnumType(e), Value::Enum(ev, _, _)) => Rc::ptr_eq(e, ev),
                    (Value::Type(_), _) | (Value::EnumType(_), _) => false,
                    (Value::Null, _) => true, // `def Name = ...` structural types are not checked yet
                    (other, _) => return fail(format!("'{}' is not a type, it is a {}", name, other.type_name())),
                }
            }
        };
        if ok {
            Ok(v)
        } else {
            fail(format!("expected {}, got {} ({})", ty.render(), v.type_name(), to_text(&v)))
        }
    }

    fn typed_collection(&mut self, frame: &mut Frame, ty: &TypeName, args: &[Expr]) -> R<Value> {
        let single_literal = args.len() == 1 && matches!(args[0].kind, ExprKind::Empty(_) | ExprKind::ArrayLit(_) | ExprKind::DictLit(_));
        match ty.base.as_str() {
            "array" => {
                if single_literal {
                    return self.eval_typed(frame, &args[0], Some(ty));
                }
                let mut values = Vec::with_capacity(args.len());
                for a in args {
                    values.push(self.eval_placed(frame, a)?);
                }
                Ok(Value::array(values))
            }
            "dictionary" => {
                if args.is_empty() {
                    return Ok(Value::dict(Vec::new()));
                }
                if args.len() == 1 {
                    return match self.eval_typed(frame, &args[0], Some(ty))? {
                        Value::Dict(d) => Ok(Value::dict(d.borrow().clone())),
                        other => fail(format!("dictionary<...>() needs a dictionary, got {}", other.type_name())),
                    };
                }
                fail("dictionary<...>() takes one dictionary literal")
            }
            other => fail(format!("'{}<...>(...)' is not a collection constructor", other)),
        }
    }

    fn get_member(&self, target: &Value, name: &str, caller_this: Option<&Rc<Object>>) -> R<Value> {
        match target {
            Value::Object(o) => match o.def.field_index.get(name) {
                Some(i) => {
                    // Check visibility: private fields only accessible from same def or subclass.
                    let field = &o.def.decl.fields[*i];
                    if field.visibility == Visibility::Private {
                        let allowed = caller_this.map_or(false, |ct| ct.def.is_a(&o.def));
                        if !allowed {
                            return fail(format!("field '{}' is private in {}", name, o.def.decl.name));
                        }
                    }
                    Ok(o.fields.borrow()[*i].clone())
                }
                None if o.def.methods.contains_key(name) => {
                    let (method_decl, _) = &o.def.methods[name];
                    if method_decl.visibility == Visibility::Private {
                        let allowed = caller_this.map_or(false, |ct| ct.def.is_a(&o.def));
                        if !allowed {
                            return fail(format!("method '{}' is private in {}", name, o.def.decl.name));
                        }
                    }
                    fail(format!("method '{}' must be called: {}.{}(...)", name, o.def.decl.name, name))
                }
                None => fail(format!("{} has no field '{}'", o.def.decl.name, name)),
            },
            Value::Module(m) => {
                let globals = m.globals.borrow();
                match globals.get(name) {
                    Some(v) if m.exports.borrow().contains(name) => Ok(v.clone()),
                    found => {
                        // Members of the table the module returned.
                        if let Some(ret) = m.returned.borrow().as_ref() {
                            match ret {
                                Value::Dict(d) => {
                                    if let Some((_, v)) = d.borrow().iter().find(|(k, _)| matches!(k, Value::Str(s) if s.text == name)) {
                                        return Ok(v.clone());
                                    }
                                }
                                Value::Object(_) => {
                                    if let Ok(v) = self.get_member(ret, name, None) {
                                        return Ok(v);
                                    }
                                }
                                _ => {}
                            }
                        }
                        match found {
                            Some(_) => fail(format!("'{}' is not exported by module {}", name, m.name)),
                            None => fail(format!("module {} has no member '{}'", m.name, name)),
                        }
                    }
                }
            }
            other => fail(format!("{} has no member '{}'", other.type_name(), name)),
        }
    }

    /// Writes `value` to an assignable expression.
    fn store(&mut self, frame: &mut Frame, target: &Expr, value: Value) -> R<()> {
        match &target.kind {
            ExprKind::Ident(name) => self.assign_name(frame, name, value),
            ExprKind::Member(base, name) => {
                let obj = self.eval(frame, base)?;
                set_member(&obj, name, value, frame.this.as_ref())
            }
            ExprKind::Index(base, index) => {
                let container = self.eval(frame, base)?;
                let key = self.eval(frame, index)?;
                set_index(&container, key, value)
            }
            _ => fail("left side of '=' is not assignable"),
        }
    }

    /// Read-modify-write for `+=`, `++` and friends. The container and key are
    /// evaluated once.
    fn update(&mut self, frame: &mut Frame, target: &Expr, f: &mut dyn FnMut(Value) -> R<Value>) -> R<()> {
        match &target.kind {
            ExprKind::Ident(name) => {
                let current = self.lookup(frame, name)?;
                let next = f(current)?;
                self.assign_name(frame, name, next)
            }
            ExprKind::Member(base, name) => {
                let obj = self.eval(frame, base)?;
                let current = self.get_member(&obj, name, frame.this.as_ref())?;
                let next = f(current)?;
                set_member(&obj, name, next, frame.this.as_ref())
            }
            ExprKind::Index(base, index) => {
                let container = self.eval(frame, base)?;
                let key = self.eval(frame, index)?;
                let current = get_index(&container, &key)?;
                let next = f(current)?;
                set_index(&container, key, next)
            }
            _ => fail("left side of the assignment is not assignable"),
        }
    }

    // ================================================================ calls

    fn call_expr(&mut self, frame: &mut Frame, callee: &Expr, arg_exprs: &[Expr]) -> R<Value> {
        // Enum variant construction: Enum::Variant(args)
        if let ExprKind::Scope(base, vname) = &callee.kind {
            if let Ok(Value::EnumType(info)) = self.eval(frame, base) {
                if let Some(i) = info.decl.variants.iter().position(|v| v.name == *vname) {
                    let variant = &info.decl.variants[i];
                    let args = self.eval_args(frame, arg_exprs)?;
                    if args.len() != variant.fields.len() {
                        return fail(format!(
                            "enum variant {}::{} expects {} field(s), got {}",
                            info.decl.name, variant.name, variant.fields.len(), args.len()
                        ));
                    }
                    return Ok(Value::Enum(info, i, args));
                }
            }
        }
        // Method call: obj.Method(...)
        if let ExprKind::Member(base, name) = &callee.kind {
            let target = self.eval(frame, base)?;
            if let Value::Object(obj) = &target {
                if let Some((method, module)) = obj.def.methods.get(name).cloned() {
                    let args = self.eval_args(frame, arg_exprs)?;
                    let label = format!("{}.{}", obj.def.decl.name, method.name);
                    return self.call_function(&method, module, Some(obj.clone()), args, &label);
                }
            }
            let f = self.get_member(&target, name, frame.this.as_ref())?;
            let args = self.eval_args(frame, arg_exprs)?;
            return self.call_value(f, args);
        }
        let f = self.eval(frame, callee)?;
        let args = self.eval_args(frame, arg_exprs)?;
        self.call_value(f, args)
    }

    fn eval_args(&mut self, frame: &mut Frame, arg_exprs: &[Expr]) -> R<Vec<Value>> {
        let mut args = Vec::with_capacity(arg_exprs.len());
        for a in arg_exprs {
            args.push(self.eval_placed(frame, a)?);
        }
        Ok(args)
    }

    fn call_value(&mut self, f: Value, args: Vec<Value>) -> R<Value> {
        match f {
            Value::Func(decl, module) => {
                let label = format!("{}.{}", module.name, decl.name);
                self.call_function(&decl, module, None, args, &label)
            }
            Value::Builtin(b) => self.call_builtin(b, args),
            Value::Closure(decl, module, captured, this) => {
                self.captured = Some(captured);
                self.call_function(&decl, module, this, args, "lambda")
            }
            // `link "./make.clp" as Make` + `Make()`: the module returned a function.
            Value::Module(m) => {
                let returned = m.returned.borrow().clone();
                match returned {
                    Some(f @ (Value::Func(..) | Value::Closure(..) | Value::Builtin(_))) => self.call_value(f, args),
                    Some(other) => fail(format!("module {} returned {}, which is not callable", m.name, other.type_name())),
                    None => fail(format!(
                        "module {} is not callable: call one of its exports (Alias.Name(...)), or end the file with return func (...) -> T {{ ... }}",
                        m.name
                    )),
                }
            }
            Value::Type(info) => fail(format!("use '{} {{ Field = value }}' to construct a def", info.decl.name)),
            other => fail(format!("{} is not callable", other.type_name())),
        }
    }

    /// `a + b` where `a` is an object whose def defines the operator (`b` for
    /// `>` and `<=`, which swap the sides). Without one, plain arithmetic.
    fn operate(&mut self, op: &str, l: Value, r: Value) -> R<Value> {
        let null_check = (op == "==" || op == "!=") && (matches!(l, Value::Null) || matches!(r, Value::Null));
        if let (Some((method, swap, negate)), false) = (crate::parse::operator_call(op), null_check) {
            let (receiver, argument) = if swap { (&r, &l) } else { (&l, &r) };
            if let Value::Object(obj) = receiver {
                if let Some((decl, module)) = obj.def.methods.get(method).cloned() {
                    let label = format!("{}.operator {}", obj.def.decl.name, op);
                    let v = self.call_function(&decl, module, Some(obj.clone()), vec![argument.clone()], &label)?;
                    return Ok(if negate { Value::Bool(!truthy(&v)) } else { v });
                }
            }
        }
        binary(op, &l, &r)
    }

    pub(crate) fn call_function(
        &mut self,
        decl: &Rc<FnDecl>,
        module: Rc<Module>,
        this: Option<Rc<Object>>,
        args: Vec<Value>,
        label: &str,
    ) -> R<Value> {
        if args.len() != decl.params.len() {
            return fail(format!(
                "{} expects {} argument(s), got {}",
                label,
                decl.params.len(),
                args.len()
            ));
        }
        if let Some(lib) = &decl.ext {
            return self.call_extern(decl, &module, lib, args, label);
        }
        if self.depth >= MAX_CALL_DEPTH {
            return fail(format!("call depth limit ({}) exceeded in {}", MAX_CALL_DEPTH, label));
        }
        let debugging = self.debug.is_some();
        if debugging {
            self.call_stack.push((label.to_string(), module.shown.clone(), decl.line));
        }
        let mut frame = Frame::new(module, this);
        let env = self.captured.take();
        if let Some(captured) = &env {
            for (name, value) in captured.borrow().iter() {
                frame.scopes[0].insert(name.clone(), value.clone());
            }
            frame.scopes.push(HashMap::default());
        }
        let params_scope = frame.scopes.len() - 1;
        for (i, (name, mut value)) in decl.params.iter().zip(args).enumerate() {
            if let Some((ty, place)) = decl.param_types.get(i).and_then(|t| Some((t, float_place(t)?))) {
                value = coerce_number(place, value, false)?;
                frame.types.insert(name.clone(), converted_type(ty).unwrap_or(place).to_string());
            }
            frame.scopes[params_scope].insert(name.clone(), value);
        }
        self.depth += 1;
        let result = match self.run_stmts(&mut frame, &decl.body) {
            Ok(()) => Ok(Value::Null),
            Err(Flow::Return(v)) => match float_place(&decl.ret) {
                Some(place) => coerce_number(place, v, false),
                None => Ok(v),
            },
            Err(Flow::Error(mut e)) => {
                e.trace.push(format!("{} ({}:{})", label, frame.module.shown, decl.line));
                Err(Flow::Error(e))
            }
            Err(_) => fail(format!("'break' or 'continue' outside of a loop in {}", label)),
        };
        self.depth -= 1;
        if debugging {
            self.call_stack.pop();
        }
        if let Some(captured) = env {
            // Keep what the call changed for the lambda's next call.
            let mut vars = captured.borrow_mut();
            for (name, value) in frame.scopes[0].drain() {
                if let Some(slot) = vars.get_mut(&name) {
                    *slot = value;
                }
            }
        }
        result
    }

    fn call_builtin(&mut self, b: Builtin, args: Vec<Value>) -> R<Value> {
        let arity = |n: usize, name: &str| -> R<()> {
            if args.len() != n {
                return fail(format!("{} expects {} argument(s), got {}", name, n, args.len()));
            }
            Ok(())
        };
        match b {
            Builtin::Post => {
                arity(1, "post")?;
                stdlib::write_out(&format!("{}\n", to_text(&args[0])), false);
                Ok(Value::Null)
            }
            Builtin::Warn => {
                arity(1, "warn")?;
                stdlib::write_out(&format!("warning: {}\n", to_text(&args[0])), true);
                Ok(Value::Null)
            }
            Builtin::Report => {
                arity(1, "report")?;
                match &args[0] {
                    v @ Value::Object(_) => Err(Flow::Error(RtError {
                        message: error_text(v),
                        location: None,
                        trace: Vec::new(),
                        value: Some(v.clone()),
                    })),
                    v => fail(to_text(v)),
                }
            }
            Builtin::Len => {
                arity(1, "len")?;
                Ok(Value::Int(match &args[0] {
                    Value::Str(s) => s.char_len() as i64,
                    Value::Array(a) => a.borrow().len() as i64,
                    Value::Dict(d) => d.borrow().len() as i64,
                    other => return fail(format!("len() needs a string or collection, got {}", other.type_name())),
                }))
            }
            Builtin::Freeze | Builtin::Unfreeze | Builtin::IsFreeze => {
                let name = match b {
                    Builtin::Freeze => "freeze",
                    Builtin::Unfreeze => "unfreeze",
                    _ => "isfreeze",
                };
                arity(1, name)?;
                let v = args[0].clone();
                let frozen = match &v {
                    Value::Array(rc) => apply_freeze(b, rc),
                    Value::Dict(rc) => apply_freeze(b, rc),
                    Value::Object(rc) => apply_freeze(b, rc),
                    other => return fail(format!("{}() needs an array, a dictionary or an object, got {}", name, other.type_name())),
                };
                Ok(if matches!(b, Builtin::IsFreeze) { Value::Bool(frozen) } else { v })
            }
            Builtin::Assert => {
                arity(2, "assert")?;
                if truthy(&args[0]) {
                    Ok(Value::Null)
                } else {
                    fail(format!("assertion failed: {}", to_text(&args[1])))
                }
            }
            Builtin::AssertEqual => {
                arity(2, "assertEqual")?;
                if same_for_tests(&args[0], &args[1]) {
                    Ok(Value::Null)
                } else {
                    fail(stdlib::assert_equal_message(&shown_for_tests(&args[1]), &shown_for_tests(&args[0])))
                }
            }
            Builtin::Push => {
                if args.len() < 2 {
                    return fail("push expects an array and at least one value");
                }
                writable(&args[0])?;
                match &args[0] {
                    Value::Array(a) => {
                        a.borrow_mut().extend(args[1..].iter().cloned());
                        Ok(Value::Null)
                    }
                    other => fail(format!("push() needs an array, got {}", other.type_name())),
                }
            }
            Builtin::Pop => {
                arity(1, "pop")?;
                writable(&args[0])?;
                match &args[0] {
                    Value::Array(a) => match a.borrow_mut().pop() {
                        Some(v) => Ok(v),
                        None => fail("pop() on an empty array"),
                    },
                    other => fail(format!("pop() needs an array, got {}", other.type_name())),
                }
            }
            Builtin::Insert => {
                arity(3, "insert")?;
                writable(&args[0])?;
                match (&args[0], &args[1]) {
                    (Value::Array(a), Value::Int(i)) => {
                        let mut items = a.borrow_mut();
                        if *i < 0 || *i as usize > items.len() {
                            return fail(format!("insert index {} is out of range (length {})", i, items.len()));
                        }
                        items.insert(*i as usize, args[2].clone());
                        Ok(Value::Null)
                    }
                    _ => fail("insert() expects (array, number, value)"),
                }
            }
            Builtin::Remove => {
                arity(2, "remove")?;
                writable(&args[0])?;
                match (&args[0], &args[1]) {
                    (Value::Array(a), Value::Int(i)) => {
                        let mut items = a.borrow_mut();
                        if *i < 0 || *i as usize >= items.len() {
                            return fail(format!("remove index {} is out of range (length {})", i, items.len()));
                        }
                        Ok(items.remove(*i as usize))
                    }
                    (Value::Dict(d), key) => {
                        let mut entries = d.borrow_mut();
                        match entries.position(key, values_equal) {
                            Some(p) => Ok(entries.remove_at(p).1),
                            None => fail(format!("key {} not found", to_text(key))),
                        }
                    }
                    _ => fail("remove() expects (array, number) or (dictionary, key)"),
                }
            }
            Builtin::Find => {
                arity(2, "find")?;
                match (&args[0], &args[1]) {
                    (Value::Array(a), needle) => Ok(Value::Int(
                        a.borrow().iter().position(|v| values_equal(v, needle)).map(|p| p as i64).unwrap_or(-1),
                    )),
                    (Value::Str(s), Value::Str(needle)) => Ok(Value::Int(match s.text.find(&needle.text) {
                        Some(byte) => s.text[..byte].chars().count() as i64,
                        None => -1,
                    })),
                    (Value::Dict(d), key) => Ok(Value::Bool(d.borrow().position(key, values_equal).is_some())),
                    _ => fail("find() expects (array, value), (string, string) or (dictionary, key)"),
                }
            }
            Builtin::Sort if args.len() == 2 => {
                writable(&args[0])?;
                let Value::Array(a) = &args[0] else {
                    return fail(format!("sort() needs an array, got {}", args[0].type_name()));
                };
                let items = a.borrow().clone();
                let sorted = stdlib::sort_with(&items, &mut |x: &Value, y: &Value| match self.call_value(args[1].clone(), vec![x.clone(), y.clone()])? {
                    Value::Bool(first) => Ok(first),
                    other => fail(format!("the function given to sort() must return a bool, got {}", other.type_name())),
                })?;
                *a.borrow_mut() = sorted;
                Ok(Value::Null)
            }
            Builtin::Sort => {
                arity(1, "sort")?;
                writable(&args[0])?;
                match &args[0] {
                    Value::Array(a) => {
                        let mut items = a.borrow_mut();
                        let mut error = None;
                        items.sort_by(|x, y| match (as_float(x), as_float(y)) {
                            (Some(a), Some(b)) if a.is_nan() || b.is_nan() => stdlib::sort_floats(a, b),
                            _ => match compare(x, y) {
                            Ok(o) => o,
                            Err(_) => {
                                error = Some(());
                                std::cmp::Ordering::Equal
                            }
                            },
                        });
                        if error.is_some() {
                            return fail("sort() needs an array of numbers or of strings");
                        }
                        Ok(Value::Null)
                    }
                    other => fail(format!("sort() needs an array, got {}", other.type_name())),
                }
            }
            Builtin::Args => {
                arity(0, "args")?;
                Ok(Value::array(self.args.iter().map(|a| Value::str(a.clone())).collect()))
            }
            Builtin::Native(module, member) => {
                let mut others = Vec::new();
                let converted: Vec<SVal> = args.iter().map(|v| to_sval(v, &mut others)).collect();
                match stdlib::call(module, member, &converted) {
                    Ok(result) => Ok(from_sval(result, &others)),
                    Err(message) => fail(message),
                }
            }
        }
    }
}

// ==================================================================== helpers

/// `link @clpp.math as Math` and the other standard modules.
fn native_module(name: &str) -> Option<Rc<Module>> {
    let (key, short) = stdlib::module_alias(name)?;
    let module = Module {
        name: short.into(),
        path: PathBuf::from(name),
        shown: name.into(),
        globals: RefCell::new(HashMap::default()),
        exports: RefCell::new(HashSet::new()),
        types: RefCell::new(HashMap::default()),
        consts: RefCell::new(HashSet::new()),
        returned: RefCell::new(None),
    };
    for (m, member, signature, _) in stdlib::members(key) {
        let value = if stdlib::is_constant(signature) {
            match stdlib::call(m, member, &[]) {
                Ok(v) => from_sval(v, &[]),
                Err(_) => Value::Null,
            }
        } else {
            Value::Builtin(Builtin::Native(m, member))
        };
        module.globals.borrow_mut().insert(member.to_string(), value);
        module.exports.borrow_mut().insert(member.to_string());
    }
    Some(Rc::new(module))
}

/// Interpreter value -> stdlib value. Objects and enums are kept in `others`.
fn to_sval(v: &Value, others: &mut Vec<Value>) -> SVal {
    match v {
        Value::Null => SVal::Null,
        Value::Bool(b) => SVal::Bool(*b),
        Value::Int(i) => SVal::Int(*i),
        Value::Float(f) => SVal::Float(*f),
        Value::Str(s) => SVal::Str(s.text.clone()),
        Value::Array(items) => SVal::List(items.borrow().iter().map(|x| to_sval(x, others)).collect()),
        Value::Dict(entries) => SVal::Map(entries.borrow().iter().map(|(k, x)| (to_sval(k, others), to_sval(x, others))).collect()),
        other => {
            let id = match others.iter().position(|o| values_equal(o, other)) {
                Some(i) => i,
                None => {
                    others.push(other.clone());
                    others.len() - 1
                }
            };
            SVal::Other(id, to_text(other))
        }
    }
}

fn from_sval(v: SVal, others: &[Value]) -> Value {
    match v {
        SVal::Null => Value::Null,
        SVal::Bool(b) => Value::Bool(b),
        SVal::Int(i) => Value::Int(i),
        SVal::Float(f) => Value::Float(f),
        SVal::Str(s) => Value::str(s),
        SVal::List(items) => Value::array(items.into_iter().map(|x| from_sval(x, others)).collect()),
        SVal::Map(entries) => Value::dict(entries.into_iter().map(|(k, x)| (from_sval(k, others), from_sval(x, others))).collect()),
        SVal::Other(id, _) => others.get(id).cloned().unwrap_or(Value::Null),
    }
}

fn is_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) => true,
        ExprKind::Unary(op, inner) => op == "-" && matches!(inner.kind, ExprKind::Int(_) | ExprKind::Float(_)),
        _ => false,
    }
}

/// The type a stored value is converted to: a numeric type, or "float?".
fn converted_type(ty: &TypeName) -> Option<&str> {
    if stdlib::is_numeric_type(&ty.base) {
        return Some(&ty.base);
    }
    float_place(ty)
}

/// Converts a value to a sized numeric type (see stdlib::coerce).
fn coerce_number(type_name: &str, v: Value, exact: bool) -> R<Value> {
    if type_name == "float?" {
        return Ok(match v {
            Value::Int(i) => Value::Float(i as f64),
            v => v,
        });
    }
    let s = match &v {
        Value::Int(i) => SVal::Int(*i),
        Value::Float(f) => SVal::Float(*f),
        other => return fail(format!("{} needs a number, got {}", type_name, other.type_name())),
    };
    match stdlib::coerce(type_name, &s, exact) {
        Ok(SVal::Int(i)) => Ok(Value::Int(i)),
        Ok(SVal::Float(f)) => Ok(Value::Float(f)),
        Ok(_) => Ok(v),
        Err(m) => fail(m),
    }
}

/// A runtime, lexer or parser error with the source line and a suggestion.
fn render_error(e: &RtError) -> String {
    use crate::diag;
    let read = |file: &str| crate::stdlib::read_file(Path::new(file)).ok();
    if let Some(location) = &e.location {
        if let Some((file, line)) = location.rsplit_once(':') {
            if let Ok(line) = line.parse::<usize>() {
                // Lexer/parser messages carry their own column.
                if let Some(mut located) = diag::from_located(&e.message) {
                    located.trace = e.trace.clone();
                    let source = read(&located.file);
                    return diag::render(&located, source.as_deref());
                }
                let report = diag::Report {
                    severity: "error",
                    message: e.message.clone(),
                    file: file.to_string(),
                    line,
                    col: 0,
                    len: 0,
                    help: None,
                    trace: e.trace.clone(),
                };
                return diag::render(&report, read(file).as_deref());
            }
        }
    }
    if let Some(mut located) = diag::from_located(&e.message) {
        located.trace = e.trace.clone();
        let source = read(&located.file);
        return diag::render(&located, source.as_deref());
    }
    e.render()
}

fn shown_path(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(text)
}

fn locate(flow: Flow, file: &str, line: usize) -> Flow {
    match flow {
        Flow::Error(mut e) => {
            if e.location.is_none() {
                e.location = Some(format!("{}:{}", file, line));
            }
            Flow::Error(e)
        }
        other => other,
    }
}

fn default_for(ty: &TypeName) -> Value {
    match ty.base.as_str() {
        "number" | "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" => Value::Int(0),
        "float" | "f32" | "f64" => Value::Float(0.0),
        "string" => Value::str(""),
        "bool" => Value::Bool(false),
        "array" => Value::array(Vec::new()),
        "dictionary" => Value::dict(Vec::new()),
        _ => Value::Null,
    }
}

fn set_member(obj: &Value, name: &str, value: Value, caller_this: Option<&Rc<Object>>) -> R<()> {
    writable(obj)?;
    if let Value::Object(o) = obj {
        if o.def.decl.is_value {
            return fail(format!("{} is a value def: its fields cannot change; create a new {} instead", o.def.decl.name, o.def.decl.name));
        }
    }
    match obj {
        Value::Object(o) => match o.def.field_index.get(name) {
            Some(i) => {
                let field = &o.def.decl.fields[*i];
                if field.visibility == Visibility::Private {
                    let allowed = caller_this.map_or(false, |ct| ct.def.is_a(&o.def));
                    if !allowed {
                        return fail(format!("field '{}' is private in {}", name, o.def.decl.name));
                    }
                }
                let value = match converted_type(&field.ty) {
                    Some(ty) => coerce_number(ty, value, false)?,
                    None => value,
                };
                o.fields.borrow_mut()[*i] = value;
                Ok(())
            }
            None => fail(format!("{} has no field '{}'", o.def.decl.name, name)),
        },
        Value::Module(m) => fail(format!("cannot assign to '{}' of module {}", name, m.name)),
        other => fail(format!("cannot set field '{}' on {}", name, other.type_name())),
    }
}

fn index_of(i: i64, len: usize) -> R<usize> {
    if i < 0 || i as usize >= len {
        return fail(format!("index {} is out of range (length {})", i, len));
    }
    Ok(i as usize)
}

fn range_of(a: i64, b: i64, len: usize) -> R<(usize, usize)> {
    if a < 0 || b < a || b as usize > len {
        return fail(format!("range {} .. {} is out of bounds (length {})", a, b, len));
    }
    Ok((a as usize, b as usize))
}

fn get_index(target: &Value, key: &Value) -> R<Value> {
    match (target, key) {
        (Value::Array(a), Value::Int(i)) => {
            let items = a.borrow();
            Ok(items[index_of(*i, items.len())?].clone())
        }
        (Value::Array(a), Value::Range(x, y)) => {
            let items = a.borrow();
            let (s, e) = range_of(*x, *y, items.len())?;
            Ok(Value::array(items[s..e].to_vec()))
        }
        (Value::Str(s), Value::Int(i)) => {
            let n = s.char_len();
            let i = index_of(*i, n)?;
            Ok(Value::str(s.slice(i, i + 1)))
        }
        (Value::Str(s), Value::Range(x, y)) => {
            let (a, b) = range_of(*x, *y, s.char_len())?;
            Ok(Value::str(s.slice(a, b)))
        }
        (Value::Dict(d), key) => match d.borrow().get(key, values_equal) {
            Some(v) => Ok(v.clone()),
            None => fail(format!("key {} not found in dictionary", to_text(key))),
        },
        (t, k) => fail(format!("cannot index {} with {}", t.type_name(), k.type_name())),
    }
}

fn set_index(target: &Value, key: Value, value: Value) -> R<()> {
    writable(target)?;
    match (target, &key) {
        (Value::Array(a), Value::Int(i)) => {
            let mut items = a.borrow_mut();
            let idx = index_of(*i, items.len())?;
            items[idx] = value;
            Ok(())
        }
        (Value::Dict(d), _) => {
            d.borrow_mut().set(key, value, values_equal);
            Ok(())
        }
        (Value::Str(_), _) => fail("strings are immutable"),
        (t, k) => fail(format!("cannot index {} with {}", t.type_name(), k.type_name())),
    }
}

fn compare(a: &Value, b: &Value) -> R<std::cmp::Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(x.cmp(y)),
        (Value::Str(x), Value::Str(y)) => Ok(x.text.cmp(&y.text)),
        _ => {
            let (x, y) = match (as_float(a), as_float(b)) {
                (Some(x), Some(y)) => (x, y),
                _ => return fail(format!("cannot compare {} with {}", a.type_name(), b.type_name())),
            };
            Ok(x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal))
        }
    }
}

fn any_nan(a: &Value, b: &Value) -> bool {
    matches!(a, Value::Float(x) if x.is_nan()) || matches!(b, Value::Float(x) if x.is_nan())
}

fn as_float(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn binary(op: &str, l: &Value, r: &Value) -> R<Value> {
    use std::cmp::Ordering::*;
    match op {
        ".:" => Ok(Value::str(to_text(l) + &to_text(r))),
        "==" => Ok(Value::Bool(values_equal(l, r))),
        "!=" => Ok(Value::Bool(!values_equal(l, r))),
        "<" => Ok(Value::Bool(compare(l, r)? == Less)),
        // NaN is neither smaller, equal nor greater than anything.
        "<=" => Ok(Value::Bool(compare(l, r)? != Greater && !any_nan(l, r))),
        ">" => Ok(Value::Bool(compare(l, r)? == Greater)),
        ">=" => Ok(Value::Bool(compare(l, r)? != Less && !any_nan(l, r))),
        ".." => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Range(*a, *b)),
            _ => fail("'..' needs two numbers"),
        },
        "+" | "-" | "*" | "/" | "%" => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(match op {
                "+" => a.wrapping_add(*b),
                "-" => a.wrapping_sub(*b),
                "*" => a.wrapping_mul(*b),
                "/" => {
                    if *b == 0 {
                        return fail("division by zero");
                    }
                    a.wrapping_div(*b)
                }
                _ => {
                    if *b == 0 {
                        return fail("division by zero");
                    }
                    a.wrapping_rem(*b)
                }
            })),
            (Value::Str(_), _) | (_, Value::Str(_)) if op == "+" => {
                fail("'+' does not join text, use '.:'")
            }
            _ => match (as_float(l), as_float(r)) {
                (Some(a), Some(b)) => Ok(Value::Float(match op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    _ => a % b,
                })),
                _ => fail(format!("operator '{}' cannot be applied to {} and {}", op, l.type_name(), r.type_name())),
            },
        },
        "&" | "|" | "^" | "shl" | "shr" => match (l, r) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(match op {
                "&" => a & b,
                "|" => a | b,
                "^" => a ^ b,
                "shl" => a.wrapping_shl(*b as u32),
                _ => a.wrapping_shr(*b as u32),
            })),
            _ => fail(format!("operator '{}' needs two numbers", op)),
        },
        other => fail(format!("unknown operator '{}'", other)),
    }
}

/// Key stored in a scope next to a local declared with `const`.
/// A value used as a condition: `null` is false, a bool is itself, and
/// anything else (an optional that holds a value) is true. The checker only
/// lets bools and optionals reach a condition.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        _ => true,
    }
}

/// Fails when the value was frozen with freeze().
fn writable(v: &Value) -> R<()> {
    let frozen = match v {
        Value::Array(rc) => crate::frozen::is_frozen(rc).then_some("array"),
        Value::Dict(rc) => crate::frozen::is_frozen(rc).then_some("dictionary"),
        Value::Object(rc) => crate::frozen::is_frozen(rc).then(|| "object"),
        _ => None,
    };
    match frozen {
        Some(what) => fail(crate::frozen::error(what)),
        None => Ok(()),
    }
}

/// freeze/unfreeze/isfreeze on one container; returns whether it is frozen.
fn apply_freeze<T: 'static>(b: Builtin, rc: &Rc<T>) -> bool {
    match b {
        Builtin::Freeze => crate::frozen::freeze(rc),
        Builtin::Unfreeze => crate::frozen::unfreeze(rc),
        _ => {}
    }
    crate::frozen::is_frozen(rc)
}

fn const_marker(name: &str) -> String {
    format!("\0const:{}", name)
}

thread_local! {
    static MARKER: RefCell<String> = RefCell::new(String::new());
}

/// `f(&const_marker(name))` without making a new text each time.
fn with_const_marker<T>(name: &str, f: impl FnOnce(&str) -> T) -> T {
    MARKER.with(|m| {
        let mut m = m.borrow_mut();
        m.clear();
        m.push_str("\0const:");
        m.push_str(name);
        f(&m)
    })
}

#[cfg(test)]
mod cycle_tests {
    use super::*;

    #[test]
    fn objects_that_only_reference_each_other_are_freed() {
        collect_cycles();
        let before = live_containers();
        {
            let a = Value::array(Vec::new());
            let b = Value::array(vec![a.clone()]);
            if let Value::Array(rc) = &a {
                rc.borrow_mut().push(b.clone());
            }
            // A cycle reachable from a variable stays.
            assert_eq!(collect_cycles(), 0);
            assert_eq!(live_containers(), before + 2);
        }
        // Unreachable now: only the two arrays keep each other alive.
        assert_eq!(collect_cycles(), 2);
        assert_eq!(live_containers(), before);
    }

    #[test]
    fn a_self_referencing_dictionary_and_a_kept_array_inside_it() {
        collect_cycles();
        let before = live_containers();
        let kept = Value::array(Vec::new());
        {
            let d = Value::dict(Vec::new());
            if let Value::Dict(rc) = &d {
                rc.borrow_mut().push(Value::str("self"), d.clone());
                rc.borrow_mut().push(Value::str("kept"), kept.clone());
            }
        }
        assert_eq!(collect_cycles(), 1);
        // `kept` is still used here, so it survives.
        assert_eq!(live_containers(), before + 1);
        drop(kept);
    }
}

/// `NotFound` or `NotFound: <Message field>`: how an error object reads.
fn error_text(v: &Value) -> String {
    match v {
        Value::Object(o) => {
            let message = o.def.field_index.get("Message").map(|i| o.fields.borrow()[*i].clone());
            match message {
                Some(Value::Str(m)) => format!("{}: {}", o.def.decl.name, m.text),
                _ => o.def.decl.name.clone(),
            }
        }
        other => to_text(other),
    }
}

/// Is `def` the def `target`, or does it inherit from it?
fn inherits(def: &Rc<DefInfo>, target: &Rc<DefInfo>) -> bool {
    let mut current = Some(def.clone());
    while let Some(d) = current {
        if Rc::ptr_eq(&d, target) {
            return true;
        }
        current = d.base.clone();
    }
    false
}

/// The expression that names a type: `NotFound` or `Errors.NotFound`.
fn type_path_expr(t: &TypeName, line: usize) -> Expr {
    match t.base.split_once('.') {
        Some((alias, name)) => Expr {
            kind: ExprKind::Member(Box::new(Expr { kind: ExprKind::Ident(alias.to_string()), line, site: None }), name.to_string()),
            line, site: None,
        },
        None => Expr { kind: ExprKind::Ident(t.base.clone()), line, site: None },
    }
}
