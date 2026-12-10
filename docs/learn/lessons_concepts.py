"""Lessons on rules and design: abstract/final defs, typed errors, exporting
types, number and collection rules, good practices, performance and how
CL++ is built. Every example runs when the site is built."""

import json
import pathlib

_ROOT = pathlib.Path(__file__).resolve().parents[2]


def _benchmark_rows():
    data = json.loads((_ROOT / "benchmarks" / "results.json").read_text(encoding="utf-8"))
    rows = [["Program", "What it measures", "Interpreter (s)", "VM (s)", "VM is"]]
    for r in data["results"]:
        rows.append([f"`{r['name']}`", r["what"], f"{r['interpreter']:.3f}", f"{r['vm']:.3f}", f"{r['speedup']}x faster"])
    return rows, data


_BENCH_ROWS, _BENCH = _benchmark_rows()


ABSTRACT_FINAL = {"title": "Abstract and Final Defs", "menu": "CL++ Abstract and Final", "blocks": [
    ("p", "Two words change what a def may be used for. `abstract def` is only a base and a type: it describes what every child has, but nobody creates it directly. `final def` is complete as it is: no def may inherit from it."),
    ("h2", "abstract def"),
    ("p", "An abstract def can be a variable, parameter or array type, and its methods can call methods the children override. Creating it (`Shape { }` or `Shape s = { }`) is an error, found by the checker before the program runs."),
    ("example", '''abstract def Shape {
    string Name

    float Area() {
        return 0.0
    }

    string Describe() {
        return `${@Name}: ${@Area()}`
    }
}

def Square:Shape {
    float Side = 1.0

    float Area() {
        return @Side * @Side
    }
}

def Circle:Shape {
    float Radius = 1.0

    float Area() {
        return 3.14 * @Radius * @Radius
    }
}

array<Shape> shapes = { Square { Name = "square", Side = 2.0 }, Circle { Name = "circle" } }
for (Shape s in shapes) {
    post(s.Describe())
}'''),
    ("error", '''abstract def Shape {
    string Name
}
Shape s = Shape { Name = "nothing" }'''),
    ("h2", "final def"),
    ("p", "A final def can be created and used normally; inheriting from it is an error. Use it when a def has rules that a child could break (a currency, an id, a value with checked limits)."),
    ("example", '''final def Coin {
    number Cents

    string Show() {
        return `$${@Cents / 100}.${@Cents % 100}`
    }
}

Coin price = { Cents = 1250 }
post(price.Show())'''),
    ("error", '''final def Coin {
    number Cents
}
def FakeCoin:Coin {
    bool Fake
}'''),
    ("table", [
        ["Kind", "Can be created", "Can be inherited from", "Use it for"],
        ["`def`", "yes", "yes", "most types"],
        ["`abstract def`", "no", "yes", "a common base: shapes, entities, commands"],
        ["`final def`", "yes", "no", "complete types whose rules must not change"],
    ]),
    ("list", [
        "**A def has one base.** To ask for members from several defs, write an interface: `def Both = A & B` (see Inheritance).",
        "`abstract final def` is an error: it could never be used.",
        "**When not to use abstract:** if the base makes sense as an object by itself, keep it a plain def.",
    ]),
]}

TYPED_ERRORS = {"title": "Typed Errors", "menu": "CL++ Typed Errors", "blocks": [
    ("p", "`report` can raise an object of a def instead of text. A `catch` with a type only takes errors of that def, or of a def that inherits from it, so one `try` can treat each kind of problem its own way."),
    ("example", '''def GameError {
    string Message
}
def NotFound:GameError {
    string Key
}
def NoMoney:GameError {
    number Missing
}

void Buy(string item, number coins) {
    if (item != "sword") {
        report(NotFound { Message = "no such item", Key = item })
    }
    if (coins < 50) {
        report(NoMoney { Message = "too poor", Missing = 50 - coins })
    }
}

string Try(string item, number coins) {
    try {
        Buy(item, coins)
        return "bought " .: item
    } catch (NotFound e) {
        return "unknown item " .: e.Key
    } catch (NoMoney e) {
        return `need ${e.Missing} more coins`
    } catch (e) {
        return "other error: " .: e
    }
}

post(Try("sword", 80))
post(Try("bow", 80))
post(Try("sword", 20))'''),
    ("list", [
        "**Order matters:** clauses are tried from the top; put the most specific defs first and `catch (e)` last.",
        "**No matching clause:** the error goes on to the next `try` outside, object included.",
        "**Runtime errors** (index out of range, division by zero) are text, not objects: only an untyped `catch (e)` takes them.",
        "**Message:** `catch (e)` on an object gives `\"NotFound: no such item\"` (the def name and its `Message` field).",
        "`catch` without parentheses takes everything and ignores the details.",
    ]),
]}

EXPORTING = {"title": "Exporting Types", "menu": "CL++ Exporting Types", "blocks": [
    ("p", "A linked file shares only what it marks `export`: functions, defs, enums, aliases and constants. Everything else stays private to the file, which keeps helpers out of other files' way."),
    ("example", '''link "./shop.clp" as Shop

Shop.Item sword = { Name = "sword", Price = 50 }
Shop.Money budget = 120
post(Shop.CanBuy(sword, budget))
post(Shop.Category::Weapon)
post(Shop.TAX)''', {"shop.clp": '''export enum class Category {
    Weapon,
    Food
}

export def Item {
    string Name
    number Price
    Category Kind = Category::Weapon
}

export def Money = number

export const number TAX = 10

number WithTax(number price) {
    return price + price * TAX / 100
}

export bool CanBuy(Item item, Money money) {
    return WithTax(item.Price) <= money
}
'''}),
    ("error", '''link "./shop.clp" as Shop
post(Shop.WithTax(10))''', {"shop.clp": '''number WithTax(number price) {
    return price
}
'''}),
    ("h2", "Ways a file can share"),
    ("table", [
        ["Write in the file", "Use from the other file"],
        ["`export def Item { }`", "`Shop.Item x = { ... }`, `Shop.Item { ... }`"],
        ["`export abstract def Base { }`", "`def Mine:Shop.Base { }`"],
        ["`export enum class Kind { A, B }`", "`Shop.Kind::A`"],
        ["`export def Money = number`", "`Shop.Money budget = 10`"],
        ["`export def Named = { string Name }` (interface)", "`void Show(Shop.Named thing)`"],
        ["`export number Total(...)`", "`Shop.Total(...)`"],
        ["`export const number TAX = 10`", "`Shop.TAX`"],
        ["`return { Version = 2, Hello = func ... }`", "`Shop.Version`, `Shop.Hello()`"],
        ["`return func (...) -> T { }`", "`Shop(...)`"],
    ]),
    ("list", [
        "**Good practice:** export the types and functions other files need; keep helpers private. A small export list is easier to change later.",
        "A def's fields and methods do not need `export`: exporting the def shares all of it.",
        "Links can form chains (a file linking a file): types travel through them, including inheritance from a def two links away.",
    ]),
]}

NUMBER_RULES = {"title": "Number Rules", "menu": "CL++ Number Rules", "blocks": [
    ("p", "These rules decide every numeric result. They are the same in the interpreter and in the VM."),
    ("table", [
        ["Situation", "Rule", "Example"],
        ["whole numbers `+ - *`", "stay whole; a sized type wraps around on overflow", "`u8 x = 250` then `x += 10` gives `4`"],
        ["whole `/` whole", "whole result, rounded toward zero (like C, Rust, Java)", "`7 / 2` is `3`, `-7 / 2` is `-3`"],
        ["`%`", "remainder with the sign of the left side", "`-7 % 3` is `-1`, `7 % -3` is `1`"],
        ["whole and float together", "the computation is a float", "`7 / 2.0` is `3.5`"],
        ["`f16`/`f32` in a computation", "computed in 64 bits, rounded when stored in an `f16`/`f32` variable", "`f32 x = 0.1` then `post(x)` is `0.1`"],
        ["float into a whole type", "never automatic: use `Math.floor`, `round` or `trunc`", "`number n = Math.round(2.6)`"],
        ["literal out of range", "error before the program runs", "`u8 x = 300`, `256u8`"],
        ["whole division by zero", "runtime error", "`10 / 0`"],
        ["float division by zero", "infinity or NaN (IEEE 754)", "`1.0 / 0.0`, `0.0 / 0.0`"],
        ["NaN in comparisons", "every comparison is false, `!=` is true", "`Math.nan == Math.nan` is `false`"],
        ["NaN in `sort`", "goes after every number", "`{3.0, NaN, 1.0}` sorts to `{1.0, 3.0, NaN}`"],
    ]),
    ("example", '''link @clpp.math as Math

post(7 / 2 .: " " .: 7 / 2.0 .: " " .: -7 % 3)
u8 small = 250
small += 10
post(small)
f32 ratio = 0.1
post(ratio)
post(Math.round(2.5) .: " " .: Math.floor(-2.5))
array<float> values = { 3.0, Math.nan, 1.0 }
sort(values)
post(values)'''),
    ("h2", "A warning you will meet"),
    ("p", "Storing a division of two whole numbers in a float loses the fraction before the float exists. The checker warns about it:"),
    ("example", '''number total = 7
float half = total / 2.0
post(half)'''),
    ("tip", "`float half = total / 2` gives a warning and the value 3.0; write `total / 2.0` or `(float total) / 2`."),
]}

COLLECTION_RULES = {"title": "Collection Rules", "menu": "CL++ Collection Rules", "blocks": [
    ("p", "How arrays and dictionaries behave in the situations that surprise people coming from other languages."),
    ("table", [
        ["Situation", "Rule"],
        ["`a == b` on arrays, dictionaries, objects", "the same object (reference), like Lua and Java; compare contents yourself"],
        ["`a == b` on numbers, text, bools, enums", "the same value"],
        ["assigning an array or object", "shares it; use `Table.copy` for an independent copy"],
        ["ranges `a .. b`", "include `a`, exclude `b`; `3 .. 0` is empty"],
        ["slices `items[a .. b]`", "same bounds as ranges; out of range is an error, like indexing"],
        ["dictionary order", "insertion order; a key removed and added again goes to the end"],
        ["changing a dictionary inside `for`", "the loop visits the keys as they were when it started"],
        ["`freeze`", "shallow: the table is read-only, tables inside it are not"],
    ]),
    ("example", '''link @clpp.table as Table

array<number> a = { 1, 2 }
array<number> b = a
array<number> c = Table.copy(a)
push(b, 3)
post(a)
post(a == b)
post(a == c)

dictionary<string, number> order = { z = 1, a = 2 }
remove(order, "z")
order["z"] = 3
post(order)

for (string key in order) {
    order["new"] = 0
    post("visit " .: key)
}
post(len(order))'''),
]}

