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
| `enum class`, `match` with exhaustiveness | done | Enums carry no data. |
| `optional<T>` with null narrowing | done | `if (x != null)`, `guard (x != null)`, `x != null and x.F`, `x == null or ...`, and after `if (x == null) { return }`. |
| Lambdas `func (T x) -> R { }` | done | Captures are copies made at creation that belong to the lambda: changes persist between its calls. Objects are shared. |
| Template strings `` `Hello ${name}` `` | done | |
| `abstract def` / `final def` | done | Abstract: only a base and a type (creating it is an error). Final: no def may inherit from it. Checker, interpreter and compiler. |
| Typed errors `catch (NotFound e)` | done | Several clauses tried in order; bases match subclasses; unmatched errors go on with their object. Interpreter and VM. |
| Function types `func`, `def Handler = func` | done | Named functions are values; a `func` parameter rejects non-functions. |
| Optionals as conditions `if (ctx)`, `not ctx` | done | Narrowing also through fields (`box.Item`, `@Context`) and ternaries. |
| Number suffixes `255u8`, `-128i8`, `0.5f32` | done | Same as `(u8 255)`; out of range is an error. |
| `freeze` / `unfreeze` / `isfreeze` | done | Shallow, like Luau's `table.freeze`; every write path refuses a frozen value. |
| Value types (`value def`), operator methods, vectors | planned | Phase 1 of the game plan: docs/plano-jogos.md. |
| `if`, `while`, `do`, `for in`, `break`, `continue`, `guard`, `try`/`catch` | done | `break` outside a loop and a `guard` that does not leave are errors. |
| `const`, `auto`, `export` | done | `const` cannot be assigned again (checker and interpreter). |
| Structural types `def X = A & { F: T }`, `typeof(...)` | partial | Parsed and checked for duplicates; not used by the type checker. |
| `public` / `private` | done | Enforced at runtime in `clpp-boot` interpreter (read and write). Private fields/methods are accessible only from methods of the same def or its subclasses. |
| Interfaces / contracts | done | Structural: `def Named = { string Name }`, combined with `&`; any def with the members fits (golden test `interfaces`). |
| Enums with data / tagged unions | planned | `def Shape = Circle \| Square` + `match`. |
| Typed errors | done | `report(NotFound { ... })` + `catch (NotFound e)`; see the core table above. `Result<T, E>` + `?` is not planned. |
| Iterator protocol | planned | `for in` works on arrays, dictionaries, strings and ranges only. |
| `defer` / cleanup | planned | |
| Concurrency | planned | Tasks + channels suit game logic. |
| Operator overloading, attributes, macros/comptime, FFI | planned | Proposals in section 6. |

## 2. Compiler and runtimes

| Item | Status | Notes |
| --- | --- | --- |
| Self-hosted lexer and parser (`src/lexer`, `src/parser`) | done | Parse every compiler and test source (`tests/selfhost`). |
| Self-hosted codegen to register bytecode (`src/codegen`) | done | |
| `clpp-vm` register VM | done | Inline caches for fields; typed field stores. |
| Type aliases `def Hero = Units.Player` | done | Work like the def: `{ }`, `Hero { }`, parameters, completion. |
| Bytecode verifier | done | `clpp-vm` checks registers, ranges, jumps, call arity and limits before running; malformed `.clpb` is an error, never a crash. |
| Type checker | partial | Complete in Rust (`bootstrap/runtime/types.rs`, `analysis.rs`). The CL++ checker (`src/checker`) only has naming and duplicate type rules. |
| Error-tolerant analysis | partial | After a syntax error the line is skipped and the rest is still checked. The parser itself stops at the first error. |
| Memory model | done | Reference counting plus a cycle collector in both runtimes: objects that only point to each other are freed. |
| Performance | partial | Register VM done. Next: computed-goto dispatch, typed opcodes, contiguous `array<T>`. LLVM is a long-term option. |
| REPL | planned | `clpp-vm --repl`. |

## 3. Tooling

