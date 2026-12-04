//! `clpp-vm <file.clpb> [args...]`: runs CL++ bytecode.

mod cycles;
mod dict;
mod diag;
mod frozen;
mod json;
mod stdlib;
mod vm;

fn main() {
    // The compiler compiled to bytecode finds std/vec.clp through CLPP_STD.
    if std::env::var_os("CLPP_STD").is_none() {
        if let Some(dir) = stdlib::std_dir() {
            std::env::set_var("CLPP_STD", dir);
        }
    }
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = argv.first() else {
        eprintln!("usage: clpp-vm <file.clpb> [args...]");
        std::process::exit(2);
    };
    std::process::exit(vm::run_file(file, argv[1..].to_vec()));
}
