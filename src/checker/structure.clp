<<[ Checker rules ported from the Rust checker that only need the shape of
    the code (no types):

    - a def inheriting from a `final def` of the same file
      ("Coin is final, so FakeCoin cannot inherit from it")
    - match patterns that name enum fields: only names or _ inside
      `Shape::Circle(...)`, and such a pattern alone in its case

    Messages and lines are the Rust checker's (bootstrap/runtime/analysis.rs
    and types.rs), so `clpp-boot selfcheck` can compare them.
]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule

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
    }
    return checker.Errors
}
