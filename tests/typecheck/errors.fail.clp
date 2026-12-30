<< Type errors the checker must report: `clpp-boot check --expect` compares each
<< `expect:` comment with the errors found on that line, and fails on any other error.

link @clpp.math as Math
link @clpp.text as Text
link @clpp.vec as Vec
link @clpp.collections as Collections
link @clpp.tasks as Tasks
link @clpp.sys as Sys
link @clpp.notify as Notify

def Player {
    string Name
    number Health = "full"  << expect: default of field 'Health'

    void Heal(number amount) {
        @Health += amount
        return amount  << expect: void function cannot return
    }

    string Title() {
        return @Health  << expect: return value: expected string
    }
}

number Twice(number value) {
    return value * 2
}

number count = "ten"  << expect: 'count': expected number, got string
string label = 42  << expect: 'label': expected string
bool ready = 1  << expect: 'ready': expected bool
float ratio = 3
number whole = 2.5  << expect: whole
Player hero = Player { Name = 7 }  << expect: field 'Name'
hero.Health = "low"  << expect: assignment: expected number
hero.Heal("ten")  << expect: argument 1 of Heal
Twice("two")  << expect: argument 1 of Twice
array<number> scores = { 1, "two", 3 }  << expect: array element
push(scores, "four")  << expect: pushed value
dictionary<string, number> ages = {}
ages[5] = 1  << expect: dictionary key
if (count) {  << expect: if needs a bool
    post("never")
}
post("total: " + count)  << expect: does not join text
post(ready and count)  << expect: 'and' needs bool
post(label < count)  << expect: cannot compare string with number
for (number item in 5) {  << expect: cannot loop over number
    post(item)
}
Text.trim(5)  << expect: argument 1 of trim
Math.sqrt("nine")  << expect: argument 1 of sqrt
hero.Mana = 3  << expect: has no member 'Mana'
enum class Light {
    Red,
    Green,
    Blue
}
Light now = Light::Red
match (now) {  << expect: match does not cover Light::Blue
    Light::Red => post("stop")
    Light::Green => post("go")
}
match (now) {
    "red" => post("x")  << expect: match case is string
    _ => post("y")
}
auto twice = func (number x) -> number {
    return "two"  << expect: return value: expected number, got string
}
def Box<T> {
    T Value
}
Box<number> box = Box<number> { Value = 1 }
string wrongBox = box.Value  << expect: 'wrongBox': expected string, got number
optional<Player> maybe = null
post(maybe.Name)  << expect: may be null
number unsafe = maybe  << expect: expected number
if (maybe != null) {
    post(maybe.Name)
}
def Animal {
    string Sound = "..."
}
def Dog:Animal {
    number Tricks
}
Animal pet = Dog {}
Dog notADog = Animal {}  << expect: 'notADog': expected Dog, got Animal
number sound = pet.Sound  << expect: 'sound': expected number, got string
Dog rex = Dog { Sound = "woof", Tricks = 2 }
string tricks = rex.Tricks  << expect: 'tricks': expected string, got number
string inherited = rex.Sound

<< Function types: `func` and aliases of it only take functions.
def Handler = func
number Doubled(number x) {
    return x * 2
}
void Register(Handler f) {
    f(1)
}
Register(Doubled)
Register(func (number x) -> number { return x })
Register(5)  << expect: argument 1 of Register: expected func, got number
func notAFunction = "text"  << expect: 'notAFunction': expected func, got string

<< Unknown types are errors wherever they are written.
Wizzard merlin = null  << expect: unknown type 'Wizzard'
string Describe(Missing thing) {  << expect: unknown type 'Missing'
    return ""
}
array<Ghost> ghosts = {}  << expect: unknown type 'Ghost'
Nowhere.Thing lost = null  << expect: unknown module 'Nowhere'

<< Optionals are conditions; other values need a comparison.
optional<Dog> perhaps = null
if (perhaps) {
    post(perhaps.Tricks)
}
number total = 3
if (total) {  << expect: if needs a bool, got number
    post(total)
}