PRACTICES = {"title": "Good Practices", "menu": "CL++ Good Practices", "group": "Performance", "blocks": [
    ("p", "Habits that keep CL++ programs correct, readable and fast."),
    ("h2", "Types"),
    ("list", [
        "**Write types on functions and fields;** let `auto` infer local variables when the type is obvious.",
        "**Prefer `optional<T>` to magic values** (`-1`, `\"\"`) for \"no value\". Then `if (x)` / `guard (x != null)` make the check visible.",
        "**Use sized numbers only when the size matters** (network data, files, memory-heavy arrays). `number` and `float` are the defaults.",
        "**Use enums, not strings, for fixed choices:** `match` then checks every case is covered.",
    ]),
    ("h2", "Defs"),
    ("list", [
        "**Keep inheritance shallow** (one or two levels). Mark bases `abstract` and leaves that must not change `final`.",
        "**Interfaces (`def X = { ... }`) for \"anything that can do this\";** inheritance for \"is a kind of\".",
        "**Objects are shared:** copy before changing something another part of the program also holds.",
    ]),
    ("h2", "Errors"),
    ("list", [
        "**Report objects** (`report(NotFound { ... })`) when callers must tell errors apart; text is fine for messages only people read.",
        "**Catch where you can do something** about the error; let the rest reach the top, where the message shows the line and the call stack.",
        "**`guard` for preconditions** at the start of a function keeps the main path unindented.",
    ]),
    ("h2", "Modules"),
    ("list", [
        "**One subject per file,** `export` only what other files need.",
        "**`freeze` shared configuration** so no module changes it by accident.",
        "**Run `clpp-boot check` (the editor does it while you type):** it finds unknown types, missing returns, wrong arguments and unreachable code before the program runs.",
    ]),
]}

PERFORMANCE = {"title": "Writing Fast CL++", "menu": "CL++ Performance", "blocks": [
    ("p", "CL++ runs in two ways: `clpp-boot file.clp` interprets the program directly (starts instantly, best while developing), and `clpp-boot build file.clp --run` compiles it to bytecode for the register VM (faster for long runs). Both give the same results; the golden tests check that for every program."),
    ("h2", "Measured"),
    ("p", f"Times on {_BENCH['machine']}, best of {_BENCH['runs']} runs ({_BENCH['date']}), produced by `python benchmarks/run.py`, which also checks both outputs are equal:"),
    ("table", _BENCH_ROWS),
    ("h2", "What makes programs fast"),
    ("list", [
        "**Use the VM for long runs:** function calls and object fields are where it gains most (inline caches remember where each field is).",
        "**Numbers are the fast path:** arithmetic and comparisons between two whole numbers or two floats skip every lookup in the VM; `push`, `len`, `for` and `match` over enum values do not build argument lists; defaults written as constants (`float Speed = 1.5`) are copied into a new object without running any code.",
        "**Change collections in place in loops** (`push`, `sort`, `arr[i] = x`); `Table.*` functions copy the whole collection on every call.",
        "**Join text once:** collect pieces in an array and `Text.join`; `.:` in a loop copies the text every time.",
        "**Keep values in locals** inside hot loops instead of reading `a.b.c` repeatedly.",
        "**Measure with `Time.clock()`** around the part you change; guesses about speed are often wrong.",
        "**Dictionaries are hashed:** looking up, changing or removing a key does not walk the other keys, also with thousands of them (text, number and bool keys; object keys are compared one by one).",
    ]),
    ("h2", "Find the slow part: --profile"),
    ("p", "`clpp-vm --profile` runs the program and then prints, on the error output, how many instructions each function ran, its share of the total and how many times it was called. Start with the function at the top: that is where the time goes. The program's own output is unchanged, and without `--profile` nothing is counted."),
    ("syntax", '''> clpp-boot build game.clp --profile --run

profile: 26,514,987 instructions in 2.672s
   instructions   share       calls  function
      3,938,340   14.9%     196,627  lexer$Lexer.Advance
      2,317,753    8.7%      32,051  lexer$Lexer.SkipTrivia
      ...
          count   share  instruction
      5,096,801   19.2%  GETF
      3,971,255   15.0%  BIN'''),
    ("p", "This is how the CL++ compiler got 9 times faster: the profile showed the lexer trying every symbol rule for each character and the parser looking ahead to the end of the file. The instruction table says what kind of work it is: many `GETF` means field reads (keep them in locals), many `CALLM` means small method calls."),
    ("example", '''link @clpp.time as Time
link @clpp.text as Text

float start = Time.clock()
array<string> parts = {}
for (number i in 0 .. 2000) {
    push(parts, `${i}`)
}
string joined = Text.join(parts, ",")
float elapsed = Time.clock() - start
post(len(joined) .: " characters")
post(elapsed >= 0.0)'''),
    ("h2", "What is checked for you"),
    ("list", [
        "Bytecode is verified before it runs: registers, jumps and calls are checked, so a broken `.clpb` file gives an error instead of crashing.",
        "Recursion is limited to 20,000 calls in both runtimes; deeper recursion stops with a short call stack.",
        "Memory is reference counted with a cycle collector: objects that only point to each other are freed too.",
    ]),
]}

HOW_BUILT = {"title": "How CL++ Is Built", "menu": "How CL++ Is Built", "blocks": [
    ("p", "CL++ compiles itself: its compiler is written in CL++. A small program in Rust (the bootstrap) is enough to start it, and also gives the editor its language server."),
    ("table", [
        ["Part", "Written in", "What it does"],
        ["`src/lexer`, `src/parser`, `src/ast`", "CL++", "turn source text into a syntax tree"],
        ["`src/codegen`", "CL++", "turns the tree into bytecode for the VM"],
        ["`src/checker`", "CL++", "the type checker moved from Rust: finds every error of the error test file, compared by `clpp-boot selfcheck`"],
        ["`clpp-boot`", "Rust", "interpreter, type checker, formatter, language server, test runner"],
        ["`clpp-vm`", "Rust", "register virtual machine that runs `.clpb` bytecode"],
        ["`@clpp` modules", "Rust", "shared by the interpreter and the VM, so they behave the same"],
    ]),
    ("h2", "Self-hosting check"),
    ("p", "`clpp-boot bootstrap` compiles the compiler three times: with the interpreter (stage 1), then with the VM running stage 1 (stage 2), then with stage 2 (stage 3). The three bytecode files must be identical, which proves the compiler compiles itself correctly and deterministically."),
    ("h2", "How a program is checked"),
    ("list", [
        "**Lexer and parser:** syntax, with messages that name the CL++ way when you write another language's (`//`, `&&`, `let`, `new`).",
        "**Names:** unknown variables, types and modules, with \"did you mean\" suggestions.",
        "**Types (gradual):** what can be proven wrong is an error; what cannot be known (`auto` from JSON) is accepted.",
        "**Flow:** missing returns, unreachable code, null checks that narrow `optional` values.",
    ]),
    ("h2", "Tests that keep it honest"),
    ("list", [
        "**Golden tests:** each program runs in the interpreter and in the VM; both outputs must equal the saved `.out` file.",
        "**Type error tests:** a file of wrong programs where every expected error is written next to its line.",
        "**`clpp-boot selfcheck`:** runs the checker written in CL++ next to the Rust one; every error it reports must be one the Rust checker reports too, on the same line.",
        "**Unit tests** for the VM verifier, completion, auto-import and the cycle collector.",
        "**The site itself:** every example on these pages is run and type-checked when the site is built, and every built-in function must have an example.",
    ]),
]}

EDITOR_MORE = {"title": "Editor Productivity", "menu": "CL++ Editor Productivity", "blocks": [
    ("p", "What the CL++ language server does while you type in VS Code (or any editor that speaks LSP)."),
    ("table", [
        ["Feature", "How to use it"],
        ["Completion", "type a name, `obj.`, `@`, `Enum::`, or inside `Type { }` for the fields still missing (inherited ones too)"],
        ["Auto-import", "type `Math`, `Regex` or a file's name and press Enter: the `link` line is added at the top"],
        ["Imported names", "type `Hero` (exported by heroes.clp) and the completion writes `Heroes.Hero` and adds the link"],
        ["Link underline", "a working `link` is underlined; Ctrl+click opens the file or the module's documentation"],
        ["Errors while typing", "the same checks as `clpp-boot check`, with the suggested fix"],
        ["Hover", "the type, signature and doc comment of what is under the cursor"],
        ["Go to definition", "F12 on a name, also across linked files"],
        ["Format Document", "Shift+Alt+F lays out the file the standard way"],
        ["Find all references", "Shift+F12 on a name: every use of that declaration, in this file and in the project's files (a local or a parameter only in its function)"],
        ["Rename symbol", "F2 on a name: renames the declaration and every use, across files; keywords and invalid names are refused, and built-ins and standard modules cannot be renamed"],
        ["Signature help", "type `(` or `,` in a call: the signature appears with the current parameter in bold (functions, methods, `Math.sqrt`, built-ins, `Shape::Circle(...)`)"],
        ["Quick fixes", "Ctrl+. on an error: \"Change to 'health'\" from a did-you-mean, \"Add 'link @clpp.math as Math'\" for a standard module, `nil` to `null`, `True` to `true`"],
        ["Inlay hints", "`auto total = Clamp(1, 2, 3)` shows `: number` after the name, and `for (auto x in ...)` the item type"],
    ]),
    ("p", "Completion offers every type too: typing `f` lists `f16`, `f32`, `f64`, `float` and `func`; `u` lists the unsigned types."),
    ("p", "Names bound by a `match` case (`Shape::Circle(radius) =>`) are offered inside that case only."),
    ("h2", "Several syntax errors at once"),
    ("p", "After a syntax error the parser skips to the next statement and goes on, so `clpp-boot check` and the editor list every broken line of a file (up to 20) instead of stopping at the first one. When only one line is broken, the rest of the file is still type checked."),
    ("h2", "Other editors: Tree-sitter"),
    ("p", "`editors/tree-sitter-clpp` is a Tree-sitter grammar for CL++ with highlight queries, for editors that color code with Tree-sitter (Neovim, Helix, Zed) and for GitHub. The generated parser is in `src/`, so editors can build it without the Tree-sitter CLI. For errors, completion and hover in those editors, point their LSP client at `clpp-boot lsp`."),
    ("list", [
        "**Neovim (nvim-treesitter):** register the parser with `require('nvim-treesitter.parsers').get_parser_configs().clpp = { install_info = { url = '<repo>/editors/tree-sitter-clpp', files = { 'src/parser.c' } }, filetype = 'clpp' }`, add `vim.filetype.add({ extension = { clp = 'clpp' } })`, run `:TSInstall clpp`, and copy `queries/highlights.scm` to `queries/clpp/` in your config.",
        "**Helix:** add a `[[language]]` with `name = \"clpp\"`, `file-types = [\"clp\"]`, `language-servers = [\"clpp\"]` (`command = \"clpp-boot\"`, `args = [\"lsp\"]`) and a `[[grammar]]` whose source is the `editors/tree-sitter-clpp` folder; then `hx --grammar build` and copy the queries to `runtime/queries/clpp/`.",
        "**Trying it:** in `editors/tree-sitter-clpp`, `tree-sitter generate` rebuilds the parser, `tree-sitter test` runs the cases in `test/corpus/`, and `tree-sitter parse file.clp` shows the tree of any file.",
    ]),
]}


