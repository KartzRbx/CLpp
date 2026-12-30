//! Parser for the stage-0 interpreter.
//!
//! Follows the same rules as `src/parser/parser.clp`: semicolons are optional
//! (a line break ends a statement), calls/indexing only continue an expression
//! on the same line, and `Type name` on one line starts a declaration.

use crate::ast::*;
use crate::lex::{Tk, Token};
use std::cell::Cell;
use std::rc::Rc;

pub struct Parser<'a> {
    toks: Vec<Token>,
    pos: usize,
    file: &'a str,
    /// `template<typename T>` read before the next function.
    template: Vec<String>,
    /// The def being read was written `value def`.
    next_is_value: bool,
    next_is_extern: bool,
    /// Syntax errors already reported; parsing went on after each one.
    errors: Vec<String>,
    /// Attributes read before the next function or method.
    attrs: Vec<(String, Option<String>)>,
    /// Where the first of them was written (line, column).
    attr_at: (usize, usize),
}

/// `!deprecated`, `!mustuse`, `!test`: written on the line above a function
/// or method.
pub const ATTRIBUTES: &[&str] = &["deprecated", "mustuse", "test"];

/// At most this many syntax errors are collected from one file.
const MAX_SYNTAX_ERRORS: usize = 20;

type PResult<T> = Result<T, String>;

const STATEMENT_WORDS: &[&str] = &[
    "if", "else", "while", "do", "for", "guard", "try", "catch", "break", "continue", "return",
    "link", "export", "def", "enum", "const", "auto", "match", "func", "defer", "extern",
];
/// Keywords of src/lexer/lexer.clp (types are reported separately).
const NAME_KEYWORDS: &[&str] = &[
    "and", "as", "auto", "break", "catch", "class", "comptime", "const", "continue", "def", "defer", "do", "else", "enum", "export", "extern",
    "false", "for", "func", "guard", "if", "in", "link", "match", "not", "null", "or", "post", "private", "public",
    "report", "return", "shl", "shr", "template", "true", "try", "typename", "typeof", "warn", "while",
];
/// `lives`, `hero.Pos`: the path `typeof(...)` names; None for other expressions.
pub fn typeof_path(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::Member(base, field) => Some(format!("{}.{}", typeof_path(base)?, field)),
        _ => None,
    }
}

const OPERATOR_WORDS: &[&str] = &["and", "or", "not", "in", "shl", "shr", "as", "true", "false", "null"];