<< Mistakes found by the programmer test battery.
number lifeCount = 3
lifeCount(2)  << expect: 'lifeCount' has type number: it is not a function
enum class Gear {
    Park,
    Drive(number speed)
}
<< Every variant returns: nothing is missing at the end.
number SpeedOf(Gear gear) {
    match (gear) {
        Gear::Park => return 0
        Gear::Drive(speed) => return speed
    }
}
number TextLength(string word) {  << expect: TextLength can reach its end without returning a number
    match (word) {
        "a" => return 1
        "b" => return 2
    }
}
post(SpeedOf(Gear::Drive(3)) + TextLength("a"))
number HalfOf(number x) {  << expect: HalfOf can reach its end without returning a number
    if (x > 0) {
        return x / 2
    }
}
number Clamped(number x) {
    while (true) {
        if (x > 0) {
            return x
        }
        x += 1
    }
}
string Picked(number kind) {
    match (kind) {
        0 => return "zero"
        _ => return "other"
    }
}
post(Fs.exists("a"))  << expect: 'Fs' is not defined
Dog fido = Dog {}
if (fido.Sound == 3) {  << expect: comparing string with number is always false
    post("never")
}
post(declaredLater)  << expect: 'declaredLater' is used before it is declared
number declaredLater = 1

<< abstract: only a base; final: never a base.
abstract def Vehicle {
    number Wheels
}
def Car:Vehicle {
    string Brand
}
final def Coin {
    number Value
}
Vehicle generic = Vehicle { Wheels = 2 }  << expect: Vehicle is abstract
Vehicle viaType = { Wheels = 3 }  << expect: Vehicle is abstract
Vehicle car = Car { Wheels = 4, Brand = "x" }
def FakeCoin:Coin {  << expect: Coin is final, so FakeCoin cannot inherit from it
    bool Fake
}

<< !private members: only the def and its children use them.
def Vault {
    !private number Pin = 1234
    !private
    string Secret = "x"
    !public
    string Label = "vault"

    bool Open(number pin) {
        return pin == @Pin and @Check()
    }

    !private bool Check() {
        return true
    }
}
Vault vault = { Label = "main" }
post(vault.Label)
post(vault.Open(1))
post(vault.Pin)  << expect: field 'Pin' is private in Vault
post(vault.Secret)  << expect: field 'Secret' is private in Vault
vault.Check()  << expect: method 'Check' is private in Vault
Vault forced = { Pin = 1 }  << expect: field 'Pin' is private in Vault

<< Operators: only the ones a def declares, with the right argument.
def Point2 {
    float X

    bool operator <(Point2 other) {
        return @X < other.X
    }
}
Point2 p1 = { X = 1.0 }
Point2 p2 = { X = 2.0 }
post(p1 < p2)
post(p1 >= p2)
post(p1 + p2)  << expect: Point2 has no operator +
post(p1 < 3)  << expect: operator < of Point2 takes Point2, got number
post(-p1)  << expect: Point2 has no operator - (negation)

<< value def: fields never change after creation.
value def Color {
    number R
    number G

    void Brighten() {
        @R += 10  << expect: Color is a value def: field 'R' cannot change
    }
}
Color red = { R = 255, G = 0 }
red.G = 5  << expect: Color is a value def: field 'G' cannot change
red.R++  << expect: Color is a value def: field 'R' cannot change

<< @clpp.vec: the std vectors are value defs with typed operators.
Vec.Vec2 spot = Vec.V2(1.0, 2.0)
spot.X = 5.0  << expect: Vec2 is a value def: field 'X' cannot change
Vec.Vec2 doubled = spot * spot  << expect: operator * of Vec2 takes float, got Vec2
Vec.Vec5 far = Vec.V2(0.0, 0.0)  << expect: module Vec has no type 'Vec5'
float size = spot.Length(3.0)  << expect: Length expects 0 argument(s), got 1
Vec.Vec3 depth = Vec.V2(1.0, 1.0)  << expect: 'depth': expected Vec3, got Vec2

<< defer: runs while its block ends, so it cannot jump out of it.
number Leave() {
    defer {
        return 1  << expect: 'return' cannot leave a defer
    }
    for (number i in 0 .. 3) {
        defer {
            break  << expect: 'break' cannot leave a defer
        }
        defer {
            for (number j in 0 .. 2) {
                continue
            }
        }
    }
    defer post(missingName)  << expect: 'missingName' is not defined
    return 2
}

<< Iterators: for-in over a def calls its array<T> Items().
def NoItems {
    number X
}
def BadItems {
    number Items() {
        return 1
    }
}
def Words {
    array<string> Items() {
        return { "a" }
    }
}
for (number p in NoItems { X = 1 }) {  << expect: cannot loop over NoItems
    post(p)
}
for (number w in BadItems { }) {  << expect: cannot loop over BadItems: its Items() returns number, not an array
    post(w)
}
for (number n in Words { }) {  << expect: loop variable 'n': expected number, got string
    post(n)
}
for (string word in Words { }) {
    post(word)
}