VISIBILITY = {"title": "Private and Public", "menu": "CL++ Private and Public", "blocks": [
    ("p", "Members of a def are public unless marked. `!private` hides them from code outside the def: only methods of the def, and of defs that inherit from it, can read, change or call them. The checker reports any other use before the program runs, and the editor does not offer private members outside the def."),
    ("h2", "Two ways to write it"),
    ("list", [
        "**A section:** `!private` alone on a line makes every member below it private, until `!public`.",
        "**One member:** `!private number Pin = 0` on one line marks only that member.",
    ]),
    ("example", '''def Account {
    string Owner
    !private
    number Balance = 0
    array<string> History = {}
    !public

    void Deposit(number amount) {
        guard (amount > 0) else {
            return
        }
        @Balance += amount
        @Log(`+${amount}`)
    }

    number Total() {
        return @Balance
    }

    !private void Log(string entry) {
        push(@History, entry)
    }
}

Account ada = { Owner = "Ada" }
ada.Deposit(50)
ada.Deposit(-10)
post(ada.Total())'''),
    ("error", '''def Account {
    !private number Balance = 0
}
Account ada = {}
post(ada.Balance)'''),
    ("h2", "Creating objects"),
    ("p", "A private field cannot be set in `Type { ... }` from outside: it starts with its default and changes only through the def's methods. That is what keeps rules like \"the balance never goes below zero\" true."),
    ("list", [
        "**When to use:** state with rules (balances, health, inventories), helpers that are not part of what the def offers.",
        "**When not to:** plain data holders (a point, a setting) where every field is meant to be read and written.",
        "Inheriting defs see private members, like `protected` in C# and Java; there is no stricter level.",
    ]),
]}


OPERATORS = {"title": "Operators on Defs", "menu": "CL++ Operators on Defs", "blocks": [
    ("p", "A def can give meaning to `+ - * / % == <` and to the unary `-` by declaring a method named `operator` followed by the symbol. Then `a + b` calls `a`'s `operator +` with `b`."),
    ("example", '''def Vec2 {
    float X
    float Y

    Vec2 operator +(Vec2 other) {
        return Vec2 { X = @X + other.X, Y = @Y + other.Y }
    }

    Vec2 operator *(float k) {
        return Vec2 { X = @X * k, Y = @Y * k }
    }

    Vec2 operator -() {
        return Vec2 { X = -@X, Y = -@Y }
    }

    bool operator ==(Vec2 other) {
        return @X == other.X and @Y == other.Y
    }

    string Show() {
        return `(${@X}, ${@Y})`
    }
}

Vec2 position = { X = 1.0, Y = 2.0 }
Vec2 velocity = { X = 0.5, Y = -1.0 }
position += velocity * 2.0
post(position.Show())
post((-position).Show())
post(position == Vec2 { X = 2.0, Y = 0.0 })'''),
    ("h2", "The derived operators"),
    ("p", "Declare `==` and `<`; the others follow: `a != b` is `not (a == b)`, `a > b` is `b < a`, `a <= b` is `not (b < a)` and `a >= b` is `not (a < b)`. `+=` and the other compound assignments use the same methods."),
    ("example", '''def Version {
    number Major
    number Minor

    bool operator <(Version other) {
        return @Major < other.Major or (@Major == other.Major and @Minor < other.Minor)
    }
}

Version installed = { Major = 1, Minor = 4 }
Version latest = { Major = 1, Minor = 10 }
post(installed < latest)
post(latest >= installed)
post(installed > latest)'''),
    ("error", '''def Point {
    float X
}
Point a = { X = 1.0 }
Point b = { X = 2.0 }
post(a + b)'''),
    ("list", [
        "**When to use:** values with real arithmetic: vectors, money, versions, fractions, colors.",
        "**When not to:** when the operation is not obvious from the symbol: a method with a name (`Merge`, `Apply`) reads better.",
        "`==` on a def without `operator ==` compares identity (the same object); comparing with `null` never calls the method.",
        "Children inherit their base's operators.",
    ]),
]}


VALUE_DEFS = {"title": "Value Defs", "menu": "CL++ Value Defs", "blocks": [
    ("p", "`value def` declares a type whose objects never change after they are created, and whose `==` compares the fields. A value behaves like a number: passing it around never lets someone else change your copy. Vectors, colors, money and dates are values."),
    ("example", '''value def Vec2 {
    float X
    float Y

    Vec2 operator +(Vec2 other) {
        return Vec2 { X = @X + other.X, Y = @Y + other.Y }
    }

    Vec2 WithX(float x) {
        return Vec2 { X = x, Y = @Y }
    }
}

Vec2 a = { X = 1.0, Y = 2.0 }
Vec2 b = { X = 1.0, Y = 2.0 }
post(a == b)
Vec2 start = a
a += Vec2 { X = 10.0, Y = 0.0 }
post(start.X .: " " .: a.X)
post(a.WithX(0.0).X)'''),
    ("error", '''value def Vec2 {
    float X
    float Y
}
Vec2 a = { X = 1.0, Y = 2.0 }
a.X = 5.0'''),
    ("table", [
        ["", "`def`", "`value def`"],
        ["fields change", "yes", "no: create a new value (a method like `WithX` helps)"],
        ["`a == b`", "the same object", "the same fields"],
        ["`b = a` then changing", "both names see the change", "nothing to change: `a = a + d` makes a new value"],
        ["use for", "things with identity: a player, an account", "plain values: a position, a color, an amount"],
    ]),
    ("list", [
        "**Performance:** on the VM a value def with up to 3 `number` or `float` fields (and defaults that are constants) lives in the registers, like a number: creating one allocates nothing. `Vec2` and `Vec3` work this way; bigger value defs, or ones with a `string` or another def as a field, are allocated like objects.",
        "Value defs pair well with `operator` methods (see Operators on Defs).",
    ]),
]}

# (insert after this lesson, lessons)
VECTORS = {"title": "Vectors", "menu": "CL++ Vectors", "blocks": [
    ("p", "`link @clpp.vec` gives `Vec2`, `Vec3` and `Vec4`: positions, directions, speeds and colors. They are value defs with operators, so `a + b` adds two vectors and `a == b` compares their fields. The module is written in CL++ itself (`std/vec.clp`): open it to see how it works."),
    ("example", '''link @clpp.vec

Vec.Vec2 position = Vec.V2(3.0, 4.0)
Vec.Vec2 speed = Vec.Vec2 { X = 1.0, Y = -0.5 }

post((position + speed).Show())
post((speed * 2.0).Show())
post((-position).Show())
post(position.Length())
post(position.Normalize().Show())
post(position == Vec.V2(3.0, 4.0))'''),
    ("p", "Without `as`, the link is named `Vec`. `Vec.V2(x, y)`, `Vec.V3(x, y, z)` and `Vec.V4(x, y, z, w)` are short ways to create one; `Vec.Vec2 { X = 1.0, Y = 2.0 }` also works."),
    ("h2", "Moving things"),
    ("p", "A vector never changes. `p += speed` stores a new vector in `p`, and any other variable holding the old one keeps it. That makes them safe to pass around and to keep as fields."),
    ("example", '''link @clpp.vec

def Ship {
    string Name
    Vec.Vec2 At
    Vec.Vec2 Speed
}

Ship ship = Ship { Name = "Kestrel", At = Vec.V2(0.0, 0.0), Speed = Vec.V2(2.0, 1.0) }
Vec.Vec2 start = ship.At
for (number step in 0 .. 3) {
    ship.At += ship.Speed
}
post(`${ship.Name} moved from ${start.Show()} to ${ship.At.Show()}`)
post(ship.At.Distance(start))

<< Halfway between two points.
post(Vec.V2(0.0, 0.0).Lerp(Vec.V2(10.0, 4.0), 0.5).Show())'''),
    ("h2", "3D"),
    ("example", '''link @clpp.vec as V

V.Vec3 right = V.V3(1.0, 0.0, 0.0)
V.Vec3 up = V.V3(0.0, 1.0, 0.0)
post(right.Cross(up).Show())
post(right.Dot(up))
post((right * 3.0 - up).Show())'''),
    ("h2", "Reference"),
    ("table", [
        ["Member", "Vec2", "Vec3", "Vec4", "What it does"],
        ["`a + b`, `a - b`", "yes", "yes", "yes", "adds or subtracts field by field"],
        ["`a * k`, `a / k`", "yes", "yes", "`*` only", "scales by a float"],
        ["`-a`", "yes", "yes", "no", "the opposite direction"],
        ["`a == b`, `a != b`", "yes", "yes", "yes", "same fields (value def)"],
        ["`Dot(b)`", "yes", "yes", "yes", "dot product: `1` same direction, `0` perpendicular (for unit vectors)"],
        ["`Cross(b)`", "float", "Vec3", "no", "2D: the z of the 3D cross product (positive when `b` is to the left); 3D: the perpendicular vector"],
        ["`Length()`", "yes", "yes", "yes", "the size"],
        ["`Distance(b)`", "yes", "yes", "no", "the length of `b - a`"],
        ["`Normalize()`", "yes", "yes", "no", "same direction, length 1 (a zero vector stays zero)"],
        ["`Lerp(b, t)`", "yes", "yes", "no", "the point a fraction `t` of the way to `b`"],
        ["`Angle()`", "yes", "no", "no", "the angle in radians from the +X axis"],
        ["`Rotate(r)`", "yes", "no", "no", "turned by `r` radians"],
        ["`Show()`", "yes", "yes", "yes", "text such as `(3.0, 4.0)`"],
    ]),
    ("error", '''link @clpp.vec
Vec.Vec2 p = Vec.V2(1.0, 2.0)
p.X = 5.0'''),
    ("list", [
        "**Fields are fixed:** to change one coordinate, create a new vector: `Vec.V2(5.0, p.Y)`.",
        "**Where the file lives:** `clpp-boot` finds `std/` next to itself (or the folder in the `CLPP_STD` environment variable). The checker, the editor and the compiler all read it, so completion and hover show the vector methods.",
        "The editor adds the link for you: type `Vec` and press Enter.",
    ]),
]}

