<< Macros: `macro swap(name a, name b) { ... }` and `swap!(x, y)`.
<<
<< A pass over the tokens, before the parser: declarations are taken out and
<< every call becomes the macro's body with the arguments put in, so the
<< parser, the checker and the code generator only see ordinary code. Mirrors
<< bootstrap/runtime/macros.rs (same rules, same messages).
<<
<< Tokens here have no text of their own (it is cut from the source), so the
<< text of new tokens (renamed locals, the parentheses and ';' an expansion
<< adds) is appended to the source; Expand returns that longer source. The
<< source of a linked file whose macros are used is appended the same way.
<<
<< `export macro` in a linked file is called as `Alias.name!(...)`; `!derive`
<< above a def puts the body of `macro Name(def T)` at the end of the def,
<< with `fields!(T, f) { ... }` once per field and `nameof!(...)` as text.

link "../lexer/token.clp" as TokenModule
link "../lexer/lexer.clp" as Lexing
link @clpp.text as Text
link @clpp.table as Table
link @clpp.fs as Fs
link @clpp.env as Env

const array<string> PARAM_KINDS = array<string>("expr", "name", "type", "block", "def")

<< Words that may come between `!derive(...)` and its `def`.
const array<string> DEF_MODIFIERS = array<string>("export", "value", "final", "abstract")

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
    << `export macro`: other files may call it.
    bool Exported;
}

