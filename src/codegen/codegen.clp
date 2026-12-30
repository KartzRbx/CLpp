<<[ Code generator: turns the AST of one module into CL++ bytecode (.clpb text)
    for the register virtual machine clpp-vm.

    Registers: parameters first (methods: r0 is @this), then locals, then
    temporaries. Temporaries are released at the end of every statement.
    Top-level variables become globals; top-level statements run in __main.

    Linked files are compiled into the same output. Their names get a module
    prefix (`ast$Node`), and their top-level code runs in `<prefix>$__init`,
    dependencies first, before __main. ]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule
link "../lexer/lexer.clp" as Lexing
link "../parser/parser.clp" as Parsing
link @clpp.text as Text
link @clpp.fs as Fs
link @clpp.env as Env
link @clpp.sys as Sys

const array<string> NUMERIC_TYPES = array<string>(
    "number", "float", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f16", "f32", "f64"
)

<< Parameters and return values of these types turn whole numbers into floats,
<< so `x / 2` never truncates. Rounding to f16/f32 only happens when stored.
const array<string> FLOAT_TYPES = array<string>("float", "f16", "f32", "f64")

const array<string> BUILTINS = array<string>(
    "post", "warn", "report", "len", "push", "pop", "insert", "remove", "find", "sort", "args",
    "freeze", "unfreeze", "isfreeze", "assert", "assertEqual"
)

def Scope {
    array<string> Names
    array<number> Registers
    array<string> Types
}

def Loop {
    string ContinueLabel
    string BreakLabel
    number TryDepth
    << Defers active when the loop started: break/continue run the newer ones.
    number DeferBase
}

<< A `defer` waiting for its block to end. The rest of the block runs inside
<< its TRY (depth TryDepth), and its names resolve in Scopes, the scopes as
<< they were where the defer was written.
def Pending {
    Ast.Node Body
    number TryDepth
    array<Scope> Scopes
}

<< Modules already compiled into the output, shared by all generators.
def Registry {
    array<string> Paths
    array<string> Prefixes
    array<Generator> Modules
    array<string> Inits
    << `comptime { }` blocks: their functions and where they were written.
    array<string> Comptimes
    array<string> ComptimePlaces
}

