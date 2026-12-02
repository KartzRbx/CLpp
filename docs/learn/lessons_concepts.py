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
        "**Change collections in place in loops** (`push`, `sort`, `arr[i] = x`); `Table.*` functions copy the whole collection on every call.",
        "**Join text once:** collect pieces in an array and `Text.join`; `.:` in a loop copies the text every time.",
        "**Keep values in locals** inside hot loops instead of reading `a.b.c` repeatedly.",
        "**Measure with `Time.clock()`** around the part you change; guesses about speed are often wrong.",
    ]),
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
    ]),
    ("p", "Completion offers every type too: typing `f` lists `f16`, `f32`, `f64`, `float` and `func`; `u` lists the unsigned types."),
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

# (insert after this lesson, lessons)
CONCEPT_INSERTS = [
    ("Methods", [VISIBILITY]),
    ("Inheritance", [ABSTRACT_FINAL]),
    ("Exceptions", [TYPED_ERRORS]),
    ("Modules", [EXPORTING]),
    ("Type Conversion", [NUMBER_RULES]),
    ("Table Functions", [COLLECTION_RULES]),
    ("Benchmarks", [PRACTICES, PERFORMANCE]),
    ("Editor", [EDITOR_MORE]),
    ("Reference", [HOW_BUILT]),
]
