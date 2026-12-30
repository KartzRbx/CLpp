<<[ Checker rules ported from the Rust checker (bootstrap/runtime/types.rs)
    that need the types of values:

    - 'x': expected T, got U, assignment: ..., return value: ..., and a void
      function returning a value
    - if / while / do-while / guard / '?' needs a bool, 'not' and and/or
    - operators: comparing, joining text with +, numbers, `operator` methods
    - calls: argument count and types (functions of this file, methods,
      built-ins), calling a global that is not a function
    - defs of this file: fields in `Type { ... }`, members that do not exist,
      `!private` members, abstract defs created, value def fields changed,
      field defaults
    - enums of this file: variant fields when created and matched, match
      cases of another type, cases a match does not cover
    - arrays and dictionaries: elements of `{ ... }`, pushed values, keys,
      indexes, for-in (what can be looped over, the loop variable's type,
      defs with Items())
    - func: functions and lambdas as values
    - generic defs: `Box<number>` gives T = number to fields and methods
    - type aliases of this file: `def Handler = func` is func
    - optional<T>: reading a member of a value that may be null, giving it
      where T is expected; narrowed by `x != null`, `if (x)`, `not`,
      and/or, guard, and `if (x == null) { return }`, also on paths such
      as `box.Item`
    - linked files (linked.clp): their defs and exported functions, used as
      `Alias.Def` and `Alias.Function(...)`; a name declared in two files
      is "?"; native modules from the signatures in std/natives.txt

    Types are worked out only where they are certain: literals, variables
    declared with number, float, string, bool or a def of this file (or
    `auto` from one of those), calls to functions and methods of this file,
    fields, len(), comparisons, and/or/not, `.:` and arithmetic. Anything
    else is "?" and never gives an error, so the rules never report what the
    Rust checker does not. Defs that are generic or inherit from another
    file are "?" too.
]>>

link "../ast/ast.clp" as Ast
link "../lexer/token.clp" as TokenModule
link "./linked.clp" as Linked
link @clpp.text as Text

