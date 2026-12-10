//! Calls into native libraries: `extern "c" i32 abs(i32 x)`.
//!
//! Shared by the interpreter and the VM. A declaration names a library, a
//! symbol and C types for the parameters and the result; the call loads the
//! library once, finds the symbol once and calls it with the platform's C
//! calling convention (Win64 or System V on x86-64), with no extra crate.
//!
//! Besides numbers, bools and strings:
//! - `array<i32>` (any C number type): a pointer to a copy of the items,
//!   copied back after the call (C may fill or sort it).
//! - an `extern def` (a C struct): a pointer to a copy of its fields, copied
//!   back after the call; a result up to 8 bytes of whole numbers comes back
//!   by value.
//! - `func<P1, P2, R>`: a callback. C gets the address of one of a few
//!   trampolines, which calls the CL++ function while the native call runs.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::rc::Rc;

/// Most arguments one native call takes.
pub const MAX_ARGS: usize = 16;

/// Most parameters a callback takes (what the trampolines read).
pub const MAX_CALLBACK_ARGS: usize = 6;

/// Callbacks that can be alive at once (nested native calls included).
const CALLBACK_SLOTS: usize = 8;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CType {
    I64,
    U64,
    I32,
    U32,
    I16,
    U16,
    I8,
    U8,
    F64,
    F32,
    Bool,
    Str,
    Void,
}

impl CType {
    /// The C type a CL++ type name stands for in an extern declaration.
    pub fn from_name(name: &str) -> Option<CType> {
        Some(match name {
            "number" | "i64" => CType::I64,
            "u64" => CType::U64,
            "i32" => CType::I32,
            "u32" => CType::U32,
            "i16" => CType::I16,
            "u16" => CType::U16,
            "i8" => CType::I8,
            "u8" => CType::U8,
            "float" | "f64" => CType::F64,
            "f32" => CType::F32,
            "bool" => CType::Bool,
            "string" => CType::Str,
            "void" => CType::Void,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            CType::I64 => "i64",
            CType::U64 => "u64",
            CType::I32 => "i32",
            CType::U32 => "u32",
            CType::I16 => "i16",
            CType::U16 => "u16",
            CType::I8 => "i8",
            CType::U8 => "u8",
            CType::F64 => "f64",
            CType::F32 => "f32",
            CType::Bool => "bool",
            CType::Str => "string",
            CType::Void => "void",
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, CType::F64 | CType::F32)
    }

    /// A number C keeps in memory: what arrays and struct fields may hold.
    pub fn is_number(self) -> bool {
        !matches!(self, CType::Str | CType::Void)
    }

    /// Bytes in memory (strings are pointers).
    pub fn size(self) -> usize {
        match self {
            CType::I64 | CType::U64 | CType::F64 | CType::Str => 8,
            CType::I32 | CType::U32 | CType::F32 => 4,
            CType::I16 | CType::U16 => 2,
            CType::I8 | CType::U8 | CType::Bool => 1,
            CType::Void => 0,
        }
    }

    /// Cuts a returned register down to the declared width.
    fn narrow(self, raw: u64) -> i64 {
        match self {
            CType::I32 => raw as i32 as i64,
            CType::U32 => raw as u32 as i64,
            CType::I16 => raw as i16 as i64,
            CType::U16 => raw as u16 as i64,
            CType::I8 => raw as i8 as i64,
            CType::U8 => raw as u8 as i64,
            _ => raw as i64,
        }
    }
}

/// The fields of an `extern def`, laid out as C lays out a struct.
#[derive(Debug, PartialEq)]
pub struct Layout {
    pub name: String,
    pub fields: Vec<CType>,
    pub offsets: Vec<usize>,
    pub size: usize,
}

impl Layout {
    pub fn new(name: &str, fields: Vec<CType>) -> Layout {
        let mut offsets = Vec::with_capacity(fields.len());
        let mut at = 0usize;
        let mut align = 1usize;
        for f in &fields {
            let s = f.size().max(1);
            at = at.div_ceil(s) * s;
            offsets.push(at);
            at += s;
            align = align.max(s);
        }
        Layout { name: name.to_string(), fields, offsets, size: at.div_ceil(align) * align }
    }

