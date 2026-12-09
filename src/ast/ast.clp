export enum class NodeKind {
    Module,
    LinkDeclaration,
    TypeDeclaration,
    DefDeclaration,
    FieldDeclaration,
    EnumDeclaration,
    EnumMember,
    TypeReference,
    TypeIntersection,
    ObjectType,
    TypeField,
    TypeofType,
    VariableDeclaration,
    FunctionDeclaration,
    Parameter,
    Block,
    Assignment,
    ReturnStatement,
    ExpressionStatement,
    IdentifierExpression,
    LiteralExpression,
    UnaryExpression,
    BinaryExpression,
    CallExpression,
    MemberExpression,
    ArrayLiteral,
    DictionaryLiteral,
    TypedCollectionExpression,
    TypedExpression,
    ConditionalExpression,
    ThisExpression,
    ScopeExpression,
    ObjectConstruction,
    FieldInitializer,
    IfStatement,
    WhileStatement,
    DoWhileStatement,
    ForInStatement,
    GuardStatement,
    DeferStatement,
    TryStatement,
    MatchStatement,
    LambdaExpression,
    MatchArm,
    BreakStatement,
    ContinueStatement,
    << `catch (Type name) { }`: Name is the binding, TypeName the type ("" catches everything).
    CatchClause,
    << `comptime { ... }`: one child, the Block; run by the compiler.
    ComptimeExpression,
    << `value:is<Hero>` / `value:isnt<string | number>`: Name is "is" or
    << "isnt", TypeName the types joined by "|", one child (the value).
    IsExpression
}

export def DocTag {
    string Name;
    string Value;
}

export def Node {
    NodeKind Kind;
    string Name;
    string TypeName;
    string Value;
    bool IsExported;
    bool IsAuto;
    bool IsConst;
    << `abstract def Shape { }`: only a base and a type, never created itself.
    bool IsAbstract;
    << `final def Coin { }`: no def may inherit from it.
    bool IsFinal;
    << `value def Vec2 { }`: fields never change; `==` compares them.
    bool IsValue;
    << `extern "c" i32 abs(i32 x)`: the native library of a function without a body.
    << `extern def Point { }`: "c", a def laid out as a C struct.
    << A `func<Slot, Slot, i32>` parameter: its C types, "Slot;Slot;i32".
    string Extern;
    << `!deprecated`, `!mustuse`, `!test` written above a function: the names, separated by spaces.
    string Attributes;
    number StartToken;
    number EndToken;
    array<Node> Children;
    << Tags from a `<<{ !tag = "..." }>>` doc comment written above the declaration.
    array<DocTag> Docs;
}

export def NamingRule {
    string Target;
    string Convention;
}

export def Module {
    string Name;
    array<NamingRule> NamingRules;
    array<Node> Declarations;
    << Syntax errors ("message at line:column"), in order; the declarations
    << they broke are left out (see Parsing.ParseAll).
    array<string> Errors;
}
