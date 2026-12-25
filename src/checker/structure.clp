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

<< `Shape::Dot` or `Shape::Circle(r)`.
bool IsVariant(Ast.Node pattern) {
    if (pattern.Kind == Ast.NodeKind::CallExpression) {
        return pattern.Children[0].Kind == Ast.NodeKind::ScopeExpression
    }
    return pattern.Kind == Ast.NodeKind::ScopeExpression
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
            << Only variants of an enum: one left out is another error.
            bool variants = len(statement.Children) > 1
            number i = 1
            while (i < len(statement.Children)) {
                Ast.Node arm = statement.Children[i]
                number p = 0
                while (p < len(arm.Children) - 1) {
                    if (arm.Children[p].Kind == Ast.NodeKind::IdentifierExpression and arm.Children[p].Value == "wildcard") {
                        wildcard = true
                    } else if (not IsVariant(arm.Children[p])) {
                        variants = false
                    }
                    p += 1
                }
                if (not Returns(arm.Children[len(arm.Children) - 1])) {
                    return false
                }
                i += 1
            }
            return wildcard or variants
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

<< C types with a size in memory: what arrays and struct fields hold.
bool IsCNumber(string type) {
    return find(C_TYPES, type) >= 0 and type != "string" and type != "void"
}

bool IsCFloat(string type) {
    return type == "float" or type == "f64" or type == "f32"
}

number CSize(string type) {
    if (type == "i32" or type == "u32" or type == "f32") {
        return 4
    }
    if (type == "i16" or type == "u16") {
        return 2
    }
    if (type == "i8" or type == "u8" or type == "bool") {
        return 1
    }
    return 8
}

<< The `extern def` called `name` in this file, or a node without a name.
Ast.Node ExternDef(array<Ast.Node> declarations, string name) {
    for (Ast.Node declaration in declarations) {
        if (declaration.Kind == Ast.NodeKind::DefDeclaration and declaration.Extern != "" and declaration.Name == name) {
            return declaration
        }
    }
    return Ast.Node { Name = "" }
}

<< A struct C gives back in a register: 1, 2, 4 or 8 bytes of whole numbers
<< (laid out as C does, each field at a multiple of its size).
bool FitsRegister(Ast.Node definition) {
    number at = 0
    number align = 1
    number fields = 0
    for (Ast.Node member in definition.Children) {
        if (member.Kind == Ast.NodeKind::FieldDeclaration) {
            if (IsCFloat(member.TypeName) or not IsCNumber(member.TypeName)) {
                return false
            }
            number size = CSize(member.TypeName)
            while (at % size != 0) {
                at += 1
            }
            at += size
            if (size > align) {
                align = size
            }
            fields += 1
        }
    }
    while (at % align != 0) {
        at += 1
    }
    return fields > 0 and (at == 1 or at == 2 or at == 4 or at == 8)
}

<< The parts of `type` (with the C types of a callback) that cannot cross
<< into C as a `what`, added to `wrong` as "type as a what".
void CheckCType(array<Ast.Node> declarations, string type, string callback, string what, array<string> wrong) {
    bool fine = false
    if (what == "parameter") {
        if (Text.startsWith(type, "func") and callback != "") {
            array<string> parts = Text.split(callback, ";")
            if (len(parts) - 1 > 6) {
                push(wrong, "callback with " .: (len(parts) - 1) .: " parameters (at most 6) as a parameter")
            }
            number i = 0
            while (i < len(parts) - 1) {
                CheckCType(declarations, parts[i], "", "callback parameter", wrong)
                i += 1
            }
            CheckCType(declarations, parts[len(parts) - 1], "", "callback result", wrong)
            return
        }
        bool numbers = len(type) > len("array<") and type[0 .. len("array<")] == "array<"
            and IsCNumber(type[len("array<") .. len(type) - 1])
        fine = (find(C_TYPES, type) >= 0 and type != "void") or numbers or ExternDef(declarations, type).Name != ""
    } else if (what == "result") {
        Ast.Node definition = ExternDef(declarations, type)
        fine = find(C_TYPES, type) >= 0 or (definition.Name != "" and FitsRegister(definition))
    } else if (what == "callback parameter") {
        fine = (find(C_TYPES, type) >= 0 and type != "void" and not IsCFloat(type)) or ExternDef(declarations, type).Name != ""
    } else {
        fine = find(C_TYPES, type) >= 0 and not IsCFloat(type)
    }
    if (not fine) {
        push(wrong, type .: " as a " .: what)
    }
}

<< `extern "c" i32 Sum(array<string> values)`: only C types cross into C.
void CheckExtern(StructureChecker checker, Ast.Node function, array<Ast.Node> declarations) {
    array<string> wrong = {}
    for (Ast.Node child in function.Children) {
        if (child.Kind == Ast.NodeKind::Parameter) {
            CheckCType(declarations, child.TypeName, child.Extern, "parameter", wrong)
        }
    }
    CheckCType(declarations, function.TypeName, "", "result", wrong)
    for (string part in wrong) {
        checker.Error(function, "extern " .: function.Name .: " cannot take a " .: part)
    }
}

<< `extern def Point { i32 X; i32 Y }`: fields C can hold, and no base.
void CheckExternDef(StructureChecker checker, Ast.Node definition) {
    for (Ast.Node member in definition.Children) {
        if (member.Kind == Ast.NodeKind::FieldDeclaration and not IsCNumber(member.TypeName)) {
            checker.Error(member, "field " .: member.Name .: " of extern def " .: definition.Name .: " must be a C number, not " .: member.TypeName)
        }
    }
    if (definition.Value != "") {
        checker.Error(definition, "extern def " .: definition.Name .: " cannot inherit from " .: definition.Value)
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
void CheckEnd(StructureChecker checker, Ast.Node function, array<Ast.Node> declarations) {
    if (function.Extern != "") {
        CheckExtern(checker, function, declarations)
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
            CheckEnd(checker, declaration, module.Declarations)
        }
        if (declaration.Kind == Ast.NodeKind::DefDeclaration and declaration.Extern != "") {
            CheckExternDef(checker, declaration)
        }
        if (declaration.Kind == Ast.NodeKind::DefDeclaration) {
            for (Ast.Node member in declaration.Children) {
                if (member.Kind == Ast.NodeKind::FunctionDeclaration) {
                    CheckAttributes(checker, member, true)
                    CheckEnd(checker, member, module.Declarations)
                }
            }
        }
    }
    return checker.Errors
}
