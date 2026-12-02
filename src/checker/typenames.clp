<<[ Checker rule ported from the Rust checker (`check_type` in
    bootstrap/runtime/analysis.rs): every type written in a declaration
    must exist.

    - unknown type 'Wizzard'
    - 'Run' is not a type            (a function or variable used as a type)
    - unknown module 'Nowhere' in type 'Nowhere.Thing'

    Checked where the Rust checker checks: variable declarations, fields,
    and the return and parameter types of functions and methods. Type
    parameters (`def Box<T>`, `template<typename T>`) count as types inside
    their def or function.
]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule
link "./linked.clp" as Linked
link @clpp.text as Text

const array<string> BUILT_IN = array<string>(
    "number", "float", "string", "bool", "void", "auto", "array", "dictionary", "optional", "func", "any", "null",
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f16", "f32", "f64"
)

def TypeNameChecker {
    array<TokenModule.Token> Tokens
    array<string> Errors
    << Names that are types: defs, enums and `def X = ...` of this file.
    array<string> Types
    << Other names of this file: functions, variables, links.
    array<string> Values
    array<string> Links
    << Type parameters in scope.
    array<string> Generics
    << Files this one links that could be read.
    array<Linked.LinkedModule> Loaded

    void Error(number line, string message) {
        string entry = line .: ": " .: message
        if (find(@Errors, entry) < 0) {
            push(@Errors, entry)
        }
    }

    << Every name written in a type: `dictionary<string, Hero>` gives
    << dictionary, string and Hero.
    array<string> Names(string written) {
        array<string> names = {}
        string current = ""
        number i = 0
        while (i < len(written)) {
            string c = written[i .. i + 1]
            if (c == "<" or c == ">" or c == "," or c == " " or c == "?" or c == "[" or c == "]" or c == "(" or c == ")") {
                if (current != "") {
                    push(names, current)
                }
                current = ""
            } else {
                current = current .: c
            }
            i += 1
        }
        if (current != "") {
            push(names, current)
        }
        return names
    }

    void Check(string written, number line) {
        for (string name in @Names(written)) {
            number dot = Text.indexOf(name, ".")
            if (dot >= 0) {
                string alias = name[0 .. dot]
                if (find(@Links, alias) < 0) {
                    @Error(line, "unknown module '" .: alias .: "' in type '" .: name .: "'")
                } else {
                    @Member(alias, name[dot + 1 .. len(name)], line)
                }
            } else if (find(BUILT_IN, name) < 0 and find(@Generics, name) < 0 and find(@Types, name) < 0) {
                if (find(@Values, name) >= 0) {
                    @Error(line, "'" .: name .: "' is not a type")
                } else {
                    @Error(line, "unknown type '" .: name .: "'")
                }
            }
        }
    }

    << `Units.Hero`: Hero must be declared and exported by the linked file.
    void Member(string alias, string member, number line) {
        for (Linked.LinkedModule other in @Loaded) {
            if (other.Alias == alias) {
                for (Ast.Node declaration in other.Module.Declarations) {
                    if (declaration.Name == member and declaration.Kind != Ast.NodeKind::LinkDeclaration) {
                        if (not declaration.IsExported) {
                            @Error(line, "'" .: member .: "' is not exported by " .: alias)
                        }
                        return
                    }
                }
                @Error(line, "module " .: alias .: " has no type '" .: member .: "'")
                return
            }
        }
    }

    number LineOf(Ast.Node node) {
        return @Tokens[node.StartToken].Line
    }

    << Local variable declarations anywhere inside a function body.
    void Walk(Ast.Node node) {
        if (node.Kind == Ast.NodeKind::VariableDeclaration and not node.IsAuto and node.TypeName != "auto" and node.TypeName != "") {
            @Check(node.TypeName, @LineOf(node))
        }
        if (node.Kind == Ast.NodeKind::LambdaExpression) {
            << Lambda parameters are not checked by the Rust checker either.
            @Walk(node.Children[len(node.Children) - 1])
            return
        }
        for (Ast.Node child in node.Children) {
            @Walk(child)
        }
    }

    void Function(Ast.Node function) {
        array<string> saved = @Generics
        array<string> inner = {}
        for (string g in saved) {
            push(inner, g)
        }
        for (string g in Text.split(function.Value, ",")) {
            if (Text.trim(g) != "") {
                push(inner, Text.trim(g))
            }
        }
        @Generics = inner
        number line = @LineOf(function)
        @Check(function.TypeName, line)
        for (Ast.Node child in function.Children) {
            if (child.Kind == Ast.NodeKind::Parameter) {
                @Check(child.TypeName, line)
            } else {
                @Walk(child)
            }
        }
        @Generics = saved
    }
}

<< The name a link gets (as in names.clp).
string LinkAlias(Ast.Node declaration) {
    if (declaration.Name != "") {
        return declaration.Name
    }
    string target = Text.replace(declaration.Value, "\"", "")
    if (Text.startsWith(target, "@clpp.")) {
        string short = target[6 .. len(target)]
        return Text.upper(short[0 .. 1]) .: short[1 .. len(short)]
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

<< Errors as "<line>: <message>".
export array<string> Check(Ast.Module module, array<TokenModule.Token> tokens, array<Linked.LinkedModule> linked) {
    TypeNameChecker checker = TypeNameChecker { Tokens = tokens, Errors = {}, Types = {}, Values = {}, Links = {}, Generics = {}, Loaded = linked }
    for (Ast.Node declaration in module.Declarations) {
        match (declaration.Kind) {
            Ast.NodeKind::DefDeclaration, Ast.NodeKind::EnumDeclaration, Ast.NodeKind::TypeDeclaration => push(checker.Types, declaration.Name)
            Ast.NodeKind::LinkDeclaration => {
                push(checker.Links, LinkAlias(declaration))
                push(checker.Values, LinkAlias(declaration))
            }
            _ => push(checker.Values, declaration.Name)
        }
    }
    for (Ast.Node declaration in module.Declarations) {
        match (declaration.Kind) {
            Ast.NodeKind::FunctionDeclaration => checker.Function(declaration)
            Ast.NodeKind::DefDeclaration => {
                << `def Box<T>`: T is a type inside the def.
                for (string g in Text.split(declaration.TypeName, ",")) {
                    if (Text.trim(g) != "") {
                        push(checker.Generics, Text.trim(g))
                    }
                }
                for (Ast.Node member in declaration.Children) {
                    if (member.Kind == Ast.NodeKind::FieldDeclaration) {
                        checker.Check(member.TypeName, checker.LineOf(member))
                    } else if (member.Kind == Ast.NodeKind::FunctionDeclaration) {
                        checker.Function(member)
                    }
                }
                checker.Generics = {}
            }
            Ast.NodeKind::LinkDeclaration, Ast.NodeKind::TypeDeclaration, Ast.NodeKind::EnumDeclaration => {}
            _ => checker.Walk(declaration)
        }
    }
    return checker.Errors
}
