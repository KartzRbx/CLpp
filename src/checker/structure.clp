<<[ Checker rules ported from the Rust checker that only need the shape of
    the code (no types):

    - a def inheriting from a `final def` of the same file
      ("Coin is final, so FakeCoin cannot inherit from it")
    - match patterns that name enum fields: only names or _ inside
      `Shape::Circle(...)`, and such a pattern alone in its case
    - a function with a return type that can reach its end without a
      `return` ("Half can reach its end without returning a number")

    Messages and lines are the Rust checker's (bootstrap/runtime/analysis.rs
    and types.rs), so `clpp-boot selfcheck` can compare them.
]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule
link @clpp.text as Text

def StructureChecker {
    array<TokenModule.Token> Tokens
    array<string> Errors

    void Error(Ast.Node node, string message) {
        push(@Errors, @Tokens[node.StartToken].Line .: ": " .: message)
    }

    << `Shape::Circle(r)`: a call whose callee is `Enum::Variant`.
    bool NamesFields(Ast.Node pattern) {
        return pattern.Kind == Ast.NodeKind::CallExpression
            and len(pattern.Children) > 0
            and pattern.Children[0].Kind == Ast.NodeKind::ScopeExpression
    }

    void CheckArm(Ast.Node arm) {
        << The last child is the body; the others are the patterns.
        number patterns = len(arm.Children) - 1
        bool names = false
        number p = 0
        while (p < patterns) {
            Ast.Node pattern = arm.Children[p]
            if (@NamesFields(pattern)) {
                names = true
                number a = 1
                while (a < len(pattern.Children)) {
                    Ast.Node field = pattern.Children[a]
                    if (field.Kind != Ast.NodeKind::IdentifierExpression) {
                        @Error(field, "a match pattern takes names for the fields: write a name or _")
                    }
                    a += 1
                }
            }
            p += 1
        }
        if (names and patterns > 1) {
            @Error(arm, "a pattern that names fields must be alone in its case")
        }
    }

    void Walk(Ast.Node node) {
        if (node.Kind == Ast.NodeKind::MatchArm) {
            @CheckArm(node)
        }
        for (Ast.Node child in node.Children) {
            @Walk(child)
        }
    }
}

<< `report(...)`: the code after it never runs.
bool Reports(Ast.Node statement) {
    if (statement.Kind != Ast.NodeKind::ExpressionStatement or len(statement.Children) == 0) {
        return false
    }
    Ast.Node call = statement.Children[0]
    return call.Kind == Ast.NodeKind::CallExpression
        and call.Children[0].Kind == Ast.NodeKind::IdentifierExpression
        and call.Children[0].Name == "report"
}

<< A `break` that leaves this loop (not one of an inner loop).
bool Breaks(Ast.Node node) {
    match (node.Kind) {
        Ast.NodeKind::BreakStatement => return true
        Ast.NodeKind::WhileStatement, Ast.NodeKind::DoWhileStatement, Ast.NodeKind::ForInStatement => return false
        Ast.NodeKind::FunctionDeclaration, Ast.NodeKind::LambdaExpression, Ast.NodeKind::ComptimeExpression => return false
        _ => {
            for (Ast.Node child in node.Children) {
                if (Breaks(child)) {
                    return true
                }
            }
            return false
        }
    }
    return false
}

