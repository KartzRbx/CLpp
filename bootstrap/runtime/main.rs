//! `clpp-boot`: stage-0 runner for the self-hosted CL++ compiler.
//!
//! Usage:
//!   clpp-boot <file.clp> [args...]   run a program
//!   clpp-boot test [dir|file] [name]  run tests: each Test... function on its own (default dir: tests)
//!   clpp-boot check <file.clp>...    report errors without running
//!   clpp-boot check --expect <f>...  compare with `<< expect:` comments (*.fail.clp)
//!   clpp-boot fmt [--check] <file>...  format files in place
//!   clpp-boot repl                   type code and see the result (REPL)
//!   clpp-boot debug                  debug adapter (DAP) over stdio, for editors
//!   clpp-boot install                install the dependencies of clpp.toml
//!   clpp-boot lsp                    language server over stdio
//!   clpp-boot build <f> [-o out] [--run]  type check, compile, run on clpp-vm
//!   clpp-boot doc [file|dir] [-o out]  HTML docs of what each module exports
//!   clpp-boot build / run [args...]  in a project: clpp.toml's entry -> build/<name>.clpb
//!   clpp-boot bootstrap              the compiler compiles itself; stages must match
//!   clpp-boot golden [dir]           interpreter vs compiled bytecode (default: tests/golden)

mod analysis;
mod dap;
mod doc;
mod packages;
mod repl;
mod roblox;
mod cycles;
mod dict;
mod ast;
mod diag;
mod ffi;
mod flare;
mod fmt;
mod frozen;
mod interp;
mod json;
mod lex;
mod lsp;
mod macros;
mod parse;
mod stdlib;
mod types;
mod vm;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const STACK_SIZE: usize = 512 * 1024 * 1024;

fn run(path: &Path, args: Vec<String>) -> Result<(), String> {
    let mut interp = interp::Interp::new(args);
    interp.run_file(path)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(e) => e.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(_) => return,
    };
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().map(|e| e == "clp").unwrap_or(false)
            && !path.to_string_lossy().ends_with(".fail.clp")
        {
            out.push(path);
        }
    }
}

/// Does the file declare a test function (Test..., no parameters) whose
/// name contains `part`?
fn declares_test(file: &Path, part: &str) -> bool {
    let Ok(source) = std::fs::read_to_string(file) else { return false };
    let name = file.display().to_string();
    let Ok(tokens) = lex::lex(&source, &name) else { return true };
    let Ok(program) = parse::parse(tokens, &name, "test") else { return true };
    program.items.iter().any(|item| match item {
        ast::Item::Function { decl, .. } => decl.name.starts_with("Test") && decl.params.is_empty() && decl.name.contains(part),
        _ => false,
    })
}

/// `clpp-boot test [folder or file] [name]`: runs each file; in a file with
/// functions named Test... (no parameters), each one runs on its own and
/// gets its own PASS/FAIL. With a name, only tests whose name contains it.
/// Native C calls exist only on x86-64 so far: on other processors a test
/// file that declares an extern function is skipped, and says so.
fn needs_missing_native_calls(file: &Path) -> bool {
    !cfg!(target_arch = "x86_64") && std::fs::read_to_string(file).map(|s| s.contains("extern \"")).unwrap_or(false)
}