DEFER = {"title": "Defer", "menu": "CL++ Defer", "blocks": [
    ("p", "`defer` schedules code to run when the current block ends, however it ends: at the closing `}`, on `return`, `break` or `continue`, or because of an error. Write the cleanup right next to the setup, and it can never be forgotten on an early return."),
    ("example", '''void Save(string name) {
    post("open " .: name)
    defer post("close " .: name)
    post("write " .: name)
}
Save("game.sav")'''),
    ("p", "`defer` takes one statement or a block `{ ... }`. Several defers run in reverse order, the last one first, like closing nested doors."),
    ("example", '''void Steps() {
    defer post("third")
    defer {
        post("second")
    }
    post("first")
}
Steps()'''),
    ("h2", "Early returns and errors"),
    ("p", "The value of a `return` is taken first, then the defers run, so a defer cannot change what is returned. When the block fails, the defers run and then the error goes on to the nearest `catch`."),
    ("example", '''number Load(number slot) {
    defer post("unlock slot " .: slot)
    if (slot < 0) {
        return -1
    }
    if (slot > 9) {
        report("no slot " .: slot)
    }
    return slot * 10
}

post(Load(-3))
post(Load(2))
try {
    Load(12)
} catch (e) {
    post("caught: " .: e)
}'''),
    ("h2", "Blocks and loops"),
    ("p", "A defer belongs to the block where it is written, not only to functions. In a loop, each iteration is a block, so the defer runs at the end of every iteration, also on `continue` and `break`."),
    ("example", '''for (number i in 0 .. 4) {
    defer post("end of " .: i)
    if (i == 1) {
        continue
    }
    if (i == 2) {
        break
    }
    post("work " .: i)
}'''),
    ("p", "A defer sees the variables declared before it, with their values when it runs. Here the object field changes back when `Use` ends:"),
    ("example", '''def Door {
    bool Open
    void Use() {
        @Open = true
        defer @Open = false
        post("inside, open: " .: @Open)
    }
}
Door d = Door { Open = false }
d.Use()
post("after, open: " .: d.Open)'''),
    ("h2", "Rules"),
    ("error", '''number Leave() {
    defer {
        return 1
    }
    return 2
}'''),
    ("list", [
        "**A defer cannot jump out:** `return` inside a defer, and `break`/`continue` of a loop outside it, are errors. A loop inside the defer can use them normally.",
        "**Not at the top of a file:** a defer needs a block to end; write it inside a function or a `{ }` block.",
        "**An error inside a defer** replaces how the block was ending (like Java's `finally`): it becomes the error the caller sees.",
        "**Compared with other languages:** like Swift's `defer` (per block), where Go's runs at the end of the function. In CL++ a defer in the function body is the Go case.",
        "**Cost:** each defer opens one error handler; the code is compiled inline at each way out of the block, with no extra call.",
    ]),
]}

ITERATORS = {"title": "Iterators", "menu": "CL++ Iterators", "blocks": [
    ("p", "A `for (T x in value)` loop also works over your own defs. Give the def a method `array<T> Items()` that returns the values to loop over: the loop calls it once, when it starts, and goes through what it returned."),
    ("example", '''def Inventory {
    array<string> Names

    array<string> Items() {
        return @Names
    }
}

Inventory bag = Inventory { Names = { "sword", "shield", "lantern" } }
for (string item in bag) {
    post("item: " .: item)
}'''),
    ("p", "The def decides what a loop sees. `Items()` can filter, sort or compute the values, and the code that loops does not need to know how they are stored:"),
    ("example", '''def Countdown {
    number From

    array<number> Items() {
        array<number> out = {}
        number n = @From
        while (n > 0) {
            push(out, n)
            n -= 1
        }
        return out
    }
}

for (number n in Countdown { From = 3 }) {
    post(n)
}
post("go!")'''),
    ("h2", "Inside the def, generics and inheritance"),
    ("p", "A method can loop over `@this`. A generic def returns `array<T>`, so the loop variable gets the right type, and a child def inherits `Items()` like any method."),
    ("example", '''def Bag<T> {
    array<T> Values

    array<T> Items() {
        return @Values
    }

    number Count() {
        number n = 0
        for (T value in @this) {
            n += 1
        }
        return n
    }
}

Bag<number> scores = Bag<number> { Values = { 7, 9, 4 } }
number best = 0
for (number s in scores) {
    if (s > best) {
        best = s
    }
}
post(best .: " of " .: scores.Count())'''),
    ("error", '''def Point {
    number X
}
for (number p in Point { X = 1 }) {
    post(p)
}'''),
    ("list", [
        "**The checker** reads the type from `Items()`: `for (string x in inventory)` is checked like a loop over `array<string>`. A def without `Items()`, or one whose `Items()` does not return an array, is an error.",
        "**`break`, `continue` and `defer`** work as in any loop. Nested loops over the same value call `Items()` once each.",
        "**Cost:** one method call when the loop starts; the loop itself is the normal array loop.",
    ]),
]}

ENUM_DATA = {"title": "Enums with Data", "menu": "CL++ Enums with Data", "blocks": [
    ("p", "An enum variant can carry fields, written like parameters: `Circle(float r)`. Each value says which variant it is and holds that variant's own fields. Other languages call this a tagged union (Rust enums, Swift enums with associated values)."),
    ("example", '''enum class Shape {
    Circle(float r),
    Rect(float w, float h),
    Point
}

Shape a = Shape::Circle(2.0)
Shape b = Shape::Rect(3.0, 4.0)
post(a)
post(b)
post(a == Shape::Circle(2.0))'''),
    ("p", "`match` takes a value apart. `Shape::Circle(r) =>` runs when the value is a Circle, and `r` holds its field, with the field's type. Write `_` for a field you do not need. A variant alone, `Shape::Circle =>`, matches any Circle."),
    ("example", '''enum class Shape {
    Circle(float r),
    Rect(float w, float h),
    Point
}

float Area(Shape s) {
    match (s) {
        Shape::Circle(r) => return 3.14 * r * r
        Shape::Rect(w, h) => return w * h
        Shape::Point => return 0.0
    }
    return 0.0
}

array<Shape> shapes = { Shape::Circle(1.0), Shape::Rect(2.0, 5.0), Shape::Point }
for (Shape s in shapes) {
    post(`${s}: ${Area(s)}`)
}

match (shapes[1]) {
    Shape::Rect(_, h) => post("height " .: h)
    _ => post("not a rect")
}'''),
    ("h2", "A function that returns a Result"),
    ("p", "Enums with data describe \"one of these, with its details\": the result of an operation, a message, a game event. A common use is a `Result`: the function says in its return type that it gives back either a value or an error, and whoever calls it handles each case with `match`. The checker makes sure no case is forgotten."),
    ("p", "Three steps: declare the enum, write the function that creates its variants (`return Result::Ok(...)` or `return Result::Err(...)`), and take the answer apart with `match`, where `value` and `message` get the fields."),
    ("example", '''enum class Result {
    Ok(number value),
    Err(string message),
    Pending
}

Result Divide(number a, number b) {
    if (b == 0) {
        return Result::Err("divisão por zero")
    }
    return Result::Ok(a / b)
}

match (Divide(84, 2)) {
    Result::Ok(value) => post("deu " .: value)
    Result::Err(message) => post("erro: " .: message)
    Result::Pending => post("ainda calculando")
}

match (Divide(1, 0)) {
    Result::Ok(value) => post("deu " .: value)
    Result::Err(message) => post("erro: " .: message)
    Result::Pending => post("ainda calculando")
}'''),
    ("list", [
        "`Ok(number value)` carries a number, `Err(string message)` a text, and `Pending` nothing: each variant has its own fields, or none.",
        "The function's return type is the enum (`Result Divide(...)`), so every `return` must give one of its variants.",
        "Leaving out a case (say `Result::Pending`) is an error: `match does not cover Result::Pending`. Write `_ => ...` to handle the rest at once.",
    ]),
    ("h2", "Events"),
    ("example", '''enum class Event {
    Hit(string target, number damage),
    Heal(number amount),
    Quit
}

array<Event> turn = { Event::Hit("slime", 12), Event::Heal(5), Event::Quit }
for (Event e in turn) {
    match (e) {
        Event::Hit(target, damage) => post(target .: " took " .: damage)
        Event::Heal(amount) => post("healed " .: amount)
        Event::Quit => post("bye")
    }
}'''),
    ("error", '''enum class Shape {
    Circle(float r),
    Point
}
Shape s = Shape::Circle("big")'''),
    ("list", [
        "**Creating:** `Shape::Circle(2.0)` needs one value per field, of the field's type. A variant without fields is written without `( )`.",
        "**Equality:** `==` compares the variant and every field.",
        "**Exhaustive:** a `match` without `_` must cover every variant (`match does not cover Shape::Point`).",
        "**Names belong to their case:** `r` in `Shape::Circle(r) =>` exists only in that case. A case that names fields has one pattern (no `A(x), B =>`).",
        "**Fields are read by `match`:** there is no `s.r`; this keeps every use of a field inside a check of the variant.",
        "Enums can be exported and used from other files: `Results.Outcome::Ok(value) =>` (see Exporting Types).",
    ]),
]}

