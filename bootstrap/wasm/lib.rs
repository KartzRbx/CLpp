//! The CL++ interpreter compiled to WebAssembly for the playground page.
//!
//! The page gives a program with `clpp_alloc` + `clpp_run` and gets the
//! output through the imported `clpp_write`. Files live in memory: the
//! program is `/main.clp` and the standard modules written in CL++ are
//! embedded under `/std`. Each run uses a fresh instance, so no state leaks.
//!
//! Imports (module "env"): `clpp_write(ptr, len, is_error)`, `clpp_now() -> f64`
//! (milliseconds, `Date.now()`), `clpp_exit(code)` (throws to end the run).
#![allow(dead_code)]

#[path = "../runtime/analysis.rs"]
mod analysis;
#[path = "../runtime/ast.rs"]
mod ast;
#[path = "../runtime/cycles.rs"]
mod cycles;
#[path = "../runtime/dap.rs"]
mod dap;
#[path = "../runtime/diag.rs"]
mod diag;
#[path = "../runtime/dict.rs"]
mod dict;
#[path = "../runtime/ffi.rs"]
mod ffi;
#[path = "../runtime/fmt.rs"]
mod fmt;
#[path = "../runtime/frozen.rs"]
mod frozen;
#[path = "../runtime/interp.rs"]
mod interp;
#[path = "../runtime/json.rs"]
mod json;
#[path = "../runtime/lex.rs"]
mod lex;
#[path = "../runtime/lsp.rs"]
mod lsp;
#[path = "../runtime/macros.rs"]
mod macros;
#[path = "../runtime/packages.rs"]
mod packages;
#[path = "../runtime/parse.rs"]
mod parse;
#[path = "../runtime/stdlib.rs"]
mod stdlib;
#[path = "../runtime/types.rs"]
mod types;
#[path = "../runtime/vm.rs"]
mod vm;

use std::collections::HashMap;
use std::path::Path;

#[link(wasm_import_module = "env")]
extern "C" {
    fn clpp_write(ptr: *const u8, len: usize, error: i32);
}

fn write(text: &str, error: bool) {
    unsafe { clpp_write(text.as_ptr(), text.len(), error as i32) };
}

/// Room for `len` bytes that the page fills before `clpp_run`.
#[no_mangle]
pub extern "C" fn clpp_alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    ptr
}

/// Runs the UTF-8 program at `ptr` (type checked first unless `check` is 0).
/// Returns 0 when it ran to the end, 1 on an error.
#[no_mangle]
pub extern "C" fn clpp_run(ptr: *mut u8, len: usize, check: i32) -> i32 {
    std::panic::set_hook(Box::new(|info| write(&format!("internal error: {}\n", info), true)));
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len.max(1)) };
    let source = String::from_utf8_lossy(&bytes).into_owned();

    let mut files = HashMap::new();
    files.insert("/std/vec.clp".to_string(), include_str!("../../std/vec.clp").to_string());
    files.insert("/std/collections.clp".to_string(), include_str!("../../std/collections.clp").to_string());
    files.insert("/std/tasks.clp".to_string(), include_str!("../../std/tasks.clp").to_string());
    files.insert("/main.clp".to_string(), source.clone());
    stdlib::set_virtual_files(Some(files));
    stdlib::redirect_output(Some(Box::new(write)));

    let main = Path::new("/main.clp");
    if check != 0 {
        let loader = |p: &Path| stdlib::read_file(p).ok();
        let result = analysis::analyze(main, &source, &loader);
        let errors: Vec<&analysis::Diag> = result.diags.iter().filter(|d| d.severity == analysis::Severity::Error).collect();
        for d in &errors {
            let report = diag::Report {
                severity: "error",
                message: d.message.clone(),
                file: "/main.clp".to_string(),
                line: d.line,
                col: d.col,
                len: d.len,
                help: d.help.clone(),
                trace: Vec::new(),
            };
            write(&format!("{}\n", diag::render(&report, Some(&source))), true);
        }
        if !errors.is_empty() {
            write(&format!("not run: {} error(s)\n", errors.len()), true);
            return 1;
        }
    }

    let mut interp = interp::Interp::new(Vec::new());
    match interp.run_file(main) {
        Ok(()) => 0,
        Err(message) => {
            write(&format!("{}\n", message), true);
            1
        }
    }
}
