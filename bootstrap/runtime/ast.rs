//! Syntax tree used by the stage-0 interpreter.

use std::cell::Cell;
use std::rc::Rc;

/// 1-based source position of a name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct TypeName {
    /// Qualified base name, e.g. `number`, `Ast.Node`, `array`.
    pub base: String,
    pub args: Vec<TypeName>,
}

/// `typeof:hero.At more` -> `typeof(hero.At) more`: types as they were written,
/// for hovers and generated docs.
pub fn show_typeof(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("typeof:") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 7..];
        let end = after.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).unwrap_or(after.len());
        out.push_str(&format!("typeof({})", &after[..end]));
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// How a parameter, a loop variable or a return value of this type converts:
/// "float", or "float?" for `optional<float>`, where null stays null.
pub fn float_place(ty: &TypeName) -> Option<&'static str> {
    let float = |name: &str| matches!(name, "float" | "f16" | "f32" | "f64");
    if float(&ty.base) {
        return Some("float");
    }
    (ty.base == "optional" && ty.args.first().is_some_and(|t| float(&t.base))).then_some("float?")
}

impl TypeName {
    pub fn render(&self) -> String {
        if self.args.is_empty() {
            return self.base.clone();
        }
        let args: Vec<String> = self.args.iter().map(TypeName::render).collect();
        format!("{}<{}>", self.base, args.join(", "))
    }
}

#[derive(Debug, Clone)]
pub enum DictKey {
    /// Bare identifier key: `{ Name = 1 }` means the text "Name".
    Name(String),
    Expr(Expr),
}

