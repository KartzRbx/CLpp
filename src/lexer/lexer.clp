link "./token.clp" as TokenModule;

const array<string> DIGITS = array<string>(
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"
);
const array<string> HEX_DIGITS = array<string>(
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "a", "b", "c", "d", "e", "f",
    "A", "B", "C", "D", "E", "F"
);
const array<string> LETTERS = array<string>(
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m",
    "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z",
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M",
    "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
    "_"
);

<< Words that cannot be names. Same set as the bootstrap lexer and parser:
<< statements, declarations, operators, literals and the built-in types. Words
<< of features that do not exist (move, task, signal, ...) stay usable as names.
<< Types a number literal can carry: `255u8` means `(u8 255)`.
const array<string> NUMBER_SUFFIXES = array<string>(
    "i16", "i32", "i64", "u16", "u32", "u64", "f16", "f32", "f64", "i8", "u8"
)

const array<string> KEYWORDS = array<string>(
    "and", "as", "auto", "bool", "break", "catch", "class", "comptime", "const",
    "continue", "def", "defer", "do", "else", "enum", "export", "extern", "false",
    "float", "for", "func", "guard", "if", "in", "link", "match", "not",
    "null", "number", "or", "post", "private", "public", "report", "return",
    "shl", "shr", "string", "template", "true", "try", "typename", "typeof",
    "void", "warn", "while"
);
def SymbolRule {
    string Text;
    TokenModule.TokenKind Kind;
}

def TemplateFrame {
    number StartPosition;
    number StartLine;
    number StartColumn;
    bool InInterpolation;
    number BraceDepth;
}

const array<SymbolRule> SYMBOL_RULES = array<SymbolRule>(
    SymbolRule { Text = "<<{", Kind = TokenModule.TokenKind::DocCommentStart },
    SymbolRule { Text = "}>>", Kind = TokenModule.TokenKind::DocCommentEnd },
    SymbolRule { Text = "...", Kind = TokenModule.TokenKind::Ellipsis },
    SymbolRule { Text = "::", Kind = TokenModule.TokenKind::ScopeResolutionOperator },
    SymbolRule { Text = ".:", Kind = TokenModule.TokenKind::ConcatenationOperator },
    SymbolRule { Text = "..", Kind = TokenModule.TokenKind::RangeOperator },
    SymbolRule { Text = "=>", Kind = TokenModule.TokenKind::MatchArmOperator },
    SymbolRule { Text = "->", Kind = TokenModule.TokenKind::FunctionArrow },
    SymbolRule { Text = "~>", Kind = TokenModule.TokenKind::ManagedSubscriptionOperator },
    SymbolRule { Text = "==", Kind = TokenModule.TokenKind::ComparisonOperator },
    SymbolRule { Text = "!=", Kind = TokenModule.TokenKind::ComparisonOperator },
    SymbolRule { Text = "<=", Kind = TokenModule.TokenKind::ComparisonOperator },
    SymbolRule { Text = ">=", Kind = TokenModule.TokenKind::ComparisonOperator },
    SymbolRule { Text = "+=", Kind = TokenModule.TokenKind::AssignmentOperator },
    SymbolRule { Text = "-=", Kind = TokenModule.TokenKind::AssignmentOperator },
    SymbolRule { Text = "*=", Kind = TokenModule.TokenKind::AssignmentOperator },
    SymbolRule { Text = "/=", Kind = TokenModule.TokenKind::AssignmentOperator },
    SymbolRule { Text = "%=", Kind = TokenModule.TokenKind::AssignmentOperator },
    SymbolRule { Text = "++", Kind = TokenModule.TokenKind::IncrementOperator },
    SymbolRule { Text = "--", Kind = TokenModule.TokenKind::IncrementOperator },
    SymbolRule { Text = "+", Kind = TokenModule.TokenKind::ArithmeticOperator },
    SymbolRule { Text = "-", Kind = TokenModule.TokenKind::ArithmeticOperator },
    SymbolRule { Text = "*", Kind = TokenModule.TokenKind::ArithmeticOperator },
    SymbolRule { Text = "/", Kind = TokenModule.TokenKind::ArithmeticOperator },
    SymbolRule { Text = "%", Kind = TokenModule.TokenKind::ArithmeticOperator },
    SymbolRule { Text = "=", Kind = TokenModule.TokenKind::AssignmentOperator },
    SymbolRule { Text = "<", Kind = TokenModule.TokenKind::ComparisonOperator },
    SymbolRule { Text = ">", Kind = TokenModule.TokenKind::ComparisonOperator },
    SymbolRule { Text = "!", Kind = TokenModule.TokenKind::LogicalOperator },
    SymbolRule { Text = "&", Kind = TokenModule.TokenKind::BitwiseOperator },
    SymbolRule { Text = "|", Kind = TokenModule.TokenKind::BitwiseOperator },
    SymbolRule { Text = "^", Kind = TokenModule.TokenKind::BitwiseOperator },
    SymbolRule { Text = "~", Kind = TokenModule.TokenKind::BitwiseOperator },
    SymbolRule { Text = "?", Kind = TokenModule.TokenKind::ConditionalOperator },
    SymbolRule { Text = ".", Kind = TokenModule.TokenKind::MemberAccessOperator },
    SymbolRule { Text = ":", Kind = TokenModule.TokenKind::Colon },
    SymbolRule { Text = "@", Kind = TokenModule.TokenKind::AtSign },
    SymbolRule { Text = "(", Kind = TokenModule.TokenKind::LeftParen },
    SymbolRule { Text = ")", Kind = TokenModule.TokenKind::RightParen },
    SymbolRule { Text = "[", Kind = TokenModule.TokenKind::LeftBracket },
    SymbolRule { Text = "]", Kind = TokenModule.TokenKind::RightBracket },
    SymbolRule { Text = "{", Kind = TokenModule.TokenKind::LeftBrace },
    SymbolRule { Text = "}", Kind = TokenModule.TokenKind::RightBrace },
    SymbolRule { Text = ",", Kind = TokenModule.TokenKind::Comma },
    SymbolRule { Text = ";", Kind = TokenModule.TokenKind::Semicolon }
);