const string UNKNOWN = "?"
const array<string> INT_TYPES = array<string>("number", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64")

<< Characters of a name, for replacing type parameters.
const string WORD_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"

bool IsScalar(string type) {
    return type == "number" or type == "float" or type == "string" or type == "bool"
}

<< A def of this file: what the checker knows about it.
def DefModel {
    string Name
    << `def Box<T, U>`: T and U.
    array<string> TypeParams
    string Base
    bool IsAbstract
    bool IsValue
    << Own members: name, "field" or "method", field type or method return
    << type as written, parameter types as written, private.
    array<string> Names
    array<string> Kinds
    array<string> Written
    array<array<string>> Params
    array<bool> Private
}

<< An enum of this file: its variants and their fields.
def EnumModel {
    string Name
    array<string> Variants
    array<array<string>> FieldNames
    array<array<string>> FieldTypes
}

<< A member found in a def or one of its bases.
def Found {
    number Model
    number Member
}

def TypingChecker {
    array<TokenModule.Token> Tokens
    array<string> Errors
    << Innermost last: names and their types, scope by scope.
    array<array<string>> ScopeNames
    array<array<string>> ScopeTypes
    array<string> GlobalNames
    array<string> GlobalTypes
    << Functions of this file, their return types and parameter types.
    array<string> Functions
    array<string> Returns
    array<array<string>> Params
    << False for a native with `...` parameters: any number of arguments.
    array<bool> Counted
    << `Math.pi`: native constants and their types.
    array<string> Constants
    array<string> ConstantTypes
    array<DefModel> Models
    array<string> ModelNames
    << "" for a def of this file, else the alias of the file that declares it.
    array<string> ModelModules
    << Every link alias of this file.
    array<string> LinkAliases
    << `def Handler = func`: alias names and the types they stand for.
    array<string> AliasNames
    array<string> AliasTargets
    number AliasDepth
    array<EnumModel> Enums
    array<string> EnumNames
    << Checking a match pattern: `Shape::Circle` alone is allowed there.
    bool InPattern
    << Return type of the function being checked: "" outside a function,
    << "?" when it is not checked (a lambda without `->`, a generic type).
    string ReturnType
    << The def whose method is being checked, or "".
    string ThisDef

    << The same error twice on one line counts once, as in the Rust checker.
    void Error(Ast.Node node, string message) {
        string entry = @Tokens[node.StartToken].Line .: ": " .: message
        if (find(@Errors, entry) < 0) {
            push(@Errors, entry)
        }
    }

    << ------------------------------------------------------------ defs

    << The def a type names (`Hero`, or `Units.Hero` from a linked file);
    << -1 when there is none, or when two files declare that name.
    number Model(string written) {
        string type = @BaseOf(written)
        string name = type
        string module = ""
        number dot = Text.indexOf(type, ".")
        if (dot >= 0) {
            module = type[0 .. dot]
            name = type[dot + 1 .. len(type)]
        }
        number found = -1
        number i = 0
        while (i < len(@ModelNames)) {
            if (@ModelNames[i] == name) {
                if (found >= 0) {
                    return -1
                }
                found = i
            }
            i += 1
        }
        if (found >= 0 and module != "" and @ModelModules[found] != module) {
            return -1
        }
        return found
    }

    << Its bases all known (none generic), without a loop.
    bool Complete(string type) {
        number m = @Model(type)
        number steps = 0
        while (steps < 32) {
            if (m < 0) {
                return false
            }
            if (@Models[m].Base == "") {
                return true
            }
            if (Text.contains(@Models[m].Base, "<")) {
                return false
            }
            m = @Model(@Models[m].Base)
            steps += 1
        }
        return false
    }

    << `Box<number>` -> Box.
    string BaseOf(string type) {
        number open = Text.indexOf(type, "<")
        if (open < 0) {
            return type
        }
        return type[0 .. open]
    }

    << `Pair<number, Box<string>>` -> number, Box<string>.
    array<string> ArgsOf(string type) {
        array<string> args = {}
        number open = Text.indexOf(type, "<")
        if (open < 0 or not Text.endsWith(type, ">")) {
            return args
        }
        string inner = type[open + 1 .. len(type) - 1]
        while (true) {
            number comma = @TopComma(inner)
            if (comma < 0) {
                push(args, Text.trim(inner))
                return args
            }
            push(args, Text.trim(inner[0 .. comma]))
            inner = inner[comma + 1 .. len(inner)]
        }
        return args
    }

    << A member's written type with the receiver's type arguments put in
    << for the def's type parameters, then made a type.
    string Resolve(string written, string receiver, number owner) {
        array<string> params = @Models[owner].TypeParams
        if (len(params) == 0) {
            return @TypeFromName(written)
        }
        array<string> args = @ArgsOf(receiver)
        if (len(args) != len(params)) {
            return UNKNOWN
        }
        << Replace whole names only: T in `array<T>`, not in `Tag`.
        string out = ""
        string word = ""
        number i = 0
        while (i <= len(written)) {
            string c = ""
            if (i < len(written)) {
                c = written[i .. i + 1]
            }
            bool letter = c != "" and Text.contains(WORD_CHARS, c)
            if (letter) {
                word = word .: c
            } else {
                number p = find(params, word)
                if (p >= 0) {
                    out = out .: args[p]
                } else {
                    out = out .: word
                }
                word = ""
                out = out .: c
            }
            i += 1
        }
        return @TypeFromName(out)
    }

    << number, float, string, bool, a def or enum of this file, or an array
    << of one of those; else "?".
    string TypeFromName(string written) {
        if (IsScalar(written)) {
            return written
        }
        << `typeof:hero.At`: the type of a variable, then of each field.
        if (len(written) > 7 and written[0 .. 7] == "typeof:") {
            array<string> path = Text.split(written[7 .. len(written)], ".")
            string current = @NameType(path[0])
            number i = 1
            while (i < len(path) and current != UNKNOWN) {
                Found found = @Find(current, path[i])
                if (found.Model < 0 or @Models[found.Model].Kinds[found.Member] != "field") {
                    return UNKNOWN
                }
                current = @Resolve(@Models[found.Model].Written[found.Member], current, found.Model)
                i += 1
            }
            return current
        }
        number alias = find(@AliasNames, written)
        if (alias >= 0 and @AliasDepth < 16) {
            @AliasDepth += 1
            string target = @TypeFromName(@AliasTargets[alias])
            @AliasDepth -= 1
            return target
        }
        if (@Model(written) >= 0 and @Complete(written)) {
            << Messages name a def without its file: `Vec2`, not `Vec.Vec2`.
            DefModel model = @Models[@Model(written)]
            array<string> args = @ArgsOf(written)
            if (len(model.TypeParams) == 0) {
                if (len(args) > 0) {
                    return UNKNOWN
                }
                return model.Name
            }
            << `Box<number>`: every type argument must be known.
            if (len(args) != len(model.TypeParams)) {
                return UNKNOWN
            }
            array<string> known = {}
            for (string arg in args) {
                string resolved = @TypeFromName(arg)
                if (resolved == UNKNOWN) {
                    return UNKNOWN
                }
                push(known, resolved)
            }
            return model.Name .: "<" .: Text.join(known, ", ") .: ">"
        }
        if (find(@EnumNames, written) >= 0) {
            return written
        }
        if (written == "func") {
            return "func"
        }
        << `func<number, string>`: parameters, then the result.
        if (Text.startsWith(written, "func<") and Text.endsWith(written, ">")) {
            array<string> parts = @FuncParts(written)
            array<string> known = {}
            for (string part in parts) {
                string resolved = "void"
                if (part != "void") {
                    resolved = @TypeFromName(part)
                }
                if (resolved == UNKNOWN) {
                    return UNKNOWN
                }
                push(known, resolved)
            }
            return "func<" .: Text.join(known, ", ") .: ">"
        }
        if (Text.startsWith(written, "optional<") and Text.endsWith(written, ">")) {
            string inner = @TypeFromName(written[9 .. len(written) - 1])
            if (inner != UNKNOWN) {
                return "optional<" .: inner .: ">"
            }
            return UNKNOWN
        }
        if (Text.startsWith(written, "array<") and Text.endsWith(written, ">")) {
            string inner = @TypeFromName(written[6 .. len(written) - 1])
            if (inner != UNKNOWN) {
                return "array<" .: inner .: ">"
            }
        }
        if (Text.startsWith(written, "dictionary<") and Text.endsWith(written, ">")) {
            string inner = written[11 .. len(written) - 1]
            number comma = @TopComma(inner)
            if (comma >= 0) {
                string key = @TypeFromName(Text.trim(inner[0 .. comma]))
                string value = @TypeFromName(Text.trim(inner[comma + 1 .. len(inner)]))
                if (key != UNKNOWN and value != UNKNOWN) {
                    << Written as the Rust checker shows it: `dictionary<K, V>`.
                    return "dictionary<" .: key .: ", " .: value .: ">"
                }
            }
        }
        return UNKNOWN
    }

    << The first comma not inside `< >`, or -1.
    << `func<a, b, c>` -> { "a", "b", "c" }, split at the top-level commas.
    array<string> FuncParts(string type) {
        array<string> parts = {}
        string rest = type[5 .. len(type) - 1]
        while (true) {
            number comma = @TopComma(rest)
            if (comma < 0) {
                push(parts, Text.trim(rest))
                return parts
            }
            push(parts, Text.trim(rest[0 .. comma]))
            rest = rest[comma + 1 .. len(rest)]
        }
        return parts
    }

    << The type of a function used as a value: `func<params..., result>`,
    << or plain `func` when a part is not known.
    string FunctionValue(array<string> params, string result) {
        array<string> parts = {}
        for (string param in params) {
            string resolved = @TypeFromName(param)
            if (resolved == UNKNOWN) {
                return "func"
            }
            push(parts, resolved)
        }
        if (result == UNKNOWN or result == "") {
            return "func"
        }
        push(parts, result)
        return "func<" .: Text.join(parts, ", ") .: ">"
    }

    << Calling a value of type `func<params..., result>`: the arguments are
    << checked and the result is the declared one. "" for any other type.
    string FuncCall(Ast.Node node, string name, string type) {
        if (not Text.startsWith(type, "func<")) {
            return ""
        }
        array<string> parts = @FuncParts(type)
        string result = pop(parts)
        @Arguments(node, name, parts, true)
        return result
    }

    number TopComma(string text) {
        number depth = 0
        number i = 0
        while (i < len(text)) {
            string c = text[i .. i + 1]
            if (c == "<") {
                depth += 1
            } else if (c == ">") {
                depth -= 1
            } else if (c == "," and depth == 0) {
                return i
            }
            i += 1
        }
        return -1
    }

    << `dictionary<string, number>` -> string (Key) or number (Value); "".
    string DictionaryPart(string type, bool key) {
        if (not Text.startsWith(type, "dictionary<")) {
            return ""
        }
        string inner = type[11 .. len(type) - 1]
        number comma = @TopComma(inner)
        if (comma < 0) {
            return ""
        }
        if (key) {
            return Text.trim(inner[0 .. comma])
        }
        return Text.trim(inner[comma + 1 .. len(inner)])
    }

    << Text, arrays and dictionaries are collections for len/find/remove.
    bool IsCollection(string type) {
        return @Element(type) != "" or @DictionaryPart(type, true) != ""
    }

    << Not usable as a condition: numbers, text, null, functions.
    bool NotCondition(string type) {
        return (IsScalar(type) and type != "bool") or type == "null" or type == "func" or Text.startsWith(type, "func<")
    }

    bool IsEnum(string type) {
        return find(@EnumNames, type) >= 0
    }

    << `array<number>` -> number; "" when the type is not an array.
    string Element(string type) {
        if (Text.startsWith(type, "array<") and Text.endsWith(type, ">")) {
            return type[6 .. len(type) - 1]
        }
        return ""
    }

    bool IsDef(string type) {
        return @Model(type) >= 0
    }

    bool IsSubclass(string child, string parent) {
        number target = @Model(parent)
        if (target < 0) {
            return false
        }
        number m = @Model(child)
        number steps = 0
        while (steps < 32) {
            if (m < 0 or @Models[m].Base == "") {
                return false
            }
            m = @Model(@Models[m].Base)
            if (m == target) {
                return true
            }
            steps += 1
        }
        return false
    }

    << `optional<Player>` -> Player; "" when the type is not optional.
    string Inner(string type) {
        if (Text.startsWith(type, "optional<") and Text.endsWith(type, ">")) {
            return type[9 .. len(type) - 1]
        }
        return ""
    }

    << The Rust checker's `assignable` (no subclasses).
    bool Assignable(string target, string actual) {
        if (target == UNKNOWN or actual == UNKNOWN or target == actual) {
            return true
        }
        string inner = @Inner(target)
        if (inner != "") {
            return actual == "null" or @Assignable(inner, actual) or (@Inner(actual) != "" and @Assignable(inner, @Inner(actual)))
        }
        if (@Inner(actual) != "") {
            << May be null: check with `!= null` first.
            return false
        }
        if (target == "float" and actual == "number") {
            return true
        }
        if (actual == "null") {
            return not (target == "number" or target == "float" or target == "bool")
        }
        << `Box { }` carries no type arguments: it fits any Box<...>.
        if (@BaseOf(target) == @BaseOf(actual) and (len(@ArgsOf(target)) == 0 or len(@ArgsOf(actual)) == 0)) {
            return true
        }
        return false
    }

    << What `mismatch` accepts: assignable, or a def that inherits from it.
    bool Fits(string target, string actual) {
        string inner = @Inner(target)
        if (inner == "") {
            inner = target
        }
        return @Assignable(target, actual) or @IsSubclass(actual, inner)
    }

    << A member of the def or of one of its bases (Model -1 when none).
    Found Find(string type, string member) {
        number m = @Model(type)
        number steps = 0
        while (steps < 32) {
            if (m < 0) {
                return Found { Model = -1, Member = -1 }
            }
            number i = find(@Models[m].Names, member)
            if (i >= 0) {
                return Found { Model = m, Member = i }
            }
            if (@Models[m].Base == "") {
                return Found { Model = -1, Member = -1 }
            }
            m = @Model(@Models[m].Base)
            steps += 1
        }
        return Found { Model = -1, Member = -1 }
    }

    << Private members are seen only by methods of their def and its heirs.
    bool CanSee(Found found) {
        DefModel owner = @Models[found.Model]
        if (not owner.Private[found.Member]) {
            return true
        }
        return @ThisDef != "" and (@ThisDef == owner.Name or @IsSubclass(@ThisDef, owner.Name))
    }

    << `value.Member` where value has a def type: the member's type, or "?"
    << after an error. `quiet` checks nothing (used for operators).
    string Member(Ast.Node node, string type, string member, bool fromThis) {
        Found found = @Find(type, member)
        if (found.Model < 0) {
            if (not fromThis) {
                @Error(node, type .: " has no member '" .: member .: "'")
            }
            return UNKNOWN
        }
        DefModel owner = @Models[found.Model]
        if (not @CanSee(found)) {
            @Error(node, owner.Kinds[found.Member] .: " '" .: member .: "' is private in " .: owner.Name)
            return UNKNOWN
        }
        if (owner.Kinds[found.Member] == "field") {
            return @Resolve(owner.Written[found.Member], type, found.Model)
        }
        return UNKNOWN
    }

    << `Type { Field = value }`: each value against its field.
    void Construct(Ast.Node node, string type, array<Ast.Node> fields, number from) {
        number i = from
        while (i < len(fields)) {
            Ast.Node field = fields[i]
            string name = field.Name
            Ast.Node value = field
            if (field.Kind == Ast.NodeKind::FieldInitializer) {
                value = field.Children[0]
            } else {
                << A `{ Name = value }` entry: key, then value.
                name = field.Children[0].Name
                value = field.Children[1]
            }
            string actual = @TypeOf(value)
            Found found = @Find(type, name)
            if (found.Model < 0 or @Models[found.Model].Kinds[found.Member] != "field") {
                @Error(node, "def " .: type .: " has no field '" .: name .: "'")
            } else {
                DefModel owner = @Models[found.Model]
                if (not @CanSee(found)) {
                    @Error(node, "field '" .: name .: "' is private in " .: owner.Name)
                }
                string target = @Resolve(owner.Written[found.Member], type, found.Model)
                if (not @Fits(target, actual)) {
                    @Error(value, "field '" .: name .: "': expected " .: target .: ", got " .: actual)
                }
            }
            i += 1
        }
    }

    << `{ Name = 1 }` written where a def is expected.
    bool FieldLiteral(Ast.Node node) {
        if (node.Kind != Ast.NodeKind::DictionaryLiteral or len(node.Children) == 0) {
            return false
        }
        for (Ast.Node entry in node.Children) {
            if (len(entry.Children) < 2 or entry.Children[0].Kind != Ast.NodeKind::IdentifierExpression or entry.Children[0].Value != "bare") {
                return false
            }
        }
        return true
    }

    << `p.X = 1` / `p.X++` where p is a value def.
    void ValueWrite(Ast.Node node, Ast.Node target) {
        if (target.Kind != Ast.NodeKind::MemberExpression or target.Name == "[]") {
            return
        }
        Ast.Node base = target.Children[0]
        string type = UNKNOWN
        if (base.Kind == Ast.NodeKind::ThisExpression) {
            type = @ThisDef
        } else {
            type = @Known(base)
        }
        number m = @Model(type)
        if (m >= 0 and @Models[m].IsValue) {
            @Error(node, type .: " is a value def: field '" .: target.Name .: "' cannot change")
        }
    }

    << ------------------------------------------------------------ operators

    << Operators on two values, as the Rust checker's `binary`.
    string Binary(Ast.Node node, string left, string right) {
        string op = node.Name
        << `a + b` on a def: its `operator +` decides.
        string method = ""
        bool swap = op == ">" or op == "<="
        match (op) {
            "+" => method = "__add"
            "-" => method = "__sub"
            "*" => method = "__mul"
            "/" => method = "__div"
            "%" => method = "__mod"
            "==", "!=" => method = "__eq"
            "<", ">", "<=", ">=" => method = "__lt"
            _ => {}
        }
        if (method != "") {
            string receiver = left
            string argument = right
            if (swap) {
                receiver = right
                argument = left
            }
            bool equality = op == "==" or op == "!="
            if (@IsDef(receiver) and not (equality and (argument == "null" or argument == UNKNOWN))) {
                if (not @Complete(receiver)) {
                    return UNKNOWN
                }
                Found found = @Find(receiver, method)
                if (found.Model >= 0) {
                    DefModel owner = @Models[found.Model]
                    array<string> params = owner.Params[found.Member]
                    if (len(params) > 0) {
                        string param = @Resolve(params[0], receiver, found.Model)
                        if (not @Fits(param, argument)) {
                            @Error(node, "operator " .: op .: " of " .: receiver .: " takes " .: param .: ", got " .: argument)
                        }
                    }
                    if (equality or op == "<" or op == ">" or op == "<=" or op == ">=") {
                        return "bool"
                    }
                    return @Resolve(owner.Written[found.Member], receiver, found.Model)
                }
                if (not equality) {
                    @Error(node, receiver .: " has no operator " .: op)
                    return UNKNOWN
                }
            } else if (@IsDef(receiver) or @IsDef(argument)) {
                if (not @Complete(receiver) and @IsDef(receiver)) {
                    return UNKNOWN
                }
            }
        }
        << A def that is not complete: nothing certain.
        if ((@IsDef(left) and not @Complete(left)) or (@IsDef(right) and not @Complete(right))) {
            return UNKNOWN
        }
        bool known = left != UNKNOWN and right != UNKNOWN
        bool numbers = (left == "number" or left == "float") and (right == "number" or right == "float")
        match (op) {
            ".:" => return "string"
            ".." => return "range"
            "==", "!=" => {
                bool plain = left != UNKNOWN and left != "null" and right != UNKNOWN and right != "null"
                if (plain and not @Assignable(left, right) and not @Assignable(right, left)) {
                    string outcome = "false"
                    if (op == "!=") {
                        outcome = "true"
                    }
                    @Error(node, "comparing " .: left .: " with " .: right .: " is always " .: outcome)
                }
                return "bool"
            }
            "and", "or" => {
                for (string side in { left, right }) {
                    if (@NotCondition(side)) {
                        @Error(node, "'" .: op .: "' needs bool values (or optionals), got " .: side)
                    }
                }
                return "bool"
            }
            "<", "<=", ">", ">=" => {
                bool ok = numbers or (left == "string" and right == "string")
                if (known and not ok) {
                    @Error(node, "cannot compare " .: left .: " with " .: right)
                }
                return "bool"
            }
            "+", "-", "*", "/", "%" => {
                if (known and (left == "string" or right == "string") and op == "+") {
                    @Error(node, "'+' does not join text, use '.:'")
                    return "string"
                }
                if (known and not numbers) {
                    @Error(node, "'" .: op .: "' needs numbers, got " .: left .: " and " .: right)
                    return UNKNOWN
                }
                if (numbers and (left == "float" or right == "float")) {
                    return "float"
                }
                if (left == "number" and right == "number") {
                    return "number"
                }
                return UNKNOWN
            }
            _ => return UNKNOWN
        }
        return UNKNOWN
    }

    << ------------------------------------------------------------ narrowing

    << `box.Item`, `@Context`, `a.b.c`: a path narrowing can remember; "".
    string PathKey(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::IdentifierExpression => return node.Name
            Ast.NodeKind::ThisExpression => return "@this"
            Ast.NodeKind::MemberExpression => {
                if (node.Name == "[]") {
                    return ""
                }
                string base = @PathKey(node.Children[0])
                if (base == "") {
                    return ""
                }
                return base .: "." .: node.Name
            }
            _ => return ""
        }
        return ""
    }

    << The type of a path, without reporting anything.
    string PathType(Ast.Node node) {
        string key = @PathKey(node)
        if (key != "" and @IsLocal(key)) {
            return @LocalType(key)
        }
        match (node.Kind) {
            Ast.NodeKind::IdentifierExpression => {
                number g = find(@GlobalNames, node.Name)
                if (g >= 0) {
                    return @GlobalTypes[g]
                }
                return UNKNOWN
            }
            Ast.NodeKind::ThisExpression => return @ThisDef
            Ast.NodeKind::MemberExpression => {
                if (node.Name == "[]") {
                    return UNKNOWN
                }
                string base = @PathType(node.Children[0])
                if (not @IsDef(base) or not @Complete(base)) {
                    return UNKNOWN
                }
                Found found = @Find(base, node.Name)
                if (found.Model < 0 or @Models[found.Model].Kinds[found.Member] != "field") {
                    return UNKNOWN
                }
                return @Resolve(@Models[found.Model].Written[found.Member], base, found.Model)
            }
            _ => return UNKNOWN
        }
        return UNKNOWN
    }

    << `x` (as key|type) when one side is a path of an optional type and the
    << other is null.
    array<string> NullCompared(Ast.Node a, Ast.Node b) {
        array<string> out = {}
        Ast.Node value = a
        bool aNull = a.Kind == Ast.NodeKind::LiteralExpression and a.Value == "null"
        bool bNull = b.Kind == Ast.NodeKind::LiteralExpression and b.Value == "null"
        if (bNull) {
            value = a
        } else if (aNull) {
            value = b
        } else {
            return out
        }
        string key = @PathKey(value)
        if (key == "") {
            return out
        }
        string inner = @Inner(@PathType(value))
        if (inner != "") {
            push(out, key .: "|" .: inner)
        }
        return out
    }

    << Paths that are not null when the condition is true.
    array<string> Narrowed(Ast.Node c) {
        array<string> out = {}
        if (c.Kind == Ast.NodeKind::BinaryExpression and c.Name == "and") {
            for (string x in @Narrowed(c.Children[0])) {
                push(out, x)
            }
            for (string x in @Narrowed(c.Children[1])) {
                push(out, x)
            }
            return out
        }
        if (c.Kind == Ast.NodeKind::BinaryExpression and c.Name == "!=") {
            return @NullCompared(c.Children[0], c.Children[1])
        }
        if (c.Kind == Ast.NodeKind::IsExpression and c.Name == "is") {
            return @NarrowedTo(c)
        }
        if (c.Kind == Ast.NodeKind::UnaryExpression and (c.Name == "not" or c.Name == "!")) {
            return @NarrowedWhenFalse(c.Children[0])
        }
        if (c.Kind == Ast.NodeKind::IdentifierExpression or (c.Kind == Ast.NodeKind::MemberExpression and c.Name != "[]")) {
            Ast.Node none = Ast.Node { Kind = Ast.NodeKind::LiteralExpression, Name = "", TypeName = "", Value = "null", StartToken = c.StartToken, EndToken = c.EndToken, Children = {}, Docs = {} }
            return @NullCompared(c, none)
        }
        return out
    }

    << Paths that are not null when the condition is false.
    array<string> NarrowedWhenFalse(Ast.Node c) {
        array<string> out = {}
        if (c.Kind == Ast.NodeKind::BinaryExpression and c.Name == "or") {
            for (string x in @NarrowedWhenFalse(c.Children[0])) {
                push(out, x)
            }
            for (string x in @NarrowedWhenFalse(c.Children[1])) {
                push(out, x)
            }
            return out
        }
        if (c.Kind == Ast.NodeKind::BinaryExpression and c.Name == "==") {
            return @NullCompared(c.Children[0], c.Children[1])
        }
        if (c.Kind == Ast.NodeKind::IsExpression and c.Name == "isnt") {
            return @NarrowedTo(c)
        }
        if (c.Kind == Ast.NodeKind::UnaryExpression and (c.Name == "not" or c.Name == "!")) {
            return @Narrowed(c.Children[0])
        }
        return out
    }

    << `x:is<Circle>` with one type: the path x has that type.
    array<string> NarrowedTo(Ast.Node c) {
        array<string> out = {}
        string key = @PathKey(c.Children[0])
        if (key != "" and not Text.contains(c.TypeName, "|")) {
            push(out, key .: "|" .: @TypeFromName(c.TypeName))
        }
        return out
    }

    << What `value:is<target>` can give: 0 never, 1 maybe, 2 always (only
    << numbers and bools, which are never null). The Rust checker's is_verdict.
    number IsVerdict(string value, string target) {
        if (value == UNKNOWN or target == UNKNOWN or value == "null") {
            return 1
        }
        if (@Inner(value) != "") {
            number inner = @IsVerdict(@Inner(value), target)
            if (inner > 1) {
                return 1
            }
            return inner
        }
        if (@Inner(target) != "") {
            return @IsVerdict(value, @Inner(target))
        }
        string valueKind = @TypeKind(value)
        string targetKind = @TypeKind(target)
        if (valueKind == "" or targetKind == "") {
            return 1
        }
        if (value == target) {
            if (valueKind == "int" or valueKind == "float" or valueKind == "bool") {
                return 2
            }
            return 1
        }
        if (valueKind == "def" and targetKind == "def") {
            if (@IsSubclass(value, target) or @IsSubclass(target, value)) {
                return 1
            }
            return 0
        }
        if (valueKind == targetKind) {
            return 1
        }
        return 0
    }

    << "int", "float", "string", "bool", "array", "dictionary", "func",
    << "def", or "" when not followed (enums, interfaces, type parameters).
    string TypeKind(string type) {
        string base = @BaseOf(type)
        if (base == "float" or base == "f64" or base == "f32" or base == "f16") {
            return "float"
        }
        if (find(INT_TYPES, base) >= 0) {
            return "int"
        }
        if (base == "string" or base == "bool" or base == "array" or base == "dictionary" or base == "func") {
            return base
        }
        if (@IsDef(type)) {
            return "def"
        }
        return ""
    }

    << Declares each "key|type" in the innermost scope.
    void DeclareAll(array<string> entries) {
        for (string entry in entries) {
            number bar = Text.lastIndexOf(entry, "|")
            @Declare(entry[0 .. bar], entry[bar + 1 .. len(entry)])
        }
    }

    << ------------------------------------------------------------ scopes

    void Open() {
        push(@ScopeNames, array<string>())
        push(@ScopeTypes, array<string>())
    }

    void Close() {
        pop(@ScopeNames)
        pop(@ScopeTypes)
    }

    void Declare(string name, string type) {
        if (name != "" and len(@ScopeNames) > 0) {
            push(@ScopeNames[len(@ScopeNames) - 1], name)
            push(@ScopeTypes[len(@ScopeTypes) - 1], type)
        }
    }

    string LocalType(string name) {
        number depth = len(@ScopeNames) - 1
        while (depth >= 0) {
            number i = len(@ScopeNames[depth]) - 1
            while (i >= 0) {
                if (@ScopeNames[depth][i] == name) {
                    return @ScopeTypes[depth][i]
                }
                i -= 1
            }
            depth -= 1
        }
        return UNKNOWN
    }

    << The type a variable was declared with, below what a check proved.
    string Unproven(string name) {
        string proven = @LocalType(name)
        number depth = len(@ScopeNames) - 1
        while (depth >= 0) {
            number i = len(@ScopeNames[depth]) - 1
            while (i >= 0) {
                if (@ScopeNames[depth][i] == name and @ScopeTypes[depth][i] != proven) {
                    return @ScopeTypes[depth][i]
                }
                i -= 1
            }
            depth -= 1
        }
        number g = find(@GlobalNames, name)
        if (g >= 0) {
            return @GlobalTypes[g]
        }
        return UNKNOWN
    }

    bool IsLocal(string name) {
        for (array<string> scope in @ScopeNames) {
            if (find(scope, name) >= 0) {
                return true
            }
        }
        return false
    }

    string NameType(string name) {
        if (@IsLocal(name)) {
            return @LocalType(name)
        }
        number g = find(@GlobalNames, name)
        if (g >= 0) {
            return @GlobalTypes[g]
        }
        return UNKNOWN
    }

    << A value used as a condition: bool, or anything that may be absent
    << (objects too). Numbers, text and null are not.
    void Condition(Ast.Node node, string what) {
        string type = @TypeOf(node)
        if (@NotCondition(type)) {
            @Error(node, what .: " needs a bool, got " .: type)
        }
    }

    string Literal(Ast.Node node) {
        string text = node.Value
        if (text == "true" or text == "false") {
            return "bool"
        }
        if (text == "null") {
            return "null"
        }
        if (Text.startsWith(text, "\"")) {
            return "string"
        }
        if (text == "") {
            return UNKNOWN
        }
        if (Text.startsWith(text, "0x") or Text.startsWith(text, "0b") or Text.startsWith(text, "0X") or Text.startsWith(text, "0B")) {
            return "number"
        }
        if (Text.contains(text, ".") or Text.contains(text, "e") or Text.contains(text, "E")) {
            return "float"
        }
        return "number"
    }

    << The type of `value.Name`'s value part, where value may be `@this`.
    string BaseType(Ast.Node base) {
        if (base.Kind == Ast.NodeKind::ThisExpression) {
            return @ThisDef
        }
        return @TypeOf(base)
    }

    << ------------------------------------------------------------ values

    << The value's type; checks what is inside it on the way.
    string TypeOf(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::LiteralExpression => return @Literal(node)
            Ast.NodeKind::IdentifierExpression => {
                if (node.Value == "bare" or node.Value == "wildcard") {
                    return UNKNOWN
                }
                << A function of this file used as a value.
                if (not @IsLocal(node.Name) and find(@GlobalNames, node.Name) < 0 and find(@Functions, node.Name) >= 0) {
                    number f = find(@Functions, node.Name)
                    return @FunctionValue(@Params[f], @Returns[f])
                }
                return @NameType(node.Name)
            }
            Ast.NodeKind::ThisExpression => {
                if (@ThisDef != "" and @Complete(@ThisDef)) {
                    return @ThisDef
                }
                return UNKNOWN
            }
            Ast.NodeKind::UnaryExpression => {
                if (node.TypeName == "postfix") {
                    @ValueWrite(node, node.Children[0])
                }
                string inner = @TypeOf(node.Children[0])
                if (node.Name == "not" or node.Name == "!") {
                    if (@NotCondition(inner)) {
                        @Error(node, "'not' needs a bool (or an optional), got " .: inner)
                    }
                    return "bool"
                }
                if (node.Name == "-" and node.TypeName != "postfix" and @IsDef(inner)) {
                    if (not @Complete(inner)) {
                        return UNKNOWN
                    }
                    Found found = @Find(inner, "__neg")
                    if (found.Model < 0) {
                        @Error(node, inner .: " has no operator - (negation)")
                        return UNKNOWN
                    }
                    return @TypeFromName(@Models[found.Model].Written[found.Member])
                }
                if (inner == "number" or inner == "float") {
                    return inner
                }
                return UNKNOWN
            }
            Ast.NodeKind::BinaryExpression => {
                string left = @TypeOf(node.Children[0])
                << `x != null and x.Ready`: the right side knows what the left proved;
                << after `or`, what the left being false proved.
                @Open()
                if (node.Name == "and") {
                    @DeclareAll(@Narrowed(node.Children[0]))
                } else if (node.Name == "or") {
                    @DeclareAll(@NarrowedWhenFalse(node.Children[0]))
                }
                string right = @TypeOf(node.Children[1])
                @Close()
                return @Binary(node, left, right)
            }
            Ast.NodeKind::Assignment => {
                Ast.Node target = node.Children[0]
                @ValueWrite(node, target)
                string targetType = @TypeOf(target)
                string valueType = @TypeOf(node.Children[1])
                << `while (item != null) { item = item.Next }`: the check holds until
                << the variable gets another value.
                if (node.Name == "=" and target.Kind == Ast.NodeKind::IdentifierExpression and @IsLocal(target.Name)) {
                    string wide = @Unproven(target.Name)
                    if (targetType != UNKNOWN and @Inner(wide) == targetType) {
                        targetType = wide
                        if (valueType != @Inner(wide)) {
                            @Declare(target.Name, wide)
                        }
                    }
                }
                bool named = target.Kind == Ast.NodeKind::IdentifierExpression or target.Kind == Ast.NodeKind::MemberExpression
                if (node.Name == "=" and named and not @Fits(targetType, valueType)) {
                    @Error(node, "assignment: expected " .: targetType .: ", got " .: valueType)
                }
                return targetType
            }
            Ast.NodeKind::ConditionalExpression => {
                @Condition(node.Children[0], "'?'")
                << `who ? who.Name : "none"`: each branch knows what the condition proved.
                @Open()
                @DeclareAll(@Narrowed(node.Children[0]))
                string yes = @TypeOf(node.Children[1])
                @Close()
                @Open()
                @DeclareAll(@NarrowedWhenFalse(node.Children[0]))
                string no = @TypeOf(node.Children[2])
                @Close()
                if (yes == no) {
                    return yes
                }
                return UNKNOWN
            }
            Ast.NodeKind::CallExpression => return @Call(node)
            Ast.NodeKind::TypedExpression => {
                @TypeOf(node.Children[0])
                return @TypeFromName(node.TypeName)
            }
            Ast.NodeKind::IsExpression => {
                string value = @TypeOf(node.Children[0])
                bool never = true
                for (string written in Text.split(node.TypeName, "|")) {
                    if (@IsVerdict(value, @TypeFromName(Text.trim(written))) != 0) {
                        never = false
                    }
                }
                if (never) {
                    string result = "false"
                    if (node.Name == "isnt") {
                        result = "true"
                    }
                    @Error(node, "this type test is always " .: result .: ": the value is a " .: value)
                }
                return "bool"
            }
            Ast.NodeKind::LambdaExpression => {
                @Function(node, true)
                array<string> params = {}
                for (Ast.Node child in node.Children) {
                    if (child.Kind == Ast.NodeKind::Parameter) {
                        push(params, child.TypeName)
                    }
                }
                string result = "void"
                if (node.TypeName != "void") {
                    result = @TypeFromName(node.TypeName)
                }
                return @FunctionValue(params, result)
            }
            Ast.NodeKind::ComptimeExpression => {
                << Its returns are not checked against a type (TypeName is "").
                @Function(node, true)
                return UNKNOWN
            }
            Ast.NodeKind::MemberExpression => {
                Ast.Node base = node.Children[0]
                if (node.Name == "[]") {
                    << `items[i]`: an element; `text[i]`: text.
                    string collection = @TypeOf(base)
                    string key = @TypeOf(node.Children[1])
                    if (collection == "string") {
                        return "string"
                    }
                    string element = @Element(collection)
                    if (element != "" and key == "range") {
                        return collection
                    }
                    if (element != "") {
                        if (key != UNKNOWN and key != "number") {
                            @Error(node, "array index must be a number, got " .: key)
                        }
                        return element
                    }
                    string keyType = @DictionaryPart(collection, true)
                    if (keyType != "") {
                        if (not @Fits(keyType, key)) {
                            @Error(node, "dictionary key: expected " .: keyType .: ", got " .: key)
                        }
                        return @DictionaryPart(collection, false)
                    }
                    if (IsScalar(collection) and collection != "string" or @IsDef(collection)) {
                        @Error(node, "cannot index " .: collection .: ": only text, arrays and dictionaries have '[ ]'")
                    }
                    return UNKNOWN
                }
                << `Math.pi`: a native constant.
                if (base.Kind == Ast.NodeKind::IdentifierExpression and not @IsLocal(base.Name) and find(@LinkAliases, base.Name) >= 0) {
                    number constant = find(@Constants, base.Name .: "." .: node.Name)
                    if (constant >= 0) {
                        return @ConstantTypes[constant]
                    }
                    return UNKNOWN
                }
                << `if (box.Item != null) { box.Item... }`: the path was narrowed.
                string key = @PathKey(node)
                if (Text.contains(key, ".") and @IsLocal(key)) {
                    @Known(base)
                    return @LocalType(key)
                }
                string type = @BaseType(base)
                if (@Inner(type) != "") {
                    @Error(node, "'" .: node.Name .: "' is read from a value that may be null (" .: type .: ")")
                    return UNKNOWN
                }
                if (@IsDef(type) and @Complete(type)) {
                    return @Member(node, type, node.Name, base.Kind == Ast.NodeKind::ThisExpression)
                }
                return UNKNOWN
            }
            Ast.NodeKind::ScopeExpression => {
                Ast.Node owner = node.Children[0]
                if (owner.Kind != Ast.NodeKind::IdentifierExpression or not @IsEnum(owner.Name)) {
                    return UNKNOWN
                }
                EnumModel e = @Enums[find(@EnumNames, owner.Name)]
                number v = find(e.Variants, node.Name)
                if (v >= 0 and len(e.FieldTypes[v]) > 0 and not @InPattern) {
                    @Error(node, e.Name .: "::" .: node.Name .: " has fields: create it with " .: e.Name .: "::" .: node.Name .: "(...)")
                }
                return e.Name
            }
            Ast.NodeKind::ObjectConstruction => {
                Ast.Node path = node.Children[0]
                string type = UNKNOWN
                if (path.TypeName != "") {
                    << `Box<number> { ... }`, `Boxes.Box<number> { ... }`
                    type = @TypeFromName(path.TypeName)
                } else if (path.Kind == Ast.NodeKind::IdentifierExpression) {
                    type = @TypeFromName(path.Name)
                } else if (path.Kind == Ast.NodeKind::MemberExpression and path.Children[0].Kind == Ast.NodeKind::IdentifierExpression) {
                    type = @TypeFromName(path.Children[0].Name .: "." .: path.Name)
                }
                if (not @IsDef(type)) {
                    number i = 1
                    while (i < len(node.Children)) {
                        @TypeOf(node.Children[i])
                        i += 1
                    }
                    return UNKNOWN
                }
                if (@Models[@Model(type)].IsAbstract) {
                    @Error(node, @Models[@Model(type)].Name .: " is abstract: it is only a base, it cannot be created")
                }
                @Construct(node, type, node.Children, 1)
                return type
            }
            _ => {
                for (Ast.Node child in node.Children) {
                    @TypeOf(child)
                }
                return UNKNOWN
            }
        }
        return UNKNOWN
    }

    << Arguments against parameter types: "argument 1 of Name: ...".
    void Arguments(Ast.Node node, string name, array<string> params, bool check) {
        @CountedArguments(node, name, params, check, check)
    }

    void CountedArguments(Ast.Node node, string name, array<string> params, bool check, bool counted) {
        number count = len(node.Children) - 1
        if (counted and len(params) != count) {
            @Error(node, name .: " expects " .: len(params) .: " argument(s), got " .: count)
        }
        number a = 1
        while (a < len(node.Children)) {
            string actual = @TypeOf(node.Children[a])
            if (check and a - 1 < len(params)) {
                string expected = @TypeFromName(params[a - 1])
                if (not @Fits(expected, actual)) {
                    @Error(node, "argument " .: a .: " of " .: name .: ": expected " .: expected .: ", got " .: actual)
                }
            }
            a += 1
        }
    }

    << Arguments of a method: its parameter types with the receiver's type
    << arguments put in.
    void MethodArguments(Ast.Node node, string name, array<string> params, string receiver, number owner) {
        array<string> resolved = {}
        for (string param in params) {
            string type = @Resolve(param, receiver, owner)
            << Resolve gives a type; Arguments reads written names, and every
            << resolved type reads back as itself.
            push(resolved, type)
        }
        @Arguments(node, name, resolved, true)
    }

    string Call(Ast.Node node) {
        Ast.Node callee = node.Children[0]
        << `value.Method(...)` on a def of this file.
        if (callee.Kind == Ast.NodeKind::MemberExpression and callee.Name != "[]") {
            Ast.Node base = callee.Children[0]
            << `Units.Make(...)`: a function of a linked file.
            if (base.Kind == Ast.NodeKind::IdentifierExpression and not @IsLocal(base.Name) and find(@LinkAliases, base.Name) >= 0) {
                number linked = find(@Functions, base.Name .: "." .: callee.Name)
                if (linked >= 0) {
                    @CountedArguments(node, callee.Name, @Params[linked], true, @Counted[linked])
                    return @Returns[linked]
                }
                @Arguments(node, "", {}, false)
                return UNKNOWN
            }
            string type = @BaseType(base)
            if (@Inner(type) != "") {
                @Error(callee, "'" .: callee.Name .: "' is read from a value that may be null (" .: type .: ")")
                @Arguments(node, "", {}, false)
                return UNKNOWN
            }
            if (@IsDef(type) and @Complete(type)) {
                Found found = @Find(type, callee.Name)
                if (found.Model < 0) {
                    if (base.Kind != Ast.NodeKind::ThisExpression) {
                        @Error(callee, type .: " has no member '" .: callee.Name .: "'")
                    }
                    @Arguments(node, callee.Name, {}, false)
                    return UNKNOWN
                }
                DefModel owner = @Models[found.Model]
                if (not @CanSee(found)) {
                    @Error(callee, owner.Kinds[found.Member] .: " '" .: callee.Name .: "' is private in " .: owner.Name)
                    @Arguments(node, callee.Name, {}, false)
                    return UNKNOWN
                }
                if (owner.Kinds[found.Member] == "method") {
                    @MethodArguments(node, callee.Name, owner.Params[found.Member], type, found.Model)
                    return @Resolve(owner.Written[found.Member], type, found.Model)
                }
                << `player.Name()`: a field that does not hold a function.
                string fieldType = @Resolve(owner.Written[found.Member], type, found.Model)
                string fieldCall = @FuncCall(node, callee.Name, fieldType)
                if (fieldCall != "") {
                    return fieldCall
                }
                if (IsScalar(fieldType) or @IsCollection(fieldType) or @IsDef(fieldType)) {
                    @Error(node, "'" .: callee.Name .: "' is a field, not a method")
                }
                @Arguments(node, callee.Name, {}, false)
                return UNKNOWN
            }
            @TypeOf(callee)
            @Arguments(node, "", {}, false)
            return UNKNOWN
        }
        if (callee.Kind == Ast.NodeKind::IdentifierExpression and not @IsLocal(callee.Name)) {
            number f = find(@Functions, callee.Name)
            if (f >= 0) {
                @Arguments(node, callee.Name, @Params[f], true)
                return @Returns[f]
            }
            << `Player()`: a def is created with `{ }`.
            if (find(@GlobalNames, callee.Name) < 0 and @Model(callee.Name) >= 0 and @Models[@Model(callee.Name)].Name == callee.Name and @ModelModules[@Model(callee.Name)] == "") {
                @Error(node, "use '" .: callee.Name .: " { Field = value }' to create a " .: callee.Name)
                @Arguments(node, "", {}, false)
                return UNKNOWN
            }
            << `score(3)` where score is a global number.
            number g = find(@GlobalNames, callee.Name)
            string globalType = UNKNOWN
            if (g >= 0) {
                globalType = @GlobalTypes[g]
            }
            string globalCall = @FuncCall(node, callee.Name, globalType)
            if (globalCall != "") {
                return globalCall
            }
            if (IsScalar(globalType) or @IsCollection(globalType) or @IsDef(globalType)) {
                @Error(node, "'" .: callee.Name .: "' has type " .: @GlobalTypes[g] .: ": it is not a function")
                @Arguments(node, "", {}, false)
                return UNKNOWN
            }
            @Arguments(node, "", {}, false)
            @Builtin(node, callee.Name)
            if (callee.Name == "len") {
                return "number"
            }
            return UNKNOWN
        }
        if (callee.Kind == Ast.NodeKind::ScopeExpression) {
            return @Variant(node)
        }
        string calleeType = @TypeOf(callee)
        string label = "the function"
        if (callee.Kind == Ast.NodeKind::IdentifierExpression) {
            label = callee.Name
        }
        string valueCall = @FuncCall(node, label, calleeType)
        if (valueCall != "") {
            return valueCall
        }
        @Arguments(node, "", {}, false)
        return UNKNOWN
    }

    << `Shape::Circle(2.0)`: one value per field, each of its field's type.
    string Variant(Ast.Node node) {
        Ast.Node callee = node.Children[0]
        Ast.Node owner = callee.Children[0]
        number count = len(node.Children) - 1
        if (owner.Kind != Ast.NodeKind::IdentifierExpression or not @IsEnum(owner.Name)) {
            @Arguments(node, "", {}, false)
            return UNKNOWN
        }
        EnumModel e = @Enums[find(@EnumNames, owner.Name)]
        number v = find(e.Variants, callee.Name)
        if (v < 0) {
            @Arguments(node, "", {}, false)
            return UNKNOWN
        }
        string full = e.Name .: "::" .: callee.Name
        array<string> types = e.FieldTypes[v]
        if (len(types) != count) {
            if (len(types) == 0) {
                @Error(node, full .: " has no fields: write it without (...)")
            } else {
                @Error(node, full .: " takes " .: len(types) .: " field(s), got " .: count)
            }
        }
        number a = 1
        while (a < len(node.Children)) {
            string actual = @TypeOf(node.Children[a])
            if (a - 1 < len(types)) {
                string target = @TypeFromName(types[a - 1])
                if (not @Fits(target, actual)) {
                    @Error(node.Children[a], "field '" .: e.FieldNames[v][a - 1] .: "' of " .: full .: ": expected " .: target .: ", got " .: actual)
                }
            }
            a += 1
        }
        return e.Name
    }

    << The Rust checker's `check_builtin`: argument count, then what the
    << first argument must be (only when its type is known).
    void Builtin(Ast.Node node, string name) {
        number least = 1
        number most = 1
        match (name) {
            "post", "warn", "report", "len", "pop", "freeze", "unfreeze", "isfreeze" => {}
            "sort" => most = 2
            "push" => {
                least = 2
                most = 1000000
            }
            "insert" => {
                least = 3
                most = 3
            }
            "remove", "find", "assert", "assertEqual" => {
                least = 2
                most = 2
            }
            "args" => {
                least = 0
                most = 0
            }
            _ => return
        }
        number count = len(node.Children) - 1
        if (count < least or count > most) {
            string expected = "" .: least
            if (least != most) {
                expected = most == 1000000 ? "at least " .: least : least .: " or " .: most
            }
            @Error(node, name .: " expects " .: expected .: " argument(s), got " .: count)
            return
        }
        array<string> types = {}
        number a = 1
        while (a < len(node.Children)) {
            push(types, @Known(node.Children[a]))
            a += 1
        }
        if (len(types) == 0 or types[0] == UNKNOWN) {
            return
        }
        string first = types[0]
        << The known types here are scalars, null and defs: none is a collection.
        string needs = ""
        match (name) {
            "report" => {
                if (first != "string" and not @IsDef(first)) {
                    needs = "text or an object of a def"
                }
            }
            "len", "find" => {
                if (first != "string" and not @IsCollection(first)) {
                    needs = "text, an array or a dictionary"
                }
            }
            "push", "pop", "insert", "sort" => {
                if (@Element(first) == "") {
                    needs = "an array"
                }
            }
            "remove" => {
                if (not @IsCollection(first)) {
                    needs = "an array or a dictionary"
                }
            }
            "freeze", "unfreeze", "isfreeze" => {
                if (not @IsDef(first) and not @IsEnum(first) and not @IsCollection(first)) {
                    needs = "an array, a dictionary or an object"
                }
            }
            _ => {}
        }
        if (needs != "") {
            @Error(node, name .: "() needs " .: needs .: ", got " .: first)
            return
        }
        if (name == "push" and @Element(first) != "") {
            number t = 1
            while (t < len(types)) {
                if (not @Fits(@Element(first), types[t])) {
                    @Error(node, "pushed value: expected " .: @Element(first) .: ", got " .: types[t])
                }
                t += 1
            }
        }
        if (name == "assert") {
            if (first != "bool") {
                @Error(node, "assert() needs a bool condition, got " .: first)
            }
            if (len(types) > 1 and types[1] != UNKNOWN and types[1] != "string") {
                @Error(node, "assert() needs a text message, got " .: types[1])
            }
        }
        if (name == "assertEqual" and len(types) > 1 and types[1] != UNKNOWN) {
            if (not @Assignable(first, types[1]) and not @Assignable(types[1], first)) {
                @Error(node, "assertEqual compares " .: first .: " with " .: types[1] .: ": they can never be equal")
            }
        }
    }

    << The type of a value already checked by TypeOf (no second report).
    string Known(Ast.Node node) {
        number before = len(@Errors)
        string type = @TypeOf(node)
        while (len(@Errors) > before) {
            pop(@Errors)
        }
        return type
    }

    << `number whole = 2.5`: a whole-number type given a fraction (the Rust
    << checker's `coerce`). Only for literals written the way Rust prints
    << them (2.5, 3.0), so the message is the same.
    void WholeLiteral(Ast.Node node, string declared, Ast.Node value) {
        if (find({ "number", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64" }, declared) < 0) {
            return
        }
        string sign = ""
        Ast.Node literal = value
        if (value.Kind == Ast.NodeKind::UnaryExpression and value.Name == "-" and len(value.Children) == 1) {
            sign = "-"
            literal = value.Children[0]
        }
        if (literal.Kind != Ast.NodeKind::LiteralExpression or @Literal(literal) != "float") {
            return
        }
        string text = literal.Value
        number dot = Text.indexOf(text, ".")
        if (dot <= 0 or Text.contains(text, "e") or Text.contains(text, "E")) {
            return
        }
        string whole = text[0 .. dot]
        string fraction = text[dot + 1 .. len(text)]
        bool canonical = fraction != "" and (fraction == "0" or not Text.endsWith(fraction, "0"))
            and (whole == "0" or not Text.startsWith(whole, "0")) and len(text) < 16
        if (canonical) {
            @Error(node, declared .: " needs a whole number, got " .: sign .: text .: " (convert with Math.floor, Math.round or Math.trunc)")
        }
    }

    << ------------------------------------------------------------ statements

    << A function, method or lambda: parameters, return type, body.
    void Function(Ast.Node node, bool lambda) {
        string saved = @ReturnType
        if (lambda and (node.TypeName == "void" or node.TypeName == "")) {
            << `func (...) { }` without `->`: not checked.
            @ReturnType = UNKNOWN
        } else if (node.TypeName == "void") {
            @ReturnType = "void"
        } else {
            @ReturnType = @TypeFromName(node.TypeName)
        }
        @Open()
        for (Ast.Node child in node.Children) {
            if (child.Kind == Ast.NodeKind::Parameter) {
                @Declare(child.Name, @TypeFromName(child.TypeName))
            }
        }
        for (Ast.Node child in node.Children) {
            if (child.Kind != Ast.NodeKind::Parameter) {
                @Statement(child)
            }
        }
        @Close()
        @ReturnType = saved
    }

    void Block(Ast.Node node) {
        @Open()
        for (Ast.Node child in node.Children) {
            @Statement(child)
        }
        @Close()
    }

    void Statement(Ast.Node node) {
        match (node.Kind) {
            Ast.NodeKind::Block => @Block(node)
            Ast.NodeKind::VariableDeclaration => {
                string declared = node.TypeName
                if (len(declared) > 7 and declared[0 .. 7] == "typeof:") {
                    string first = Text.split(declared[7 .. len(declared)], ".")[0]
                    if (not @IsLocal(first) and find(@GlobalNames, first) < 0) {
                        @Error(node, "'" .: first .: "' is not defined")
                    }
                }
                bool inferred = node.IsAuto or declared == "auto" or declared == ""
                string target = UNKNOWN
                if (not inferred) {
                    target = @TypeFromName(declared)
                }
                string actual = UNKNOWN
                if (len(node.Children) > 0) {
                    Ast.Node value = node.Children[0]
                    if (@Element(target) != "" and value.Kind == Ast.NodeKind::ArrayLiteral) {
                        << `array<number> xs = { 1, "two" }`: each element.
                        for (Ast.Node item in value.Children) {
                            string itemType = @TypeOf(item)
                            if (not @Fits(@Element(target), itemType)) {
                                @Error(item, "array element: expected " .: @Element(target) .: ", got " .: itemType)
                            }
                        }
                        actual = target
                    } else if (@IsDef(target) and @FieldLiteral(value)) {
                        << `Player p = { Name = "Ada" }` creates a Player.
                        if (@Models[@Model(target)].IsAbstract) {
                            @Error(node, target .: " is abstract: it is only a base, it cannot be created")
                        }
                        @Construct(value, target, value.Children, 0)
                        actual = target
                    } else {
                        actual = @TypeOf(value)
                    }
                }
                if (not inferred and len(node.Children) > 0) {
                    @WholeLiteral(node, declared, node.Children[0])
                }
                if (inferred) {
                    @Declare(node.Name, actual)
                } else {
                    if (len(node.Children) > 0 and not @Fits(target, actual)) {
                        @Error(node, "'" .: node.Name .: "': expected " .: target .: ", got " .: actual)
                    }
                    @Declare(node.Name, target)
                }
            }
            Ast.NodeKind::ReturnStatement => {
                if (len(node.Children) == 0) {
                    return
                }
                string actual = @TypeOf(node.Children[0])
                if (@ReturnType == "void") {
                    @Error(node, "a void function cannot return a value")
                } else if (@ReturnType != "" and not @Fits(@ReturnType, actual)) {
                    @Error(node, "return value: expected " .: @ReturnType .: ", got " .: actual)
                }
            }
            Ast.NodeKind::IfStatement => {
                Ast.Node c = node.Children[0]
                @Condition(c, "if")
                @Open()
                @DeclareAll(@Narrowed(c))
                @Statement(node.Children[1])
                @Close()
                array<string> whenFalse = @NarrowedWhenFalse(c)
                if (len(node.Children) > 2) {
                    @Open()
                    @DeclareAll(whenFalse)
                    @Statement(node.Children[2])
                    @Close()
                } else if (AlwaysLeaves(node.Children[1])) {
                    << `if (x == null) { return }`: after it, x is not null.
                    @DeclareAll(whenFalse)
                }
            }
            Ast.NodeKind::WhileStatement => {
                @Condition(node.Children[0], "while")
                @Open()
                @DeclareAll(@Narrowed(node.Children[0]))
                @Statement(node.Children[1])
                @Close()
            }
            Ast.NodeKind::DoWhileStatement => {
                @Statement(node.Children[0])
                @Condition(node.Children[1], "do-while")
            }
            Ast.NodeKind::GuardStatement => {
                @Condition(node.Children[0], "guard")
                @Statement(node.Children[1])
                << After `guard (x != null) else { ... }`, x is not null.
                @DeclareAll(@Narrowed(node.Children[0]))
            }
            Ast.NodeKind::ForInStatement => {
                Ast.Node variable = node.Children[0]
                string element = @Looped(node.Children[1])
                string declared = UNKNOWN
                if (not variable.IsAuto and variable.TypeName != "auto") {
                    declared = @TypeFromName(variable.TypeName)
                    if (not @Fits(declared, element)) {
                        @Error(node, "loop variable '" .: variable.Name .: "': expected " .: declared .: ", got " .: element)
                    }
                } else {
                    declared = element
                }
                @Open()
                @Declare(variable.Name, declared)
                number i = 2
                while (i < len(node.Children)) {
                    @Statement(node.Children[i])
                    i += 1
                }
                @Close()
            }
            Ast.NodeKind::TryStatement => {
                for (Ast.Node child in node.Children) {
                    @Statement(child)
                }
            }
            Ast.NodeKind::CatchClause => {
                @Open()
                @Declare(node.Name, UNKNOWN)
                for (Ast.Node child in node.Children) {
                    @Statement(child)
                }
                @Close()
            }
            Ast.NodeKind::MatchStatement => {
                string subject = @TypeOf(node.Children[0])
                array<string> covered = {}
                bool wildcard = false
                number i = 1
                while (i < len(node.Children)) {
                    if (@Arm(node.Children[i], subject, covered)) {
                        wildcard = true
                    }
                    i += 1
                }
                << Every variant of an enum, unless there is a `_` case.
                if (not wildcard and @IsEnum(subject)) {
                    EnumModel e = @Enums[find(@EnumNames, subject)]
                    array<string> missing = {}
                    for (string variant in e.Variants) {
                        if (find(covered, variant) < 0) {
                            push(missing, e.Name .: "::" .: variant)
                        }
                    }
                    if (len(missing) > 0) {
                        @Error(node, "match does not cover " .: Text.join(missing, ", "))
                    }
                }
            }
            Ast.NodeKind::DeferStatement => {
                for (Ast.Node child in node.Children) {
                    @Statement(child)
                }
            }
            Ast.NodeKind::ExpressionStatement => {
                for (Ast.Node child in node.Children) {
                    @TypeOf(child)
                }
            }
            Ast.NodeKind::FunctionDeclaration => @Function(node, false)
            Ast.NodeKind::BreakStatement, Ast.NodeKind::ContinueStatement => {}
            _ => {
                @TypeOf(node)
            }
        }
    }

    << What a for-in loops over: the type of its items, or "?".
    string Looped(Ast.Node iterable) {
        string type = @TypeOf(iterable)
        if (@IsDef(type) and @Complete(type)) {
            << A def with `array<T> Items()` loops over what Items returns.
            Found found = @Find(type, "Items")
            bool method = found.Model >= 0 and @Models[found.Model].Kinds[found.Member] == "method" and len(@Models[found.Model].Params[found.Member]) == 0
            if (not method) {
                @Error(iterable, "cannot loop over " .: type)
                return UNKNOWN
            }
            string returned = @Resolve(@Models[found.Model].Written[found.Member], type, found.Model)
            if (returned == UNKNOWN) {
                return UNKNOWN
            }
            if (@Element(returned) == "") {
                @Error(iterable, "cannot loop over " .: type .: ": its Items() returns " .: returned .: ", not an array")
                return UNKNOWN
            }
            return @Element(returned)
        }
        if (type == "string") {
            return "string"
        }
        if (type == "range") {
            return "number"
        }
        if (@Element(type) != "") {
            return @Element(type)
        }
        if (@DictionaryPart(type, true) != "") {
            return @DictionaryPart(type, true)
        }
        if (type != UNKNOWN and not @IsDef(type)) {
            @Error(iterable, "cannot loop over " .: type)
        }
        return UNKNOWN
    }

    << One case of a match: its patterns against the value's type, the
    << variants it covers, and `Shape::Circle(r)` declaring r with the
    << field's type. True when the case is `_`.
    bool Arm(Ast.Node arm, string subject, array<string> covered) {
        @Open()
        bool wildcard = false
        number last = len(arm.Children) - 1
        number p = 0
        while (p < last) {
            Ast.Node pattern = arm.Children[p]
            if (pattern.Kind == Ast.NodeKind::IdentifierExpression and pattern.Value == "wildcard") {
                wildcard = true
            } else if (pattern.Kind == Ast.NodeKind::CallExpression and pattern.Children[0].Kind == Ast.NodeKind::ScopeExpression) {
                Ast.Node scope = pattern.Children[0]
                @InPattern = true
                string caseType = @TypeOf(scope)
                @InPattern = false
                @CaseFits(pattern, caseType, subject)
                push(covered, scope.Name)
                array<string> types = {}
                if (@IsEnum(caseType)) {
                    EnumModel e = @Enums[find(@EnumNames, caseType)]
                    number v = find(e.Variants, scope.Name)
                    if (v >= 0) {
                        types = e.FieldTypes[v]
                        if (len(types) != len(pattern.Children) - 1) {
                            @Error(pattern, e.Name .: "::" .: scope.Name .: " has " .: len(types) .: " field(s), the pattern names " .: (len(pattern.Children) - 1))
                        }
                    }
                }
                number a = 1
                while (a < len(pattern.Children)) {
                    string fieldType = UNKNOWN
                    if (a - 1 < len(types)) {
                        fieldType = @TypeFromName(types[a - 1])
                    }
                    @Declare(pattern.Children[a].Name, fieldType)
                    a += 1
                }
            } else {
                @InPattern = true
                string caseType = @TypeOf(pattern)
                @InPattern = false
                @CaseFits(pattern, caseType, subject)
                if (pattern.Kind == Ast.NodeKind::ScopeExpression) {
                    push(covered, pattern.Name)
                }
            }
            p += 1
        }
        if (last >= 0) {
            @Statement(arm.Children[last])
        }
        @Close()
        return wildcard
    }

    void CaseFits(Ast.Node pattern, string caseType, string subject) {
        if (not @Assignable(subject, caseType) and not @Assignable(caseType, subject)) {
            @Error(pattern, "match case is " .: caseType .: ", but the value is " .: subject)
        }
    }
}

<< What the checker needs to know about a def.
DefModel ModelOf(Ast.Node declaration) {
    DefModel model = DefModel {
        Name = declaration.Name, TypeParams = {}, Base = declaration.Value, IsAbstract = declaration.IsAbstract, IsValue = declaration.IsValue,
        Names = {}, Kinds = {}, Written = {}, Params = {}, Private = {}
    }
    << `def Pair<K, V: Bound>`: K and V.
    for (string param in Text.split(declaration.TypeName, ",")) {
        string name = Text.trim(param)
        if (Text.indexOf(name, ":") >= 0) {
            name = Text.trim(name[0 .. Text.indexOf(name, ":")])
        }
        if (name != "") {
            push(model.TypeParams, name)
        }
    }
    for (Ast.Node member in declaration.Children) {
        push(model.Names, member.Name)
        push(model.Written, member.TypeName)
        push(model.Private, member.Value == "private")
        array<string> params = {}
        if (member.Kind == Ast.NodeKind::FunctionDeclaration) {
            push(model.Kinds, "method")
            for (Ast.Node child in member.Children) {
                if (child.Kind == Ast.NodeKind::Parameter) {
                    push(params, child.TypeName)
                }
            }
        } else {
            push(model.Kinds, "field")
        }
        push(model.Params, params)
    }
    return model
}

<< Errors as "<line>: <message>".
<< The Rust checker's `always_leaves`: the block's last statement is a
<< return, break, continue or report(...).
bool AlwaysLeaves(Ast.Node block) {
    if (block.Kind != Ast.NodeKind::Block) {
        return false
    }
    if (len(block.Children) == 0) {
        return false
    }
    Ast.Node last = block.Children[len(block.Children) - 1]
    match (last.Kind) {
        Ast.NodeKind::ReturnStatement, Ast.NodeKind::BreakStatement, Ast.NodeKind::ContinueStatement => return true
        Ast.NodeKind::ExpressionStatement => {
            if (len(last.Children) == 0) {
                return false
            }
            Ast.Node call = last.Children[0]
            return call.Kind == Ast.NodeKind::CallExpression
                and call.Children[0].Kind == Ast.NodeKind::IdentifierExpression
                and call.Children[0].Name == "report"
        }
        Ast.NodeKind::Block => return AlwaysLeaves(last)
        Ast.NodeKind::IfStatement => {
            return len(last.Children) > 2 and AlwaysLeaves(last.Children[1]) and AlwaysLeaves(last.Children[2])
        }
        _ => return false
    }
    return false
}

<< The Rust checker's `signature_return`: only these types count.
string NativeReturn(string signature) {
    string first = Text.split(Text.trim(signature), " ")[0]
    match (first) {
        "number", "float", "string", "bool", "array<string>", "array<number>" => return first
        _ => return UNKNOWN
    }
    return UNKNOWN
}

<< The Rust checker's `signature_params`: number, float, string and bool;
<< anything else "?".
array<string> NativeParams(string signature) {
    array<string> types = {}
    number open = Text.indexOf(signature, "(")
    if (open < 0) {
        return types
    }
    string inside = signature[open + 1 .. len(signature)]
    if (Text.endsWith(inside, ")")) {
        inside = inside[0 .. len(inside) - 1]
    }
    if (Text.trim(inside) == "") {
        return types
    }
    number depth = 0
    string current = ""
    number i = 0
    while (i <= len(inside)) {
        string c = ""
        if (i < len(inside)) {
            c = inside[i .. i + 1]
        }
        if (c == "<") {
            depth += 1
        } else if (c == ">") {
            depth -= 1
        }
        if ((c == "," and depth == 0) or c == "") {
            string param = Text.trim(current)
            string type = param
            if (Text.lastIndexOf(param, " ") >= 0) {
                type = param[0 .. Text.lastIndexOf(param, " ")]
            }
            if (IsScalar(type)) {
                push(types, type)
            } else {
                push(types, UNKNOWN)
            }
            current = ""
        } else {
            current = current .: c
        }
        i += 1
    }
    return types
}

<< `lives`, `hero.At`: the path inside typeof(...); "" for other expressions.
string TypeofPath(Ast.Node e) {
    if (e.Kind == Ast.NodeKind::IdentifierExpression) {
        return e.Name
    }
    if (e.Kind == Ast.NodeKind::MemberExpression and e.Name != "[]" and len(e.Children) > 0) {
        string base = TypeofPath(e.Children[0])
        if (base != "") {
            return base .: "." .: e.Name
        }
    }
    return ""
}

export array<string> Check(Ast.Module module, array<TokenModule.Token> tokens, array<Linked.LinkedModule> linked, array<Linked.NativeModule> natives) {
    TypingChecker checker = TypingChecker {
        Tokens = tokens, Errors = {}, ScopeNames = {}, ScopeTypes = {},
        GlobalNames = {}, GlobalTypes = {}, Functions = {}, Returns = {}, Params = {}, Counted = {}, Constants = {}, ConstantTypes = {},
        Models = {}, ModelNames = {}, ModelModules = {}, LinkAliases = {}, AliasNames = {}, AliasTargets = {}, AliasDepth = 0, Enums = {}, EnumNames = {}, InPattern = false, ReturnType = "", ThisDef = ""
    }
    << Defs and exported functions of the linked files.
    for (Linked.LinkedModule other in linked) {
        for (Ast.Node declaration in other.Module.Declarations) {
            if (declaration.Kind == Ast.NodeKind::DefDeclaration) {
                push(checker.Models, ModelOf(declaration))
                push(checker.ModelNames, declaration.Name)
                push(checker.ModelModules, other.Alias)
            }
        }
    }
    << Defs and enums first: types of functions and globals can name them.
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind == Ast.NodeKind::EnumDeclaration) {
            EnumModel e = EnumModel { Name = declaration.Name, Variants = {}, FieldNames = {}, FieldTypes = {} }
            for (Ast.Node member in declaration.Children) {
                push(e.Variants, member.Name)
                array<string> names = {}
                array<string> types = {}
                for (Ast.Node field in member.Children) {
                    push(names, field.Name)
                    push(types, field.TypeName)
                }
                push(e.FieldNames, names)
                push(e.FieldTypes, types)
            }
            push(checker.Enums, e)
            push(checker.EnumNames, declaration.Name)
        }
        if (declaration.Kind == Ast.NodeKind::DefDeclaration) {
            push(checker.Models, ModelOf(declaration))
            push(checker.ModelNames, declaration.Name)
            push(checker.ModelModules, "")
        }
        if (declaration.Kind == Ast.NodeKind::LinkDeclaration) {
            push(checker.LinkAliases, Linked.AliasOf(declaration))
        }
        << `def Handler = func`, `def Hero = Units.Player`: one type, nothing more.
        if (declaration.Kind == Ast.NodeKind::TypeDeclaration and len(declaration.Children) == 1) {
            Ast.Node target = declaration.Children[0]
            if (target.Kind == Ast.NodeKind::TypeReference and len(target.Children) == 0) {
                push(checker.AliasNames, declaration.Name)
                push(checker.AliasTargets, target.TypeName)
            }
            << `def Lives = typeof(lives)`
            if (target.Kind == Ast.NodeKind::TypeofType and len(target.Children) == 1 and TypeofPath(target.Children[0]) != "") {
                push(checker.AliasNames, declaration.Name)
                push(checker.AliasTargets, "typeof:" .: TypeofPath(target.Children[0]))
            }
        }
    }
    for (Linked.LinkedModule other in linked) {
        for (Ast.Node declaration in other.Module.Declarations) {
            if (declaration.Kind == Ast.NodeKind::FunctionDeclaration and declaration.IsExported) {
                push(checker.Functions, other.Alias .: "." .: declaration.Name)
                push(checker.Counted, true)
                push(checker.Returns, checker.TypeFromName(declaration.TypeName))
                array<string> types = {}
                for (Ast.Node child in declaration.Children) {
                    if (child.Kind == Ast.NodeKind::Parameter) {
                        push(types, child.TypeName)
                    }
                }
                push(checker.Params, types)
            }
        }
    }
    for (Ast.Node declaration in module.Declarations) {
        if (declaration.Kind == Ast.NodeKind::FunctionDeclaration) {
            push(checker.Functions, declaration.Name)
            push(checker.Counted, true)
            push(checker.Returns, checker.TypeFromName(declaration.TypeName))
            array<string> types = {}
            for (Ast.Node child in declaration.Children) {
                if (child.Kind == Ast.NodeKind::Parameter) {
                    push(types, child.TypeName)
                }
            }
            push(checker.Params, types)
        }
        if (declaration.Kind == Ast.NodeKind::VariableDeclaration) {
            push(checker.GlobalNames, declaration.Name)
            << `auto` globals are not worked out here.
            push(checker.GlobalTypes, checker.TypeFromName(declaration.TypeName))
        }
    }
    << Native modules: "name|signature" from std/natives.txt.
    for (Linked.NativeModule native in natives) {
        for (string member in native.Members) {
            number bar = Text.indexOf(member, "|")
            string name = member[0 .. bar]
            string signature = member[bar + 1 .. len(member)]
            if (Text.indexOf(signature, "(") < 0) {
                push(checker.Constants, native.Alias .: "." .: name)
                push(checker.ConstantTypes, NativeReturn(signature))
            } else {
                push(checker.Functions, native.Alias .: "." .: name)
                push(checker.Returns, NativeReturn(signature))
                push(checker.Params, NativeParams(signature))
                push(checker.Counted, not Text.contains(signature, "..."))
            }
        }
    }
    for (Ast.Node declaration in module.Declarations) {
        match (declaration.Kind) {
            Ast.NodeKind::FunctionDeclaration => checker.Function(declaration, false)
            Ast.NodeKind::DefDeclaration => {
                checker.ThisDef = declaration.Name
                for (Ast.Node member in declaration.Children) {
                    if (member.Kind == Ast.NodeKind::FunctionDeclaration) {
                        checker.Function(member, false)
                    } else if (len(member.Children) > 0) {
                        << `number Health = "full"`: the default against the field type.
                        string target = checker.TypeFromName(member.TypeName)
                        string actual = checker.TypeOf(member.Children[0])
                        if (not checker.Fits(target, actual)) {
                            checker.Error(member, "default of field '" .: member.Name .: "': expected " .: target .: ", got " .: actual)
                        }
                    }
                }
                checker.ThisDef = ""
            }
            Ast.NodeKind::LinkDeclaration, Ast.NodeKind::TypeDeclaration, Ast.NodeKind::EnumDeclaration => {}
            _ => checker.Statement(declaration)
        }
    }
    return checker.Errors
}