COLLECTIONS = {"title": "Collections", "menu": "CL++ Collections", "blocks": [
    ("p", "`link @clpp.collections` adds four generic containers: `Set`, `Queue`, `Stack` and `SortedMap`. Create one with `{}` and the element types in `< >`. Each has `Items()`, so a `for` loop goes through it. The module is written in CL++ (`std/collections.clp`)."),
    ("h2", "Set"),
    ("p", "Values without repeats, in the order they were first added. `Add` tells whether the value was new."),
    ("example", '''link @clpp.collections

Collections.Set<string> seen = {}
for (string word in { "red", "blue", "red", "green", "blue" }) {
    if (not seen.Add(word)) {
        post("repeated: " .: word)
    }
}
post(seen.Count() .: " different words")
for (string word in seen) {
    post(word)
}

Collections.Set<string> warm = {}
warm.Add("red")
warm.Add("orange")
post(seen.Intersect(warm).Items())
post(seen.Difference(warm).Items())'''),
    ("h2", "Queue and Stack"),
    ("p", "A `Queue` gives values back in the order they came (first in, first out): turns, messages, a breadth-first search. A `Stack` gives the newest first (last in, first out): undo, nested brackets, a depth-first search. `Pop` on an empty one is an error; check `IsEmpty()` first."),
    ("example", '''link @clpp.collections

Collections.Queue<string> turns = {}
turns.Push("Ana")
turns.Push("Bia")
turns.Push("Caio")
while (not turns.IsEmpty()) {
    post("turn of " .: turns.Pop())
}

Collections.Stack<string> undo = {}
undo.Push("typed hello")
undo.Push("made it bold")
post("undo: " .: undo.Pop())
post("next undo: " .: undo.Peek())'''),
    ("h2", "SortedMap"),
    ("p", "A dictionary whose keys stay sorted (numbers or strings). Looping over it gives the keys, smallest first."),
    ("example", '''link @clpp.collections

Collections.SortedMap<number, string> scores = {}
scores.Set(320, "Bia")
scores.Set(150, "Ana")
scores.Set(990, "Caio")
for (number points in scores) {
    post(points .: " " .: scores.Get(points))
}
post("best: " .: scores.Get(scores.Last()))
post(scores.GetOr(1, "nobody"))'''),
    ("h2", "Reference"),
    ("table", [
        ["Type", "Members"],
        ["`Set<T>`", "`Add(v)` -> bool, `Has(v)`, `Remove(v)` -> bool, `Count()`, `IsEmpty()`, `Clear()`, `Items()`, `Union(s)`, `Intersect(s)`, `Difference(s)`"],
        ["`Queue<T>`", "`Push(v)`, `Pop()` (front), `Peek()`, `Count()`, `IsEmpty()`, `Clear()`, `Items()` (front to back)"],
        ["`Stack<T>`", "`Push(v)`, `Pop()` (top), `Peek()`, `Count()`, `IsEmpty()`, `Clear()`, `Items()` (top to bottom)"],
        ["`SortedMap<K, V>`", "`Set(k, v)`, `Get(k)`, `GetOr(k, fallback)`, `Has(k)`, `Remove(k)` -> bool, `Count()`, `IsEmpty()`, `First()`, `Last()`, `Keys()`, `ValuesInOrder()`, `Items()` (keys)"],
    ]),
    ("table", [
        ["Operation", "Cost"],
        ["`Set.Add`, `Has`, `Remove`", "a dictionary lookup"],
        ["`Queue.Push`, `Pop`; `Stack.Push`, `Pop`", "constant (the queue drops its used part now and then)"],
        ["`SortedMap.Get`, `Has`", "a dictionary lookup"],
        ["`SortedMap.Set` of a new key, `Remove`", "a binary search plus moving the keys after it"],
    ]),
    ("list", [
        "**Element types are checked:** `Collections.Set<number>` refuses `Add(\"seven\")`, and a loop variable must match the element type.",
        "**As a field,** create it: `Level { Enemies = {} }`. A field whose type is a def starts as `null`.",
        "Arrays and dictionaries are still the right choice for most lists and lookups (see Collection Rules); use these when the order of taking values out is the point.",
    ]),
]}

DEBUGGING = {"title": "Debugging", "menu": "CL++ Debugging", "blocks": [
    ("p", "VS Code can run a CL++ program step by step: stop on a line, look at the variables, then go on one statement at a time. Behind it is `clpp-boot debug`, a debug adapter (the Debug Adapter Protocol) over the interpreter, so other editors that speak DAP can use it too."),
    ("h2", "Start"),
    ("list", [
        "Open a `.clp` file and click in the margin left of a line number to set a breakpoint (a red dot).",
        "Press **F5**. Without a `launch.json`, the open file is debugged. The program runs until it reaches a breakpoint.",
        "The checker runs first: a program with errors does not start, and the errors appear in the Debug Console.",
    ]),
    ("table", [
        ["Key", "What it does"],
        ["F5", "continue to the next breakpoint (or the end)"],
        ["F10", "step over: the next statement here, running calls without stopping in them"],
        ["F11", "step into: stop at the first statement of the function being called"],
        ["Shift+F11", "step out: finish this function and stop in the caller"],
        ["Shift+F5", "stop the program"],
    ]),
    ("h2", "What you see"),
    ("list", [
        "**Variables:** *Locals* (parameters, local variables and `@this` inside a method) and *Globals*. Arrays, dictionaries, objects and enum values open to show their contents.",
        "**Call stack:** the functions running, innermost first, down to the file's top level.",
        "**Hover and Watch:** a name or a path such as `hero.Bag.Gold` or `items[0]` shows its value while paused.",
        "**Debug Console:** what the program prints with `post` and `warn`, and its error if it stops with one.",
    ]),
    ("h2", "launch.json"),
    ("p", "To pick the file, pass arguments or stop on the first line, add a configuration (Run > Add Configuration > CL++)."),
    ("syntax", '''{
    "type": "clpp",
    "request": "launch",
    "name": "Debug the game",
    "program": "${workspaceFolder}/game.clp",
    "args": ["--level", "3"],
    "stopOnEntry": false
}'''),
    ("list", [
        "The debugger runs the program in the interpreter (`clpp-boot`), the same one that runs `clpp-boot file.clp`.",
        "Variables of the paused function are shown; for the functions further down the stack, only their name and line.",
        "Several statements on one line pause once.",
    ]),
]}

PACKAGES = {"title": "Packages", "menu": "CL++ Packages", "blocks": [
    ("p", "A package is a folder of CL++ files that another project uses: from a git repository, or from a folder on your machine. The project lists them in `clpp.toml`, `clpp-boot install` fetches them, and `link \"pkg:name/file.clp\"` links a file of a package."),
    ("h2", "clpp.toml"),
    ("p", "Put it in the project's top folder. `[package]` names the project; `entry` is the file it starts from (by default `main.clp`). Each dependency is a table with `git` (and optionally `rev`, a tag, branch or commit) or `path`."),
    ("syntax", '''[package]
name = "game"
version = "0.1.0"
entry = "src/main.clp"

[dependencies.utils]
git = "https://github.com/someone/clpp-utils.git"
rev = "v1.2.0"

[dependencies.shared]
path = "../shared"'''),
    ("h2", "Install"),
    ("syntax", '''> clpp-boot install
installed utils: https://github.com/someone/clpp-utils.git at 3f9c2a1b7d04
installed shared: ../shared (folder)'''),
    ("list", [
        "A git dependency is cloned into `clpp_packages/utils/` and checked out at `rev`. Running install again fetches and checks out again.",
        "A path dependency is not copied: `clpp_packages/shared.path` records the folder, so changes there are seen at once.",
        "`clpp.lock` records what each dependency resolved to (the commit of a git dependency).",
        "Add `clpp_packages/` to `.gitignore`: anyone can recreate it with `clpp-boot install`.",
    ]),
    ("h2", "Build and run the project"),
    ("p", "Inside a project, `clpp-boot build` needs no file: it type checks the `entry` and compiles it to `build/<name>.clpb`. `clpp-boot run` does the same and runs it on the VM; arguments after `run` go to the program's `args()`. If no file of the project changed since the last build, the bytecode is reused (`up to date`); `--force` compiles again."),
    ("syntax", '''> clpp-boot build
built C:/games/game/build/game.clpb
> clpp-boot run --level 3'''),
    ("h2", "Using a package"),
    ("syntax", '''link "pkg:utils/text.clp" as TextUtils
link "pkg:shared/geometry.clp" as Geo

post(TextUtils.Shout("hello"))
Geo.Rect r = Geo.Rect { W = 3.0, H = 4.0 }'''),
    ("p", "`pkg:name/file.clp` is found from any file of the project: CL++ looks for the nearest `clpp.toml` above the linking file. Everything else works as with any link: `export` decides what the file shares (see Exporting Types), and the interpreter, the compiler, the checker and the editor all follow the same rule."),
    ("list", [
        "**Not installed:** running or checking gives `package 'utils' is not installed: add it to clpp.toml and run clpp-boot install`.",
        "**Versions:** use `rev` with a tag to stay on a known version; without `rev` you get the repository's default branch.",
        "Packages need `git` on the PATH for git dependencies.",
    ]),
]}

FILE_HEADERS = {"title": "File Headers", "menu": "CL++ File Headers", "blocks": [
    ("p", "A file can start with two directives that describe the file itself, before any code: `!as` gives the module a name, and `!style` chooses naming conventions. Both are optional, and both must come first (blank lines and comments may come before them)."),
    ("h2", "!as Name"),
    ("p", "`!as Name` is the name the file goes by when another file links it without `as`. Without `!as`, that name is the file name (`greet.clp` is `greet`)."),
    ("example", '''link "./greet.clp"

post(Greetings.Hello("Ada"))''', {"greet.clp": '''!as Greetings

export string Hello(string name) {
    return "hello, " .: name
}'''}),
    ("p", "A `link` with `as` always wins: `link \"./greet.clp\" as G` calls it `G`, whatever `!as` says."),
    ("table", [
        ["The link", "The name in the linking file"],
        ["`link \"./greet.clp\" as G`", "`G`"],
        ["`link \"./greet.clp\"`, and greet.clp starts with `!as Greetings`", "`Greetings`"],
        ["`link \"./greet.clp\"`, no `!as`", "`greet`"],
        ["`link @clpp.math`", "`Math` (each standard module has its name)"],
    ]),
    ("list", [
        "The name follows the rules of any name: letters, digits and `_`, not starting with a digit.",
        "Use it to give a file a clearer name than its file name (`!as Shop` in `shop_items_v2.clp`), or to keep the name stable if the file is renamed.",
    ]),
    ("h2", "!style"),
    ("p", "`!style` declares how names should be written in this file. It takes `target=Convention` pairs separated by commas."),
    ("syntax", '''!as Inventory
!style functions=PascalCase, variables=camelCase, parameters=camelCase'''),
    ("table", [
        ["Target", "What it covers"],
        ["`functions`", "functions and methods"],
        ["`variables`", "variables (global and local)"],
        ["`parameters`", "parameters of functions and methods"],
    ]),
    ("table", [
        ["Convention", "Examples that fit"],
        ["`camelCase`", "`itemCount`, `x2`"],
        ["`PascalCase`", "`AddItem`, `Total`"],
        ["`UPPERCASE`", "`MAX`, `HP2`"],
        ["`UPPER_SNAKE_CASE`", "`MAX_ITEMS`, `START_HP`"],
    ]),
    ("p", "A name that breaks the style gives a warning, not an error: the program still runs."),
    ("syntax", '''!style functions=camelCase, parameters=PascalCase

number GetValue(number bad_name) {   << warning: functions name 'GetValue' should use camelCase
    return bad_name                  << warning: parameters name 'bad_name' should use PascalCase
}'''),
    ("list", [
        "**Where the warnings show:** `clpp-boot check` and running a file print them, and the editor underlines the name. The naming checker written in CL++ (`src/checker/naming.clp`) follows the same rules.",
        "Each target may appear once; an unknown target or convention is an error (`unknown naming target 'classes'; expected functions, variables, or parameters`).",
        "Without `!style`, any of these conventions is fine; the standard style of the documentation is PascalCase for functions, defs and fields, and camelCase for variables and parameters.",
    ]),
]}

