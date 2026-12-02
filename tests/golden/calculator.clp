<< A tiny calculator: tokenizer + recursive-descent parser + evaluator.

link @clpp.text as Text

enum class Kind {
    Number,
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
    End
}

def Token {
    Kind Kind
    string Text
    float Value
}

def ParseError {
    string Message
    number Position
}



array<Token> Tokenize(string source) {
    array<Token> tokens = {}
    number i = 0
    while (i < len(source)) {
        string c = source[i]
        if (c == " ") {
            i += 1
            continue
        }
        if (Text.isNumber(c)) {
            number start = i
            while (i < len(source) and (Text.isNumber(source[i]) or source[i] == ".")) {
                i += 1
            }
            string digits = source[start .. i]
            push(tokens, Token { Kind = Kind::Number, Text = digits, Value = Text.toNumber(digits) })
            continue
        }
        Kind kind = Kind::End
        match (c) {
            "+" => kind = Kind::Plus
            "-" => kind = Kind::Minus
            "*" => kind = Kind::Star
            "/" => kind = Kind::Slash
            "(" => kind = Kind::LParen
            ")" => kind = Kind::RParen
            _ => report(ParseError { Message = `unexpected '${c}'`, Position = i })
        }
        push(tokens, Token { Kind = kind, Text = c })
        i += 1
    }
    push(tokens, Token { Kind = Kind::End, Text = "" })
    return tokens
}

def Parser {
    array<Token> Tokens
    number Pos

    Token Peek() {
        return @Tokens[@Pos]
    }

    Token Next() {
        Token t = @Tokens[@Pos]
        @Pos += 1
        return t
    }

    float Expression() {
        float value = @Term()
        while (@Peek().Kind == Kind::Plus or @Peek().Kind == Kind::Minus) {
            Token op = @Next()
            float right = @Term()
            if (op.Kind == Kind::Plus) {
                value += right
            } else {
                value -= right
            }
        }
        return value
    }

    float Term() {
        float value = @Factor()
        while (@Peek().Kind == Kind::Star or @Peek().Kind == Kind::Slash) {
            Token op = @Next()
            float right = @Factor()
            if (op.Kind == Kind::Star) {
                value *= right
            } else {
                if (right == 0.0) {
                    report(ParseError { Message = "division by zero", Position = @Pos })
                }
                value /= right
            }
        }
        return value
    }

    float Factor() {
        Token t = @Next()
        match (t.Kind) {
            Kind::Number => return t.Value
            Kind::Minus => return -@Factor()
            Kind::LParen => {
                float inner = @Expression()
                if (@Next().Kind != Kind::RParen) {
                    report(ParseError { Message = "expected ')'", Position = @Pos })
                }
                return inner
            }
            _ => report(ParseError { Message = `unexpected '${t.Text}'`, Position = @Pos })
        }
        return 0.0
    }
}

string Evaluate(string source) {
    try {
        Parser parser = { Tokens = Tokenize(source) }
        float result = parser.Expression()
        if (parser.Peek().Kind != Kind::End) {
            report(ParseError { Message = "trailing input", Position = parser.Pos })
        }
        return `${source} = ${result}`
    } catch (ParseError e) {
        return `${source} -> error at ${e.Position}: ${e.Message}`
    }
}

for (string line in array<string>("1 + 2 * 3", "(1 + 2) * 3", "10 / 4", "-3 * -(2 + 1)", "2 * (3 + 4", "8 / (4 - 4)", "7 $ 2", "1.5 * 4", "3 3")) {
    post(Evaluate(line))
}
