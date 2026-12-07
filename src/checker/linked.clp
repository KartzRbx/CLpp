<<[ The files a module links, read and parsed for the checker: their defs
    and functions give types to `Alias.Name`.

    `link "./units.clp"` is found next to the checked file, `link @clpp.vec`
    in the std folder (CLPP_STD, which clpp-boot sets). Native modules
    (@clpp.math, @clpp.text...) have no CL++ source: their signatures come
    from std/natives.txt, which `clpp-boot signatures` writes.
]>>

link @clpp.fs as Fs
link @clpp.env as Env
link @clpp.text as Text
link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule
link "../lexer/lexer.clp" as Lexing
link "../parser/parser.clp" as Parsing

<< Folder of the file being checked, for links without `as` (set by Load).
string CurrentDirectory = ""

<< The `!as Name` a file starts with (after blank lines and comments), or "".
string ModuleNameIn(string text) {
    bool block = false
    for (string raw in Text.split(text, "\n")) {
        string line = Text.trim(raw)
        if (block) {
            if (Text.contains(line, "]>>") or Text.contains(line, "}>>")) {
                block = false
            }
            continue
        }
        if (line == "") {
            continue
        }
        if (Text.startsWith(line, "<<[") or Text.startsWith(line, "<<{")) {
            block = not (Text.contains(line, "]>>") or Text.contains(line, "}>>"))
            continue
        }
        if (Text.startsWith(line, "<<")) {
            continue
        }
        if (not Text.startsWith(line, "!as ")) {
            return ""
        }
        string name = ""
        string rest = Text.trim(line[4 .. len(line)])
        number i = 0
        while (i < len(rest) and Text.contains("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_", rest[i .. i + 1])) {
            name = name .: rest[i .. i + 1]
            i += 1
        }
        return name
    }
    return ""
}

export def LinkedModule {
    string Alias
    Ast.Module Module
    array<TokenModule.Token> Tokens
}

<< A native module a file links: its members as "name|signature".
export def NativeModule {
    string Alias
    array<string> Members
}

<< The native modules `module` links, with their signatures.
export array<NativeModule> LoadNatives(Ast.Module module) {
    array<NativeModule> natives = {}
    string std = Text.replace(Env.get("CLPP_STD"), "\\", "/")
    if (std == "" or not Readable(std .: "/natives.txt")) {
        return natives
    }
    array<string> lines = Text.split(Text.replace(Fs.read(std .: "/natives.txt"), "\r", ""), "\n")
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind != Ast.NodeKind::LinkDeclaration or not Text.startsWith(declaration.Value, "@clpp.")) {
            continue
        }
        string key = declaration.Value[6 .. len(declaration.Value)] .: "|"
        NativeModule native = NativeModule { Alias = AliasOf(declaration), Members = {} }
        for (string line in lines) {
            if (Text.startsWith(line, key)) {
                push(native.Members, line[len(key) .. len(line)])
            }
        }
        if (len(native.Members) > 0) {
            push(natives, native)
        }
    }
    return natives
}

<< The name a link gets: its alias, or `Math` for @clpp.math, `units` for
<< "./units.clp".
export string AliasOf(Ast.Node declaration) {
    if (declaration.Name != "") {
        return declaration.Name
    }
    string target = Text.replace(declaration.Value, "\"", "")
    if (Text.startsWith(target, "@clpp.")) {
        string short = target[6 .. len(target)]
        return Text.upper(short[0 .. 1]) .: short[1 .. len(short)]
    }
    << `!as Name` at the top of the linked file names it; else the file name.
    string file = FileOf(declaration, CurrentDirectory)
    if (file != "") {
        string named = ModuleNameIn(Fs.read(file))
        if (named != "") {
            return named
        }
    }
    string stem = target
    if (Text.lastIndexOf(stem, "/") >= 0) {
        stem = stem[Text.lastIndexOf(stem, "/") + 1 .. len(stem)]
    }
    if (Text.endsWith(stem, ".clp")) {
        stem = stem[0 .. len(stem) - 4]
    }
    return stem
}