fn run_tests(target: &Path, only: Option<&str>) -> bool {
    let mut files = Vec::new();
    if target.is_file() {
        files.push(target.to_path_buf());
    } else {
        collect(target, &mut files);
    }
    if files.is_empty() {
        eprintln!("no .clp files found under {}", target.display());
        return false;
    }
    let (mut passed, mut failed) = (0, 0);
    let show_failure = |message: &str| {
        for line in message.lines() {
            println!("        {}", line);
        }
    };
    for file in &files {
        // With a name, files without a matching test are not even run.
        if let Some(o) = only {
            if !declares_test(file, o) {
                continue;
            }
        }
        // Without a filter the header comes first, so what the file prints
        // shows under it.
        if only.is_none() {
            println!("== {}", file.display());
        }
        if needs_missing_native_calls(file) {
            if only.is_none() {
                println!("   SKIP (native calls are not supported on this processor yet)");
            }
            continue;
        }
        let header = |shown: bool| {
            if !shown {
                println!("== {}", file.display());
            }
        };
        let mut interp = interp::Interp::new(Vec::new());
        match interp::run_test_functions(&mut interp, file) {
            Err(message) => {
                header(only.is_none());
                failed += 1;
                println!("   FAIL");
                show_failure(&message);
            }
            Ok(tests) if tests.is_empty() => {
                if only.is_none() {
                    passed += 1;
                    println!("   PASS");
                }
            }
            Ok(tests) => {
                let chosen: Vec<_> = tests.into_iter().filter(|(name, _)| only.map(|o| name.contains(o)).unwrap_or(true)).collect();
                if chosen.is_empty() {
                    continue;
                }
                header(only.is_none());
                for (name, outcome) in chosen {
                    match outcome {
                        Ok(()) => {
                            passed += 1;
                            println!("   PASS {}", name);
                        }
                        Err(message) => {
                            failed += 1;
                            println!("   FAIL {}", name);
                            show_failure(&message);
                        }
                    }
                }
            }
        }
    }
    println!("
{} passed, {} failed, {} total", passed, failed, passed + failed);
    failed == 0 && passed + failed > 0
}

/// `clpp-boot selfcheck <file or folder>`: the checker written in CL++
/// (src/checker/check.clp) next to the Rust one. Every error the CL++ checker
/// reports must also come from the Rust checker (same line and message);
/// the count shows how much of the Rust checker is ported.
fn selfcheck(target: &Path, all: bool) -> bool {
    let exe = std::env::current_exe().expect("current exe");
    let mut files = Vec::new();
    if target.is_file() {
        files.push(target.to_path_buf());
    } else {
        collect(target, &mut files);
    }
    let (mut ported, mut total, mut wrong) = (0, 0, 0);
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let a = analysis::analyze(file, &text, &|p: &Path| std::fs::read_to_string(p).ok());
        let rust: Vec<(usize, String)> = a.diags.iter().filter(|d| d.severity == analysis::Severity::Error).map(|d| (d.line, d.message.clone())).collect();
        let output = std::process::Command::new(&exe).arg("--no-check").arg("src/checker/check.clp").arg(file).output();
        let output = match output {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"),
            Ok(o) => {
                println!("== {}\n   FAIL the CL++ checker stopped: {}", file.display(), String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or(""));
                wrong += 1;
                continue;
            }
            Err(e) => {
                println!("cannot run the CL++ checker: {}", e);
                return false;
            }
        };
        let clpp: Vec<(usize, String)> = output
            .lines()
            .filter_map(|l| l.split_once(": ").and_then(|(n, m)| n.trim().parse().ok().map(|n| (n, m.to_string()))))
            .collect();
        let extra: Vec<&(usize, String)> = clpp.iter().filter(|e| !rust.contains(e)).collect();
        total += rust.len();
        ported += clpp.len() - extra.len();
        if !extra.is_empty() {
            println!("== {}", file.display());
            for (line, message) in &extra {
                println!("   FAIL line {}: the CL++ checker reports \"{}\", the Rust checker does not", line, message);
            }
            wrong += extra.len();
        }
    }
    println!("\n{} file(s): the CL++ checker found {} of the {} errors the Rust checker reports; {} wrong", files.len(), ported, total, wrong);
    if all && ported < total {
        println!("--all: {} error(s) of the Rust checker are not found by the CL++ checker", total - ported);
        return false;
    }
    wrong == 0
}

