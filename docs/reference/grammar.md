# CL++ grammar

The syntax of CL++ in EBNF, as both parsers read it: the Rust one
(`bootstrap/runtime/parse.rs`) and the self-hosted one (`src/parser/parser.clp`).
`{ x }` is zero or more `x`, `[ x ]` is optional, `|` separates choices, and
text in quotes is written as is.

A line break ends a statement. `;` is accepted, and joins statements on one
line. Comments are not part of the grammar: `<< ...` runs to the end of the
line, `<<[ ... ]>>` spans lines, and `<<{ ... }>>` is a doc comment that the
parser attaches to the declaration below it.

## Files

```ebnf
file          = [ "!as" Name ] { "!style" NamingRule { "," NamingRule } }
                { Declaration | Statement } ;
NamingRule    = ( "functions" | "variables" | "parameters" ) "="
                ( "camelCase" | "PascalCase" | "UPPERCASE" | "UPPER_SNAKE_CASE" ) ;

Declaration   = Link
              | Macro
              | { Attribute } [ "export" ] ( Function | Extern | Def | Enum | TypeAlias | Global ) ;
                (* attributes only above a Function or Extern *)

Attribute     = "!" ( "deprecated" [ "(" String ")" ] | "mustuse" | "test" ) ;

Macro         = [ "export" ] "macro" Name "(" [ MacroParam { "," MacroParam } ] ")"
                ( "{" { Token } "}" | "=>" Expression ) ;
MacroParam    = ( "expr" | "name" | "type" | "block" | "def" ) Name ;
                (* a "def" parameter is the macro's only one; such a macro is
                   used by Derive, and its body may use
                   "fields" "!" "(" Name "," Name ")" Block  (once per field) and
                   "nameof" "!" "(" Name ")"                  (a String) *)
MacroCall     = [ Name "." ] Name "!" "(" [ Tokens { "," Tokens } ] ")" [ Block ] ;
                (* "Alias.name!" calls an export macro of the file linked as Alias *)
Derive        = "!" "derive" "(" MacroRef { "," MacroRef } ")" ;
MacroRef      = [ Name "." ] Name ;
                (* on the line above a Def: each macro's body goes at the end
                   of the def's body *)
                (* expanded before parsing: the call is replaced by the macro's
                   body with the arguments put in (expr ones in parentheses, an
                   `=>` macro's whole body too); names the body declares get a
                   new name per expansion. A MacroCall may stand wherever the
                   expansion fits: a statement, or an expression for `=>`. *)

Link          = "link" ( String | "@" Name { "." Name } ) [ "as" Name ] ;
                (* "./file.clp", "pkg:package/file.clp", @clpp.math *)
```

## Types

```ebnf
Type          = TypePath [ "<" Type { "," Type } ">" ] ;
TypePath      = Name [ "." Name ] ;              (* Hero, Units.Hero *)
                (* built in: number float string bool void auto func any
                   i8 i16 i32 i64 u8 u16 u32 u64 f16 f32 f64
                   array<T> dictionary<K, V> optional<T> *)

TypeAlias     = "def" Name "=" TypeExpr ;        (* def Money = number *)
TypeExpr      = TypePart { "&" TypePart } ;      (* interfaces: Base & { ... } *)
TypePart      = Type | "{" { Type Name [ Params ] } "}" | "typeof" "(" Expression ")" ;
```

## Functions, defs and enums

```ebnf
Function      = [ "template" "<" TypeParams ">" ] ( Type | "auto" ) Name Params Block ;
Params        = "(" [ Type Name { "," Type Name } ] ")" ;
TypeParams    = [ "typename" ] Name { "," [ "typename" ] Name } ;
Extern        = "extern" String Type Name Params ;   (* C types only, no body *)
FuncType      = "func" "<" Type { "," Type } ">" ;  (* function type: parameters, then the result; also a C callback *)
TypeTest      = Postfix ":" ( "is" | "isnt" ) "<" Type { "|" Type } ">" ;  (* no spaces around ":" *)

Def           = [ "abstract" | "final" | "value" | "extern" ] "def" Name [ "<" TypeParams ">" ]
                [ ":" Type ] "{" { Member } "}" ;
Member        = Visibility
              | { Attribute } [ "!private" | "!public" | "private" | "public" ]
                Type ( Name [ "=" Expression ] | Name Params Block
                     | "operator" OperatorSymbol Params Block ) ;
Visibility    = "!private" | "!public" ;          (* alone on a line: a section *)
OperatorSymbol = "+" | "-" | "*" | "/" | "%" | "==" | "<" ;

Enum          = "enum" "class" Name "{" [ Variant { "," Variant } [ "," ] ] "}" ;
Variant       = Name [ "(" [ Type Name { "," Type Name } ] ")" ] ;

Global        = [ "const" ] ( Type | "auto" ) Name [ "=" Expression ] ;
```