| Command | Status |
| --- | --- |
| `clpp-boot <file.clp>` run, `clpp-boot test <dir>` | done |
| `clpp-boot check`, `clpp-boot build [--run]` | done |
| `clpp-boot fmt` (one canonical style) | done |
| `clpp-boot golden`, `clpp-boot bootstrap` | done |
| `clpp-boot lsp` | done |
| Benchmarks (`benchmarks/run.py`) | done |
| Project build (`clpp build` over a folder), incremental cache | planned |
| Package manager (`clpp.toml`, lockfile, git dependencies) | planned |
| Test framework: `assert`, per-function discovery, failure diffs | planned |
| Doc generator from `<<{ }>>` | planned |
| Debugger (line tables + Debug Adapter Protocol), profiler | planned |
| Online playground (VM in WebAssembly) | planned |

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
| Find references, rename symbol | planned | |
| Signature help | planned | |
| Inlay hints (inferred `auto` types) | planned | Types are already inferred for hover. |
| Code actions / quick fixes | planned | The "did you mean" help lines are a ready source. |
| Debugging in the editor (DAP) | planned | Needs the debugger. |
| Tree-sitter grammar (Neovim, Zed, GitHub) | planned | |

## 5. Standard library

| Area | Status |
| --- | --- |
| Built-ins: `post`, `warn`, `report`, `len`, `push`, `pop`, `insert`, `remove`, `find`, `sort`, `args` | done |
| `@clpp.text`: split, trim, replace, contains, format, upper/lower, char codes, padding | done |
| `@clpp.math`: roots, rounding, trigonometry, random, ... | done |
| `@clpp.table`, `@clpp.fs` (exists, read, write), `@clpp.time`, `@clpp.json` | done |
| `@clpp.env`, `path`, `process`, `sys`, `io`, `url`, `regex`, `crypto`, `random`, `encoding` (Base64, hex, CSV, TOML, YAML, XML escapes), `semver`, `net` (TCP/UDP), `https` (through the system curl) | done |
| Collections: set, queue, stack, sorted map | planned |
| Paths, environment, exit codes, processes | done (`@clpp.path`, `env`, `process`, `sys`) |
| Regular expressions | done (`@clpp.regex`) |
| Networking / HTTP | done (`@clpp.net`, `@clpp.https`) |

## 6. Proposals

| Feature | Sketch |
| --- | --- |
| Errors as values | `Result<T, E>` plus a postfix `?` that propagates the error; `try`/`catch` stays |
| Interfaces | `def Named = { string Describe() }`, satisfied by any def with those members |
| Tagged unions | `def Shape = Circle \| Square`, taken apart with `match` |
| `defer` | `defer file.Close()` runs when the block ends |
| `comptime` | `number size = comptime { return 1024 * 512 }` is evaluated by the compiler |
| FFI | `extern "C" { u32 get_system_ticks() }` |
| Arena allocation | Free a whole block of memory at once, at the end of a frame or task |
| Hygienic macros | `macro Serialize(Target) { ... }` |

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
| Tutorial site (`docs/learn`), reference pages (`docs/reference`) | done |
| CONTRIBUTING guide | planned |
| Formal grammar (EBNF) and language specification | planned |
| Versioning and stability policy, changelog | planned |

## Suggested order

1. **Memory model:** pick tracing GC, refcount + cycle collector, or arenas, before
   programs start to rely on today's behaviour.
2. **Interfaces and enforced `public`/`private`:** contracts between defs without
   inheritance, and real encapsulation.
3. **Typed errors:** `Result<T, E>` + `?`, or error defs that `catch` can tell apart.
4. **Type checker in CL++:** move the Rust checker into `src/checker` so the
   compiler is fully self-hosted.
5. **Editor:** find references and rename, then signature help, inlay hints and
   quick fixes.
6. **Test framework and project build:** `assert`, per-function tests, `clpp build`
   over a folder, then the package manager.
7. **Iterators, `defer`, tagged unions**, then the debugger (DAP) and REPL.
8. Concurrency, FFI, macros/comptime, LLVM.