<< For each first character, the indexes of the rules that start with it, in
<< the order of SYMBOL_RULES (longest first), so ScanSymbol tries only those.
dictionary<string, array<number>> GroupSymbolRules() {
    dictionary<string, array<number>> groups = {};
    number index = 0;
    while (index < len(SYMBOL_RULES)) {
        string first = SYMBOL_RULES[index].Text[0];
        if (not find(groups, first)) {
            groups[first] = array<number>();
        }
        push(groups[first], index);
        index += 1;
    }
    return groups;
}

const dictionary<string, array<number>> SYMBOLS_BY_FIRST = GroupSymbolRules();

export def Lexer {
    string Source;
    number SourceLength;
    array<TemplateFrame> TemplateFrames;
    number TemplateDepth;
    array<TokenModule.Token> Tokens;
    number Position;
    number Line;
    number Column;
    << Inside `<<{ ... }>>`: tag values may be written without quotes.
    bool InDocComment;

    void Advance() {
        string character = @Source[@Position];

        if (character == "\n") {
            @Line += 1;
            @Column = 1;
        } else if (character == "\r") {
            if (@Position + 1 >= @SourceLength or @Source[@Position + 1] != "\n") {
                @Line += 1;
                @Column = 1;
            }
        } else {
            @Column += 1;
        }

        @Position += 1;
    }

    bool IsDigit(string character) {
        return find(DIGITS, character) >= 0;
    }

    bool IsHexDigit(string character) {
        return find(HEX_DIGITS, character) >= 0;
    }

    bool IsLetter(string character) {
        return find(LETTERS, character) >= 0;
    }

    bool IsIdentifierStart(string character) {
        return @IsLetter(character);
    }

    bool IsIdentifierPart(string character) {
        return @IsLetter(character) or @IsDigit(character);
    }

    bool Match(string text) {
        number end = @Position + len(text);

        return end <= @SourceLength
            and @Source[@Position .. end] == text;
    }

    void Emit(
        TokenModule.TokenKind kind,
        number startPosition,
        number startLine,
        number startColumn
    ) {
        push(@Tokens, TokenModule.Token {
            Kind = kind,
            Start = startPosition,
            End = @Position,
            Line = startLine,
            Column = startColumn
        });
    }

    void SkipTrivia() {
        while (@Position < @SourceLength) {
            string character = @Source[@Position];

            if (character == " " or character == "\t" or character == "\n" or character == "\r") {
                @Advance();
            } else if (@Match("<<{")) {
                << Doc comments are real tokens: the parser attaches them to declarations.
                return;
            } else if (@Match("<<[")) {
                number commentLine = @Line;
                number commentColumn = @Column;

                @Advance();
                @Advance();
                @Advance();

                while (@Position < @SourceLength and not @Match("]>>")) {
                    @Advance();
                }

                if (not @Match("]>>")) {
                    report("unterminated block comment at " .: commentLine .: ":" .: commentColumn);
                    return;
                }

                @Advance();
                @Advance();
                @Advance();
            } else if (@Match("<<")) {
                while (
                    @Position < @SourceLength
                    and @Source[@Position] != "\n"
                    and @Source[@Position] != "\r"
                ) {
                    @Advance();
                }
            } else {
                return;
            }
        }
    }

    bool IsKeyword(string text) {
        return find(KEYWORDS, text) >= 0;
    }

    void ScanIdentifier(number startPosition, number startLine, number startColumn) {
        while (
            @Position < @SourceLength
            and @IsIdentifierPart(@Source[@Position])
        ) {
            @Advance();
        }

        string text = @Source[startPosition .. @Position];
        TokenModule.TokenKind kind = TokenModule.TokenKind::Identifier;

        if (text == "true" or text == "false") {
            kind = TokenModule.TokenKind::BooleanLiteral;
        } else if (text == "null") {
            kind = TokenModule.TokenKind::NullLiteral;
        } else if (text == "and" or text == "or" or text == "not") {
            kind = TokenModule.TokenKind::LogicalOperator;
        } else if (text == "shl" or text == "shr") {
            kind = TokenModule.TokenKind::BitwiseOperator;
        } else if (@IsKeyword(text)) {
            kind = TokenModule.TokenKind::Keyword;
        }

        @Emit(kind, startPosition, startLine, startColumn);
    }

    void ScanDigits(bool hexadecimal, number startLine, number startColumn) {
        bool foundDigit = false;
        bool previousWasDigit = false;

        while (@Position < @SourceLength) {
            string character = @Source[@Position];
            bool isDigit = @IsDigit(character)
                or (hexadecimal and @IsHexDigit(character));

            if (isDigit) {
                foundDigit = true;
                previousWasDigit = true;
                @Advance();
            } else if (character == "_") {
                if (not previousWasDigit) {
                    report("invalid digit separator at " .: @Line .: ":" .: @Column);
                    return;
                }

                previousWasDigit = false;
                @Advance();
            } else {
                break;
            }
        }

        if (not foundDigit or not previousWasDigit) {
            report("invalid numeric literal at " .: startLine .: ":" .: startColumn);
        }
    }

    void ScanNumber(number startPosition, number startLine, number startColumn) {
        bool isFloat = false;
        bool isBinary = false;
        bool isHexadecimal = false;

        if (
            @Source[@Position] == "0"
            and @Position + 1 < @SourceLength
            and (
                @Source[@Position + 1] == "x"
                or @Source[@Position + 1] == "X"
            )
        ) {
            isHexadecimal = true;
            @Advance();
            @Advance();
            @ScanDigits(true, startLine, startColumn);
        } else if (
            @Source[@Position] == "0"
            and @Position + 1 < @SourceLength
            and (
                @Source[@Position + 1] == "b"
                or @Source[@Position + 1] == "B"
            )
        ) {
            isBinary = true;
            @Advance();
            @Advance();

            bool foundDigit = false;
            bool previousWasDigit = false;
            while (
                @Position < @SourceLength
                and (
                    @Source[@Position] == "0"
                    or @Source[@Position] == "1"
                    or @Source[@Position] == "_"
                )
            ) {
                string character = @Source[@Position];
                if (character == "_") {
                    if (not previousWasDigit) {
                        report("invalid digit separator at " .: @Line .: ":" .: @Column);
                        return;
                    }
                    previousWasDigit = false;
                } else {
                    foundDigit = true;
                    previousWasDigit = true;
                }
                @Advance();
            }

            if (not foundDigit or not previousWasDigit) {
                report("invalid numeric literal at " .: startLine .: ":" .: startColumn);
            }
        } else {
            @ScanDigits(false, startLine, startColumn);

            if (
                @Position < @SourceLength
                and @Source[@Position] == "."
                and not @Match("..")
                and @Position + 1 < @SourceLength
                and @IsDigit(@Source[@Position + 1])
            ) {
                isFloat = true;
                @Advance();
                @ScanDigits(false, startLine, startColumn);
            }

            if (
                @Position < @SourceLength
                and (
                    @Source[@Position] == "e"
                    or @Source[@Position] == "E"
                )
            ) {
                isFloat = true;
                @Advance();
                if (
                    @Position < @SourceLength
                    and (
                        @Source[@Position] == "+"
                        or @Source[@Position] == "-"
                    )
                ) {
                    @Advance();
                }
                @ScanDigits(false, startLine, startColumn);
            }
        }

        << `255u8`, `0.5f32`: the type written on the literal (part of the token).
        << A hex literal takes only i/u, because f is a hex digit.
        for (string suffix in NUMBER_SUFFIXES) {
            if (
                @Match(suffix)
                and not (isHexadecimal and suffix[0] == "f")
                and (
                    @Position + len(suffix) >= @SourceLength
                    or not @IsIdentifierPart(@Source[@Position + len(suffix)])
                )
            ) {
                for (number step in 0 .. len(suffix)) {
                    @Advance()
                }
                break
            }
        }

        if (
            @Position < @SourceLength
            and @IsIdentifierPart(@Source[@Position])
        ) {
            report("invalid character after numeric literal at " .: @Line .: ":" .: @Column);
            return;
        }

        if (isFloat) {
            @Emit(TokenModule.TokenKind::FloatLiteral, startPosition, startLine, startColumn);
        } else if (isBinary) {
            @Emit(TokenModule.TokenKind::BinaryIntegerLiteral, startPosition, startLine, startColumn);
        } else if (isHexadecimal) {
            @Emit(TokenModule.TokenKind::HexIntegerLiteral, startPosition, startLine, startColumn);
        } else {
            @Emit(TokenModule.TokenKind::DecimalIntegerLiteral, startPosition, startLine, startColumn);
        }
    }

    void ScanQuotedString(
        string quote,
        number startPosition,
        number startLine,
        number startColumn
    ) {
        @Advance();

        while (@Position < @SourceLength and @Source[@Position] != quote) {
            string character = @Source[@Position];

            if (character == "\n" or character == "\r") {
                report("newline in quoted string at " .: @Line .: ":" .: @Column);
                return;
            }

            if (character == "\\") {
                @Advance();
                if (@Position >= @SourceLength) {
                    report("unterminated escape sequence at " .: @Line .: ":" .: @Column);
                    return;
                }

                character = @Source[@Position];
                if (
                    character != "n"
                    and character != "r"
                    and character != "0"
                    and character != "t"
                    and character != "\\"
                    and character != "\""
                    and character != "'"
                ) {
                    report("invalid escape sequence at " .: @Line .: ":" .: @Column);
                    return;
                }
            }

            @Advance();
        }

        if (@Position >= @SourceLength) {
            report("unterminated string at " .: startLine .: ":" .: startColumn);
            return;
        }

        @Advance();
        @Emit(TokenModule.TokenKind::StringLiteral, startPosition, startLine, startColumn);
    }

    void BeginTemplate(
        number startPosition,
        number startLine,
        number startColumn
    ) {
        TemplateFrame frame = TemplateFrame {
            StartPosition = startPosition,
            StartLine = startLine,
            StartColumn = startColumn,
            InInterpolation = false,
            BraceDepth = 0
        };

        if (@TemplateDepth < len(@TemplateFrames)) {
            @TemplateFrames[@TemplateDepth] = frame;
        } else {
            push(@TemplateFrames, frame);
        }

        @TemplateDepth += 1;
        @Advance();
        @Emit(TokenModule.TokenKind::TemplateStart, startPosition, startLine, startColumn);
    }

    void ScanTemplateText() {
        number frameIndex = @TemplateDepth - 1;
        number textStart = @Position;
        number textLine = @Line;
        number textColumn = @Column;

        while (@Position < @SourceLength) {
            if (@Source[@Position] == "`" or @Match("${")) {
                break;
            }

            if (@Source[@Position] == "\\" and @Position + 1 < @SourceLength) {
                << An escape (\` \${ \n ...) never ends the text.
                @Advance();
                @Advance();
            } else {
                @Advance();
            }
        }

        if (@Position > textStart) {
            @Emit(
                TokenModule.TokenKind::TemplateText,
                textStart,
                textLine,
                textColumn
            );
        }

        if (@Position >= @SourceLength) {
            return;
        }

        if (@Match("${")) {
            number interpolationStart = @Position;
            number interpolationLine = @Line;
            number interpolationColumn = @Column;
            @Advance();
            @Advance();
            @Emit(
                TokenModule.TokenKind::TemplateInterpolationStart,
                interpolationStart,
                interpolationLine,
                interpolationColumn
            );
            TemplateFrame frame = @TemplateFrames[frameIndex];
            frame.InInterpolation = true;
            frame.BraceDepth = 0;
            @TemplateFrames[frameIndex] = frame;
        } else {
            number endPosition = @Position;
            number endLine = @Line;
            number endColumn = @Column;
            @Advance();
            @Emit(
                TokenModule.TokenKind::TemplateEnd,
                endPosition,
                endLine,
                endColumn
            );
            @TemplateDepth -= 1;
        }
    }

    void ScanSymbol(number startPosition, number startLine, number startColumn) {
        << Only rules that start with this character can match: comparing it
        << first skips most of the rules without cutting the source.
        string first = @Source[@Position];
        array<number> candidates = {};
        if (find(SYMBOLS_BY_FIRST, first)) {
            candidates = SYMBOLS_BY_FIRST[first];
        }
        for (number index in candidates) {
            SymbolRule rule = SYMBOL_RULES[index];
            if (@Match(rule.Text)) {
                while (@Position < startPosition + len(rule.Text)) {
                    @Advance();
                }
                @Emit(rule.Kind, startPosition, startLine, startColumn);
                if (rule.Kind == TokenModule.TokenKind::DocCommentStart) {
                    @InDocComment = true;
                } else if (rule.Kind == TokenModule.TokenKind::DocCommentEnd) {
                    @InDocComment = false;
                }
                return;
            }
        }

        report("unexpected character at " .: startLine .: ":" .: startColumn);
    }

    void SkipSpaces() {
        while (
            @Position < @SourceLength
            and (@Source[@Position] == " " or @Source[@Position] == "\t")
        ) {
            @Advance();
        }
    }

    << `!desc = "text"`, `!desc "text"` or `!desc text until the end of the
    << line`: the tag, an optional '=', and the value. An unquoted value
    << becomes a StringLiteral token without quotes.
    void ScanDocTag(number startPosition, number startLine, number startColumn) {
        @ScanSymbol(startPosition, startLine, startColumn);
        @SkipSpaces();
        if (@Position >= @SourceLength or not @IsIdentifierStart(@Source[@Position])) {
            return;
        }
        @ScanIdentifier(@Position, @Line, @Column);
        @SkipSpaces();
        if (@Position < @SourceLength and @Source[@Position] == "=" and not @Match("==")) {
            @ScanSymbol(@Position, @Line, @Column);
            @SkipSpaces();
        }
        if (@Position >= @SourceLength) {
            return;
        }
        string next = @Source[@Position];
        if (next == "\"" or next == "'" or next == "\n" or next == "\r" or @Match("}>>")) {
            return;
        }
        number valueStart = @Position;
        number valueLine = @Line;
        number valueColumn = @Column;
        number valueEnd = @Position;
        while (
            @Position < @SourceLength
            and @Source[@Position] != "\n"
            and @Source[@Position] != "\r"
            and not @Match("}>>")
        ) {
            if (@Source[@Position] != " " and @Source[@Position] != "\t") {
                valueEnd = @Position + 1;
            }
            @Advance();
        }
        push(@Tokens, TokenModule.Token {
            Kind = TokenModule.TokenKind::StringLiteral,
            Start = valueStart,
            End = valueEnd,
            Line = valueLine,
            Column = valueColumn
        });
    }

    void ScanToken() {
        number startPosition = @Position;
        number startLine = @Line;
        number startColumn = @Column;
        string character = @Source[@Position];

        if (@InDocComment and character == "!") {
            @ScanDocTag(startPosition, startLine, startColumn);
        } else if (@IsIdentifierStart(character)) {
            @ScanIdentifier(startPosition, startLine, startColumn);
        } else if (@IsDigit(character)) {
            @ScanNumber(startPosition, startLine, startColumn);
        } else if (character == "\"" or character == "'") {
            @ScanQuotedString(character, startPosition, startLine, startColumn);
        } else if (character == "`") {
            @BeginTemplate(startPosition, startLine, startColumn);
        } else {
            @ScanSymbol(startPosition, startLine, startColumn);
        }
    }

    array<TokenModule.Token> ScanTokens() {
        while (@Position < @SourceLength) {
            if (
                @TemplateDepth > 0
                and not @TemplateFrames[@TemplateDepth - 1].InInterpolation
            ) {
                @ScanTemplateText();
            } else {
                @SkipTrivia();
                if (@Position >= @SourceLength) {
                    break;
                }

                if (@TemplateDepth > 0) {
                    number frameIndex = @TemplateDepth - 1;
                    string character = @Source[@Position];
                    TemplateFrame frame = @TemplateFrames[frameIndex];

                    if (character == "}" and frame.BraceDepth == 0) {
                        number startPosition = @Position;
                        number startLine = @Line;
                        number startColumn = @Column;
                        @Advance();
                        @Emit(
                            TokenModule.TokenKind::TemplateInterpolationEnd,
                            startPosition,
                            startLine,
                            startColumn
                        );
                        frame.InInterpolation = false;
                        @TemplateFrames[frameIndex] = frame;
                        continue;
                    }

                    if (character == "{") {
                        frame.BraceDepth += 1;
                    } else if (character == "}") {
                        frame.BraceDepth -= 1;
                    }
                    @TemplateFrames[frameIndex] = frame;
                }

                if (@Source[@Position] == "`") {
                    @BeginTemplate(@Position, @Line, @Column);
                } else {
                    @ScanToken();
                }
            }
        }

        if (@TemplateDepth > 0) {
            TemplateFrame frame = @TemplateFrames[@TemplateDepth - 1];
            if (frame.InInterpolation) {
                report("unterminated template interpolation at " .: @Line .: ":" .: @Column);
            } else {
                report("unterminated template at " .: frame.StartLine .: ":" .: frame.StartColumn
                );
            }
            return @Tokens;
        }

        @Emit(
            TokenModule.TokenKind::EndOfFile,
            @Position,
            @Line,
            @Column
        );
        return @Tokens;
    }
}

export array<TokenModule.Token> Lex(string source) {
    Lexer lexer = Lexer {
        Source = source,
        SourceLength = len(source),
        TemplateFrames = array<TemplateFrame>(),
        TemplateDepth = 0,
        Tokens = array<TokenModule.Token>(),
        Position = 0,
        Line = 1,
        Column = 1
    };

    return lexer.ScanTokens();
}