TASKS = {"title": "Tasks", "menu": "CL++ Tasks and Channels", "blocks": [
    ("p", "`link @clpp.tasks` brings cooperative tasks for game logic: many things happening \"at once\" (enemies walking, timers, a door opening) without threads. A `Tasks.Scheduler` runs its tasks one **tick** at a time. A task is a function `func () -> bool`: each tick it does a little work and returns `true` to keep going, or `false` when it is done. The module is written in CL++ (`std/tasks.clp`)."),
    ("example", '''link @clpp.tasks

Tasks.Scheduler game = {}
number fuel = 3

game.Spawn("engine", func () -> bool {
    fuel -= 1
    post("engine runs, fuel " .: fuel)
    return fuel > 0
})
game.Spawn("clock", func () -> bool {
    post("tick " .: game.Now)
    return game.Now < 2
})

number ticks = game.Run(100)
post("finished after " .: ticks .: " ticks")'''),
    ("p", "Tasks run in the order they were spawned, and only one runs at a time, so they never fight over a variable. A task spawned during a tick starts on the next one. `Run(limit)` ticks until every task is done or `limit` ticks have passed; in a game loop, call `Tick()` once per frame instead."),
    ("h2", "Tasks as objects"),
    ("p", "Globals are shared with the lambdas, but a lambda captures the local variables of a function by value. For a task with its own state, keep the state in an object and let the lambda call its method:"),
    ("example", '''link @clpp.tasks

def Door {
    number Openness

    bool Step() {
        @Openness += 50
        post("door " .: @Openness .: "% open")
        return @Openness < 100
    }
}

Tasks.Scheduler game = {}
Door door = Door {}
game.Spawn("door", func () -> bool { return door.Step() })
game.Run(10)'''),
    ("h2", "Waiting"),
    ("p", "Inside a task, `Sleep(ticks)` skips that many ticks before it runs again. `Stop(name)` ends a task from outside, `Has(name)` tells whether it is still running, and `Count()` how many are left. `Current` is the name of the task running now."),
    ("example", '''link @clpp.tasks

Tasks.Scheduler game = {}
game.Spawn("spawner", func () -> bool {
    post("wave at tick " .: game.Now)
    game.Sleep(3)
    return true
})
game.Run(9)
post(game.Has("spawner"))
game.Stop("spawner")
post(game.Count())'''),
    ("h2", "Waiting by time: Wait, Delay and Loop"),
    ("p", "`Sleep` counts ticks. `Wait(seconds)` counts real time instead, like Luau's `task.wait`: the task runs again only after that many seconds, while the other tasks keep running. `Delay(name, seconds, step)` starts a task after some seconds, like `task.delay`."),
    ("p", "`Loop(step)` runs the scheduler until every task is done. Each tick takes at least `step` seconds (`0` runs them as fast as possible), and while every task is waiting the program sleeps until the first one wakes, so it does not use the CPU while nothing has to happen."),
    ("example", '''link @clpp.tasks as Tasks

Tasks.Scheduler game = {}

number beeps = 0
game.Spawn("beeper", func() -> bool {
    beeps += 1
    post("beep " .: beeps)
    game.Wait(0.1)
    return beeps < 3
})

number blinks = 0
game.Spawn("blinker", func() -> bool {
    blinks += 1
    post("blink " .: blinks)
    game.Wait(0.25)
    return blinks < 2
})

game.Delay("late", 0.4, func() -> bool {
    post("late task")
    return false
})

game.Loop(0)
post("all tasks done")'''),
    ("table", [
        ["Wait", "Pauses", "Use it for"],
        ["`Time.sleep(ms)`", "the whole program", "scripts, and the pause between frames of your own loop"],
        ["`game.Sleep(ticks)`", "one task, for a number of ticks", "game logic counted in frames"],
        ["`game.Wait(seconds)`", "one task, for real time", "timers, cooldowns, anything measured in seconds"],
        ["`game.Delay(name, s, step)`", "a new task, before its first run", "something that should happen later"],
    ]),
    ("note", "A task is a function called once per tick, so `Wait` takes effect when the function returns: the code after `game.Wait(...)` in the same call still runs. Keep what changes between waits in variables or in an object, as in the examples."),
    ("tip", "For a game, call `game.Loop(1.0 / 60)` to run at most 60 ticks per second. A task that never waits runs every tick."),
    ("h2", "Channels"),
    ("p", "A `Tasks.Channel<T>` carries values from one task to another, in the order they were sent. `Send` puts a value in; `HasValue()` tells whether one is waiting and `Receive()` takes the oldest. `ReceiveAll()` takes every waiting value. Receiving from an empty channel is an error, so check `HasValue()` first."),
    ("example", '''link @clpp.tasks

Tasks.Scheduler game = {}
Tasks.Channel<string> events = {}
number hp = 3

game.Spawn("enemy", func () -> bool {
    hp -= 1
    events.Send("enemy hit, hp " .: hp)
    if (hp == 0) {
        events.Send("enemy defeated")
    }
    return hp > 0
})
game.Spawn("log", func () -> bool {
    while (events.HasValue()) {
        post(events.Receive())
    }
    return game.Has("enemy")
})
game.Run(10)'''),
    ("p", "The checker knows the element type of a channel, so sending a value of the wrong type is an error:"),
    ("error", '''link @clpp.tasks
Tasks.Channel<number> scores = {}
scores.Send("ten")'''),
    ("h2", "Reference"),
    ("list", [
        "**Scheduler:** `Spawn(string name, func step)`, `Delay(string name, float seconds, func step)`, `Tick() -> bool`, `Run(number limit) -> number`, `Loop(float step)`, `Sleep(number ticks)`, `Wait(float seconds)`, `NextWake() -> float`, `Stop(string name) -> bool`, `Has(string name) -> bool`, `Count() -> number`, fields `Now` (ticks run) and `Current` (running task).",
        "**Channel<T>:** `Send(T value)`, `HasValue() -> bool`, `Receive() -> T`, `ReceiveAll() -> array<T>`, `Count() -> number`, `IsEmpty() -> bool`, `Items()` (the waiting values, without taking them).",
        "Tasks are cooperative: a task that never returns blocks every other task. Do a small step and return.",
    ]),
]}

TYPEOF = {"title": "typeof", "menu": "CL++ typeof", "blocks": [
    ("p", "`typeof(name)` is a type: the type that a variable was declared with. Write it where a type goes, and the variable follows that type. Change the original declaration and every `typeof` follows it."),
    ("example", '''number lives = 3
typeof(lives) extra = 2
post(lives + extra)'''),
    ("p", "A path with dots goes into fields: `typeof(hero.At)` is the type of the field `At` of `hero`."),
    ("example", '''def Pos {
    float X
    float Y
}
def Hero {
    string Name
    Pos At
}

Hero ada = Hero { Name = "Ada", At = Pos { X = 1.0, Y = 2.0 } }
typeof(ada.At) home = Pos { X = 0.0, Y = 0.0 }
typeof(ada.Name) title = "the brave"
post(ada.Name .: " " .: title .: " goes home to " .: home.X .: ", " .: home.Y)'''),
    ("h2", "An alias of a type"),
    ("p", "`def Name = typeof(path)` gives that type a name you can use anywhere, as with any alias."),
    ("example", '''number score = 0
def Score = typeof(score)

Score Double(Score s) {
    return s * 2
}
post(Double(21))'''),
    ("h2", "Checked like the original"),
    ("p", "A value of the wrong type is an error, exactly as if you had written the type itself:"),
    ("error", '''number lives = 3
typeof(lives) more = "five"'''),
    ("list", [
        "Inside `typeof(...)` goes a variable, or a variable followed by fields: `lives`, `hero.At`, `hero.At.X`. Calls and other expressions are not allowed.",
        "The variable must be declared before it is used in `typeof`; otherwise it is an error (`'nothing' is not defined`).",
        "`typeof` is only for the checker: when the program runs, the variable behaves as `auto`.",
    ]),
]}

NATIVE = {"title": "Native Functions", "menu": "CL++ Native Functions", "blocks": [
    ("p", "`extern` calls a function from a native library written in C, C++, Rust or any language that exports C functions. Write one line with the library, the result type, the name and the parameters, with no body: from then on it is an ordinary CL++ function."),
    ("syntax", '''extern "library" ResultType Name(Type parameter, ...)'''),
    ("example", '''extern "c" i32 abs(i32 x)
extern "c" u64 strlen(string text)
extern "m" float sqrt(float x)
extern "m" f64 pow(f64 x, f64 y)

post(abs(-42))
post(strlen("hello"))
post(sqrt(2.25))
post(pow(2, 10))'''),
    ("p", "`\"c\"` and `\"m\"` are the C library and its math part, on every system (msvcrt.dll on Windows, libc and libm on Linux, libSystem on macOS). Any other name is the file to load: `\"user32.dll\"`, `\"./libphysics.so\"`. The library is loaded on the first call and each function is looked up once."),
    ("h2", "Types"),
    ("table", [
        ["CL++ type", "C type"],
        ["`number`, `i64`, `u64`", "64-bit integer (`int64_t`, `uint64_t`, `size_t`, pointers and handles)"],
        ["`i32`, `u32`, `i16`, `u16`, `i8`, `u8`", "the integer of that size; the result is cut to it (a C `int` is `i32`)"],
        ["`float`, `f64`", "`double`"],
        ["`f32`", "`float`"],
        ["`bool`", "`bool` (0 or 1)"],
        ["`string`", "`const char*`: the text is copied with a zero at the end; a returned `char*` is read up to its zero (`null` gives `\"\"`)"],
        ["`void`", "no result (only as the result type)"],
    ]),
    ("h2", "Arrays"),
    ("p", "An `array<i32>` (or of any other number type above) goes to C as a pointer to its first item, laid out as a C array. C may change the items: when the call ends, what C wrote is copied back into the CL++ array. Pass the count yourself, as C expects."),
    ("example", '''extern "c" u64 memset(array<u8> bytes, i32 value, u64 size)

array<u8> bytes = { 1, 2, 3, 4 }
memset(bytes, 9, 2)
post(bytes)'''),
    ("p", "A frozen array is passed too, but keeps its items. Arrays of strings, dictionaries and other objects cannot cross into C: their memory belongs to CL++. The checker says so:"),
    ("error", '''extern "c" i32 Sum(array<string> values)'''),
    ("h2", "C structs: extern def"),
    ("p", "`extern def` declares a def that is laid out as a C struct: its fields in order, each at the place C gives it. Use it where the C header has a `struct`. The fields are number types (`i8` to `u64`, `number`, `float`, `f32`, `bool`)."),
    ("example", '''extern def Div {
    i32 Quot
    i32 Rem
}

extern def Pair {
    f64 A
    f64 B
}

<< A small struct comes back as an object.
extern "c" Div div(i32 top, i32 bottom)
<< A struct parameter is a pointer: what C writes comes back.
extern "c" u64 memcpy(Pair into, Pair from, u64 size)

Div d = div(17, 5)
post(d.Quot .: " remainder " .: d.Rem)

Pair into = Pair { A = 0.0, B = 0.0 }
memcpy(into, Pair { A = 1.5, B = -2.25 }, 16)
post(into.B)'''),
    ("list", [
        "**As a parameter**, an extern def object goes as a pointer to a copy of its fields (`struct Pair*` in C). When the call ends, the fields C changed are written back into the object.",
        "**As a result**, C gives the struct itself, which must fit in a register: 1, 2, 4 or 8 bytes of whole numbers (`div_t`, a pair of `i32`, a `u64` handle). A bigger struct, or one with floats, is an error; take a pointer parameter instead, as most C APIs do.",
        "An extern def is final (nothing inherits from it), and has no base. It can have methods like any def; only the fields go to C.",
        "Declare the extern def in the same file as the extern functions that use it.",
    ]),
    ("h2", "Callbacks"),
    ("p", "Some C functions take a function to call back: `qsort` calls a comparison, an event library calls a handler. Declare that parameter as `func<...>` with the C types of the callback, its parameters first and its result last, and pass any CL++ function or lambda:"),
    ("example", '''extern def Slot {
    i32 Value
}

<< int compare(const void* a, const void* b): pointers to two items.
extern "c" void qsort(array<i32> items, u64 count, u64 size, func<Slot, Slot, i32> compare)

array<i32> numbers = { 5, 3, 9, 1, 7 }
qsort(numbers, 5, 4, func(Slot a, Slot b) -> i32 { return a.Value - b.Value })
post(numbers)

<< The lambda sees the program's variables while C calls it.
number calls = 0
qsort(numbers, 5, 4, func(Slot a, Slot b) -> i32 {
    calls += 1
    return b.Value - a.Value
})
post(numbers)
post(calls > 0)'''),
    ("list", [
        "**When it runs:** only while the extern call runs. C must not keep the function to call it later (after the extern call has returned); a library that stores handlers for later needs a small C wrapper.",
        "**Parameters:** up to 6, each a whole-number type, `bool`, `string` or an extern def (which C passes as a pointer, like the `Slot` above). Floats are not supported in callbacks.",
        "**Result:** a whole-number type, `bool` or `void`.",
        "**Errors:** an error inside the callback stops it (C gets 0 back) and, when C returns, the extern call fails with that error, which `catch` can take.",
        "Up to 8 callbacks can be running at once, also one inside another.",
    ]),
    ("h2", "Rules"),
    ("list", [
        "**Both runtimes:** `clpp-boot` and the compiled program (`clpp-vm`) call native code the same way.",
        "**Processors:** x86-64 on Windows, Linux and macOS, with the C calling convention of the system; up to 16 arguments, also for variadic functions such as `printf`.",
        "**No safety net:** native code runs outside CL++. Wrong types, a wrong count or a bad pointer crash the program instead of raising an error you can `catch`. Declare each function exactly as its C header says.",
        "**A missing library or function** is an error at the first call (`'name' not found in native library 'lib'`), which `catch` can handle.",
        "**Pointers you keep:** C APIs that return a pointer to keep (a handle) give it as a `u64`; pass it back the same way.",
        "`export extern ...` shares the declaration with files that link this one, like any function.",
    ]),
]}

