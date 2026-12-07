<<[ The checker written in CL++, being ported from the Rust one rule by rule.

    clpp-boot --no-check src/checker/check.clp <file.clp>

    Prints one line per error: <line>: <message>. `clpp-boot selfcheck <file
    or folder>` runs it next to the Rust checker: every error it reports must
    be one the Rust checker reports too, and it shows how many are ported.

    Rules ported so far:
    - jumps.clp: break / continue outside a loop, jumps out of a defer
    - structure.clp: inheriting from a final def, match patterns with fields
    - names.clp: names that are not defined, globals used before their line
    - typing.clp: declared types, assignments, returns and conditions
    - typenames.clp: types that do not exist
    - linked.clp reads the linked files, so their defs and functions have types
]>>

link @clpp.fs as Fs
link "../lexer/lexer.clp" as Lexing
link "../parser/parser.clp" as Parsing
link "./jumps.clp" as Jumps
link "./structure.clp" as Structure
link "./names.clp" as Names
link "./typing.clp" as Typing
link "./typenames.clp" as TypeNames
link "./linked.clp" as Linked

array<string> arguments = args()
guard (len(arguments) == 1) else {
    report("usage: clpp-boot --no-check src/checker/check.clp <file.clp>")
}

string source = Fs.read(arguments[0])
auto tokens = Lexing.Lex(source)
auto module = Parsing.ParseFile(arguments[0], source, tokens)
auto linked = Linked.Load(module, arguments[0])
auto natives = Linked.LoadNatives(module)
for (string line in Jumps.Check(module, tokens)) {
    post(line)
}
for (string line in Structure.Check(module, tokens)) {
    post(line)
}
for (string line in Names.Check(module, tokens)) {
    post(line)
}
for (string line in Typing.Check(module, tokens, linked, natives)) {
    post(line)
}
for (string line in TypeNames.Check(module, tokens, linked)) {
    post(line)
}
