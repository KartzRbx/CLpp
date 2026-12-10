<< Function types: func<parameters..., result>.

<< A function that returns another function (a closure that keeps n).
func<number, number> MakeAdder(number n) {
    return func(number x) -> number {
        return x + n
    }
}

<< A function that takes a function.
array<number> Map(array<number> items, func<number, number> f) {
    array<number> out = {}
    for (number item in items) {
        push(out, f(item))
    }
    return out
}

number Double(number x) {
    return x * 2
}

func<number, number> add5 = MakeAdder(5)
post(add5(10))
post(MakeAdder(1)(1))
post(Map({ 1, 2, 3 }, add5))
post(Map({ 1, 2, 3 }, Double))

<< No parameters: the only part is the result.
func<string> greet = func() -> string {
    return "hi"
}
post(greet())

<< Nothing returned: void.
func<string, void> shout = func(string text) -> void {
    post(text .: "!")
}
shout("hey")

<< A function that returns a function that returns nothing.
def Cleanup = func<void>
func<bool, Cleanup> start = func(bool loud) -> Cleanup {
    post("start " .: loud)
    return func() -> void {
        post("cleanup")
    }
}
Cleanup stop = start(true)
stop()

<< In a field.
def Button {
    string Label
    func<string, string> OnClick
}
Button b = Button { Label = "ok", OnClick = func(string who) -> string {
    return who .: " clicked"
} }
post(b.OnClick("Ada"))