export def Generator {
    string Prefix
    Registry Modules
    array<string> LinkAliases
    array<string> LinkPrefixes
    string SourcePath
    array<TokenModule.Token> Tokens
    array<string> Lines
    array<string> Body
    array<string> Functions
    array<Ast.Node> Defs
    array<string> Enums
    array<string> Globals
    array<string> GlobalTypes
    array<string> NativeAliases
    array<string> NativeModules
    << `def Hero = Units.Player`: alias names and the types they stand for.
    array<string> AliasNames
    array<string> AliasTargets
    array<Scope> Scopes
    array<Loop> Loops
    array<Pending> Deferred
    << The `{}` of the module (their first tokens, in order) and what each one
    << is, "d" or "a", asked to the type checker when first needed.
    array<number> Empties
    string EmptyKinds
    number InDefer
    number Next
    number MaxRegisters
    number LabelCount
    number LambdaCount
    number TryDepth
    number LastLine
    bool InMethod
    bool InMain
    << How the function being compiled converts what it returns (FloatPlace).
    string ReturnPlace
    << The places of the module that put a value in a collection or an enum
    << field (the first token of the value, in order), and the ones where a
    << whole number becomes a float, asked to the type checker when needed.
    array<number> Sites
    dictionary<number, bool> FloatSites
    bool SitesKnown

    << ------------------------------------------------------------ output

    void Emit(string instruction) {
        push(@Body, "  " .: instruction)
    }

    string NewLabel() {
        @LabelCount += 1
        return "L" .: @LabelCount
    }

    void Mark(string label) {
        push(@Body, label .: ":")
    }

    void Fail(Ast.Node node, string message) {
        number line = 0
        if (node.StartToken < len(@Tokens)) {
            line = @Tokens[node.StartToken].Line
        }
        report("codegen: " .: message .: " (" .: @SourcePath .: " line " .: line .: ")")
    }

    << ------------------------------------------------------------ modules

    << Name as it appears in the bytecode: `prefix$name` in linked modules.
    string Q(string name) {
        if (@Prefix == "") {
            return name
        }
        return @Prefix .: "$" .: name
    }

    << Prefix of a linked file alias, or "".
    string LinkedPrefix(Ast.Node node) {
        if (node.Kind != Ast.NodeKind::IdentifierExpression or @Local(node.Name) >= 0) {
            return ""
        }
        number index = find(@LinkAliases, node.Name)
        if (index < 0) {
            return ""
        }
        return @LinkPrefixes[index]
    }

    << Bytecode name of a def written `Name` or `Alias.Name` in this module.
    string DefName(string written) {
        number dot = Text.indexOf(written, ".")
        if (dot > 0) {
            number alias = find(@LinkAliases, written[0 .. dot])
            if (alias >= 0) {
                return @LinkPrefixes[alias] .: "$" .: written[dot + 1 .. len(written)]
            }
        }
        return @Q(written)
    }

    << A type as the native call sees it: `[i32` an array, `{Slot:i32}` an
    << extern def, `(i32:Slot,Slot)` a callback (result, then parameters).
    string CType(string typeName, string callback) {
        if (len(typeName) > len("array<") and typeName[0 .. len("array<")] == "array<") {
            return "[" .: typeName[len("array<") .. len(typeName) - 1]
        }
        if (Text.startsWith(typeName, "func") and callback != "") {
            array<string> parts = Text.split(callback, ";")
            string text = "(" .: @CType(parts[len(parts) - 1], "") .: ":"
            number i = 0
            while (i < len(parts) - 1) {
                if (i > 0) {
                    text = text .: ","
                }
                text = text .: @CType(parts[i], "")
                i += 1
            }
            return text .: ")"
        }
        Ast.Node definition = @DefNode(typeName)
        if (definition.Name != "" and definition.Extern != "") {
            string text = "{" .: definition.Name .: ":"
            bool first = true
            for (Ast.Node member in definition.Children) {
                if (member.Kind == Ast.NodeKind::FieldDeclaration) {
                    if (not first) {
                        text = text .: ","
                    }
                    text = text .: member.TypeName
                    first = false
                }
            }
            return text .: "}"
        }
        return typeName
    }

    << A type as `__is` reads it: defs and enums by their name in the
    << bytecode (`Units$Hero`), also inside `array<...>`.
    string RuntimeType(string written) {
        number open = Text.indexOf(written, "<")
        if (open > 0 and Text.endsWith(written, ">")) {
            string inner = written[open + 1 .. len(written) - 1]
            array<string> args = {}
            string current = ""
            number depth = 0
            number i = 0
            while (i < len(inner)) {
                string c = inner[i .. i + 1]
                if (c == "<") {
                    depth += 1
                } else if (c == ">") {
                    depth -= 1
                }
                if (c == "," and depth == 0) {
                    push(args, @RuntimeType(Text.trim(current)))
                    current = ""
                } else {
                    current = current .: c
                }
                i += 1
            }
            push(args, @RuntimeType(Text.trim(current)))
            return written[0 .. open] .: "<" .: Text.join(args, ",") .: ">"
        }
        number dot = Text.indexOf(written, ".")
        if (dot > 0) {
            number alias = find(@LinkAliases, written[0 .. dot])
            if (alias >= 0) {
                return @LinkPrefixes[alias] .: "$" .: written[dot + 1 .. len(written)]
            }
        } else if (@FindDef(written).Name != "" or find(@Enums, written) >= 0) {
            return @Q(written)
        }
        return written
    }

    << The def node and the generator (module) that declares it.
    Ast.Node DefNode(string written) {
        number dot = Text.indexOf(written, ".")
        if (dot > 0) {
            number alias = find(@LinkAliases, written[0 .. dot])
            if (alias >= 0) {
                return @LinkedModule(@LinkPrefixes[alias]).FindDef(written[dot + 1 .. len(written)])
            }
        }
        return @FindDef(written)
    }

    Generator DefOwner(string written) {
        number dot = Text.indexOf(written, ".")
        if (dot > 0) {
            number alias = find(@LinkAliases, written[0 .. dot])
            if (alias >= 0) {
                return @LinkedModule(@LinkPrefixes[alias])
            }
        }
        return @this
    }

    << Base def of `def Player:Pair<number, string>` without its type
    << arguments (`Pair`); "" when the def has no base.
    string BaseName(Ast.Node definition) {
        number open = Text.indexOf(definition.Value, "<")
        if (open > 0) {
            return Text.trim(definition.Value[0 .. open])
        }
        return definition.Value
    }

    << Fields of a def including inherited ones, base fields first.
    array<Ast.Node> AllFields(Ast.Node definition) {
        array<Ast.Node> fields = array<Ast.Node>()
        if (@BaseName(definition) != "") {
            Generator owner = @DefOwner(@BaseName(definition))
            Ast.Node base = @DefNode(@BaseName(definition))
            if (base.Name == "") {
                @Fail(definition, "base def '" .: @BaseName(definition) .: "' not found")
            }
            if (base.IsFinal) {
                @Fail(definition, base.Name .: " is final, so " .: definition.Name .: " cannot inherit from it")
            }
            for (Ast.Node inherited in owner.AllFields(base)) {
                bool overridden = false
                for (Ast.Node member in definition.Children) {
                    if (member.Kind == Ast.NodeKind::FieldDeclaration and member.Name == inherited.Name) {
                        overridden = true
                    }
                }
                if (not overridden) {
                    push(fields, inherited)
                }
            }
        }
        for (Ast.Node member in definition.Children) {
            if (member.Kind == Ast.NodeKind::FieldDeclaration) {
                push(fields, member)
            }
        }
        return fields
    }

    Generator LinkedModule(string prefix) {
        return @Modules.Modules[find(@Modules.Prefixes, prefix)]
    }

    << Folder part of a path ("" when there is none).
    string Directory(string path) {
        string clean = Text.replace(path, "\\", "/")
        number slash = Text.lastIndexOf(clean, "/")
        if (slash < 0) {
            return ""
        }
        return clean[0 .. slash]
    }

    << `a/b/../c` -> `a/c`, keeping a leading `/` or drive.
    string Normalize(string path) {
        string clean = Text.replace(path, "\\", "/")
        array<string> parts = array<string>()
        for (string part in Text.split(clean, "/")) {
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
        if (Text.startsWith(clean, "/")) {
            joined = "/" .: joined
        }
        return joined
    }

    << `pkg:utils/text.clp` (packages.rs has the same rule): the nearest
    << folder with clpp.toml above this file, then clpp_packages/utils/text.clp
    << there, or the folder written in clpp_packages/utils.path.
    string PackageFile(Ast.Node declaration, string written) {
        string rest = written[4 .. len(written)]
        number slash = Text.indexOf(rest, "/")
        guard (slash > 0) else {
            @Fail(declaration, "a package link names the package and a file: pkg:name/file.clp")
        }
        string name = rest[0 .. slash]
        string file = rest[slash + 1 .. len(rest)]
        string dir = @Directory(@SourcePath)
        while (true) {
            string manifest = "clpp.toml"
            if (dir != "") {
                manifest = dir .: "/clpp.toml"
            }
            if (Fs.exists(manifest)) {
                break
            }
            guard (dir != "") else {
                @Fail(declaration, "'" .: written .: "' needs a clpp.toml: none found above " .: @SourcePath)
            }
            dir = @Directory(dir)
        }
        string root = ""
        if (dir != "") {
            root = dir .: "/"
        }
        string base = root .: "clpp_packages/" .: name
        string marker = base .: ".path"
        if (Fs.exists(marker)) {
            string target = Text.trim(Fs.read(marker))
            if (Text.startsWith(target, "/") or Text.contains(target, ":")) {
                base = target
            } else {
                base = @Normalize(root .: target)
            }
        } else if (not Fs.exists(base)) {
            @Fail(declaration, "package '" .: name .: "' is not installed: add it to clpp.toml and run clpp-boot install")
        }
        return @Normalize(base .: "/" .: file)
    }

    << Joins a link path to the folder of the current file, resolving . and ..
    string Resolve(string relative) {
        string clean = Text.replace(relative, "\\", "/")
        array<string> parts = array<string>()
        bool absolute = Text.startsWith(clean, "/") or Text.contains(clean, ":")
        if (not absolute and @Directory(@SourcePath) != "") {
            parts = Text.split(@Directory(@SourcePath), "/")
        }
        array<string> result = array<string>()
        for (string part in parts) {
            push(result, part)
        }
        for (string part in Text.split(clean, "/")) {
            if (part == "..") {
                if (len(result) > 0 and result[len(result) - 1] != "..") {
                    pop(result)
                } else {
                    push(result, part)
                }
            } else if (part != "." and part != "") {
                push(result, part)
            }
        }
        string joined = Text.join(result, "/")
        if (Text.startsWith(clean, "/")) {
            joined = "/" .: joined
        }
        return joined
    }

    << A standard module written in CL++ (@clpp.vec is std/vec.clp), or ""
    << when the name is a native module. clpp-boot sets CLPP_STD.
    string StdFile(string written) {
        string dir = Text.replace(Env.get("CLPP_STD"), "\\", "/")
        if (dir == "") {
            return ""
        }
        string file = dir .: "/" .: written[6 .. len(written)] .: ".clp"
        if (Fs.exists(file)) {
            return file
        }
        return ""
    }

    << The file a link names: std, package or relative path.
    string LinkPath(Ast.Node declaration) {
        string quoted = declaration.Value
        if (Text.startsWith(quoted, "@")) {
            return @StdFile(quoted)
        }
        if (Text.startsWith(quoted, "\"pkg:")) {
            return @PackageFile(declaration, quoted[1 .. len(quoted) - 1])
        }
        return @Resolve(quoted[1 .. len(quoted) - 1])
    }

    << A link without `as`: the linked file's `!as` name, else its file name.
    string DefaultAlias(string path) {
        if (Fs.exists(path)) {
            string named = ModuleNameIn(Fs.read(path))
            if (named != "") {
                return named
            }
        }
        string stem = path
        if (Text.lastIndexOf(stem, "/") >= 0) {
            stem = stem[Text.lastIndexOf(stem, "/") + 1 .. len(stem)]
        }
        if (Text.endsWith(stem, ".clp")) {
            stem = stem[0 .. len(stem) - 4]
        }
        return stem
    }

    << Compiles a linked file once and returns its prefix.
    string Link(Ast.Node declaration) {
        string path = @LinkPath(declaration)
        number known = find(@Modules.Paths, path)
        if (known >= 0) {
            return @Modules.Prefixes[known]
        }
        guard (Fs.exists(path)) else {
            @Fail(declaration, "linked file not found: " .: path)
        }

        string stem = path
        if (Text.lastIndexOf(stem, "/") >= 0) {
            stem = stem[Text.lastIndexOf(stem, "/") + 1 .. len(stem)]
        }
        if (Text.endsWith(stem, ".clp")) {
            stem = stem[0 .. len(stem) - 4]
        }
        string prefix = stem
        number suffix = 2
        while (find(@Modules.Prefixes, prefix) >= 0) {
            prefix = stem .: suffix
            suffix += 1
        }

        string source = Fs.read(path)
        auto tokens = Lexing.Lex(source)
        Generator child = Generator {
            Prefix = prefix,
            Modules = @Modules,
            LinkAliases = array<string>(),
            LinkPrefixes = array<string>(),
            SourcePath = path,
            Tokens = tokens,
            Lines = @Lines,
            Body = array<string>(),
            Functions = array<string>(),
            Defs = array<Ast.Node>(),
            Enums = array<string>(),
            Globals = array<string>(),
            GlobalTypes = array<string>(),
            NativeAliases = array<string>(),
            NativeModules = array<string>(),
            AliasNames = array<string>(),
            AliasTargets = array<string>(),
            Scopes = array<Scope>(),
            Loops = array<Loop>(),
            Deferred = array<Pending>(),
            Empties = array<number>(),
            EmptyKinds = ""
        }
        push(@Modules.Paths, path)
        push(@Modules.Prefixes, prefix)
        push(@Modules.Modules, child)
        child.Generate(Parsing.ParseFile(path, source, tokens))
        return prefix
    }

    void TrackLine(Ast.Node node) {
        if (node.StartToken < len(@Tokens)) {
            number line = @Tokens[node.StartToken].Line
            if (line != @LastLine) {
                push(@Body, ".line " .: line)
                @LastLine = line
            }
        }
    }

    << ------------------------------------------------------------ registers

    number Alloc() {
        number register = @Next
        @Next += 1
        if (@Next > @MaxRegisters) {
            @MaxRegisters = @Next
        }
        return register
    }

    void PushScope() {
        push(@Scopes, Scope { Names = array<string>(), Registers = array<number>(), Types = array<string>() })
    }

    void PopScope() {
        pop(@Scopes)
    }

    void Declare(string name, number register) {
        @DeclareTyped(name, register, "")
    }

    void DeclareTyped(string name, number register, string typeName) {
        Scope scope = @Scopes[len(@Scopes) - 1]
        push(scope.Names, name)
        push(scope.Registers, register)
        push(scope.Types, typeName)
    }

    << Declared numeric type of a variable, or "".
    string NumericType(string name) {
        number depth = len(@Scopes) - 1
        while (depth >= 0) {
            Scope scope = @Scopes[depth]
            number index = len(scope.Names) - 1
            while (index >= 0) {
                if (scope.Names[index] == name) {
                    return scope.Types[index]
                }
                index -= 1
            }
            depth -= 1
        }
        number global = find(@Globals, name)
        if (global >= 0) {
            return @GlobalTypes[global]
        }
        return ""
    }

    bool IsLiteralNumber(Ast.Node node) {
        if (node.Kind == Ast.NodeKind::UnaryExpression and node.Name == "-") {
            return @IsLiteralNumber(node.Children[0])
        }
        if (node.Kind != Ast.NodeKind::LiteralExpression or len(node.Value) == 0) {
            return false
        }
        string first = node.Value[0]
        return first != "\"" and first != "'" and node.Value != "true" and node.Value != "false" and node.Value != "null"
    }

    << How a parameter, a loop variable or a return value of this type
    << converts: "float", "float?" for `optional<float>` (null stays null), or "".
    string FloatPlace(string typeName) {
        if (find(FLOAT_TYPES, typeName) >= 0) {
            return "float"
        }
        if (Text.startsWith(typeName, "optional<") and find(FLOAT_TYPES, typeName[len("optional<") .. len(typeName) - 1]) >= 0) {
            return "float?"
        }
        return ""
    }

    << The type a stored value is converted to: a numeric type, "float?" or "".
    string ConvertedType(string typeName) {
        if (find(NUMERIC_TYPES, typeName) >= 0) {
            return typeName
        }
        return @FloatPlace(typeName)
    }

    void Convert(number register, string typeName, bool exact) {
        string flag = "0"
        if (exact) {
            flag = "1"
        }
        @Emit("CONV r" .: register .: " r" .: register .: " " .: typeName .: " " .: flag)
    }

    << Module key ("math") for a native alias ("Math"), or "".
    string NativeModule(Ast.Node node) {
        if (node.Kind != Ast.NodeKind::IdentifierExpression or @Local(node.Name) >= 0) {
            return ""
        }
        number index = find(@NativeAliases, node.Name)
        if (index < 0) {
            return ""
        }
        return @NativeModules[index]
    }

    << Register of a local variable, or -1.
    number Local(string name) {
        number depth = len(@Scopes) - 1
        while (depth >= 0) {
            Scope scope = @Scopes[depth]
            number index = len(scope.Names) - 1
            while (index >= 0) {
                if (scope.Names[index] == name) {
                    return scope.Registers[index]
                }
                index -= 1
            }
            depth -= 1
        }
        return -1
    }

    bool IsGlobal(string name) {
        return @Local(name) < 0 and find(@Globals, name) >= 0
    }

    Ast.Node FindDef(string name) {
        for (Ast.Node definition in @Defs) {
            if (definition.Name == name) {
                return definition
            }
        }
        return Ast.Node { Name = "" }
    }

    << The type an alias stands for: `Hero` -> `Units.Player`. Follows
    << aliases of aliases, here and in linked modules; other names stay.
    string Unalias(string written) {
        string current = written
        number steps = 0
        while (steps < 8) {
            steps += 1
            number dot = Text.indexOf(current, ".")
            if (dot > 0) {
                number alias = find(@LinkAliases, current[0 .. dot])
                if (alias < 0) {
                    return current
                }
                string inner = @LinkedModule(@LinkPrefixes[alias]).Unalias(current[dot + 1 .. len(current)])
                if (Text.contains(inner, ".")) {
                    << An alias in the linked file that points into a third file.
                    return current
                }
                return current[0 .. dot + 1] .: inner
            }
            number index = find(@AliasNames, current)
            if (index < 0) {
                return current
            }
            current = @AliasTargets[index]
        }
        return current
    }

    << The expression that names a type written `Name` or `Alias.Name`.
    Ast.Node TypePath(string written, Ast.Node at) {
        number dot = Text.indexOf(written, ".")
        if (dot > 0) {
            Ast.Node owner = Ast.Node { Kind = Ast.NodeKind::IdentifierExpression, Name = written[0 .. dot], StartToken = at.StartToken, EndToken = at.EndToken, Children = array<Ast.Node>() }
            return Ast.Node { Kind = Ast.NodeKind::MemberExpression, Name = written[dot + 1 .. len(written)], StartToken = at.StartToken, EndToken = at.EndToken, Children = array<Ast.Node>({ owner }) }
        }
        return Ast.Node { Kind = Ast.NodeKind::IdentifierExpression, Name = written, StartToken = at.StartToken, EndToken = at.EndToken, Children = array<Ast.Node>() }
    }

    << Does the linked module with this prefix declare `name` itself?
    bool LinkedDeclares(string prefix, string name) {
        Generator linked = @LinkedModule(prefix)
        return find(linked.Functions, name) >= 0
            or find(linked.Globals, name) >= 0
            or find(linked.Enums, name) >= 0
            or linked.FindDef(name).Name != ""
    }

    << `Alias.Name` where Name is a member of the table the linked module
    << returned (`return { Name = ... }`) instead of a declaration.
    bool FromReturnedTable(string prefix, string name) {
        return not @LinkedDeclares(prefix, name) and find(@LinkedModule(prefix).Globals, "__return") >= 0
    }

    << Reads `Alias.Name` from the returned table into `target`.
    void ReturnedMember(string prefix, string name, number target) {
        number key = @Alloc()
        @Emit("GETG r" .: target .: " " .: prefix .: "$__return")
        @Emit("LOADS r" .: key .: " \"" .: name .: "\"")
        @Emit("INDEX r" .: target .: " r" .: target .: " r" .: key)
    }

    << ------------------------------------------------------------ module

    string Generate(Ast.Module module) {
        for (Ast.Node declaration in module.Declarations) {
            @FindEmpties(declaration)
            @FindSites(declaration)
        }
        array<Ast.Node> topLevel = array<Ast.Node>()
        for (Ast.Node declaration in module.Declarations) {
            if (declaration.Kind == Ast.NodeKind::FunctionDeclaration) {
                push(@Functions, declaration.Name)
            } else if (declaration.Kind == Ast.NodeKind::DefDeclaration) {
                push(@Defs, declaration)
            } else if (declaration.Kind == Ast.NodeKind::EnumDeclaration) {
                push(@Enums, declaration.Name)
            } else if (declaration.Kind == Ast.NodeKind::VariableDeclaration) {
                push(@Globals, declaration.Name)
                push(@GlobalTypes, @ConvertedType(declaration.TypeName))
                push(topLevel, declaration)
            } else if (declaration.Kind == Ast.NodeKind::LinkDeclaration) {
                if (len(declaration.Value) > 6 and declaration.Value[0 .. 6] == "@clpp." and @StdFile(declaration.Value) != "") {
                    << A std module written in CL++: linked like a file.
                    string alias = declaration.Name
                    if (alias == "") {
                        string short = declaration.Value[6 .. len(declaration.Value)]
                        alias = Text.upper(short[0 .. 1]) .: short[1 .. len(short)]
                    }
                    push(@LinkAliases, alias)
                    push(@LinkPrefixes, @Link(declaration))
                } else if (len(declaration.Value) > 6 and declaration.Value[0 .. 6] == "@clpp.") {
                    push(@NativeAliases, declaration.Name)
                    push(@NativeModules, declaration.Value[6 .. len(declaration.Value)])
                } else {
                    string fileAlias = declaration.Name
                    if (fileAlias == "") {
                        fileAlias = @DefaultAlias(@LinkPath(declaration))
                    }
                    push(@LinkAliases, fileAlias)
                    push(@LinkPrefixes, @Link(declaration))
                }
            } else if (declaration.Kind == Ast.NodeKind::TypeDeclaration) {
                Ast.Node target = declaration.Children[0]
                if (target.Kind == Ast.NodeKind::TypeReference and len(target.Children) == 0) {
                    push(@AliasNames, declaration.Name)
                    push(@AliasTargets, target.TypeName)
                }
            } else {
                if (
                    @Prefix != ""
                    and declaration.Kind == Ast.NodeKind::ReturnStatement
                    and len(declaration.Children) > 0
                    and find(@Globals, "__return") < 0
                ) {
                    << A linked module that ends with `return { ... }`: the table is
                    << kept in a global so `Alias.Member` can read it.
                    push(@Globals, "__return")
                    push(@GlobalTypes, "")
                }
                push(topLevel, declaration)
            }
        }

        if (@Prefix == "") {
            << The entry module writes the header first: linked files were
            << appended while their links were read, so put it in front.
            array<string> linked = array<string>()
            for (string line in @Lines) {
                push(linked, line)
            }
            while (len(@Lines) > 0) {
                pop(@Lines)
            }
            push(@Lines, ".clpb 1")
            string moduleName = module.Name
            if (moduleName == "") {
                moduleName = "Main"
            }
            push(@Lines, ".module " .: moduleName)
            for (string line in linked) {
                push(@Lines, line)
            }
        }
        if (@SourcePath != "") {
            push(@Lines, ".source " .: @SourcePath)
        }
        for (Ast.Node declaration in module.Declarations) {
            if (declaration.Kind == Ast.NodeKind::EnumDeclaration) {
                string line = ".enum " .: @Q(declaration.Name)
                for (Ast.Node member in declaration.Children) {
                    line = line .: " " .: member.Name
                }
                push(@Lines, line)
            }
        }
        for (Ast.Node definition in @Defs) {
            string line = ".def " .: @Q(definition.Name)
            for (Ast.Node member in @AllFields(definition)) {
                line = line .: " " .: member.Name
                string converted = @ConvertedType(member.TypeName)
                if (converted != "") {
                    line = line .: ":" .: converted
                }
            }
            push(@Lines, line)
            if (@BaseName(definition) != "") {
                push(@Lines, ".base " .: @Q(definition.Name) .: " " .: @DefName(@BaseName(definition)))
            }
            if (definition.IsValue) {
                push(@Lines, ".value " .: @Q(definition.Name))
            }
        }
        for (string global in @Globals) {
            push(@Lines, ".global " .: @Q(global))
        }

        for (Ast.Node definition in @Defs) {
            @Defaults(definition)
            for (Ast.Node member in definition.Children) {
                if (member.Kind == Ast.NodeKind::FunctionDeclaration) {
                    @Function(member, definition.Name)
                }
            }
        }
        for (Ast.Node declaration in module.Declarations) {
            if (declaration.Kind == Ast.NodeKind::FunctionDeclaration) {
                @Function(declaration, "")
            }
        }
        @Main(topLevel)
        if (@Prefix == "") {
            @RunComptimes()
        }
        return Text.join(@Lines, "\n") .: "\n"
    }

    << `comptime { }`: each block became a function. The program as compiled so
    << far runs it (without __main, so no top-level code runs) and the body of
    << the function is replaced by the value it gave.
    void RunComptimes() {
        number c = 0
        while (c < len(@Modules.Comptimes)) {
            string name = @Modules.Comptimes[c]
            array<string> program = array<string>()
            bool skipping = false
            for (string line in @Lines) {
                if (Text.startsWith(line, ".func __main ")) {
                    skipping = true
                }
                if (not skipping) {
                    push(program, line)
                }
                if (skipping and line == ".end") {
                    skipping = false
                }
                if (len(program) == 2 and Text.startsWith(line, ".module ")) {
                    push(program, ".global __comptime")
                }
            }
            push(program, ".func __main 0 1")
            push(program, "  CALL r0 " .: name .: " r0 0")
            push(program, "  SETG __comptime r0")
            push(program, "  RETN")
            push(program, ".end")
            string load = ""
            try {
                load = Sys.comptime(Text.join(program, "\n") .: "\n")
            } catch (error) {
                report("codegen: " .: error .: " (" .: @Modules.ComptimePlaces[c] .: ")")
            }
            << Replace the function's body by the value: one load, or for an
            << array the instructions that build it (register n for nesting
            << level n, so the deepest register decides the count).
            array<string> loads = Text.split(load, "\n")
            number registers = 1
            for (string instruction in loads) {
                number used = Text.toNumber(Text.replace(Text.split(instruction, " ")[1], "r", "")) + 1
                if (used > registers) {
                    registers = used
                }
            }
            array<string> lines = array<string>()
            bool inside = false
            for (string line in @Lines) {
                if (Text.startsWith(line, ".func " .: name .: " ")) {
                    inside = true
                    push(lines, ".func " .: name .: " 0 " .: registers)
                    for (string instruction in loads) {
                        push(lines, "  " .: instruction)
                    }
                    push(lines, "  RET r0")
                    push(lines, ".end")
                } else if (inside) {
                    if (line == ".end") {
                        inside = false
                    }
                } else {
                    push(lines, line)
                }
            }
            @Lines = lines
            c += 1
        }
    }

    << `Def.__defaults`: sets every field to its default; construction calls it
    << first and then stores the fields that were given.
    void Defaults(Ast.Node definition) {
        @BeginFunction(true, false)
        @Alloc()
        if (@BaseName(definition) != "") {
            << Inherited fields get the base def's defaults first.
            number ignored = @Alloc()
            @Emit("CALL r" .: ignored .: " " .: @DefName(@BaseName(definition)) .: ".__defaults r0 1")
        }
        << `def Pair<K, V>`: a `K Key` without a default stays null (NEW made
        << it so). Writing null here would break `def Player:Pair<number, ...>`
        << when Player declares `number Key`.
        array<string> typeParameters = Text.split(definition.TypeName, ",")
        for (Ast.Node member in definition.Children) {
            if (
                member.Kind == Ast.NodeKind::FieldDeclaration
                and len(member.Children) == 0
                and definition.TypeName != ""
                and find(typeParameters, member.TypeName) >= 0
            ) {
                continue
            }
            if (member.Kind == Ast.NodeKind::FieldDeclaration) {
                number mark = @Next
                number value = @Alloc()
                if (len(member.Children) > 0) {
                    member.Children[0] = @TargetTyped(member.Children[0], member.TypeName)
                    @Expression(member.Children[0], value)
                } else {
                    @ZeroValue(member.TypeName, value)
                }
                @Emit("SETF r0 " .: member.Name .: " r" .: value)
                @Next = mark
            }
        }
        @EndFunction(@Q(definition.Name) .: ".__defaults", 1)
    }

    void BeginFunction(bool isMethod, bool isMain) {
        @Body = array<string>({})
        @Scopes = array<Scope>()
        @Loops = array<Loop>()
        @Deferred = array<Pending>()
        @InDefer = 0
        @Next = 0
        @MaxRegisters = 0
        @TryDepth = 0
        @LastLine = -1
        @InMethod = isMethod
        @InMain = isMain
        @ReturnPlace = ""
        @PushScope()
    }

    void EndFunction(string name, number parameters) {
        @Emit("RETN")
        number registers = @MaxRegisters
        if (registers < parameters) {
            registers = parameters
        }
        if (registers < 1) {
            registers = 1
        }
        push(@Lines, ".func " .: name .: " " .: parameters .: " " .: registers)
        for (string line in @Body) {
            push(@Lines, line)
        }
        push(@Lines, ".end")
    }

    void Parameter(Ast.Node node, bool converts) {
        number register = @Alloc()
        string place = @FloatPlace(node.TypeName)
        if (converts and place != "") {
            @DeclareTyped(node.Name, register, @ConvertedType(node.TypeName))
            @Convert(register, place, false)
        } else {
            @Declare(node.Name, register)
        }
    }

    << The value of a `return`, in a register.
    number Returned(Ast.Node value) {
        number register = @Operand(value)
        if (@ReturnPlace != "") {
            @Convert(register, @ReturnPlace, false)
        }
        return register
    }

    void Function(Ast.Node function, string owner) {
        bool isMethod = owner != ""
        @BeginFunction(isMethod, false)
        @ReturnPlace = @FloatPlace(function.TypeName)
        number parameters = 0
        if (isMethod) {
            @Alloc()
            parameters = 1
        }
        Ast.Node body = function.Children[len(function.Children) - 1]
        << `extern "c" i32 abs(i32 x)`: the C types travel with the call.
        string signature = @CType(function.TypeName, "") .: ":"
        for (Ast.Node child in function.Children) {
            if (child.Kind == Ast.NodeKind::Parameter) {
                @Parameter(child, function.Extern == "")
                if (parameters > 0) {
                    signature = signature .: ","
                }
                signature = signature .: @CType(child.TypeName, child.Extern)
                parameters += 1
            }
        }
        @TrackLine(function)
        if (function.Extern != "") {
            number result = @Alloc()
            @Emit(
                "FFI r" .: result .: " \"" .: function.Extern .: "\" \"" .: function.Name
                    .: "\" \"" .: signature .: "\" r0 " .: parameters
            )
            @Emit("RET r" .: result)
        }
        @Statements(body.Children)
        string name = @Q(function.Name)
        if (isMethod) {
            name = @Q(owner) .: "." .: function.Name
        }
        @EndFunction(name, parameters)
    }

    void Main(array<Ast.Node> statements) {
        @BeginFunction(false, true)
        if (@Prefix == "") {
            << Linked modules run first, dependencies before the modules that use them.
            for (string init in @Modules.Inits) {
                number result = @Alloc()
                @Emit("CALL r" .: result .: " " .: init .: " r" .: result .: " 0")
            }
        }
        for (Ast.Node statement in statements) {
            @Statement(statement)
        }
        if (@Prefix == "") {
            @EndFunction("__main", 0)
        } else {
            @EndFunction(@Q("__init"), 0)
            push(@Modules.Inits, @Q("__init"))
        }
    }

    << ------------------------------------------------------------ statements

    void Statement(Ast.Node node) {
        @TrackLine(node)
        number mark = @Next
        Ast.NodeKind kind = node.Kind

        match (kind) {
            Ast.NodeKind::Block => {
                @PushScope()
                @Statements(node.Children)
                @PopScope()
                @Next = mark
            }
            Ast.NodeKind::DeferStatement => {
                @Fail(node, "'defer' belongs inside a function or a block")
            }
            Ast.NodeKind::ExpressionStatement => {
                @Expression(node.Children[0], @Alloc())
                @Next = mark
            }
            Ast.NodeKind::VariableDeclaration => {
                @VariableDeclaration(node, mark)
            }
            Ast.NodeKind::ReturnStatement => {
                if (@InDefer > 0) {
                    @Fail(node, "'return' cannot leave a defer")
                }
                if (len(@Deferred) > 0) {
                    << The value first, then the defers (they cannot change it).
                    number value = @Alloc()
                    if (len(node.Children) > 0) {
                        @Expression(node.Children[0], value)
                        if (@ReturnPlace != "") {
                            @Convert(value, @ReturnPlace, false)
                        }
                    }
                    number savedTry = @TryDepth
                    @LeaveDefers(0)
                    @TryDepth = savedTry
                    if (len(node.Children) == 0) {
                        @Emit("RETN")
                    } else {
                        @Emit("RET r" .: value)
                    }
                } else if (len(node.Children) == 0) {
                    @Emit("RETN")
                } else if (@InMain and @Prefix != "" and len(@Scopes) == 1) {
                    @Emit("SETG " .: @Q("__return") .: " r" .: @Operand(node.Children[0]))
                    @Emit("RETN")
                } else {
                    @Emit("RET r" .: @Returned(node.Children[0]))
                }
                @Next = mark
            }
            Ast.NodeKind::IfStatement => {
                string otherwise = @NewLabel()
                string done = @NewLabel()
                @Emit("JF r" .: @Operand(node.Children[0]) .: " " .: otherwise)
                @Next = mark
                @Statement(node.Children[1])
                if (len(node.Children) > 2) {
                    @Emit("JMP " .: done)
                    @Mark(otherwise)
                    @Statement(node.Children[2])
                    @Mark(done)
                } else {
                    @Mark(otherwise)
                }
            }
            Ast.NodeKind::WhileStatement => {
                string start = @NewLabel()
                string done = @NewLabel()
                @Mark(start)
                @Emit("JF r" .: @Operand(node.Children[0]) .: " " .: done)
                @Next = mark
                @LoopBody(node.Children[1], start, done)
                @Emit("JMP " .: start)
                @Mark(done)
            }
            Ast.NodeKind::DoWhileStatement => {
                string start = @NewLabel()
                string again = @NewLabel()
                string done = @NewLabel()
                @Mark(start)
                @LoopBody(node.Children[0], again, done)
                @Mark(again)
                @Emit("JT r" .: @Operand(node.Children[1]) .: " " .: start)
                @Mark(done)
                @Next = mark
            }
            Ast.NodeKind::ForInStatement => {
                @ForIn(node, mark)
            }
            Ast.NodeKind::GuardStatement => {
                string ok = @NewLabel()
                @Emit("JT r" .: @Operand(node.Children[0]) .: " " .: ok)
                @Next = mark
                @Statement(node.Children[1])
                @Emit("FAIL \"guard else block must leave the scope (return, break, continue or report)\"")
                @Mark(ok)
            }
            Ast.NodeKind::TryStatement => {
                @Try(node, mark)
            }
            Ast.NodeKind::MatchStatement => {
                @Match(node, mark)
            }
            Ast.NodeKind::BreakStatement, Ast.NodeKind::ContinueStatement => {
                if (len(@Loops) == 0) {
                    @Fail(node, "'" .: node.Name .: "' outside of a loop")
                }
                Loop loop = @Loops[len(@Loops) - 1]
                number savedTry = @TryDepth
                @LeaveDefers(loop.DeferBase)
                number open = @TryDepth - loop.TryDepth
                while (open > 0) {
                    @Emit("ENDTRY")
                    open -= 1
                }
                @TryDepth = savedTry
                if (kind == Ast.NodeKind::BreakStatement) {
                    @Emit("JMP " .: loop.BreakLabel)
                } else {
                    @Emit("JMP " .: loop.ContinueLabel)
                }
            }
            Ast.NodeKind::FunctionDeclaration, Ast.NodeKind::DefDeclaration, Ast.NodeKind::EnumDeclaration => {
                @Fail(node, "declarations are only allowed at the top level")
            }
            _ => {
                @Fail(node, "unsupported statement " .: kind)
            }
        }
    }

    << A block's statements. After a `defer`, the rest of the block runs inside
    << a TRY so the deferred code also runs on an error; it is compiled inline
    << at the end of the block (last defer first) and before each
    << return/break/continue that leaves the block.
    void Statements(array<Ast.Node> statements) {
        number base = len(@Deferred)
        array<number> errors = array<number>()
        array<string> handlers = array<string>()
        for (Ast.Node statement in statements) {
            if (statement.Kind == Ast.NodeKind::DeferStatement) {
                @TrackLine(statement)
                number error = @Alloc()
                @Alloc()
                string handler = @NewLabel()
                @Emit("TRY r" .: error .: " " .: handler)
                @TryDepth += 1
                push(@Deferred, Pending { Body = statement.Children[0], TryDepth = @TryDepth, Scopes = @ScopeSnapshot() })
                push(errors, error)
                push(handlers, handler)
            } else {
                @Statement(statement)
            }
        }
        number index = len(errors) - 1
        while (index >= 0) {
            Pending pending = @Deferred[base + index]
            pop(@Deferred)
            string done = @NewLabel()
            @Emit("ENDTRY")
            @TryDepth -= 1
            @RunDeferred(pending)
            @Emit("JMP " .: done)
            << An error in the block: run the defer, then raise the error again.
            @Mark(handlers[index])
            @RunDeferred(pending)
            @Reraise(errors[index], errors[index] + 1)
            @Mark(done)
            index -= 1
        }
    }

    << The scopes as they are now; the innermost one is copied, so names
    << declared after the defer stay out of its reach.
    array<Scope> ScopeSnapshot() {
        array<Scope> copy = array<Scope>()
        for (Scope scope in @Scopes) {
            push(copy, scope)
        }
        Scope last = @Scopes[len(@Scopes) - 1]
        Scope frozen = Scope { Names = array<string>(), Registers = array<number>(), Types = array<string>() }
        number i = 0
        while (i < len(last.Names)) {
            push(frozen.Names, last.Names[i])
            push(frozen.Registers, last.Registers[i])
            push(frozen.Types, last.Types[i])
            i += 1
        }
        copy[len(copy) - 1] = frozen
        return copy
    }

    << Compiles a defer's body where it runs, with the names it saw.
    void RunDeferred(Pending pending) {
        array<Scope> savedScopes = @Scopes
        array<Loop> savedLoops = @Loops
        number mark = @Next
        @Scopes = pending.Scopes
        @Loops = array<Loop>()
        @InDefer += 1
        @Statement(pending.Body)
        @InDefer -= 1
        @Scopes = savedScopes
        @Loops = savedLoops
        @Next = mark
    }

    << Before a return/break/continue: the defers newer than `base` run now,
    << innermost first, each outside its own TRY. Leaves @TryDepth lowered.
    void LeaveDefers(number base) {
        number index = len(@Deferred) - 1
        while (index >= base) {
            Pending pending = @Deferred[index]
            while (@TryDepth >= pending.TryDepth) {
                @Emit("ENDTRY")
                @TryDepth -= 1
            }
            @RunDeferred(pending)
            index -= 1
        }
    }

    << Raises again the error a TRY caught: the reported object when there is
    << one, else the message.
    void Reraise(number error, number thrown) {
        number again = @Alloc()
        string raise = @NewLabel()
        @Emit("MOVE r" .: again .: " r" .: thrown)
        @Emit("JT r" .: again .: " " .: raise)
        @Emit("MOVE r" .: again .: " r" .: error)
        @Mark(raise)
        @Emit("CALLB r" .: again .: " report r" .: again .: " 1")
    }

    void LoopBody(Ast.Node body, string continueLabel, string breakLabel) {
        push(@Loops, Loop { ContinueLabel = continueLabel, BreakLabel = breakLabel, TryDepth = @TryDepth, DeferBase = len(@Deferred) })
        @Statement(body)
        pop(@Loops)
    }

    << A `{}` that was written, not the one the parser makes for `array<T>()`
    << or for a variable without a value.
    bool IsEmptyLiteral(Ast.Node node) {
        return (node.Kind == Ast.NodeKind::ArrayLiteral or node.Kind == Ast.NodeKind::DictionaryLiteral)
            and len(node.Children) == 0
            and node.EndToken > node.StartToken
            and @Tokens[node.StartToken].Kind == TokenModule.TokenKind::LeftBrace
    }

    void FindEmpties(Ast.Node node) {
        if (@IsEmptyLiteral(node)) {
            push(@Empties, node.StartToken)
        }
        for (Ast.Node child in node.Children) {
            @FindEmpties(child)
        }
    }

    << The places that put a value in a collection or an enum field: elements
    << of a literal, `list[i] = value`, the arguments of push, insert and
    << `Shape::Circle(...)`, and what `for (float x in ...)` loops over. The parser of clpp-boot marks the same ones
    << (`placed` in parse.rs).
    void FindSites(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::ArrayLiteral => {
                for (Ast.Node item in node.Children) {
                    push(@Sites, item.StartToken)
                }
            }
            Ast.NodeKind::DictionaryLiteral => {
                for (Ast.Node entry in node.Children) {
                    push(@Sites, entry.Children[1].StartToken)
                }
            }
            Ast.NodeKind::CallExpression => {
                Ast.Node callee = node.Children[0]
                if (
                    callee.Kind == Ast.NodeKind::ScopeExpression
                    or (callee.Kind == Ast.NodeKind::IdentifierExpression and (callee.Name == "push" or callee.Name == "insert"))
                ) {
                    for (number i in 1 .. len(node.Children)) {
                        push(@Sites, node.Children[i].StartToken)
                    }
                }
            }
            Ast.NodeKind::Assignment => {
                Ast.Node place = node.Children[0]
                if (node.Name == "=" and place.Kind == Ast.NodeKind::MemberExpression and place.Name == "[]") {
                    push(@Sites, node.Children[1].StartToken)
                }
            }
            Ast.NodeKind::ForInStatement => {
                if (@FloatPlace(node.Children[0].TypeName) != "") {
                    push(@Sites, node.Children[1].StartToken)
                }
            }
            _ => {}
        }
        for (Ast.Node child in node.Children) {
            @FindSites(child)
        }
    }

    << Whether a whole number given in this place becomes a float: only the
    << type checker knows what the collection holds.
    bool BecomesFloat(Ast.Node node) {
        if (not @SitesKnown) {
            @SitesKnown = true
            sort(@Sites)
            string floats = Sys.floatSites(@SourcePath)
            if (len(floats) != len(@Sites)) {
                @Fail(node, "the compiler and the type checker read this file differently (" .: len(@Sites) .: " and " .: len(floats) .: " values put in collections)")
            }
            number index = Text.indexOf(floats, "f")
            while (index >= 0 and index < len(floats)) {
                if (floats[index] == "f") {
                    @FloatSites[@Sites[index]] = true
                }
                index += 1
            }
        }
        return find(@FloatSites, node.StartToken)
    }

    << The value of a place found by FindSites.
    void Placed(Ast.Node node, number target) {
        if (not @BecomesFloat(node)) {
            @Expression(node, target)
            return
        }
        if (node.Kind == Ast.NodeKind::LiteralExpression and @IsPlainInteger(node.Value)) {
            @Emit("LOADF r" .: target .: " " .: node.Value .: ".0")
            return
        }
        @Expression(node, target)
        @Convert(target, "float?", false)
    }

    bool IsPlainInteger(string text) {
        for (string digit in text) {
            if (not Text.contains("0123456789", digit)) {
                return false
            }
        }
        return true
    }

    << Whether a `{}` creates a dictionary: `seen = {}`, `return {}`... depend
    << on the types around the literal, which only the type checker follows.
    bool IsEmptyDictionary(Ast.Node node) {
        if (@EmptyKinds == "") {
            sort(@Empties)
            @EmptyKinds = Sys.emptyLiterals(@SourcePath)
            if (len(@EmptyKinds) != len(@Empties)) {
                @Fail(node, "the compiler and the type checker read different '{}' in this file (" .: len(@Empties) .: " and " .: len(@EmptyKinds) .: "); write dictionary<K, V>() or array<T>() instead")
            }
        }
        number index = find(@Empties, node.StartToken)
        return index >= 0 and @EmptyKinds[index] == "d"
    }

    << `Box<number> b = {}` / `Player p = { Name = "Ada" }`: where a def is
    << the declared type, a `{ }` literal creates it. Returns the node to
    << compile: an ObjectConstruction, or `value` itself.
    Ast.Node TargetTyped(Ast.Node value, string typeName) {
        bool empty = value.Kind == Ast.NodeKind::ArrayLiteral and len(value.Children) == 0
        bool named = value.Kind == Ast.NodeKind::DictionaryLiteral
        if (named) {
            for (Ast.Node entry in value.Children) {
                Ast.Node key = entry.Children[0]
                if (not (key.Kind == Ast.NodeKind::IdentifierExpression and key.Value == "bare")) {
                    named = false
                }
            }
        }
        if (not empty and not named) {
            return value
        }
        << `dictionary<string, bool> Seen = {}` (a field default too): an empty dictionary.
        if (empty and (typeName == "dictionary" or Text.startsWith(typeName, "dictionary<"))) {
            return Ast.Node { Kind = Ast.NodeKind::DictionaryLiteral, Name = "", StartToken = value.StartToken, EndToken = value.EndToken, Children = array<Ast.Node>() }
        }
        << `array<string> names = {}`: an array, nothing to ask.
        if (empty and Text.startsWith(typeName, "array<")) {
            value.Value = "array"
            return value
        }
        string base = typeName
        if (len(base) > 9 and base[0 .. 9] == "optional<") {
            base = base[9 .. len(base) - 1]
        }
        number open = Text.indexOf(base, "<")
        if (open > 0) {
            base = base[0 .. open]
        }
        if (@Local(base) < 0) {
            base = @Unalias(base)
        }
        Ast.Node path = Ast.Node { Kind = Ast.NodeKind::IdentifierExpression, Name = base, StartToken = value.StartToken, EndToken = value.EndToken, Children = array<Ast.Node>() }
        number dot = Text.indexOf(base, ".")
        if (dot > 0) {
            Ast.Node alias = Ast.Node { Kind = Ast.NodeKind::IdentifierExpression, Name = base[0 .. dot], StartToken = value.StartToken, EndToken = value.EndToken, Children = array<Ast.Node>() }
            string prefix = @LinkedPrefix(alias)
            if (prefix == "" or @LinkedModule(prefix).FindDef(base[dot + 1 .. len(base)]).Name == "") {
                return value
            }
            path = Ast.Node { Kind = Ast.NodeKind::MemberExpression, Name = base[dot + 1 .. len(base)], StartToken = value.StartToken, EndToken = value.EndToken, Children = array<Ast.Node>({ alias }) }
        } else if (@Local(base) >= 0 or @FindDef(base).Name == "") {
            return value
        }
        Ast.Node construction = Ast.Node { Kind = Ast.NodeKind::ObjectConstruction, Name = "", StartToken = value.StartToken, EndToken = value.EndToken, Children = array<Ast.Node>({ path }) }
        if (named) {
            for (Ast.Node entry in value.Children) {
                Ast.Node field = Ast.Node { Kind = Ast.NodeKind::FieldInitializer, Name = entry.Children[0].Name, StartToken = entry.StartToken, EndToken = entry.EndToken, Children = array<Ast.Node>({ entry.Children[1] }) }
                push(construction.Children, field)
            }
        }
        return construction
    }

    void VariableDeclaration(Ast.Node node, number mark) {
        bool global = @InMain and len(@Scopes) == 1
        string converted = @ConvertedType(node.TypeName)
        number target = @Alloc()
        if (len(node.Children) > 0) {
            node.Children[0] = @TargetTyped(node.Children[0], node.TypeName)
            @Expression(node.Children[0], target)
            if (converted != "") {
                @Convert(target, converted, @IsLiteralNumber(node.Children[0]))
            }
        } else {
            @ZeroValue(node.TypeName, target)
        }
        if (global) {
            @Emit("SETG " .: @Q(node.Name) .: " r" .: target)
            @Next = mark
        } else {
            @DeclareTyped(node.Name, target, converted)
        }
    }

    void ZeroValue(string typeName, number target) {
        if (typeName == "number" or (find(NUMERIC_TYPES, typeName) >= 0 and typeName[0] != "f")) {
            @Emit("LOADI r" .: target .: " 0")
        } else if (typeName == "float" or find(NUMERIC_TYPES, typeName) >= 0) {
            @Emit("LOADF r" .: target .: " 0.0")
        } else if (typeName == "string") {
            @Emit("LOADS r" .: target .: " \"\"")
        } else if (typeName == "bool") {
            @Emit("LOADB r" .: target .: " 0")
        } else if (typeName == "array" or (len(typeName) > 6 and typeName[0 .. 6] == "array<")) {
            @Emit("NEWARR r" .: target .: " r" .: target .: " 0")
        } else if (typeName == "dictionary" or (len(typeName) > 11 and typeName[0 .. 11] == "dictionary<")) {
            @Emit("NEWDICT r" .: target .: " r" .: target .: " 0")
        } else {
            @Emit("LOADN r" .: target)
        }
    }

    void ForIn(Ast.Node node, number mark) {
        number items = @Alloc()
        << A def with `array<T> Items()` iterates what the method returns.
        number source = @Alloc()
        number isObject = @Alloc()
        string plain = @NewLabel()
        @Expression(node.Children[1], source)
        @Emit("MOVE r" .: isObject .: " r" .: source)
        @Emit("CALLB r" .: isObject .: " __isobject r" .: isObject .: " 1")
        @Emit("JF r" .: isObject .: " " .: plain)
        @Emit("CALLM r" .: source .: " r" .: source .: " Items r" .: source .: " 0")
        @Mark(plain)
        @Emit("ITERLIST r" .: items .: " r" .: source)
        number index = @Alloc()
        number count = @Alloc()
        number condition = @Alloc()
        number one = @Alloc()
        @Emit("LOADI r" .: index .: " 0")
        @Emit("CALLB r" .: count .: " len r" .: items .: " 1")
        @Emit("LOADI r" .: one .: " 1")
        string start = @NewLabel()
        string next = @NewLabel()
        string done = @NewLabel()
        @Mark(start)
        @Emit("LT r" .: condition .: " r" .: index .: " r" .: count)
        @Emit("JF r" .: condition .: " " .: done)
        @PushScope()
        number item = @Alloc()
        @Emit("INDEX r" .: item .: " r" .: items .: " r" .: index)
        string place = @FloatPlace(node.Children[0].TypeName)
        if (place != "") {
            @DeclareTyped(node.Children[0].Name, item, @ConvertedType(node.Children[0].TypeName))
            if (@BecomesFloat(node.Children[1])) {
                @Convert(item, place, false)
            }
        } else {
            @Declare(node.Children[0].Name, item)
        }
        @LoopBody(node.Children[2], next, done)
        @PopScope()
        @Mark(next)
        @Emit("ADD r" .: index .: " r" .: index .: " r" .: one)
        @Emit("JMP " .: start)
        @Mark(done)
        @Next = mark
    }

    << A lambda becomes its own function whose first parameters are the
    << captured locals (by value; objects stay shared), then its own parameters.
    void Lambda(Ast.Node node, number target) {
        array<string> names = array<string>()
        array<number> registers = array<number>()
        array<string> types = array<string>()
        number depth = len(@Scopes) - 1
        while (depth >= 0) {
            Scope scope = @Scopes[depth]
            number i = len(scope.Names) - 1
            while (i >= 0) {
                if (find(names, scope.Names[i]) < 0) {
                    push(names, scope.Names[i])
                    push(registers, scope.Registers[i])
                    push(types, scope.Types[i])
                }
                i -= 1
            }
            depth -= 1
        }

        bool method = @InMethod
        array<string> savedBody = @Body
        array<Scope> savedScopes = @Scopes
        array<Loop> savedLoops = @Loops
        array<Pending> savedDeferred = @Deferred
        number savedInDefer = @InDefer
        number savedNext = @Next
        number savedMax = @MaxRegisters
        number savedTry = @TryDepth
        number savedLine = @LastLine
        bool savedMain = @InMain
        string savedPlace = @ReturnPlace

        @LambdaCount += 1
        string name = @Q("lambda" .: @LambdaCount)
        @BeginFunction(method, false)
        number parameters = 0
        if (method) {
            @Alloc()
            parameters = 1
        }
        number k = 0
        while (k < len(names)) {
            @DeclareTyped(names[k], @Alloc(), types[k])
            parameters += 1
            k += 1
        }
        @ReturnPlace = @FloatPlace(node.TypeName)
        for (Ast.Node child in node.Children) {
            if (child.Kind == Ast.NodeKind::Parameter) {
                @Parameter(child, true)
                parameters += 1
            }
        }
        @TrackLine(node)
        Ast.Node body = node.Children[len(node.Children) - 1]
        @Statements(body.Children)
        @EndFunction(name, parameters)

        @Body = savedBody
        @Scopes = savedScopes
        @Loops = savedLoops
        @Deferred = savedDeferred
        @InDefer = savedInDefer
        @Next = savedNext
        @MaxRegisters = savedMax
        @TryDepth = savedTry
        @LastLine = savedLine
        @InMain = savedMain
        @ReturnPlace = savedPlace
        @InMethod = method

        number base = @Next
        number count = len(names)
        number offset = 0
        if (method) {
            count += 1
            offset = 1
        }
        k = 0
        while (k < count) {
            @Alloc()
            k += 1
        }
        if (method) {
            @Emit("MOVE r" .: base .: " r0")
        }
        k = 0
        while (k < len(names)) {
            @Emit("MOVE r" .: (base + offset + k) .: " r" .: registers[k])
            k += 1
        }
        @Emit("CLOSURE r" .: target .: " " .: name .: " r" .: base .: " " .: count)
    }

    << `comptime { }`: compiled as a function without access to the variables
    << around it; RunComptimes runs it once the whole program is compiled.
    void Comptime(Ast.Node node, number target) {
        array<string> savedBody = @Body
        array<Scope> savedScopes = @Scopes
        array<Loop> savedLoops = @Loops
        array<Pending> savedDeferred = @Deferred
        number savedInDefer = @InDefer
        number savedNext = @Next
        number savedMax = @MaxRegisters
        number savedTry = @TryDepth
        number savedLine = @LastLine
        bool savedMain = @InMain
        string savedPlace = @ReturnPlace
        bool savedMethod = @InMethod

        string name = @Q("comptime" .: len(@Modules.Comptimes))
        number line = 0
        if (node.StartToken < len(@Tokens)) {
            line = @Tokens[node.StartToken].Line
        }
        push(@Modules.Comptimes, name)
        push(@Modules.ComptimePlaces, @SourcePath .: " line " .: line)
        @BeginFunction(false, false)
        @TrackLine(node)
        @Statements(node.Children[0].Children)
        @EndFunction(name, 0)

        @Body = savedBody
        @Scopes = savedScopes
        @Loops = savedLoops
        @Deferred = savedDeferred
        @InDefer = savedInDefer
        @Next = savedNext
        @MaxRegisters = savedMax
        @TryDepth = savedTry
        @LastLine = savedLine
        @InMain = savedMain
        @ReturnPlace = savedPlace
        @InMethod = savedMethod
        @Emit("CALL r" .: target .: " " .: name .: " r" .: target .: " 0")
    }

    << The first arm with a pattern equal to the value runs; `_` always matches.
    void Match(Ast.Node node, number mark) {
        number subject = @Alloc()
        @Expression(node.Children[0], subject)
        string done = @NewLabel()
        number index = 1
        while (index < len(node.Children)) {
            Ast.Node arm = node.Children[index]
            string body = @NewLabel()
            string next = @NewLabel()
            number armMark = @Next
            @PushScope()
            number p = 0
            while (p < len(arm.Children) - 1) {
                Ast.Node pattern = arm.Children[p]
                if (pattern.Kind == Ast.NodeKind::IdentifierExpression and pattern.Value == "wildcard") {
                    @Emit("JMP " .: body)
                } else if (pattern.Kind == Ast.NodeKind::CallExpression and pattern.Children[0].Kind == Ast.NodeKind::ScopeExpression) {
                    << `Shape::Circle(r)`: the same variant, then r gets the field.
                    @Emit("JF r" .: @VariantCheck(pattern.Children[0], subject) .: " " .: next)
                    number field = 0
                    while (field < len(pattern.Children) - 1) {
                        Ast.Node name = pattern.Children[field + 1]
                        if (name.Kind == Ast.NodeKind::IdentifierExpression and name.Name != "_") {
                            number slot = @Alloc()
                            number at = @Alloc()
                            @Emit("MOVE r" .: slot .: " r" .: subject)
                            @Emit("LOADI r" .: at .: " " .: field)
                            @Emit("CALLB r" .: slot .: " __field r" .: slot .: " 2")
                            @Declare(name.Name, slot)
                        }
                        field += 1
                    }
                    @Emit("JMP " .: body)
                } else if (pattern.Kind == Ast.NodeKind::ScopeExpression) {
                    << `Shape::Circle`: any Circle, whatever its fields.
                    number patternMark = @Next
                    @Emit("JT r" .: @VariantCheck(pattern, subject) .: " " .: body)
                    @Next = patternMark
                } else {
                    number patternMark = @Next
                    number value = @Operand(pattern)
                    number test = @Alloc()
                    @Emit("EQ r" .: test .: " r" .: subject .: " r" .: value)
                    @Emit("JT r" .: test .: " " .: body)
                    @Next = patternMark
                }
                p += 1
            }
            @Emit("JMP " .: next)
            @Mark(body)
            @Statement(arm.Children[len(arm.Children) - 1])
            @PopScope()
            @Next = armMark
            @Emit("JMP " .: done)
            @Mark(next)
            index += 1
        }
        @Mark(done)
        @Next = mark
    }

    << Register holding whether `subject` is the variant `scope` names
    << (same enum and variant; the fields do not matter).
    number VariantCheck(Ast.Node scope, number subject) {
        number test = @Alloc()
        number plain = @Alloc()
        @Emit("MOVE r" .: test .: " r" .: subject)
        @Expression(scope, plain)
        @Emit("CALLB r" .: test .: " __samevariant r" .: test .: " 2")
        return test
    }

    << TRY puts the message in `error` and the reported object (or null) in
    << the next register. Clauses are tried in order; a typed one checks the
    << object's def (bases count). When none matches, the error is raised again.
    void Try(Ast.Node node, number mark) {
        number error = @Alloc()
        number thrown = @Alloc()
        string handler = @NewLabel()
        string done = @NewLabel()
        @Emit("TRY r" .: error .: " " .: handler)
        @TryDepth += 1
        @Statement(node.Children[0])
        @TryDepth -= 1
        @Emit("ENDTRY")
        @Emit("JMP " .: done)
        @Mark(handler)
        number index = 1
        while (index < len(node.Children)) {
            Ast.Node clause = node.Children[index]
            string next = @NewLabel()
            number clauseMark = @Next
            @PushScope()
            if (clause.TypeName == "any") {
                << Everything, as it was reported: the object, or the text.
                number value = @Alloc()
                string found = @NewLabel()
                @Emit("MOVE r" .: value .: " r" .: thrown)
                @Emit("JT r" .: value .: " " .: found)
                @Emit("MOVE r" .: value .: " r" .: error)
                @Mark(found)
                if (clause.Name != "") {
                    @Declare(clause.Name, value)
                }
            } else if (clause.TypeName != "") {
                number check = @Alloc()
                number defName = @Alloc()
                @Emit("MOVE r" .: check .: " r" .: thrown)
                @Emit("LOADS r" .: defName .: " \"" .: @DefName(@Unalias(clause.TypeName)) .: "\"")
                @Emit("CALLB r" .: check .: " __isa r" .: check .: " 2")
                @Emit("JF r" .: check .: " " .: next)
                if (clause.Name != "") {
                    @Declare(clause.Name, thrown)
                }
            } else if (clause.Name != "") {
                @Declare(clause.Name, error)
            }
            @Statement(clause.Children[0])
            @PopScope()
            @Next = clauseMark
            @Emit("JMP " .: done)
            @Mark(next)
            index += 1
        }
        << No clause took it: raise the same error (object or message) again.
        @Reraise(error, thrown)
        @Mark(done)
        @Next = mark
    }

    << ------------------------------------------------------------ expressions

    << Register that holds the value: a local's own register, or a new temporary.
    number Operand(Ast.Node node) {
        if (node.Kind == Ast.NodeKind::IdentifierExpression) {
            number local = @Local(node.Name)
            if (local >= 0) {
                return local
            }
        }
        if (node.Kind == Ast.NodeKind::ThisExpression and @InMethod) {
            return 0
        }
        number target = @Alloc()
        @Expression(node, target)
        return target
    }

    << Does this expression always give a bool (so `and`/`or` need no conversion)?
    bool IsBoolExpression(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::BinaryExpression => {
                match (node.Name) {
                    "==", "!=", "<", "<=", ">", ">=", "and", "or" => return true
                    _ => return false
                }
            }
            Ast.NodeKind::UnaryExpression => return node.Name == "not" or node.Name == "!"
            Ast.NodeKind::LiteralExpression => return node.Value == "true" or node.Value == "false"
            _ => return false
        }
        return false
    }

    string BinaryOpcode(string op) {
        match (op) {
            "+" => return "ADD"
            "-" => return "SUB"
            "*" => return "MUL"
            "/" => return "DIV"
            "%" => return "MOD"
            ".:" => return "CAT"
            "==" => return "EQ"
            "!=" => return "NE"
            "<" => return "LT"
            "<=" => return "LE"
            ">" => return "GT"
            ">=" => return "GE"
            "&" => return "BAND"
            "|" => return "BOR"
            "^" => return "BXOR"
            "shl" => return "SHL"
            "shr" => return "SHR"
            ".." => return "RANGE"
        }
        return ""
    }

    void Expression(Ast.Node node, number target) {
        Ast.NodeKind kind = node.Kind
        string r = "r" .: target

        match (kind) {
            Ast.NodeKind::LiteralExpression => {
                @Literal(node, target)
            }
            Ast.NodeKind::IdentifierExpression => {
                number local = @Local(node.Name)
                if (local >= 0) {
                    if (local != target) {
                        @Emit("MOVE " .: r .: " r" .: local)
                    }
                } else if (find(@Globals, node.Name) >= 0) {
                    @Emit("GETG " .: r .: " " .: @Q(node.Name))
                } else if (find(@Functions, node.Name) >= 0) {
                    << A function used as a value: a closure that captured nothing.
                    @Emit("CLOSURE " .: r .: " " .: @Q(node.Name) .: " " .: r .: " 0")
                } else if (find(BUILTINS, node.Name) >= 0) {
                    @Fail(node, "built-in functions are not values: wrap it, func (any x) -> void { " .: node.Name .: "(x) }")
                } else if (@LinkedPrefix(node) != "" and find(@LinkedModule(@LinkedPrefix(node)).Globals, "__return") >= 0) {
                    << A linked module used as a value: what it returned.
                    @Emit("GETG " .: r .: " " .: @LinkedPrefix(node) .: "$__return")
                } else {
                    @Fail(node, "'" .: node.Name .: "' is not defined")
                }
            }
            Ast.NodeKind::ThisExpression => {
                if (not @InMethod) {
                    @Fail(node, "'@this' outside of a method")
                }
                @Emit("MOVE " .: r .: " r0")
            }
            Ast.NodeKind::MemberExpression => {
                if (node.Name == "[]") {
                    number container = @Operand(node.Children[0])
                    number key = @Operand(node.Children[1])
                    @Emit("INDEX " .: r .: " r" .: container .: " r" .: key)
                } else if (@LinkedPrefix(node.Children[0]) != "" and @FromReturnedTable(@LinkedPrefix(node.Children[0]), node.Name)) {
                    @ReturnedMember(@LinkedPrefix(node.Children[0]), node.Name, target)
                } else if (@LinkedPrefix(node.Children[0]) != "") {
                    << Alias.NAME: a global of a linked module.
                    @Emit("GETG " .: r .: " " .: @LinkedPrefix(node.Children[0]) .: "$" .: node.Name)
                } else if (@NativeModule(node.Children[0]) != "") {
                    << Math.pi: a constant of a standard module.
                    @Emit("CALLB " .: r .: " " .: @NativeModule(node.Children[0]) .: "." .: node.Name .: " " .: r .: " 0")
                } else {
                    @Emit("GETF " .: r .: " r" .: @Operand(node.Children[0]) .: " " .: node.Name)
                }
            }
            Ast.NodeKind::ScopeExpression => {
                Ast.Node owner = node.Children[0]
                string enumName = ""
                if (owner.Kind == Ast.NodeKind::IdentifierExpression and find(@Enums, owner.Name) >= 0) {
                    enumName = @Q(owner.Name)
                } else if (owner.Kind == Ast.NodeKind::MemberExpression and @LinkedPrefix(owner.Children[0]) != "") {
                    enumName = @LinkedPrefix(owner.Children[0]) .: "$" .: owner.Name
                } else {
                    @Fail(node, "'::' needs an enum class")
                }
                @Emit("ENUM " .: r .: " " .: enumName .: " " .: node.Name)
            }
            Ast.NodeKind::CallExpression => {
                @Call(node, target)
            }
            Ast.NodeKind::UnaryExpression => {
                if (node.TypeName == "postfix") {
                    @Update(node.Children[0], node.Name[0 .. 1], target, true)
                } else if (node.Name == "-") {
                    @Emit("NEG " .: r .: " r" .: @Operand(node.Children[0]))
                } else if (node.Name == "not" or node.Name == "!") {
                    @Emit("NOT " .: r .: " r" .: @Operand(node.Children[0]))
                } else if (node.Name == "~") {
                    @Emit("BNOT " .: r .: " r" .: @Operand(node.Children[0]))
                } else {
                    @Expression(node.Children[0], target)
                }
            }
            Ast.NodeKind::BinaryExpression => {
                if (node.Name == "and" or node.Name == "or") {
                    << The result is always a bool, also when an operand is an
                    << optional (`ctx and ctx.Ready`): such operands are turned
                    << into true/false. Operands that are bools already cost nothing.
                    bool leftBool = @IsBoolExpression(node.Children[0])
                    bool rightBool = @IsBoolExpression(node.Children[1])
                    string done = @NewLabel()
                    string shortcut = done
                    if (not leftBool) {
                        shortcut = @NewLabel()
                    }
                    @Expression(node.Children[0], target)
                    if (node.Name == "and") {
                        @Emit("JF " .: r .: " " .: shortcut)
                    } else {
                        @Emit("JT " .: r .: " " .: shortcut)
                    }
                    @Expression(node.Children[1], target)
                    if (not rightBool) {
                        @Emit("NOT " .: r .: " " .: r)
                        @Emit("NOT " .: r .: " " .: r)
                    }
                    if (not leftBool) {
                        @Emit("JMP " .: done)
                        @Mark(shortcut)
                        if (node.Name == "and") {
                            @Emit("LOADB " .: r .: " 0")
                        } else {
                            @Emit("LOADB " .: r .: " 1")
                        }
                    }
                    @Mark(done)
                } else {
                    string opcode = @BinaryOpcode(node.Name)
                    if (opcode == "") {
                        @Fail(node, "unsupported operator '" .: node.Name .: "'")
                    }
                    number left = @Operand(node.Children[0])
                    number right = @Operand(node.Children[1])
                    @Emit(opcode .: " " .: r .: " r" .: left .: " r" .: right)
                }
            }
            Ast.NodeKind::Assignment => {
                if (node.Name == "=") {
                    number value = @Alloc()
                    if (node.Children[0].Kind == Ast.NodeKind::MemberExpression and node.Children[0].Name == "[]") {
                        @Placed(node.Children[1], value)
                    } else {
                        @Expression(node.Children[1], value)
                    }
                    @Store(node.Children[0], value)
                    @Emit("MOVE " .: r .: " r" .: value)
                } else {
                    @Compound(node.Children[0], node.Name[0 .. len(node.Name) - 1], node.Children[1], target)
                }
            }
            Ast.NodeKind::ConditionalExpression => {
                string otherwise = @NewLabel()
                string done = @NewLabel()
                @Emit("JF r" .: @Operand(node.Children[0]) .: " " .: otherwise)
                @Expression(node.Children[1], target)
                @Emit("JMP " .: done)
                @Mark(otherwise)
                @Expression(node.Children[2], target)
                @Mark(done)
            }
            Ast.NodeKind::ArrayLiteral => {
                number base = @Next
                if (@IsEmptyLiteral(node) and node.Value != "array" and @IsEmptyDictionary(node)) {
                    @Emit("NEWDICT " .: r .: " r" .: base .: " 0")
                    return
                }
                for (Ast.Node item in node.Children) {
                    @Alloc()
                }
                number index = 0
                while (index < len(node.Children)) {
                    @Placed(node.Children[index], base + index)
                    index += 1
                }
                @Emit("NEWARR " .: r .: " r" .: base .: " " .: len(node.Children))
            }
            Ast.NodeKind::DictionaryLiteral => {
                number base = @Next
                for (Ast.Node entry in node.Children) {
                    @Alloc()
                    @Alloc()
                }
                number index = 0
                while (index < len(node.Children)) {
                    Ast.Node key = node.Children[index].Children[0]
                    if (key.Kind == Ast.NodeKind::IdentifierExpression and key.Value == "bare") {
                        @Emit("LOADS r" .: (base + 2 * index) .: " \"" .: key.Name .: "\"")
                    } else {
                        @Expression(key, base + 2 * index)
                    }
                    @Placed(node.Children[index].Children[1], base + 2 * index + 1)
                    index += 1
                }
                @Emit("NEWDICT " .: r .: " r" .: base .: " " .: len(node.Children))
            }
            Ast.NodeKind::TypedCollectionExpression => {
                @Expression(node.Children[0], target)
            }
            Ast.NodeKind::TypedExpression => {
                @Expression(node.Children[0], target)
                string typeName = node.TypeName
                number dot = Text.indexOf(typeName, ".")
                if (dot > 0) {
                    number alias = find(@LinkAliases, typeName[0 .. dot])
                    if (alias >= 0) {
                        typeName = @LinkPrefixes[alias] .: "$" .: typeName[dot + 1 .. len(typeName)]
                    }
                } else if (@FindDef(typeName).Name != "" or find(@Enums, typeName) >= 0) {
                    typeName = @Q(typeName)
                }
                @Convert(target, typeName, @IsLiteralNumber(node.Children[0]))
            }
            Ast.NodeKind::IsExpression => {
                << `__is value "string|Units$Hero"` (`__isnt` for :isnt).
                number mark = @Next
                number value = @Alloc()
                number types = @Alloc()
                @Expression(node.Children[0], value)
                array<string> parts = {}
                for (string written in Text.split(node.TypeName, "|")) {
                    push(parts, @RuntimeType(Text.trim(written)))
                }
                @Emit("LOADS r" .: types .: " \"" .: Text.join(parts, "|") .: "\"")
                @Emit("CALLB r" .: target .: " __" .: node.Name .: " r" .: value .: " 2")
                @Next = mark
            }
            Ast.NodeKind::ObjectConstruction => {
                @Construct(node, target)
            }
            Ast.NodeKind::LambdaExpression => {
                @Lambda(node, target)
            }
            Ast.NodeKind::ComptimeExpression => {
                @Comptime(node, target)
            }
            _ => {
                @Fail(node, "unsupported expression " .: kind)
            }
        }
    }

    void Literal(Ast.Node node, number target) {
        string r = "r" .: target
        string text = node.Value
        if (node.Name == "template") {
            @Fail(node, "template strings are not supported by the code generator yet")
        }
        if (text == "true") {
            @Emit("LOADB " .: r .: " 1")
        } else if (text == "false") {
            @Emit("LOADB " .: r .: " 0")
        } else if (text == "null") {
            @Emit("LOADN " .: r)
        } else if (text[0] == "\"" or text[0] == "'") {
            @Emit("LOADS " .: r .: " " .: text)
        } else if (
            len(text) > 1
            and (text[0 .. 2] == "0x" or text[0 .. 2] == "0X" or text[0 .. 2] == "0b" or text[0 .. 2] == "0B")
        ) {
            @Emit("LOADI " .: r .: " " .: text)
        } else if (find(text, ".") >= 0 or find(text, "e") >= 0 or find(text, "E") >= 0) {
            @Emit("LOADF " .: r .: " " .: text)
        } else {
            @Emit("LOADI " .: r .: " " .: text)
        }
    }

    void Call(Ast.Node node, number target) {
        Ast.Node callee = node.Children[0]
        number count = len(node.Children) - 1
        string head = ""
        bool places = callee.Kind == Ast.NodeKind::IdentifierExpression and (callee.Name == "push" or callee.Name == "insert")

        if (callee.Kind == Ast.NodeKind::ScopeExpression) {
            << `Shape::Circle(2.0)`: the variant, then its fields.
            number first = @Next
            number index = 0
            while (index <= count) {
                @Alloc()
                index += 1
            }
            @Expression(callee, first)
            index = 0
            while (index < count) {
                @Placed(node.Children[index + 1], first + 1 + index)
                index += 1
            }
            @Emit("CALLB r" .: target .: " __enumfields r" .: first .: " " .: (count + 1))
            return
        }

        if (callee.Kind == Ast.NodeKind::IdentifierExpression) {
            if (@Local(callee.Name) >= 0) {
                << A local holding a lambda.
                head = "CALLV r" .: target .: " r" .: @Local(callee.Name)
            } else if (find(@Functions, callee.Name) >= 0) {
                head = "CALL r" .: target .: " " .: @Q(callee.Name)
            } else if (find(BUILTINS, callee.Name) >= 0 and @Local(callee.Name) < 0) {
                head = "CALLB r" .: target .: " " .: callee.Name
            } else if (find(@Globals, callee.Name) >= 0) {
                number function = @Alloc()
                @Emit("GETG r" .: function .: " " .: @Q(callee.Name))
                head = "CALLV r" .: target .: " r" .: function
            } else if (@LinkedPrefix(callee) != "" and find(@LinkedModule(@LinkedPrefix(callee)).Globals, "__return") >= 0) {
                << `Make()` where the linked file ends with `return func ...`.
                number function = @Alloc()
                @Emit("GETG r" .: function .: " " .: @LinkedPrefix(callee) .: "$__return")
                head = "CALLV r" .: target .: " r" .: function
            } else if (@FindDef(callee.Name).Name != "") {
                @Fail(node, "use '" .: callee.Name .: " { Field = value }' to create a " .: callee.Name)
            } else {
                @Fail(node, "'" .: callee.Name .: "' is not a function")
            }
        } else if (callee.Kind == Ast.NodeKind::MemberExpression and @LinkedPrefix(callee.Children[0]) != "") {
            string prefix = @LinkedPrefix(callee.Children[0])
            if (find(@LinkedModule(prefix).Functions, callee.Name) >= 0) {
                head = "CALL r" .: target .: " " .: prefix .: "$" .: callee.Name
            } else {
                << A function value: a global lambda or a member of the returned table.
                number function = @Alloc()
                if (@FromReturnedTable(prefix, callee.Name)) {
                    @ReturnedMember(prefix, callee.Name, function)
                } else {
                    @Emit("GETG r" .: function .: " " .: prefix .: "$" .: callee.Name)
                }
                head = "CALLV r" .: target .: " r" .: function
            }
        } else if (callee.Kind == Ast.NodeKind::MemberExpression and @NativeModule(callee.Children[0]) != "") {
            head = "CALLB r" .: target .: " " .: @NativeModule(callee.Children[0]) .: "." .: callee.Name
        } else if (callee.Kind == Ast.NodeKind::MemberExpression and callee.Name != "[]") {
            number receiver = @Operand(callee.Children[0])
            head = "CALLM r" .: target .: " r" .: receiver .: " " .: callee.Name
        } else {
            << Any other value that holds a function: `tasks["a"]()`, `Make()()`.
            number function = @Alloc()
            @Expression(callee, function)
            head = "CALLV r" .: target .: " r" .: function
        }

        number base = @Next
        number index = 0
        while (index < count) {
            @Alloc()
            index += 1
        }
        index = 0
        while (index < count) {
            if (places) {
                @Placed(node.Children[index + 1], base + index)
            } else {
                @Expression(node.Children[index + 1], base + index)
            }
            index += 1
        }
        @Emit(head .: " r" .: base .: " " .: count)
    }

    void Construct(Ast.Node node, number target) {
        Ast.Node typePath = node.Children[0]
        << `Hero { }` where `def Hero = Units.Player`.
        if (typePath.Kind == Ast.NodeKind::IdentifierExpression and @FindDef(typePath.Name).Name == "") {
            string real = @Unalias(typePath.Name)
            if (real != typePath.Name) {
                typePath = @TypePath(real, typePath)
                node.Children[0] = typePath
            }
        }
        Ast.Node definition = Ast.Node { Name = "" }
        string typeName = ""
        if (typePath.Kind == Ast.NodeKind::IdentifierExpression) {
            definition = @FindDef(typePath.Name)
            typeName = @Q(typePath.Name)
        } else if (typePath.Kind == Ast.NodeKind::MemberExpression and @LinkedPrefix(typePath.Children[0]) != "") {
            string prefix = @LinkedPrefix(typePath.Children[0])
            definition = @LinkedModule(prefix).FindDef(typePath.Name)
            typeName = prefix .: "$" .: typePath.Name
        }
        if (definition.Name == "") {
            @Fail(node, "'" .: typePath.Name .: "' is not a def")
        }
        if (definition.IsAbstract) {
            @Fail(node, definition.Name .: " is abstract: create a def that inherits from it")
        }

        << Build into a fresh register: field values may read the target.
        number object = @Alloc()
        number ignored = @Alloc()
        @Emit("NEW r" .: object .: " " .: typeName)
        @Emit("CALLM r" .: ignored .: " r" .: object .: " __defaults r" .: ignored .: " 0")
        number index = 1
        while (index < len(node.Children)) {
            Ast.Node field = node.Children[index]
            bool known = false
            Generator owner = @this
            if (typePath.Kind == Ast.NodeKind::MemberExpression) {
                owner = @LinkedModule(@LinkedPrefix(typePath.Children[0]))
            }
            string fieldType = ""
            for (Ast.Node member in owner.AllFields(definition)) {
                if (member.Name == field.Name) {
                    known = true
                    fieldType = member.TypeName
                }
            }
            if (not known) {
                @Fail(field, "def " .: definition.Name .: " has no field '" .: field.Name .: "'")
            }
            << Field types of a linked def are written in that module: only
            << this module's defs get `Field = {}` target typing.
            if (typePath.Kind == Ast.NodeKind::IdentifierExpression) {
                field.Children[0] = @TargetTyped(field.Children[0], fieldType)
            }
            @Emit("SETF r" .: object .: " " .: field.Name .: " r" .: @Operand(field.Children[0]))
            index += 1
        }
        @Emit("MOVE r" .: target .: " r" .: object)
    }

    << ------------------------------------------------------------ assignment

    void Store(Ast.Node place, number value) {
        if (place.Kind == Ast.NodeKind::IdentifierExpression) {
            string declared = @NumericType(place.Name)
            if (declared != "") {
                @Convert(value, declared, false)
            }
            number local = @Local(place.Name)
            if (local >= 0) {
                @Emit("MOVE r" .: local .: " r" .: value)
            } else if (find(@Globals, place.Name) >= 0) {
                @Emit("SETG " .: @Q(place.Name) .: " r" .: value)
            } else {
                @Fail(place, "'" .: place.Name .: "' is not defined")
            }
        } else if (place.Kind == Ast.NodeKind::MemberExpression and place.Name == "[]") {
            number container = @Operand(place.Children[0])
            number key = @Operand(place.Children[1])
            @Emit("SETINDEX r" .: container .: " r" .: key .: " r" .: value)
        } else if (place.Kind == Ast.NodeKind::MemberExpression) {
            @Emit("SETF r" .: @Operand(place.Children[0]) .: " " .: place.Name .: " r" .: value)
        } else {
            @Fail(place, "left side of '=' is not assignable")
        }
    }

    << `place op= value`: the container and key are evaluated once.
    void Compound(Ast.Node place, string op, Ast.Node value, number target) {
        string opcode = @BinaryOpcode(op)
        number current = @Alloc()
        if (place.Kind == Ast.NodeKind::IdentifierExpression) {
            @Expression(place, current)
            @Emit(opcode .: " r" .: current .: " r" .: current .: " r" .: @Operand(value))
            @Store(place, current)
        } else if (place.Kind == Ast.NodeKind::MemberExpression and place.Name == "[]") {
            number container = @Operand(place.Children[0])
            number key = @Operand(place.Children[1])
            @Emit("INDEX r" .: current .: " r" .: container .: " r" .: key)
            @Emit(opcode .: " r" .: current .: " r" .: current .: " r" .: @Operand(value))
            @Emit("SETINDEX r" .: container .: " r" .: key .: " r" .: current)
        } else if (place.Kind == Ast.NodeKind::MemberExpression) {
            number owner = @Operand(place.Children[0])
            @Emit("GETF r" .: current .: " r" .: owner .: " " .: place.Name)
            @Emit(opcode .: " r" .: current .: " r" .: current .: " r" .: @Operand(value))
            @Emit("SETF r" .: owner .: " " .: place.Name .: " r" .: current)
        } else {
            @Fail(place, "left side of '" .: op .: "=' is not assignable")
        }
        if (current != target) {
            @Emit("MOVE r" .: target .: " r" .: current)
        }
    }

    << `place++` / `place--`: the result is the old value.
    void Update(Ast.Node place, string sign, number target, bool postfix) {
        number one = @Alloc()
        @Emit("LOADI r" .: one .: " 1")
        number old = @Alloc()
        number fresh = @Alloc()
        string opcode = "ADD"
        if (sign == "-") {
            opcode = "SUB"
        }
        if (place.Kind == Ast.NodeKind::IdentifierExpression) {
            @Expression(place, old)
            @Emit(opcode .: " r" .: fresh .: " r" .: old .: " r" .: one)
            @Store(place, fresh)
        } else if (place.Kind == Ast.NodeKind::MemberExpression and place.Name == "[]") {
            number container = @Operand(place.Children[0])
            number key = @Operand(place.Children[1])
            @Emit("INDEX r" .: old .: " r" .: container .: " r" .: key)
            @Emit(opcode .: " r" .: fresh .: " r" .: old .: " r" .: one)
            @Emit("SETINDEX r" .: container .: " r" .: key .: " r" .: fresh)
        } else if (place.Kind == Ast.NodeKind::MemberExpression) {
            number owner = @Operand(place.Children[0])
            @Emit("GETF r" .: old .: " r" .: owner .: " " .: place.Name)
            @Emit(opcode .: " r" .: fresh .: " r" .: old .: " r" .: one)
            @Emit("SETF r" .: owner .: " " .: place.Name .: " r" .: fresh)
        } else {
            @Fail(place, "'" .: sign .: sign .: "' needs a variable, field or element")
        }
        @Emit("MOVE r" .: target .: " r" .: old)
    }
}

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