    /// 1, 2, 4 or 8 bytes of whole numbers: returned in RAX by both conventions.
    pub fn fits_register(&self) -> bool {
        matches!(self.size, 1 | 2 | 4 | 8) && self.fields.iter().all(|f| !f.is_float())
    }
}

/// The C signature of a callback: `func<i32, i32, i32>`.
#[derive(Debug, PartialEq)]
pub struct CallbackType {
    pub ret: CType,
    pub params: Vec<CParam>,
}

/// What one parameter (or the result) of a native function is.
#[derive(Clone, Debug, PartialEq)]
pub enum CParam {
    Plain(CType),
    /// A pointer to the items, copied back after the call.
    Array(CType),
    /// A pointer to the struct, copied back after the call (a result: by value).
    Struct(Rc<Layout>),
    Callback(Rc<CallbackType>),
}

impl CParam {
    fn text(&self) -> String {
        match self {
            CParam::Plain(t) => t.name().into(),
            CParam::Array(t) => format!("[{}", t.name()),
            CParam::Struct(l) => format!("{{{}:{}}}", l.name, l.fields.iter().map(|f| f.name()).collect::<Vec<_>>().join(",")),
            CParam::Callback(c) => format!("({}:{})", c.ret.name(), c.params.iter().map(CParam::text).collect::<Vec<_>>().join(",")),
        }
    }
}

/// A value crossing into or out of native code. `List` is an array's items
/// or a struct's fields.
#[derive(Clone, Debug, PartialEq)]
pub enum CValue {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Null,
    List(Vec<CValue>),
}

/// A CL++ function C may call during the native call. It gets the callback's
/// arguments (a struct as its fields, which it may change) and gives the result.
pub type Callback<'a> = Box<dyn FnMut(&mut Vec<CValue>) -> Result<CValue, String> + 'a>;

pub enum Arg<'a> {
    Value(CValue),
    Callback(Callback<'a>),
}

/// `"i32:i32,string"`: result, then parameters. The VM's bytecode carries
/// signatures in this form; `[i32` is an array, `{Name:i32,f64}` a struct and
/// `(i32:i32,{Name:i32})` a callback (result, then parameters).
pub fn signature_text(ret: &CParam, params: &[CParam]) -> String {
    let list: Vec<String> = params.iter().map(CParam::text).collect();
    format!("{}:{}", ret.text(), list.join(","))
}

pub fn parse_signature(text: &str) -> Result<(CParam, Vec<CParam>), String> {
    let bad = || format!("bad extern signature '{}'", text);
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let ret = sig_part(&chars, &mut at).ok_or_else(bad)?;
    if !matches!(ret, CParam::Plain(_) | CParam::Struct(_)) || chars.get(at) != Some(&':') {
        return Err(bad());
    }
    at += 1;
    let params = sig_list(&chars, &mut at, None).ok_or_else(bad)?;
    if at != chars.len() || params.iter().any(|p| *p == CParam::Plain(CType::Void)) {
        return Err(bad());
    }
    Ok((ret, params))
}

fn sig_name(chars: &[char], at: &mut usize) -> String {
    let start = *at;
    while *at < chars.len() && (chars[*at].is_alphanumeric() || chars[*at] == '_' || chars[*at] == '.') {
        *at += 1;
    }
    chars[start..*at].iter().collect()
}

/// Parts separated by commas, up to `end` (or the end of the text).
fn sig_list(chars: &[char], at: &mut usize, end: Option<char>) -> Option<Vec<CParam>> {
    let mut out = Vec::new();
    if *at == chars.len() || Some(chars[*at]) == end {
        return Some(out);
    }
    loop {
        out.push(sig_part(chars, at)?);
        if chars.get(*at) == Some(&',') {
            *at += 1;
        } else {
            return Some(out);
        }
    }
}

fn sig_part(chars: &[char], at: &mut usize) -> Option<CParam> {
    match chars.get(*at)? {
        '[' => {
            *at += 1;
            let t = CType::from_name(&sig_name(chars, at))?;
            t.is_number().then_some(CParam::Array(t))
        }
        '{' => {
            *at += 1;
            let name = sig_name(chars, at);
            if chars.get(*at) != Some(&':') {
                return None;
            }
            *at += 1;
            let mut fields = Vec::new();
            for f in sig_list(chars, at, Some('}'))? {
                match f {
                    CParam::Plain(t) if t.is_number() => fields.push(t),
                    _ => return None,
                }
            }
            if chars.get(*at) != Some(&'}') || fields.is_empty() {
                return None;
            }
            *at += 1;
            Some(CParam::Struct(Rc::new(Layout::new(&name, fields))))
        }
        '(' => {
            *at += 1;
            let ret = CType::from_name(&sig_name(chars, at))?;
            if chars.get(*at) != Some(&':') || ret.is_float() {
                return None;
            }
            *at += 1;
            let params = sig_list(chars, at, Some(')'))?;
            let fine = params.len() <= MAX_CALLBACK_ARGS
                && params.iter().all(|p| matches!(p, CParam::Struct(_)) || matches!(p, CParam::Plain(t) if !t.is_float() && *t != CType::Void));
            if chars.get(*at) != Some(&')') || !fine {
                return None;
            }
            *at += 1;
            Some(CParam::Callback(Rc::new(CallbackType { ret, params })))
        }
        _ => CType::from_name(&sig_name(chars, at)).map(CParam::Plain),
    }
}

/// One extern function: where it lives, its C types and, once found, its address.
pub struct Extern {
    pub lib: String,
    pub sym: String,
    pub ret: CParam,
    pub params: Vec<CParam>,
    addr: Cell<usize>,
}

/// A copy of an array or a struct for the native call (u64s, so it is
/// 8-byte aligned).
struct Kept(Vec<u64>);

impl Extern {
    pub fn new(lib: &str, sym: &str, ret: CParam, params: Vec<CParam>) -> Extern {
        Extern { lib: lib.to_string(), sym: sym.to_string(), ret, params, addr: Cell::new(0) }
    }

