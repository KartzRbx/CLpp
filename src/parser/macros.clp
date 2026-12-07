<< Macros: `macro swap(name a, name b) { ... }` and `swap!(x, y)`.
<<
<< A pass over the tokens, before the parser: declarations are taken out and
<< every call becomes the macro's body with the arguments put in, so the
<< parser, the checker and the code generator only see ordinary code. Mirrors
<< bootstrap/runtime/macros.rs (same rules, same messages).
<<
<< Tokens here have no text of their own (it is cut from the source), so the
<< text of new tokens (renamed locals, the parentheses and ';' an expansion
<< adds) is appended to the source; Expand returns that longer source.

link "../lexer/token.clp" as TokenModule
link @clpp.text as Text
link @clpp.table as Table

const array<string> PARAM_KINDS = array<string>("expr", "name", "type", "block")

<< Calls inside expansions go at most this deep (a macro that calls itself).
const number MAX_DEPTH = 64

<< Words that cannot come right before a declared name (`return x`, `not x`).
const array<string> NOT_TYPES = array<string>(
    "and", "as", "break", "catch", "class", "comptime", "const", "continue", "def", "defer", "do", "else", "enum", "export", "extern",
    "false", "for", "guard", "if", "in", "link", "macro", "match", "not", "null", "or", "post", "private", "public", "report", "return",
    "shl", "shr", "template", "true", "try", "typename", "typeof", "warn", "while"
)

<< Words that are not names, even where a name may stand (`name` arguments).
const array<string> NOT_NAMES = array<string>("number", "string", "bool", "float", "void", "auto", "func")

def Macro {
    string Name;
    array<string> Kinds;
    array<string> Params;
    array<TokenModule.Token> Body;
    bool IsExpression;
    << Names the body declares: renamed in each expansion.
    array<string> Locals;
    << Where the body starts a new statement on a new line: the expansion is
    << on the line of the call, so a ';' goes there instead.
    array<bool> Breaks;
}

export def Expansion {
    << The source with the text of the new tokens appended.
    string Source;
    << "message at line:column", in order.
    array<string> Errors;
}