## Statements

```ebnf
Statement     = Block
              | [ "const" ] ( Type | "auto" ) Name [ "=" Expression ]
              | "if" Condition Block { "else" "if" Condition Block } [ "else" Block ]
              | "while" Condition Block
              | "do" Block "while" Condition
              | "for" "(" ( Type | "auto" ) Name "in" Expression ")" Block
              | "guard" Condition "else" Block
              | "match" Condition "{" { Case } "}"
              | "try" Block Catch { Catch }
              | "defer" ( Block | Statement )
              | "return" [ Expression ]
              | "break" | "continue"
              | Expression ;

Block         = "{" { Statement } "}" ;
Condition     = "(" Expression ")" ;
Case          = Pattern { "," Pattern } "=>" ( Block | Statement ) ;
Pattern       = "_" | Expression
              | TypePath "::" Name "(" Binding { "," Binding } ")" ;
Binding       = Name | "_" ;
Catch         = "catch" [ "(" [ Type ] Name ")" ] Block ;
```

## Expressions

From the loosest binding to the tightest (each level is left-associative,
except assignment and the ternary):

| Level | Operators |
| --- | --- |
| 1 | `=` `+=` `-=` `*=` `/=` `%=` (right) |
| 2 | `? :` |
| 3 | `or` |
| 4 | `and` |
| 5 | `==` `!=` `<` `<=` `>` `>=` |
| 6 | `..` (range) |
| 7 | `&` `|` `^` `shl` `shr` |
| 8 | `+` `-` `.:` (join text) |
| 9 | `*` `/` `%` |
| 10 | prefix `-` `not` `!`, then postfix `++` `--`, calls, `.`, `[ ]`, `::` |

```ebnf
Expression    = Primary { Postfix } ;               (* combined by the table above *)
Postfix       = "(" [ Expression { "," Expression } ] ")"
              | "." Name | "[" Expression "]" | "::" Name
              | "++" | "--" ;
Primary       = Number | String | Template | "true" | "false" | "null"
              | Name | "@" Name | "@this"
              | "(" Expression ")"
              | "(" Type Expression ")"                (* typed value: (u8 200) *)
              | TypePath [ "<" Type { "," Type } ">" ] "{" [ Field { "," Field } ] "}"
              | "{" [ Expression { "," Expression } ] "}"            (* array *)
              | "{" [ Entry { "," Entry } ] "}"                      (* dictionary *)
              | Type "(" [ Expression { "," Expression } ] ")"     (* array<number>(1, 2) *)
              | "func" Params [ "->" Type ] Block
              | "comptime" Block ;                   (* run by the compiler; no variables, no output *)
Field         = Name "=" Expression ;
Entry         = ( Name | String | "[" Expression "]" ) "=" Expression ;

Number        = Digits [ "." Digits ] [ Suffix ] | "0x" HexDigits | "0b" BinDigits ;
Suffix        = "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64"
              | "f16" | "f32" | "f64" ;                (* 255u8, 0.5f32 *)
String        = '"' { Char } '"' | "'" { Char } "'" ;
Template      = "`" { Char | "${" Expression "}" } "`" ;
```

## Names

A name is a letter or `_`, then letters, digits and `_`. These words are
reserved and cannot be names: `and as auto bool break catch class const
continue def defer do else enum export false float for func guard if in link
match not null number or post private public report return shl shr string
template true try typename typeof void warn while`. Words such as `value`,
`abstract`, `final` and `operator` only mean something where the grammar
expects them, and are names elsewhere.