    /// For the simple cases: a result and parameters that are C scalars.
    pub fn plain(lib: &str, sym: &str, ret: CType, params: Vec<CType>) -> Extern {
        Extern::new(lib, sym, CParam::Plain(ret), params.into_iter().map(CParam::Plain).collect())
    }

    fn address(&self) -> Result<usize, String> {
        if self.addr.get() == 0 {
            self.addr.set(find_symbol(&self.lib, &self.sym)?);
        }
        Ok(self.addr.get())
    }

    /// Calls the function: its result, and each argument as it is after the
    /// call (arrays and structs with what C wrote in them).
    pub fn call(&self, args: Vec<Arg>) -> Result<(CValue, Vec<CValue>), String> {
        if args.len() != self.params.len() {
            return Err(format!("{} takes {} arguments, got {}", self.sym, self.params.len(), args.len()));
        }
        if args.len() > MAX_ARGS {
            return Err(format!("{}: native calls take at most {} arguments", self.sym, MAX_ARGS));
        }
        let addr = self.address()?;
        // Memory that must live until the call returns: copies (one per
        // argument) and C strings.
        let mut keep: Vec<Option<Kept>> = Vec::with_capacity(args.len());
        let mut texts: Vec<CString> = Vec::new();
        // How many items each array argument has.
        let mut lengths: Vec<usize> = Vec::with_capacity(args.len());
        let mut slots: Vec<(u64, bool)> = Vec::with_capacity(args.len());
        let mut callbacks: Vec<(usize, Callback)> = Vec::new();
        let mut taken = Vec::new();
        let result = (|| {
            for (i, (arg, ty)) in args.into_iter().zip(&self.params).enumerate() {
                lengths.push(match &arg {
                    Arg::Value(CValue::List(items)) => items.len(),
                    _ => 0,
                });
                let (slot, kept) = match (arg, ty) {
                    (Arg::Callback(f), CParam::Callback(cb)) => {
                        callbacks.push((i, f));
                        let _ = cb;
                        ((0, false), None)
                    }
                    (Arg::Callback(_), _) => return Err(format!("{}: a function cannot be passed as {}", self.sym, ty.text())),
                    (Arg::Value(CValue::Null), CParam::Array(_) | CParam::Struct(_) | CParam::Callback(_)) => ((0, false), None),
                    (Arg::Value(v), CParam::Plain(t)) => (self.scalar(&v, *t, &mut texts)?, None),
                    (Arg::Value(CValue::List(items)), CParam::Array(t)) => {
                        let mut bytes = vec![0u64; (items.len() * t.size()).div_ceil(8).max(1)];
                        let base = bytes.as_mut_ptr() as *mut u8;
                        for (k, item) in items.iter().enumerate() {
                            unsafe { write_scalar(base.add(k * t.size()), *t, item) };
                        }
                        ((base as u64, false), Some(Kept(bytes)))
                    }
                    (Arg::Value(CValue::List(fields)), CParam::Struct(l)) => {
                        let mut bytes = vec![0u64; l.size.div_ceil(8).max(1)];
                        unsafe { write_struct(bytes.as_mut_ptr() as *mut u8, l, &fields) };
                        ((bytes.as_ptr() as u64, false), Some(Kept(bytes)))
                    }
                    (Arg::Value(v), t) => return Err(format!("{}: {} cannot be passed as {}", self.sym, describe(&v), t.text())),
                };
                slots.push(slot);
                keep.push(kept);
            }
            // The callbacks get their trampolines last, when nothing can fail.
            for (i, f) in callbacks.drain(..) {
                let CParam::Callback(cb) = &self.params[i] else { continue };
                let k = take_slot(cb.clone(), f).ok_or_else(|| format!("{}: too many callbacks at once (at most {})", self.sym, CALLBACK_SLOTS))?;
                taken.push(k);
                slots[i] = (TRAMPOLINES[k] as usize as u64, false);
            }
            let (rax, xmm0) = unsafe { raw_call(addr, &slots)? };
            if let Some(e) = PENDING.with(|p| p.borrow_mut().take()) {
                return Err(e);
            }
            Ok((rax, xmm0))
        })();
        for k in taken {
            SLOTS.with(|s| s.borrow_mut()[k] = None);
        }
        PENDING.with(|p| p.borrow_mut().take());
        let (rax, xmm0) = result?;
        // What C left in the arrays and structs.
        let mut after = Vec::with_capacity(self.params.len());
        for (ty, kept) in self.params.iter().zip(&keep) {
            after.push(match (ty, kept) {
                (CParam::Array(t), Some(Kept(bytes))) => {
                    let base = bytes.as_ptr() as *const u8;
                    let n = lengths[after.len()];
                    CValue::List((0..n).map(|k| unsafe { read_scalar(base.add(k * t.size()), *t) }).collect())
                }
                (CParam::Struct(l), Some(Kept(bytes))) => unsafe { read_struct(bytes.as_ptr() as *const u8, l) },
                _ => CValue::Null,
            });
        }
        drop(keep);
        drop(texts);
        let ret = match &self.ret {
            CParam::Plain(CType::Void) => CValue::Null,
            CParam::Plain(CType::F64) => CValue::Float(f64::from_bits(xmm0)),
            CParam::Plain(CType::F32) => CValue::Float(f32::from_bits(xmm0 as u32) as f64),
            CParam::Plain(CType::Bool) => CValue::Bool(rax as u8 != 0),
            CParam::Plain(CType::Str) => {
                let p = rax as *const c_char;
                if p.is_null() {
                    CValue::Str(String::new())
                } else {
                    CValue::Str(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
                }
            }
            CParam::Plain(t) => CValue::Int(t.narrow(rax)),
            CParam::Struct(l) if l.fits_register() => unsafe { read_struct(&rax as *const u64 as *const u8, l) },
            other => return Err(format!("{}: native code cannot give back {}", self.sym, other.text())),
        };
        Ok((ret, after))
    }

    /// The register bits of a scalar argument.
    fn scalar(&self, v: &CValue, t: CType, texts: &mut Vec<CString>) -> Result<(u64, bool), String> {
        Ok(match (v, t) {
            (CValue::Str(s), CType::Str) => {
                let c = CString::new(s.as_str()).map_err(|_| format!("{}: a string with a zero byte cannot go to C", self.sym))?;
                let p = c.as_ptr() as u64;
                texts.push(c);
                (p, false)
            }
            (CValue::Int(n), CType::F64) => ((*n as f64).to_bits(), true),
            (CValue::Float(f), CType::F64) => (f.to_bits(), true),
            (CValue::Int(n), CType::F32) => ((*n as f32).to_bits() as u64, true),
            (CValue::Float(f), CType::F32) => ((*f as f32).to_bits() as u64, true),
            (CValue::Int(n), _) => (*n as u64, false),
            (CValue::Bool(b), _) => (*b as u64, false),
            (CValue::Null, _) => (0, false),
            (CValue::Float(f), _) => (*f as i64 as u64, false),
            (other, t) => return Err(format!("{}: {} cannot be passed as {}", self.sym, describe(other), t.name())),
        })
    }
}

fn describe(v: &CValue) -> &'static str {
    match v {
        CValue::Str(_) => "a string",
        CValue::List(_) => "a list",
        CValue::Float(_) => "a float",
        _ => "a value",
    }
}

unsafe fn write_scalar(at: *mut u8, t: CType, v: &CValue) {
    let (int, float) = match v {
        CValue::Int(n) => (*n, *n as f64),
        CValue::Float(f) => (*f as i64, *f),
        CValue::Bool(b) => (*b as i64, *b as i64 as f64),
        _ => (0, 0.0),
    };
    match t {
        CType::F64 => (at as *mut f64).write_unaligned(float),
        CType::F32 => (at as *mut f32).write_unaligned(float as f32),
        CType::I64 | CType::U64 | CType::Str => (at as *mut i64).write_unaligned(int),
        CType::I32 | CType::U32 => (at as *mut i32).write_unaligned(int as i32),
        CType::I16 | CType::U16 => (at as *mut i16).write_unaligned(int as i16),
        CType::I8 | CType::U8 => at.write(int as u8),
        CType::Bool => at.write((int != 0) as u8),
        CType::Void => {}
    }
}

unsafe fn read_scalar(at: *const u8, t: CType) -> CValue {
    match t {
        CType::F64 => CValue::Float((at as *const f64).read_unaligned()),
        CType::F32 => CValue::Float((at as *const f32).read_unaligned() as f64),
        CType::I64 | CType::Str => CValue::Int((at as *const i64).read_unaligned()),
        CType::U64 => CValue::Int((at as *const u64).read_unaligned() as i64),
        CType::I32 => CValue::Int((at as *const i32).read_unaligned() as i64),
        CType::U32 => CValue::Int((at as *const u32).read_unaligned() as i64),
        CType::I16 => CValue::Int((at as *const i16).read_unaligned() as i64),
        CType::U16 => CValue::Int((at as *const u16).read_unaligned() as i64),
        CType::I8 => CValue::Int(at.read() as i8 as i64),
        CType::U8 => CValue::Int(at.read() as i64),
        CType::Bool => CValue::Bool(at.read() != 0),
        CType::Void => CValue::Null,
    }
}

unsafe fn write_struct(at: *mut u8, l: &Layout, fields: &[CValue]) {
    for ((t, off), v) in l.fields.iter().zip(&l.offsets).zip(fields) {
        write_scalar(at.add(*off), *t, v);
    }
}

unsafe fn read_struct(at: *const u8, l: &Layout) -> CValue {
    CValue::List(l.fields.iter().zip(&l.offsets).map(|(t, off)| read_scalar(at.add(*off), *t)).collect())
}

// ------------------------------------------------------------ callbacks

/// A callback C may call: its signature and the CL++ function, which lives on
/// the stack of `Extern::call` until the native call returns.
struct Slot {
    ty: Rc<CallbackType>,
    func: *mut (dyn FnMut(&mut Vec<CValue>) -> Result<CValue, String> + 'static),
    /// Owns the function while the slot is taken.
    _owner: Box<dyn std::any::Any>,
}

thread_local! {
    static SLOTS: RefCell<Vec<Option<Slot>>> = RefCell::new((0..CALLBACK_SLOTS).map(|_| None).collect());
    /// The first error a callback gave: reported when the native call returns.
    static PENDING: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Puts `f` in a free slot: the slot's number.
fn take_slot(ty: Rc<CallbackType>, f: Callback) -> Option<usize> {
    // The callback only lives during the native call; the slot is freed
    // before `Extern::call` returns, so erasing the lifetime is sound.
    let boxed: Box<Callback<'static>> = unsafe { std::mem::transmute::<Box<Callback>, Box<Callback<'static>>>(Box::new(f)) };
    let raw: *mut Callback<'static> = Box::into_raw(boxed);
    let func: *mut (dyn FnMut(&mut Vec<CValue>) -> Result<CValue, String> + 'static) = unsafe { &mut **raw };
    let owner: Box<dyn std::any::Any> = unsafe { Box::from_raw(raw) };
    SLOTS.with(|s| {
        let mut s = s.borrow_mut();
        let k = s.iter().position(|x| x.is_none())?;
        s[k] = Some(Slot { ty, func, _owner: owner });
        Some(k)
    })
}

/// A trampoline was called: run the CL++ function of slot `k`.
fn dispatch(k: usize, raw: [u64; MAX_CALLBACK_ARGS]) -> u64 {
    let Some((ty, func)) = SLOTS.with(|s| s.borrow()[k].as_ref().map(|s| (s.ty.clone(), s.func))) else {
        return 0;
    };
    let mut args: Vec<CValue> = ty
        .params
        .iter()
        .zip(raw)
        .map(|(p, bits)| match p {
            CParam::Plain(CType::Bool) => CValue::Bool(bits as u8 != 0),
            CParam::Plain(CType::Str) if bits == 0 => CValue::Null,
            CParam::Plain(CType::Str) => CValue::Str(unsafe { CStr::from_ptr(bits as *const c_char) }.to_string_lossy().into_owned()),
            CParam::Plain(t) => CValue::Int(t.narrow(bits)),
            CParam::Struct(_) if bits == 0 => CValue::Null,
            CParam::Struct(l) => unsafe { read_struct(bits as *const u8, l) },
            _ => CValue::Null,
        })
        .collect();
    // No borrow of SLOTS is held here: the function may make native calls.
    match unsafe { (*func)(&mut args) } {
        Ok(result) => {
            for ((p, bits), v) in ty.params.iter().zip(raw).zip(&args) {
                if let (CParam::Struct(l), CValue::List(fields)) = (p, v) {
                    if bits != 0 {
                        unsafe { write_struct(bits as *mut u8, l, fields) };
                    }
                }
            }
            match result {
                CValue::Int(n) => n as u64,
                CValue::Bool(b) => b as u64,
                CValue::Float(f) => f as i64 as u64,
                _ => 0,
            }
        }
        Err(e) => {
            PENDING.with(|p| {
                let mut p = p.borrow_mut();
                if p.is_none() {
                    *p = Some(e);
                }
            });
            0
        }
    }
}

macro_rules! trampolines {
    ($($k:literal => $f:ident),*) => {
        $(
            extern "C" fn $f(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
                dispatch($k, [a, b, c, d, e, f])
            }
        )*
        static TRAMPOLINES: [extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64; CALLBACK_SLOTS] = [$($f),*];
    };
}

trampolines!(0 => trampoline0, 1 => trampoline1, 2 => trampoline2, 3 => trampoline3, 4 => trampoline4, 5 => trampoline5, 6 => trampoline6, 7 => trampoline7);

// ------------------------------------------------------------ libraries

thread_local! {
    static LIBRARIES: RefCell<HashMap<String, usize>> = RefCell::new(HashMap::new());
}

/// "c" and "m" mean the C runtime on every system.
fn library_file(lib: &str) -> String {
    let short = matches!(lib, "c" | "m" | "libc" | "libm");
    if !short {
        return lib.to_string();
    }
    if cfg!(windows) {
        "msvcrt.dll".into()
    } else if cfg!(target_os = "macos") {
        "libSystem.B.dylib".into()
    } else if lib.ends_with('m') {
        "libm.so.6".into()
    } else {
        "libc.so.6".into()
    }
}

fn find_symbol(lib: &str, sym: &str) -> Result<usize, String> {
    let file = library_file(lib);
    let handle = LIBRARIES.with(|libs| -> Result<usize, String> {
        if let Some(h) = libs.borrow().get(&file) {
            return Ok(*h);
        }
        let h = unsafe { os::open(&file) };
        if h == 0 {
            return Err(format!("cannot load native library '{}'", lib));
        }
        libs.borrow_mut().insert(file.clone(), h);
        Ok(h)
    })?;
    let addr = unsafe { os::symbol(handle, sym) };
    if addr == 0 {
        return Err(format!("'{}' not found in native library '{}'", sym, lib));
    }
    Ok(addr)
}

#[cfg(windows)]
mod os {
    use super::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    pub unsafe fn open(file: &str) -> usize {
        let wide: Vec<u16> = file.encode_utf16().chain(std::iter::once(0)).collect();
        LoadLibraryW(wide.as_ptr()) as usize
    }

    pub unsafe fn symbol(handle: usize, name: &str) -> usize {
        let Ok(c) = std::ffi::CString::new(name) else { return 0 };
        GetProcAddress(handle as *mut c_void, c.as_ptr() as *const u8) as usize
    }
}

#[cfg(unix)]
mod os {
    use super::{c_char, c_void};

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    extern "C" {
        fn dlopen(file: *const c_char, mode: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    pub unsafe fn open(file: &str) -> usize {
        let Ok(c) = std::ffi::CString::new(file) else { return 0 };
        dlopen(c.as_ptr(), 2) as usize
    }

    pub unsafe fn symbol(handle: usize, name: &str) -> usize {
        let Ok(c) = std::ffi::CString::new(name) else { return 0 };
        dlsym(handle as *mut c_void, c.as_ptr()) as usize
    }
}

#[cfg(not(any(windows, unix)))]
mod os {
    pub unsafe fn open(_: &str) -> usize {
        0
    }
    pub unsafe fn symbol(_: usize, _: &str) -> usize {
        0
    }
}

// ------------------------------------------------------------ the call

/// Calls `addr` with `slots` (bits, is-float) and returns RAX and XMM0.
#[cfg(all(target_arch = "x86_64", windows))]
unsafe fn raw_call(addr: usize, slots: &[(u64, bool)]) -> Result<(u64, u64), String> {
    // Win64: the first four arguments go in RCX, RDX, R8, R9 or XMM0-3 by
    // position. Both get the same bits, which also suits variadic functions.
    let mut regs = [0u64; 4];
    for (i, (bits, _)) in slots.iter().take(4).enumerate() {
        regs[i] = *bits;
    }
    let stack: Vec<u64> = slots.iter().skip(4).map(|s| s.0).collect();
    let rax: u64;
    let xmm0: u64;
    std::arch::asm!(
        "mov r12, rsp",
        "lea rcx, [r11*8 + 47]",
        "and rcx, -16",
        "sub rsp, rcx",
        "and rsp, -16",
        "xor ecx, ecx",
        "2:",
        "cmp rcx, r11",
        "jae 3f",
        "mov rdx, [r10 + rcx*8]",
        "mov [rsp + rcx*8 + 32], rdx",
        "inc rcx",
        "jmp 2b",
        "3:",
        "movq xmm0, [rsi]",
        "movq xmm1, [rsi + 8]",
        "movq xmm2, [rsi + 16]",
        "movq xmm3, [rsi + 24]",
        "mov rcx, [rsi]",
        "mov rdx, [rsi + 8]",
        "mov r8, [rsi + 16]",
        "mov r9, [rsi + 24]",
        "call rax",
        "mov rsp, r12",
        "movq rdx, xmm0",
        inout("rax") addr as u64 => rax,
        inout("r10") stack.as_ptr() => _,
        inout("r11") stack.len() => _,
        inout("rsi") regs.as_ptr() => _,
        out("rdx") xmm0,
        out("r12") _,
        clobber_abi("win64"),
    );
    Ok((rax, xmm0))
}

#[cfg(all(target_arch = "x86_64", unix))]
unsafe fn raw_call(addr: usize, slots: &[(u64, bool)]) -> Result<(u64, u64), String> {
    // System V: integers fill RDI, RSI, RDX, RCX, R8, R9 and floats XMM0-7
    // on their own; the rest go on the stack in order. AL holds an upper
    // bound of vector registers used, for variadic functions.
    let mut ints = [0u64; 6];
    let mut floats = [0u64; 8];
    let (mut ni, mut nf) = (0, 0);
    let mut stack: Vec<u64> = Vec::new();
    for (bits, is_float) in slots {
        if *is_float && nf < 8 {
            floats[nf] = *bits;
            nf += 1;
        } else if !*is_float && ni < 6 {
            ints[ni] = *bits;
            ni += 1;
        } else {
            stack.push(*bits);
        }
    }
    let rax: u64;
    let xmm0: u64;
    std::arch::asm!(
        "mov r12, rsp",
        "lea rcx, [r11*8 + 15]",
        "and rcx, -16",
        "sub rsp, rcx",
        "and rsp, -16",
        "xor ecx, ecx",
        "2:",
        "cmp rcx, r11",
        "jae 3f",
        "mov rdx, [r10 + rcx*8]",
        "mov [rsp + rcx*8], rdx",
        "inc rcx",
        "jmp 2b",
        "3:",
        "movq xmm0, [r14]",
        "movq xmm1, [r14 + 8]",
        "movq xmm2, [r14 + 16]",
        "movq xmm3, [r14 + 24]",
        "movq xmm4, [r14 + 32]",
        "movq xmm5, [r14 + 40]",
        "movq xmm6, [r14 + 48]",
        "movq xmm7, [r14 + 56]",
        "mov rdi, [r13]",
        "mov rsi, [r13 + 8]",
        "mov rdx, [r13 + 16]",
        "mov rcx, [r13 + 24]",
        "mov r8, [r13 + 32]",
        "mov r9, [r13 + 40]",
        "mov r11, rax",
        "mov eax, 8",
        "call r11",
        "mov rsp, r12",
        "movq rdx, xmm0",
        inout("rax") addr as u64 => rax,
        inout("r10") stack.as_ptr() => _,
        inout("r11") stack.len() => _,
        inout("r13") ints.as_ptr() => _,
        inout("r14") floats.as_ptr() => _,
        out("rdx") xmm0,
        out("r12") _,
        clobber_abi("sysv64"),
    );
    Ok((rax, xmm0))
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn raw_call(_: usize, _: &[(u64, bool)]) -> Result<(u64, u64), String> {
    Err("native calls are not supported on this processor yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(v: &CValue) -> i64 {
        match v {
            CValue::Int(n) => *n,
            other => panic!("not an int: {:?}", other),
        }
    }

    fn ints(values: &[i64]) -> CValue {
        CValue::List(values.iter().map(|n| CValue::Int(*n)).collect())
    }

    fn value(v: CValue) -> Arg<'static> {
        Arg::Value(v)
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "native calls exist only on x86-64 so far")]
    fn calls_the_c_library() {
        let abs = Extern::plain("c", "abs", CType::I32, vec![CType::I32]);
        assert_eq!(abs.call(vec![value(CValue::Int(-7))]).unwrap().0, CValue::Int(7));
        let strlen = Extern::plain("c", "strlen", CType::U64, vec![CType::Str]);
        assert_eq!(strlen.call(vec![value(CValue::Str("hello".into()))]).unwrap().0, CValue::Int(5));
        let sqrt = Extern::plain("m", "sqrt", CType::F64, vec![CType::F64]);
        assert_eq!(sqrt.call(vec![value(CValue::Float(2.25))]).unwrap().0, CValue::Float(1.5));
        let pow = Extern::plain("m", "pow", CType::F64, vec![CType::F64, CType::F64]);
        assert_eq!(pow.call(vec![value(CValue::Int(2)), value(CValue::Float(10.0))]).unwrap().0, CValue::Float(1024.0));
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "native calls exist only on x86-64 so far")]
    fn mixes_many_arguments() {
        // snprintf(buffer, size, format, ...) with integers and floats past
        // the registers, through a variadic function.
        let mut buf = vec![0u8; 128];
        let f = Extern::plain(
            "c",
            if cfg!(windows) { "_snprintf" } else { "snprintf" },
            CType::I32,
            vec![CType::I64, CType::I64, CType::Str, CType::I64, CType::F64, CType::I64, CType::F64, CType::I64, CType::I64],
        );
        let (n, _) = f
            .call(vec![
                value(CValue::Int(buf.as_mut_ptr() as i64)),
                value(CValue::Int(128)),
                value(CValue::Str("%d %.1f %d %.2f %d %d".into())),
                value(CValue::Int(1)),
                value(CValue::Float(2.5)),
                value(CValue::Int(3)),
                value(CValue::Float(4.25)),
                value(CValue::Int(5)),
                value(CValue::Int(6)),
            ])
            .unwrap();
        let text = String::from_utf8_lossy(&buf[..int(&n) as usize]).to_string();
        assert_eq!(text, "1 2.5 3 4.25 5 6");
    }

    #[test]
    fn signatures_and_missing_symbols() {
        let f = Extern::plain("c", "no_such_function_here", CType::Void, vec![]);
        assert!(f.call(vec![]).unwrap_err().contains("not found"));
        let (ret, params) = parse_signature("i32:i32,string").unwrap();
        assert_eq!((ret, params), (CParam::Plain(CType::I32), vec![CParam::Plain(CType::I32), CParam::Plain(CType::Str)]));
        let text = "{Div:i32,i32}:[f64,{P:i8,i64},(i32:{P:i8,i64},u8)";
        let (ret, params) = parse_signature(text).unwrap();
        assert_eq!(signature_text(&ret, &params), text);
        let CParam::Struct(p) = &params[1] else { panic!() };
        assert_eq!((p.offsets.clone(), p.size), (vec![0, 8], 16));
        // Strings in structs, float callbacks and void parameters are refused.
        for wrong in ["i32:{P:string}", "i32:(f64:i32)", "i32:(i32:f64)", "i32:void", "[i32:i32", "i32:[string"] {
            assert!(parse_signature(wrong).is_err(), "{}", wrong);
        }
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "native calls exist only on x86-64 so far")]
    fn structs_go_by_pointer_and_come_back() {
        // memcpy(to, from, size): C writes into the first struct, which is
        // copied back; a small struct result comes back in a register (div).
        let point = Rc::new(Layout::new("P", vec![CType::I32, CType::F64, CType::U8]));
        assert_eq!(point.size, 24);
        let memcpy = Extern::new(
            "c",
            "memcpy",
            CParam::Plain(CType::U64),
            vec![CParam::Struct(point.clone()), CParam::Struct(point), CParam::Plain(CType::U64)],
        );
        let from = CValue::List(vec![CValue::Int(-3), CValue::Float(2.5), CValue::Int(200)]);
        let (_, after) = memcpy.call(vec![value(CValue::List(vec![CValue::Int(0), CValue::Float(0.0), CValue::Int(0)])), value(from.clone()), value(CValue::Int(24))]).unwrap();
        assert_eq!(after[0], from);
        let div_t = Rc::new(Layout::new("Div", vec![CType::I32, CType::I32]));
        let div = Extern::new("c", "div", CParam::Struct(div_t), vec![CParam::Plain(CType::I32), CParam::Plain(CType::I32)]);
        assert_eq!(div.call(vec![value(CValue::Int(17)), value(CValue::Int(5))]).unwrap().0, ints(&[3, 2]));
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "native calls exist only on x86-64 so far")]
    fn arrays_are_copied_back() {
        let memcpy = Extern::new("c", "memcpy", CParam::Plain(CType::U64), vec![CParam::Array(CType::F64), CParam::Array(CType::F64), CParam::Plain(CType::U64)]);
        let from = CValue::List(vec![CValue::Float(1.5), CValue::Float(-2.0)]);
        let (_, after) = memcpy.call(vec![value(CValue::List(vec![CValue::Float(0.0), CValue::Float(0.0)])), value(from.clone()), value(CValue::Int(16))]).unwrap();
        assert_eq!(after[0], from);
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "native calls exist only on x86-64 so far")]
    fn callbacks_run_during_the_call() {
        // qsort(items, count, size, compare): compare gets pointers to two
        // items, read as one-field structs.
        let slot = Rc::new(Layout::new("Slot", vec![CType::I32]));
        let compare_type = Rc::new(CallbackType { ret: CType::I32, params: vec![CParam::Struct(slot.clone()), CParam::Struct(slot)] });
        let qsort = Extern::new(
            "c",
            "qsort",
            CParam::Plain(CType::Void),
            vec![CParam::Array(CType::I32), CParam::Plain(CType::U64), CParam::Plain(CType::U64), CParam::Callback(compare_type)],
        );
        let mut calls = 0;
        {
            let compare: Callback = Box::new(|args: &mut Vec<CValue>| {
                calls += 1;
                let field = |v: &CValue| match v {
                    CValue::List(f) => int(&f[0]),
                    _ => 0,
                };
                Ok(CValue::Int((field(&args[0]) - field(&args[1])).signum()))
            });
            let (_, after) = qsort
                .call(vec![value(ints(&[5, 3, 9, 1, 7])), value(CValue::Int(5)), value(CValue::Int(4)), Arg::Callback(compare)])
                .unwrap();
            assert_eq!(after[0], ints(&[1, 3, 5, 7, 9]));
        }
        assert!(calls >= 4, "{}", calls);
        // An error in the callback ends the native call with that error.
        let failing: Callback = Box::new(|_: &mut Vec<CValue>| Err("stop here".to_string()));
        let error = qsort.call(vec![value(ints(&[2, 1])), value(CValue::Int(2)), value(CValue::Int(4)), Arg::Callback(failing)]).unwrap_err();
        assert_eq!(error, "stop here");
        // The slots are free again.
        assert!(SLOTS.with(|s| s.borrow().iter().all(|x| x.is_none())));
    }
}
