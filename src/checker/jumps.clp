<<[ Checker rule ported from the Rust checker: where break, continue and
    return may appear.

    - break / continue outside of a loop
    - return inside a defer, and break / continue of a loop outside it
      (a defer runs while its block is ending, so it cannot jump out)

    Messages are the same as the Rust checker's (bootstrap/runtime/analysis.rs),
    so `clpp-boot selfcheck` can compare them.
]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule

def JumpChecker {
    array<TokenModule.Token> Tokens
    array<string> Errors
    << Loops around the current statement, inside the current function or defer.
    number Loops
    bool InDefer

    void Error(Ast.Node node, string message) {
        push(@Errors, @Tokens[node.StartToken].Line .: ": " .: message)
    }

    void WalkChildren(Ast.Node node) {
        for (Ast.Node child in node.Children) {
            @Walk(child)
        }
    }

    << A function, lambda or defer body starts with no loop around it.
    void WalkInside(Ast.Node node, bool inDefer) {
        number savedLoops = @Loops
        bool savedDefer = @InDefer
        @Loops = 0
        @InDefer = inDefer
        @WalkChildren(node)
        @Loops = savedLoops
        @InDefer = savedDefer
    }

    void Walk(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::WhileStatement, Ast.NodeKind::DoWhileStatement, Ast.NodeKind::ForInStatement => {
                @Loops += 1
                @WalkChildren(node)
                @Loops -= 1
            }
            Ast.NodeKind::DeferStatement => @WalkInside(node, true)
            Ast.NodeKind::FunctionDeclaration, Ast.NodeKind::LambdaExpression, Ast.NodeKind::ComptimeExpression => @WalkInside(node, false)
            Ast.NodeKind::BreakStatement, Ast.NodeKind::ContinueStatement => {
                if (@Loops == 0) {
                    if (@InDefer) {
                        @Error(node, "'" .: node.Name .: "' cannot leave a defer")
                    } else {
                        @Error(node, "'" .: node.Name .: "' outside of a loop")
                    }
                }
            }
            Ast.NodeKind::ReturnStatement => {
                if (@InDefer) {
                    @Error(node, "'return' cannot leave a defer")
                }
                @WalkChildren(node)
            }
            _ => @WalkChildren(node)
        }
    }
}

<< Errors as "<line>: <message>".
export array<string> Check(Ast.Module module, array<TokenModule.Token> tokens) {
    JumpChecker checker = JumpChecker { Tokens = tokens, Errors = {}, Loops = 0, InDefer = false }
    for (Ast.Node declaration in module.Declarations) {
        checker.Walk(declaration)
    }
    return checker.Errors
}