def Expander {
    string Source;
    array<Macro> Macros;
    array<string> Errors;
    number Counter;

    string Text(TokenModule.Token token) {
        return TokenModule.GetLexeme(@Source, token);
    }

    bool IsName(TokenModule.Token token) {
        return token.Kind == TokenModule.TokenKind::Identifier or token.Kind == TokenModule.TokenKind::Keyword
    }

    bool IsWord(TokenModule.Token token, string word) {
        return @IsName(token) and @Text(token) == word
    }

    bool IsSym(TokenModule.Token token, string symbol) {
        return not @IsName(token) and @Text(token) == symbol
    }

    bool Opens(TokenModule.Token token) {
        return token.Kind == TokenModule.TokenKind::LeftParen or token.Kind == TokenModule.TokenKind::LeftBracket
            or token.Kind == TokenModule.TokenKind::LeftBrace
    }

    bool Closes(TokenModule.Token token) {
        return token.Kind == TokenModule.TokenKind::RightParen or token.Kind == TokenModule.TokenKind::RightBracket
            or token.Kind == TokenModule.TokenKind::RightBrace
    }

    << Index of the bracket closing the one at `open`, or -1.
    number Matching(array<TokenModule.Token> tokens, number open) {
        number depth = 0
        number i = open
        while (i < len(tokens)) {
            if (@Opens(tokens[i])) {
                depth += 1
            } else if (@Closes(tokens[i])) {
                depth -= 1
                if (depth == 0) {
                    return i
                }
            }
            i += 1
        }
        return -1
    }

    void Error(TokenModule.Token at, string message) {
        push(@Errors, message .: " at " .: at.Line .: ":" .: at.Column)
    }

    << The index of the macro `name` in @Macros, or -1.
    number Find(string name) {
        number i = 0
        while (i < len(@Macros)) {
            if (@Macros[i].Name == name) {
                return i
            }
            i += 1
        }
        return -1
    }

    << A number, string, bool or null literal.
    bool IsLiteral(TokenModule.Token token) {
        TokenModule.TokenKind k = token.Kind
        return k == TokenModule.TokenKind::DecimalIntegerLiteral or k == TokenModule.TokenKind::BinaryIntegerLiteral
            or k == TokenModule.TokenKind::HexIntegerLiteral or k == TokenModule.TokenKind::FloatLiteral
            or k == TokenModule.TokenKind::StringLiteral or k == TokenModule.TokenKind::BooleanLiteral
            or k == TokenModule.TokenKind::NullLiteral or k == TokenModule.TokenKind::TemplateEnd
    }

    << A token like `at` whose text is `text` (appended to the source).
    TokenModule.Token Made(TokenModule.TokenKind kind, string text, TokenModule.Token at) {
        number start = len(@Source) + 1
        @Source = @Source .: " " .: text
        return TokenModule.Token { Kind = kind, Start = start, End = start + len(text), Line = at.Line, Column = at.Column }
    }

    TokenModule.Token AtCall(TokenModule.Token token, TokenModule.Token call) {
        return TokenModule.Token { Kind = token.Kind, Start = token.Start, End = token.End, Line = call.Line, Column = call.Column }
    }

    << Is tokens[j] a name the code declares (`number x = ...`, `auto x in`,
    << `func(number x)`, `catch (x)`)?
    bool Declares(array<TokenModule.Token> tokens, number j) {
        TokenModule.Token t = tokens[j]
        if (not @IsName(t) or Table.contains(NOT_TYPES, @Text(t)) or j == 0) {
            return false
        }
        TokenModule.Token p = tokens[j - 1]
        if (p.Line != t.Line) {
            return false
        }
        if (@IsSym(p, "(") and j >= 2 and @IsWord(tokens[j - 2], "catch")) {
            return true
        }
        bool typed = false
        if (@IsName(p)) {
            typed = not Table.contains(NOT_TYPES, @Text(p))
        } else if (@IsSym(p, ">")) {
            << `array<number> x`: the `>` closes a type's `<`.
            number depth = 0
            number k = j - 1
            while (k >= 0) {
                TokenModule.Token q = tokens[k]
                if (@IsSym(q, ">")) {
                    depth += 1
                } else if (@IsSym(q, "<")) {
                    depth -= 1
                    if (depth == 0) {
                        typed = k > 0 and @IsName(tokens[k - 1])
                        break
                    }
                } else if (not (@IsName(q) or @IsSym(q, ","))) {
                    break
                }
                k -= 1
            }
        }
        if (not typed) {
            return false
        }
        if (j + 1 >= len(tokens)) {
            return true
        }
        TokenModule.Token n = tokens[j + 1]
        return n.Line != t.Line or @IsWord(n, "in") or @IsSym(n, "=") or @IsSym(n, ",") or @IsSym(n, ")") or @IsSym(n, ";")
    }

    << Before which body tokens a ';' goes: a new line, not inside ( ) or [ ],
    << after a token that can end a statement and before one that does not
    << continue it.
    array<bool> StatementBreaks(array<TokenModule.Token> body) {
        array<bool> out = array<bool>()
        number depth = 0
        number j = 0
        while (j < len(body)) {
            TokenModule.Token t = body[j]
            bool brk = false
            if (j > 0 and depth == 0 and t.Line != body[j - 1].Line) {
                TokenModule.Token p = body[j - 1]
                string pt = @Text(p)
                bool ends = @IsName(p) or @IsLiteral(p) or pt == ")" or pt == "]" or pt == "++" or pt == "--"
                string tt = @Text(t)
                bool symbol = not @IsName(t) and not @IsLiteral(t) and t.Kind != TokenModule.TokenKind::TemplateStart
                bool continues = symbol and not (tt == "(" or tt == "@" or tt == "[" or tt == "{" or tt == "-" or tt == "!")
                    or (@IsName(t) and (tt == "else" or tt == "catch" or tt == "and" or tt == "or"))
                brk = ends and not continues
            }
            push(out, brk)
            if (@IsSym(t, "(") or @IsSym(t, "[")) {
                depth += 1
            } else if (@IsSym(t, ")") or @IsSym(t, "]")) {
                depth -= 1
            }
            j += 1
        }
        return out
    }

    << Where a broken declaration ends: the end of the line of tokens[from].
    number SkipLine(array<TokenModule.Token> tokens, number from) {
        number at = from
        if (at >= len(tokens)) {
            at = len(tokens) - 1
        }
        number line = tokens[at].Line
        number k = from
        while (k < len(tokens) and tokens[k].Kind != TokenModule.TokenKind::EndOfFile and tokens[k].Line == line) {
            k += 1
        }
        return k
    }

    << `macro name(kind p, ...) { body }` or `=> expression` at `i`: reads it
    << into @Macros (unless broken) and returns the index after it.
    number Declaration(array<TokenModule.Token> tokens, number i, bool exported) {
        TokenModule.Token nameToken = tokens[i + 1]
        string name = @Text(nameToken)
        number open = i + 2
        if (open >= len(tokens) or not @IsSym(tokens[open], "(")) {
            @Error(nameToken, "expected '(' after macro " .: name)
            return @SkipLine(tokens, i)
        }
        number close = @Matching(tokens, open)
        if (close < 0) {
            @Error(tokens[open], "'(' of macro " .: name .: " is never closed")
            return @SkipLine(tokens, i)
        }
        Macro m = Macro {
            Name = name, Kinds = array<string>(), Params = array<string>(), Body = array<TokenModule.Token>(),
            IsExpression = false, Locals = array<string>(), Breaks = array<bool>()
        }
        number k = open + 1
        while (k < close) {
            TokenModule.Token kind = tokens[k]
            if (k + 1 >= close or tokens[k + 1].Kind != TokenModule.TokenKind::Identifier) {
                @Error(kind, "a macro parameter is a kind and a name, for example: expr " .: @Text(kind))
                return @SkipLine(tokens, close)
            }
            if (not Table.contains(PARAM_KINDS, @Text(kind))) {
                @Error(kind, "unknown macro parameter kind '" .: @Text(kind) .: "' (expr, name, type or block)")
                return @SkipLine(tokens, close)
            }
            string param = @Text(tokens[k + 1])
            if (Table.contains(m.Params, param)) {
                @Error(tokens[k + 1], "macro " .: name .: " has two parameters named '" .: param .: "'")
                return @SkipLine(tokens, close)
            }
            push(m.Kinds, @Text(kind))
            push(m.Params, param)
            k += 2
            if (k < close) {
                if (not @IsSym(tokens[k], ",")) {
                    @Error(tokens[k], "expected ',' between macro parameters")
                    return @SkipLine(tokens, close)
                }
                k += 1
            }
        }
        number after = close + 1
        number end = after
        if (after < len(tokens) and @IsSym(tokens[after], "{")) {
            number last = @Matching(tokens, after)
            if (last < 0) {
                @Error(tokens[after], "'{' of macro " .: name .: " is never closed")
                return len(tokens) - 1
            }
            number b = after + 1
            while (b < last) {
                push(m.Body, tokens[b])
                b += 1
            }
            end = last + 1
        } else if (after < len(tokens) and @IsSym(tokens[after], "=>")) {
            << The expression: to the end of the line, or of its brackets.
            m.IsExpression = true
            number e = after + 1
            number depth = 0
            while (e < len(tokens) and tokens[e].Kind != TokenModule.TokenKind::EndOfFile
                and (depth > 0 or e == after + 1 or tokens[e].Line == tokens[e - 1].Line)) {
                if (@Opens(tokens[e])) {
                    depth += 1
                } else if (@Closes(tokens[e])) {
                    depth -= 1
                }
                push(m.Body, tokens[e])
                e += 1
            }
            if (e == after + 1) {
                @Error(tokens[after], "macro " .: name .: " => needs an expression")
                return e
            }
            end = e
        } else if (after < len(tokens)) {
            @Error(tokens[after], "expected '{' or '=>' after macro " .: name .: "(...)")
            return @SkipLine(tokens, close)
        } else {
            @Error(nameToken, "expected a macro body")
            return len(tokens)
        }
        for (TokenModule.Token t in m.Body) {
            if (t.Kind == TokenModule.TokenKind::TemplateStart) {
                @Error(t, "a template string cannot be used inside a macro yet: join text with .:")
                return end
            }
            if (@IsWord(t, "macro")) {
                @Error(t, "a macro cannot declare another macro")
                return end
            }
        }
        number j = 0
        while (j < len(m.Body)) {
            if (@Declares(m.Body, j) and not Table.contains(m.Params, @Text(m.Body[j])) and not Table.contains(m.Locals, @Text(m.Body[j]))) {
                push(m.Locals, @Text(m.Body[j]))
            }
            j += 1
        }
        if (m.IsExpression) {
            for (TokenModule.Token t in m.Body) {
                push(m.Breaks, false)
            }
        } else {
            m.Breaks = @StatementBreaks(m.Body)
        }
        if (exported) {
            @Error(tokens[i - 1], "macros cannot be exported yet: declare the macro in the file that uses it")
        } else if (@Find(name) >= 0) {
            @Error(nameToken, "macro " .: name .: "! is declared twice")
        } else {
            push(@Macros, m)
        }
        return end
    }

    array<TokenModule.Token> ExpandCalls(array<TokenModule.Token> tokens, number depth) {
        array<TokenModule.Token> out = array<TokenModule.Token>()
        number i = 0
        while (i < len(tokens)) {
            TokenModule.Token t = tokens[i]
            bool isCall = t.Kind == TokenModule.TokenKind::Identifier and i + 1 < len(tokens) and @IsSym(tokens[i + 1], "!")
                and tokens[i + 1].Line == t.Line and (i == 0 or not @IsSym(tokens[i - 1], "."))
            bool paren = i + 2 < len(tokens) and @IsSym(tokens[i + 2], "(")
            number found = -1
            if (isCall) {
                found = @Find(@Text(t))
            }
            if (not isCall or (found < 0 and not paren)) {
                push(out, t)
                i += 1
                continue
            }
            string name = @Text(t)
            number open = i + 2
            if (not paren) {
                @Error(t, name .: "! needs its arguments in parentheses: " .: name .: "!(...)")
                i += 2
                continue
            }
            number close = @Matching(tokens, open)
            if (close < 0) {
                @Error(t, "'(' of " .: name .: "! is never closed")
                return out
            }
            if (found < 0) {
                @Error(t, "unknown macro '" .: name .: "!': declare it with macro " .: name .: "(...) { ... }")
                i = close + 1
                continue
            }
            Macro m = @Macros[found]
            << The arguments: split at the commas outside brackets.
            array<array<TokenModule.Token>> args = array<array<TokenModule.Token>>()
            if (close > open + 1) {
                array<TokenModule.Token> current = array<TokenModule.Token>()
                number d = 0
                number a = open + 1
                while (a < close) {
                    if (@Opens(tokens[a])) {
                        d += 1
                    } else if (@Closes(tokens[a])) {
                        d -= 1
                    }
                    if (d == 0 and @IsSym(tokens[a], ",")) {
                        push(args, current)
                        current = array<TokenModule.Token>()
                    } else {
                        push(current, tokens[a])
                    }
                    a += 1
                }
                push(args, current)
            }
            number end = close + 1
            << `repeat!(3) { ... }`: a last `block` parameter after the parentheses.
            if (len(args) + 1 == len(m.Params) and m.Kinds[len(m.Kinds) - 1] == "block"
                and end < len(tokens) and @IsSym(tokens[end], "{")) {
                number last = @Matching(tokens, end)
                if (last >= 0) {
                    array<TokenModule.Token> block = array<TokenModule.Token>()
                    number b = end
                    while (b <= last) {
                        push(block, tokens[b])
                        b += 1
                    }
                    push(args, block)
                    end = last + 1
                }
            }
            i = end
            if (len(args) != len(m.Params)) {
                @Error(t, name .: "! takes " .: len(m.Params) .: " argument(s), got " .: len(args))
                continue
            }
            bool bad = false
            number n = 0
            while (n < len(args)) {
                array<TokenModule.Token> arg = args[n]
                string kind = m.Kinds[n]
                array<string> parts = array<string>()
                for (TokenModule.Token a in arg) {
                    push(parts, @Text(a))
                }
                string shown = "'" .: Text.join(parts, " ") .: "'"
                string problem = ""
                if (len(arg) == 0) {
                    problem = "nothing"
                } else if (kind == "name" and (len(arg) != 1 or arg[0].Kind != TokenModule.TokenKind::Identifier
                    or Table.contains(NOT_TYPES, @Text(arg[0])) or Table.contains(NOT_NAMES, @Text(arg[0])))) {
                    problem = shown
                } else if (kind == "block" and not (@IsSym(arg[0], "{") and @Matching(arg, 0) == len(arg) - 1)) {
                    problem = shown
                }
                if (problem != "") {
                    string wanted = "a block { ... }"
                    if (kind == "expr") {
                        wanted = "an expression"
                    } else if (kind == "name") {
                        wanted = "a name"
                    } else if (kind == "type") {
                        wanted = "a type"
                    }
                    @Error(t, "argument " .: (n + 1) .: " of " .: name .: "!: expected " .: wanted .: ", got " .: problem)
                    bad = true
                }
                n += 1
            }
            if (bad) {
                continue
            }
            if (depth >= MAX_DEPTH) {
                @Error(t, "macro expansion is too deep (over " .: MAX_DEPTH .: " levels): does " .: name .: "! call itself?")
                continue
            }
            @Counter += 1
            array<TokenModule.Token> body = array<TokenModule.Token>()
            if (m.IsExpression) {
                push(body, @Made(TokenModule.TokenKind::LeftParen, "(", t))
            }
            number j = 0
            while (j < len(m.Body)) {
                TokenModule.Token b = m.Body[j]
                if (m.Breaks[j]) {
                    push(body, @Made(TokenModule.TokenKind::Semicolon, ";", t))
                }
                bool member = j > 0 and (@IsSym(m.Body[j - 1], ".") or @IsSym(m.Body[j - 1], "@") or @IsSym(m.Body[j - 1], "::"))
                bool done = false
                if (@IsName(b) and not member) {
                    string text = @Text(b)
                    number p = 0
                    while (p < len(m.Params) and not done) {
                        if (m.Params[p] == text) {
                            bool expr = m.Kinds[p] == "expr"
                            if (expr) {
                                push(body, @Made(TokenModule.TokenKind::LeftParen, "(", t))
                            }
                            for (TokenModule.Token a in args[p]) {
                                push(body, a)
                            }
                            if (expr) {
                                push(body, @Made(TokenModule.TokenKind::RightParen, ")", t))
                            }
                            done = true
                        }
                        p += 1
                    }
                    if (not done and Table.contains(m.Locals, text)) {
                        push(body, @Made(b.Kind, text .: "__" .: @Counter, t))
                        done = true
                    }
                }
                if (not done) {
                    push(body, @AtCall(b, t))
                }
                j += 1
            }
            if (m.IsExpression) {
                push(body, @Made(TokenModule.TokenKind::RightParen, ")", t))
            }
            for (TokenModule.Token e in @ExpandCalls(body, depth + 1)) {
                push(out, e)
            }
        }
        return out
    }
}

