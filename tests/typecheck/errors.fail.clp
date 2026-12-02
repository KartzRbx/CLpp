<< Type errors the checker must report: `clpp-boot check --expect` compares each
<< `expect:` comment with the errors found on that line, and fails on any other error.

link @clpp.math as Math
link @clpp.text as Text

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
