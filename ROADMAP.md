# CL++ Roadmap

This file lists what CL++ has, what is still missing to be a complete language,
and in which order to build it. Status values: **done**, **partial**, **planned**.

The compiler is written in CL++. Semicolons are optional: a line break ends a
statement, and `;` is still accepted.

## Status (2026-11-14)

CL++ runs real programs and compiles itself:

- **Self-hosting:** `clpp-boot bootstrap` compiles the compiler with itself; the
  stage 1, 2 and 3 bytecode files are byte for byte identical.
- **Two runtimes that agree:** the `clpp-boot` interpreter and the `clpp-vm`
  register VM. `clpp-boot golden` runs every golden test on both and compares
  the output.
- **Static type checker** (gradual: an unknown type never causes an error) in
  `clpp-boot check`, in `clpp-boot build` and in the editor while typing.
- **VS Code extension** with a language server, bundled in a self-contained `.vsix`.
- **CI** runs every suite on Linux and Windows; a tutorial site with 62 lessons
  runs every example.

Before a 1.0, the decisions that change how programs behave matter most, because
they get more expensive once other people write code in CL++: the memory model,
interfaces, typed errors and enforced visibility. See [Suggested order](#suggested-order).

## 1. Core language

| Item | Status | Notes |
| --- | --- | --- |
| `!as Name` module directive, `!style` naming rules | done | |
| `link "./file.clp" as Alias`, `link @clpp.math` | done | Cross-file checking, `export`, circular links reported. A module may end with `return { ... }`; its keys are read as `Alias.Key`. |
| Comments `<<`, `<<[ ]>>`, doc comments `<<{ !tag value }>>` | done | Values may be quoted or not. `TODO`/`FIXME` are listed as notes. |
| Optional `;` | done | |
| `number`, `float`, `string`, `bool`, `void` | done | Checked. |
| Sized numbers `i8`…`u64`, `f16`, `f32`, `f64`, `(Type value)` | done | A literal that does not fit is an error. |
| `array<T>`, `dictionary<K, V>`, `{ }` literals | done | `{}` follows the declared type. |
| `def` with fields, defaults and methods, `@Name`, `@this` | done | |
| Creation `Type { Field = v }` and `Type x = { Field = v }` | done | `{ }` creates the declared def, also for field defaults and nested fields. |
| Inheritance `def Mage:Entity`, overriding, polymorphism | done | Bases in other files and with type arguments (`def P:Pair<number, string>`); loops and non-def bases are errors. |
| Generics `def Box<T>`, `template<typename T>` | done | No bounds/constraints yet. |
| `enum class`, `match` with exhaustiveness | done | Variants can carry data (see below). |
| `optional<T>` with null narrowing | done | `if (x != null)`, `guard (x != null)`, `x != null and x.F`, `x == null or ...`, and after `if (x == null) { return }`. |
| Lambdas `func (T x) -> R { }` | done | Captures are copies made at creation that belong to the lambda: changes persist between its calls. Objects are shared. |
| Template strings `` `Hello ${name}` `` | done | |
| `abstract def` / `final def` | done | Abstract: only a base and a type (creating it is an error). Final: no def may inherit from it. Checker, interpreter and compiler. |
| Typed errors `catch (NotFound e)` | done | Several clauses tried in order; bases match subclasses; unmatched errors go on with their object. Interpreter and VM. |
| Function types `func`, `def Handler = func` | done | Named functions are values; a `func` parameter rejects non-functions. |
| Optionals as conditions `if (ctx)`, `not ctx` | done | Narrowing also through fields (`box.Item`, `@Context`) and ternaries. |
| Number suffixes `255u8`, `-128i8`, `0.5f32` | done | Same as `(u8 255)`; out of range is an error. |
| `freeze` / `unfreeze` / `isfreeze` | done | Shallow, like Luau's `table.freeze`; every write path refuses a frozen value. |
| Operators on defs (`Vec2 operator +(Vec2 o)`) | done | `+ - * / % == <` and unary `-`; `!=`, `>`, `<=`, `>=` derive from `==` and `<`; inherited; interpreter and VM. |
| `value def` | done | Immutable fields, `==` compares fields. On the VM, value defs of up to 3 numeric fields with constant defaults (`Vec2`, `Vec3`) live in registers without allocating (`Value::Inline`): 2M `Vec2` steps went from 23.8s to 8.1s. |
| `@clpp.vec` vectors | done | `Vec2`/`Vec3`/`Vec4` value defs with operators, `Dot`, `Cross`, `Length`, `Normalize`, `Lerp`, `Distance`. The first std module written in CL++ (`std/vec.clp`, found next to `clpp-boot` or via `CLPP_STD`); interpreter, VM, checker, editor auto-import. |
| `defer` | done | Runs when its block ends (end, return, break, continue or error), last first, like Swift. Return value taken before; `return`/outer `break` inside a defer is an error. Interpreter and VM (inline code plus one TRY per defer). |
| `if`, `while`, `do`, `for in`, `break`, `continue`, `guard`, `try`/`catch` | done | `break` outside a loop and a `guard` that does not leave are errors. |
| `const`, `auto`, `export` | done | `const` cannot be assigned again (checker and interpreter). |
| Structural types `def X = A & { F: T }`, `typeof(...)` | done | Intersections and `{ ... }` shapes are checked as interfaces; `typeof(lives)` and `typeof(hero.At)` are types, also in aliases (golden test `typeof`, lesson typeof). |
| `public` / `private` | done | Enforced at runtime in `clpp-boot` interpreter (read and write). Private fields/methods are accessible only from methods of the same def or its subclasses. |
| Interfaces / contracts | done | Structural: `def Named = { string Name }`, combined with `&`; any def with the members fits (golden test `interfaces`). |
| Enums with data / tagged unions | done | `enum class Shape { Circle(float r), Point }`, `Shape::Circle(2.0)`, `match` binds fields (`Shape::Circle(r) =>`, `_` skips one). Checker: field count and types, bound names typed, exhaustiveness. Interpreter and VM. |
| Type tests | done | `value:is<Circle>`, `value:isnt<string | number>` while the program runs (defs with heirs, enums, built-in types, sized numbers that must fit, array items); narrows the type in `if`/`guard`; impossible tests are errors, certain ones warnings (lesson Type Tests). |
| Typed errors | done | `report(NotFound { ... })` + `catch (NotFound e)`; see the core table above. `Result<T, E>` + `?` is not planned. |
| Iterator protocol | done | `for (T x in obj)` over a def with `array<T> Items()` (called once when the loop starts); generics and inheritance; the checker types the loop variable. Interpreter and VM. |
| Concurrency | done | `@clpp.tasks`: cooperative `Scheduler` (tasks run one tick at a time, `Sleep`, `Stop`) and `Channel<T>`, written in CL++ (golden test `tasks`, lesson Tasks). No threads. |
| Operator overloading | done | `__add`, `__sub`, `__mul`, `__div`, `__mod`, `__eq`, `__lt`, `__neg` methods in a def (lesson Operators on Defs). |
| FFI | done | `extern "c" i32 abs(i32 x)`: C types (`i8`..`u64`, `number`, `float`, `f32`, `bool`, `string`, `void`), libraries by name (`"c"`, `"m"` or a file), x86-64 Win64 and System V, both runtimes, no crate (lesson Native Functions). C structs (`extern def`, by pointer and copied back, small ones as results), number arrays (copied back) and callbacks (`func<Slot, Slot, i32>`, run during the call, up to 6 whole-number or struct parameters). |
| `comptime` | done | `comptime { return Fib(25) }`: the compiler runs the block on a VM while compiling and writes only the value (`number`, `float`, `bool`, `string`, `null`, or a frozen array of them, nested too); `clpp-boot` computes each block once before the file runs. No variables, `@this` or output inside (lesson Compile-Time Values). |
| Attributes | done | `!deprecated("use Start")`, `!mustuse` and `!test` above functions and methods: checker warnings (struck through in the editor) and test discovery; both checkers refuse attributes that cannot work (lesson Attributes). |
| Macros | done (phase 1) | `macro swap(name a, name b) { ... }` and `macro twice(expr x) => x * 2`, called as `swap!(x, y)`; parameter kinds `expr`, `name`, `type`, `block` (a trailing block may follow the call); hygienic locals; expanded on the tokens before parsing, the same in `clpp-boot` (`runtime/macros.rs`) and in the compiler (`src/parser/macros.clp`); editor hover shows the expansion. Phase 2: `export macro` called as `Alias.name!(...)` from linking files, and `macro Describe(def T) { ... }` applied with `!derive(Describe)` above a def, with `fields!(T, f) { ... }` and `nameof!(...)`. |

## 2. Compiler and runtimes

| Item | Status | Notes |
| --- | --- | --- |
| Self-hosted lexer and parser (`src/lexer`, `src/parser`) | done | Parse every compiler and test source (`tests/selfhost`). |
| Self-hosted codegen to register bytecode (`src/codegen`) | done | |
| `clpp-vm` register VM | done | Inline caches for fields; typed field stores. |
| Standalone executables | done | `clpp-boot build game.clp --exe`: the VM with the bytecode at its end (`CLPPEXE1` mark), one file with nothing to install (lesson Compile and Run). |
| Native code (LLVM) | research | Not planned for now. A standalone executable already ships a program as one file, which is what most people want from "compile to native". LLVM would mean a second backend to keep identical to the VM (objects, the cycle collector, errors with traces, `report`/`catch`, callbacks, `comptime`), a large toolchain dependency for every user, and a build per target system; the gain is speed, and the VM is not the bottleneck of the programs written in CL++ so far. Revisit with typed opcodes or a JIT first, if a real program needs it. |
| Type aliases `def Hero = Units.Player` | done | Work like the def: `{ }`, `Hero { }`, parameters, completion. |
| Bytecode verifier | done | `clpp-vm` checks registers, ranges, jumps, call arity and limits before running; malformed `.clpb` is an error, never a crash. |
| Type checker | done | In Rust (`types.rs`, `analysis.rs`) and in CL++ (`src/checker/check.clp`), which finds all errors of `errors.fail.clp`; `clpp-boot selfcheck --all` compares them. |
| Error-tolerant analysis | done | The parser goes on after a syntax error at the next statement, so `clpp-boot check` and the editor show every syntax error at once (up to 20); with one broken line the rest of the file is still type checked. The self-hosted compiler does the same (`Parsing.ParseAll`): it lists every syntax error of the file (up to 20), going on at the next declaration, then stops before generating code. |
| Memory model | done | Reference counting plus a cycle collector in both runtimes: objects that only point to each other are freed. |
| Performance | done | Register VM with fast paths: number arithmetic and comparisons, calls without argument lists, hot builtins (`push`, `len`, `match` on enums), shared enum fields, operator and constant-default tables per def. 1.6x to 2.6x faster than before on the benchmarks (`benchmarks/results.json`). Dictionaries keep a hash index in both runtimes; the interpreter uses a fast hash for variables; the self-hosted compiler builds itself in 1.8s on the VM (was 16.4s). Next, if needed: typed opcodes from the compiler, a JIT or LLVM. |
| REPL | done | `clpp-boot repl`: values of expressions, state kept, multi-line entries, each entry type checked in context; `:vars`, `:reset`. VS Code: CL++: Open REPL. |

## 3. Tooling

| Command | Status |
| --- | --- |
| `clpp-boot <file.clp>` run, `clpp-boot test <dir>` | done |
| `clpp-boot check`, `clpp-boot build [--run]` | done |
| `clpp-boot fmt` (one canonical style) | done |
| `clpp-boot golden`, `clpp-boot bootstrap` | done |
| `clpp-boot lsp` | done |
| Benchmarks (`benchmarks/run.py`) | done |
| Project build (`clpp build` over a folder), incremental cache | done (`clpp-boot build` / `run` use clpp.toml's entry; the `.clpb` is reused while the program, what it links and the compiler are unchanged, `--force` to rebuild) |
| Package manager (`clpp.toml`, lockfile, git dependencies) | done (`clpp-boot install`: git with `rev` and path dependencies, `clpp.lock`, `link "pkg:name/file.clp"` in the interpreter, compiler, checkers and editor) |
| Test framework: `assert`, per-function discovery, failure diffs | done (`assert`, `assertEqual` with expected/got and the first differing line; `clpp-boot test` runs each `Test...` function on its own, filter by name) |
| Doc generator from `<<{ }>>` | done (`clpp-boot doc`: one page per module with what it exports and its doc comments) |
| Debugger (Debug Adapter Protocol), profiler | done (`clpp-boot debug`: breakpoints, step over/into/out, call stack, locals/globals, hover values; `clpp-vm --profile`: instructions and calls per function, instructions per kind) |
| Online playground (WebAssembly) | done (`docs/learn/playground.html`: the interpreter and its type checker compiled to WebAssembly (`bootstrap/wasm`, built by `docs/learn/playground/build_wasm.py`), run in a Web Worker with a 10 s limit; in-memory files with the CL++ std modules embedded; every one-file tutorial example has a "Try it" button; share links carry the code) |

## 4. Editor (VS Code + language server)

| Feature | Status | Notes |
| --- | --- | --- |
| Syntax highlighting (TextMate) and snippets | done | |
| Diagnostics while typing, with help lines | done | Includes errors that used to appear only at run time (argument counts, built-in misuse, `const`, `break`, `guard`, ...). |
| Hover with types, values and doc comments | done | Overrides show the base method's doc comment. |
| Go to definition | done | Members, inherited members, member chains, initializer fields, other files. |
| Completion | done | Members (with type arguments applied), fields left to set in `{ }`, enum members. |
| Document symbols (outline), format document | done | |
| Color swatches and picker | done | `#hex`, `rgb()`, `rgba()`, `hsl()`, `hsla()`. |
| Run file / run tests from the editor | done | |
| Find references, rename symbol | done | Across the project files; locals and parameters stay in their function; keywords refused. |
| Signature help | done | Functions, methods, linked and native module members, built-ins, enum variants; active parameter. |
| Inlay hints (inferred `auto` types) | done | `auto` variables and untyped loop variables. |
| Code actions / quick fixes | done | From "did you mean", the missing standard `link`, and `nil`/`True` spellings. |
| Debugging in the editor (DAP) | done | F5 debugs the open file; launch.json type `clpp` (program, args, stopOnEntry). |
| Tree-sitter grammar (Neovim, Zed, GitHub) | done | `editors/tree-sitter-clpp`: grammar, highlight queries, corpus and highlight tests; every valid `.clp` of the repository parses without errors. |

## 5. Standard library

| Area | Status |
| --- | --- |
| Built-ins: `post`, `warn`, `report`, `len`, `push`, `pop`, `insert`, `remove`, `find`, `sort`, `args` | done |
| `@clpp.text`: split, trim, replace, contains, format, upper/lower, char codes, padding | done |
| `@clpp.math`: roots, rounding, trigonometry, random, ... | done |
| `@clpp.table`, `@clpp.fs` (exists, read, write), `@clpp.time`, `@clpp.json` | done |
| `@clpp.env`, `path`, `process`, `sys`, `io`, `url`, `regex`, `crypto`, `random`, `encoding` (Base64, hex, CSV, TOML, YAML, XML escapes), `semver`, `net` (TCP/UDP), `https` (through the system curl) | done |
| Collections: set, queue, stack, sorted map | done (`@clpp.collections`, written in CL++: `std/collections.clp`) |
| `@clpp.vec`: Vec2, Vec3, Vec4 | done (written in CL++: `std/vec.clp`) |
| Paths, environment, exit codes, processes | done (`@clpp.path`, `env`, `process`, `sys`) |
| Regular expressions | done (`@clpp.regex`) |
| Networking / HTTP | done (`@clpp.net`, `@clpp.https`) |

## 6. Proposals

| Feature | Sketch |
| --- | --- |
| Errors as values | `Result<T, E>` plus a postfix `?` that propagates the error; `try`/`catch` stays |
| Interfaces | `def Named = { string Describe() }`, satisfied by any def with those members |
| Tagged unions | `def Shape = Circle \| Square`, taken apart with `match` |
| `defer` (done) | `defer file.Close()` runs when the block ends |
| `comptime` (done) | `number size = comptime { return 1024 * 512 }` is evaluated by the compiler |
| FFI (done) | `extern "c" u32 get_system_ticks()` |
| Arena allocation | Free a whole block of memory at once, at the end of a frame or task |
| Hygienic macros (done) | Exported macros and `!derive(Name)` with `fields!` over the fields of a def |

## Design decisions

Some proposals disagreed with syntax the language already uses. The existing
syntax was kept in each case:

| Proposal | Kept | Reason |
| --- | --- | --- |
| `boolean` | `bool` | The lexer and all existing code use `bool`. |
| `struct` | `def` | `def` is the only data keyword. |
| `//` comments | `<<` | `<<` is the CL++ comment syntax. |
| `<<` / `>>` bit shifts | `shl` / `shr` | `<<` already starts a comment. |
| `string \| void` and `!= void` | `optional<string>` and `null` | `void` is a return type only, not a value. |
| `10.0f` suffix, `static_cast<f32>(x)` | `(f32 x)` | One conversion syntax for every type. |
| `Type::Method()` on objects | `value.Method()` | `::` is only for enum members. |

## Project infrastructure

| Item | Status |
| --- | --- |
| CI on Linux and Windows (`.github/workflows/ci.yml`) | done |
| LICENSE (MIT) | done |
| Tutorial site (`docs/learn`), reference pages (`docs/reference`) | done (English and Brazilian Portuguese in `docs/learn/pt/`, from the catalog `docs/learn/i18n/pt.txt`) |
| CONTRIBUTING guide | done | `CONTRIBUTING.md`: how to propose a change, the definition of done, style. |
| Formal grammar (EBNF) and language specification | done (`docs/reference/grammar.md`) |
| Versioning and stability policy, changelog | done | Semantic versioning for 0.x in `CONTRIBUTING.md`; `CHANGELOG.md`. |

## Suggested order

1. **Memory model:** pick tracing GC, refcount + cycle collector, or arenas, before
   programs start to rely on today's behaviour.
2. **Interfaces and enforced `public`/`private`:** contracts between defs without
   inheritance, and real encapsulation.
3. **Typed errors:** `Result<T, E>` + `?`, or error defs that `catch` can tell apart.
4. **Type checker in CL++:** move the Rust checker into `src/checker` so the
   compiler is fully self-hosted. Done for errors: `src/checker/check.clp`
   finds all 86 errors of `tests/typecheck/errors.fail.clp` (names, types,
   defs, enums, generics, optionals with narrowing, linked files, natives);
   `clpp-boot selfcheck --all` compares it with the Rust checker. Left:
   warnings, and making the compiler use it instead of the Rust checker.
5. **Editor:** done (find references, rename, signature help, inlay hints,
   quick fixes).
6. **Project build:** (`assert` and per-function tests done) `clpp build`
   over a folder (the package manager is done).
7. `defer`, iterators, tagged unions, the REPL and the debugger (DAP) done.
8. Concurrency, FFI (structs and callbacks too), `comptime`, attributes, the WebAssembly playground, macros and standalone executables done; LLVM stays research (see section 2).
