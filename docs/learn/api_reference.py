"""API reference pages: every built-in function and every `@clpp` module
member, each with its signature, an explanation and an example that the
site builder runs and type-checks.

The list of functions is read from the runtime itself
(bootstrap/runtime/stdlib.rs and analysis.rs), so a function added there
without an example here stops the build: the reference can never fall
behind the language.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]


def _catalog():
    """(module, member, signature, description) from stdlib.rs."""
    text = (ROOT / "bootstrap" / "runtime" / "stdlib.rs").read_text(encoding="utf-8")
    body = text[text.index("pub const CATALOG"):]
    body = body[: body.index("\n];")]  # a description may contain "];"
    return re.findall(r'\(\s*"(\w+)",\s*"(\w+)",\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\s*\)', body)


def _builtins():
    """(name, signature, description) from analysis.rs BUILTINS."""
    text = (ROOT / "bootstrap" / "runtime" / "analysis.rs").read_text(encoding="utf-8")
    body = text[text.index("pub const BUILTINS"):]
    body = body[: body.index("\n];")]  # a description may contain "];"
    return re.findall(r'\(\s*"(\w+)",\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\s*\)', body)


def _unescape(s):
    return s.replace('\\"', '"').replace("\\\\", "\\")


# ------------------------------------------------------------------ built-ins

BUILTIN_EXAMPLES = {
    "post": '''post("hello")
post(42)
post(array<number>(1, 2, 3))
post({ Name = "Ada" })''',
    "warn": '''warn("low on memory")  << goes to the error output, not to post's output
post("still running")''',
    "report": '''number Divide(number a, number b) {
    if (b == 0) {
        report("cannot divide by zero")
    }
    return a / b
}

try {
    Divide(1, 0)
} catch (e) {
    post("caught: " .: e)
}''',
    "len": '''post(len("héllo"))
post(len(array<number>(4, 5, 6)))
dictionary<string, number> ages = { Ada = 36, Bob = 20 }
post(len(ages))''',
    "push": '''array<string> log = {}
push(log, "start")
push(log, "middle", "end")
post(log)''',
    "pop": '''array<number> stack = { 1, 2, 3 }
number top = pop(stack)
post(top .: " " .: len(stack))''',
    "insert": '''array<string> queue = { "b", "c" }
insert(queue, 0, "a")
insert(queue, len(queue), "d")
post(queue)''',
    "remove": '''array<string> items = { "a", "b", "c" }
string removed = remove(items, 1)
post(removed .: " " .: len(items))

dictionary<string, number> stock = { Apples = 3, Pears = 5 }
remove(stock, "Apples")
post(stock)''',
    "find": '''array<string> names = { "Ada", "Bob" }
post(find(names, "Bob"))
post(find(names, "Zoe"))
post(find("banana", "nan"))
dictionary<string, number> stock = { Apples = 3 }
post(find(stock, "Apples"))''',
    "sort": '''array<number> scores = { 30, 10, 20 }
sort(scores)
post(scores)
array<string> names = { "rui", "ada", "bob" }
sort(names)
post(names)
sort(names, func(string a, string b) -> bool { return a > b })
post(names)''',
    "args": '''array<string> given = args()
post(`started with ${len(given)} argument(s)`)''',
    "freeze": '''dictionary<string, number> settings = freeze({ Speed = 16 })
try {
    settings["Speed"] = 99
} catch (e) {
    post(e)
}
post(settings["Speed"])''',
    "unfreeze": '''array<number> fixed = freeze(array<number>(1, 2))
unfreeze(fixed)
push(fixed, 3)
post(fixed)''',
    "isfreeze": '''array<number> values = { 1 }
post(isfreeze(values))
freeze(values)
post(isfreeze(values))''',
    "assert": '''number lives = 3
assert(lives > 0, "the player has lives")
try {
    assert(lives > 5, "more than five lives")
} catch (e) {
    post(e)
}''',
    "assertEqual": '''assertEqual(2 + 2, 4)
assertEqual({ 1, 2 }, { 1, 2 })
try {
    assertEqual("hp: " .: 9, "hp: 10")
} catch (e) {
    post(e)
}''',
}

BUILTIN_NOTES = {
    "post": "Arrays, dictionaries and objects are printed with their contents. Use it for program output; use `warn` for diagnostics.",
    "report": "Raises an error that stops the program unless a `try`/`catch` takes it. `report(SomeErrorDef { ... })` raises an object that a typed `catch (SomeErrorDef e)` can catch.",
    "len": "Counts characters (not bytes) in text. O(1) for arrays and dictionaries.",
    "push": "Changes the array in place (amortized O(1)). Fails on a frozen array.",
    "pop": "Fails on an empty array: check `len(items) > 0` first.",
    "insert": "O(n): items after the index move. Inserting at the end is the same as `push`.",
    "remove": "With an array, O(n) and the index must exist; with a dictionary, the key must exist.",
    "find": "Returns -1 when the value is missing (arrays, text) and a bool for dictionaries.",
    "sort": "Sorts numbers or texts in place, ascending. With a function as the second argument it sorts anything, by any rule: return true when `a` goes before `b`. Values that tie keep their order. `Table.sorted` returns a sorted copy instead.",
    "freeze": "Shallow: tables inside a frozen table can still change. Use it for configuration and constants shared by many modules.",
}

# ------------------------------------------------------------------ modules

EXAMPLES = {
    # math: constants
    "math.pi": "link @clpp.math as Math\npost(Math.pi)",
    "math.tau": "link @clpp.math as Math\npost(Math.tau == 2.0 * Math.pi)",
    "math.e": "link @clpp.math as Math\npost(Math.e)",
    "math.huge": "link @clpp.math as Math\nfloat best = Math.huge\nfor (float d in array<float>(4.5, 2.0, 9.0)) {\n    best = Math.min(best, d)\n}\npost(best)",
    "math.nan": "link @clpp.math as Math\npost(Math.isNan(Math.nan))\npost(Math.nan == Math.nan)",
    "math.epsilon": "link @clpp.math as Math\nfloat a = 0.1 + 0.2\npost(Math.abs(a - 0.3) < Math.epsilon)",
    "math.maxInt": "link @clpp.math as Math\npost(Math.maxInt)",
    "math.minInt": "link @clpp.math as Math\npost(Math.minInt)",
    # math: rounding and sign
    "math.abs": "link @clpp.math as Math\npost(Math.abs(-5))\npost(Math.abs(-2.5))",
    "math.sign": "link @clpp.math as Math\npost(Math.sign(-3.0) .: \" \" .: Math.sign(0.0) .: \" \" .: Math.sign(7.5))",
    "math.floor": "link @clpp.math as Math\npost(Math.floor(2.7) .: \" \" .: Math.floor(-2.5))",
    "math.ceil": "link @clpp.math as Math\npost(Math.ceil(2.1) .: \" \" .: Math.ceil(-2.5))",
    "math.round": "link @clpp.math as Math\npost(Math.round(2.5) .: \" \" .: Math.round(-2.5) .: \" \" .: Math.round(2.4))",
    "math.trunc": "link @clpp.math as Math\npost(Math.trunc(2.9) .: \" \" .: Math.trunc(-2.9))",
    "math.fract": "link @clpp.math as Math\npost(Math.fract(3.25))",
    # math: powers and roots
    "math.sqrt": "link @clpp.math as Math\npost(Math.sqrt(16.0))\npost(Math.sqrt(2.0))",
    "math.cbrt": "link @clpp.math as Math\npost(Math.cbrt(27.0))",
    "math.pow": "link @clpp.math as Math\npost(Math.pow(2, 10))\npost(Math.pow(9.0, 0.5))",
    "math.log2": "link @clpp.math as Math\npost(Math.log2(1024.0))",
    "math.log10": "link @clpp.math as Math\npost(Math.log10(1000.0))",
    "math.atan2": "link @clpp.math as Math\npost(Math.deg(Math.atan2(1.0, 1.0)))\npost(Math.deg(Math.atan2(1.0, -1.0)))",
    "math.exp":"link @clpp.math as Math\npost(Math.exp(1.0) == Math.e)",
    "math.log": "link @clpp.math as Math\npost(Math.log(Math.e))\npost(Math.log(100.0) / Math.log(10.0))",
    # math: trigonometry
    "math.sin": "link @clpp.math as Math\npost(Math.round(Math.sin(Math.pi / 2.0)))",
    "math.cos": "link @clpp.math as Math\npost(Math.cos(0.0))",
    "math.tan": "link @clpp.math as Math\npost(Math.round(Math.tan(Math.pi / 4.0) * 100.0) / 100.0)",
    "math.asin": "link @clpp.math as Math\npost(Math.deg(Math.asin(1.0)))",
    "math.acos": "link @clpp.math as Math\npost(Math.deg(Math.acos(0.0)))",
    "math.atan": "link @clpp.math as Math\npost(Math.deg(Math.atan(1.0)))",
    "math.sinh": "link @clpp.math as Math\npost(Math.sinh(0.0))",
    "math.cosh": "link @clpp.math as Math\npost(Math.cosh(0.0))",
    "math.tanh": "link @clpp.math as Math\npost(Math.tanh(0.0))",
    "math.hypot": "link @clpp.math as Math\npost(Math.hypot(3.0, 4.0))",
    # math: comparison and interpolation
    "math.min": "link @clpp.math as Math\npost(Math.min(3, 8))\npost(Math.min(2.5, 1.5))",
    "math.max": "link @clpp.math as Math\npost(Math.max(3, 8))",
    "math.clamp": "link @clpp.math as Math\npost(Math.clamp(150, 0, 100) .: \" \" .: Math.clamp(-5, 0, 100) .: \" \" .: Math.clamp(42, 0, 100))",
    "math.lerp": "link @clpp.math as Math\npost(Math.lerp(0.0, 10.0, 0.25))",
    "math.deg": "link @clpp.math as Math\npost(Math.deg(Math.pi))",
    "math.rad": "link @clpp.math as Math\npost(Math.rad(180.0) == Math.pi)",
    "math.isNan": "link @clpp.math as Math\npost(Math.isNan(0.0 / 0.0) .: \" \" .: Math.isNan(1.0))",
    "math.isInf": "link @clpp.math as Math\npost(Math.isInf(1.0 / 0.0) .: \" \" .: Math.isInf(1.0))",
    # math: random
    "math.random": "link @clpp.math as Math\nMath.seed(7)\nfloat roll = Math.random()\npost(roll >= 0.0 and roll < 1.0)",
    "math.randomInt": "link @clpp.math as Math\nMath.seed(7)\nnumber dice = Math.randomInt(1, 6)\npost(dice >= 1 and dice <= 6)",
    "math.seed": "link @clpp.math as Math\nMath.seed(42)\nnumber first = Math.randomInt(1, 1000)\nMath.seed(42)\npost(Math.randomInt(1, 1000) == first)",
    # text
    "text.trim": 'link @clpp.text as Text\npost("[" .: Text.trim("  hi  ") .: "]")',
    "text.trimStart": 'link @clpp.text as Text\npost("[" .: Text.trimStart("  hi  ") .: "]")',
    "text.trimEnd": 'link @clpp.text as Text\npost("[" .: Text.trimEnd("  hi  ") .: "]")',
    "text.lower": 'link @clpp.text as Text\npost(Text.lower("Hello ÇÃO"))',
    "text.upper": 'link @clpp.text as Text\npost(Text.upper("hello ção"))',
    "text.contains": 'link @clpp.text as Text\npost(Text.contains("swordfish", "fish"))',
    "text.startsWith": 'link @clpp.text as Text\npost(Text.startsWith("player_01", "player_"))',
    "text.endsWith": 'link @clpp.text as Text\npost(Text.endsWith("save.json", ".json"))',
    "text.indexOf": 'link @clpp.text as Text\npost(Text.indexOf("banana", "an") .: " " .: Text.indexOf("banana", "x"))',
    "text.lastIndexOf": 'link @clpp.text as Text\npost(Text.lastIndexOf("banana", "an"))',
    "text.count": 'link @clpp.text as Text\npost(Text.count("banana", "a"))',
    "text.replace": 'link @clpp.text as Text\npost(Text.replace("one two two", "two", "2"))',
    "text.split": 'link @clpp.text as Text\npost(Text.split("a,b,,c", ","))',
    "text.join": 'link @clpp.text as Text\npost(Text.join(array<string>("a", "b", "c"), " - "))',
    "text.repeat": 'link @clpp.text as Text\npost(Text.repeat("ab", 3))',
    "text.reverse": 'link @clpp.text as Text\npost(Text.reverse("abc ção"))',
    "text.chars": 'link @clpp.text as Text\npost(Text.chars("olá"))',
    "text.code": 'link @clpp.text as Text\npost(Text.code("A"))',
    "text.fromCode": 'link @clpp.text as Text\npost(Text.fromCode(65) .: Text.fromCode(231))',
    "text.padLeft": 'link @clpp.text as Text\npost(Text.padLeft("7", 3, "0"))',
    "text.padRight": 'link @clpp.text as Text\npost(Text.padRight("Name", 8, ".") .: "Ada")',
    "text.toNumber": 'link @clpp.text as Text\npost(Text.toNumber("42") + 1)\npost(Text.toNumber("0xFF"))',
    "text.isNumber": 'link @clpp.text as Text\npost(Text.isNumber("12") .: " " .: Text.isNumber("12a"))',
    "text.format": 'link @clpp.text as Text\npost(Text.format("{} has {} hp", "Ada", 100))',
    # table
    "table.keys": "link @clpp.table as Table\ndictionary<string, number> stock = { Apples = 3, Pears = 5 }\npost(Table.keys(stock))",
    "table.values": "link @clpp.table as Table\ndictionary<string, number> stock = { Apples = 3, Pears = 5 }\npost(Table.values(stock))",
    "table.has": "link @clpp.table as Table\ndictionary<string, number> stock = { Apples = 3 }\npost(Table.has(stock, \"Apples\") .: \" \" .: Table.has(stock, \"Kiwis\"))",
    "table.get": "link @clpp.table as Table\ndictionary<string, number> stock = { Apples = 3 }\npost(Table.get(stock, \"Kiwis\", 0))",
    "table.merge": "link @clpp.table as Table\ndictionary<string, number> base = { Speed = 16, Jump = 50 }\ndictionary<string, number> custom = { Speed = 20 }\npost(Table.merge(base, custom))",
    "table.copy": "link @clpp.table as Table\narray<number> original = { 1, 2 }\narray<number> copy = Table.copy(original)\npush(copy, 3)\npost(original)\npost(copy)",
    "table.reverse": "link @clpp.table as Table\npost(Table.reverse(array<number>(1, 2, 3)))",
    "table.sorted": "link @clpp.table as Table\narray<number> scores = { 30, 10, 20 }\npost(Table.sorted(scores))\npost(scores)",
    "table.contains": "link @clpp.table as Table\npost(Table.contains(array<string>(\"a\", \"b\"), \"b\"))",
    "table.indexOf": "link @clpp.table as Table\npost(Table.indexOf(array<string>(\"a\", \"b\"), \"b\"))",
    "table.count": "link @clpp.table as Table\npost(Table.count(array<number>(1, 2, 1, 1), 1))",
    "table.slice": "link @clpp.table as Table\npost(Table.slice(array<number>(10, 20, 30, 40), 1, 3))",
    "table.concat": "link @clpp.table as Table\npost(Table.concat(array<number>(1, 2), array<number>(3)))",
    "table.unique": "link @clpp.table as Table\npost(Table.unique(array<number>(3, 1, 3, 2, 1)))",
    "table.range": "link @clpp.table as Table\npost(Table.range(0, 5))",
    "table.fill": "link @clpp.table as Table\narray<number> zeros = Table.fill(4, 0)\nzeros[1] = 9\npost(zeros)",
    "table.sum": "link @clpp.table as Table\npost(Table.sum(array<number>(1, 2, 3)))",
    "table.min": "link @clpp.table as Table\npost(Table.min(array<number>(4, 1, 3)))",
    "table.max": "link @clpp.table as Table\npost(Table.max(array<number>(4, 1, 3)))",
    "table.isEmpty": "link @clpp.table as Table\npost(Table.isEmpty(array<number>()) .: \" \" .: Table.isEmpty(array<number>(1)))",
    # time
    "time.now": "link @clpp.time as Time\nfloat started = Time.now()\npost(started > 1700000000.0)",
    "time.millis": "link @clpp.time as Time\nnumber start = Time.millis()\npost(Time.millis() >= start)",
    "time.clock": "link @clpp.time as Time\nfloat start = Time.clock()\nnumber total = 0\nfor (number i in 0 .. 1000) {\n    total += i\n}\nfloat elapsed = Time.clock() - start\npost(total .: \" \" .: (elapsed >= 0.0))",
    "time.sleep": "link @clpp.time as Time\nnumber start = Time.millis()\nTime.sleep(20)\npost(Time.millis() - start >= 20)",
    "time.date": "link @clpp.time as Time\ndictionary<string, number> d = Time.date(0.0)\npost(d[\"year\"] .: \"-\" .: d[\"month\"] .: \"-\" .: d[\"day\"])",
    "time.format": "link @clpp.time as Time\npost(Time.format(86400.0))",
    # json
    "json.parse": "link @clpp.json as Json\nauto data = Json.parse(\"{\\\"name\\\": \\\"Ada\\\", \\\"tags\\\": [\\\"fast\\\"]}\")\npost(data[\"name\"] .: \" \" .: data[\"tags\"][0])",
    "json.stringify": "link @clpp.json as Json\ndictionary<string, number> scores = { ada = 10, bob = 7 }\npost(Json.stringify(scores))",
    "json.pretty": "link @clpp.json as Json\ndictionary<string, number> scores = { ada = 10 }\npost(Json.pretty(scores))",
    # fs (examples run in a temporary folder)
    "fs.write": "link @clpp.fs as Fs\nFs.write(\"save.txt\", \"level=3\")\npost(Fs.read(\"save.txt\"))",
    "fs.read": "link @clpp.fs as Fs\nFs.write(\"notes.txt\", \"line 1\\nline 2\")\nstring text = Fs.read(\"notes.txt\")\npost(len(text))",
    "fs.exists": "link @clpp.fs as Fs\npost(Fs.exists(\"missing.txt\"))\nFs.write(\"here.txt\", \"x\")\npost(Fs.exists(\"here.txt\"))",
}

NOTES = {
    "math.huge": "Start a search for the smallest value with `Math.huge` (and the largest with `-Math.huge`).",
    "math.epsilon": "Floats are approximate: compare them with a tolerance, never with `==` after arithmetic.",
    "math.abs": "Keeps the type: `number` stays `number`, `float` stays `float`.",
    "math.round": "Halves round away from zero (2.5 -> 3, -2.5 -> -3). Returns a `number`.",
    "math.floor": "Use it (or `round`/`trunc`) to turn a `float` into a `number`: CL++ never does it silently.",
    "math.pow": "There is no `**` operator in CL++ (`^` is xor). With whole numbers and a non-negative exponent the result is exact.",
    "math.min": "Generic: two numbers give a number, two floats give a float.",
    "math.clamp": "The usual way to keep health, speed or volume inside limits.",
    "math.lerp": "t = 0 gives a, t = 1 gives b. Good for smooth movement and colors.",
    "math.random": "Pseudo-random, not for passwords or tokens. Call `Math.seed` for repeatable runs (tests, replays).",
    "math.randomInt": "Both ends are included.",
    "text.lower": "Unicode-aware: accented letters change case too.",
    "text.split": "Empty pieces are kept (`a,,b` gives three items). Trim each piece when the input has spaces.",
    "text.join": "Much faster than joining with `.:` in a loop: build an array of pieces, then join once.",
    "text.indexOf": "Counts characters, not bytes, so it matches `len` and indexing.",
    "text.toNumber": "Accepts decimal, hex (`0x`) and binary (`0b`). Check with `Text.isNumber` first when the text comes from a user.",
    "text.format": "Each `{}` takes the next value. Template strings (`` `${x}` ``) are usually clearer for fixed text.",
    "table.copy": "Shallow: objects inside are shared. The copy is never frozen.",
    "table.sorted": "Returns a new array; the original keeps its order. `sort(items)` sorts in place without copying.",
    "table.get": "Reading a missing key with `d[key]` is an error; `Table.get` gives a fallback instead.",
    "table.merge": "Keys of the second dictionary win. Neither input changes.",
    "table.fill": "Like Luau's `table.create(count, value)`. Every slot holds the same value: for objects, fill with `null` and create each one.",
    "table.slice": "`start` is included, `end` is not, like ranges (`0 .. 3`).",
    "table.unique": "Keeps the first time each value appears.",
    "table.range": "Same numbers as the loop range `start .. end`.",
    "time.clock": "Use `clock` to measure durations (monotonic, seconds); `now` is the wall clock and can jump.",
    "time.sleep": "Blocks the whole program.",
    "time.date": "UTC. Keys: year, month, day, hour, minute, second, weekday.",
    "json.parse": "Objects become dictionaries and arrays become arrays; the result is `auto`, so check what you read.",
    "fs.write": "Replaces the whole file. Paths are relative to where the program runs.",
}

MODULE_INTRO = {
    "math": [
        ("p", "`link @clpp.math as Math` gives constants, rounding, powers, trigonometry, interpolation and random numbers. Every function is pure (except `random`, `randomInt` and `seed`) and costs a single machine operation or a few."),
        ("list", [
            "**When to use:** any math beyond `+ - * / %`, turning floats into whole numbers (`floor`, `round`, `trunc`), keeping values in range (`clamp`).",
            "**Watch out:** float results are approximate (`0.1 + 0.2`), compare with `Math.epsilon`. Whole numbers never become floats by themselves: convert on purpose.",
            "**Performance:** native calls; in hot loops cache constants like `Math.pi / 180.0` in a variable.",
        ]),
    ],
    "text": [
        ("p", "`link @clpp.text as Text` works with strings. Strings never change: every function returns a new string. Positions count characters (Unicode), like `len` and `s[i]`."),
        ("list", [
            "**When to use:** cleaning input (`trim`), searching (`contains`, `indexOf`), splitting CSV-like data (`split`), building output (`join`, `padLeft`, `format`).",
            "**Avoid:** joining with `.:` inside a long loop (each step copies the text). Push pieces into an array and `Text.join` once.",
            "**Performance:** ASCII text is indexed in O(1); non-ASCII text builds an index once, then stays O(1).",
        ]),
    ],
    "table": [
        ("p", "`link @clpp.table as Table` works with arrays and dictionaries. Every function returns a new collection and leaves its input as it was; in-place changes are done with the built-ins `push`, `pop`, `insert`, `remove`, `sort`."),
        ("list", [
            "**When to use:** reading dictionaries safely (`has`, `get`), combining (`merge`, `concat`), sums and limits (`sum`, `min`, `max`), copies before changing something shared (`copy`).",
            "**Avoid:** calling a copying function on a large table every frame; keep one array and change it with the built-ins.",
            "**Performance:** each call is O(n) over the collection it copies or scans; `has`/`get` scan the dictionary keys.",
        ]),
    ],
    "time": [
        ("p", "`link @clpp.time as Time` reads clocks, measures durations, sleeps and turns timestamps into dates (UTC)."),
        ("list", [
            "**When to use:** `clock` for benchmarks and cooldowns, `now`/`date`/`format` for timestamps in saves and logs.",
            "**Avoid:** `sleep` in code that must stay responsive; it stops everything.",
        ]),
    ],
    "json": [
        ("p", "`link @clpp.json as Json` reads and writes JSON: objects are dictionaries, arrays are arrays, numbers keep whole/fraction."),
        ("list", [
            "**When to use:** config files, saves, talking to other programs.",
            "**Watch out:** `parse` returns `auto`; validate fields before trusting them (`find(data, \"key\")`).",
        ]),
    ],
    "fs": [
        ("p", "`link @clpp.fs as Fs` reads and writes whole text files."),
        ("list", [
            "**When to use:** saves, configs, logs, tools.",
            "**Watch out:** `read` on a missing file is an error: check `Fs.exists` first, or catch it.",
        ]),
    ],
}

TITLES = {
    "math": ("API: Math", "Math functions"),
    "text": ("API: Text", "Text functions"),
    "table": ("API: Table", "Table functions"),
    "time": ("API: Time", "Time functions"),
    "json": ("API: Json", "Json functions"),
    "fs": ("API: Fs", "File functions"),
}


from api_reference_more import MORE_EXAMPLES, MORE_INTRO, MORE_MODULES, MORE_NOTES, MORE_TITLES, PRACTICE  # noqa: E402

EXAMPLES.update(MORE_EXAMPLES)
NOTES.update(MORE_NOTES)
MODULE_INTRO.update(MORE_INTRO)
TITLES.update(MORE_TITLES)


def _function_blocks(signature, description, example, note):
    blocks = [("h2", signature.split("(")[0].split(" ")[-1])]
    blocks.append(("p", f"`{_unescape(signature)}`: {_unescape(description)}"))
    if note:
        blocks.append(("tip", note))
    blocks.append(("example", example))
    return blocks


def api_lessons():
    missing = []
    lessons = []

    # Built-in functions (no link needed).
    builtin_blocks = [
        ("p", "These functions are always available, without a `link`. The ones that change a collection (`push`, `pop`, `insert`, `remove`, `sort`) change it in place and fail on a frozen collection."),
        ("table", [["Function", "What it does"]] + [[f"`{name}`", _unescape(desc)] for name, _, desc in _builtins()]),
    ]
    for name, signature, desc in _builtins():
        if name not in BUILTIN_EXAMPLES:
            missing.append(name)
            continue
        builtin_blocks += _function_blocks(signature, desc, BUILTIN_EXAMPLES[name], BUILTIN_NOTES.get(name))
    lessons.append({"title": "API: Built-in Functions", "menu": "Built-in functions", "group": "API Reference", "blocks": builtin_blocks})

    catalog = _catalog()
    for module in ["math", "text", "table", "time", "json", "fs"] + MORE_MODULES:
        entries = [c for c in catalog if c[0] == module]
        title, menu = TITLES[module]
        blocks = list(MODULE_INTRO[module])
        blocks.append(("table", [["Member", "What it does"]] + [[f"`{_unescape(sig)}`", _unescape(desc)] for _, _, sig, desc in entries]))
        blocks += PRACTICE.get(module, [])
        for _, member, signature, desc in entries:
            key = f"{module}.{member}"
            if key not in EXAMPLES:
                missing.append(key)
                continue
            blocks += _function_blocks(signature, desc, EXAMPLES[key], NOTES.get(key))
        lessons.append({"title": title, "menu": menu, "blocks": blocks})

    if missing:
        sys.exit("API reference: functions without an example in docs/learn/api_reference.py: " + ", ".join(missing))
    return lessons


API_LESSONS = api_lessons()