<< `a/b/../c` -> `a/c`, `./x` -> `x` (Fs refuses `..`).
string Normalize(string path) {
    array<string> parts = {}
    for (string part in Text.split(path, "/")) {
        if (part == "..") {
            if (len(parts) > 0 and parts[len(parts) - 1] != "..") {
                pop(parts)
            } else {
                push(parts, part)
            }
        } else if (part != "." and part != "") {
            push(parts, part)
        }
    }
    string joined = Text.join(parts, "/")
    if (Text.startsWith(path, "/")) {
        joined = "/" .: joined
    }
    return joined
}

<< Whether a file can be read (a path Fs refuses counts as missing).
bool Readable(string file) {
    try {
        return Fs.exists(file)
    } catch (error) {
        return false
    }
    return false
}

<< `pkg:utils/text.clp` (the rule of packages.rs): clpp_packages/utils/text.clp
<< next to the nearest clpp.toml, or the folder in clpp_packages/utils.path;
<< "" when it is not installed.
string PackageFile(string written, string directory) {
    string rest = written[4 .. len(written)]
    number slash = Text.indexOf(rest, "/")
    if (slash <= 0) {
        return ""
    }
    string name = rest[0 .. slash]
    string dir = directory
    while (true) {
        string manifest = "clpp.toml"
        if (dir != "") {
            manifest = dir .: "/clpp.toml"
        }
        if (Readable(manifest)) {
            break
        }
        if (dir == "" or Text.lastIndexOf(dir, "/") < 0) {
            if (dir == "") {
                return ""
            }
            dir = ""
        } else {
            dir = dir[0 .. Text.lastIndexOf(dir, "/")]
        }
    }
    string root = ""
    if (dir != "") {
        root = dir .: "/"
    }
    string base = root .: "clpp_packages/" .: name
    if (Readable(base .: ".path")) {
        string target = Text.trim(Fs.read(base .: ".path"))
        if (Text.startsWith(target, "/") or Text.contains(target, ":")) {
            base = target
        } else {
            base = Normalize(root .: target)
        }
    }
    string file = Normalize(base .: "/" .: rest[slash + 1 .. len(rest)])
    if (Readable(file)) {
        return file
    }
    return ""
}

<< Where the linked file is, or "" (a native module, a missing file).
string FileOf(Ast.Node declaration, string directory) {
    string target = Text.replace(declaration.Value, "\"", "")
    if (Text.startsWith(target, "@clpp.")) {
        string std = Text.replace(Env.get("CLPP_STD"), "\\", "/")
        if (std == "") {
            return ""
        }
        string file = std .: "/" .: target[6 .. len(target)] .: ".clp"
        if (Readable(file)) {
            return file
        }
        return ""
    }
    if (Text.startsWith(target, "pkg:")) {
        return PackageFile(target, directory)
    }
    string file = target
    if (directory != "") {
        file = directory .: "/" .: target
    }
    file = Normalize(file)
    if (Readable(file)) {
        return file
    }
    return ""
}

<< The modules `module` links, as far as they can be read and parsed.
export array<LinkedModule> Load(Ast.Module module, string path) {
    string clean = Text.replace(path, "\\", "/")
    string directory = ""
    if (Text.lastIndexOf(clean, "/") >= 0) {
        directory = clean[0 .. Text.lastIndexOf(clean, "/")]
    }
    CurrentDirectory = directory
    array<LinkedModule> loaded = {}
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind != Ast.NodeKind::LinkDeclaration) {
            continue
        }
        string file = FileOf(declaration, directory)
        if (file == "") {
            continue
        }
        try {
            string source = Fs.read(file)
            array<TokenModule.Token> tokens = Lexing.Lex(source)
            Ast.Module parsed = Parsing.ParseFile(file, source, tokens)
            push(loaded, LinkedModule { Alias = AliasOf(declaration), Module = parsed, Tokens = tokens })
        } catch (error) {
            << A file that does not parse gives no types.
        }
    }
    return loaded
}
