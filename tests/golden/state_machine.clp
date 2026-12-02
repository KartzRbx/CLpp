<< State machine + event bus with callbacks, closures in loops, recursion,
<< sized numbers at their limits, generics and JSON config.

link @clpp.json as Json
link @clpp.text as Text

enum class State {
    Idle,
    Walking,
    Attacking,
    Dead
}

def Transition {
    State From
    string Event
    State To
}

def Machine {
    State Current = State::Idle
    array<Transition> Rules = {}
    dictionary<string, array<auto>> Handlers = {}
    array<string> History = {}

    void On(string event, auto handler) {
        if (not find(@Handlers, event)) {
            @Handlers[event] = {}
        }
        push(@Handlers[event], handler)
    }

    bool Fire(string event) {
        for (Transition rule in @Rules) {
            if (rule.From == @Current and rule.Event == event) {
                push(@History, `${@Current} -> ${rule.To}`)
                @Current = rule.To
                if (find(@Handlers, event)) {
                    for (auto handler in @Handlers[event]) {
                        handler(@Current)
                    }
                }
                return true
            }
        }
        return false
    }
}

Machine m = {}
push(m.Rules, Transition { From = State::Idle, Event = "move", To = State::Walking })
push(m.Rules, Transition { From = State::Walking, Event = "stop", To = State::Idle })
push(m.Rules, Transition { From = State::Walking, Event = "attack", To = State::Attacking })
push(m.Rules, Transition { From = State::Attacking, Event = "die", To = State::Dead })

array<string> seen = {}
m.On("move", func (State s) -> void { push(seen, `moved into ${s}`) })
m.On("attack", func (State s) -> void { push(seen, `attacking: ${s}`) })

post(m.Fire("attack"))
post(m.Fire("move"))
post(m.Fire("attack"))
post(m.Fire("die"))
post(m.Fire("move"))
post(m.Current)
post(m.History)
post(seen)

<< Closures created in a loop each keep their own value.
array<auto> makers = {}
for (number i in 0 .. 3) {
    push(makers, func () -> number { return i * 10 })
}
for (auto make in makers) {
    post(make())
}

<< Recursion.
number Fib(number n) {
    if (n < 2) {
        return n
    }
    return Fib(n - 1) + Fib(n - 2)
}
post(Fib(20))

string Reverse(string s) {
    if (len(s) <= 1) {
        return s
    }
    return Reverse(s[1 .. len(s)]) .: s[0]
}
post(Reverse("hello"))

<< Sized numbers at their limits.
u8 small = 255
small += 1
post(small)
i8 signed = -128
signed -= 1
post(signed)
i32 big = 2147483647
big += 1
post(big)
u16 port = (u16 65535)
post(port)
f32 ratio = 0.1
post(ratio * 3)

<< Generics.
def Pair<A, B> {
    A First
    B Second
}
def Stack<T> {
    array<T> Items = {}
    void Push(T value) {
        push(@Items, value)
    }
    optional<T> Pop() {
        if (len(@Items) == 0) {
            return null
        }
        return pop(@Items)
    }
}
Stack<Pair<string, number>> stack = {}
stack.Push(Pair<string, number> { First = "a", Second = 1 })
stack.Push(Pair<string, number> { First = "b", Second = 2 })
optional<Pair<string, number>> top = stack.Pop()
if (top) {
    post(top.First .: top.Second)
}
post(len(stack.Items))

<< JSON config.
string text = "{\"name\": \"Ada\", \"speed\": 16, \"tags\": [\"fast\", \"brave\"], \"admin\": false}"
auto config = Json.parse(text)
post(config["name"])
post(config["speed"] + 4)
post(config["tags"][1])
post(Json.stringify(config))
