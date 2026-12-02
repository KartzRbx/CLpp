<<[ Checker rule ported from the Rust checker: a name used where nothing
    with that name is visible ("'x' is not defined").

    Visible names: the file's declarations (functions, defs, enums, types,
    links, globals), the built-ins, and in each scope its parameters, local
    variables, loop variables, catch bindings and match bindings. A local is
    visible from the statement after its declaration. A lambda sees the
    names around it.
]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule
link @clpp.text as Text

const array<string> BUILTINS = array<string>(
    "post", "warn", "report", "len", "push", "pop", "insert", "remove", "find", "sort", "args",
    "freeze", "unfreeze", "isfreeze", "assert", "assertEqual", "true", "false", "null"
)

def NameChecker {
    array<TokenModule.Token> Tokens
    array<string> Errors
    array<string> Globals
    << Innermost last; each holds the names declared in that scope.
    array<array<string>> Scopes

    void Error(Ast.Node node, string message) {
        push(@Errors, @Tokens[node.StartToken].Line .: ": " .: message)
    }

    void Open() {
        push(@Scopes, array<string>())
    }

    void Close() {
        pop(@Scopes)
    }

    void Declare(string name) {
        if (name != "" and len(@Scopes) > 0) {
            push(@Scopes[len(@Scopes) - 1], name)
        }
    }

    bool Visible(string name) {
        for (array<string> scope in @Scopes) {
            if (find(scope, name) >= 0) {
                return true
            }
        }
        return find(@Globals, name) >= 0 or find(BUILTINS, name) >= 0
    }

    void WalkAll(array<Ast.Node> nodes, number from) {
        number i = from
        while (i < len(nodes)) {
            @Walk(nodes[i])
            i += 1
        }
    }

    << A function, method or lambda: its parameters, then its body.
    void Function(Ast.Node node) {
        @Open()
        for (Ast.Node child in node.Children) {
            if (child.Kind == Ast.NodeKind::Parameter) {
                @Declare(child.Name)
            }
        }
        for (Ast.Node child in node.Children) {
            if (child.Kind != Ast.NodeKind::Parameter) {
                @Walk(child)
            }
        }
        @Close()
    }

    << `Shape::Circle(r) =>`: the case declares r.
    void Arm(Ast.Node arm) {
        @Open()
        number last = len(arm.Children) - 1
        number p = 0
        while (p < last) {
            Ast.Node pattern = arm.Children[p]
            bool names = pattern.Kind == Ast.NodeKind::CallExpression
                and len(pattern.Children) > 0
                and pattern.Children[0].Kind == Ast.NodeKind::ScopeExpression
            if (names) {
                @Walk(pattern.Children[0])
                number a = 1
                while (a < len(pattern.Children)) {
                    Ast.Node field = pattern.Children[a]
                    if (field.Kind == Ast.NodeKind::IdentifierExpression) {
                        @Declare(field.Name)
                    }
                    a += 1
                }
            } else if (not (pattern.Kind == Ast.NodeKind::IdentifierExpression and pattern.Value == "wildcard")) {
                @Walk(pattern)
            }
            p += 1
        }
        if (last >= 0) {
            @Walk(arm.Children[last])
        }
        @Close()
    }

    void Walk(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::IdentifierExpression => {
                if (node.Value != "bare" and node.Value != "wildcard" and node.Name != "_" and not @Visible(node.Name)) {
                    @Error(node, "'" .: node.Name .: "' is not defined")
                }
            }
            Ast.NodeKind::FunctionDeclaration, Ast.NodeKind::LambdaExpression => @Function(node)
            Ast.NodeKind::Block => {
                @Open()
                @WalkAll(node.Children, 0)
                @Close()
            }
            Ast.NodeKind::VariableDeclaration => {
                @WalkAll(node.Children, 0)
                @Declare(node.Name)
            }
            Ast.NodeKind::ForInStatement => {
                << Children: the loop variable, what is looped over, the body.
                if (len(node.Children) > 1) {
                    @Walk(node.Children[1])
                }
                @Open()
                if (len(node.Children) > 0) {
                    @Declare(node.Children[0].Name)
                }
                @WalkAll(node.Children, 2)
                @Close()
            }
            Ast.NodeKind::CatchClause => {
                @Open()
                @Declare(node.Name)
                @WalkAll(node.Children, 0)
                @Close()
            }
            Ast.NodeKind::MatchArm => @Arm(node)
            << `obj.Name`: only obj is a name to look up.
            Ast.NodeKind::MemberExpression, Ast.NodeKind::ScopeExpression => {
                if (len(node.Children) > 0) {
                    @Walk(node.Children[0])
                }
            }
            << `Player { Name = ... }`: the type, then the values.
            Ast.NodeKind::ObjectConstruction => @WalkAll(node.Children, 1)
            Ast.NodeKind::TypeDeclaration, Ast.NodeKind::LinkDeclaration, Ast.NodeKind::EnumDeclaration => {}
            _ => @WalkAll(node.Children, 0)
        }
    }
}

<< The name a link gets: its alias, or `Math` for @clpp.math, `units`
<< for "./units.clp".
string LinkName(Ast.Node declaration) {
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
export array<string> Check(Ast.Module module, array<TokenModule.Token> tokens) {
    NameChecker checker = NameChecker { Tokens = tokens, Errors = {}, Globals = {}, Scopes = {} }
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind == Ast.NodeKind::LinkDeclaration) {
            push(checker.Globals, LinkName(declaration))
        } else {
            push(checker.Globals, declaration.Name)
        }
    }
    for (Ast.Node declaration in module.Declarations) {
        checker.Walk(declaration)
    }
    return checker.Errors
}