<< Enums with data: fields are checked when created and when matched.
enum class Figure {
    Disk(float r),
    Box(float w, float h),
    Dot
}
Figure f1 = Figure::Disk("big")  << expect: field 'r' of Figure::Disk: expected float, got string
Figure f2 = Figure::Box(1.0)  << expect: Figure::Box takes 2 field(s), got 1
Figure f3 = Figure::Dot(2.0)  << expect: Figure::Dot has no fields: write it without (...)
Figure f4 = Figure::Disk  << expect: Figure::Disk has fields: create it with Figure::Disk(...)
match (f1) {  << expect: match does not cover Figure::Dot
    Figure::Disk(r, extra) => post(r)  << expect: Figure::Disk has 1 field(s), the pattern names 2
    Figure::Box(w, h) => post(w .: h)
}
match (f1) {
    Figure::Disk(r) => {
        string text = r  << expect: 'text': expected string, got float
    }
    Figure::Box(1.0, h) => post(h)  << expect: a match pattern takes names for the fields: write a name or _
    _ => post("x")
}
match (f1) {
    Figure::Disk(r), Figure::Dot => post("y")  << expect: a pattern that names fields must be alone in its case
    _ => post("z")
}

<< @clpp.collections: generic collections check their element types.
Collections.Set<number> ids = {}
ids.Add("seven")  << expect: argument 1 of Add: expected number, got string
Collections.Stack<string> names = {}
number top = names.Pop()  << expect: 'top': expected number, got string
Collections.SortedMap<string, number> sorted = {}
sorted.Set(1, 2)  << expect: argument 1 of Set: expected string, got number
Collections.Bag<number> bag2 = {}  << expect: module Collections has no type 'Bag'
for (number n in names) {  << expect: loop variable 'n': expected number, got string
    post(n)
}

<< assert / assertEqual
assert(5, "five")  << expect: assert() needs a bool condition, got number
assert(true, 5)  << expect: assert() needs a text message, got number
assert(true)  << expect: assert expects 2 argument(s), got 1
assertEqual(1, "1")  << expect: assertEqual compares number with string: they can never be equal

<< Items() returning enum values: the item type is the def file's enum (no error).
enum class Switch {
    On,
    Off
}
def Switches {
    array<Switch> Items() {
        return { Switch::On }
    }
}
for (Switch s in Switches { }) {
    post(s)
}

<< typeof(path): the declared type of a variable or of a field path
def Tile {
    float X
    float Y
}
def Walker {
    string Name
    Tile At
}
number livesLeft = 3
Walker walker = Walker { Name = "Ada", At = Tile { X = 1.0, Y = 2.0 } }
def Lives = typeof(livesLeft)
Lives moreLives = 4
Lives fewerLives = "five"  << expect: 'fewerLives': expected number, got string
typeof(livesLeft) flag = true  << expect: 'flag': expected number, got bool
typeof(walker.At) spotted = 3  << expect: 'spotted': expected Tile, got number
typeof(walker.Name) title = "hero"
typeof(nowhere) missing = 1  << expect: 'nowhere' is not defined

<< @clpp.tasks: channels and the scheduler check their arguments.
Tasks.Channel<number> inbox = {}
inbox.Send("hello")  << expect: argument 1 of Send: expected number, got string
string fromInbox = inbox.Receive()  << expect: 'fromInbox': expected string, got number
Tasks.Scheduler world = {}
world.Spawn(3, func () -> bool { return true })  << expect: argument 1 of Spawn: expected string, got number
world.Spawn("idle", 5)  << expect: argument 2 of Spawn: expected func, got number
world.Sleep("long")  << expect: argument 1 of Sleep: expected number, got string
Tasks.Pipe<number> pipe = {}  << expect: module Tasks has no type 'Pipe'

<< extern: only types C understands cross into native code.
extern "c" i32 SumAll(array<string> values)  << expect: extern SumAll cannot take a array<string> as a parameter
extern def CPair {
    i32 Left
    string Name  << expect: field Name of extern def CPair must be a C number, not string
}
extern def CWide {
    f64 X
    f64 Y
}
extern "c" CWide MakeWide(i32 x)  << expect: extern MakeWide cannot take a CWide as a result
extern "c" void Each(func<f64, i32> visit)  << expect: extern Each cannot take a f64 as a callback parameter
extern "c" void Sorted(func<CPair, f64> compare)  << expect: extern Sorted cannot take a f64 as a callback result
extern "c" void Plain(func visit)  << expect: extern Plain cannot take a func as a parameter
extern "c" Tile MakeTile(i32 x)  << expect: extern MakeTile cannot take a Tile as a result