COMPTIME = {"title": "Compile-Time Values", "menu": "CL++ Compile-Time Values", "blocks": [
    ("p", "`comptime { ... }` is a block whose value is computed before the program runs. The compiler runs it and writes only the result into the program, so a table size, a precomputed number or a long text costs nothing while the program runs."),
    ("syntax", '''comptime {
    statements
    return value
}'''),
    ("example", '''number Fib(number n) {
    if (n < 2) {
        return n
    }
    return Fib(n - 1) + Fib(n - 2)
}

const number SIZE = comptime { return 1024 * 512 }
const number FIB = comptime { return Fib(25) }

post(SIZE)
post(FIB)'''),
    ("p", "The block can call functions, create local variables, loop and use `@clpp.math` or `@clpp.text`. It is an expression, so it can go anywhere a value goes, also inside a function: the work is still done once, not on every call."),
    ("example", '''number SquaresUpTo10() {
    return comptime {
        number total = 0
        for (number i in 1 .. 11) {
            total += i * i
        }
        return total
    }
}

post(SquaresUpTo10())
post(comptime { return "ab" .: "cd" } .: "!")'''),
    ("h2", "Arrays"),
    ("p", "A block can also give an array, of numbers, floats, bools, strings or other such arrays. It is a good way to build a lookup table once: the program gets the finished table and never runs the loop."),
    ("example", '''const array<number> SQUARES = comptime {
    array<number> out = array<number>()
    for (number i in 0 .. 8) {
        push(out, i * i)
    }
    return out
}

post(SQUARES)
post(SQUARES[5])

array<array<string>> GRID = comptime {
    return { { "#", "." }, { ".", "#" } }
}
post(GRID[1][1])'''),
    ("p", "The array is **frozen** (see Freezing a table, in Dictionaries): every place that uses the block gets the same array, so changing it is an error. Copy it into a new array when you need one to change."),
    ("error", '''array<number> SIZES = comptime { return { 1, 2, 3 } }
push(SIZES, 4)'''),
    ("h2", "What a comptime block cannot see"),
    ("p", "It runs while the program is compiled, before any variable exists. Variables around it, global variables and `@this` are errors, and so are `post`, `warn`, `report` and `args`, which would act while compiling:"),
    ("error", '''number limit = 10
number next = comptime { return limit + 1 }'''),
    ("p", "Put the work in a function and call it from the block instead."),
    ("h2", "Rules"),
    ("list", [
        "**Result:** a `number`, `float`, `bool`, `string`, `null`, or an array of these (arrays inside arrays too), frozen. A dictionary or an object gives the error `comptime must give a number, float, bool, string, null or an array of them`.",
        "**When it runs:** with `clpp-boot build` the compiler runs the block and the bytecode holds only the value. `clpp-boot file.clp` computes every block of a file once, before the file's first line runs.",
        "**Errors:** an error inside the block stops the build (or the program, before it starts) with `comptime failed: ...` and the line of the block.",
        "Code called from the block runs before the top-level code of any file, so the global variables it reads are not set yet.",
    ]),
]}

ATTRIBUTES = {"title": "Attributes", "menu": "CL++ Attributes", "blocks": [
    ("p", "An attribute is a `!word` on the line above a function or a method. It tells the checker and the tools something about the function; it never changes what the program does. CL++ has three."),
    ("table", [
        ["Attribute", "What it does"],
        ["`!deprecated` or `!deprecated(\"use Start\")`", "every call gets a warning (struck through in the editor) with the reason"],
        ["`!mustuse`", "a call whose result is thrown away gets a warning"],
        ["`!test`", "`clpp-boot test` runs the function as a test, whatever its name"],
    ]),
    ("example", '''!deprecated("use Start")
void Begin() {
    post("begin")
}

void Start() {
    post("start")
}

!mustuse
number Roll(number sides) {
    return sides / 2 + 1
}

Start()
number rolled = Roll(6)
post(rolled)'''),
    ("p", "Calling `Begin()` would still work, with the warning `Begin is deprecated: use Start`. Writing `Roll(6)` alone on a line gives `the result of Roll is not used`. Warnings do not stop the program."),
    ("h2", "In a def"),
    ("p", "Methods take attributes the same way:"),
    ("example", '''def Game {
    number Score

    !mustuse
    number Bonus() {
        return @Score * 2
    }
}

Game game = { Score = 5 }
post(game.Bonus())'''),
    ("h2", "Tests"),
    ("p", "`!test` marks a test function without the `Test` prefix (see Writing Tests). It must be a function, not a method, and take no parameters."),
    ("syntax", '''!test
void ClampKeepsValuesInside() {
    assertEqual(Clamp(5, 0, 10), 5)
}'''),
    ("h2", "Errors"),
    ("p", "An attribute that cannot work where it is written is an error:"),
    ("error", '''!mustuse
void Log(string text) {
    post(text)
}'''),
    ("list", [
        "`!mustuse` on a function that returns nothing, `!test` on a method or on a function with parameters: errors.",
        "An attribute above something that is not a function or method (a variable, a def) is a syntax error.",
        "Only `!deprecated` takes text in parentheses. The doc comment tag `!deprecated` (see Documentation Comments) gives the same warning.",
    ]),
]}

