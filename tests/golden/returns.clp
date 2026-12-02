<< Golden test: what modules return, function types, and optionals used as
<< conditions (`if (ctx)` means ctx != null).

link "./lib/returns/greeter.clp" as Greet
link "./lib/returns/counter.clp" as Counter

<< A module that returns a function is called like one.
post(Greet("Ada"))
auto greet = Greet
post(greet("Bob"))

<< A module that returns a table: functions and values.
post(Counter.Add(3))
post(Counter.Add(4))
post(Counter.Get())
post(Counter.Name .: " " .: Counter.Limit .: " " .: Counter.Ratio .: " " .: Counter.Enabled)

<< `func` is the type of any function value.
def Callback = func

dictionary<string, Callback> handlers = {}
handlers["double"] = func(number x) -> number { return x * 2 }
handlers["square"] = func(number x) -> number { return x * x }

number Apply(Callback f, number value) {
    return f(value)
}
post(Apply(handlers["double"], 21))
post(Apply(handlers["square"], 9))
func stored = handlers["double"]
post(stored(5))

<< Optionals as conditions.
def Player {
    string Name
    bool Ready
}

string Status(optional<Player> player) {
    if (not player) {
        return "nobody"
    }
    if (player and player.Ready) {
        return player.Name .: " is ready"
    }
    return player.Name .: " is waiting"
}

post(Status(null))
post(Status(Player { Name = "Ada", Ready = true }))
post(Status(Player { Name = "Bob" }))

optional<Player> current = null
bool has = current and current.Ready
post(has)
current = Player { Name = "Cy" }
if (current) {
    post("current: " .: current.Name)
}
post(not current)
post(current or false)

<< Named functions are values too.
number Triple(number x) {
    return x * 3
}
Callback triple = Triple
post(Apply(triple, 5))
post(Apply(Triple, 6))
