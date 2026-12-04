//! Calls into native libraries: `extern "c" i32 abs(i32 x)`.
//!
//! Shared by the interpreter and the VM. A declaration names a library, a
//! symbol and C types for the parameters and the result; the call loads the
//! library once, finds the symbol once and calls it with the platform's C
//! calling convention (Win64 or System V on x86-64), with no extra crate.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};

/// Most arguments one native call takes.
pub const MAX_ARGS: usize = 16;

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

    fn is_float(self) -> bool {
        matches!(self, CType::F64 | CType::F32)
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

/// A value going into a native call.
pub enum Arg {
    Int(i64),
    Float(f64),
    Str(String),
}

/// What a native call gave back.
#[derive(Debug)]
pub enum Ret {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Void,
}

/// `"i32:i32,string"`: result, then parameters. The VM's bytecode carries
/// signatures in this form.
pub fn signature_text(ret: CType, params: &[CType]) -> String {
    let list: Vec<&str> = params.iter().map(|p| p.name()).collect();
    format!("{}:{}", ret.name(), list.join(","))
}

pub fn parse_signature(text: &str) -> Result<(CType, Vec<CType>), String> {
    let bad = || format!("bad extern signature '{}'", text);
    let (ret, rest) = text.split_once(':').ok_or_else(bad)?;
    let ret = CType::from_name(ret).ok_or_else(bad)?;
    let mut params = Vec::new();
    for name in rest.split(',').filter(|s| !s.is_empty()) {
        match CType::from_name(name) {
            Some(CType::Void) | None => return Err(bad()),
            Some(t) => params.push(t),
        }
    }
    Ok((ret, params))
}

/// One extern function: where it lives, its C types and, once found, its address.
pub struct Extern {
    pub lib: String,
    pub sym: String,
    pub ret: CType,
    pub params: Vec<CType>,
    addr: Cell<usize>,
}

impl Extern {
    pub fn new(lib: &str, sym: &str, ret: CType, params: Vec<CType>) -> Extern {
        Extern { lib: lib.to_string(), sym: sym.to_string(), ret, params, addr: Cell::new(0) }
    }

    fn address(&self) -> Result<usize, String> {
        if self.addr.get() == 0 {
            self.addr.set(find_symbol(&self.lib, &self.sym)?);
        }
        Ok(self.addr.get())
    }

    pub fn call(&self, args: Vec<Arg>) -> Result<Ret, String> {
        if args.len() != self.params.len() {
            return Err(format!("{} takes {} arguments, got {}", self.sym, self.params.len(), args.len()));
        }
        if args.len() > MAX_ARGS {
            return Err(format!("{}: native calls take at most {} arguments", self.sym, MAX_ARGS));
        }
        let addr = self.address()?;
        // Strings live until the call returns.
        let mut keep: Vec<CString> = Vec::new();
        let mut slots: Vec<(u64, bool)> = Vec::with_capacity(args.len());
        for (arg, ty) in args.into_iter().zip(&self.params) {
            let slot = match (arg, *ty) {
                (Arg::Str(s), CType::Str) => {
                    let c = CString::new(s).map_err(|_| format!("{}: a string with a zero byte cannot go to C", self.sym))?;
                    let p = c.as_ptr() as u64;
                    keep.push(c);
                    (p, false)
                }
                (Arg::Int(n), CType::F64) => ((n as f64).to_bits(), true),
                (Arg::Float(f), CType::F64) => (f.to_bits(), true),
                (Arg::Int(n), CType::F32) => ((n as f32).to_bits() as u64, true),
                (Arg::Float(f), CType::F32) => ((f as f32).to_bits() as u64, true),
                (Arg::Int(n), _) => (n as u64, false),
                (Arg::Float(f), _) => (f as i64 as u64, false),
                (Arg::Str(_), t) => return Err(format!("{}: a string cannot be passed as {}", self.sym, t.name())),
            };
            slots.push(slot);
        }
        let (rax, xmm0) = unsafe { raw_call(addr, &slots)? };
        drop(keep);
        Ok(match self.ret {
            CType::Void => Ret::Void,
            CType::F64 => Ret::Float(f64::from_bits(xmm0)),
            CType::F32 => Ret::Float(f32::from_bits(xmm0 as u32) as f64),
            CType::Bool => Ret::Bool(rax as u8 != 0),
            CType::Str => {
                let p = rax as *const c_char;
                if p.is_null() {
                    Ret::Str(String::new())
                } else {
                    Ret::Str(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
                }
            }
            t => Ret::Int(t.narrow(rax)),
        })
    }
}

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

    fn int(r: Ret) -> i64 {
        match r {
            Ret::Int(n) => n,
            _ => panic!("not an int"),
        }
    }

    fn float(r: Ret) -> f64 {
        match r {
            Ret::Float(f) => f,
            _ => panic!("not a float"),
        }
    }

    #[test]
    fn calls_the_c_library() {
        let abs = Extern::new("c", "abs", CType::I32, vec![CType::I32]);
        assert_eq!(int(abs.call(vec![Arg::Int(-7)]).unwrap()), 7);
        let strlen = Extern::new("c", "strlen", CType::U64, vec![CType::Str]);
        assert_eq!(int(strlen.call(vec![Arg::Str("hello".into())]).unwrap()), 5);
        let sqrt = Extern::new("m", "sqrt", CType::F64, vec![CType::F64]);
        assert_eq!(float(sqrt.call(vec![Arg::Float(2.25)]).unwrap()), 1.5);
        let pow = Extern::new("m", "pow", CType::F64, vec![CType::F64, CType::F64]);
        assert_eq!(float(pow.call(vec![Arg::Int(2), Arg::Float(10.0)]).unwrap()), 1024.0);
    }

    #[test]
    fn mixes_many_arguments() {
        // snprintf(buffer, size, format, ...) with integers and floats past
        // the registers, through a variadic function.
        let mut buf = vec![0u8; 128];
        let f = Extern::new(
            "c",
            if cfg!(windows) { "_snprintf" } else { "snprintf" },
            CType::I32,
            vec![CType::I64, CType::I64, CType::Str, CType::I64, CType::F64, CType::I64, CType::F64, CType::I64, CType::I64],
        );
        let n = f
            .call(vec![
                Arg::Int(buf.as_mut_ptr() as i64),
                Arg::Int(128),
                Arg::Str("%d %.1f %d %.2f %d %d".into()),
                Arg::Int(1),
                Arg::Float(2.5),
                Arg::Int(3),
                Arg::Float(4.25),
                Arg::Int(5),
                Arg::Int(6),
            ])
            .unwrap();
        let text = String::from_utf8_lossy(&buf[..int(n) as usize]).to_string();
        assert_eq!(text, "1 2.5 3 4.25 5 6");
    }

    #[test]
    fn reports_missing_symbols() {
        let f = Extern::new("c", "no_such_function_here", CType::Void, vec![]);
        assert!(f.call(vec![]).unwrap_err().contains("not found"));
        assert_eq!(parse_signature("i32:i32,string").unwrap(), (CType::I32, vec![CType::I32, CType::Str]));
        assert_eq!(signature_text(CType::F64, &[CType::F64, CType::F64]), "f64:f64,f64");
    }
}
