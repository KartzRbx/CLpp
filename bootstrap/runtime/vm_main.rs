//! `clpp-vm <file.clpb> [args...]`: runs CL++ bytecode.

mod cycles;
mod dict;
mod diag;
mod ffi;
mod frozen;
mod json;
mod stdlib;
mod vm;

fn main() {
    // Made by `clpp-boot build --exe`: the program is inside this file, and
    // every argument is the program's.
    if let Some(code) = std::env::current_exe().ok().and_then(|exe| vm::embedded_bytecode(&exe)) {
        std::process::exit(vm::run_text_with(&code, std::env::args().skip(1).collect(), false));
    }
    // The compiler compiled to bytecode finds std/vec.clp through CLPP_STD.
    if std::env::var_os("CLPP_STD").is_none() {
        if let Some(dir) = stdlib::std_dir() {
            std::env::set_var("CLPP_STD", dir);
        }
    }
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    // `--profile` before the file: instructions and calls per function on stderr.
    let profile = argv.first().map(|a| a == "--profile").unwrap_or(false);
    if profile {
        argv.remove(0);
    }
    let Some(file) = argv.first() else {
        eprintln!("usage: clpp-vm [--profile] <file.clpb> [args...]");
        std::process::exit(2);
    };
    std::process::exit(vm::run_file_with(file, argv[1..].to_vec(), profile));
}
