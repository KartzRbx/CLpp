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
link "./linked.clp" as Linked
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
    << Global variables and the line that declares each.
    array<string> GlobalVariables
    array<number> GlobalLines
    << Line of the top-level statement being checked; -1 inside a function.
    number TopLine
    << Inside `comptime { }`: how many scopes were open outside it; -1 outside.
    number ComptimeBase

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
        number savedTop = @TopLine
        @TopLine = -1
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
        @TopLine = savedTop
    }

    bool IsLocal(string name) {
        for (array<string> scope in @Scopes) {
            if (find(scope, name) >= 0) {
                return true
            }
        }
        return false
    }

    << `comptime { }` runs while compiling: the variables around it, the
    << globals and the output built-ins do not exist there.
    bool ComptimeRefuses(Ast.Node node) {
        if (@ComptimeBase < 0) {
            return false
        }
        number i = @ComptimeBase
        while (i < len(@Scopes)) {
            if (find(@Scopes[i], node.Name) >= 0) {
                return false
            }
            i += 1
        }
        if (find(array<string>("post", "warn", "report", "args"), node.Name) >= 0 and not @IsLocal(node.Name)) {
            @Error(node, "comptime cannot call " .: node.Name .: ": it runs while the program is compiled")
            return true
        }
        if (@IsLocal(node.Name) or find(@GlobalVariables, node.Name) >= 0) {
            @Error(node, "comptime cannot use the variable '" .: node.Name .: "': it runs before the program starts")
            return true
        }
        return false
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
                << `{ a = 1 }`: a is a key, not a name; `_` is the wildcard.
                bool name = node.Value != "bare" and node.Value != "wildcard" and node.Name != "_"
                if (not name) {
                } else if (@ComptimeRefuses(node)) {
                } else if (not @Visible(node.Name)) {
                    @Error(node, "'" .: node.Name .: "' is not defined")
                } else if (@TopLine >= 0 and not @IsLocal(node.Name)) {
                    << Top-level code runs in order: a global is not there yet
                    << before the line that declares it.
                    number index = find(@GlobalVariables, node.Name)
                    if (index >= 0 and @GlobalLines[index] > @TopLine) {
                        @Error(node, "'" .: node.Name .: "' is used before it is declared (line " .: @GlobalLines[index] .: ")")
                    }
                }
            }
            Ast.NodeKind::FunctionDeclaration, Ast.NodeKind::LambdaExpression => @Function(node)
            Ast.NodeKind::ComptimeExpression => {
                number savedBase = @ComptimeBase
                number savedTop = @TopLine
                @ComptimeBase = len(@Scopes)
                @TopLine = -1
                @Open()
                @WalkAll(node.Children, 0)
                @Close()
                @ComptimeBase = savedBase
                @TopLine = savedTop
            }
            Ast.NodeKind::ThisExpression => {
                if (@ComptimeBase >= 0) {
                    @Error(node, "comptime cannot use @this: it runs before any object exists")
                }
            }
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

<< The name a link gets (the rule of linked.clp).
string LinkName(Ast.Node declaration) {
    return Linked.AliasOf(declaration)
}

<< Errors as "<line>: <message>".
export array<string> Check(Ast.Module module, array<TokenModule.Token> tokens) {
    NameChecker checker = NameChecker {
        Tokens = tokens, Errors = {}, Globals = {}, Scopes = {},
        GlobalVariables = {}, GlobalLines = {}, TopLine = -1, ComptimeBase = -1
    }
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind == Ast.NodeKind::LinkDeclaration) {
            push(checker.Globals, LinkName(declaration))
        } else {
            push(checker.Globals, declaration.Name)
        }
        if (declaration.Kind == Ast.NodeKind::VariableDeclaration) {
            push(checker.GlobalVariables, declaration.Name)
            push(checker.GlobalLines, tokens[declaration.StartToken].Line)
        }
    }
    for (Ast.Node declaration in module.Declarations) {
        << Only statements and global variables run in order.
        bool runs = declaration.Kind != Ast.NodeKind::FunctionDeclaration
            and declaration.Kind != Ast.NodeKind::DefDeclaration
            and declaration.Kind != Ast.NodeKind::EnumDeclaration
            and declaration.Kind != Ast.NodeKind::TypeDeclaration
            and declaration.Kind != Ast.NodeKind::LinkDeclaration
        checker.TopLine = runs ? tokens[declaration.StartToken].Line : -1
        checker.Walk(declaration)
    }
    return checker.Errors
}