<< Every way through the statement ends in return or report (the Rust
<< checker's `returns`).
bool Returns(Ast.Node statement) {
    match (statement.Kind) {
        Ast.NodeKind::ReturnStatement => return true
        Ast.NodeKind::ExpressionStatement => return Reports(statement)
        Ast.NodeKind::Block => return AlwaysReturns(statement.Children)
        Ast.NodeKind::IfStatement => {
            return len(statement.Children) > 2 and Returns(statement.Children[1]) and Returns(statement.Children[2])
        }
        Ast.NodeKind::TryStatement => {
            for (Ast.Node part in statement.Children) {
                Ast.Node body = part
                if (part.Kind == Ast.NodeKind::CatchClause) {
                    body = part.Children[len(part.Children) - 1]
                }
                if (not Returns(body)) {
                    return false
                }
            }
            return true
        }
        Ast.NodeKind::MatchStatement => {
            bool wildcard = false
            number i = 1
            while (i < len(statement.Children)) {
                Ast.Node arm = statement.Children[i]
                number p = 0
                while (p < len(arm.Children) - 1) {
                    if (arm.Children[p].Kind == Ast.NodeKind::IdentifierExpression and arm.Children[p].Value == "wildcard") {
                        wildcard = true
                    }
                    p += 1
                }
                if (not Returns(arm.Children[len(arm.Children) - 1])) {
                    return false
                }
                i += 1
            }
            return wildcard
        }
        Ast.NodeKind::WhileStatement => {
            Ast.Node condition = statement.Children[0]
            bool forever = condition.Kind == Ast.NodeKind::LiteralExpression and condition.Value == "true"
            return forever and not Breaks(statement.Children[1])
        }
        _ => return false
    }
    return false
}

bool AlwaysReturns(array<Ast.Node> statements) {
    for (Ast.Node statement in statements) {
        if (Returns(statement)) {
            return true
        }
    }
    return false
}

<< Types C understands: what an extern function may take and give back.
const array<string> C_TYPES = array<string>(
    "number", "i64", "u64", "i32", "u32", "i16", "u16", "i8", "u8",
    "float", "f64", "f32", "bool", "string", "void"
)

<< `extern "c" i32 Sum(array<i32> values)`: an array cannot cross into C.
void CheckExtern(StructureChecker checker, Ast.Node function) {
    for (Ast.Node child in function.Children) {
        if (child.Kind == Ast.NodeKind::Parameter and (find(C_TYPES, child.TypeName) < 0 or child.TypeName == "void")) {
            checker.Error(function, "extern " .: function.Name .: " cannot take a " .: child.TypeName .: " as a parameter")
        }
    }
    if (find(C_TYPES, function.TypeName) < 0) {
        checker.Error(function, "extern " .: function.Name .: " cannot take a " .: function.TypeName .: " as a result")
    }
}

<< Attributes that cannot work where they are written.
void CheckAttributes(StructureChecker checker, Ast.Node function, bool isMethod) {
    if (function.Attributes == "") {
        return
    }
    number parameters = 0
    for (Ast.Node child in function.Children) {
        if (child.Kind == Ast.NodeKind::Parameter) {
            parameters += 1
        }
    }
    for (string attribute in Text.split(function.Attributes, " ")) {
        if (attribute == "mustuse" and function.TypeName == "void") {
            checker.Error(function, "!mustuse on " .: function.Name .: ", which returns nothing")
        } else if (attribute == "test" and isMethod) {
            checker.Error(function, "!test on the method " .: function.Name .: ": only functions can be tests")
        } else if (attribute == "test" and parameters > 0) {
            checker.Error(function, "!test function " .: function.Name .: " cannot take parameters")
        }
    }
}

<< `number Half(number x) { if (x > 0) { return x / 2 } }`.
void CheckEnd(StructureChecker checker, Ast.Node function) {
    if (function.Extern != "") {
        CheckExtern(checker, function)
        return
    }
    string type = function.TypeName
    << Types with `<>` are written differently by the Rust checker: not compared.
    if (type == "void" or type == "auto" or type == "" or Text.contains(type, "<")) {
        return
    }
    Ast.Node body = function.Children[len(function.Children) - 1]
    if (body.Kind == Ast.NodeKind::Block and not AlwaysReturns(body.Children)) {
        checker.Error(function, function.Name .: " can reach its end without returning a " .: type)
    }
}

<< Errors as "<line>: <message>".
export array<string> Check(Ast.Module module, array<TokenModule.Token> tokens) {
    StructureChecker checker = StructureChecker { Tokens = tokens, Errors = {} }
    << Final defs of this file (a base from a linked file is not checked here yet).
    array<string> finals = {}
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind == Ast.NodeKind::DefDeclaration and declaration.IsFinal) {
            push(finals, declaration.Name)
        }
    }
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind == Ast.NodeKind::DefDeclaration and find(finals, declaration.Value) >= 0) {
            checker.Error(declaration, declaration.Value .: " is final, so " .: declaration.Name .: " cannot inherit from it")
        }
        checker.Walk(declaration)
        if (declaration.Kind == Ast.NodeKind::FunctionDeclaration) {
            CheckAttributes(checker, declaration, false)
            CheckEnd(checker, declaration)
        }
        if (declaration.Kind == Ast.NodeKind::DefDeclaration) {
            for (Ast.Node member in declaration.Children) {
                if (member.Kind == Ast.NodeKind::FunctionDeclaration) {
                    CheckAttributes(checker, member, true)
                    CheckEnd(checker, member)
                }
            }
        }
    }
    return checker.Errors
}
