

link "../ast/ast.clp" as Ast;
link @clpp.text as Text

export def TypeDeclarationChecker {
    bool ContainsName(array<Ast.Node> declarations, string name, number endIndex) {
        number index = 0;
        while (index < endIndex) {
            if (
                @IsTypeDeclaration(declarations[index])
                and declarations[index].Name == name
            ) {
                return true;
            }
            index += 1;
        }
        return false;
    }

    bool IsTypeDeclaration(Ast.Node node) {
        return node.Kind == Ast.NodeKind::TypeDeclaration
            or node.Kind == Ast.NodeKind::DefDeclaration
            or node.Kind == Ast.NodeKind::EnumDeclaration
    }

    array<string> CheckNode(Ast.Node node, array<string> errors) {
        if (node.Kind == Ast.NodeKind::ObjectType) {
            number fieldIndex = 0;
            while (fieldIndex < len(node.Children)) {
                Ast.Node field = node.Children[fieldIndex];
                number previousIndex = 0;
                while (previousIndex < fieldIndex) {
                    if (node.Children[previousIndex].Name == field.Name) {
                        push(errors, "duplicate type field '" .: field.Name .: "'");
                        break;
                    }
                    previousIndex += 1;
                }
                fieldIndex += 1;
            }
        }

        number childIndex = 0;
        while (childIndex < len(node.Children)) {
            errors = @CheckNode(node.Children[childIndex], errors);
            childIndex += 1;
        }
        return errors;
    }
}

export array<string> CheckTypeDeclarations(Ast.Module module) {
    TypeDeclarationChecker checker = TypeDeclarationChecker {};
    array<string> errors = array<string>();
    number index = 0;

    while (index < len(module.Declarations)) {
        Ast.Node declaration = module.Declarations[index];
        if (checker.IsTypeDeclaration(declaration)) {
            if (checker.ContainsName(module.Declarations, declaration.Name, index)) {
                push(errors, "duplicate type declaration '" .: declaration.Name .: "'");
            }
            errors = checker.CheckNode(declaration, errors);
        }
        index += 1;
    }

    << Every problem at once: report() stops at the first one it is given.
    if (len(errors) > 0) {
        report(Text.join(errors, "\n"));
    }
    return errors;
}
