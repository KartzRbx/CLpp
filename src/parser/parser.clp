link "../ast/ast.clp" as Ast;
link @clpp.text as Text
link "../lexer/token.clp" as TokenModule;
link "./macros.clp" as Macros

const array<string> NUMERIC_TYPES = array<string>(
    "number", "float", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f16", "f32", "f64"
)

export def Parser {
    string Source;
    array<TokenModule.Token> Tokens;
    number Current;
    << `template<typename T>` just read: "T", given to the next function.
    string Template;
    << `extern "lib"` just read: the library, given to the next function.
    string Extern;
    << `func<Slot, Slot, i32>` just read: "Slot;Slot;i32", given to the parameter.
    string Callback;
    << Attributes read before the next function or method, and where the first one is.
    string Attributes;
    number AttributeToken;
    << Syntax errors so far; after one, parsing goes on at the next declaration.
    array<string> Errors;

    bool IsAtEnd() {
        return @Tokens[@Current].Kind == TokenModule.TokenKind::EndOfFile;
    }

    string Text(number index) {
        return TokenModule.GetLexeme(@Source, @Tokens[index]);
    }

    bool CheckText(string text) {
        return not @IsAtEnd() and @Text(@Current) == text;
    }

    bool MatchText(string text) {
        if (not @CheckText(text)) {
            return false;
        }
        @Current += 1;
        return true;
    }

    bool CheckKind(TokenModule.TokenKind kind) {
        return not @IsAtEnd() and @Tokens[@Current].Kind == kind;
    }

    bool MatchKind(TokenModule.TokenKind kind) {
        if (not @CheckKind(kind)) {
            return false;
        }
        @Current += 1;
        return true;
    }

    void ExpectStatementTerminator(string statement) {
        if (@MatchKind(TokenModule.TokenKind::Semicolon)) {
            return;
        }

        if (
            @IsAtEnd()
            or @CheckKind(TokenModule.TokenKind::RightBrace)
            or @Tokens[@Current].Line > @Tokens[@Current - 1].Line
        ) {
            return;
        }

        report(
            "expected ';' or line break after " .: statement .: " at "
                .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column
        );
    }

    TokenModule.Token ExpectKind(TokenModule.TokenKind kind, string expectation) {
        if (@CheckKind(kind)) {
            TokenModule.Token token = @Tokens[@Current];
            @Current += 1;
            return token;
        }

        report("expected " .: expectation .: " at " .: @Tokens[@Current].Line
                .: ":" .: @Tokens[@Current].Column
        );
        return @Tokens[@Current];
    }

    void ExpectText(string text, string expectation) {
        if (not @MatchText(text)) {
            report(
                "expected " .: expectation .: " at " .: @Tokens[@Current].Line
                    .: ":" .: @Tokens[@Current].Column
            );
        }
    }

    bool IsNamingTarget(string target) {
        return target == "functions"
            or target == "variables"
            or target == "parameters";
    }

    bool IsNamingConvention(string convention) {
        return convention == "UPPERCASE"
            or convention == "camelCase"
            or convention == "PascalCase"
            or convention == "UPPER_SNAKE_CASE";
    }

    bool HasNamingRule(array<Ast.NamingRule> rules, string target) {
        number index = 0;
        while (index < len(rules)) {
            if (rules[index].Target == target) {
                return true;
            }
            index += 1;
        }
        return false;
    }

    Ast.NamingRule ParseNamingRule() {
        TokenModule.Token targetToken = @ExpectKind(
            TokenModule.TokenKind::Identifier,
            "naming target"
        );
        string target = TokenModule.GetLexeme(@Source, targetToken);
        if (not @IsNamingTarget(target)) {
            report(
                "unknown naming target '" .: target
                    .: "'; expected functions, variables, or parameters"
            );
        }

        @ExpectKind(TokenModule.TokenKind::AssignmentOperator, "'=' after naming target");
        TokenModule.Token conventionToken = @ExpectKind(
            TokenModule.TokenKind::Identifier,
            "naming convention"
        );
        string convention = TokenModule.GetLexeme(@Source, conventionToken);
        if (not @IsNamingConvention(convention)) {
            report(
                "unknown naming convention '" .: convention
                    .: "'; expected UPPERCASE, camelCase, PascalCase, or UPPER_SNAKE_CASE"
            );
        }

        return Ast.NamingRule {
            Target = target,
            Convention = convention
        };
    }

    array<Ast.NamingRule> ParseStyleDirective(array<Ast.NamingRule> rules) {
        @ExpectText("!", "'!' before style directive");
        @ExpectText("style", "'style' after '!'");

        while (true) {
            Ast.NamingRule rule = @ParseNamingRule();
            if (@HasNamingRule(rules, rule.Target)) {
                report("duplicate naming target '" .: rule.Target .: "'");
            }
            push(rules, rule);
            if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                break;
            }
        }

        @MatchKind(TokenModule.TokenKind::Semicolon);
        return rules;
    }

    Ast.Node NewNode(
        Ast.NodeKind kind,
        string name,
        string typeName,
        string value,
        number startToken,
        number endToken
    ) {
        return Ast.Node {
            Kind = kind,
            Name = name,
            TypeName = typeName,
            Value = value,
            IsExported = false,
            IsAuto = false,
            IsConst = false,
            Attributes = "",
            StartToken = startToken,
            EndToken = endToken,
            Children = array<Ast.Node>(),
            Docs = array<Ast.DocTag>()
        };
    }

    bool IsDocTag(string name) {
        return name == "name"
            or name == "desc"
            or name == "params"
            or name == "return"
            or name == "example"
            or name == "deprecated"
            or name == "see";
    }

    <<{
        !name = "ParseDocComment"
        !desc = "Reads the tags of a doc comment for the declaration that follows"
    }>>
    array<Ast.DocTag> ParseDocComment() {
        @ExpectKind(TokenModule.TokenKind::DocCommentStart, "'<<{' to start doc comment")
        array<Ast.DocTag> tags = array<Ast.DocTag>()
        while (
            not @CheckKind(TokenModule.TokenKind::DocCommentEnd)
            and not @IsAtEnd()
        ) {
            @ExpectText("!", "'!' before doc tag")
            TokenModule.Token tagToken = @Tokens[@Current]
            if (not @IsTypeWord(@Current)) {
                report("expected doc tag name at " .: tagToken.Line .: ":" .: tagToken.Column)
            }
            @Current += 1
            string tagName = TokenModule.GetLexeme(@Source, tagToken)
            if (not @IsDocTag(tagName)) {
                report(
                    "unknown doc tag '!" .: tagName .: "' at " .: tagToken.Line .: ":" .: tagToken.Column
                        .: "; expected name, desc, params, return, example, deprecated or see"
                )
            }
            for (Ast.DocTag existing in tags) {
                if (existing.Name == tagName) {
                    report("duplicate doc tag '!" .: tagName .: "' at " .: tagToken.Line .: ":" .: tagToken.Column)
                }
            }
            << `!desc = "text"`, `!desc "text"` or `!desc text` (the lexer
            << turns an unquoted value into a string token without quotes).
            @MatchText("=")
            TokenModule.Token valueToken = @ExpectKind(
                TokenModule.TokenKind::StringLiteral,
                "doc tag value"
            )
            string quoted = TokenModule.GetLexeme(@Source, valueToken)
            string value = quoted
            if (len(quoted) >= 2 and (quoted[0] == "\"" or quoted[0] == "'")) {
                value = quoted[1 .. len(quoted) - 1]
            }
            push(tags, Ast.DocTag {
                Name = tagName,
                Value = value
            })
            @MatchKind(TokenModule.TokenKind::Semicolon)
            @MatchKind(TokenModule.TokenKind::Comma)
        }
        @ExpectKind(TokenModule.TokenKind::DocCommentEnd, "'}>>' to close doc comment")
        return tags
    }

    Ast.Node ParseDocumentedDeclaration() {
        TokenModule.Token docToken = @Tokens[@Current]
        array<Ast.DocTag> tags = @ParseDocComment()
        if (@CheckKind(TokenModule.TokenKind::DocCommentStart)) {
            report("two doc comments in a row at " .: docToken.Line .: ":" .: docToken.Column)
        }
        Ast.Node declaration = @ParseDeclarationOrStatement()
        if (
            declaration.Kind != Ast.NodeKind::FunctionDeclaration
            and declaration.Kind != Ast.NodeKind::VariableDeclaration
            and declaration.Kind != Ast.NodeKind::TypeDeclaration
            and declaration.Kind != Ast.NodeKind::DefDeclaration
            and declaration.Kind != Ast.NodeKind::EnumDeclaration
        ) {
            report(
                "doc comment at " .: docToken.Line .: ":" .: docToken.Column
                    .: " must be followed by a function, variable, def or enum declaration"
            )
        }
        for (Ast.DocTag tag in tags) {
            if (tag.Name == "name" and tag.Value != declaration.Name) {
                report(
                    "doc comment names '" .: tag.Value .: "' but documents '"
                        .: declaration.Name .: "' at " .: docToken.Line .: ":" .: docToken.Column
                )
            }
        }
        declaration.Docs = tags
        return declaration
    }

    Ast.Module ParseModule() {
        << `!as Name` is optional; without it the module has no declared name.
        string moduleName = ""
        if (
            @CheckText("!")
            and @Current + 1 < len(@Tokens)
            and @Text(@Current + 1) == "as"
        ) {
            @Current += 2
            moduleName = TokenModule.GetLexeme(@Source, @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "module name after '!as'"
            ))
            @MatchKind(TokenModule.TokenKind::Semicolon)
        }
        Ast.Module module = Ast.Module {
            Name = moduleName,
            NamingRules = array<Ast.NamingRule>(),
            Declarations = array<Ast.Node>(),
            Errors = array<string>()
        };
        while (@CheckText("!") and @Current + 1 < len(@Tokens)
            and @Text(@Current + 1) == "style") {
            module.NamingRules = @ParseStyleDirective(module.NamingRules);
        }

        while (not @IsAtEnd()) {
            number start = @Current
            << A lone ';' is an empty statement.
            if (@MatchKind(TokenModule.TokenKind::Semicolon)) {
                continue
            }
            try {
                if (@CheckText("link")) {
                    push(module.Declarations, @ParseLink());
                } else {
                    push(module.Declarations, @ParseDeclarationOrStatement());
                }
            } catch (error) {
                push(module.Errors, error)
                if (len(module.Errors) >= MAX_ERRORS) {
                    break
                }
                @Recover(start)
            }
        }

        return module;
    }

    << After a syntax error in the declaration that began at `start`: go on at
    << the next line that starts no further in than it (a closing `}`, `)`,
    << `else` or `catch` still belongs to the broken code).
    void Recover(number start) {
        @Template = ""
        @Extern = ""
        @Attributes = ""
        number column = @Tokens[start].Column
        number i = start + 1
        while (i < len(@Tokens) and @Tokens[i].Kind != TokenModule.TokenKind::EndOfFile) {
            bool firstOnLine = @Tokens[i - 1].Line != @Tokens[i].Line
            string text = @Text(i)
            bool closing = text == "}" or text == ")" or text == "]" or text == "else" or text == "catch"
            if (firstOnLine and @Tokens[i].Column <= column and not closing) {
                break
            }
            i += 1
        }
        @Current = i
    }

    Ast.Node ParseLink() {
        number startToken = @Current;
        @ExpectText("link", "'link'");
        string target = ""
        if (@MatchKind(TokenModule.TokenKind::AtSign)) {
            << Standard module: link @clpp.fs as Fs
            target = "@" .: TokenModule.GetLexeme(@Source, @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "standard module name after '@'"
            ))
            while (@MatchKind(TokenModule.TokenKind::MemberAccessOperator)) {
                target = target .: "." .: TokenModule.GetLexeme(@Source, @ExpectKind(
                    TokenModule.TokenKind::Identifier,
                    "module name after '.'"
                ))
            }
        } else {
            target = TokenModule.GetLexeme(@Source, @ExpectKind(
                TokenModule.TokenKind::StringLiteral,
                "quoted link path or @clpp module"
            ))
        }
        string alias = "";
        if (@MatchText("as")) {
            TokenModule.Token aliasToken = @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "link alias"
            );
            alias = TokenModule.GetLexeme(@Source, aliasToken);
        }
        @ExpectStatementTerminator("link declaration");

        return @NewNode(
            Ast.NodeKind::LinkDeclaration,
            alias,
            "",
            target,
            startToken,
            @Current
        );
    }

    bool IsTypeWord(number index) {
        return @Tokens[index].Kind == TokenModule.TokenKind::Identifier
            or @Tokens[index].Kind == TokenModule.TokenKind::Keyword;
    }

    bool IsStatementKeyword(string text) {
        return text == "if"
            or text == "else"
            or text == "while"
            or text == "do"
            or text == "for"
            or text == "guard"
            or text == "defer"
            or text == "try"
            or text == "match"
            or text == "catch"
            or text == "break"
            or text == "continue"
            or text == "return";
    }

    bool LooksLikeDeclaration(number index) {
        << `typeof(lives) more = 4`: a name follows the closing ')'.
        if (
            index + 1 < len(@Tokens)
            and @Text(index) == "typeof"
            and @Tokens[index + 1].Kind == TokenModule.TokenKind::LeftParen
        ) {
            number close = index + 2;
            while (close < len(@Tokens) and @Tokens[close].Kind != TokenModule.TokenKind::RightParen) {
                close += 1;
            }
            return close + 1 < len(@Tokens)
                and @Tokens[close + 1].Kind == TokenModule.TokenKind::Identifier
                and @Tokens[close + 1].Line == @Tokens[close].Line;
        }
        if (
            index >= len(@Tokens)
            or not @IsTypeWord(index)
            or @IsStatementKeyword(@Text(index))
        ) {
            return false;
        }

        number cursor = index + 1;
        while (
            cursor + 1 < len(@Tokens)
            and @Tokens[cursor].Kind == TokenModule.TokenKind::MemberAccessOperator
            and @IsTypeWord(cursor + 1)
        ) {
            cursor += 2;
        }
        if (cursor < len(@Tokens) and @Text(cursor) == "<") {
            number genericDepth = 0;
            while (cursor < len(@Tokens)) {
                string text = @Text(cursor);
                if (text == "<") {
                    genericDepth += 1;
                } else if (text == ">") {
                    genericDepth -= 1;
                    if (genericDepth == 0) {
                        cursor += 1;
                        break;
                    }
                } else if (text != "," and text != "." and not @IsTypeWord(cursor)) {
                    return false;
                }
                cursor += 1;
            }
            if (genericDepth != 0) {
                return false;
            }
        }

        << Without semicolons the type and the name must share a line:
        << `break` followed by `index += 1` on the next line is not a declaration.
        return cursor < len(@Tokens)
            and @Tokens[cursor].Kind == TokenModule.TokenKind::Identifier
            and @Tokens[cursor].Line == @Tokens[cursor - 1].Line;
    }

    string ParseTypeName() {
        @Callback = ""
        << `func<number, string>`: a function type, its parameters then its
        << result. For a C callback the parts also go to @Callback.
        if (
            @Text(@Current) == "func"
            and @Current + 1 < len(@Tokens)
            and @Text(@Current + 1) == "<"
        ) {
            @Current += 2
            string parts = @ParseTypeName()
            while (@MatchKind(TokenModule.TokenKind::Comma)) {
                parts = parts .: ";" .: @ParseTypeName()
            }
            @ExpectText(">", "'>' after the callback's types")
            @Callback = parts
            return "func<" .: Text.join(Text.split(parts, ";"), ",") .: ">"
        }
        << `typeof(hero.Pos)` is written as the type "typeof:hero.Pos".
        if (
            @Text(@Current) == "typeof"
            and @Current + 1 < len(@Tokens)
            and @Tokens[@Current + 1].Kind == TokenModule.TokenKind::LeftParen
        ) {
            @Current += 2;
            string path = @Text(@Current);
            @ExpectKind(TokenModule.TokenKind::Identifier, "a variable name in typeof(...)");
            while (@MatchKind(TokenModule.TokenKind::MemberAccessOperator)) {
                path = path .: "." .: @Text(@Current);
                @ExpectKind(TokenModule.TokenKind::Identifier, "a field name in typeof(...)");
            }
            @ExpectKind(TokenModule.TokenKind::RightParen, "')' after typeof path");
            return "typeof:" .: path;
        }
        string typeName = @Text(@Current);
        if (not @IsTypeWord(@Current)) {
            report(
                "expected type name at " .: @Tokens[@Current].Line
                    .: ":" .: @Tokens[@Current].Column
            );
            return "";
        }
        @Current += 1;

        while (
            @CheckKind(TokenModule.TokenKind::MemberAccessOperator)
            and @IsTypeWord(@Current + 1)
        ) {
            typeName = typeName .: "." .: @Text(@Current + 1);
            @Current += 2;
        }

        if (@MatchText("<")) {
            typeName = typeName .: "<" .: @ParseTypeName();
            while (@MatchKind(TokenModule.TokenKind::Comma)) {
                typeName = typeName .: "," .: @ParseTypeName();
            }
            @ExpectText(">", "'>' after generic type arguments");
            typeName = typeName .: ">";
        }

        return typeName;
    }

    bool IsArrayTypeName(string typeName) {
        return typeName == "array"
            or (
                len(typeName) >= len("array<")
                and typeName[0 .. len("array<")] == "array<"
            );
    }

    bool IsDictionaryTypeName(string typeName) {
        return typeName == "dictionary"
            or (
                len(typeName) >= len("dictionary<")
                and typeName[0 .. len("dictionary<")] == "dictionary<"
            );
    }

    bool IsCollectionTypeName(string typeName) {
        return @IsArrayTypeName(typeName)
            or @IsDictionaryTypeName(typeName);
    }

    Ast.Node CreateEmptyCollection(string typeName, number tokenIndex) {
        Ast.NodeKind kind = Ast.NodeKind::ArrayLiteral;
        if (@IsDictionaryTypeName(typeName)) {
            kind = Ast.NodeKind::DictionaryLiteral;
        }

        return @NewNode(kind, "", "", "", tokenIndex, tokenIndex);
    }

    Ast.Node ApplyCollectionType(Ast.Node initializer, string typeName) {
        if (
            initializer.Kind == Ast.NodeKind::ArrayLiteral
            and len(initializer.Children) == 0
            and @IsDictionaryTypeName(typeName)
        ) {
            initializer.Kind = Ast.NodeKind::DictionaryLiteral;
        }
        return initializer;
    }

    Ast.Node ParseTypeExpression() {
        Ast.Node left = @ParseTypePrimary();
        while (@CheckText("&")) {
            @Current += 1;
            Ast.Node intersection = @NewNode(
                Ast.NodeKind::TypeIntersection,
                "&",
                "",
                "",
                left.StartToken,
                @Current
            );
            push(intersection.Children, left);
            push(intersection.Children, @ParseTypePrimary());
            intersection.EndToken = @Current;
            left = intersection;
        }
        return left;
    }

    Ast.Node ParseTypePrimary() {
        number startToken = @Current;

        if (@MatchText("typeof")) {
            @ExpectKind(TokenModule.TokenKind::LeftParen, "'(' after typeof");
            Ast.Node expression = @ParseExpression(0);
            @ExpectKind(TokenModule.TokenKind::RightParen, "')' after typeof expression");
            Ast.Node typeOf = @NewNode(
                Ast.NodeKind::TypeofType,
                "",
                "",
                "",
                startToken,
                @Current
            );
            push(typeOf.Children, expression);
            return typeOf;
        }

        if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
            @Current += 1;
            Ast.Node objectType = @NewNode(
                Ast.NodeKind::ObjectType,
                "",
                "",
                "",
                startToken,
                @Current
            );
            while (
                not @CheckKind(TokenModule.TokenKind::RightBrace)
                and not @IsAtEnd()
            ) {
                number fieldStart = @Current;
                Ast.Node field = @NewNode(Ast.NodeKind::TypeField, "", "", "", fieldStart, fieldStart);
                bool colonStyle = @Current + 1 < len(@Tokens)
                    and @Tokens[@Current + 1].Kind == TokenModule.TokenKind::Colon;
                if (colonStyle) {
                    << `Name: Type`
                    TokenModule.Token fieldName = @ExpectKind(
                        TokenModule.TokenKind::Identifier,
                        "field name in object type"
                    );
                    @ExpectKind(TokenModule.TokenKind::Colon, "':' after object type field");
                    field.Name = TokenModule.GetLexeme(@Source, fieldName);
                    push(field.Children, @ParseTypeExpression());
                } else {
                    << Interface members: `string Name` and `string Describe(number width)`.
                    field.TypeName = @ParseTypeName();
                    TokenModule.Token memberName = @ExpectKind(
                        TokenModule.TokenKind::Identifier,
                        "member name in interface"
                    );
                    field.Name = TokenModule.GetLexeme(@Source, memberName);
                    if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
                        field.Value = "method";
                        while (not @CheckKind(TokenModule.TokenKind::RightParen) and not @IsAtEnd()) {
                            @ParseTypeName();
                            @ExpectKind(TokenModule.TokenKind::Identifier, "parameter name");
                            if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                                break;
                            }
                        }
                        @ExpectKind(TokenModule.TokenKind::RightParen, "')' after interface method parameters");
                    }
                }
                field.EndToken = @Current;
                push(objectType.Children, field);

                if (
                    @MatchKind(TokenModule.TokenKind::Comma)
                    or @MatchKind(TokenModule.TokenKind::Semicolon)
                ) {
                    continue;
                }
                if (@CheckKind(TokenModule.TokenKind::RightBrace)) {
                    break;
                }
                if (
                    @IsAtEnd()
                    or @Tokens[@Current].Line
                        > @Tokens[field.EndToken - 1].Line
                ) {
                    continue;
                }
                report(
                    "expected ',' or line break after object type field at "
                        .: @Tokens[@Current].Line
                        .: ":" .: @Tokens[@Current].Column
                );
                break;
            }
            @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' after object type");
            objectType.EndToken = @Current;
            return objectType;
        }

        TokenModule.Token typeToken = @Tokens[@Current];
        if (not @IsTypeWord(@Current)) {
            report(
                "expected type name at " .: typeToken.Line .: ":" .: typeToken.Column
            );
        }
        @Current += 1;
        string typeName = TokenModule.GetLexeme(@Source, typeToken);
        << `def Hero = Units.Player`: a def of a linked file.
        while (
            @CheckKind(TokenModule.TokenKind::MemberAccessOperator)
            and @IsTypeWord(@Current + 1)
        ) {
            typeName = typeName .: "." .: @Text(@Current + 1)
            @Current += 2
        }
        Ast.Node typeReference = @NewNode(
            Ast.NodeKind::TypeReference,
            "",
            typeName,
            "",
            startToken,
            @Current
        );
        if (@MatchText("<")) {
            while (true) {
                push(typeReference.Children, @ParseTypeExpression());
                if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                    break;
                }
            }
            @ExpectText(">", "'>' after type arguments");
            typeReference.EndToken = @Current;
        }
        return typeReference;
    }

    << <T, U: Bound> or <typename T>; returns "T,U".
    string ParseTypeParameters() {
        @ExpectText("<", "'<' before type parameters")
        array<string> names = array<string>()
        while (true) {
            @MatchText("typename")
            push(names, TokenModule.GetLexeme(@Source, @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "type parameter name"
            )))
            if (@MatchKind(TokenModule.TokenKind::Colon)) {
                @ParseTypeName()
            }
            if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                break
            }
        }
        @ExpectText(">", "'>' after type parameters")
        string joined = ""
        for (string typeName in names) {
            if (joined != "") {
                joined = joined .: ","
            }
            joined = joined .: typeName
        }
        return joined
    }

    << Box<number> { ... } or Boxes.Box<number> { ... }: a generic type
    << followed by an object body.
    bool LooksLikeGenericConstruction() {
        number cursor = @Current + 1
        while (
            cursor + 1 < len(@Tokens)
            and @Tokens[cursor].Kind == TokenModule.TokenKind::MemberAccessOperator
            and @IsTypeWord(cursor + 1)
        ) {
            cursor += 2
        }
        if (not @IsTypeWord(@Current) or cursor >= len(@Tokens) or @Text(cursor) != "<") {
            return false
        }
        number depth = 0
        while (cursor < len(@Tokens)) {
            string text = @Text(cursor)
            if (text == "<") {
                depth += 1
            } else if (text == ">") {
                depth -= 1
                if (depth == 0) {
                    return cursor + 1 < len(@Tokens)
                        and @Tokens[cursor + 1].Kind == TokenModule.TokenKind::LeftBrace
                        and @Tokens[cursor + 1].Line == @Tokens[cursor].Line
                }
            } else if (not @IsTypeWord(cursor) and text != "." and text != ",") {
                return false
            }
            cursor += 1
        }
        return false
    }

    Ast.Node ParseTypeDeclaration(bool isExported, number startToken) {
        @ExpectText("def", "'def' before type name");
        TokenModule.Token name = @ExpectKind(
            TokenModule.TokenKind::Identifier,
            "type name after 'def'"
        );
        << def Box<T> { T Value }: the type parameters are kept in TypeName.
        string typeParameters = ""
        if (@CheckText("<")) {
            typeParameters = @ParseTypeParameters()
        }
        << def Mage:Entity { ... }: the base def is kept in Value.
        string baseName = ""
        if (@MatchKind(TokenModule.TokenKind::Colon)) {
            baseName = @ParseTypeName()
        }
        if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
            Ast.Node definition = @ParseDefBody(TokenModule.GetLexeme(@Source, name), isExported, startToken)
            definition.TypeName = typeParameters
            definition.Value = baseName
            return definition
        }
        if (baseName != "") {
            report("a def with a base needs a body: def " .: TokenModule.GetLexeme(@Source, name) .: ":" .: baseName .: " { ... }")
        }
        @ExpectKind(TokenModule.TokenKind::AssignmentOperator, "'=' or '{' after type name");
        Ast.Node typeExpression = @ParseTypeExpression();
        Ast.Node declaration = @NewNode(
            Ast.NodeKind::TypeDeclaration,
            TokenModule.GetLexeme(@Source, name),
            "",
            "",
            startToken,
            @Current
        );
        declaration.IsExported = isExported;
        push(declaration.Children, typeExpression);
        @ExpectStatementTerminator("type declaration");
        declaration.EndToken = @Current;
        return declaration;
    }

    << def Name {
    <<     Type Field
    <<     Type Field = default
    <<     Type Method(Type parameter) { }
    << }
    << Children: FieldDeclaration and FunctionDeclaration nodes, in source order.
    Ast.Node ParseDefBody(string name, bool isExported, number startToken) {
        Ast.Node definition = @NewNode(Ast.NodeKind::DefDeclaration, name, "", "", startToken, @Current)
        definition.IsExported = isExported
        @ExpectKind(TokenModule.TokenKind::LeftBrace, "'{' to start def body")
        string section = "public"

        while (not @CheckKind(TokenModule.TokenKind::RightBrace) and not @IsAtEnd()) {
            if (@MatchKind(TokenModule.TokenKind::Semicolon)) {
                continue
            }
            array<Ast.DocTag> docs = array<Ast.DocTag>()
            if (@CheckKind(TokenModule.TokenKind::DocCommentStart)) {
                docs = @ParseDocComment()
            }
            @ParseAttributes()
            number memberStart = @Current
            string visibility = section
            << `!private` alone on its line: the members after it are private until
            << `!public`. `!private number Pin` on one line: only that member.
            if (
                @CheckText("!")
                and @Current + 1 < len(@Tokens)
                and (@Text(@Current + 1) == "private" or @Text(@Current + 1) == "public")
                and @Tokens[@Current + 1].Line == @Tokens[@Current].Line
            ) {
                number markerLine = @Tokens[@Current].Line
                string chosen = @Text(@Current + 1)
                @Current += 2
                if (@CheckKind(TokenModule.TokenKind::RightBrace) or @Tokens[@Current].Line != markerLine) {
                    section = chosen
                    continue
                }
                visibility = chosen
            } else if (@MatchText("private")) {
                visibility = "private"
            } else {
                @MatchText("public")
            }

            string typeName = @ParseTypeName()
            TokenModule.Token nameToken = @Tokens[@Current]
            string memberName = ""
            if (@CheckText("operator")) {
                << `Vec2 operator +(Vec2 other)`: a method named after the operator.
                @Current += 1
                string symbol = @Text(@Current)
                @Current += 1
                bool unary = @CheckKind(TokenModule.TokenKind::LeftParen)
                    and @Current + 1 < len(@Tokens)
                    and @Tokens[@Current + 1].Kind == TokenModule.TokenKind::RightParen
                memberName = @OperatorMethod(symbol, unary)
                if (memberName == "") {
                    report(
                        "operators that a def can define: + - * / % == < and unary - (at "
                            .: nameToken.Line .: ":" .: nameToken.Column .: ")"
                    )
                }
            } else {
                nameToken = @ExpectKind(
                    TokenModule.TokenKind::Identifier,
                    "field or method name in def " .: name
                )
                memberName = TokenModule.GetLexeme(@Source, nameToken)
            }
            Ast.Node member = @NewNode(
                Ast.NodeKind::FieldDeclaration,
                memberName,
                typeName,
                visibility,
                memberStart,
                @Current
            )
            if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
                member = @ParseFunctionRest(memberName, typeName, false, memberStart)
                member.Value = visibility
            } else {
                if (@MatchText("=")) {
                    push(member.Children, @ParseExpression(0))
                }
                @ExpectStatementTerminator("field declaration")
                member.EndToken = @Current
                @UnusedAttributes()
            }

            for (Ast.Node existing in definition.Children) {
                if (existing.Name == memberName) {
                    report(
                        "def " .: name .: " declares '" .: memberName .: "' more than once at "
                            .: nameToken.Line .: ":" .: nameToken.Column
                    )
                }
            }
            member.Docs = docs
            push(definition.Children, member)
        }

        @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' to close def " .: name)
        @MatchKind(TokenModule.TokenKind::Semicolon)
        definition.EndToken = @Current
        return definition
    }

    << enum class Name { First, Second }
    Ast.Node ParseEnumDeclaration(bool isExported, number startToken) {
        @ExpectText("enum", "'enum'")
        if (not @MatchText("class")) {
            report(
                "expected 'class' after 'enum' at " .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column
                    .: "; CL++ only has scoped enums: enum class Name { ... }"
            )
        }
        TokenModule.Token nameToken = @ExpectKind(TokenModule.TokenKind::Identifier, "enum name")
        Ast.Node declaration = @NewNode(
            Ast.NodeKind::EnumDeclaration,
            TokenModule.GetLexeme(@Source, nameToken),
            "",
            "",
            startToken,
            @Current
        )
        declaration.IsExported = isExported
        @ExpectKind(TokenModule.TokenKind::LeftBrace, "'{' after enum name")

        while (not @CheckKind(TokenModule.TokenKind::RightBrace) and not @IsAtEnd()) {
            TokenModule.Token memberToken = @ExpectKind(TokenModule.TokenKind::Identifier, "enum member name")
            string memberName = TokenModule.GetLexeme(@Source, memberToken)
            for (Ast.Node existing in declaration.Children) {
                if (existing.Name == memberName) {
                    report(
                        "enum class " .: declaration.Name .: " declares '" .: memberName
                            .: "' more than once at " .: memberToken.Line .: ":" .: memberToken.Column
                    )
                }
            }
            Ast.Node member = @NewNode(
                Ast.NodeKind::EnumMember,
                memberName,
                "",
                "",
                @Current - 1,
                @Current
            )
            << `Circle(float r)`: the variant's fields, as parameters.
            if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
                while (not @CheckKind(TokenModule.TokenKind::RightParen) and not @IsAtEnd()) {
                    number fieldStart = @Current
                    string fieldType = @ParseTypeName()
                    TokenModule.Token fieldName = @ExpectKind(TokenModule.TokenKind::Identifier, "field name in enum variant")
                    push(member.Children, @NewNode(
                        Ast.NodeKind::Parameter,
                        TokenModule.GetLexeme(@Source, fieldName),
                        fieldType,
                        "",
                        fieldStart,
                        @Current
                    ))
                    if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                        break
                    }
                }
                @ExpectKind(TokenModule.TokenKind::RightParen, "')' after the variant's fields")
                member.EndToken = @Current
            }
            push(declaration.Children, member)
            if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                break
            }
        }

        @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' to close enum " .: declaration.Name)
        @MatchKind(TokenModule.TokenKind::Semicolon)
        declaration.EndToken = @Current
        return declaration
    }

    << Parses `(parameters) { body }` after a function name.
    Ast.Node ParseFunctionRest(string name, string typeName, bool isExported, number startToken) {
        Ast.Node function = @NewNode(
            Ast.NodeKind::FunctionDeclaration,
            name,
            typeName,
            "",
            startToken,
            @Current
        )
        function.IsExported = isExported
        function.Extern = @Extern
        @Extern = ""
        function.Attributes = @Attributes
        @Attributes = ""
        << The function's template parameters, "T,U" (the checker reads them).
        function.Value = @Template
        @Template = ""
        if (not @CheckKind(TokenModule.TokenKind::RightParen)) {
            while (true) {
                number parameterStart = @Current
                string parameterType = @ParseTypeName()
                TokenModule.Token parameterName = @ExpectKind(
                    TokenModule.TokenKind::Identifier,
                    "parameter name"
                )
                Ast.Node parameter = @NewNode(
                    Ast.NodeKind::Parameter,
                    TokenModule.GetLexeme(@Source, parameterName),
                    parameterType,
                    "",
                    parameterStart,
                    @Current
                )
                parameter.Extern = @Callback
                @Callback = ""
                push(function.Children, parameter)
                if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                    break
                }
            }
        }
        @ExpectKind(TokenModule.TokenKind::RightParen, "')' after parameters")
        if (function.Extern != "") {
            if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
                report(
                    "an extern function has no body: its code is in the native library, at "
                        .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column
                )
            }
            << An empty body keeps the shape of every other function.
            push(function.Children, @NewNode(Ast.NodeKind::Block, "", "", "", @Current, @Current))
            @ExpectStatementTerminator("extern declaration")
        } else {
            push(function.Children, @ParseBlock())
        }
        function.EndToken = @Current
        return function
    }

    << `!deprecated("use Start")`, `!mustuse`, `!test`: kept in @Attributes for
    << the function or method that follows.
    void ParseAttributes() {
        while (
            @CheckText("!")
            and @Current + 1 < len(@Tokens)
            and find(array<string>("deprecated", "mustuse", "test"), @Text(@Current + 1)) >= 0
        ) {
            string name = @Text(@Current + 1)
            if (@Attributes == "") {
                @AttributeToken = @Current
            }
            TokenModule.Token at = @Tokens[@Current]
            @Current += 2
            if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
                if (name != "deprecated") {
                    report("!" .: name .: " takes no text in parentheses at " .: at.Line .: ":" .: at.Column)
                }
                @ExpectKind(TokenModule.TokenKind::StringLiteral, "the reason in quotes after !deprecated(")
                @ExpectKind(TokenModule.TokenKind::RightParen, "')' after the reason")
            }
            @MatchKind(TokenModule.TokenKind::Semicolon)
            if (@Attributes != "") {
                @Attributes = @Attributes .: " "
            }
            @Attributes = @Attributes .: name
        }
    }

    << Attributes that no function or method took.
    void UnusedAttributes() {
        if (@Attributes != "") {
            TokenModule.Token at = @Tokens[@AttributeToken]
            report(
                "!" .: Text.split(@Attributes, " ")[0] .: " must be written above a function or a method at "
                    .: at.Line .: ":" .: at.Column
            )
        }
    }

    Ast.Node ParseDeclarationOrStatement() {
        @ParseAttributes()
        if (@CheckKind(TokenModule.TokenKind::DocCommentStart)) {
            return @ParseDocumentedDeclaration()
        }
        Ast.Node declaration = @ParseDeclarationOrStatementRest()
        @UnusedAttributes()
        return declaration
    }

    Ast.Node ParseDeclarationOrStatementRest() {
        if (@CheckKind(TokenModule.TokenKind::DocCommentStart)) {
            return @ParseDocumentedDeclaration()
        }
        bool isExported = @MatchText("export");
        << template<typename T> T First(array<T> values): parameters matter to the checker only.
        if (@MatchText("template")) {
            @Template = @ParseTypeParameters()
        }
        number startToken = @Current;

        << `abstract def Shape { ... }`: a def that is only inherited from.
        << `value def Vec2 { ... }`: immutable, compared by its fields.
        if (@CheckText("value") and @Current + 1 < len(@Tokens) and @Text(@Current + 1) == "def") {
            @Current += 1
            Ast.Node valueDefinition = @ParseTypeDeclaration(isExported, startToken)
            valueDefinition.IsValue = true
            return valueDefinition
        }
        if (
            (@CheckText("abstract") or @CheckText("final"))
            and @Current + 1 < len(@Tokens)
            and @Text(@Current + 1) == "def"
        ) {
            bool isAbstract = @CheckText("abstract")
            @Current += 1
            Ast.Node definition = @ParseTypeDeclaration(isExported, startToken)
            definition.IsAbstract = isAbstract
            definition.IsFinal = not isAbstract
            return definition
        }
        if (@CheckText("def")) {
            return @ParseTypeDeclaration(isExported, startToken);
        }
        if (@CheckText("enum")) {
            return @ParseEnumDeclaration(isExported, startToken)
        }
        << `extern def Point { i32 X; i32 Y }`: a def laid out as a C struct.
        if (@CheckText("extern") and @Current + 1 < len(@Tokens) and @Text(@Current + 1) == "def") {
            @Current += 1
            Ast.Node structure = @ParseTypeDeclaration(isExported, startToken)
            structure.Extern = "c"
            structure.IsFinal = true
            return structure
        }
        << `extern "c" i32 abs(i32 x)`: a function of a native library.
        if (@MatchText("extern")) {
            string quoted = TokenModule.GetLexeme(@Source, @ExpectKind(
                TokenModule.TokenKind::StringLiteral,
                "library name in quotes after 'extern'"
            ))
            string externType = @ParseTypeName()
            TokenModule.Token externName = @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "extern function name"
            )
            @ExpectKind(TokenModule.TokenKind::LeftParen, "'(' after the extern function name")
            @Extern = quoted[1 .. len(quoted) - 1]
            return @ParseFunctionRest(TokenModule.GetLexeme(@Source, externName), externType, isExported, startToken)
        }

        bool isConst = @MatchText("const");

        if (@MatchText("auto")) {
            TokenModule.Token nameToken = @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "name after auto"
            );
            << `auto MakeCounter() { }`: a function whose return type is inferred.
            if (not isConst and @MatchKind(TokenModule.TokenKind::LeftParen)) {
                return @ParseFunctionRest(TokenModule.GetLexeme(@Source, nameToken), "auto", isExported, startToken)
            }
            Ast.Node declaration = @NewNode(
                Ast.NodeKind::VariableDeclaration,
                TokenModule.GetLexeme(@Source, nameToken),
                "auto",
                "",
                startToken,
                @Current
            );
            declaration.IsAuto = true;
            declaration.IsConst = isConst;
            declaration.IsExported = isExported;
            if (@MatchText("=")) {
                declaration.Children = array<Ast.Node>(@ParseExpression(0));
            } else if (isConst) {
                @ReportConstWithoutValue(declaration.Name);
            }
            @ExpectStatementTerminator("variable declaration");
            declaration.EndToken = @Current;
            return declaration;
        }

        if (isExported or isConst or @LooksLikeDeclaration(@Current)) {
            string typeName = @ParseTypeName();
            TokenModule.Token nameToken = @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "declaration name"
            );
            string name = TokenModule.GetLexeme(@Source, nameToken);

            if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
                if (isConst) {
                    report("function '" .: name .: "' cannot be declared const");
                }
                return @ParseFunctionRest(name, typeName, isExported, startToken)
            }

            Ast.Node declaration = @NewNode(
                Ast.NodeKind::VariableDeclaration,
                name,
                typeName,
                "",
                startToken,
                @Current
            );
            declaration.IsExported = isExported;
            declaration.IsConst = isConst;
            if (@MatchText("=")) {
                Ast.Node initializer = @ParseExpression(0);
                declaration.Children = array<Ast.Node>(
                    @ApplyCollectionType(initializer, typeName)
                );
            } else if (isConst) {
                @ReportConstWithoutValue(name);
            } else if (@IsCollectionTypeName(typeName)) {
                push(declaration.Children, @CreateEmptyCollection(typeName, @Current));
            }
            @ExpectStatementTerminator("variable declaration");
            declaration.EndToken = @Current;
            return declaration;
        }

        if (isExported) {
            report("expected exported function or typed declaration");
        }
        if (not @IsAtEnd() and @Text(@Current) == "defer") {
            report(
                "'defer' runs when its block ends, so it belongs inside a function or a block, not at the top of a file ("
                    .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column .: ")"
            )
        }
        return @ParseStatement();
    }

    void ReportConstWithoutValue(string name) {
        report(
            "const declaration '" .: name .: "' requires an initializer at "
                .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column
        );
    }

    Ast.Node ParseBlock() {
        number startToken = @Current;
        @ExpectKind(TokenModule.TokenKind::LeftBrace, "'{' to start block");
        Ast.Node block = @NewNode(
            Ast.NodeKind::Block,
            "",
            "",
            "",
            startToken,
            @Current
        );
        while (
            not @CheckKind(TokenModule.TokenKind::RightBrace)
            and not @IsAtEnd()
        ) {
            << A lone ';' is an empty statement (macros leave them).
            if (@MatchKind(TokenModule.TokenKind::Semicolon)) {
                continue
            }
            push(block.Children, @ParseStatement());
        }
        @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' to close block");
        block.EndToken = @Current;
        return block;
    }

    Ast.Node ParseStatement() {
        if (@CheckKind(TokenModule.TokenKind::DocCommentStart)) {
            return @ParseDocumentedDeclaration()
        }
        if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
            return @ParseBlock();
        }

        number startToken = @Current;
        if (@MatchText("return")) {
            Ast.Node statement = @NewNode(
                Ast.NodeKind::ReturnStatement,
                "",
                "",
                "",
                startToken,
                @Current
            );
            if (
                not @CheckKind(TokenModule.TokenKind::Semicolon)
                and not @IsAtEnd()
                and not @CheckKind(TokenModule.TokenKind::RightBrace)
                and @Tokens[@Current].Line == @Tokens[@Current - 1].Line
            ) {
                statement.Children = array<Ast.Node>(@ParseExpression(0));
            }
            @ExpectStatementTerminator("return");
            statement.EndToken = @Current;
            return statement;
        }

        if (not @IsAtEnd()) {
            << One lexeme read instead of one per keyword.
            string keyword = @Text(@Current)
            match (keyword) {
                "if" => return @ParseIf()
                "while" => return @ParseWhile()
                "do" => return @ParseDoWhile()
                "for" => return @ParseFor()
                "guard" => return @ParseGuard()
                "defer" => return @ParseDefer()
                "try" => return @ParseTry()
                "match" => return @ParseMatch()
                "break", "continue" => {
                    @Current += 1
                    Ast.NodeKind jumpKind = Ast.NodeKind::BreakStatement
                    if (keyword == "continue") {
                        jumpKind = Ast.NodeKind::ContinueStatement
                    }
                    @ExpectStatementTerminator(keyword)
                    return @NewNode(jumpKind, keyword, "", "", startToken, @Current)
                }
                "else", "catch" => {
                    report(
                        "'" .: keyword .: "' without a matching statement at "
                            .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column
                    )
                }
                _ => {}
            }
        }

        if (
            @CheckText("auto")
            or @CheckText("const")
            or @LooksLikeDeclaration(@Current)
        ) {
            return @ParseDeclarationOrStatement();
        }

        Ast.Node expression = @ParseExpression(0);
        @ExpectStatementTerminator("expression");
        Ast.Node statement = @NewNode(
            Ast.NodeKind::ExpressionStatement,
            "",
            "",
            "",
            startToken,
            @Current
        );
        statement.Children = array<Ast.Node>(expression);
        return statement;
    }

    Ast.Node ParseCondition(string statement) {
        @ExpectKind(TokenModule.TokenKind::LeftParen, "'(' after " .: statement);
        Ast.Node condition = @ParseExpression(0);
        @ExpectKind(TokenModule.TokenKind::RightParen, "')' after " .: statement .: " condition");
        return condition;
    }

    << if (cond) { } [else if (cond) { }] [else { }]
    << Children: condition, then-block, optional else (Block or IfStatement).
    Ast.Node ParseIf() {
        number startToken = @Current;
        @ExpectText("if", "'if'");
        Ast.Node statement = @NewNode(Ast.NodeKind::IfStatement, "", "", "", startToken, @Current);
        push(statement.Children, @ParseCondition("if"));
        push(statement.Children, @ParseBlock());
        if (@MatchText("else")) {
            if (@CheckText("if")) {
                push(statement.Children, @ParseIf());
            } else {
                push(statement.Children, @ParseBlock());
            }
        }
        statement.EndToken = @Current;
        return statement;
    }

    << while (cond) { }  -> Children: condition, body.
    Ast.Node ParseWhile() {
        number startToken = @Current;
        @ExpectText("while", "'while'");
        Ast.Node statement = @NewNode(Ast.NodeKind::WhileStatement, "", "", "", startToken, @Current);
        push(statement.Children, @ParseCondition("while"));
        push(statement.Children, @ParseBlock());
        statement.EndToken = @Current;
        return statement;
    }

    << do { } while (cond)  -> Children: body, condition.
    Ast.Node ParseDoWhile() {
        number startToken = @Current;
        @ExpectText("do", "'do'");
        Ast.Node statement = @NewNode(Ast.NodeKind::DoWhileStatement, "", "", "", startToken, @Current);
        push(statement.Children, @ParseBlock());
        @ExpectText("while", "'while' after do block");
        push(statement.Children, @ParseCondition("do-while"));
        @ExpectStatementTerminator("do-while");
        statement.EndToken = @Current;
        return statement;
    }

    << for (Type item in values) { }
    << Children: loop variable (VariableDeclaration), iterable, body.
    Ast.Node ParseFor() {
        number startToken = @Current;
        @ExpectText("for", "'for'");
        @ExpectKind(TokenModule.TokenKind::LeftParen, "'(' after for");

        number variableStart = @Current;
        bool isAuto = @MatchText("auto");
        string typeName = "auto";
        if (not isAuto) {
            typeName = @ParseTypeName();
        }
        TokenModule.Token nameToken = @ExpectKind(
            TokenModule.TokenKind::Identifier,
            "loop variable name"
        );
        Ast.Node variable = @NewNode(
            Ast.NodeKind::VariableDeclaration,
            TokenModule.GetLexeme(@Source, nameToken),
            typeName,
            "",
            variableStart,
            @Current
        );
        variable.IsAuto = isAuto;

        if (not @MatchText("in")) {
            report(
                "expected 'in' after loop variable at " .: @Tokens[@Current].Line
                    .: ":" .: @Tokens[@Current].Column
                    .: "; CL++ loops use 'for (Type item in values)', use while for counters"
            );
        }
        Ast.Node iterable = @ParseExpression(0);
        @ExpectKind(TokenModule.TokenKind::RightParen, "')' after for iterable");

        Ast.Node statement = @NewNode(Ast.NodeKind::ForInStatement, "", "", "", startToken, @Current);
        push(statement.Children, variable);
        push(statement.Children, iterable);
        push(statement.Children, @ParseBlock());
        statement.EndToken = @Current;
        return statement;
    }

    << guard (cond) else { }  -> Children: condition, else-block.
    Ast.Node ParseGuard() {
        number startToken = @Current;
        @ExpectText("guard", "'guard'");
        Ast.Node statement = @NewNode(Ast.NodeKind::GuardStatement, "", "", "", startToken, @Current);
        push(statement.Children, @ParseCondition("guard"));
        @ExpectText("else", "'else' after guard condition");
        push(statement.Children, @ParseBlock());
        statement.EndToken = @Current;
        return statement;
    }

    << `defer { ... }` or `defer statement`: runs when the enclosing block ends.
    Ast.Node ParseDefer() {
        number startToken = @Current
        @ExpectText("defer", "'defer'")
        Ast.Node statement = @NewNode(Ast.NodeKind::DeferStatement, "", "", "", startToken, @Current)
        if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
            push(statement.Children, @ParseBlock())
        } else {
            push(statement.Children, @ParseStatement())
        }
        statement.EndToken = @Current
        return statement
    }

    << `a ${b} c` becomes "a " .: b .: " c" (a chain of BinaryExpression ".:").
    Ast.Node ParseTemplate() {
        number startToken = @Current
        @ExpectKind(TokenModule.TokenKind::TemplateStart, "template string")
        Ast.Node result = @NewNode(Ast.NodeKind::LiteralExpression, "", "", "\"\"", startToken, @Current)
        while (not @CheckKind(TokenModule.TokenKind::TemplateEnd) and not @IsAtEnd()) {
            Ast.Node part = result
            if (@CheckKind(TokenModule.TokenKind::TemplateText)) {
                part = @NewNode(
                    Ast.NodeKind::LiteralExpression,
                    "",
                    "",
                    @TemplateTextLiteral(@Text(@Current)),
                    @Current,
                    @Current + 1
                )
                @Current += 1
            } else {
                @ExpectKind(TokenModule.TokenKind::TemplateInterpolationStart, "'${' or text in template string")
                part = @ParseExpression(0)
                @ExpectKind(TokenModule.TokenKind::TemplateInterpolationEnd, "'}' to close ${ in template string")
            }
            Ast.Node joined = @NewNode(Ast.NodeKind::BinaryExpression, ".:", "", "", startToken, @Current)
            push(joined.Children, result)
            push(joined.Children, part)
            result = joined
        }
        @ExpectKind(TokenModule.TokenKind::TemplateEnd, "'`' to close template string")
        result.EndToken = @Current
        return result
    }

    << Template text as a quoted string literal: \` and \$ lose their
    << backslash, quotes are escaped and line breaks become \n.
    string TemplateTextLiteral(string raw) {
        string out = "\""
        number i = 0
        while (i < len(raw)) {
            string c = raw[i]
            if (c == "\\" and i + 1 < len(raw)) {
                string next = raw[i + 1]
                if (next == "`" or next == "$") {
                    out = out .: next
                } else {
                    out = out .: c .: next
                }
                i += 2
            } else {
                if (c == "\"") {
                    out = out .: "\\\""
                } else if (c == "\n") {
                    out = out .: "\\n"
                } else if (c != "\r") {
                    out = out .: c
                }
                i += 1
            }
        }
        return out .: "\""
    }

    << func (Type a, Type b) -> Type { body }
    << Children: Parameter nodes, then the body Block. TypeName is the return type.
    Ast.Node ParseLambda() {
        number startToken = @Current
        @ExpectText("func", "'func'")
        @ExpectKind(TokenModule.TokenKind::LeftParen, "'(' after func")
        Ast.Node lambda = @NewNode(Ast.NodeKind::LambdaExpression, "<lambda>", "void", "", startToken, @Current)
        if (not @CheckKind(TokenModule.TokenKind::RightParen)) {
            while (true) {
                number parameterStart = @Current
                string parameterType = @ParseTypeName()
                TokenModule.Token parameterName = @ExpectKind(TokenModule.TokenKind::Identifier, "parameter name")
                push(lambda.Children, @NewNode(
                    Ast.NodeKind::Parameter,
                    TokenModule.GetLexeme(@Source, parameterName),
                    parameterType,
                    "",
                    parameterStart,
                    @Current
                ))
                if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                    break
                }
            }
        }
        @ExpectKind(TokenModule.TokenKind::RightParen, "')' after lambda parameters")
        if (@MatchKind(TokenModule.TokenKind::FunctionArrow)) {
            lambda.TypeName = @ParseTypeName()
        }
        push(lambda.Children, @ParseBlock())
        lambda.EndToken = @Current
        return lambda
    }

    << match (value) { pattern, pattern => body ... _ => body }
    << Children: subject, then MatchArm nodes. An arm's children are its
    << patterns followed by its body Block; `_` is an identifier with Value "wildcard".
    Ast.Node ParseMatch() {
        number startToken = @Current
        @ExpectText("match", "'match'")
        Ast.Node statement = @NewNode(Ast.NodeKind::MatchStatement, "", "", "", startToken, @Current)
        push(statement.Children, @ParseCondition("match"))
        @ExpectKind(TokenModule.TokenKind::LeftBrace, "'{' after match value")
        while (not @CheckKind(TokenModule.TokenKind::RightBrace) and not @IsAtEnd()) {
            if (@MatchKind(TokenModule.TokenKind::Comma) or @MatchKind(TokenModule.TokenKind::Semicolon)) {
                continue
            }
            Ast.Node arm = @NewNode(Ast.NodeKind::MatchArm, "", "", "", @Current, @Current)
            while (true) {
                if (@CheckText("_")) {
                    push(arm.Children, @NewNode(Ast.NodeKind::IdentifierExpression, "_", "", "wildcard", @Current, @Current + 1))
                    @Current += 1
                } else {
                    push(arm.Children, @ParseExpression(3))
                }
                if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                    break
                }
            }
            @ExpectKind(TokenModule.TokenKind::MatchArmOperator, "'=>' after match case")
            if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
                push(arm.Children, @ParseBlock())
            } else if (@CheckText("return") or @CheckText("break") or @CheckText("continue")) {
                << `"a" => return 1`: a jump as the whole arm.
                number jumpStart = @Current
                Ast.Node block = @NewNode(Ast.NodeKind::Block, "", "", "", jumpStart, @Current)
                push(block.Children, @ParseStatement())
                block.EndToken = @Current
                push(arm.Children, block)
            } else {
                number bodyStart = @Current
                Ast.Node expression = @ParseExpression(0)
                Ast.Node body = @NewNode(Ast.NodeKind::Block, "", "", "", bodyStart, @Current)
                Ast.Node statementNode = @NewNode(Ast.NodeKind::ExpressionStatement, "", "", "", bodyStart, @Current)
                push(statementNode.Children, expression)
                push(body.Children, statementNode)
                push(arm.Children, body)
            }
            arm.EndToken = @Current
            push(statement.Children, arm)
        }
        @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' to close match")
        statement.EndToken = @Current
        return statement
    }

    << try { } catch (error) { }
    << Children: try-block, catch-block, optional binding (VariableDeclaration).
    Ast.Node ParseTry() {
        number startToken = @Current;
        @ExpectText("try", "'try'");
        Ast.Node statement = @NewNode(Ast.NodeKind::TryStatement, "", "", "", startToken, @Current)
        push(statement.Children, @ParseBlock())
        if (not @CheckText("catch")) {
            @ExpectText("catch", "'catch' after try block")
        }
        << Children: the try block, then one CatchClause per `catch`, tried in order:
        << `catch (NotFound e)` only takes errors reported with a NotFound object,
        << `catch (e)` (or `catch`) takes every error.
        bool catchesAll = false
        while (@CheckText("catch")) {
            number clauseStart = @Current
            @Current += 1
            Ast.Node clause = @NewNode(Ast.NodeKind::CatchClause, "", "", "", clauseStart, @Current)
            if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
                bool untyped = @Current + 1 < len(@Tokens)
                    and @Tokens[@Current + 1].Kind == TokenModule.TokenKind::RightParen
                if (not untyped) {
                    clause.TypeName = @ParseTypeName()
                }
                TokenModule.Token bindingName = @ExpectKind(
                    TokenModule.TokenKind::Identifier,
                    "error name in catch"
                )
                clause.Name = TokenModule.GetLexeme(@Source, bindingName)
                @ExpectKind(TokenModule.TokenKind::RightParen, "')' after catch binding")
            }
            if (catchesAll) {
                report(
                    "a catch after 'catch (e)' never runs at " .: @Tokens[clauseStart].Line
                        .: ": 'catch (e)' catches every error, so put it last"
                )
            }
            if (clause.TypeName == "") {
                catchesAll = true
            }
            push(clause.Children, @ParseBlock())
            clause.EndToken = @Current
            if (statement.Name == "") {
                statement.Name = clause.Name
            }
            push(statement.Children, clause)
        }
        statement.EndToken = @Current
        return statement
    }

    << `(Type value)`: a type name directly followed by the start of a value.
    bool LooksLikeTypedExpression() {
        number cursor = @Current + 1
        if (
            cursor >= len(@Tokens)
            or @Tokens[cursor].Kind != TokenModule.TokenKind::Identifier
                and @Tokens[cursor].Kind != TokenModule.TokenKind::Keyword
            or @IsStatementKeyword(@Text(cursor))
        ) {
            return false
        }
        string typeName = @Text(cursor)
        cursor += 1
        while (
            cursor + 1 < len(@Tokens)
            and @Tokens[cursor].Kind == TokenModule.TokenKind::MemberAccessOperator
            and @IsTypeWord(cursor + 1)
        ) {
            cursor += 2
        }
        if (cursor < len(@Tokens) and @Text(cursor) == "<") {
            number depth = 0
            while (cursor < len(@Tokens)) {
                string text = @Text(cursor)
                if (text == "<") {
                    depth += 1
                } else if (text == ">") {
                    depth -= 1
                    if (depth == 0) {
                        cursor += 1
                        break
                    }
                } else if (not @IsTypeWord(cursor) and text != "." and text != ",") {
                    return false
                }
                cursor += 1
            }
        }
        if (cursor >= len(@Tokens)) {
            return false
        }
        TokenModule.Token next = @Tokens[cursor]
        TokenModule.TokenKind kind = next.Kind
        if (
            kind == TokenModule.TokenKind::DecimalIntegerLiteral
            or kind == TokenModule.TokenKind::HexIntegerLiteral
            or kind == TokenModule.TokenKind::BinaryIntegerLiteral
            or kind == TokenModule.TokenKind::FloatLiteral
            or kind == TokenModule.TokenKind::StringLiteral
            or kind == TokenModule.TokenKind::BooleanLiteral
            or kind == TokenModule.TokenKind::NullLiteral
            or kind == TokenModule.TokenKind::Identifier
            or kind == TokenModule.TokenKind::AtSign
        ) {
            return true
        }
        if (kind == TokenModule.TokenKind::LeftParen) {
            << `(len(x) > 1)` is a call: the `(` touches the name.
            TokenModule.Token previous = @Tokens[cursor - 1]
            return next.Start > previous.End
        }
        if (@Text(cursor) == "-" and cursor + 1 < len(@Tokens)) {
            TokenModule.TokenKind after = @Tokens[cursor + 1].Kind
            return find(NUMERIC_TYPES, typeName) >= 0
                and (after == TokenModule.TokenKind::DecimalIntegerLiteral or after == TokenModule.TokenKind::FloatLiteral)
        }
        return false
    }

    bool LooksLikeTypedCollection() {
        if (
            not @IsTypeWord(@Current)
            or @Current + 1 >= len(@Tokens)
            or @Text(@Current + 1) != "<"
        ) {
            return false;
        }

        number cursor = @Current + 1;
        number genericDepth = 0;
        while (cursor < len(@Tokens)) {
            string text = @Text(cursor);
            if (text == "<") {
                genericDepth += 1;
            } else if (text == ">") {
                genericDepth -= 1;
                if (genericDepth == 0) {
                    cursor += 1;
                    return cursor < len(@Tokens)
                        and @Tokens[cursor].Kind == TokenModule.TokenKind::LeftParen;
                }
            } else if (text != "," and text != "." and not @IsTypeWord(cursor)) {
                << `i < len(items)`: not a type, stop here instead of
                << looking for a '>' until the end of the file.
                return false;
            }
            cursor += 1;
        }
        return false;
    }

    << 1 assignment (=, +=, ...), 2 ternary ?:, 3 or, 4 and, 5 comparison,
    << 6 range, 7 bitwise, 8 additive/concat, 9 multiplicative,
    << 10 prefix operand, 11 postfix.
    number Precedence(number index) {
        if (@Tokens[index].Kind == TokenModule.TokenKind::AssignmentOperator) {
            return 1;
        }
        string op = @Text(index);
        if (op == "or") {
            return 3;
        }
        if (op == "and") {
            return 4;
        }
        if (op == "==" or op == "!=" or op == "<" or op == "<=" or op == ">" or op == ">=") {
            return 5;
        }
        if (op == "..") {
            return 6;
        }
        if (op == "shl" or op == "shr" or op == "&" or op == "|" or op == "^") {
            return 7;
        }
        if (op == "+" or op == "-" or op == ".:") {
            return 8;
        }
        if (op == "*" or op == "/" or op == "%") {
            return 9;
        }
        return 0;
    }

    bool OnSameLine() {
        return @Tokens[@Current].Line == @Tokens[@Current - 1].Line;
    }

    << `Type { Field = value }` or `Type {}` right after a type path on the same line.
    bool LooksLikeObjectConstruction(Ast.Node left) {
        if (
            not @CheckKind(TokenModule.TokenKind::LeftBrace)
            or not @OnSameLine()
            or not (
                left.Kind == Ast.NodeKind::IdentifierExpression
                or (left.Kind == Ast.NodeKind::MemberExpression and left.Name != "[]")
            )
        ) {
            return false;
        }
        number next = @Current + 1;
        if (next >= len(@Tokens)) {
            return false;
        }
        if (@Tokens[next].Kind == TokenModule.TokenKind::RightBrace) {
            return true;
        }
        return @Tokens[next].Kind == TokenModule.TokenKind::Identifier
            and next + 1 < len(@Tokens)
            and @Text(next + 1) == "=";
    }

    Ast.Node ParseObjectConstruction(Ast.Node typePath) {
        Ast.Node construction = @NewNode(
            Ast.NodeKind::ObjectConstruction,
            "",
            "",
            "",
            typePath.StartToken,
            @Current
        );
        push(construction.Children, typePath);
        @ExpectKind(TokenModule.TokenKind::LeftBrace, "'{' to start object construction");

        while (
            not @CheckKind(TokenModule.TokenKind::RightBrace)
            and not @IsAtEnd()
        ) {
            number fieldStart = @Current;
            TokenModule.Token fieldName = @ExpectKind(
                TokenModule.TokenKind::Identifier,
                "field name in object construction"
            );
            @ExpectText("=", "'=' after field name");
            Ast.Node field = @NewNode(
                Ast.NodeKind::FieldInitializer,
                TokenModule.GetLexeme(@Source, fieldName),
                "",
                "",
                fieldStart,
                @Current
            );
            push(field.Children, @ParseExpression(2));
            field.EndToken = @Current;

            number previous = 1;
            while (previous < len(construction.Children)) {
                if (construction.Children[previous].Name == field.Name) {
                    report("field '" .: field.Name .: "' initialized more than once");
                    break;
                }
                previous += 1;
            }
            push(construction.Children, field);

            if (@MatchKind(TokenModule.TokenKind::Comma)) {
                continue;
            }
            if (@CheckKind(TokenModule.TokenKind::RightBrace) or @IsAtEnd()) {
                break;
            }
            if (not @OnSameLine()) {
                continue;
            }
            report(
                "expected ',' or line break after field initializer at "
                    .: @Tokens[@Current].Line .: ":" .: @Tokens[@Current].Column
            );
            break;
        }

        @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' after object construction");
        construction.EndToken = @Current;
        return construction;
    }

    Ast.Node ParseExpression(number minimumPrecedence) {
        Ast.Node left = @ParsePrefix();

        while (not @IsAtEnd()) {
            if (@CheckKind(TokenModule.TokenKind::LeftParen) and @OnSameLine()) {
                number startToken = left.StartToken;
                @Current += 1;
                Ast.Node call = @NewNode(
                    Ast.NodeKind::CallExpression,
                    "",
                    "",
                    "",
                    startToken,
                    @Current
                );
                push(call.Children, left);
                if (not @CheckKind(TokenModule.TokenKind::RightParen)) {
                    while (true) {
                        push(call.Children, @ParseExpression(0));
                        if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                            break;
                        }
                    }
                }
                @ExpectKind(TokenModule.TokenKind::RightParen, "')' after arguments");
                call.EndToken = @Current;
                left = call;
                continue;
            }

            if (@MatchKind(TokenModule.TokenKind::MemberAccessOperator)) {
                number startToken = left.StartToken;
                << Keywords are valid member names: Text.join, Fs.read.
                TokenModule.Token member = @Tokens[@Current]
                if (@IsTypeWord(@Current)) {
                    @Current += 1
                } else {
                    member = @ExpectKind(TokenModule.TokenKind::Identifier, "member name after '.'")
                }
                Ast.Node access = @NewNode(
                    Ast.NodeKind::MemberExpression,
                    TokenModule.GetLexeme(@Source, member),
                    "",
                    "",
                    startToken,
                    @Current
                );
                push(access.Children, left);
                left = access;
                continue;
            }

            if (@MatchKind(TokenModule.TokenKind::ScopeResolutionOperator)) {
                number startToken = left.StartToken;
                TokenModule.Token member = @Tokens[@Current];
                if (not @IsTypeWord(@Current)) {
                    report(
                        "expected name after '::' at " .: member.Line .: ":" .: member.Column
                    );
                } else {
                    @Current += 1;
                }
                Ast.Node scoped = @NewNode(
                    Ast.NodeKind::ScopeExpression,
                    TokenModule.GetLexeme(@Source, member),
                    "",
                    "",
                    startToken,
                    @Current
                );
                push(scoped.Children, left);
                left = scoped;
                continue;
            }

            if (@LooksLikeObjectConstruction(left)) {
                left = @ParseObjectConstruction(left);
                continue;
            }

            if (@CheckKind(TokenModule.TokenKind::LeftBracket) and @OnSameLine()) {
                number startToken = left.StartToken;
                @Current += 1;
                Ast.Node indexExpression = @ParseExpression(0);
                @ExpectKind(TokenModule.TokenKind::RightBracket, "']' after index");
                Ast.Node access = @NewNode(
                    Ast.NodeKind::MemberExpression,
                    "[]",
                    "",
                    "",
                    startToken,
                    @Current
                );
                push(access.Children, left);
                push(access.Children, indexExpression);
                left = access;
                continue;
            }

            << `value:is<Hero>` / `value:isnt<string | number>`, written without
            << spaces (a conditional's `:` has them).
            if (
                @CheckKind(TokenModule.TokenKind::Colon)
                and @Current + 2 < len(@Tokens)
                and @Tokens[@Current].Start == @Tokens[@Current - 1].End
                and (@Text(@Current + 1) == "is" or @Text(@Current + 1) == "isnt")
                and @Tokens[@Current + 1].Start == @Tokens[@Current].End
                and @Text(@Current + 2) == "<"
            ) {
                number startToken = left.StartToken
                string word = @Text(@Current + 1)
                @Current += 3
                string types = @ParseTypeName()
                while (@Text(@Current) == "|") {
                    @Current += 1
                    types = types .: "|" .: @ParseTypeName()
                }
                @ExpectText(">", "'>' after the types of :" .: word)
                Ast.Node test = @NewNode(Ast.NodeKind::IsExpression, word, types, "", startToken, @Current)
                push(test.Children, left)
                left = test
                continue
            }

            if (
                @CheckKind(TokenModule.TokenKind::IncrementOperator)
                and @OnSameLine()
                and 11 >= minimumPrecedence
            ) {
                string op = @Text(@Current);
                number startToken = left.StartToken;
                @Current += 1;
                Ast.Node unary = @NewNode(
                    Ast.NodeKind::UnaryExpression,
                    op,
                    "postfix",
                    "",
                    startToken,
                    @Current
                );
                push(unary.Children, left);
                left = unary;
                continue;
            }

            if (
                @CheckKind(TokenModule.TokenKind::ConditionalOperator)
                and 2 >= minimumPrecedence
            ) {
                number startToken = left.StartToken;
                @Current += 1;
                Ast.Node whenTrue = @ParseExpression(0);
                @ExpectKind(TokenModule.TokenKind::Colon, "':' in conditional expression");
                Ast.Node whenFalse = @ParseExpression(2);
                Ast.Node conditional = @NewNode(
                    Ast.NodeKind::ConditionalExpression,
                    "?",
                    "",
                    "",
                    startToken,
                    @Current
                );
                push(conditional.Children, left);
                push(conditional.Children, whenTrue);
                push(conditional.Children, whenFalse);
                left = conditional;
                continue;
            }

            string op = @Text(@Current);
            number precedence = @Precedence(@Current);
            if (precedence == 0 or precedence < minimumPrecedence) {
                break;
            }

            bool isAssignment = precedence == 1;
            number startToken = left.StartToken;
            @Current += 1;
            number nextMinimum = precedence + 1;
            if (isAssignment) {
                nextMinimum = precedence;
            }
            Ast.Node right = @ParseExpression(nextMinimum);
            Ast.NodeKind kind = Ast.NodeKind::BinaryExpression;
            if (isAssignment) {
                kind = Ast.NodeKind::Assignment;
            }
            Ast.Node binary = @NewNode(
                kind,
                op,
                "",
                "",
                startToken,
                @Current
            );
            push(binary.Children, left);
            push(binary.Children, right);
            left = binary;
        }

        return left;
    }

    << The method a def defines for an operator: `operator +` is `__add`.
    string OperatorMethod(string symbol, bool unary) {
        if (unary) {
            if (symbol == "-") {
                return "__neg"
            }
            return ""
        }
        match (symbol) {
            "+" => return "__add"
            "-" => return "__sub"
            "*" => return "__mul"
            "/" => return "__div"
            "%" => return "__mod"
            "==" => return "__eq"
            "<" => return "__lt"
            _ => return ""
        }
        return ""
    }

    << `255u8` -> "u8"; "" when the number has no type suffix.
    string NumberSuffix(string lexeme) {
        for (string suffix in array<string>("i16", "i32", "i64", "u16", "u32", "u64", "f16", "f32", "f64", "i8", "u8")) {
            if (len(lexeme) > len(suffix) and lexeme[len(lexeme) - len(suffix) .. len(lexeme)] == suffix) {
                string digits = lexeme[0 .. len(lexeme) - len(suffix)]
                bool hex = len(digits) > 1 and (digits[0 .. 2] == "0x" or digits[0 .. 2] == "0X")
                if (not (hex and suffix[0] == "f")) {
                    return suffix
                }
            }
        }
        return ""
    }

    bool IsNumberToken(number index) {
        if (index >= len(@Tokens)) {
            return false
        }
        TokenModule.TokenKind kind = @Tokens[index].Kind
        return kind == TokenModule.TokenKind::DecimalIntegerLiteral
            or kind == TokenModule.TokenKind::BinaryIntegerLiteral
            or kind == TokenModule.TokenKind::HexIntegerLiteral
            or kind == TokenModule.TokenKind::FloatLiteral
    }

    << A number token as a literal; with a type suffix, `(Type literal)`.
    Ast.Node NumberLiteral(number startToken, bool negative) {
        string lexeme = @Text(@Current)
        string suffix = @NumberSuffix(lexeme)
        @Current += 1
        string digits = lexeme[0 .. len(lexeme) - len(suffix)]
        Ast.Node literal = @NewNode(Ast.NodeKind::LiteralExpression, "", "", digits, startToken, @Current)
        if (negative) {
            Ast.Node minus = @NewNode(Ast.NodeKind::UnaryExpression, "-", "prefix", "", startToken, @Current)
            push(minus.Children, literal)
            literal = minus
        }
        if (suffix == "") {
            return literal
        }
        Ast.Node typed = @NewNode(Ast.NodeKind::TypedExpression, "", suffix, "", startToken, @Current)
        push(typed.Children, literal)
        return typed
    }

    Ast.Node ParsePrefix() {
        number startToken = @Current;
        string text = @Text(@Current);

        << `-128i8`: the negative literal has the type, so the smallest value fits.
        if (text == "-" and @IsNumberToken(@Current + 1) and @NumberSuffix(@Text(@Current + 1)) != "") {
            @Current += 1
            return @NumberLiteral(startToken, true)
        }

        if (text == "!" or text == "not" or text == "-" or text == "+" or text == "~") {
            @Current += 1;
            Ast.Node operand = @ParseExpression(10);
            Ast.Node unary = @NewNode(
                Ast.NodeKind::UnaryExpression,
                text,
                "prefix",
                "",
                startToken,
                @Current
            );
            push(unary.Children, operand);
            return unary;
        }

        if (@MatchKind(TokenModule.TokenKind::AtSign)) {
            Ast.Node self = @NewNode(Ast.NodeKind::ThisExpression, "@this", "", "", startToken, @Current)
            if (@MatchText("this")) {
                self.EndToken = @Current
                return self
            }

            << `@Name` is shorthand for `@Name`.
            TokenModule.Token member = @Tokens[@Current]
            if (
                member.Kind != TokenModule.TokenKind::Identifier
                or member.Line != @Tokens[@Current - 1].Line
            ) {
                report("expected 'this' or a member name after '@' at " .: member.Line .: ":" .: member.Column)
                return self
            }
            @Current += 1
            Ast.Node access = @NewNode(
                Ast.NodeKind::MemberExpression,
                TokenModule.GetLexeme(@Source, member),
                "",
                "",
                startToken,
                @Current
            )
            push(access.Children, self)
            return access
        }

        if (@CheckText("func")) {
            return @ParseLambda()
        }

        if (
            @CheckText("comptime")
            and @Current + 1 < len(@Tokens)
            and @Tokens[@Current + 1].Kind == TokenModule.TokenKind::LeftBrace
        ) {
            << comptime { body }: run by the compiler; the value goes in the program.
            @Current += 1
            Ast.Node block = @NewNode(Ast.NodeKind::ComptimeExpression, "<comptime>", "", "", startToken, @Current)
            push(block.Children, @ParseBlock())
            block.EndToken = @Current
            return block
        }

        if (@CheckKind(TokenModule.TokenKind::LeftParen) and @LooksLikeTypedExpression()) {
            << (Type value): the value must have exactly this type.
            @Current += 1
            string typeName = @ParseTypeName()
            Ast.Node typed = @NewNode(Ast.NodeKind::TypedExpression, "", typeName, "", startToken, @Current)
            push(typed.Children, @ParseExpression(0))
            @ExpectKind(TokenModule.TokenKind::RightParen, "')' after typed value")
            typed.EndToken = @Current
            return typed
        }

        if (@MatchKind(TokenModule.TokenKind::LeftParen)) {
            Ast.Node expression = @ParseExpression(0);
            @ExpectKind(TokenModule.TokenKind::RightParen, "')' after expression");
            return expression;
        }

        if (@LooksLikeGenericConstruction()) {
            string genericType = @ParseTypeName()
            string baseName = genericType[0 .. Text.indexOf(genericType, "<")]
            array<string> names = Text.split(baseName, ".")
            Ast.Node path = @NewNode(Ast.NodeKind::IdentifierExpression, names[0], "", "", startToken, @Current)
            for (number i in 1 .. len(names)) {
                Ast.Node access = @NewNode(Ast.NodeKind::MemberExpression, names[i], "", "", startToken, @Current)
                push(access.Children, path)
                path = access
            }
            path.TypeName = genericType
            return path
        }

        if (@LooksLikeTypedCollection()) {
            string typeName = @ParseTypeName();
            @ExpectKind(TokenModule.TokenKind::LeftParen, "'(' after collection type");
            array<Ast.Node> arguments = array<Ast.Node>()
            if (not @CheckKind(TokenModule.TokenKind::RightParen)) {
                while (true) {
                    push(arguments, @ParseExpression(0))
                    if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                        break
                    }
                }
            }
            @ExpectKind(TokenModule.TokenKind::RightParen, "')' after collection initializer");

            << One `{ ... }` literal is the whole collection; anything else is the element list.
            Ast.Node initializer = @CreateEmptyCollection(typeName, @Current)
            if (
                len(arguments) == 1
                and (
                    arguments[0].Kind == Ast.NodeKind::ArrayLiteral
                    or arguments[0].Kind == Ast.NodeKind::DictionaryLiteral
                )
            ) {
                initializer = arguments[0]
            } else if (len(arguments) > 0) {
                if (@IsDictionaryTypeName(typeName)) {
                    report("dictionary constructor takes one { key = value } literal at " .: arguments[0].StartToken)
                }
                initializer = @NewNode(Ast.NodeKind::ArrayLiteral, "", "", "", arguments[0].StartToken, @Current)
                initializer.Children = arguments
            }
            initializer = @ApplyCollectionType(initializer, typeName);
            Ast.Node typed = @NewNode(
                Ast.NodeKind::TypedCollectionExpression,
                "",
                typeName,
                "",
                startToken,
                @Current
            );
            push(typed.Children, initializer);
            return typed;
        }

        if (@CheckKind(TokenModule.TokenKind::LeftBrace)) {
            return @ParseCollectionLiteral();
        }

        if (@CheckKind(TokenModule.TokenKind::TemplateStart)) {
            return @ParseTemplate()
        }

        TokenModule.Token token = @Tokens[@Current];
        if (@IsNumberToken(@Current)) {
            return @NumberLiteral(startToken, false)
        }
        if (
            token.Kind == TokenModule.TokenKind::StringLiteral
            or token.Kind == TokenModule.TokenKind::BooleanLiteral
            or token.Kind == TokenModule.TokenKind::NullLiteral
        ) {
            @Current += 1;
            return @NewNode(
                Ast.NodeKind::LiteralExpression,
                "",
                "",
                TokenModule.GetLexeme(@Source, token),
                startToken,
                @Current
            );
        }

        if (token.Kind == TokenModule.TokenKind::Identifier or token.Kind == TokenModule.TokenKind::Keyword) {
            @Current += 1;
            return @NewNode(
                Ast.NodeKind::IdentifierExpression,
                TokenModule.GetLexeme(@Source, token),
                "",
                "",
                startToken,
                @Current
            );
        }

        report(
            "expected expression at " .: token.Line .: ":" .: token.Column
        );
        return @NewNode(
            Ast.NodeKind::LiteralExpression,
            "",
            "",
            "",
            startToken,
            startToken
        );
    }

    Ast.Node ParseDictionaryKey() {
        if (@MatchKind(TokenModule.TokenKind::LeftBracket)) {
            Ast.Node keyNode = @ParseExpression(0);
            @ExpectKind(TokenModule.TokenKind::RightBracket, "']' after dictionary key");
            return keyNode;
        }
        Ast.Node key = @ParseExpression(3)
        if (key.Kind == Ast.NodeKind::IdentifierExpression) {
            << `{ Name = 1 }`: the key is the text "Name", not the variable Name.
            key.Value = "bare"
        }
        return key
    }

    Ast.Node ParseCollectionLiteral() {
        number startToken = @Current;
        @ExpectKind(TokenModule.TokenKind::LeftBrace, "'{' to start collection literal");
        bool isDictionary = false;
        if (
            @CheckKind(TokenModule.TokenKind::LeftBracket)
            or @Tokens[@Current].Kind == TokenModule.TokenKind::Identifier
            or @Tokens[@Current].Kind == TokenModule.TokenKind::StringLiteral
        ) {
            number lookahead = @Current;
            if (@Tokens[lookahead].Kind == TokenModule.TokenKind::LeftBracket) {
                while (lookahead < len(@Tokens) and @Text(lookahead) != "]") {
                    lookahead += 1;
                }
                isDictionary = lookahead + 1 < len(@Tokens) and @Text(lookahead + 1) == "=";
            } else {
                isDictionary = lookahead + 1 < len(@Tokens)
                    and @Text(lookahead + 1) == "=";
            }
        }

        Ast.Node literal = @NewNode(
            isDictionary ? Ast.NodeKind::DictionaryLiteral : Ast.NodeKind::ArrayLiteral,
            "",
            "",
            "",
            startToken,
            @Current
        );

        if (not @CheckKind(TokenModule.TokenKind::RightBrace)) {
            while (true) {
                if (isDictionary) {
                    Ast.Node keyNode = @ParseDictionaryKey();
                    @ExpectKind(TokenModule.TokenKind::AssignmentOperator, "'=' after dictionary key");
                    Ast.Node value = @ParseExpression(0);
                    Ast.Node entry = @NewNode(
                        Ast.NodeKind::ExpressionStatement,
                        "entry",
                        "",
                        "",
                        keyNode.StartToken,
                        value.EndToken
                    );
                    push(entry.Children, keyNode);
                    push(entry.Children, value);
                    push(literal.Children, entry);
                } else {
                    push(literal.Children, @ParseExpression(0));
                }

                if (not @MatchKind(TokenModule.TokenKind::Comma)) {
                    break;
                }
                if (@CheckKind(TokenModule.TokenKind::RightBrace)) {
                    break;
                }
            }
        }

        @ExpectKind(TokenModule.TokenKind::RightBrace, "'}' after collection literal");
        literal.EndToken = @Current;
        return literal;
    }
}

