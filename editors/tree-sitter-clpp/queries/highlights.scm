; CL++ highlights (the same roles as the VS Code TextMate grammar).
; When several patterns match a node the last one wins (tree-sitter CLI,
; Neovim), so the general patterns come first and the specific ones after.

(identifier) @variable

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ":" ";"] @punctuation.delimiter

[
  "=" "+=" "-=" "*=" "/=" "%=" "==" "!=" "<" "<=" ">" ">=" "+" "-" "*" "/"
  "%" ".:" ".." "&" "|" "^" "!" "?" "=>" "->" "++" "--" "::"
] @operator

["and" "or" "not" "shl" "shr"] @keyword.operator

[
  "def" "enum" "class" "link" "as" "export" "extern" "comptime" "macro" "const" "template"
  "typename" "typeof" "operator" "abstract" "final" "value" "private" "public"
] @keyword

[
  "if" "else" "while" "do" "for" "in" "guard" "match" "try" "catch"
  "defer" "return"
] @keyword.control
(break_statement) @keyword.control
(continue_statement) @keyword.control

(module_header "!" @keyword.directive "as" @keyword.directive name: (identifier) @module)
(style_header "!" @keyword.directive "style" @keyword.directive)
(naming_rule target: (identifier) @property convention: (identifier) @constant)
(visibility "!" @keyword)
(attribute "!" @attribute name: _ @attribute)
(macro_declaration name: (identifier) @function.macro)
(macro_parameter kind: (identifier) @type.builtin name: (identifier) @variable.parameter)
(macro_call macro: (identifier) @function.macro "!" @function.macro)
(macro_call macro: (qualified_macro) @function.macro)
(derived_macro module: (identifier) @module)
(derived_macro name: (identifier) @function.macro)
(link alias: (identifier) @module)
(std_module (identifier) @module)

(member name: (identifier) @property)
(this_member name: (identifier) @property)
(scoped name: (identifier) @constant)
(parameter name: (identifier) @variable.parameter)
(field_value name: (identifier) @property)
(shape_member name: (identifier) @property)
(field_declaration name: (identifier) @property)
(method_declaration name: (identifier) @function.method)
(function_declaration name: (identifier) @function)
(extern_declaration name: (identifier) @function)

(type_parameters (identifier) @type.parameter)
(template_header (identifier) @type.parameter)
(variant name: (identifier) @constant)
(type_alias name: (identifier) @type.definition)
(enum_declaration name: (identifier) @type.definition)
(def_declaration name: (identifier) @type.definition)

; Types, then the built-in ones on top.
(type_path (identifier) @type)
"auto" @type.builtin
(type "func" @type.builtin)
((type_path name: (identifier) @type.builtin)
 (#match? @type.builtin "^(number|float|string|bool|void|any|array|dictionary|optional|i8|i16|i32|i64|u8|u16|u32|u64|f16|f32|f64)$"))

; Calls after members, so `@Move()` and `hero.Move()` are methods.
(call function: (scoped name: (identifier) @constant))
(call function: (this_member name: (identifier) @function.method.call))
(call function: (member name: (identifier) @function.method.call))
(call function: (identifier) @function.call)
(builtin_call function: _ @function.builtin)

(this) @variable.builtin
(null) @constant.builtin
(boolean) @boolean
(number) @number
(interpolation ["${" "}"] @punctuation.special)
(template_text) @string
(template_string "`" @string)
(string) @string
(comment) @comment

(type_test_operator) @keyword.operator