/// Differential test: every program must print the same in the interpreter
/// and when compiled by the self-hosted compiler and run on clpp-vm. A
/// `<name>.out` file next to a program pins the expected output.
fn golden(dir: &Path) -> bool {
    use std::process::Command;
    let exe = std::env::current_exe().expect("current exe");
    let vm = exe.with_file_name(if cfg!(windows) { "clpp-vm.exe" } else { "clpp-vm" });
    if !vm.exists() {
        eprintln!("clpp-vm not found next to clpp-boot: build both with cargo build --release");
        return false;
    }
    let mut files = Vec::new();
    collect(dir, &mut files);
    let tmp = std::env::temp_dir().join(format!("clpp-golden-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let mut failed = 0;
    let run = |cmd: &mut Command| match cmd.output() {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"), String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => (false, String::new(), e.to_string()),
    };
    for file in &files {
        println!("== {}", file.display());
        if needs_missing_native_calls(file) {
            println!("   SKIP (native calls are not supported on this processor yet)");
            continue;
        }
        let bytecode = tmp.join(file.file_stem().unwrap()).with_extension("clpb");
        let (interp_ok, interp_out, interp_err) = run(Command::new(&exe).arg("--no-check").arg(file));
        let (compiled, _, compile_err) = run(Command::new(&exe).arg("--no-check").arg("src/clpp.clp").arg(file).arg(&bytecode));
        let mut problems = Vec::new();
        if !compiled {
            problems.push(format!("compile failed: {}", compile_err.trim()));
        } else {
            let (vm_ok, vm_out, vm_err) = run(Command::new(&vm).arg(&bytecode));
            if vm_ok != interp_ok {
                problems.push(format!(
                    "exit status differs: interpreter {}, vm {}\n{}{}",
                    if interp_ok { "ok" } else { "failed" },
                    if vm_ok { "ok" } else { "failed" },
                    interp_err.trim(),
                    vm_err.trim()
                ));
            }
            if vm_out != interp_out {
                let line = vm_out.lines().zip(interp_out.lines()).position(|(a, b)| a != b).unwrap_or(vm_out.lines().count().min(interp_out.lines().count()));
                problems.push(format!(
                    "output differs at line {}:\n  interpreter: {}\n  vm:          {}",
                    line + 1,
                    interp_out.lines().nth(line).unwrap_or("<end>"),
                    vm_out.lines().nth(line).unwrap_or("<end>")
                ));
            }
        }
        let expected_path = file.with_extension("out");
        if let Ok(expected) = std::fs::read_to_string(&expected_path) {
            if expected.replace("\r\n", "\n") != interp_out {
                problems.push(format!("output differs from {}", expected_path.display()));
            }
        }
        if problems.is_empty() {
            println!("   PASS");
        } else {
            failed += 1;
            println!("   FAIL");
            for p in problems {
                for line in p.lines() {
                    println!("   {}", line);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    println!("\n{} passed, {} failed, {} total", files.len() - failed, failed, files.len());
    failed == 0 && !files.is_empty()
}

/// Self-hosting check: the compiler compiled by itself must reproduce itself.
///   stage 1: clpp-boot runs src/clpp.clp to compile src/clpp.clp
///   stage 2: clpp-vm runs stage 1 to compile src/clpp.clp
///   stage 3: clpp-vm runs stage 2 to compile src/clpp.clp
/// Stages 1, 2 and 3 must be byte for byte identical.
fn bootstrap() -> bool {
    use std::process::Command;
    let exe = std::env::current_exe().expect("current exe");
    let vm = exe.with_file_name(if cfg!(windows) { "clpp-vm.exe" } else { "clpp-vm" });
    let dir = std::env::temp_dir().join(format!("clpp-bootstrap-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let stage = |n: u32| dir.join(format!("stage{}.clpb", n));
    let mut ok = true;
    for n in 1..=3u32 {
        let started = std::time::Instant::now();
        let status = if n == 1 {
            Command::new(&exe).args(["--no-check", "src/clpp.clp", "src/clpp.clp"]).arg(stage(1)).status()
        } else {
            Command::new(&vm).arg(stage(n - 1)).arg("src/clpp.clp").arg(stage(n)).status()
        };
        if !matches!(status, Ok(s) if s.success()) {
            println!("stage {}: compile failed", n);
            ok = false;
            break;
        }
        let size = std::fs::metadata(stage(n)).map(|m| m.len()).unwrap_or(0);
        let runner = if n == 1 { "clpp-boot" } else { "clpp-vm" };
        print!("stage {}: {} compiled the compiler ({} bytes, {:.1}s)", n, runner, size, started.elapsed().as_secs_f64());
        if n > 1 {
            let same = std::fs::read(stage(n - 1)).ok() == std::fs::read(stage(n)).ok();
            print!("  {}", if same { "identical to the previous stage" } else { "DIFFERENT from the previous stage" });
            ok &= same;
        }
        println!();
    }
    let _ = std::fs::remove_dir_all(&dir);
    println!("{}", if ok { "self-hosting: OK" } else { "self-hosting: FAILED" });
    ok
}

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  clpp-boot <file.clp> [args...]        type check and run\n  clpp-boot --no-check <file.clp>       run without type checking\n  clpp-boot check <file.clp>...         find errors without running\n  clpp-boot build <file.clp> [-o out.clpb] [--force] [--profile] [--run [args...]]\n  clpp-boot build | run [args...]       the project of clpp.toml\n  clpp-boot test [dir or file] [name]\n  clpp-boot fmt [--check] <file.clp>...\n  clpp-boot doc [file or dir] [-o out]\n  clpp-boot install\n  clpp-boot repl | debug | lsp\n  clpp-boot golden | bootstrap | selfcheck | signatures   (working on CL++ itself)"
    );
    ExitCode::from(2)
}

/// `clpp-boot build <file.clp> [-o out.clpb] [--run [args...]]`: type check,
/// compile with the self-hosted compiler, and optionally run on clpp-vm.
/// `clpp-boot build` / `clpp-boot run` in a project: the entry of clpp.toml
/// compiled to build/<name>.clpb (and run on the VM with `run`).
fn project_build(options: &[String], run: bool) -> bool {
    let here = std::env::current_dir().unwrap_or_default();
    let (root, name, entry) = match packages::project(&here) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {}", e);
            return false;
        }
    };
    if !entry.is_file() {
        eprintln!("error: the entry file {} is not there: create it, or set entry = \"file.clp\" in [package]", entry.display());
        return false;
    }
    let out_dir = root.join("build");
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("error: cannot create {}: {}", out_dir.display(), e);
        return false;
    }
    let mut args = vec![entry.to_string_lossy().to_string(), "-o".to_string(), out_dir.join(format!("{}.clpb", name)).to_string_lossy().to_string()];
    if run {
        args.push("--run".into());
    }
    args.extend(options.iter().cloned());
    build(&args)
}

fn build(argv: &[String]) -> bool {
    use std::process::Command;
    let Some(input) = argv.first() else {
        eprintln!("usage: clpp-boot build <file.clp> [-o out.clpb] [--exe] [--force] [--profile] [--run [args...]]");
        return false;
    };
    let mut output = Path::new(input).with_extension("clpb").to_string_lossy().to_string();
    let mut run_args: Option<Vec<String>> = None;
    let mut force = false;
    let mut profile = false;
    let mut standalone = false;
    let mut i = 1;
    while i < argv.len() {
        match argv[i].as_str() {
            "--force" => {
                force = true;
                i += 1;
            }
            "--profile" => {
                profile = true;
                i += 1;
            }
            "--exe" => {
                standalone = true;
                i += 1;
            }
            "-o" if i + 1 < argv.len() => {
                output = argv[i + 1].clone();
                i += 2;
            }
            "--run" => {
                run_args = Some(argv[i + 1..].to_vec());
                break;
            }
            other => {
                eprintln!("unknown option '{}'", other);
                return false;
            }
        }
    }
    // 1. Static checks: nothing is compiled while there are errors.
    let text = match std::fs::read_to_string(input) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}: cannot read: {}", input, e);
            return false;
        }
    };
    let loader = |p: &Path| std::fs::read_to_string(p).ok();
    let result = analysis::analyze(Path::new(input), &text, &loader);
    let errors: Vec<&analysis::Diag> = result.diags.iter().filter(|d| d.severity == analysis::Severity::Error).collect();
    if !errors.is_empty() {
        for d in &errors {
            let report = diag::Report {
                severity: "error",
                message: d.message.clone(),
                file: input.clone(),
                line: d.line,
                col: d.col,
                len: d.len,
                help: d.help.clone(),
                trace: Vec::new(),
            };
            eprintln!("{}", diag::render(&report, Some(&text)));
        }
        eprintln!("build stopped: {} error(s)", errors.len());
        return false;
    }
    // 2. Compile with the compiler written in CL++.
    let exe = std::env::current_exe().expect("current exe");
    // The compiler sources: in the working directory, in the repository the
    // binary was built in, or next to a packaged binary (bin/<platform>/../../compiler).
    let candidates = [
        PathBuf::from("src/clpp.clp"),
        exe.ancestors().nth(4).map(|r| r.join("src/clpp.clp")).unwrap_or_default(),
        exe.ancestors().nth(3).map(|r| r.join("compiler/clpp.clp")).unwrap_or_default(),
    ];
    let Some(compiler) = candidates.iter().find(|c| c.exists()).cloned() else {
        eprintln!("compiler sources (src/clpp.clp) not found");
        return false;
    };
    // Nothing changed since the last build (the program, the files it links,
    // the compiler, this binary): the bytecode is reused.
    let stamp = build_stamp(Path::new(input), &compiler, &exe);
    let stamp_file = stamp_path(&output);
    if !force && stamp_file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) == Some(stamp.clone() + &output_marker(&output)) {
        println!("up to date {}", output);
    } else {
        let compiled = Command::new(&exe).arg("--no-check").arg(&compiler).arg(input).arg(&output).status();
        if !matches!(compiled, Ok(s) if s.success()) {
            eprintln!("build failed while compiling {}", input);
            return false;
        }
        if let Some(f) = &stamp_file {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(f, stamp + &output_marker(&output));
        }
        println!("built {}", output);
    }
    let vm = exe.with_file_name(if cfg!(windows) { "clpp-vm.exe" } else { "clpp-vm" });
    // `--exe`: one file that runs the program, the VM with the bytecode at its end.
    let mut output = output;
    if standalone {
        let target = Path::new(&output).with_extension(if cfg!(windows) { "exe" } else { "" });
        match make_executable(&vm, Path::new(&output), &target) {
            Ok(()) => println!("built {}", target.display()),
            Err(e) => {
                eprintln!("error: cannot make {}: {}", target.display(), e);
                return false;
            }
        }
        output = target.to_string_lossy().to_string();
    }
    // 3. Optionally run it.
    if let Some(args) = run_args {
        if standalone {
            return matches!(Command::new(&output).args(args).status(), Ok(s) if s.success());
        }
        let mut command = Command::new(vm);
        if profile {
            command.arg("--profile");
        }
        return matches!(command.arg(&output).args(args).status(), Ok(s) if s.success());
    }
    true
}

