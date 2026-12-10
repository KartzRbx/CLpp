<div align="center">

<img src="docs/brand/clpp-icon.svg" alt="CL++" width="160">

# CL++

**A typed, readable language for games and tools, with a compiler written in itself.**

[![CI](https://github.com/KartzRbx/CLpp/actions/workflows/ci.yml/badge.svg)](https://github.com/KartzRbx/CLpp/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/KartzRbx/CLpp?include_prereleases&label=release)](https://github.com/KartzRbx/CLpp/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[**Download**](https://github.com/KartzRbx/CLpp/releases/latest) ·
[**Learn**](https://kartzrbx.github.io/CLpp/learn/) ·
[**Playground**](https://kartzrbx.github.io/CLpp/learn/playground.html) ·
[**Changelog**](CHANGELOG.md) ·
[Leia em português](README.pt-BR.md)

</div>

```clpp
enum class Result {
    Ok(number value),
    Err(string message)
}

Result Divide(number a, number b) {
    if (b == 0) {
        return Result::Err("division by zero")
    }
    return Result::Ok(a / b)
}

match (Divide(84, 2)) {
    Result::Ok(value) => post("got " .: value)
    Result::Err(message) => post("error: " .: message)
}
```

## Why CL++

- **Types that catch mistakes before the program runs**, with clear messages that point at the exact spot and suggest the fix.
- **Familiar syntax**: if you know C++, C#, TypeScript or Luau, you can read CL++ on day one.
- **Self-hosted**: the compiler is written in CL++ and compiles itself, byte for byte, on every CI run.
- **Two ways to run**: an interpreter for quick feedback and a bytecode VM for speed. Both give the same output on every test.
- **One-file programs**: `clpp-boot build game.clp --exe` gives one executable you can send to anyone.
- **Editor support from the start**: a VS Code extension with completion, auto-import, hover, rename, quick fixes, inlay hints, formatting, a debugger and a REPL.

## A taste of the language

```clpp
def Shape {
    string Name
}
def Circle : Shape {
    number Radius
}

void Describe(Shape shape) {
    if (shape:is<Circle>) {
        post(shape.Name .: " has radius " .: shape.Radius)   << shape is a Circle here
    } else {
        post(shape.Name .: " is not a circle")
    }
}

const array<number> SQUARES = comptime {    << computed by the compiler
    array<number> out = array<number>()
    for (number i in 0 .. 8) {
        push(out, i * i)
    }
    return out
}

Describe(Circle { Name = "wheel", Radius = 2 })
post(SQUARES)
```

| Feature | |
| --- | --- |
| Data | `def` objects with inheritance and interfaces, enums with data, generics, `optional<T>`, arrays, dictionaries |
| Control | `match` with patterns, `guard`, `defer`, iterators, typed exceptions, type tests (`x:is<T>`) |
| Compile time | `comptime { ... }` blocks, macros with `!derive` |
| Systems | sized numbers (`i8` .. `u64`, `f32`), calling C libraries with structs and callbacks |
| Standard library | 22 modules: `fs`, `json`, `net`, `https`, `regex`, `time`, `random`, `math`, `text`, `process` and more |
| Tooling | formatter, test runner, golden tests, package manager (`clpp.toml`), debugger (DAP), language server (LSP) |

## Install

Download from the [**Releases page**](https://github.com/KartzRbx/CLpp/releases/latest). Each system (Windows, Linux, macOS) has two files:

| File | For |
| --- | --- |
| `clpp-dev-<version>-<system>.vsix` | **VS Code.** The extension already contains the interpreter, compiler and VM. Install it with **Extensions → … → Install from VSIX…**, open a `.clp` file and press **Ctrl+F5**. |
| `clpp-<version>-<system>.zip` | **The terminal.** Unzip it anywhere and add the `bin/<system>` folder to your `PATH`. |

Or try it without installing anything in the [**Playground**](https://kartzrbx.github.io/CLpp/learn/playground.html), which runs the real interpreter in your browser.

## Use

```powershell
clpp-boot hello.clp                # type check and run
clpp-boot build hello.clp --run    # compile to bytecode and run on the VM
clpp-boot build game.clp --exe     # one standalone executable
```

| Command | What it does |
| --- | --- |
| `clpp-boot file.clp` | type checks and runs the program |
| `clpp-boot check file.clp` | only type checks |
| `clpp-boot build file.clp` | compiles to `file.clpb` (`--run` runs it, `--exe` makes an executable) |
| `clpp-vm file.clpb` | runs bytecode on the virtual machine |
| `clpp-boot test tests` | runs the tests (every `Test...` function) |
| `clpp-boot repl` | type code, see the result right away |
| `clpp-boot fmt file.clp` | formats the file |
| `clpp-boot install` | installs the dependencies listed in `clpp.toml` |

## Learn

The [**tutorial**](https://kartzrbx.github.io/CLpp/learn/) has 110 pages in English and Portuguese, from the first `post("Hello World!")` to generics, macros and native libraries. Every example on the site is run when the site is built, so the code you read is code that works, and every one has a **Try it** button.

Working with an AI assistant? Point it at [`llms.txt`](docs/learn/llms.txt) or [`llms-full.txt`](docs/learn/llms-full.txt): the whole language on one page, with the mistakes people coming from C++ or TypeScript usually make.

## Build from source

You need Rust (`cargo`). On Windows without the Visual Studio Build Tools, use the GNU toolchain (`cargo +stable-x86_64-pc-windows-gnu ...`).

```powershell
git clone https://github.com/KartzRbx/CLpp.git
cd CLpp
cargo build --release --manifest-path bootstrap/Cargo.toml
bootstrap/target/release/clpp-boot bootstrap    # the compiler compiles itself
```

| Folder | Contents |
| --- | --- |
| `src/` | the compiler in CL++: lexer, parser, checker, bytecode generator |
| `std/` | the standard library modules written in CL++ |
| `bootstrap/` | `clpp-boot` (interpreter, checker, LSP, debugger) and `clpp-vm`, in Rust |
| `tests/` | golden tests, type error tests, library tests |
| `docs/` | the tutorial site, the reference and the grammar |
| `editors/` | the VS Code extension and the Tree-sitter grammar |

## Contributing

Ideas, bug reports and pull requests are welcome. Start with [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`DEVELOPMENT.md`](DEVELOPMENT.md); see what is done and what is next in [`ROADMAP.md`](ROADMAP.md).

## License

[MIT](LICENSE)
