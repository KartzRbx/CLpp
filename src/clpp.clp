<<[ CL++ compiler driver.

    clpp-boot src/clpp.clp <input.clp> <output.clpb>
    clpp-vm <output.clpb>

    Paths are relative to the working directory.
]>>

link @clpp.fs as Fs
link @clpp.io as Io
link @clpp.process as Process
link "./lexer/lexer.clp" as Lexing
link "./parser/parser.clp" as Parsing
link "./codegen/codegen.clp" as Codegen

array<string> arguments = args()
guard (len(arguments) == 2) else {
    report("usage: clpp-boot src/clpp.clp <input.clp> <output.clpb>")
}

string source = Fs.read(arguments[0])
auto tokens = Lexing.Lex(source)
<< Every syntax error of the file at once, then stop.
auto module = Parsing.ParseAllFile(arguments[0], source, tokens)
if (len(module.Errors) > 0) {
    for (string message in module.Errors) {
        Io.writeError("error: " .: arguments[0] .: ": " .: message .: "\n")
    }
    Io.writeError(len(module.Errors) .: " syntax error(s)\n")
    Process.exit(1)
}
Fs.write(arguments[1], Codegen.Generate(module, tokens, arguments[0]))