/// Copies the VM to `target` and puts the bytecode of `code` at its end
/// (see `vm::embedded_bytecode`).
fn make_executable(vm: &Path, code: &Path, target: &Path) -> std::io::Result<()> {
    let program = std::fs::read(code)?;
    let mut bytes = std::fs::read(vm).map_err(|e| std::io::Error::new(e.kind(), format!("{}: {}", vm.display(), e)))?;
    // A VM that already holds a program (it should not) keeps only itself.
    if bytes.len() >= 16 && &bytes[bytes.len() - 8..] == b"CLPPEXE1" {
        let len = u64::from_le_bytes(bytes[bytes.len() - 16..bytes.len() - 8].try_into().unwrap()) as usize;
        bytes.truncate(bytes.len() - 16 - len);
    }
    bytes.extend_from_slice(&program);
    bytes.extend_from_slice(&(program.len() as u64).to_le_bytes());
    bytes.extend_from_slice(b"CLPPEXE1");
    std::fs::write(target, &bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// What a build depends on, as one hash: the program and every file it links,
/// the compiler sources, the standard library written in CL++, and this binary.
fn build_stamp(input: &Path, compiler: &Path, exe: &Path) -> String {
    use dict::{hash_text, mix};
    let loader = |p: &Path| std::fs::read_to_string(p).ok();
    let mut files = analysis::linked_files(input, &loader);
    let mut dirs: Vec<PathBuf> = compiler.parent().map(|d| d.to_path_buf()).into_iter().collect();
    dirs.extend(stdlib::std_dir());
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().map(|e| e == "clp").unwrap_or(false) {
                if let Some(text) = loader(&path) {
                    files.push((path, text));
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h = 0u64;
    for (path, text) in &files {
        h = mix(mix(h, hash_text(&path.to_string_lossy())), hash_text(text));
    }
    format!("{:016x} {}\n", h, file_marker(exe))
}

/// Size and modification time: enough to see that a file was replaced.
fn file_marker(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            format!("{} {}", m.len(), modified)
        }
        Err(_) => "missing".into(),
    }
}

fn output_marker(output: &str) -> String {
    file_marker(Path::new(output))
}

/// Where the stamp of a build output is kept (outside the project).
fn stamp_path(output: &str) -> Option<PathBuf> {
    // Not canonicalize: it fails before the first build, and the key must not change.
    let full = std::env::current_dir().ok()?.join(output);
    Some(std::env::temp_dir().join("clpp-build").join(format!("{:016x}", dict::hash_text(&full.to_string_lossy()))))
}

/// `check --expect`: every `<< expect: text` comment must match an error on
/// its line, and there must be no other errors.
fn check_expected(files: &[String]) -> bool {
    let loader = |p: &Path| std::fs::read_to_string(p).ok();
    let mut ok = true;
    for file in files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let expected: Vec<(usize, String)> = text
            .lines()
            .enumerate()
            .filter_map(|(i, l)| l.split_once("<< expect:").map(|(_, e)| (i + 1, e.trim().to_string())))
            .collect();
        let result = analysis::analyze(Path::new(file), &text, &loader);
        let errors: Vec<&analysis::Diag> = result.diags.iter().filter(|d| d.severity == analysis::Severity::Error).collect();
        let mut problems = Vec::new();
        for (line, wanted) in &expected {
            if !errors.iter().any(|d| d.line == *line && d.message.contains(wanted.as_str())) {
                problems.push(format!("line {}: expected an error containing \"{}\"", line, wanted));
            }
        }
        for d in &errors {
            if !expected.iter().any(|(line, wanted)| *line == d.line && d.message.contains(wanted.as_str())) {
                problems.push(format!("line {}: unexpected error: {}", d.line, d.message));
            }
        }
        if problems.is_empty() {
            println!("PASS {} ({} expected errors)", file, expected.len());
        } else {
            ok = false;
            println!("FAIL {}", file);
            for p in problems {
                println!("  {}", p);
            }
        }
    }
    ok
}

/// Errors only (warnings do not stop a run). Prints them like `check`.
fn check_before_run(file: &str) -> bool {
    let loader = |p: &Path| std::fs::read_to_string(p).ok();
    let path = Path::new(file);
    let Ok(text) = std::fs::read_to_string(path) else { return true };
    let result = analysis::analyze(path, &text, &loader);
    let errors: Vec<&analysis::Diag> = result.diags.iter().filter(|d| d.severity == analysis::Severity::Error).collect();
    for d in &errors {
        let report = diag::Report {
            severity: "error",
            message: d.message.clone(),
            file: file.to_string(),
            line: d.line,
            col: d.col,
            len: d.len,
            help: d.help.clone(),
            trace: Vec::new(),
        };
        eprintln!("{}", diag::render(&report, Some(&text)));
    }
    if !errors.is_empty() {
        eprintln!("not run: {} error(s) (use 'clpp-boot --no-check {}' to run anyway)", errors.len(), file);
    }
    errors.is_empty()
}

fn check(files: &[String]) -> bool {
    let loader = |p: &Path| std::fs::read_to_string(p).ok();
    let mut errors = 0;
    for file in files {
        let path = Path::new(file);
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{}: cannot read: {}", file, e);
                errors += 1;
                continue;
            }
        };
        let result = analysis::analyze(path, &text, &loader);
        for d in &result.diags {
            let report = diag::Report {
                severity: match d.severity {
                    analysis::Severity::Error => "error",
                    analysis::Severity::Warning => "warning",
                    analysis::Severity::Info => "info",
                },
                message: d.message.clone(),
                file: file.to_string(),
                line: d.line,
                col: d.col,
                len: d.len,
                help: d.help.clone(),
                trace: Vec::new(),
            };
            println!("{}", diag::render(&report, Some(&text)));
            if d.severity == analysis::Severity::Error {
                errors += 1;
            }
        }
    }
    if errors > 0 {
        println!("{} error(s)", errors);
    }
    errors == 0
}