/// What a `{}` creates. The parser knows it next to a declared type
/// (`dictionary<string, bool> seen = {}`); everywhere else the type checker
/// finds it (see `analysis::settle`), since it depends on the types
/// around the literal. Copies of the expression share it.
#[derive(Debug)]
pub struct EmptyLiteral {
    /// Grows along the source: tells the literals of a file apart.
    pub order: u32,
    kind: Cell<EmptyKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyKind {
    /// Not known yet; runs as an array.
    Open,
    Array,
    Dictionary,
}

impl EmptyLiteral {
    pub fn new(order: u32) -> EmptyLiteral {
        EmptyLiteral { order, kind: Cell::new(EmptyKind::Open) }
    }
    pub fn kind(&self) -> EmptyKind {
        self.kind.get()
    }
    pub fn settle(&self, kind: EmptyKind) {
        self.kind.set(kind);
    }
}

/// `array<number> xs = {}`: a literal right after its declared type.
pub fn settle_declared(ty: &TypeName, value: &Expr) {
    if let ExprKind::Empty(literal) = &value.kind {
        match ty.base.as_str() {
            "array" => literal.settle(EmptyKind::Array),
            "dictionary" => literal.settle(EmptyKind::Dictionary),
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(Rc<str>),
    Bool(bool),
    Null,
    Ident(String),
    This,
    Member(Box<Expr>, String),
    Scope(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Unary(String, Box<Expr>),
    Postfix(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Assign(String, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    New(Box<Expr>, Vec<(String, Expr)>),
    ArrayLit(Vec<Expr>),
    /// `{}`: an empty array, or an empty dictionary where one is expected.
    Empty(Rc<EmptyLiteral>),
    DictLit(Vec<(DictKey, Expr)>),
    /// `array<T>(...)` / `dictionary<K, V>(...)`.
    TypedCollection(TypeName, Vec<Expr>),
    /// `(Type value)`: the value must have exactly this type.
    Typed(TypeName, Box<Expr>),
    /// `value:is<Hero>`, `value:is<string | number>`: whether the value has
    /// one of the types, while the program runs; `:isnt<...>` (the bool is
    /// true) whether it has none of them.
    Is(Box<Expr>, Vec<TypeName>, bool),
    /// `func (Type a) -> Type { ... }`: captures outer variables by value.
    Lambda(Rc<FnDecl>),
    /// `comptime { return 1024 * 512 }`: run once, before the program (by
    /// the compiler for the VM); the body sees functions, defs and enums,
    /// never variables.
    Comptime(Rc<FnDecl>),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub line: usize,
    /// Set where the value goes into a collection or an enum field.
    pub site: Option<Rc<Site>>,
}

/// A place whose type only the type checker knows: an element of a literal,
/// the value of `list[i] = value`, an argument of `push` / `insert`, a field of
/// an enum variant or what a `for (float x in ...)` loops over. Where a float is expected, a whole number becomes one
/// (see `analysis::settle`). Copies of the expression share it.
#[derive(Debug)]
pub struct Site {
    /// Grows along the source: tells the sites of a file apart.
    pub order: u32,
    pub float: Cell<bool>,
}

impl Expr {
    /// Says whether a whole number given here becomes a float.
    pub fn settle_float(&self, float: bool) {
        if let Some(site) = &self.site {
            site.float.set(float);
        }
    }

    pub fn becomes_float(&self) -> bool {
        self.site.as_ref().is_some_and(|s| s.float.get())
    }
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    /// `is_const`: declared with `const`, so it cannot be assigned again.
    Var { name: String, ty: Option<TypeName>, init: Option<Expr>, pos: Pos, is_const: bool },
    Expr(Expr),
    If(Expr, Vec<Stmt>, Option<Vec<Stmt>>),
    While(Expr, Vec<Stmt>),
    DoWhile(Vec<Stmt>, Expr),
    ForIn { name: String, ty: Option<TypeName>, iterable: Expr, body: Vec<Stmt>, pos: Pos },
    Guard(Expr, Vec<Stmt>),
    /// `try { } catch (NotFound e) { } catch (e) { }`: clauses in order.
    Try { body: Vec<Stmt>, catches: Vec<Catch> },
    Break,
    Continue,
    Return(Option<Expr>),
    Block(Vec<Stmt>),
    /// `match (value) { pattern, pattern => body ... _ => body }`;
    /// a `None` pattern is `_`.
    Match(Expr, Vec<MatchArm>),
    /// `defer { ... }` / `defer stmt`: runs when the enclosing block ends
    /// (normally, by return/break/continue or by an error), last first.
    Defer(Vec<Stmt>),
}

/// One `catch` clause. With a type it only catches errors reported with an
/// object of that def (or a def that inherits from it); without one it
/// catches every error and binds its message.
#[derive(Debug, Clone)]
pub struct Catch {
    pub ty: Option<TypeName>,
    pub binding: Option<String>,
    pub body: Vec<Stmt>,
    pub line: usize,
    pub end_line: usize,
}

/// `Shape::Circle(r)` as a match pattern: the enum expression, the variant
/// and the names (or `_`) that receive its fields.
pub fn variant_pattern(e: &Expr) -> Option<(&Expr, &str, &[Expr])> {
    match &e.kind {
        ExprKind::Call(callee, args) => match &callee.kind {
            ExprKind::Scope(base, variant) => Some((base, variant.as_str(), args.as_slice())),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub patterns: Vec<Option<Expr>>,
    pub body: Vec<Stmt>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: usize,
}

#[derive(Debug)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<String>,
    pub param_types: Vec<TypeName>,
    pub ret: TypeName,
    pub body: Vec<Stmt>,
    pub line: usize,
    pub pos: Pos,
    pub end_line: usize,
    pub visibility: Visibility,
    /// `template<typename T>`: names usable as types inside the function.
    pub type_params: Vec<String>,
    /// `extern "c" i32 abs(i32 x)`: the native library; the body is empty.
    pub ext: Option<String>,
    /// `!deprecated("use Start")`, `!mustuse`, `!test` written above it:
    /// (name, text in parentheses).
    pub attrs: Vec<(String, Option<String>)>,
}

/// Visibility of a field or method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Debug, Clone)]
pub struct FieldDecl {
    pub name: String,
    pub ty: TypeName,
    pub default: Option<Expr>,
    pub pos: Pos,
    pub visibility: Visibility,
}

#[derive(Debug)]
pub struct DefDecl {
    pub name: String,
    /// `def Mage:Entity`: the base def.
    pub base: Option<TypeName>,
    /// `def Box<T>`: type parameter names.
    pub type_params: Vec<String>,
    pub pos: Pos,
    pub end_line: usize,
    pub fields: Vec<FieldDecl>,
    pub methods: Vec<Rc<FnDecl>>,
    /// `abstract def Shape { }`: only a base and a type, never created itself.
    pub is_abstract: bool,
    /// `final def Coin { }`: complete as it is, no def may inherit from it.
    pub is_final: bool,
    /// `value def Vec2 { }`: fields never change after creation and `==`
    /// compares the fields.
    pub is_value: bool,
    /// `extern def Point { i32 X; i32 Y }`: laid out as a C struct, so
    /// extern functions can take and give it.
    pub is_extern: bool,
}

/// A single variant of an enum, optionally with payload fields.
/// `Circle(radius: number)` → name="Circle", fields=[FieldDecl{...}].
/// `Point` (no parens) → name="Point", fields=[].
#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<FieldDecl>,
    pub pos: Pos,
}

#[derive(Debug)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<EnumVariant>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub enum Item {
    Link { path: String, alias: Option<String>, line: usize, pos: Pos },
    Function { decl: Rc<FnDecl>, exported: bool },
    Def { decl: Rc<DefDecl>, exported: bool },
    /// `def X = <type expression>`; has no run-time effect.
    /// With `shape`: an interface, `def Named = Base & { string Describe() }`.
    TypeAlias { name: String, exported: bool, pos: Pos, shape: Option<Shape> },
    Enum { decl: Rc<EnumDecl>, exported: bool },
    Global { stmt: Stmt, exported: bool },
    Stmt(Stmt),
}

/// A member of an interface: a field (`string Name`, `Name: string`) or a
/// method (`string Describe(number width)`).
#[derive(Debug, Clone)]
pub struct ShapeMember {
    pub name: String,
    /// Field type, or the method's return type.
    pub ty: TypeName,
    /// Method parameters (type, name); None for a field.
    pub params: Option<Vec<(TypeName, String)>>,
    pub pos: Pos,
}

/// `A & B & { members }`: named parts (defs or interfaces) and own members.
#[derive(Debug, Clone)]
pub struct Shape {
    pub parts: Vec<TypeName>,
    pub members: Vec<ShapeMember>,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub module_name: String,
    pub items: Vec<Item>,
    /// `!style functions=camelCase, ...`: (target, convention) pairs.
    pub styles: Vec<(String, String)>,
}

#[cfg(test)]
mod typeof_tests {
    #[test]
    fn shows_typeof_as_written() {
        assert_eq!(super::show_typeof("typeof:hero.At more"), "typeof(hero.At) more");
        assert_eq!(super::show_typeof("array<typeof:x>"), "array<typeof(x)>");
        assert_eq!(super::show_typeof("number n"), "number n");
    }
}
