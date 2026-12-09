/**
 * Tree-sitter grammar for CL++ (Neovim, Zed, Helix, GitHub).
 * It follows docs/reference/grammar.md. It is meant for highlighting and
 * navigation: the real checks are done by clpp-boot.
 */

const PREC = {
  assign: 1,
  ternary: 2,
  or: 3,
  and: 4,
  compare: 5,
  range: 6,
  bit: 7,
  add: 8,
  mul: 9,
  unary: 10,
  postfix: 11,
  call: 12,
};

const commaSep = (rule) => optional(commaSep1(rule));
const commaSep1 = (rule) => seq(rule, repeat(seq(',', rule)));

module.exports = grammar({
  name: 'clpp',

  extras: ($) => [/\s/, $.comment],

  word: ($) => $.identifier,

  conflicts: ($) => [
    [$.field_value, $.entry],
    [$._expression, $.field_value, $.entry],
    [$._expression, $.entry],
    [$._statement, $.match_case],
    [$.expression_statement, $.collection],
    [$._expression, $.type_path],
    [$.block, $.collection],
  ],

  rules: {
    source_file: ($) => seq(optional($.module_header), repeat($.style_header), repeat($._item)),

    module_header: ($) => seq('!', 'as', field('name', $.identifier)),

    style_header: ($) => seq('!', 'style', commaSep1($.naming_rule)),
    naming_rule: ($) => seq(field('target', $.identifier), '=', field('convention', $.identifier)),

    _item: ($) => choice($.link, $.attribute, $.macro_declaration, $.export_declaration, $._declaration, $._statement),

    // `!deprecated("use Start")`, `!mustuse`, `!test` above a function or method.
    attribute: ($) => prec.right(1, choice(
      seq('!', field('name', choice('deprecated', 'mustuse', 'test')), optional(seq('(', $.string, ')'))),
      // `!derive(Describe, Lib.Equals)` above a def: macros that write members.
      seq('!', field('name', 'derive'), '(', commaSep1($.derived_macro), ')'),
    )),

    // `Describe` or, for a macro another file exports, `Lib.Describe`.
    derived_macro: ($) => seq(optional(seq(field('module', $.identifier), '.')), field('name', $.identifier)),

    // `macro swap(name a, name b) { ... }` or `macro twice(expr x) => x * 2`.
    macro_declaration: ($) => seq(
      'macro',
      field('name', $.identifier),
      '(',
      commaSep($.macro_parameter),
      ')',
      field('body', choice($.block, seq('=>', $._expression))),
    ),
    // The kind is expr, name, type, block or def.
    macro_parameter: ($) => seq(field('kind', $.identifier), field('name', $.identifier)),

    link: ($) => seq('link', field('path', choice($.string, $.std_module)), optional(seq('as', field('alias', $.identifier)))),
    std_module: ($) => seq('@', $.identifier, repeat(seq('.', $.identifier))),

    export_declaration: ($) => seq('export', choice($._declaration, $.variable_declaration, $.macro_declaration)),

    _declaration: ($) => choice($.function_declaration, $.extern_declaration, $.def_declaration, $.enum_declaration, $.type_alias),

    // ------------------------------------------------------------------ types

    type: ($) => prec.right(choice(
      seq($.type_path, optional($.type_arguments)),
      // `func<i32, i32, i32>`: a C callback, its parameters then its result.
      seq('func', optional($.type_arguments)),
      $.typeof_type,
    )),
    type_path: ($) => seq(field('name', $.identifier), optional(seq('.', $.identifier))),
    type_arguments: ($) => seq('<', commaSep1($.type), '>'),
    typeof_type: ($) => seq('typeof', '(', $._expression, ')'),

    type_alias: ($) => seq('def', field('name', $.identifier), '=', $._type_expression),
    _type_expression: ($) => seq($._type_part, repeat(seq('&', $._type_part))),
    _type_part: ($) => choice($.type, $.shape),
    shape: ($) => seq('{', repeat($.shape_member), '}'),
    shape_member: ($) => seq($._return_type, field('name', $.identifier), optional($.parameters), optional(';')),

    // ------------------------------------------- functions, defs and enums

    function_declaration: ($) => seq(
      optional($.template_header),
      $._return_type,
      field('name', $.identifier),
      $.parameters,
      field('body', $.block),
    ),
    // `extern "c" i32 abs(i32 x)`: a function of a native library, no body.
    extern_declaration: ($) => seq(
      'extern',
      field('library', $.string),
      $.type,
      field('name', $.identifier),
      $.parameters,
    ),
    _return_type: ($) => choice($.type, 'auto'),
    template_header: ($) => seq('template', '<', commaSep1(seq(optional('typename'), $.identifier)), '>'),
    parameters: ($) => seq('(', commaSep($.parameter), ')'),
    parameter: ($) => seq($.type, field('name', $.identifier)),

    def_declaration: ($) => seq(
      // `extern def Point { }`: a def laid out as a C struct.
      optional(choice('abstract', 'final', 'value', 'extern')),
      'def',
      field('name', $.identifier),
      optional($.type_parameters),
      optional(seq(':', field('base', $.type))),
      '{',
      repeat($._member),
      '}',
    ),
    type_parameters: ($) => seq('<', commaSep1(seq(optional('typename'), $.identifier)), '>'),

    _member: ($) => choice($.attribute, $.visibility, $.field_declaration, $.method_declaration, $.operator_declaration, ';'),
    visibility: ($) => choice(seq('!', choice('private', 'public')), 'private', 'public'),
    field_declaration: ($) => prec.right(seq(
      $._return_type,
      field('name', $.identifier),
      optional(seq('=', field('value', $._expression))),
    )),
    method_declaration: ($) => seq(
      $._return_type,
      field('name', $.identifier),
      $.parameters,
      field('body', $.block),
    ),
    operator_declaration: ($) => seq(
      $.type,
      'operator',
      field('operator', choice('+', '-', '*', '/', '%', '==', '<')),
      $.parameters,
      field('body', $.block),
    ),

    enum_declaration: ($) => seq(
      'enum',
      'class',
      field('name', $.identifier),
      '{',
      commaSep($.variant),
      optional(','),
      '}',
    ),
    variant: ($) => seq(field('name', $.identifier), optional(seq('(', commaSep($.parameter), ')'))),

    // ------------------------------------------------------------- statements

    _statement: ($) => choice(
      $.block,
      $.variable_declaration,
      $.if_statement,
      $.while_statement,
      $.do_statement,
      $.for_statement,
      $.guard_statement,
      $.match_statement,
      $.try_statement,
      $.defer_statement,
      $.return_statement,
      $.break_statement,
      $.continue_statement,
      $.expression_statement,
      ';',
    ),

    block: ($) => prec.dynamic(1, seq('{', repeat($._statement), '}')),
    // Inside a macro a `block` parameter stands where a block goes.
    _body: ($) => choice($.block, $.identifier),

    variable_declaration: ($) => prec.dynamic(2, prec.right(seq(
      optional('const'),
      $._return_type,
      field('name', $.identifier),
      optional(seq('=', field('value', $._expression))),
    ))),

    if_statement: ($) => prec.right(seq(
      'if',
      $.condition,
      field('consequence', $._body),
      optional(seq('else', field('alternative', choice($.if_statement, $._body)))),
    )),
    condition: ($) => seq('(', $._expression, ')'),
    while_statement: ($) => seq('while', $.condition, field('body', $._body)),
    do_statement: ($) => seq('do', field('body', $._body), 'while', $.condition),
    for_statement: ($) => seq(
      'for',
      '(',
      $._return_type,
      field('name', $.identifier),
      'in',
      field('items', $._expression),
      ')',
      field('body', $._body),
    ),
    guard_statement: ($) => seq('guard', $.condition, 'else', $.block),
    match_statement: ($) => seq('match', $.condition, '{', repeat($.match_case), '}'),
    match_case: ($) => seq(commaSep1($._expression), '=>', choice($.block, $._statement)),
    try_statement: ($) => seq('try', $.block, repeat1($.catch_clause)),
    catch_clause: ($) => seq(
      'catch',
      optional(seq('(', optional($.type), field('name', $.identifier), ')')),
      $.block,
    ),
    defer_statement: ($) => seq('defer', $._statement),
    return_statement: ($) => prec.right(seq('return', optional($._expression))),
    break_statement: (_) => 'break',
    continue_statement: (_) => 'continue',
    expression_statement: ($) => $._expression,

    // ------------------------------------------------------------ expressions

    _expression: ($) => choice(
      $.assignment,
      $.ternary,
      $.binary,
      $.unary,
      $.update,
      $.call,
      $.member,
      $.index,
      $.scoped,
      $.parenthesized_expression,
      $.typed_value,
      $.type_test,
      $.object,
      $.collection,
      $.typed_collection,
      $.lambda,
      $.comptime,
      $.macro_call,
      $.builtin_call,
      $.this_member,
      $.this,
      $.identifier,
      $.number,
      $.string,
      $.template_string,
      $.boolean,
      $.null,
    ),

    assignment: ($) => prec.right(PREC.assign, seq(
      field('left', $._expression),
      field('operator', choice('=', '+=', '-=', '*=', '/=', '%=')),
      field('right', $._expression),
    )),
    ternary: ($) => prec.right(PREC.ternary, seq($._expression, '?', $._expression, ':', $._expression)),
    binary: ($) => {
      const table = [
        [PREC.or, 'or'],
        [PREC.and, 'and'],
        [PREC.compare, choice('==', '!=', '<', '<=', '>', '>=')],
        [PREC.range, '..'],
        [PREC.bit, choice('&', '|', '^', 'shl', 'shr')],
        [PREC.add, choice('+', '-', '.:')],
        [PREC.mul, choice('*', '/', '%')],
      ];
      return choice(...table.map(([p, op]) => prec.left(p, seq(
        field('left', $._expression),
        field('operator', op),
        field('right', $._expression),
      ))));
    },
    unary: ($) => prec(PREC.unary, seq(field('operator', choice('-', 'not', '!')), $._expression)),
    update: ($) => prec(PREC.postfix, seq($._expression, choice('++', '--'))),
    call: ($) => prec(PREC.call, seq(field('function', $._expression), $.arguments)),
    arguments: ($) => seq('(', commaSep($._expression), ')'),
    member: ($) => prec(PREC.call, seq($._expression, '.', field('name', $.identifier))),
    index: ($) => prec(PREC.call, seq($._expression, '[', $._expression, ']')),
    scoped: ($) => prec(PREC.call, seq($._expression, '::', field('name', $.identifier))),
    parenthesized_expression: ($) => seq('(', $._expression, ')'),
    typed_value: ($) => seq('(', $.type, $._expression, ')'),
    // `value:is<Hero>`, `value:isnt<string | number>`: no spaces around the `:`.
    type_test: ($) => prec(PREC.call, seq(
      $._expression,
      token.immediate(':'),
      field('operator', alias(token.immediate(choice('is', 'isnt')), $.type_test_operator)),
      '<',
      $.type,
      repeat(seq('|', $.type)),
      '>',
    )),
    object: ($) => prec.dynamic(3, prec(PREC.call, seq(
      field('type', $.type),
      '{',
      // `,` or a line break between fields.
      repeat(seq($.field_value, optional(','))),
      '}',
    ))),
    field_value: ($) => seq(field('name', $.identifier), '=', $._expression),
    collection: ($) => seq('{', commaSep(choice($._expression, $.entry)), optional(','), '}'),
    entry: ($) => seq(choice($.identifier, $.string, seq('[', $._expression, ']')), '=', $._expression),
    typed_collection: ($) => prec(PREC.call, seq($.type_path, $.type_arguments, $.arguments)),
    lambda: ($) => seq('func', $.parameters, optional(seq('->', $._return_type)), $.block),
    // `comptime { return 1024 * 512 }`: run by the compiler.
    comptime: ($) => seq('comptime', $.block),
    // `swap!(x, y)`, `repeat!(3) { ... }`: replaced by the macro's code.
    macro_call: ($) => prec.right(PREC.call, seq(
      choice(seq(field('macro', $.identifier), '!'), field('macro', $.qualified_macro)),
      field('arguments', $.macro_arguments),
      optional(field('block', $.block)),
    )),
    // `Lib.swap!`: a macro another file exports (one token, so `a.b` stays a
    // member access).
    qualified_macro: ($) => token(/[A-Za-z_][A-Za-z0-9_]*\.[A-Za-z_][A-Za-z0-9_]*!/),
    // A type argument only where it cannot be an expression (`array<T>`).
    macro_arguments: ($) => seq('(', commaSep(choice($._expression, alias($._generic_type, $.type), $.block)), ')'),
    _generic_type: ($) => seq($.type_path, $.type_arguments),
    builtin_call: ($) => seq(field('function', choice('post', 'report', 'warn')), $.arguments),
    this_member: ($) => seq('@', field('name', $.identifier)),
    this: (_) => '@this',

    // ---------------------------------------------------------------- tokens

    identifier: (_) => /[A-Za-z_][A-Za-z0-9_]*/,
    number: (_) => token(choice(
      /0[xX][0-9a-fA-F_]+([iu](8|16|32|64))?/,
      /0[bB][01_]+([iu](8|16|32|64))?/,
      /[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?([iu](8|16|32|64)|f(16|32|64))?/,
    )),
    string: (_) => token(choice(
      /"([^"\\\n]|\\.)*"/,
      /'([^'\\\n]|\\.)*'/,
    )),
    // Text and ${ } parts, so a template inside ${ } works too.
    template_string: ($) => seq(
      '`',
      repeat(choice($.template_text, $.interpolation)),
      token.immediate('`'),
    ),
    template_text: (_) => token.immediate(prec(1, /([^`$\\]|\\.|\$[^{`])+|\$/)),
    interpolation: ($) => seq(token.immediate(prec(2, '${')), $._expression, '}'),
    boolean: (_) => choice('true', 'false'),
    null: (_) => 'null',

    comment: (_) => token(choice(
      prec(2, seq('<<[', /[^\]]*\]+([^>\]][^\]]*\]+)*>>/)),
      prec(2, seq('<<{', /[^}]*\}+([^>}][^}]*\}+)*>>/)),
      prec(1, /<<([^\[{\n][^\n]*)?/),
    )),
  },
});