<< At most this many syntax errors are collected from one file (as clpp-boot check).
const number MAX_ERRORS = 20

<<{
    !name = "ParseAll"
    !desc = "Parses a whole file and keeps going after a syntax error, at the next declaration."
    !return = "the module; its Errors lists every syntax error (\"message at line:column\"), and the declarations they broke are left out"
}>>
export Ast.Module ParseAll(string source, array<TokenModule.Token> tokens) {
    return ParseAllFile("", source, tokens)
}

<<{
    !name = "ParseAllFile"
    !desc = "ParseAll for the file at `path`, so macros exported by the files it links can be used."
    !return = "the module; its Errors lists every syntax error (\"message at line:column\")"
}>>
export Ast.Module ParseAllFile(string path, string source, array<TokenModule.Token> tokens) {
    << Macros are expanded first: the parser only sees ordinary code. The
    << tokens change in place; their new text is at the end of the source.
    Macros.Expansion expansion = Macros.ExpandFile(path, source, tokens)
    Parser parser = Parser {
        Template = "",
        Extern = "",
        Attributes = "",
        AttributeToken = 0,
        Errors = array<string>(),
        Source = expansion.Source,
        Tokens = tokens,
        Current = 0
    };
    Ast.Module module = parser.ParseModule()
    if (len(expansion.Errors) > 0) {
        array<string> errors = expansion.Errors
        for (string error in module.Errors) {
            if (len(errors) < MAX_ERRORS) {
                push(errors, error)
            }
        }
        module.Errors = errors
    }
    return module;
}

<< Parses a whole file; the first syntax error stops it (as `report`).
export Ast.Module Parse(string source, array<TokenModule.Token> tokens) {
    return ParseFile("", source, tokens)
}

<< Parse for the file at `path` (see ParseAllFile).
export Ast.Module ParseFile(string path, string source, array<TokenModule.Token> tokens) {
    Ast.Module module = ParseAllFile(path, source, tokens)
    if (len(module.Errors) > 0) {
        report(module.Errors[0])
    }
    return module;
}