/// `Sys.emptyLiterals`: what the type checker says each `{}` of a file is.
fn empty_literals(file: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read '{}': {}", file, e))?;
    let settled = analysis::settled(Path::new(file), &text, &|p: &Path| std::fs::read_to_string(p).ok());
    Ok(settled.dictionaries.iter().map(|d| if *d { 'd' } else { 'a' }).collect())
}

/// `Sys.floatSites`: where the type checker says whole numbers become floats.
fn float_sites(file: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read '{}': {}", file, e))?;
    let floats = analysis::float_sites(Path::new(file), &text, &|p: &Path| std::fs::read_to_string(p).ok());
    Ok(floats.iter().map(|f| if *f { 'f' } else { '-' }).collect())
}

fn real_main() -> ExitCode {
    // The std library written in CL++ (std/vec.clp...): the self-hosted
    // compiler and the programs it runs find it through CLPP_STD.
    if std::env::var_os("CLPP_STD").is_none() {
        if let Some(dir) = stdlib::std_dir() {
            std::env::set_var("CLPP_STD", dir);
        }
    }
    let _ = stdlib::EMPTY_LITERALS.set(empty_literals);
    let _ = stdlib::FLOAT_SITES.set(float_sites);
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match argv.first().map(String::as_str) {
        None | Some("-h") | Some("--help") => usage(),
        Some("lsp") => ExitCode::from(lsp::run() as u8),
        Some("repl") => ExitCode::from(repl::run() as u8),
        Some("debug") => ExitCode::from(dap::run() as u8),
        Some("doc") => {
            // `clpp-boot doc [file or folder] [-o out]`, by default `.` into doc/.
            let mut target = PathBuf::from(".");
            let mut out = PathBuf::from("doc");
            let mut i = 1;
            while i < argv.len() {
                if argv[i] == "-o" && i + 1 < argv.len() {
                    out = PathBuf::from(&argv[i + 1]);
                    i += 2;
                } else {
                    target = PathBuf::from(&argv[i]);
                    i += 1;
                }
            }
            match doc::generate(&target, &out) {
                Ok(n) => {
                    println!("documented {} module(s) in {}", n, out.join("index.html").display());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    ExitCode::FAILURE
                }
            }
        }
        Some("run") => {
            if project_build(&argv[1..], true) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("install") => {
            let here = std::env::current_dir().unwrap_or_default();
            match packages::install(&here) {
                Ok(lines) => {
                    for line in &lines {
                        println!("installed {}", line);
                    }
                    if lines.is_empty() {
                        println!("no dependencies in clpp.toml");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    ExitCode::FAILURE
                }
            }
        }
        Some("signatures") => {
            print!("{}", stdlib::signature_lines());
            ExitCode::SUCCESS
        }
        Some("selfcheck") => {
            let target = argv.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("tests"));
            // `--all`: every error of the Rust checker must be found too.
            if selfcheck(&target, argv.iter().any(|a| a == "--all")) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("fmt") => {
            let check_only = argv.iter().any(|a| a == "--check");
            let files: Vec<&String> = argv[1..].iter().filter(|a| *a != "--check").collect();
            if files.is_empty() {
                return usage();
            }
            let mut ok = true;
            for file in files {
                let source = match std::fs::read_to_string(file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{}: cannot read: {}", file, e);
                        ok = false;
                        continue;
                    }
                };
                match macros::in_dir(std::path::Path::new(file).parent(), || fmt::format(&source, &fmt::Options::default())) {
                    Ok(formatted) if formatted == source => {}
                    Ok(formatted) => {
                        if check_only {
                            println!("{}: not formatted", file);
                            ok = false;
                        } else if let Err(e) = std::fs::write(file, formatted) {
                            eprintln!("{}: cannot write: {}", file, e);
                            ok = false;
                        } else {
                            println!("formatted {}", file);
                        }
                    }
                    Err(e) => {
                        eprintln!("{}: not formatted, fix this first: {}", file, e.replace("<source>", file));
                        ok = false;
                    }
                }
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("build") => {
            // Without a file: the project of the nearest clpp.toml.
            let options = &argv[1..];
            let ok = if options.first().map(|a| a.starts_with('-')).unwrap_or(true) { project_build(options, false) } else { build(options) };
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("bootstrap") => {
            if bootstrap() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("golden") => {
            let dir = argv.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("tests/golden"));
            if golden(&dir) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("check") => {
            if argv.len() < 2 {
                return usage();
            }
            let ok = if argv[1] == "--expect" { check_expected(&argv[2..]) } else { check(&argv[1..]) };
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("test") => {
            let dir = argv.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("tests"));
            if run_tests(&dir, argv.get(2).map(String::as_str)) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        // For the compiler running on clpp-vm, which has no type checker.
        Some(what @ ("empty-literals" | "float-sites")) if argv.len() == 2 => match if what == "float-sites" { float_sites(&argv[1]) } else { empty_literals(&argv[1]) } {
            Ok(kinds) => {
                println!("{}", kinds);
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{}", message);
                ExitCode::FAILURE
            }
        },
        Some("--no-check") if argv.len() > 1 => match run(Path::new(&argv[1]), argv[2..].to_vec()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{}", message);
                ExitCode::FAILURE
            }
        },
        // Running a file checks it first: a mistake the checker can see (an
        // unknown type, a wrong argument) stops here with its real cause
        // instead of failing later with a confusing runtime error.
        Some(file) if !check_before_run(file) => ExitCode::FAILURE,
        Some(file) => match run(Path::new(file), argv[1..].to_vec()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{}", message);
                ExitCode::FAILURE
            }
        },
    }
}

fn main() -> ExitCode {
    // The interpreter recurses on the Rust stack; give it plenty of room.
    let child = std::thread::Builder::new().stack_size(STACK_SIZE).spawn(real_main);
    match child {
        Ok(handle) => handle.join().unwrap_or(ExitCode::FAILURE),
        Err(_) => real_main(),
    }
}