<<{
    !name = "Generate"
    !desc = "Compiles one parsed module to CL++ bytecode text for clpp-vm."
    !params = "module: the parsed module, tokens: its tokens (for line numbers), sourcePath: shown in runtime errors"
    !return = "the .clpb text"
}>>
export string Generate(Ast.Module module, array<TokenModule.Token> tokens, string sourcePath) {
    Generator generator = Generator {
        Prefix = "",
        Modules = Registry {
            Paths = array<string>(),
            Prefixes = array<string>(),
            Modules = array<Generator>(),
            Inits = array<string>(),
            Comptimes = array<string>(),
            ComptimePlaces = array<string>()
        },
        LinkAliases = array<string>(),
        LinkPrefixes = array<string>(),
        SourcePath = sourcePath,
        Tokens = tokens,
        Lines = array<string>(),
        Body = array<string>(),
        Functions = array<string>(),
        Defs = array<Ast.Node>(),
        Enums = array<string>(),
        Globals = array<string>(),
        GlobalTypes = array<string>(),
        NativeAliases = array<string>(),
        NativeModules = array<string>(),
        AliasNames = array<string>(),
        AliasTargets = array<string>(),
        Scopes = array<Scope>(),
        Loops = array<Loop>(),
        Deferred = array<Pending>(),
        Empties = array<number>(),
        EmptyKinds = ""
    }
    return generator.Generate(module)
}