<<{
    !name = "Expand"
    !desc = "Expands the macros of a file: takes the declarations out of `tokens` and puts each call's expansion in its place (the array changes in place)."
    !return = "the source to read the tokens' text from now, and the macro errors (\"message at line:column\")"
}>>
export Expansion Expand(string source, array<TokenModule.Token> tokens) {
    Expander x = Expander { Source = source, Macros = array<Macro>(), Errors = array<string>(), Counter = 0 }
    << Fast path: no macro anywhere.
    bool any = false
    number i = 0
    << (Kind and length first: cutting the text of every token is slow.)
    while (i + 1 < len(tokens) and not any) {
        TokenModule.Token t = tokens[i]
        if (t.Kind == TokenModule.TokenKind::Identifier) {
            TokenModule.Token n = tokens[i + 1]
            any = (t.End - t.Start == 5 and x.Text(t) == "macro")
                or (n.Kind == TokenModule.TokenKind::LogicalOperator and n.End - n.Start == 1 and x.Text(n) == "!")
        }
        i += 1
    }
    if (not any) {
        return Expansion { Source = source, Errors = array<string>() }
    }
    array<TokenModule.Token> rest = array<TokenModule.Token>()
    i = 0
    while (i < len(tokens)) {
        TokenModule.Token t = tokens[i]
        bool startsLine = i == 0 or tokens[i - 1].Line != t.Line
        bool exported = x.IsWord(t, "export") and i + 1 < len(tokens) and x.IsWord(tokens[i + 1], "macro")
        number at = i
        if (exported) {
            at = i + 1
        }
        if (startsLine and x.IsWord(tokens[at], "macro") and at + 1 < len(tokens)
            and tokens[at + 1].Kind == TokenModule.TokenKind::Identifier) {
            i = x.Declaration(tokens, at, exported)
            continue
        }
        push(rest, t)
        i += 1
    }
    array<TokenModule.Token> out = x.ExpandCalls(rest, 0)
    << The caller's array now holds the expanded tokens.
    while (len(tokens) > 0) {
        pop(tokens)
    }
    for (TokenModule.Token t in out) {
        push(tokens, t)
    }
    return Expansion { Source = x.Source, Errors = x.Errors }
}