MACROS = {"title": "Macros", "menu": "CL++ Macros", "blocks": [
    ("p", "A macro is code that writes code. You declare it once with `macro`, and every call `name!(...)` is replaced by the macro's code, with the arguments put in its place. This happens before the program is checked or run: the type checker, the interpreter and the compiler only ever see the code the macro wrote."),
    ("syntax", """macro name(kind parameter, ...) {
    statements
}

macro name(kind parameter, ...) => expression

name!(arguments)"""),
    ("example", """macro swap(name a, name b) {
    auto tmp = a
    a = b
    b = tmp
}

number left = 1
number right = 2
swap!(left, right)
post(left .: " " .: right)"""),
    ("p", "The `!` after the name is how you see that a call is a macro: the code in that place was written by the macro. `swap!(left, right)` became the three lines of the macro, with `left` and `right` instead of `a` and `b`."),

    ("h2", "Why macros? Functions and macros"),
    ("p", "A function receives **values**. A macro receives **code**. That is why `swap` cannot be a function: a function gets copies of the two numbers and cannot change the caller's variables. A macro writes `left = right` right where it is called."),
    ("table", [
        ["You need to", "Use"],
        ["compute a result from values", "a function"],
        ["compute a value before the program runs (a table size, a constant)", "`comptime` (see Compile-Time Values)"],
        ["change the caller's variables, by name", "a macro with `name` parameters"],
        ["take a piece of code to run (a loop body, an `if` body)", "a macro with a `block` parameter"],
        ["take a type, or declare a variable for the caller", "a macro with `type` or `name` parameters"],
        ["avoid writing the same few lines again and again", "a macro, if a function cannot do it"],
    ]),
    ("tip", "Prefer a function whenever a function can do the job: it is checked once, it shows up in stack traces, and its arguments are computed once. Reach for a macro when you need what only code can do."),

    ("h2", "Parameter kinds"),
    ("p", "Each parameter has a kind that says what the call must pass. The macro checks it at the call, before anything else, so a wrong argument gets a clear error on that line."),
    ("table", [
        ["Kind", "The call passes", "It is put in"],
        ["`expr`", "any expression: `1 + 2`, `hero.Health`, `Next()`", "between parentheses, so `x * 2` with `1 + 2` is `(1 + 2) * 2`"],
        ["`name`", "one name: a variable, a field name", "as it is, so the macro can read, change or declare it"],
        ["`type`", "a type: `number`, `array<string>`, `Hero`", "as it is"],
        ["`block`", "a block `{ ... }`, which may come after the `)`", "as it is, braces included"],
    ]),

    ("h2", "expr: an expression"),
    ("p", "An `expr` argument is put in between parentheses, so operators keep their meaning:"),
    ("example", """macro square(expr v) => v * v

post(square!(1 + 2))
post(square!(4) + 1)"""),
    ("p", "Without the parentheses `square!(1 + 2)` would be `1 + 2 * 1 + 2`, which is 5. With them it is `(1 + 2) * (1 + 2)`, which is 9."),
    ("note", "An `expr` argument is **copied**, not computed once: it runs every time the macro uses it. A call with a side effect runs twice here:"),
    ("example", """number calls = 0

number Next() {
    calls += 1
    return calls
}

macro square(expr v) => v * v

post(square!(Next()))
post("Next ran " .: calls .: " times")"""),
    ("p", "When that matters, store the argument once in a variable inside a statement macro (`auto value = v`) and use the variable."),

    ("h2", "name: a variable of the caller"),
    ("p", "A `name` argument must be a single name. The macro can read it, assign to it, or even declare it, and the caller sees the result:"),
    ("example", """macro clampTo(name target, expr low, expr high) {
    if (target < low) {
        target = low
    }
    if (target > high) {
        target = high
    }
}

macro counter(name variable) {
    number variable = 0
}

number health = 140
clampTo!(health, 0, 100)
post(health)

counter!(hits)
hits += 3
post(hits)"""),

    ("h2", "type: a type"),
    ("p", "A `type` parameter stands where a type goes:"),
    ("example", """macro emptyList(type T, name list) {
    array<T> list = array<T>()
}

emptyList!(string, names)
push(names, "Ada")
push(names, "Rui")
post(len(names))"""),

    ("h2", "block: a piece of code"),
    ("p", "A `block` parameter takes a block `{ ... }`. When it is the last parameter, the block may follow the parentheses, so the call reads like `if` or `while`:"),
    ("example", """macro repeat(expr times, block body) {
    for (number round in 0 .. times) body
}

macro unless(expr condition, block body) {
    if (not condition) body
}

repeat!(3) {
    post("hello")
}

number lives = 2
unless!(lives > 3) {
    post("few lives left")
}"""),
    ("p", "The block can also go inside the parentheses, like any argument: `repeat!(2, { post(\"hi\") })`."),

    ("h2", "Expression macros"),
    ("p", "`macro name(...) => expression` makes a macro whose call is one value, usable anywhere an expression is: in `post`, in a condition, in another call. The whole expansion is put in between parentheses. A macro with `{ }` writes statements, so it is called on its own line."),
    ("example", """macro average(expr a, expr b) => (a + b) / 2
macro isBetween(expr v, expr low, expr high) => v >= low and v <= high

post(average!(10, 20))
if (isBetween!(average!(3, 5), 1, 10)) {
    post("inside")
}"""),

    ("h2", "Hygiene: the macro's own variables stay its own"),
    ("p", "A variable the macro declares (like `tmp` in `swap`) gets a new name in each expansion. So it never clashes with a variable of the caller, and two calls never clash with each other:"),
    ("example", """macro swap(name a, name b) {
    auto tmp = a
    a = b
    b = tmp
}

number tmp = 100
number other = 5
swap!(tmp, other)
post(tmp .: " " .: other)"""),
    ("p", "The same goes for the other direction: code you pass in a block uses **your** names. The loop variable of `repeat` below is the macro's own, so `round` in the block is the caller's variable:"),
    ("example", """macro repeat(expr times, block body) {
    for (number round in 0 .. times) body
}

number round = 7
repeat!(2) {
    post("round is still " .: round)
}"""),
    ("p", "When you **want** the block to see a variable of the macro, pass its name as a `name` parameter. A name that comes from the call is never renamed:"),
    ("example", """macro count(name index, expr times, block body) {
    for (number index in 0 .. times) body
}

count!(i, 3) {
    post("step " .: i)
}"""),

    ("h2", "Macros that use macros"),
    ("p", "A macro may call other macros, and a call may have macro calls in its arguments. Each one is expanded in turn:"),
    ("example", """macro square(expr v) => v * v

macro check(expr value, expr low, expr high) {
    if (value < low or value > high) {
        report("out of range: " .: value)
    }
}

check!(square!(3), 1, 10)
post("in range")"""),
    ("p", "A macro that calls itself would never end, so expansion stops after 64 levels with an error."),

    ("h2", "Macros from other files"),
    ("p", "Write `export macro` to let other files use a macro. A file that links it calls it through the link's name, like a function of that file: `Alias.name!(...)`."),
    ("syntax", """<< In tools.clp
export macro clampTo(name target, expr low, expr high) { ... }

<< In the file that uses it
link "./tools.clp" as Tools
Tools.clampTo!(health, 0, 100)"""),
    ("list", [
        "Only `export macro` can be called from another file. A macro without `export` stays private to its file, but the exported macros of that file may still use it.",
        "The link needs a name (`as Tools`): the call is always written `Tools.name!(...)`, so you can see where the macro comes from.",
        "The code is written into **your** file, so the names it uses (other than its parameters and its own variables) must exist where it is called.",
    ]),

    ("h2", "Writing members of a def: !derive"),
    ("p", "A macro whose only parameter has the kind `def` does not get called with `name!(...)`. You put `!derive(Name)` on the line above a def, and the macro's body is added at the end of that def: it writes methods (or fields) for it. Inside the body, three things work on the def:"),
    ("table", [
        ["In the macro body", "Becomes"],
        ["`T` (the parameter)", "the def's name, as a type: `bool Equals(T other)`"],
        ["`fields!(T, f) { ... }`", "the block once for each field of the def, with `f` as that field's name (also in `@f` and `other.f`)"],
        ["`nameof!(T)`, `nameof!(f)`", "the name of the def, or of the field, as a string"],
    ]),
    ("example", """macro Describe(def T) {
    string Describe() {
        string out = nameof!(T) .: " {"
        fields!(T, field) {
            out = out .: " " .: nameof!(field) .: " = " .: @field
        }
        return out .: " }"
    }
}

macro Equals(def T) {
    bool Equals(T other) {
        fields!(T, field) {
            if (@field != other.field) {
                return false
            }
        }
        return true
    }
}

!derive(Describe, Equals)
def Hero {
    string Name
    number Health = 100

    void Hit(number damage) {
        @Health -= damage
    }
}

Hero ada = Hero { Name = "Ada" }
Hero copy = Hero { Name = "Ada" }
post(ada.Describe())
post(ada.Equals(copy))
ada.Hit(30)
post(ada.Describe())
post(ada.Equals(copy))"""),
    ("p", "A field added to `Hero` later is in `Describe` and `Equals` at once: that is the point of deriving. The fields are the ones the def itself declares (not the methods' parameters, and not the fields of a base def). `!derive` works on `value def`, `final def` and `export def` too, and an exported macro is named with its link: `!derive(Tools.Describe)`."),
    ("tip", "Good things to derive: a text form for logs (`Describe`), comparing every field (`Equals`), copying (`Clone`), saving and loading every field. They are the methods you would otherwise write by hand for every def, and forget to update when a field is added."),

    ("h2", "Errors"),
    ("p", "A call is checked against the macro before anything else, and the error points at the call:"),
    ("error", """macro swap(name a, name b) {
    auto tmp = a
    a = b
    b = tmp
}

swap!(1, 2)"""),
    ("table", [
        ["Mistake", "Error"],
        ["a macro that was never declared", "`unknown macro 'nope!'`"],
        ["too many or too few arguments", "`swap! takes 2 argument(s), got 1`"],
        ["an argument of the wrong kind", "`argument 1 of swap!: expected a name, got '1'`"],
        ["a macro that calls itself forever", "`macro expansion is too deep (over 64 levels)`"],
        ["a parameter kind that does not exist", "`unknown macro parameter kind 'thing' (expr, name, type, block or def)`"],
        ["a macro of another file that is not exported", "`macro Tools.helper! is not exported: write export macro helper in Tools's file`"],
        ["calling a `def` macro with `name!(...)`", "`Describe! takes a def: write !derive(Describe) on the line above a def`"],
        ["`!derive` with nothing to derive below it", "`!derive(...) must be followed by a def`"],
    ]),
    ("p", "Errors in the code a macro wrote (a wrong type, an unknown variable) are reported by the checker as usual, at the line of the call:"),
    ("error", """macro announce(expr value) {
    number shown = value
    post(shown)
}

announce!("ten")"""),

    ("p", "A variable the macro declares shows its expansion number in messages: `shown__1` is the `shown` of the first expansion in the file."),

    ("h2", "Rules"),
    ("list", [
        "A macro is declared at the top level of a file and can be called anywhere in that file, also above its declaration.",
        "A macro is private to its file unless it is declared with `export macro`; other files call it as `Alias.name!(...)`.",
        "A `{ }` macro writes statements right where it is called; it is not a function call and has no scope of its own, which is why its variables are renamed.",
        "A macro cannot declare another macro, and its body cannot use template strings yet (join text with `.:`).",
        "Macros are expanded the same way by `clpp-boot` and by the compiler, so both runtimes run the same code.",
    ]),

    ("h2", "When to use a macro"),
    ("list", [
        "**Good:** changing the caller's variables (`swap!`, `clampTo!`), wrapping a block (`repeat!`, `unless!`), declaring things that follow a pattern (`counter!`, `emptyList!`), short checks that should show the caller's line, methods every def needs (`!derive(Describe, Equals)`).",
        "**Better as a function:** anything that only computes a result from values. A function is checked once, its arguments run once, and it appears in stack traces.",
        "**Better as `comptime`:** a value that can be computed before the program runs.",
        "**Avoid:** big macros, macros that hide a `return` or a `break` from the reader, and `expr` arguments with side effects (they may run more than once).",
    ]),

    ("h2", "In the editor"),
    ("list", [
        "Hovering a call such as `swap!(left, right)` shows the macro and the exact code the call expands to.",
        "**Go to Definition** (F12) on a call jumps to its `macro` line.",
        "The snippets `macro`, `macro=>` and `macrodef` (a `def` macro with its `!derive`) write the three forms.",
    ]),
]}

CONCEPT_INSERTS = [
    ("Lambdas", [ATTRIBUTES]),
    ("Methods", [VISIBILITY, OPERATORS, VALUE_DEFS, VECTORS, COLLECTIONS, ITERATORS, TASKS]),
    ("Enums", [ENUM_DATA]),
    ("Inheritance", [ABSTRACT_FINAL]),
    ("Exceptions", [TYPED_ERRORS, DEFER]),
    ("Modules", [EXPORTING, PACKAGES, FILE_HEADERS, NATIVE, COMPTIME, MACROS]),
    ("Type Conversion", [NUMBER_RULES, TYPEOF]),
    ("Table Functions", [COLLECTION_RULES]),
    ("Benchmarks", [PRACTICES, PERFORMANCE]),
    ("Editor", [EDITOR_MORE, DEBUGGING]),
    ("Reference", [HOW_BUILT]),
]