<< `a/b/../c` -> `a/c`, `./x` -> `x` (Fs refuses `..`).
string Normalize(string path) {
    array<string> parts = array<string>()
    for (string part in Text.split(path, "/")) {
        if (part == "..") {
            if (len(parts) > 0 and parts[len(parts) - 1] != "..") {
                pop(parts)
            } else {
                push(parts, part)
            }
        } else if (part != "." and part != "") {
            push(parts, part)
        }
    }
    string joined = Text.join(parts, "/")
    if (Text.startsWith(path, "/")) {
        joined = "/" .: joined
    }
    return joined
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
    << While a `!derive` writes members: the def's name and fields.
    bool InDef;
    TokenModule.Token DefName;
    array<TokenModule.Token> DefFields;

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
            IsExpression = false, Locals = array<string>(), Breaks = array<bool>(), Exported = exported
        }
        number k = open + 1
        while (k < close) {
            TokenModule.Token kind = tokens[k]
            if (k + 1 >= close or tokens[k + 1].Kind != TokenModule.TokenKind::Identifier) {
                @Error(kind, "a macro parameter is a kind and a name, for example: expr " .: @Text(kind))
                return @SkipLine(tokens, close)
            }
            if (not Table.contains(PARAM_KINDS, @Text(kind))) {
                @Error(kind, "unknown macro parameter kind '" .: @Text(kind) .: "' (expr, name, type, block or def)")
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
        if (len(m.Kinds) > 1 and Table.contains(m.Kinds, "def")) {
            @Error(nameToken, "a def parameter must be the only one: macro " .: name .: "(def T) { ... }")
            return @SkipLine(tokens, close)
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
            if (Table.contains(m.Kinds, "def")) {
                @Error(tokens[after], "macro " .: name .: "(def ...) writes members: give it a { } body")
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
        if (@Find(name) >= 0) {
            @Error(nameToken, "macro " .: name .: "! is declared twice")
        } else {
            push(@Macros, m)
        }
        return end
    }

    << The macros of the file at `path`, as `Alias.name`, added to @Macros.
    << Its source goes at the end of @Source, so its tokens keep their text;
    << calls of each other in their bodies become the one token `Alias.name`.
    void Load(string path, string alias) {
        string source = ""
        array<TokenModule.Token> lexed = array<TokenModule.Token>()
        try {
            source = Fs.read(path)
            lexed = Lexing.Lex(source)
        } catch (error) {
            return
        }
        number offset = len(@Source) + 1
        @Source = @Source .: " " .: source
        array<TokenModule.Token> tokens = array<TokenModule.Token>()
        for (TokenModule.Token t in lexed) {
            push(tokens, TokenModule.Token { Kind = t.Kind, Start = t.Start + offset, End = t.End + offset, Line = t.Line, Column = t.Column })
        }
        << Its own errors are reported when that file is checked.
        array<Macro> saved = @Macros
        array<string> savedErrors = @Errors
        @Macros = array<Macro>()
        @Errors = array<string>()
        @Collect(tokens)
        array<Macro> found = @Macros
        @Macros = saved
        @Errors = savedErrors
        array<string> own = array<string>()
        for (Macro m in found) {
            push(own, m.Name)
        }
        for (Macro m in found) {
            number j = 0
            while (j < len(m.Body)) {
                TokenModule.Token b = m.Body[j]
                if (b.Kind == TokenModule.TokenKind::Identifier and Table.contains(own, @Text(b)) and j + 1 < len(m.Body)
                    and @IsSym(m.Body[j + 1], "!") and (j == 0 or not @IsSym(m.Body[j - 1], "."))) {
                    m.Body[j] = @Made(TokenModule.TokenKind::Identifier, alias .: "." .: @Text(b), b)
                }
                j += 1
            }
            m.Name = alias .: "." .: m.Name
            push(@Macros, m)
        }
    }

    << The macros of the files `tokens` links, for the aliases in `wanted`.
    void Linked(array<TokenModule.Token> tokens, array<string> wanted, string path) {
        if (len(wanted) == 0) {
            return
        }
        string clean = Text.replace(path, "\\", "/")
        string directory = ""
        if (Text.lastIndexOf(clean, "/") >= 0) {
            directory = clean[0 .. Text.lastIndexOf(clean, "/")]
        }
        number i = 0
        while (i < len(tokens)) {
            if (not @IsWord(tokens[i], "link") or (i > 0 and tokens[i - 1].Line == tokens[i].Line)) {
                i += 1
                continue
            }
            string file = ""
            number next = i + 2
            if (i + 1 < len(tokens) and tokens[i + 1].Kind == TokenModule.TokenKind::StringLiteral) {
                string target = Text.replace(Text.replace(@Text(tokens[i + 1]), "\"", ""), "'", "")
                file = target
                if (directory != "") {
                    file = directory .: "/" .: target
                }
                file = Normalize(file)
            } else if (i + 4 < len(tokens) and @IsSym(tokens[i + 1], "@") and @IsWord(tokens[i + 2], "clpp") and @IsSym(tokens[i + 3], ".")
                and tokens[i + 4].Kind == TokenModule.TokenKind::Identifier) {
                string std = Text.replace(Env.get("CLPP_STD"), "\\", "/")
                if (std != "") {
                    file = std .: "/" .: @Text(tokens[i + 4]) .: ".clp"
                }
                next = i + 5
            }
            if (file != "" and next + 1 < len(tokens) and @IsWord(tokens[next], "as")
                and tokens[next + 1].Kind == TokenModule.TokenKind::Identifier and Table.contains(wanted, @Text(tokens[next + 1]))) {
                @Load(file, @Text(tokens[next + 1]))
            }
            i += 1
        }
    }

    << Takes the `macro` declarations out of `tokens` into @Macros; returns
    << the other tokens.
    array<TokenModule.Token> Collect(array<TokenModule.Token> tokens) {
        array<TokenModule.Token> rest = array<TokenModule.Token>()
        number i = 0
        while (i < len(tokens)) {
            TokenModule.Token t = tokens[i]
            bool startsLine = i == 0 or tokens[i - 1].Line != t.Line
            bool exported = @IsWord(t, "export") and i + 1 < len(tokens) and @IsWord(tokens[i + 1], "macro")
            number at = i
            if (exported) {
                at = i + 1
            }
            if (startsLine and @IsWord(tokens[at], "macro") and at + 1 < len(tokens)
                and tokens[at + 1].Kind == TokenModule.TokenKind::Identifier) {
                i = @Declaration(tokens, at, exported)
                continue
            }
            push(rest, t)
            i += 1
        }
        return rest
    }

    << `Alias.name!(` at `i`.
    bool Qualified(array<TokenModule.Token> tokens, number i) {
        return i + 4 < len(tokens) and tokens[i].Kind == TokenModule.TokenKind::Identifier and @IsSym(tokens[i + 1], ".")
            and tokens[i + 2].Kind == TokenModule.TokenKind::Identifier and @IsSym(tokens[i + 3], "!")
            and tokens[i + 3].Line == tokens[i].Line and @IsSym(tokens[i + 4], "(")
            and (i == 0 or not @IsSym(tokens[i - 1], "."))
    }

    << `!derive` at `i`.
    bool DeriveAt(array<TokenModule.Token> tokens, number i) {
        return i + 1 < len(tokens) and @IsSym(tokens[i], "!") and @IsWord(tokens[i + 1], "derive")
    }

    << The fields a def's body declares (not its methods, their parameters or
    << their locals).
    array<TokenModule.Token> FieldsOf(array<TokenModule.Token> body) {
        array<TokenModule.Token> out = array<TokenModule.Token>()
        number depth = 0
        number j = 0
        while (j < len(body)) {
            TokenModule.Token t = body[j]
            if (depth == 0 and @Declares(body, j) and not (j + 1 < len(body) and @IsSym(body[j + 1], "("))) {
                push(out, t)
            }
            if (@Opens(t)) {
                depth += 1
            } else if (@Closes(t)) {
                depth -= 1
            }
            j += 1
        }
        return out
    }

    << One expansion of `m` at `call` (Writer in macros.rs): the parameters
    << replaced by `args`, the locals renamed and, in a def macro (@InDef),
    << `fields!` and `nameof!` worked out.
    array<TokenModule.Token> Write(Macro m, array<array<TokenModule.Token>> args, TokenModule.Token call) {
        array<TokenModule.Token> out = array<TokenModule.Token>()
        if (m.IsExpression) {
            push(out, @Made(TokenModule.TokenKind::LeftParen, "(", call))
        }
        @Part(m, args, call, 0, len(m.Body), "", call, out)
        if (m.IsExpression) {
            push(out, @Made(TokenModule.TokenKind::RightParen, ")", call))
        }
        return out
    }

    << Body tokens `from` to `to`; `fieldName` is the loop name of the
    << `fields!` they are in ("" outside) and `field` the field it stands for.
    void Part(Macro m, array<array<TokenModule.Token>> args, TokenModule.Token call, number from, number to,
        string fieldName, TokenModule.Token field, array<TokenModule.Token> out) {
        number j = from
        while (j < to) {
            TokenModule.Token b = m.Body[j]
            if (m.Breaks[j]) {
                push(out, @Made(TokenModule.TokenKind::Semicolon, ";", call))
            }
            if (@InDef and (@IsWord(b, "fields") or @IsWord(b, "nameof")) and j + 2 < len(m.Body)
                and @IsSym(m.Body[j + 1], "!") and @IsSym(m.Body[j + 2], "(")) {
                string defParam = m.Params[0]
                number close = @Matching(m.Body, j + 2)
                if (close >= to) {
                    close = -1
                }
                array<TokenModule.Token> inner = array<TokenModule.Token>()
                if (close >= 0) {
                    number k = j + 3
                    while (k < close) {
                        push(inner, m.Body[k])
                        k += 1
                    }
                }
                number after = to
                if (close >= 0) {
                    after = close + 1
                }
                if (@IsWord(b, "nameof")) {
                    string named = ""
                    if (len(inner) == 1 and inner[0].Kind == TokenModule.TokenKind::Identifier and @Text(inner[0]) == defParam) {
                        named = @Text(@DefName)
                    } else if (len(inner) == 1 and fieldName != "" and inner[0].Kind == TokenModule.TokenKind::Identifier and @Text(inner[0]) == fieldName) {
                        named = @Text(field)
                    }
                    if (named != "") {
                        push(out, @Made(TokenModule.TokenKind::StringLiteral, "\"" .: named .: "\"", call))
                    } else {
                        @Error(call, "nameof!(...) takes " .: defParam .: " or the name of a fields! loop")
                    }
                    j = after
                    continue
                }
                << fields!(T, f) { ... }: the block once per field.
                number open = -1
                number end = -1
                if (close >= 0 and close + 1 < len(m.Body) and @IsSym(m.Body[close + 1], "{")) {
                    open = close + 1
                    end = @Matching(m.Body, open)
                }
                bool shaped = len(inner) == 3 and inner[0].Kind == TokenModule.TokenKind::Identifier and @Text(inner[0]) == defParam
                    and @IsSym(inner[1], ",") and inner[2].Kind == TokenModule.TokenKind::Identifier
                if (shaped and end >= 0 and end < to) {
                    string loopName = @Text(inner[2])
                    for (TokenModule.Token f in @DefFields) {
                        push(out, @Made(TokenModule.TokenKind::Semicolon, ";", call))
                        @Part(m, args, call, open + 1, end, loopName, f, out)
                    }
                    push(out, @Made(TokenModule.TokenKind::Semicolon, ";", call))
                    j = end + 1
                } else {
                    @Error(call, "write fields!(" .: defParam .: ", field) { ... }: the block is repeated for each field of the def")
                    j = after
                }
                continue
            }
            bool member = j > 0 and (@IsSym(m.Body[j - 1], ".") or @IsSym(m.Body[j - 1], "@") or @IsSym(m.Body[j - 1], "::"))
            bool done = false
            if (@IsName(b)) {
                string text = @Text(b)
                << The loop name of `fields!` stands for the field, also as a
                << member (`@f`, `other.f`).
                if (fieldName != "" and text == fieldName) {
                    push(out, @AtCall(field, call))
                    done = true
                }
                number p = 0
                while (not member and p < len(m.Params) and not done) {
                    if (m.Params[p] == text) {
                        bool expr = m.Kinds[p] == "expr"
                        if (expr) {
                            push(out, @Made(TokenModule.TokenKind::LeftParen, "(", call))
                        }
                        for (TokenModule.Token a in args[p]) {
                            push(out, a)
                        }
                        if (expr) {
                            push(out, @Made(TokenModule.TokenKind::RightParen, ")", call))
                        }
                        done = true
                    }
                    p += 1
                }
                if (not member and not done and Table.contains(m.Locals, text)) {
                    push(out, @Made(b.Kind, text .: "__" .: @Counter, call))
                    done = true
                }
            }
            if (not done) {
                push(out, @AtCall(b, call))
            }
            j += 1
        }
    }

    << `!derive(Name, ...)` above a def: the body of each macro (one `def`
    << parameter) goes at the end of the def's body, for that def.
    array<TokenModule.Token> Derive(array<TokenModule.Token> tokens) {
        bool any = false
        number i = 0
        while (i < len(tokens) and not any) {
            any = @DeriveAt(tokens, i)
            i += 1
        }
        if (not any) {
            return tokens
        }
        string usage = "write !derive(Name, ...) with the names of macros that take a def"
        array<TokenModule.Token> out = array<TokenModule.Token>()
        << The macros of the last `!derive`, each with its name token.
        array<string> pending = array<string>()
        array<TokenModule.Token> pendingAt = array<TokenModule.Token>()
        i = 0
        while (i < len(tokens)) {
            TokenModule.Token t = tokens[i]
            bool startsLine = i == 0 or tokens[i - 1].Line != t.Line
            if (startsLine and @DeriveAt(tokens, i)) {
                number close = -1
                if (i + 2 < len(tokens) and @IsSym(tokens[i + 2], "(")) {
                    close = @Matching(tokens, i + 2)
                }
                if (close < 0) {
                    @Error(t, usage)
                    i += 2
                    continue
                }
                number k = i + 3
                bool fine = close > k
                while (k < close and fine) {
                    TokenModule.Token first = tokens[k]
                    if (first.Kind != TokenModule.TokenKind::Identifier) {
                        fine = false
                        break
                    }
                    if (@IsSym(tokens[k + 1], ".") and k + 2 < close and tokens[k + 2].Kind == TokenModule.TokenKind::Identifier) {
                        push(pending, @Text(first) .: "." .: @Text(tokens[k + 2]))
                        k += 3
                    } else {
                        push(pending, @Text(first))
                        k += 1
                    }
                    push(pendingAt, first)
                    if (k < close) {
                        if (@IsSym(tokens[k], ",") and k + 1 < close) {
                            k += 1
                        } else {
                            fine = false
                        }
                    }
                }
                if (not fine) {
                    @Error(t, usage)
                    pending = array<string>()
                    pendingAt = array<TokenModule.Token>()
                }
                i = close + 1
                continue
            }
            if (len(pending) > 0 and startsLine and not (@IsSym(t, "!") or (@IsName(t) and (Table.contains(DEF_MODIFIERS, @Text(t)) or @Text(t) == "def")))) {
                @Error(pendingAt[0], "!derive(...) must be followed by a def")
                pending = array<string>()
                pendingAt = array<TokenModule.Token>()
            }
            if (len(pending) > 0 and @IsWord(t, "def") and i + 1 < len(tokens) and tokens[i + 1].Kind == TokenModule.TokenKind::Identifier) {
                TokenModule.Token name = tokens[i + 1]
                number open = i + 2
                while (open < len(tokens) and not @IsSym(tokens[open], "{")) {
                    open += 1
                }
                number end = -1
                if (open < len(tokens)) {
                    end = @Matching(tokens, open)
                }
                if (end >= 0) {
                    array<TokenModule.Token> body = array<TokenModule.Token>()
                    number b = open + 1
                    while (b < end) {
                        push(body, tokens[b])
                        b += 1
                    }
                    number c = i
                    while (c < end) {
                        push(out, tokens[c])
                        c += 1
                    }
                    array<array<TokenModule.Token>> args = array<array<TokenModule.Token>>(array<TokenModule.Token>(name))
                    number p = 0
                    while (p < len(pending)) {
                        string macroName = pending[p]
                        TokenModule.Token at = pendingAt[p]
                        p += 1
                        number found = @Find(macroName)
                        string problem = ""
                        if (found < 0) {
                            problem = "unknown macro '" .: macroName .: "' in !derive: declare it with macro " .: macroName .: "(def T) { ... }"
                        } else if (not (len(@Macros[found].Kinds) == 1 and @Macros[found].Kinds[0] == "def")) {
                            problem = "!derive needs a macro with one def parameter: macro " .: macroName .: "(def T) { ... }"
                        } else if (Text.contains(macroName, ".") and not @Macros[found].Exported) {
                            problem = "macro " .: macroName .: " is not exported: write export macro in its file"
                        }
                        if (problem != "") {
                            @Error(at, problem)
                            continue
                        }
                        @Counter += 1
                        @InDef = true
                        @DefName = name
                        @DefFields = @FieldsOf(body)
                        push(out, @Made(TokenModule.TokenKind::Semicolon, ";", at))
                        for (TokenModule.Token e in @Write(@Macros[found], args, at)) {
                            push(out, e)
                        }
                        push(out, @Made(TokenModule.TokenKind::Semicolon, ";", at))
                        @InDef = false
                    }
                    pending = array<string>()
                    pendingAt = array<TokenModule.Token>()
                    push(out, tokens[end])
                    i = end + 1
                    continue
                }
            }
            push(out, t)
            i += 1
        }
        if (len(pendingAt) > 0) {
            @Error(pendingAt[0], "!derive(...) must be followed by a def")
        }
        return out
    }

    array<TokenModule.Token> ExpandCalls(array<TokenModule.Token> tokens, number depth) {
        array<TokenModule.Token> out = array<TokenModule.Token>()
        number i = 0
        while (i < len(tokens)) {
            TokenModule.Token t = tokens[i]
            bool qualified = @Qualified(tokens, i)
            << `bang` is the index of the `!`.
            number bang = i + 1
            string name = ""
            if (qualified) {
                bang = i + 3
                name = @Text(t) .: "." .: @Text(tokens[i + 2])
            }
            bool isCall = qualified or (t.Kind == TokenModule.TokenKind::Identifier and i + 1 < len(tokens) and @IsSym(tokens[i + 1], "!")
                and tokens[i + 1].Line == t.Line and (i == 0 or not @IsSym(tokens[i - 1], ".")))
            bool paren = bang + 1 < len(tokens) and @IsSym(tokens[bang + 1], "(")
            number found = -1
            if (isCall) {
                if (not qualified) {
                    name = @Text(t)
                }
                found = @Find(name)
            }
            if (not isCall or (found < 0 and not paren)) {
                push(out, t)
                i += 1
                continue
            }
            number open = bang + 1
            if (not paren) {
                @Error(t, name .: "! needs its arguments in parentheses: " .: name .: "!(...)")
                i = bang + 1
                continue
            }
            number close = @Matching(tokens, open)
            if (close < 0) {
                @Error(t, "'(' of " .: name .: "! is never closed")
                return out
            }
            if (found < 0) {
                if (qualified) {
                    @Error(t, "unknown macro '" .: name .: "!': " .: @Text(t) .: " must be a file linked as " .: @Text(t) .: " with export macro " .: @Text(tokens[i + 2]))
                } else if (name == "fields" or name == "nameof") {
                    @Error(t, name .: "!(...) can only be used in a macro with a def parameter")
                } else {
                    @Error(t, "unknown macro '" .: name .: "!': declare it with macro " .: name .: "(...) { ... }")
                }
                i = close + 1
                continue
            }
            Macro m = @Macros[found]
            if (qualified and not m.Exported) {
                @Error(t, "macro " .: name .: "! is not exported: write export macro " .: @Text(tokens[i + 2]) .: " in " .: @Text(t) .: "'s file")
                i = close + 1
                continue
            }
            if (len(m.Kinds) == 1 and m.Kinds[0] == "def") {
                @Error(t, name .: "! takes a def: write !derive(" .: name .: ") on the line above a def")
                i = close + 1
                continue
            }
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
            array<TokenModule.Token> body = @Write(m, args, t)
            for (TokenModule.Token e in @ExpandCalls(body, depth + 1)) {
                push(out, e)
            }
        }
        return out
    }
}

<<{
    !name = "Expand"
    !desc = "Expands the macros of a file: takes the declarations out of `tokens` and puts each call's expansion in its place (the array changes in place). Macros of linked files are not found: use ExpandFile."
    !return = "the source to read the tokens' text from now, and the macro errors (\"message at line:column\")"
}>>
export Expansion Expand(string source, array<TokenModule.Token> tokens) {
    return ExpandFile("", source, tokens)
}

<<{
    !name = "ExpandFile"
    !desc = "Expand for the file at `path`: `Alias.name!(...)` and `!derive(Alias.name)` find the exported macros of the files it links."
    !return = "the source to read the tokens' text from now, and the macro errors (\"message at line:column\")"
}>>
export Expansion ExpandFile(string path, string source, array<TokenModule.Token> tokens) {
    TokenModule.Token none = TokenModule.Token { Kind = TokenModule.TokenKind::Identifier, Start = 0, End = 0, Line = 0, Column = 0 }
    Expander x = Expander {
        Source = source, Macros = array<Macro>(), Errors = array<string>(), Counter = 0,
        InDef = false, DefName = none, DefFields = array<TokenModule.Token>()
    }
    << Fast path: no macro anywhere.
    bool any = false
    number i = 0
    << (Kind and length first: cutting the text of every token is slow.)
    while (i + 1 < len(tokens) and not any) {
        TokenModule.Token t = tokens[i]
        TokenModule.Token n = tokens[i + 1]
        if (t.Kind == TokenModule.TokenKind::Identifier) {
            any = (t.End - t.Start == 5 and x.Text(t) == "macro")
                or (n.Kind == TokenModule.TokenKind::LogicalOperator and n.End - n.Start == 1 and x.Text(n) == "!")
        } else if (t.Kind == TokenModule.TokenKind::LogicalOperator and t.End - t.Start == 1) {
            any = n.End - n.Start == 6 and x.DeriveAt(tokens, i)
        }
        i += 1
    }
    if (not any) {
        return Expansion { Source = source, Errors = array<string>() }
    }
    array<TokenModule.Token> rest = x.Collect(tokens)
    << Linked files are read only for the aliases used as `Alias.name!(` or
    << in `!derive(Alias.name)`.
    array<string> wanted = array<string>()
    i = 0
    while (i < len(rest)) {
        if (x.Qualified(rest, i) and not Table.contains(wanted, x.Text(rest[i]))) {
            push(wanted, x.Text(rest[i]))
        }
        if (i + 2 < len(rest) and x.DeriveAt(rest, i) and x.IsSym(rest[i + 2], "(")) {
            number close = x.Matching(rest, i + 2)
            number k = i + 3
            while (close >= 0 and k < close) {
                if (rest[k].Kind == TokenModule.TokenKind::Identifier and x.IsSym(rest[k + 1], ".") and not Table.contains(wanted, x.Text(rest[k]))) {
                    push(wanted, x.Text(rest[k]))
                }
                k += 1
            }
        }
        i += 1
    }
    x.Linked(rest, wanted, path)
    array<TokenModule.Token> out = x.ExpandCalls(x.Derive(rest), 0)
    << The caller's array now holds the expanded tokens.
    while (len(tokens) > 0) {
        pop(tokens)
    }
    for (TokenModule.Token t in out) {
        push(tokens, t)
    }
    return Expansion { Source = x.Source, Errors = x.Errors }
}