thread_local! {
    /// The next `EmptyLiteral::order`.
    static EMPTIES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The next `Site::order`.
    static SITES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn parse(tokens: Vec<Token>, file: &str, default_name: &str) -> PResult<Program> {
    let (program, mut errors) = parse_all(tokens, file, default_name);
    if errors.is_empty() {
        Ok(program)
    } else {
        Err(errors.remove(0))
    }
}

/// Parses the whole file, going on after a syntax error at the next statement:
/// the program (without the broken statements) and every error, in order.
pub fn parse_all(tokens: Vec<Token>, file: &str, default_name: &str) -> (Program, Vec<String>) {
    // Macros are expanded first: the parser only sees ordinary code.
    let (tokens, macro_errors) = crate::macros::expand(tokens, file);
    let mut parser = Parser { toks: tokens, pos: 0, file, template: Vec::new(), next_is_value: false, next_is_extern: false, errors: Vec::new(), attrs: Vec::new(), attr_at: (0, 0) };
    let program = match parser.program(default_name) {
        Ok(p) => p,
        Err(e) => {
            parser.errors.push(e);
            Program { module_name: default_name.to_string(), items: Vec::new(), styles: Vec::new() }
        }
    };
    let mut errors = macro_errors;
    errors.extend(parser.errors);
    errors.dedup();
    errors.truncate(MAX_SYNTAX_ERRORS);
    (program, errors)
}

impl<'a> Parser<'a> {
    // ---------------------------------------------------------------- helpers

    fn tok(&self) -> &Token {
        &self.toks[self.pos]
    }

    fn at(&self, i: usize) -> &Token {
        &self.toks[i.min(self.toks.len() - 1)]
    }

    fn at_end(&self) -> bool {
        self.tok().kind == Tk::Eof
    }

    fn is_sym_at(&self, i: usize, s: &str) -> bool {
        let t = self.at(i);
        t.kind == Tk::Sym && t.text == s
    }

    fn is_word_at(&self, i: usize, s: &str) -> bool {
        let t = self.at(i);
        t.kind == Tk::Ident && t.text == s
    }

    fn is_sym(&self, s: &str) -> bool {
        self.is_sym_at(self.pos, s)
    }

    fn is_word(&self, s: &str) -> bool {
        self.is_word_at(self.pos, s)
    }

    fn eat_sym(&mut self, s: &str) -> bool {
        if self.is_sym(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_word(&mut self, s: &str) -> bool {
        if self.is_word(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn error<T>(&self, message: &str) -> PResult<T> {
        let t = self.tok();
        let found = if t.kind == Tk::Eof { "end of file".to_string() } else { format!("'{}'", t.text) };
        Err(format!("{}:{}:{}: {} (found {})", self.file, t.line, t.column, message, found))
    }

    fn expect_sym(&mut self, s: &str) -> PResult<()> {
        if self.eat_sym(s) {
            Ok(())
        } else {
            self.error(&format!("expected '{}'", s))
        }
    }

    fn expect_word(&mut self, s: &str) -> PResult<()> {
        if self.eat_word(s) {
            Ok(())
        } else {
            self.error(&format!("expected '{}'", s))
        }
    }

    fn expect_ident(&mut self, what: &str) -> PResult<String> {
        if self.tok().kind == Tk::Ident {
            let text = self.tok().text.clone();
            self.pos += 1;
            Ok(text)
        } else {
            self.error(&format!("expected {}", what))
        }
    }

    fn here(&self) -> Pos {
        Pos { line: self.tok().line, col: self.tok().column }
    }

    fn ident_at(&mut self, what: &str) -> PResult<(String, Pos)> {
        let pos = self.here();
        // Built-in type names cannot be names: `string number = ...` is
        // rejected by the self-hosted compiler too.
        if matches!(self.tok().text.as_str(), "number" | "float" | "string" | "bool" | "void") && self.tok().kind == Tk::Ident {
            return self.error(&format!("'{}' is a type and cannot be used as a {}", self.tok().text, what));
        }
        // The keywords of the self-hosted lexer (src/lexer/lexer.clp) are not
        // names there either: `bool defer` or `Node link` must fail here too.
        if NAME_KEYWORDS.contains(&self.tok().text.as_str()) && self.tok().kind == Tk::Ident {
            return self.error(&format!("'{}' is a keyword and cannot be used as a {}", self.tok().text, what));
        }
        Ok((self.expect_ident(what)?, pos))
    }

    fn same_line(&self) -> bool {
        self.pos > 0 && self.tok().line == self.toks[self.pos - 1].line
    }

    fn terminator(&mut self, what: &str) -> PResult<()> {
        if self.eat_sym(";") {
            return Ok(());
        }
        if self.at_end() || self.is_sym("}") || !self.same_line() {
            return Ok(());
        }
        self.error(&format!("expected ';' or line break after {}", what))
    }

    // ---------------------------------------------------------------- module

    fn program(&mut self, default_name: &str) -> PResult<Program> {
        let mut module_name = default_name.to_string();
        if self.is_sym("!") && self.is_word_at(self.pos + 1, "as") {
            self.pos += 2;
            module_name = self.expect_ident("module name after '!as'")?;
            self.eat_sym(";");
        }
        // `!style functions=camelCase, variables=UPPER_SNAKE_CASE`: naming
        // conventions the checker warns about (same rules as src/checker/naming.clp).
        let mut styles: Vec<(String, String)> = Vec::new();
        while self.is_sym("!") && self.is_word_at(self.pos + 1, "style") {
            let line = self.tok().line;
            self.pos += 2;
            while !self.at_end() && self.tok().line == line {
                let target = self.expect_ident("naming target")?;
                if !matches!(target.as_str(), "functions" | "variables" | "parameters") {
                    return self.error(&format!("unknown naming target '{}'; expected functions, variables, or parameters", target));
                }
                self.expect_sym("=")?;
                let convention = self.expect_ident("naming convention")?;
                if !matches!(convention.as_str(), "UPPERCASE" | "camelCase" | "PascalCase" | "UPPER_SNAKE_CASE") {
                    return self.error(&format!(
                        "unknown naming convention '{}'; expected UPPERCASE, camelCase, PascalCase, or UPPER_SNAKE_CASE",
                        convention
                    ));
                }
                if styles.iter().any(|(t, _)| *t == target) {
                    return self.error(&format!("duplicate naming target '{}'", target));
                }
                styles.push((target, convention));
                if !self.eat_sym(",") {
                    break;
                }
            }
            self.eat_sym(";");
        }

        let mut items = Vec::new();
        while !self.at_end() {
            if self.eat_sym(";") {
                continue;
            }
            let start = self.pos;
            match self.item() {
                Ok(item) => items.push(item),
                Err(e) => {
                    self.recover(e, start, false)?;
                }
            }
        }
        Ok(Program { module_name, items, styles })
    }

    /// `!deprecated("use Start")`, `!mustuse`, `!test` lines: kept in
    /// `self.attrs` for the function or method that follows.
    fn attributes(&mut self) -> PResult<()> {
        while self.is_sym("!") && self.at(self.pos + 1).kind == Tk::Ident && ATTRIBUTES.contains(&self.at(self.pos + 1).text.as_str()) {
            let name = self.at(self.pos + 1).text.clone();
            if self.attrs.is_empty() {
                self.attr_at = (self.tok().line, self.tok().column);
            }
            self.pos += 2;
            let mut text = None;
            if self.eat_sym("(") {
                if name != "deprecated" {
                    return self.error(&format!("!{} takes no text in parentheses", name));
                }
                if self.tok().kind != Tk::Str {
                    return self.error("expected the reason in quotes: !deprecated(\"use Start instead\")");
                }
                text = Some(self.tok().text.clone());
                self.pos += 1;
                self.expect_sym(")")?;
            }
            self.eat_sym(";");
            self.attrs.push((name, text));
        }
        Ok(())
    }

    /// Attributes that no function or method took.
    fn unused_attributes(&mut self) -> PResult<()> {
        match self.attrs.first() {
            Some((name, _)) => {
                let message = format!("{}:{}:{}: !{} must be written above a function or a method", self.file, self.attr_at.0, self.attr_at.1, name);
                self.attrs.clear();
                Err(message)
            }
            None => Ok(()),
        }
    }

    fn item(&mut self) -> PResult<Item> {
        self.attrs.clear();
        self.attributes()?;
        let item = self.item_without_attributes()?;
        self.unused_attributes()?;
        Ok(item)
    }

    fn item_without_attributes(&mut self) -> PResult<Item> {
        let line = self.tok().line;
        if self.eat_word("link") {
            if self.eat_sym("@") {
                let mut name = format!("@{}", self.expect_ident("standard module name after '@'")?);
                while self.eat_sym(".") {
                    name.push('.');
                    name.push_str(&self.expect_ident("module name after '.'")?);
                }
                let mut pos = Pos { line, col: 1 };
                let alias = if self.eat_word("as") {
                    let (a, p) = self.ident_at("link alias")?;
                    pos = p;
                    Some(a)
                } else {
                    None
                };
                self.terminator("link")?;
                return Ok(Item::Link { path: name, alias, line, pos });
            }
            if self.tok().kind != Tk::Str {
                return self.error("expected quoted path after 'link'");
            }
            let path = self.tok().text.clone();
            self.pos += 1;
            let mut pos = Pos { line, col: 1 };
            let alias = if self.eat_word("as") {
                let (a, p) = self.ident_at("link alias")?;
                pos = p;
                Some(a)
            } else {
                None
            };
            self.terminator("link")?;
            return Ok(Item::Link { path, alias, line, pos });
        }

        let exported = self.eat_word("export");
        // `template<typename T> T First(array<T> values)`: type parameters only
        // matter to the type checker.
        self.template.clear();
        if self.eat_word("template") {
            self.template = self.type_params()?;
        }

        // `abstract def Shape { ... }`: a def that is only inherited from.
        // `final def Coin { ... }`: a def nothing may inherit from.
        if (self.is_word("abstract") || self.is_word("final")) && self.at(self.pos + 1).text == "def" {
            let is_abstract = self.is_word("abstract");
            self.pos += 2;
            return self.def_item(exported, is_abstract, !is_abstract);
        }
        // `value def Vec2 { ... }`: immutable, compared by its fields.
        if self.is_word("value") && self.at(self.pos + 1).text == "def" {
            self.pos += 2;
            self.next_is_value = true;
            return self.def_item(exported, false, false);
        }
        if (self.is_word("abstract") || self.is_word("final")) && matches!(self.at(self.pos + 1).text.as_str(), "abstract" | "final") {
            return self.error("a def cannot be both abstract (only a base) and final (never a base)");
        }
        if self.eat_word("def") {
            return self.def_item(exported, false, false);
        }
        if self.eat_word("enum") {
            self.expect_word("class")?;
            let (name, pos) = self.ident_at("enum name")?;
            self.expect_sym("{")?;
            let mut variants = Vec::new();
            while !self.is_sym("}") {
                if self.at_end() {
                    return self.error("expected '}' to close enum body");
                }
                if self.eat_sym(",") || self.eat_sym(";") {
                    continue;
                }
                let (vname, vpos) = self.ident_at("enum variant name")?;
                let fields = if self.eat_sym("(") {
                    let mut fs = Vec::new();
                    if !self.is_sym(")") {
                        loop {
                            let ty = self.type_name()?;
                            let (fname, fpos) = self.ident_at("field name in enum variant")?;
                            fs.push(FieldDecl {
                                name: fname,
                                ty,
                                default: None,
                                pos: fpos,
                                visibility: Visibility::Public,
                            });
                            if !self.eat_sym(",") {
                                break;
                            }
                        }
                    }
                    self.expect_sym(")")?;
                    fs
                } else {
                    Vec::new()
                };
                variants.push(EnumVariant { name: vname, fields, pos: vpos });
                if !self.eat_sym(",") {
                    break;
                }
            }
            self.expect_sym("}")?;
            self.eat_sym(";");
            return Ok(Item::Enum { decl: Rc::new(EnumDecl { name, variants, pos }), exported });
        }

        // `extern "c" i32 abs(i32 x)`: a function of a native library.
        // `extern def Point { i32 X; i32 Y }`: a def laid out as a C struct.
        if self.is_word("extern") && self.at(self.pos + 1).text == "def" {
            self.pos += 2;
            self.next_is_extern = true;
            return self.def_item(exported, false, true);
        }
        if self.eat_word("extern") {
            if self.tok().kind != Tk::Str {
                return self.error("expected the library name in quotes after 'extern', as in extern \"c\"");
            }
            let lib = self.tok().text.clone();
            self.pos += 1;
            let ret = self.type_name()?;
            let (name, pos) = self.ident_at("extern function name")?;
            self.expect_sym("(")?;
            let mut params = Vec::new();
            let mut param_types = Vec::new();
            if !self.is_sym(")") {
                loop {
                    param_types.push(self.type_name()?);
                    params.push(self.ident_at("parameter name")?.0);
                    if !self.eat_sym(",") {
                        break;
                    }
                }
            }
            self.expect_sym(")")?;
            if self.is_sym("{") {
                return self.error("an extern function has no body: its code is in the native library");
            }
            self.terminator("extern declaration")?;
            let end_line = self.toks[self.pos - 1].line;
            let decl = FnDecl { name, params, param_types, ret, body: Vec::new(), line, pos, end_line, visibility: Visibility::Public, type_params: Vec::new(), ext: Some(lib), attrs: std::mem::take(&mut self.attrs) };
            return Ok(Item::Function { decl: Rc::new(decl), exported });
        }

        let is_const = self.is_word("const");
        if is_const || self.is_word("auto") || self.looks_like_decl(self.pos) {
            if !is_const {
                // Could be a function: `Type Name(` or `auto Name(`.
                let save = self.pos;
                let ret = if self.eat_word("auto") {
                    TypeName { base: "auto".into(), args: Vec::new() }
                } else {
                    self.type_name()?
                };
                let (name, pos) = self.ident_at("declaration name")?;
                if self.is_sym("(") {
                    let decl = self.function_rest(name, ret, line, pos)?;
                    return Ok(Item::Function { decl, exported });
                }
                self.pos = save;
            }
            let stmt = self.var_decl()?;
            return Ok(Item::Global { stmt, exported });
        }

        if exported {
            return self.error("expected a declaration after 'export'");
        }
        if self.is_word("defer") {
            return self.error("'defer' runs when its block ends, so it belongs inside a function or a block { ... }, not at the top of a file");
        }
        Ok(Item::Stmt(self.statement()?))
    }

    /// `<T, U: Bound>` or `<typename T>`.
    fn type_params(&mut self) -> PResult<Vec<String>> {
        self.expect_sym("<")?;
        let mut names = Vec::new();
        loop {
            self.eat_word("typename");
            names.push(self.expect_ident("type parameter name")?);
            if self.eat_sym(":") {
                self.type_name()?;
            }
            if !self.eat_sym(",") {
                break;
            }
        }
        self.expect_sym(">")?;
        Ok(names)
    }

    fn def_item(&mut self, exported: bool, is_abstract: bool, is_final: bool) -> PResult<Item> {
        let (name, pos) = self.ident_at("type name after 'def'")?;
        let type_params = if self.is_sym("<") { self.type_params()? } else { Vec::new() };
        if self.eat_sym("=") {
            let shape = self.type_expr()?;
            self.terminator("type declaration")?;
            return Ok(Item::TypeAlias { name, exported, pos, shape });
        }
        let base = if self.eat_sym(":") { Some(self.type_name()?) } else { None };
        self.expect_sym("{")?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        // `!private` on its own line: the members after it are private until
        // `!public`. `!private number Pin` on one line: only that member.
        let mut section = Visibility::Public;
        while !self.is_sym("}") {
            if self.at_end() {
                return self.error("expected '}' to close def body");
            }
            if self.eat_sym(";") {
                continue;
            }
            self.attributes()?;
            let mut visibility = section;
            if self.is_sym("!") && matches!(self.at(self.pos + 1).text.as_str(), "private" | "public") && self.at(self.pos + 1).line == self.tok().line {
                let marker_line = self.tok().line;
                let word = self.at(self.pos + 1).text.clone();
                self.pos += 2;
                let chosen = if word == "private" { Visibility::Private } else { Visibility::Public };
                if self.is_sym("}") || self.tok().line != marker_line {
                    section = chosen;
                    continue;
                }
                visibility = chosen;
            } else if self.eat_word("public") {
                visibility = Visibility::Public;
            } else if self.eat_word("private") {
                visibility = Visibility::Private;
            }
            let line = self.tok().line;
            let ty = self.type_name()?;
            // `Vec2 operator +(Vec2 other) { ... }`: a method named after the operator.
            if self.is_word("operator") {
                let member_pos = self.here();
                self.pos += 1;
                let symbol = self.tok().text.clone();
                self.pos += 1;
                let unary = self.is_sym("(") && self.is_sym_at(self.pos + 1, ")");
                let Some(member) = operator_method(&symbol, unary) else {
                    return self.error("operators that a def can define: + - * / % == < and unary -");
                };
                let mut decl = self.function_rest(member.to_string(), ty, line, member_pos)?;
                Rc::get_mut(&mut decl).unwrap().visibility = visibility;
                methods.push(decl);
                continue;
            }
            let (member, member_pos) = self.ident_at("field or method name")?;
            if self.is_sym("(") {
                let mut decl = self.function_rest(member, ty, line, member_pos)?;
                Rc::get_mut(&mut decl).unwrap().visibility = visibility;
                methods.push(decl);
            } else {
                let default = if self.eat_sym("=") { Some(self.expr(0)?) } else { None };
                default.iter().for_each(|d| settle_declared(&ty, d));
                self.terminator("field")?;
                fields.push(FieldDecl { name: member, ty, default, pos: member_pos, visibility });
                self.unused_attributes()?;
            }
        }
        let end_line = self.tok().line;
        self.expect_sym("}")?;
        self.eat_sym(";");
        Ok(Item::Def { decl: Rc::new(DefDecl { name, base, type_params, pos, end_line, fields, methods, is_abstract, is_final, is_value: std::mem::take(&mut self.next_is_value), is_extern: std::mem::take(&mut self.next_is_extern) }), exported })
    }

    fn function_rest(&mut self, name: String, ret: TypeName, line: usize, pos: Pos) -> PResult<Rc<FnDecl>> {
        let attrs = std::mem::take(&mut self.attrs);
        self.expect_sym("(")?;
        let mut params = Vec::new();
        let mut param_types = Vec::new();
        if !self.is_sym(")") {
            loop {
                param_types.push(self.type_name()?);
                params.push(self.ident_at("parameter name")?.0);
                if !self.eat_sym(",") {
                    break;
                }
            }
        }
        self.expect_sym(")")?;
        let body = self.block()?;
        let end_line = self.toks[self.pos - 1].line;
        let type_params = std::mem::take(&mut self.template);
        Ok(Rc::new(FnDecl { name, params, param_types, ret, body, line, pos, end_line, visibility: Visibility::Public, type_params, ext: None, attrs }))
    }

    // ---------------------------------------------------------------- types

    fn is_type_token(&self, i: usize) -> bool {
        let t = self.at(i);
        t.kind == Tk::Ident || (t.kind == Tk::Sym && matches!(t.text.as_str(), "." | "," | "<" | ">"))
    }

    fn looks_like_decl(&self, i: usize) -> bool {
        let t = self.at(i);
        // `func handler = ...`: a variable that holds a function.
        if t.text == "func" && t.kind == Tk::Ident && self.at(i + 1).kind == Tk::Ident {
            return true;
        }
        // `func<number, string> pick = ...`: a typed function value.
        if t.text == "func" && t.kind == Tk::Ident && self.is_sym_at(i + 1, "<") {
            let mut depth = 0i32;
            let mut j = i + 1;
            loop {
                if !self.is_type_token(j) {
                    return false;
                }
                if self.is_sym_at(j, "<") {
                    depth += 1;
                } else if self.is_sym_at(j, ">") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }
            let name = self.at(j + 1);
            return name.kind == Tk::Ident && name.line == self.at(j).line;
        }
        // `typeof(lives) more = 4`: the closing ')' is followed by a name.
        if t.text == "typeof" && t.kind == Tk::Ident && self.is_sym_at(i + 1, "(") {
            let mut depth = 0i32;
            let mut j = i + 1;
            while !matches!(self.at(j).kind, Tk::Eof) {
                if self.is_sym_at(j, "(") {
                    depth += 1;
                } else if self.is_sym_at(j, ")") {
                    depth -= 1;
                    if depth == 0 {
                        return self.at(j + 1).kind == Tk::Ident && self.at(j + 1).line == self.at(j).line;
                    }
                }
                j += 1;
            }
            return false;
        }
        if t.kind != Tk::Ident
            || STATEMENT_WORDS.contains(&t.text.as_str())
            || OPERATOR_WORDS.contains(&t.text.as_str())
        {
            return false;
        }
        let mut j = i + 1;
        while self.is_sym_at(j, ".") && self.at(j + 1).kind == Tk::Ident {
            j += 2;
        }
        if self.is_sym_at(j, "<") {
            let mut depth = 0i32;
            loop {
                if !self.is_type_token(j) {
                    return false;
                }
                if self.is_sym_at(j, "<") {
                    depth += 1;
                } else if self.is_sym_at(j, ">") {
                    depth -= 1;
                    if depth == 0 {
                        j += 1;
                        break;
                    }
                }
                j += 1;
            }
        }
        let name = self.at(j);
        name.kind == Tk::Ident
            && !OPERATOR_WORDS.contains(&name.text.as_str())
            && name.line == self.at(j - 1).line
    }

    fn type_name(&mut self) -> PResult<TypeName> {
        if self.eat_word("func") {
            // `func<i32, i32, i32>`: the type of a C callback, its parameters
            // then its result.
            let mut args = Vec::new();
            if self.eat_sym("<") {
                loop {
                    args.push(self.type_name()?);
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.expect_sym(">")?;
            }
            return Ok(TypeName { base: "func".into(), args });
        }
        // `typeof(lives) more = 4`: the declared type of a global or of a
        // field path, written as the type `typeof:lives`.
        if self.is_word("typeof") && self.is_sym_at(self.pos + 1, "(") {
            self.pos += 2;
            let e = self.expr(0)?;
            self.expect_sym(")")?;
            return match typeof_path(&e) {
                Some(path) => Ok(TypeName { base: format!("typeof:{}", path), args: Vec::new() }),
                None => self.error("typeof takes a variable or a field path, such as typeof(lives) or typeof(hero.Pos)"),
            };
        }
        let mut base = self.expect_ident("type name")?;
        while self.is_sym(".") && self.at(self.pos + 1).kind == Tk::Ident {
            base.push('.');
            base.push_str(&self.at(self.pos + 1).text.clone());
            self.pos += 2;
        }
        let mut args = Vec::new();
        if self.eat_sym("<") {
            loop {
                args.push(self.type_name()?);
                if !self.eat_sym(",") {
                    break;
                }
            }
            self.expect_sym(">")?;
        }
        Ok(TypeName { base, args })
    }

    /// Structural type expressions only matter to the self-hosted checker.
    /// `def X = <type expression>`. Returns the interface it describes when it
    /// is made of named types and `{ }` member lists joined by `&`; None for
    /// unions (`|`), text literals and `typeof(...)`.
    fn type_expr(&mut self) -> PResult<Option<Shape>> {
        let mut shape = Some(Shape { parts: Vec::new(), members: Vec::new() });
        loop {
            if self.eat_word("typeof") {
                self.expect_sym("(")?;
                let e = self.expr(0)?;
                self.expect_sym(")")?;
                // `def Lives = typeof(lives)`: an alias of that path's type.
                match (typeof_path(&e), shape.as_mut()) {
                    (Some(path), Some(s)) => s.parts.push(TypeName { base: format!("typeof:{}", path), args: Vec::new() }),
                    _ => shape = None,
                }
            } else if self.is_sym("{") {
                let members = self.shape_members()?;
                if let Some(s) = shape.as_mut() {
                    s.members.extend(members);
                }
            } else if self.tok().kind == Tk::Str {
                self.pos += 1;
                shape = None;
            } else {
                let t = self.type_name()?;
                if let Some(s) = shape.as_mut() {
                    s.parts.push(t);
                }
            }
            if self.eat_sym("&") {
                continue;
            }
            if self.eat_sym("|") {
                shape = None;
                continue;
            }
            return Ok(shape);
        }
    }

    /// `{ Name: Type, string Name, string Describe(number width) }`.
    fn shape_members(&mut self) -> PResult<Vec<ShapeMember>> {
        self.expect_sym("{")?;
        let mut members = Vec::new();
        while !self.is_sym("}") {
            if self.at_end() {
                return self.error("expected '}' after object type");
            }
            if self.eat_sym(",") || self.eat_sym(";") {
                continue;
            }
            // `Name: Type` (the type may be a nested object type).
            if self.tok().kind == Tk::Ident && self.is_sym_at(self.pos + 1, ":") {
                let (name, pos) = self.ident_at("field name in object type")?;
                self.expect_sym(":")?;
                let start = self.pos;
                let nested = self.type_expr()?;
                let simple = self.pos == start + 1 || (nested.as_ref().map(|s| s.members.is_empty() && s.parts.len() == 1).unwrap_or(false));
                let ty = match nested {
                    Some(s) if simple && s.parts.len() == 1 => s.parts[0].clone(),
                    _ => TypeName { base: "?".into(), args: Vec::new() },
                };
                members.push(ShapeMember { name, ty, params: None, pos });
                continue;
            }
            // `Type Name` or `Type Name(Type a, ...)`.
            let ty = self.type_name()?;
            let (name, pos) = self.ident_at("member name in interface")?;
            let params = if self.eat_sym("(") {
                let mut list = Vec::new();
                while !self.is_sym(")") {
                    let pt = self.type_name()?;
                    let pn = self.ident_at("parameter name")?.0;
                    list.push((pt, pn));
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.expect_sym(")")?;
                Some(list)
            } else {
                None
            };
            if members.iter().any(|m: &ShapeMember| m.name == name) {
                return self.error(&format!("'{}' is declared twice in this interface", name));
            }
            members.push(ShapeMember { name, ty, params, pos });
        }
        self.expect_sym("}")?;
        Ok(members)
    }

    #[allow(dead_code)]
    fn skip_type_expr(&mut self) -> PResult<()> {
        loop {
            if self.eat_word("typeof") {
                self.expect_sym("(")?;
                self.expr(0)?;
                self.expect_sym(")")?;
            } else if self.eat_sym("{") {
                while !self.is_sym("}") {
                    if self.at_end() {
                        return self.error("expected '}' after object type");
                    }
                    self.expect_ident("field name in object type")?;
                    self.expect_sym(":")?;
                    self.skip_type_expr()?;
                    if !self.eat_sym(",") {
                        self.eat_sym(";");
                    }
                }
                self.expect_sym("}")?;
            } else if self.tok().kind == Tk::Str {
                self.pos += 1;
            } else {
                self.type_name()?;
            }
            if !(self.eat_sym("&") || self.eat_sym("|")) {
                return Ok(());
            }
        }
    }

    // ---------------------------------------------------------------- statements

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect_sym("{")?;
        let mut stmts = Vec::new();
        while !self.is_sym("}") {
            if self.at_end() {
                return self.error("expected '}' to close block");
            }
            if self.eat_sym(";") {
                continue;
            }
            let start = self.pos;
            match self.statement() {
                Ok(stmt) => stmts.push(stmt),
                Err(e) => self.recover(e, start, true)?,
            }
        }
        self.expect_sym("}")?;
        Ok(stmts)
    }

    /// After a syntax error in the statement that began at `start`: remember
    /// the error and skip to the next statement, the first token on a later
    /// line outside the braces opened since the error (or the `}` that closes
    /// the block, when `in_block`). Gives the error back when there are too many.
    fn recover(&mut self, error: String, start: usize, in_block: bool) -> PResult<()> {
        if self.errors.len() + 1 >= MAX_SYNTAX_ERRORS {
            return Err(error);
        }
        self.errors.push(error);
        if self.pos == start && !self.at_end() {
            self.pos += 1;
        }
        let line = self.toks[self.pos.saturating_sub(1)].line;
        let mut depth = 0i32;
        while !self.at_end() {
            if depth == 0 && self.tok().line > line && !self.is_sym("}") && !self.is_sym(")") && !self.is_sym(".") {
                break;
            }
            if self.is_sym("{") {
                depth += 1;
            } else if self.is_sym("}") {
                if depth == 0 {
                    if in_block {
                        break;
                    }
                } else {
                    depth -= 1;
                }
            }
            self.pos += 1;
        }
        Ok(())
    }

    fn condition(&mut self, what: &str) -> PResult<Expr> {
        if !self.eat_sym("(") {
            return self.error(&format!("expected '(' after {}", what));
        }
        let cond = self.expr(0)?;
        self.expect_sym(")")?;
        Ok(cond)
    }

    fn var_decl(&mut self) -> PResult<Stmt> {
        let line = self.tok().line;
        let is_const = self.eat_word("const");
        if matches!(self.tok().text.as_str(), "class" | "struct" | "interface") && self.at(self.pos + 1).kind == Tk::Ident {
            return self.error("CL++ declares types with def: def Name { Type Field ... }");
        }
        let ty = if self.eat_word("auto") { None } else { Some(self.type_name()?) };
        let (name, pos) = self.ident_at("variable name")?;
        if self.is_sym("(") {
            return self.error("functions can only be declared at the top level");
        }
        let init = if self.eat_sym("=") { Some(self.expr(0)?) } else { None };
        if is_const && init.is_none() {
            return self.error(&format!("const declaration '{}' requires an initializer", name));
        }
        if let (Some(t), Some(e)) = (&ty, &init) {
            settle_declared(t, e);
        }
        self.terminator("variable declaration")?;
        Ok(Stmt { kind: StmtKind::Var { name, ty, init, pos, is_const }, line })
    }

    fn statement(&mut self) -> PResult<Stmt> {
        let line = self.tok().line;
        let kind = if self.is_sym("{") {
            StmtKind::Block(self.block()?)
        } else if self.eat_word("if") {
            return self.if_rest(line);
        } else if self.eat_word("while") {
            let cond = self.condition("while")?;
            StmtKind::While(cond, self.block()?)
        } else if self.eat_word("do") {
            let body = self.block()?;
            self.expect_word("while")?;
            let cond = self.condition("do-while")?;
            self.terminator("do-while")?;
            StmtKind::DoWhile(body, cond)
        } else if self.eat_word("for") {
            self.expect_sym("(")?;
            let ty = if self.eat_word("auto") { None } else { Some(self.type_name()?) };
            let (name, pos) = self.ident_at("loop variable name")?;
            if !self.eat_word("in") {
                return self.error("expected 'in' after loop variable; CL++ loops use 'for (Type item in values)'");
            }
            let iterable = if ty.as_ref().is_some_and(|t| float_place(t).is_some()) { self.placed(0)? } else { self.expr(0)? };
            self.expect_sym(")")?;
            StmtKind::ForIn { name, ty, iterable, body: self.block()?, pos }
        } else if self.eat_word("match") {
            let subject = self.condition("match")?;
            self.expect_sym("{")?;
            let mut arms = Vec::new();
            while !self.is_sym("}") {
                if self.at_end() {
                    return self.error("expected '}' to close match");
                }
                if self.eat_sym(",") || self.eat_sym(";") {
                    continue;
                }
                let arm_line = self.tok().line;
                let mut patterns = Vec::new();
                loop {
                    if self.is_word("_") {
                        self.pos += 1;
                        patterns.push(None);
                    } else {
                        patterns.push(Some(self.expr(3)?));
                    }
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.expect_sym("=>")?;
                let body = if self.is_sym("{") {
                    self.block()?
                } else if self.is_word("return") || self.is_word("break") || self.is_word("continue") {
                    // `"a" => return 1`: a jump as the whole arm.
                    vec![self.statement()?]
                } else {
                    let stmt_line = self.tok().line;
                    let e = self.expr(0)?;
                    vec![Stmt { kind: StmtKind::Expr(e), line: stmt_line }]
                };
                arms.push(MatchArm { patterns, body, line: arm_line });
            }
            self.expect_sym("}")?;
            StmtKind::Match(subject, arms)
        } else if self.eat_word("defer") {
            // `defer { ... }` or `defer post("bye")`.
            let body = if self.is_sym("{") { self.block()? } else { vec![self.statement()?] };
            StmtKind::Defer(body)
        } else if self.eat_word("guard") {
            let cond = self.condition("guard")?;
            self.expect_word("else")?;
            StmtKind::Guard(cond, self.block()?)
        } else if self.eat_word("try") {
            let body = self.block()?;
            if !self.is_word("catch") {
                return self.error("expected 'catch' after try block");
            }
            let mut catches = Vec::new();
            while self.is_word("catch") {
                let line = self.tok().line;
                self.pos += 1;
                let (ty, binding) = if self.eat_sym("(") {
                    // `(e)` or `(NotFound e)` / `(Errors.NotFound e)`.
                    let untyped = self.tok().kind == Tk::Ident && self.is_sym_at(self.pos + 1, ")");
                    let ty = if untyped { None } else { Some(self.type_name()?) };
                    let name = self.ident_at("error name in catch")?.0;
                    self.expect_sym(")")?;
                    (ty, Some(name))
                } else {
                    (None, None)
                };
                let block = self.block()?;
                let end_line = self.toks.get(self.pos.saturating_sub(1)).map(|t| t.line).unwrap_or(line);
                if catches.iter().any(|c: &Catch| c.ty.is_none()) {
                    return self.error("a catch after 'catch (e)' never runs: 'catch (e)' catches every error, so put it last");
                }
                catches.push(Catch { ty, binding, body: block, line, end_line });
            }
            StmtKind::Try { body, catches }
        } else if self.eat_word("break") {
            self.terminator("break")?;
            StmtKind::Break
        } else if self.eat_word("continue") {
            self.terminator("continue")?;
            StmtKind::Continue
        } else if self.eat_word("return") {
            let value = if self.is_sym(";") || self.is_sym("}") || self.at_end() || !self.same_line() {
                None
            } else {
                Some(self.expr(0)?)
            };
            self.terminator("return")?;
            StmtKind::Return(value)
        } else if self.is_word("else") || self.is_word("catch") {
            return self.error("without a matching statement");
        } else if self.is_word("const") || self.is_word("auto") || self.looks_like_decl(self.pos) {
            return self.var_decl();
        } else {
            let e = self.expr(0)?;
            self.terminator("expression")?;
            StmtKind::Expr(e)
        };
        Ok(Stmt { kind, line })
    }

    fn if_rest(&mut self, line: usize) -> PResult<Stmt> {
        let cond = self.condition("if")?;
        let then = self.block()?;
        let otherwise = if self.eat_word("else") {
            if self.is_word("if") {
                let else_line = self.tok().line;
                self.pos += 1;
                Some(vec![self.if_rest(else_line)?])
            } else {
                Some(self.block()?)
            }
        } else {
            None
        };
        Ok(Stmt { kind: StmtKind::If(cond, then, otherwise), line })
    }

    // ---------------------------------------------------------------- expressions

    fn precedence(&self) -> u8 {
        let t = self.tok();
        if t.kind != Tk::Sym && t.kind != Tk::Ident {
            return 0;
        }
        match t.text.as_str() {
            "=" | "+=" | "-=" | "*=" | "/=" | "%=" if t.kind == Tk::Sym => 1,
            "or" if t.kind == Tk::Ident => 3,
            "and" if t.kind == Tk::Ident => 4,
            "==" | "!=" | "<" | "<=" | ">" | ">=" if t.kind == Tk::Sym => 5,
            ".." if t.kind == Tk::Sym => 6,
            "&" | "|" | "^" if t.kind == Tk::Sym => 7,
            "shl" | "shr" if t.kind == Tk::Ident => 7,
            "+" | "-" | ".:" if t.kind == Tk::Sym => 8,
            "*" | "/" | "%" if t.kind == Tk::Sym => 9,
            _ => 0,
        }
    }

    /// An expression at a site: see `ast::Site`.
    /// The sites are the same in src/codegen/codegen.clp (`FindSites`).
    fn placed(&mut self, min: u8) -> PResult<Expr> {
        let order = SITES.with(|n| n.replace(n.get().wrapping_add(1)));
        let mut value = self.expr(min)?;
        value.site = Some(Rc::new(Site { order, float: Cell::new(false) }));
        Ok(value)
    }

    pub fn expr(&mut self, min: u8) -> PResult<Expr> {
        let mut left = self.prefix()?;
        loop {
            if self.at_end() {
                break;
            }
            let line = self.tok().line;
            if self.is_sym("(") && self.same_line() {
                self.pos += 1;
                let places = match &left.kind {
                    ExprKind::Scope(..) => true,
                    ExprKind::Ident(n) => n == "push" || n == "insert",
                    _ => false,
                };
                let mut args = Vec::new();
                if !self.is_sym(")") {
                    loop {
                        args.push(if places { self.placed(0)? } else { self.expr(0)? });
                        if !self.eat_sym(",") {
                            break;
                        }
                    }
                }
                self.expect_sym(")")?;
                left = Expr { kind: ExprKind::Call(Box::new(left), args), line, site: None };
                continue;
            }
            if self.eat_sym(".") {
                let name = self.expect_ident("member name after '.'")?;
                left = Expr { kind: ExprKind::Member(Box::new(left), name), line, site: None };
                continue;
            }
            if self.eat_sym("::") {
                let name = self.expect_ident("name after '::'")?;
                left = Expr { kind: ExprKind::Scope(Box::new(left), name), line, site: None };
                continue;
            }
            if self.is_sym("{") && self.same_line() && self.looks_like_new(&left) {
                left = self.new_rest(left)?;
                continue;
            }
            if self.is_sym("[") && self.same_line() {
                self.pos += 1;
                let index = self.expr(0)?;
                self.expect_sym("]")?;
                left = Expr { kind: ExprKind::Index(Box::new(left), Box::new(index)), line, site: None };
                continue;
            }
            // `value:is<Hero>` / `value:isnt<string | number>`, written
            // without spaces (a ternary's `:` has them).
            if self.is_sym(":")
                && self.tok().start == self.toks[self.pos - 1].end
                && matches!(self.at(self.pos + 1).text.as_str(), "is" | "isnt")
                && self.at(self.pos + 1).start == self.tok().end
                && self.is_sym_at(self.pos + 2, "<")
            {
                let negate = self.at(self.pos + 1).text == "isnt";
                self.pos += 3;
                let mut types = vec![self.type_name()?];
                while self.eat_sym("|") {
                    types.push(self.type_name()?);
                }
                self.expect_sym(">")?;
                left = Expr { kind: ExprKind::Is(Box::new(left), types, negate), line, site: None };
                continue;
            }
            if (self.is_sym("++") || self.is_sym("--")) && self.same_line() && 11 >= min {
                let op = self.tok().text.clone();
                self.pos += 1;
                left = Expr { kind: ExprKind::Postfix(op, Box::new(left)), line, site: None };
                continue;
            }
            if self.is_sym("?") && 2 >= min {
                self.pos += 1;
                let yes = self.expr(0)?;
                self.expect_sym(":")?;
                let no = self.expr(2)?;
                left = Expr { kind: ExprKind::Ternary(Box::new(left), Box::new(yes), Box::new(no)), line, site: None };
                continue;
            }
            let prec = self.precedence();
            if prec == 0 || prec < min {
                break;
            }
            let op = self.tok().text.clone();
            self.pos += 1;
            if prec == 1 {
                let element = op == "=" && matches!(left.kind, ExprKind::Index(..));
                let value = if element { self.placed(1)? } else { self.expr(1)? };
                left = Expr { kind: ExprKind::Assign(op, Box::new(left), Box::new(value)), line, site: None };
            } else {
                let right = self.expr(prec + 1)?;
                left = Expr { kind: ExprKind::Binary(op, Box::new(left), Box::new(right)), line, site: None };
            }
        }
        Ok(left)
    }

    /// `` `a ${b} c` `` becomes `"a " .: b .: " c"`.
    fn template(&mut self, t: &Token) -> PResult<Expr> {
        let line = t.line;
        let chars: Vec<char> = t.text.chars().collect();
        let mut result = Expr { kind: ExprKind::Str(Rc::from("")), line, site: None };
        let mut text = String::new();
        let join = |left: Expr, right: Expr| Expr { kind: ExprKind::Binary(".:".into(), Box::new(left), Box::new(right)), line, site: None };
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\\' && i + 1 < chars.len() {
                text.push(match chars[i + 1] {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '0' => '\0',
                    other => other,
                });
                i += 2;
                continue;
            }
            if c == '$' && i + 1 < chars.len() && chars[i + 1] == '{' {
                let mut depth = 1;
                let mut j = i + 2;
                while j < chars.len() && depth > 0 {
                    match chars[j] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                let inner: String = chars[i + 2..j - 1].iter().collect();
                if inner.trim().is_empty() {
                    return Err(format!("{}:{}:{}: empty ${{}} in template string", self.file, t.line, t.column));
                }
                let tokens = crate::lex::lex(&inner, self.file).map_err(|m| format!("{} (inside a template string on line {})", m, line))?;
                let mut sub = Parser { toks: tokens, pos: 0, file: self.file, template: Vec::new(), next_is_value: false, next_is_extern: false, errors: Vec::new(), attrs: Vec::new(), attr_at: (0, 0) };
                let value = sub.expr(0)?;
                if let Some(e) = sub.errors.first() {
                    return Err(e.clone());
                }
                if !sub.at_end() {
                    return Err(format!("{}:{}:{}: unexpected text inside ${{}} of a template string", self.file, t.line, t.column));
                }
                if !text.is_empty() {
                    result = join(result, Expr { kind: ExprKind::Str(Rc::from(text.as_str())), line, site: None });
                    text.clear();
                }
                result = join(result, value);
                i = j;
                continue;
            }
            text.push(c);
            i += 1;
        }
        if !text.is_empty() || matches!(&result.kind, ExprKind::Str(_)) {
            result = join(result, Expr { kind: ExprKind::Str(Rc::from(text.as_str())), line, site: None });
        }
        Ok(result)
    }

    fn looks_like_new(&self, left: &Expr) -> bool {
        if !matches!(left.kind, ExprKind::Ident(_) | ExprKind::Member(_, _)) {
            return false;
        }
        self.is_sym_at(self.pos + 1, "}")
            || (self.at(self.pos + 1).kind == Tk::Ident && self.is_sym_at(self.pos + 2, "="))
    }

    fn new_rest(&mut self, type_path: Expr) -> PResult<Expr> {
        let line = self.tok().line;
        self.expect_sym("{")?;
        let mut fields: Vec<(String, Expr)> = Vec::new();
        while !self.is_sym("}") {
            if self.at_end() {
                return self.error("expected '}' after object construction");
            }
            let name = self.expect_ident("field name")?;
            self.expect_sym("=")?;
            let value = self.expr(2)?;
            if fields.iter().any(|(n, _)| *n == name) {
                return self.error(&format!("field '{}' initialized more than once", name));
            }
            fields.push((name, value));
            if self.eat_sym(",") || self.is_sym("}") || !self.same_line() {
                continue;
            }
            return self.error("expected ',' or line break after field initializer");
        }
        self.expect_sym("}")?;
        Ok(Expr { kind: ExprKind::New(Box::new(type_path), fields), line, site: None })
    }

    /// `(Type value)`: a type name followed directly by the start of a value.
    /// `(a b)` is never a valid expression, so this cannot hide one.
    fn looks_like_typed_expr(&self) -> bool {
        let start = self.pos + 1;
        let first = self.at(start);
        if first.kind != Tk::Ident
            || STATEMENT_WORDS.contains(&first.text.as_str())
            || OPERATOR_WORDS.contains(&first.text.as_str())
        {
            return false;
        }
        let mut j = start + 1;
        while self.is_sym_at(j, ".") && self.at(j + 1).kind == Tk::Ident {
            j += 2;
        }
        if self.is_sym_at(j, "<") {
            let mut depth = 0i32;
            loop {
                if !self.is_type_token(j) {
                    return false;
                }
                if self.is_sym_at(j, "<") {
                    depth += 1;
                } else if self.is_sym_at(j, ">") {
                    depth -= 1;
                    if depth == 0 {
                        j += 1;
                        break;
                    }
                }
                j += 1;
            }
        }
        let next = self.at(j);
        match next.kind {
            Tk::Int | Tk::Float | Tk::Str => true,
            Tk::Ident => !matches!(next.text.as_str(), "and" | "or" | "in" | "shl" | "shr" | "as"),
            Tk::Sym => match next.text.as_str() {
                // `(len(x) > 1)` is a call: the `(` touches the name.
                "(" => {
                    let previous = self.at(j - 1);
                    next.line != previous.line || next.column > previous.column + previous.text.chars().count()
                }
                "@" => true,
                "-" => crate::stdlib::is_numeric_type(&first.text) && matches!(self.at(j + 1).kind, Tk::Int | Tk::Float),
                _ => false,
            },
            Tk::Eof | Tk::Template => matches!(next.kind, Tk::Template),
        }
    }

    /// `Box<number> {` or, from a linked file, `Boxes.Box<number> {`.
    fn looks_like_generic_new(&self) -> bool {
        let mut j = self.pos + 1;
        while self.is_sym_at(j, ".") && self.at(j + 1).kind == Tk::Ident {
            j += 2;
        }
        if self.tok().kind != Tk::Ident || !self.is_sym_at(j, "<") {
            return false;
        }
        let mut depth = 0i32;
        loop {
            if !self.is_type_token(j) {
                return false;
            }
            if self.is_sym_at(j, "<") {
                depth += 1;
            } else if self.is_sym_at(j, ">") {
                depth -= 1;
                if depth == 0 {
                    return self.is_sym_at(j + 1, "{") && self.at(j + 1).line == self.at(j).line;
                }
            }
            j += 1;
        }
    }

    fn looks_like_typed_collection(&self) -> bool {
        if self.tok().kind != Tk::Ident || !self.is_sym_at(self.pos + 1, "<") {
            return false;
        }
        let mut j = self.pos + 1;
        let mut depth = 0i32;
        loop {
            if !self.is_type_token(j) {
                return false;
            }
            if self.is_sym_at(j, "<") {
                depth += 1;
            } else if self.is_sym_at(j, ">") {
                depth -= 1;
                if depth == 0 {
                    return self.is_sym_at(j + 1, "(");
                }
            }
            j += 1;
        }
    }

    /// The value of a number token without its type suffix.
    fn number_value(&self, t: &Token, number: &str) -> PResult<ExprKind> {
        let clean: String = number.chars().filter(|c| *c != '_').collect();
        if t.kind == Tk::Float {
            return Ok(ExprKind::Float(clean.parse::<f64>().unwrap_or(f64::NAN)));
        }
        let parsed = if let Some(hex) = clean.strip_prefix("0x").or(clean.strip_prefix("0X")) {
            u64::from_str_radix(hex, 16).map(|v| v as i64)
        } else if let Some(bin) = clean.strip_prefix("0b").or(clean.strip_prefix("0B")) {
            u64::from_str_radix(bin, 2).map(|v| v as i64)
        } else {
            clean.parse::<i64>()
        };
        match parsed {
            Ok(v) => Ok(ExprKind::Int(v)),
            Err(_) => Err(format!("{}:{}:{}: invalid integer literal '{}'", self.file, t.line, t.column, t.text)),
        }
    }

    fn prefix(&mut self) -> PResult<Expr> {
        let t = self.tok().clone();
        let line = t.line;
        let mk = |kind| Ok(Expr { kind, line, site: None });

        // `-128i8` is the literal -128 of type i8 (its smallest value fits).
        if t.kind == Tk::Sym && t.text == "-" && matches!(self.at(self.pos + 1).kind, Tk::Int | Tk::Float) {
            let next = self.at(self.pos + 1).clone();
            if let (number, Some(suffix)) = crate::lex::split_suffix(&next.text) {
                self.pos += 2;
                let value = self.number_value(&next, number)?;
                let negative = match value {
                    ExprKind::Int(i) => ExprKind::Int(i.wrapping_neg()),
                    ExprKind::Float(f) => ExprKind::Float(-f),
                    other => other,
                };
                return mk(ExprKind::Typed(TypeName { base: suffix.to_string(), args: Vec::new() }, Box::new(Expr { kind: negative, line, site: None })));
            }
        }
        if (t.kind == Tk::Sym && matches!(t.text.as_str(), "!" | "-" | "+" | "~"))
            || (t.kind == Tk::Ident && t.text == "not")
        {
            self.pos += 1;
            let operand = self.expr(10)?;
            let op = if t.text == "!" { "not".to_string() } else { t.text.clone() };
            return mk(ExprKind::Unary(op, Box::new(operand)));
        }
        match t.kind {
            Tk::Int | Tk::Float => {
                self.pos += 1;
                let (number, suffix) = crate::lex::split_suffix(&t.text);
                let value = Expr { kind: self.number_value(&t, number)?, line, site: None };
                return match suffix {
                    // `255u8` is `(u8 255)`: checked against the type's range.
                    Some(s) => mk(ExprKind::Typed(TypeName { base: s.to_string(), args: Vec::new() }, Box::new(value))),
                    None => Ok(value),
                };
            }
            Tk::Str => {
                self.pos += 1;
                return mk(ExprKind::Str(Rc::from(t.text.as_str())));
            }
            Tk::Template => {
                self.pos += 1;
                return self.template(&t);
            }
            _ => {}
        }
        if self.eat_sym("@") {
            if self.eat_word("this") {
                return mk(ExprKind::This);
            }
            // `@Name` is shorthand for `@this.Name`.
            if self.tok().kind == Tk::Ident && self.same_line() {
                let name = self.tok().text.clone();
                self.pos += 1;
                return mk(ExprKind::Member(Box::new(Expr { kind: ExprKind::This, line, site: None }), name));
            }

            return self.error("expected 'this' or a member name after '@'");
        }
        if self.is_sym("(") && self.looks_like_typed_expr() {
            self.pos += 1;
            let ty = self.type_name()?;
            let value = self.expr(0)?;
            self.expect_sym(")")?;

            return mk(ExprKind::Typed(ty, Box::new(value)));
        }
        if self.eat_sym("(") {
            let e = self.expr(0)?;
            self.expect_sym(")")?;

            return Ok(e);
        }
        if self.is_sym("{") {
            return self.collection_literal();
        }
        if t.kind == Tk::Ident {
            match t.text.as_str() {
                "true" => {
                    self.pos += 1;
                    return mk(ExprKind::Bool(true));
                }
                "false" => {
                    self.pos += 1;
                    return mk(ExprKind::Bool(false));
                }
                "null" => {
                    self.pos += 1;
                    return mk(ExprKind::Null);
                }
                "comptime" if self.is_sym_at(self.pos + 1, "{") => {
                    let pos = self.here();
                    self.pos += 1;
                    let body = self.block()?;
                    let end_line = self.toks[self.pos - 1].line;
                    let ret = TypeName { base: "auto".into(), args: Vec::new() };
                    let decl = FnDecl { name: "<comptime>".into(), params: Vec::new(), param_types: Vec::new(), ret, body, line, pos, end_line, visibility: Visibility::Public, type_params: Vec::new(), ext: None, attrs: Vec::new() };
                    return mk(ExprKind::Comptime(Rc::new(decl)));
                }
                "func" => {
                    let pos = self.here();
                    self.pos += 1;
                    self.expect_sym("(")?;
                    let mut params = Vec::new();
                    let mut param_types = Vec::new();
                    if !self.is_sym(")") {
                        loop {
                            param_types.push(self.type_name()?);
                            params.push(self.ident_at("parameter name")?.0);
                            if !self.eat_sym(",") {
                                break;
                            }
                        }
                    }
                    self.expect_sym(")")?;
                    let ret = if self.eat_sym("->") { self.type_name()? } else { TypeName { base: "void".into(), args: Vec::new() } };
                    let body = self.block()?;
                    let end_line = self.toks[self.pos - 1].line;
                    let decl = FnDecl { name: "<lambda>".into(), params, param_types, ret, body, line, pos, end_line, visibility: Visibility::Public, type_params: Vec::new(), ext: None, attrs: Vec::new() };
                    return mk(ExprKind::Lambda(Rc::new(decl)));
                }
                _ => {}
            }
            if self.looks_like_generic_new() {
                // `Box<number> { Value = 1 }`: the type arguments are for the checker.
                let mut path = mk(ExprKind::Ident(t.text.clone()))?;
                let mut j = self.pos + 1;
                while self.is_sym_at(j, ".") {
                    path = Expr { kind: ExprKind::Member(Box::new(path), self.at(j + 1).text.clone()), line, site: None };
                    j += 2;
                }
                self.type_name()?;
                return Ok(path);
            }
            if self.looks_like_typed_collection() {
                let ty = self.type_name()?;
                self.expect_sym("(")?;
                let mut args = Vec::new();
                if !self.is_sym(")") {
                    loop {
                        args.push(self.placed(0)?);
                        if !self.eat_sym(",") {
                            break;
                        }
                    }
                }
                self.expect_sym(")")?;
                // `array<T>({ ... })`: the literal is the collection, not an element.
                if let [whole @ Expr { kind: ExprKind::Empty(_) | ExprKind::ArrayLit(_) | ExprKind::DictLit(_), .. }] = args.as_mut_slice() {
                    whole.site = None;
                }
                if let [whole] = args.as_slice() {
                    settle_declared(&ty, whole);
                }
                return mk(ExprKind::TypedCollection(ty, args));
            }
            if t.text == "new" && self.at(self.pos + 1).kind == Tk::Ident {
                return self.error("CL++ has no 'new': create objects with Name { Field = value }");
            }
            self.pos += 1;
            return mk(ExprKind::Ident(t.text.clone()));
        }
        self.error("expected expression")
    }

    fn collection_literal(&mut self) -> PResult<Expr> {
        let line = self.tok().line;
        self.expect_sym("{")?;
        let first = self.tok().clone();
        let is_dict = if (first.kind == Tk::Ident || first.kind == Tk::Str) && self.is_sym_at(self.pos + 1, "=") {
            true
        } else if self.is_sym("[") {
            let mut j = self.pos;
            let mut depth = 0;
            loop {
                if self.at(j).kind == Tk::Eof {
                    break false;
                }

                if self.is_sym_at(j, "[") {
                    depth += 1;
                } else if self.is_sym_at(j, "]") {
                    depth -= 1;
                    if depth == 0 {
                        break self.is_sym_at(j + 1, "=");
                    }
                }
                
                j += 1;
            }
        } else {
            false
        };

        if is_dict {
            let mut entries = Vec::new();
            while !self.is_sym("}") {
                let key = if self.eat_sym("[") {
                    let k = self.expr(0)?;
                    self.expect_sym("]")?;
                    DictKey::Expr(k)
                } else if self.tok().kind == Tk::Ident {
                    let name = self.tok().text.clone();
                    self.pos += 1;
                    DictKey::Name(name)
                } else if self.tok().kind == Tk::Str {
                    let text = self.tok().text.clone();
                    let key_line = self.tok().line;
                    self.pos += 1;
                    DictKey::Expr(Expr { kind: ExprKind::Str(Rc::from(text.as_str())), line: key_line, site: None })
                } else {
                    return self.error("expected dictionary key");
                };
                self.expect_sym("=")?;
                let value = self.placed(2)?;
                entries.push((key, value));
                if self.eat_sym(",") || self.is_sym("}") || !self.same_line() {
                    continue;
                }
                return self.error("expected ',' after dictionary entry");
            }
            self.expect_sym("}")?;
            return Ok(Expr { kind: ExprKind::DictLit(entries), line, site: None });
        }

        if self.eat_sym("}") {
            let order = EMPTIES.with(|n| n.replace(n.get().wrapping_add(1)));
            return Ok(Expr { kind: ExprKind::Empty(Rc::new(EmptyLiteral::new(order))), line, site: None });
        }

        let mut items = Vec::new();
        while !self.is_sym("}") {
            items.push(self.placed(0)?);
            if !self.eat_sym(",") {
                break;
            }
        }
        self.expect_sym("}")?;
        Ok(Expr { kind: ExprKind::ArrayLit(items), line, site: None })
    }
}

/// The method a def defines for an operator: `operator +` is `__add`.
pub fn operator_method(symbol: &str, unary: bool) -> Option<&'static str> {
    Some(match (symbol, unary) {
        ("-", true) => "__neg",
        ("+", false) => "__add",
        ("-", false) => "__sub",
        ("*", false) => "__mul",
        ("/", false) => "__div",
        ("%", false) => "__mod",
        ("==", false) => "__eq",
        ("<", false) => "__lt",
        _ => return None,
    })
}

/// How a binary operator is reached through a def's methods: the method,
/// whether its arguments are swapped, and whether the result is negated.
/// `a != b` is `not a.__eq(b)`, `a > b` is `b.__lt(a)`.
pub fn operator_call(op: &str) -> Option<(&'static str, bool, bool)> {
    Some(match op {
        "+" => ("__add", false, false),
        "-" => ("__sub", false, false),
        "*" => ("__mul", false, false),
        "/" => ("__div", false, false),
        "%" => ("__mod", false, false),
        "==" => ("__eq", false, false),
        "!=" => ("__eq", false, true),
        "<" => ("__lt", false, false),
        ">" => ("__lt", true, false),
        "<=" => ("__lt", true, true),
        ">=" => ("__lt", false, true),
        _ => return None,
    })
}

#[cfg(test)]
mod name_tests {
    fn parses(source: &str) -> bool {
        let tokens = crate::lex::lex(source, "<test>").unwrap();
        super::parse(tokens, "<test>", "test").is_ok()
    }

    #[test]
    fn keywords_of_the_self_hosted_lexer_are_not_names() {
        assert!(!parses("bool defer = true\n"));
        assert!(!parses("void Run(string link) {\n}\n"));
        assert!(!parses("number auto = 1\n"));
        assert!(!parses("string number = \"x\"\n"));
        // Contextual words stay usable.
        assert!(parses("number value = 1\nnumber final = 2\nnumber operator = 3\n"));
    }
}

#[cfg(test)]
mod recovery_tests {
    fn errors(src: &str) -> Vec<String> {
        let tokens = crate::lex::lex(src, "t").unwrap();
        super::parse_all(tokens, "t", "Main").1
    }

    #[test]
    fn goes_on_after_a_syntax_error() {
        let found = errors("number a = 1 1\npost(a)\nvoid F() {\n    number b = 2 2\n    post(b)\n}\nstring s = \"x\" \"y\"\n");
        assert_eq!(found.len(), 3, "{:?}", found);
        assert!(found[0].starts_with("t:1:"), "{:?}", found);
        assert!(found[1].starts_with("t:4:"), "{:?}", found);
        assert!(found[2].starts_with("t:7:"), "{:?}", found);
    }

    #[test]
    fn a_correct_file_has_no_errors_and_keeps_every_item() {
        let tokens = crate::lex::lex("number a = 1\npost(a)\n", "t").unwrap();
        let (program, found) = super::parse_all(tokens, "t", "Main");
        assert!(found.is_empty());
        assert_eq!(program.items.len(), 2);
    }
}
