"""More depth for lessons that were too short: extra sections appended to the
end of a lesson, by title. Every example runs when the site is built."""

DEPTH = {
    # ------------------------------------------------------------------ basics
    "Constants": [
        ("h2", "Constants cannot be changed"),
        ("p", "Assigning to a constant is an error, found before the program runs. This protects values that the whole program relies on, such as limits, names of files or physics numbers."),
        ("error", '''const number MAX_PLAYERS = 4
MAX_PLAYERS = 5'''),
        ("h2", "Constant arrays and dictionaries"),
        ("p", "`const` fixes the variable: it always points to the same array or dictionary. The items inside can still change. To make the items read-only too, wrap the value in `freeze(...)`: any change is then an error while the program runs."),
        ("example", '''const array<string> LEVELS = freeze({ "Forest", "Cave", "Castle" })
post(LEVELS[1])
post(len(LEVELS))
post(isfreeze(LEVELS))
for (string level in LEVELS) {
    post("- " .: level)
}'''),
        ("error", '''const array<string> LEVELS = freeze({ "Forest", "Cave" })
push(LEVELS, "Castle")'''),
        ("h2", "const or a normal variable?"),
        ("table", [
            ["Use", "When"],
            ["`const`", "the value is decided once and never changes: limits, settings, tables"],
            ["a variable", "the value changes while the program runs: score, position, health"],
        ]),
        ("tip", "Write constants in capitals (`MAX_PLAYERS`) so that anyone reading the code sees at once that the value never changes."),
    ],
    "Break and Continue": [
        ("h2", "break: stop the loop"),
        ("p", "`break` leaves the innermost loop at once; the program goes on after the loop. Use it when the answer is already found and the rest of the loop would be wasted work."),
        ("example", '''array<string> names = { "Ada", "Lin", "Zoe", "Bia" }
string found = ""
for (string name in names) {
    if (name == "Zoe") {
        found = name
        break
    }
    post("checked " .: name)
}
post("found " .: found)'''),
        ("h2", "continue: skip this round"),
        ("p", "`continue` jumps to the next round of the loop, skipping the rest of the body. It keeps the main path of the loop free of deep `if` blocks."),
        ("example", '''array<number> scores = { 10, -1, 25, -1, 40 }
number total = 0
for (number score in scores) {
    if (score < 0) {
        continue
    }
    total += score
}
post(total)'''),
        ("h2", "In while loops"),
        ("p", "`break` and `continue` work the same way in `while` and `do ... while`. With `continue` in a `while`, change the counter before it, or the loop repeats the same round forever."),
        ("example", '''number i = 0
while (true) {
    i += 1
    if (i == 3) {
        continue
    }
    if (i > 5) {
        break
    }
    post(i)
}'''),
        ("h2", "Nested loops"),
        ("p", "`break` and `continue` act only on the loop they are written in. To leave two loops at once, put them in a function and use `return`."),
        ("example", '''string FindPair(array<number> items, number target) {
    for (number a in items) {
        for (number b in items) {
            if (a + b == target) {
                return a .: " + " .: b
            }
        }
    }
    return "none"
}
post(FindPair({ 1, 4, 6, 9 }, 10))'''),
        ("note", "Outside a loop, `break` and `continue` are errors."),
    ],
    "Guard": [
        ("h2", "Why guard"),
        ("p", "`guard` puts the checks at the top of a function and keeps the real work at the left margin, without one `if` inside another. Each `guard` states something that must be true for the rest of the function to make sense."),
        ("example", '''string Buy(number gold, number price, bool inStock) {
    guard (inStock) else {
        return "out of stock"
    }
    guard (gold >= price) else {
        return "not enough gold"
    }
    return "bought, " .: (gold - price) .: " gold left"
}

post(Buy(50, 30, true))
post(Buy(10, 30, true))
post(Buy(50, 30, false))'''),
        ("h2", "The else block must leave"),
        ("p", "The `else` block of a `guard` has to leave the current block: `return` in a function, `break` or `continue` in a loop, or `report` for an error. A `guard` whose `else` could fall through is an error, because the code after it would run with the condition false."),
        ("error", '''void Check(number hp) {
    guard (hp > 0) else {
        post("dead")
    }
    post("alive")
}'''),
        ("h2", "guard in loops"),
        ("example", '''array<string> lines = { "hp=10", "", "mp=4", "# comment" }
for (string line in lines) {
    guard (line != "") else {
        continue
    }
    guard (line[0] != "#") else {
        continue
    }
    post("setting: " .: line)
}'''),
        ("h2", "guard narrows types"),
        ("p", "After `guard (x != null)` or `guard (shape:is<Circle>)`, the checker knows the condition is true for the rest of the block, so `x` is not optional anymore and `shape` is a `Circle`."),
        ("example", '''optional<string> Nickname(string name) {
    if (name == "Ada") {
        return "Countess"
    }
    return null
}

void Greet(string name) {
    optional<string> nick = Nickname(name)
    guard (nick != null) else {
        post("Hello, " .: name)
        return
    }
    post("Hello, " .: nick)
}
Greet("Ada")
Greet("Lin")'''),
    ],
    "Command-Line Arguments": [
        ("h2", "Running with arguments"),
        ("p", "Everything written after the file name is passed to the program, as text: `clpp-boot tool.clp copy a.txt b.txt` gives `{ \"copy\", \"a.txt\", \"b.txt\" }`. A compiled program gets them the same way: `clpp-vm tool.clpb copy a.txt b.txt`, or `tool.exe copy a.txt b.txt` for an executable."),
        ("p", "On this site the examples run without arguments, so `args()` is empty here."),
        ("h2", "A small command-line tool"),
        ("p", "Check how many arguments came, read them by position, and convert numbers with `Text.toNumber` (after `Text.isNumber`, so a typo gives a clear message instead of an error)."),
        ("example", '''link @clpp.text as Text

void Run(array<string> words) {
    guard (len(words) >= 2) else {
        post("usage: clpp-boot calc.clp <add|mul> <numbers...>")
        return
    }
    string command = words[0]
    number result = command == "mul" ? 1 : 0
    for (string word in words[1 .. len(words)]) {
        guard (Text.isNumber(word)) else {
            post("not a number: " .: word)
            return
        }
        number n = Text.toNumber(word)
        result = command == "mul" ? result * n : result + n
    }
    post(result)
}

Run(args())
<< What the program does with arguments:
Run({ "add", "2", "3", "4" })
Run({ "mul", "2", "x" })'''),
        ("h2", "Flags"),
        ("p", "Options such as `--verbose` are just words in the array; look for them with `find`."),
        ("example", '''array<string> words = { "build", "--verbose", "game.clp" }
bool verbose = find(words, "--verbose") >= 0
post(verbose)'''),
        ("tip", "Also see `@clpp.env` for settings that come from environment variables and `@clpp.io` for reading what the user types."),
    ],

    # ------------------------------------------------------------------ types
    "Enums": [
        ("h2", "Using enums in match"),
        ("p", "`match` checks every case of an enum. Each arm handles one value; the checker reports a `match` that forgets a value, so adding a new value later shows every place that must handle it."),
        ("example", '''enum class Weather {
    Sun,
    Rain,
    Snow
}

string Advice(Weather w) {
    match (w) {
        Weather::Sun => return "wear a hat"
        Weather::Rain => return "take an umbrella"
        Weather::Snow => return "wear boots"
    }
    return ""
}

post(Advice(Weather::Rain))
post(Advice(Weather::Snow))'''),
        ("h2", "Comparing and printing"),
        ("p", "Enum values compare with `==` and `!=`. `post` and `.:` show the value's name, which is handy in logs."),
        ("example", '''enum class State {
    Idle,
    Running,
    Done
}
State s = State::Running
post(s == State::Running)
post("state: " .: s)
s = State::Done
post(s != State::Running)'''),
        ("h2", "Enums as fields and parameters"),
        ("example", '''enum class Team {
    Red,
    Blue
}
def Player {
    string Name
    Team Side
}
array<Player> players = { Player { Name = "Ada", Side = Team::Red }, Player { Name = "Lin", Side = Team::Blue } }
for (Player p in players) {
    if (p.Side == Team::Red) {
        post(p.Name .: " plays for red")
    }
}'''),
        ("note", "An enum value can only be one of the listed names: a typo such as `Weather::Snw` is an error before the program runs. For values that carry data, see Enums with Data."),
    ],
    "Lambdas": [
        ("h2", "Function types: func<parameters..., result>"),
        ("p", "`func<number, string>` is the type of a function that takes a `number` and returns a `string`. The parameter types come first and the result type always comes last. With a function type the checker knows what the function takes and gives, so a wrong argument, a missing argument or a wrong use of the result is an error before the program runs."),
        ("table", [
            ["Type", "A function that"],
            ["`func<number>`", "takes nothing and returns a number"],
            ["`func<number, number>`", "takes a number and returns a number"],
            ["`func<string, bool, void>`", "takes a string and a bool and returns nothing"],
            ["`func<void>`", "takes nothing and returns nothing"],
            ["`func<number, func<number>>`", "takes a number and returns another function"],
            ["`func`", "any function: nothing is checked"],
        ]),
        ("h2", "A function that returns a function"),
        ("p", "Write the function type as the return type. The function returned here remembers `n`, so each call of `MakeAdder` builds a different adder."),
        ("example", '''func<number, number> MakeAdder(number n) {
    return func(number x) -> number {
        return x + n
    }
}

func<number, number> add5 = MakeAdder(5)
post(add5(10))
post(MakeAdder(1)(1))'''),
        ("h2", "A function that takes a function"),
        ("p", "Both a lambda and a named function fit a function type when their parameters and result match."),
        ("example", '''array<number> Map(array<number> items, func<number, number> f) {
    array<number> out = {}
    for (number item in items) {
        push(out, f(item))
    }
    return out
}

number Double(number x) {
    return x * 2
}

post(Map({ 1, 2, 3 }, Double))
post(Map({ 1, 2, 3 }, func(number x) -> number { return x + 100 }))'''),
        ("h2", "Naming a function type"),
        ("p", "Give a function type a name with `def Name = func<...>`, and use the name inside other function types. This is how to say \"a function that receives a bool and returns the function that cleans up\":"),
        ("example", '''def Cleanup = func<void>
def Start = func<bool, Cleanup>

Cleanup Begin(bool loud) {
    post("started, loud: " .: loud)
    return func() -> void {
        post("cleaned up")
    }
}

void Run(Start start) {
    Cleanup stop = start(true)
    stop()
}

Run(Begin)'''),
        ("h2", "What the checker catches"),
        ("error", '''func<number, number> add5 = func(number x) -> number {
    return x + 5
}
string text = add5(1)'''),
        ("error", '''func<number, number> add5 = func(number x) -> number {
    return x + 5
}
add5("one")'''),
        ("error", '''func<number, number> add5 = func(number x) -> number {
    return x + 5
}
add5()'''),
        ("error", '''func<number, string> label = func(number x) -> number {
    return x
}'''),
        ("note", "A lambda written without `-> type` returns nothing: its type is `func<..., void>`. Function types also describe C callbacks in `extern` functions (see Calling C)."),
    ],
    "Type Conversion": [
        ("h2", "Text to number, safely"),
        ("p", "`Text.toNumber` reports an error on text that is not a number. When the text comes from the user or a file, check it first with `Text.isNumber`."),
        ("example", '''link @clpp.text as Text

for (string input in { "42", "-7", "0xFF", "2.5", "ten" }) {
    if (Text.isNumber(input)) {
        post(input .: " -> " .: Text.toNumber(input))
    } else {
        post(input .: " is not a number")
    }
}'''),
        ("h2", "Float to whole number"),
        ("p", "A `float` never becomes a `number` by itself, because the fraction would be lost. Choose how to round:"),
        ("example", '''link @clpp.math as Math
float x = 2.7
post(Math.floor(x))
post(Math.round(x))
post(Math.ceil(x))
post(Math.trunc(-2.7))'''),
        ("h2", "Whole number to float"),
        ("p", "A `number` goes into a `float` without anything special. Dividing two `number` values gives a whole number, so make one of them a float when you want the fraction."),
        ("example", '''number hits = 7
number shots = 2
post(hits / shots)
float rate = hits
post(rate / shots)'''),
        ("h2", "Anything to text"),
        ("p", "`.:` joins any value as text, and template strings put values inside text. Booleans become `true`/`false`, arrays and dictionaries are written with their items."),
        ("example", '''bool alive = true
array<number> pos = { 3, 4 }
post("alive: " .: alive)
post(`position ${pos}`)'''),
    ],
    "Operators": [
        ("h2", "Arithmetic"),
        ("p", "`/` between two `number` values gives a whole number (the fraction is dropped); with a `float` on either side it keeps the fraction. `%` is the remainder."),
        ("example", '''post(7 / 2)
post(7.0 / 2)
post(7 % 3)
post(-7 % 3)
post(2 * 3 + 4)'''),
        ("h2", "Comparison and logic"),
        ("p", "Comparisons give a `bool`. `and` and `or` stop early: in `a and b`, `b` is not computed when `a` is false. That makes checks such as `len(items) > 0 and items[0] == 1` safe."),
        ("example", '''array<number> items = {}
post(len(items) > 0 and items[0] == 1)
post(not (3 > 2))
number lives = 0
post(lives == 0 or 10 / lives > 1)'''),
        ("h2", "Assignment operators"),
        ("example", '''number gold = 10
gold += 5
gold -= 3
gold *= 2
gold /= 4
gold %= 4
post(gold)
gold++
post(gold)'''),
        ("h2", "Joining text with .:"),
        ("p", "`.:` turns both sides into text and joins them. It is separate from `+`, so `\"1\" .: 2` is `\"12\"` and `1 + 2` is `3`, never a surprise in between."),
        ("example", '''post("level " .: 3)
post(1 .: 2)
post(1 + 2)'''),
        ("h2", "Bits"),
        ("p", "`&`, `|`, `^`, `shl` and `shr` work on the bits of whole numbers: flags, colors, network data."),
        ("example", '''const number CAN_JUMP = 1
const number CAN_SWIM = 2
const number CAN_FLY = 4
number abilities = CAN_JUMP | CAN_FLY
post((abilities & CAN_FLY) != 0)
post((abilities & CAN_SWIM) != 0)
post(0xFF shr 4)'''),
        ("h2", "The conditional operator"),
        ("p", "`condition ? a : b` chooses a value. Both sides must have the same type."),
        ("example", '''number hp = 0
post(hp > 0 ? "alive" : "dead")'''),
        ("tip", "When two operators meet, see Operator Precedence; parentheses always make the order clear."),
    ],

    # ------------------------------------------------------------------ objects
    "Methods": [
        ("h2", "Calling methods"),
        ("p", "Call a method with a dot: `account.Deposit(10)`. The method works on that object, so two accounts keep their own balance."),
        ("example", '''def Counter {
    number Value

    void Add(number amount) {
        @Value += amount
    }

    number Get() {
        return @Value
    }
}

Counter a = Counter { Value = 0 }
Counter b = Counter { Value = 100 }
a.Add(5)
b.Add(1)
post(a.Get() .: " " .: b.Get())'''),
        ("h2", "Methods calling methods"),
        ("p", "Inside a method, `@Other()` calls another method of the same object."),
        ("example", '''def Rect {
    number W
    number H

    number Area() {
        return @W * @H
    }

    bool IsBig() {
        return @Area() > 100
    }
}
Rect r = Rect { W = 20, H = 8 }
post(r.Area())
post(r.IsBig())'''),
        ("h2", "Returning a new object"),
        ("p", "A method can build and return a new object instead of changing this one. That keeps the original as it was."),
        ("example", '''def Vec {
    number X
    number Y

    Vec Plus(Vec other) {
        return Vec { X = @X + other.X, Y = @Y + other.Y }
    }
}
Vec a = Vec { X = 1, Y = 2 }
Vec b = a.Plus(Vec { X = 10, Y = 10 })
post(a.X .: "," .: a.Y)
post(b.X .: "," .: b.Y)'''),
        ("note", "Calling a method that does not exist, or with the wrong arguments, is an error before the program runs."),
    ],
    "Inheritance": [
        ("h2", "Adding fields"),
        ("p", "The child keeps every field of the base and can add its own. Building a child object sets both."),
        ("example", '''def Item {
    string Name
    number Price
}
def Weapon : Item {
    number Damage
}
Weapon sword = Weapon { Name = "Sword", Price = 30, Damage = 7 }
post(sword.Name .: " costs " .: sword.Price .: " and hits for " .: sword.Damage)'''),
        ("h2", "Replacing a method"),
        ("p", "A child can write a method with the same name and parameters as the base. Calls through a base-typed variable still use the child's version: this is what lets one list hold different kinds of things."),
        ("example", '''def Shape {
    string Name
    number Area() {
        return 0
    }
}
def Square : Shape {
    number Side
    number Area() {
        return @Side * @Side
    }
}
def Rect : Shape {
    number W
    number H
    number Area() {
        return @W * @H
    }
}

array<Shape> shapes = { Square { Name = "square", Side = 3 }, Rect { Name = "rect", W = 2, H = 5 } }
for (Shape s in shapes) {
    post(s.Name .: ": " .: s.Area())
}'''),
        ("h2", "Checking the real type"),
        ("p", "A variable of the base type may hold any child. `:is<T>` tells which one it is, and inside the `if` the variable has that type."),
        ("example", '''def Animal {
    string Name
}
def Bird : Animal {
    number Wings
}
Animal a = Bird { Name = "Kiwi", Wings = 2 }
if (a:is<Bird>) {
    post(a.Name .: " has " .: a.Wings .: " wings")
}'''),
        ("h2", "Chains"),
        ("p", "A child can itself be a base: `def Sword : Weapon` gets everything from `Weapon` and from `Item`. Keep chains short; two or three levels are easy to follow."),
        ("tip", "See Abstract and Final Defs to require that children write a method, or to forbid children."),
    ],

    # ------------------------------------------------------------------ modules
    "Text": [
        ("h2", "Cleaning and checking input"),
        ("example", '''link @clpp.text as Text
string input = "   Ada Lovelace  "
string name = Text.trim(input)
post("[" .: name .: "]")
post(Text.upper(name))
post(Text.startsWith(name, "Ada"))
post(Text.contains(Text.lower(name), "love"))'''),
        ("h2", "Finding and replacing"),
        ("example", '''link @clpp.text as Text
string log = "error: disk full; error: no network"
post(Text.indexOf(log, "error"))
post(Text.lastIndexOf(log, "error"))
post(Text.count(log, "error"))
post(Text.replace(log, "error", "warning"))'''),
        ("h2", "Splitting and joining"),
        ("p", "`split` cuts text at a separator (`\"\"` gives one item per character); `join` does the opposite."),
        ("example", '''link @clpp.text as Text
array<string> parts = Text.split("red,green,blue", ",")
post(len(parts))
post(Text.join(parts, " | "))
post(Text.split("abc", ""))'''),
        ("h2", "Lining up columns"),
        ("example", '''link @clpp.text as Text
array<string> names = { "Ada", "Lin", "Bia" }
array<number> scores = { 120, 95, 7 }
number i = 0
while (i < len(names)) {
    post(Text.padRight(names[i], 6, ".") .: Text.padLeft(scores[i] .: "", 5, " "))
    i += 1
}'''),
        ("h2", "Formatting"),
        ("p", "`Text.format` replaces each `{}` with the next value. Template strings (`` `${x}` ``) do the same inside the code."),
        ("example", '''link @clpp.text as Text
post(Text.format("{} has {} hp", "Ada", 30))
string hero = "Lin"
post(`${hero} wins`)'''),
        ("h2", "Characters"),
        ("p", "Indexing a string gives one character as a string; `len` counts characters, not bytes, so accents and emoji count as one."),
        ("example", '''link @clpp.text as Text
string word = "ação"
post(len(word))
post(word[1])
post(Text.reverse("abc"))
post(Text.code("A") .: " " .: Text.fromCode(66))'''),
        ("tip", "Every function with its own example is in API: Text."),
    ],
    "Time": [
        ("h2", "Measuring how long something takes"),
        ("p", "`Time.clock()` counts seconds since the program started, with fractions. Read it before and after, and subtract."),
        ("example", '''link @clpp.time as Time
float start = Time.clock()
number total = 0
for (number i in 0 .. 100000) {
    total += i
}
float seconds = Time.clock() - start
post(total)
post(seconds >= 0)'''),
        ("h2", "Dates"),
        ("p", "`Time.now()` is the current moment in seconds since 1970 (UTC). `Time.date` splits a moment into parts and `Time.format` writes it as text."),
        ("example", '''link @clpp.time as Time
float moment = 1700000000
post(Time.format(moment))
dictionary<string, number> d = Time.date(moment)
post(d["year"] .: "/" .: d["month"] .: "/" .: d["day"])
post("weekday " .: d["weekday"])'''),
        ("h2", "Waiting"),
        ("p", "`Time.sleep(ms)` pauses the program, for example between frames of a simple terminal game."),
        ("example", '''link @clpp.time as Time
for (number i in 0 .. 3) {
    post("tick " .: i)
    Time.sleep(10)
}'''),
        ("note", "All dates are in UTC. To show local time, add the player's offset in seconds before formatting."),
    ],
    "JSON": [
        ("h2", "Saving and loading a game"),
        ("p", "`Json.stringify` turns values into text you can write to a file, and `Json.parse` reads them back. `Json.pretty` writes the same with line breaks, easier to read and to edit by hand."),
        ("example", '''link @clpp.json as Json
dictionary<string, any> save = { Level = 3, Name = "Ada", Items = { "sword", "key" } }
string text = Json.stringify(save)
post(text)
dictionary<string, any> loaded = Json.parse(text)
post(loaded["Name"])
post(Json.pretty(loaded))'''),
        ("h2", "What each JSON value becomes"),
        ("table", [
            ["JSON", "CL++"],
            ["`{ ... }`", "`dictionary<string, ...>`"],
            ["`[ ... ]`", "`array<...>`"],
            ["`12`", "`number`"],
            ["`1.5`", "`float`"],
            ["`\"text\"`", "`string`"],
            ["`true` / `false`", "`bool`"],
            ["`null`", "`null`"],
        ]),
        ("h2", "Reading data you do not control"),
        ("p", "JSON from a file or a web API can have any shape. Read it as `any` and check with `:is` before using it, so a missing or wrong field gives a clear message."),
        ("example", '''link @clpp.json as Json
dictionary<string, any> data = Json.parse("{\\"hp\\": 30, \\"name\\": 5}")
any hp = data["hp"]
any name = data["name"]
if (hp:is<number>) {
    post("hp " .: hp)
}
if (name:isnt<string>) {
    post("name is missing or not text")
}'''),
        ("note", "Text that is not valid JSON is an error; catch it with `try`/`catch` when the text comes from outside."),
    ],
    "Files": [
        ("h2", "Reading, changing and writing back"),
        ("example", '''link @clpp.fs as Fs
link @clpp.text as Text

Fs.write("scores.txt", "Ada 120\\nLin 95")
array<string> lines = Text.split(Fs.read("scores.txt"), "\\n")
push(lines, "Bia 130")
Fs.write("scores.txt", Text.join(lines, "\\n"))
post(Fs.read("scores.txt"))'''),
        ("h2", "Checking before reading"),
        ("p", "Reading a file that does not exist is an error. Check with `Fs.exists`, for example to start a new save when there is none."),
        ("example", '''link @clpp.fs as Fs
string Load(string path) {
    guard (Fs.exists(path)) else {
        return "new game"
    }
    return Fs.read(path)
}
post(Load("missing-save.txt"))'''),
        ("h2", "Saving structured data"),
        ("p", "Combine with `@clpp.json` to save dictionaries and arrays, and with `@clpp.path` to build file names."),
        ("example", '''link @clpp.fs as Fs
link @clpp.json as Json
link @clpp.path as Path

string file = Path.join(".", "slot1.json")
Fs.write(file, Json.stringify({ Level = 4, Gold = 250 }))
dictionary<string, number> save = Json.parse(Fs.read(file))
post(save["Gold"])'''),
        ("note", "Paths are relative to the folder where the program runs. Text is read and written as UTF-8."),
    ],
    "Table Functions": [
        ("h2", "Dictionaries"),
        ("example", '''link @clpp.table as Table
dictionary<string, number> prices = { Sword = 30, Shield = 20 }
post(Table.keys(prices))
post(Table.values(prices))
post(Table.has(prices, "Bow"))
post(Table.get(prices, "Bow", 0))
dictionary<string, number> sale = Table.merge(prices, { Sword = 25 })
post(sale)'''),
        ("h2", "Arrays: new arrays, the original stays"),
        ("p", "The `Table` functions return new collections and leave the argument as it was; the built-ins `push`, `pop`, `insert`, `remove` and `sort` change the array itself."),
        ("example", '''link @clpp.table as Table
array<number> rolls = { 4, 1, 6, 1, 3 }
post(Table.sorted(rolls))
post(Table.unique(rolls))
post(Table.reverse(rolls))
post(Table.slice(rolls, 1, 3))
post(rolls)'''),
        ("h2", "Numbers"),
        ("example", '''link @clpp.table as Table
array<number> damage = { 12, 7, 30, 18 }
post(Table.sum(damage))
post(Table.min(damage) .: " to " .: Table.max(damage))
post(Table.range(0, 5))
post(Table.fill(3, 0))'''),
        ("h2", "Searching"),
        ("example", '''link @clpp.table as Table
array<string> bag = { "key", "map", "key" }
post(Table.contains(bag, "map"))
post(Table.indexOf(bag, "key"))
post(Table.count(bag, "key"))
post(Table.isEmpty(bag))'''),
        ("tip", "Every function with its own example is in API: Table."),
    ],
    "Collection Rules": [
        ("h2", "Passing a collection to a function"),
        ("p", "A function receives the same array, not a copy: changes made inside are seen by the caller. Copy with `Table.copy` when the function must not change the original."),
        ("example", '''link @clpp.table as Table
void AddBonus(array<number> scores) {
    push(scores, 100)
}
array<number> mine = { 1, 2 }
AddBonus(mine)
post(mine)
array<number> safe = Table.copy(mine)
AddBonus(safe)
post(mine)
post(safe)'''),
        ("h2", "Reading outside the array"),
        ("p", "An index that is not in the array is an error with the index and the length, never a silent `null`."),
        ("error", '''array<number> items = { 1, 2, 3 }
post(items[3])'''),
        ("h2", "Missing dictionary keys"),
        ("p", "Reading a key that is not there is an error too. Check with `Table.has` or read with a fallback with `Table.get`."),
        ("example", '''link @clpp.table as Table
dictionary<string, number> stock = { Apples = 3 }
post(Table.has(stock, "Pears"))
post(Table.get(stock, "Pears", 0))'''),
        ("h2", "Changing a collection while looping"),
        ("p", "Build a new array instead of removing items from the one you are looping over."),
        ("example", '''array<number> hp = { 10, 0, 7, 0 }
array<number> alive = {}
for (number h in hp) {
    if (h > 0) {
        push(alive, h)
    }
}
post(alive)'''),
    ],
}