<< :is / :isnt: a type test that can never pass (or never fail) is an error.
def IsShape {
    string Name
}
def IsCircle : IsShape {
    number R
}
def IsTree {
    number Age
}
string isName = "Ana"
IsShape isShape = IsCircle { Name = "c", R = 1 }
post(isName:is<number>)  << expect: this type test is always false: the value is a string
post(isShape:is<IsTree>)  << expect: this type test is always false: the value is a IsShape
post(isShape:isnt<IsTree | bool>)  << expect: this type test is always true: the value is a IsShape
post(isName:is<Strnig>)  << expect: unknown type 'Strnig'
post(isShape:is<IsCircle> and isShape:is<IsTree | IsCircle>)

<< comptime: runs while compiling, so no variables, no @this and no output.
number comptimeLimit = 10
number ComptimeTwice(number x) {
    return comptime { return x * 2 }  << expect: comptime cannot use the variable 'x'
}
const number COMPTIME_NEXT = comptime { return comptimeLimit + 1 }  << expect: comptime cannot use the variable 'comptimeLimit'
number ComptimeLoud() {
    return comptime {
        post("compiling")  << expect: comptime cannot call post
        return 1
    }
}
def ComptimeBox {
    number Size
    number Get() {
        return comptime { return @Size }  << expect: comptime cannot use @this
    }
}

<< Attributes that cannot work where they are written.
!mustuse
void AttributeLog(string text) {  << expect: !mustuse on AttributeLog, which returns nothing
    post(text)
}
!test
number AttributeTestWithArgument(number x) {  << expect: !test function AttributeTestWithArgument cannot take parameters
    return x
}
def AttributeThing {
    !test
    void Check() {  << expect: !test on the method Check: only functions can be tests
    }
}

<< Typed functions: func<parameters..., result>.
func<number, number> TypedAdder(number n) {
    return func(number x) -> number {
        return x + n
    }
}
func<number, number> typedAdd = TypedAdder(5)
string typedText = typedAdd(1)  << expect: 'typedText': expected string, got number
number typedWrongArg = typedAdd("a")  << expect: argument 1 of typedAdd: expected number, got string
number typedNoArg = typedAdd()  << expect: typedAdd expects 1 argument(s), got 0
func<number, string> typedWrongType = TypedAdder(1)  << expect: 'typedWrongType': expected func<number, string>, got func<number, number>
func<string> typedVoidLambda = func() -> void {  << expect: 'typedVoidLambda': expected func<string>, got func<void>
}
void TypedApply(func<bool, number> f) {
    f(1)  << expect: argument 1 of f: expected bool, got number
}

<< Machine readings and notifications.
string machineCpu = Sys.cpuUsage()  << expect: 'machineCpu': expected string, got float
Notify.send("only a title")  << expect: send expects 2 argument(s), got 1
number machineAnswer = Notify.ask("Title", "Question?")  << expect: 'machineAnswer': expected number, got bool

<< `{}` is a dictionary where one is expected, also inside optional and push.
def EmptyHolder {
    optional<dictionary<string, bool>> Maybe
    void Clear() {
        @Maybe = {}
    }
}
array<dictionary<string, bool>> emptyMany = {}
push(emptyMany, {})
push(emptyMany, "x")  << expect: pushed value: expected dictionary<string, bool>, got string
dictionary<string, bool> emptyWrong = {}
emptyWrong = "x"  << expect: assignment: expected dictionary<string, bool>, got string

<< sort with a function.
array<EmptyHolder> holders = {}
sort(holders)  << expect: sort() needs an array of numbers or of text, got array<EmptyHolder>
sort(holders, func(EmptyHolder a, EmptyHolder b) -> bool { return a.Maybe == null })
sort(holders, func(string a, string b) -> bool { return a < b })  << expect: argument 2 of sort: expected
sort(holders, func(EmptyHolder a, EmptyHolder b) -> number { return 1 })  << expect: argument 2 of sort: expected
sort(holders, 1)  << expect: argument 2 of sort: expected
sort()  << expect: sort expects 1 or 2 argument(s), got 0
