<< Macros: code that writes code, expanded before the program is checked.

<< A statement macro: its body takes the place of the call.
macro swap(name a, name b) {
    auto tmp = a
    a = b
    b = tmp
}

number x = 1
number y = 2
swap!(x, y)
post(x .: " " .: y)

<< Hygiene: the macro's own 'tmp' is not this one.
number tmp = 100
swap!(tmp, x)
post(tmp .: " " .: x)

<< An expression macro: the result is one value.
macro square(expr v) => v * v
post(square!(1 + 2))

<< A block parameter can follow the call, like an if or a for.
macro repeat(expr times, block body) {
    for (number i in 0 .. times) body
}

number i = 7
repeat!(3) {
    post("i is still " .: i)
}

<< Macros can call macros, and types can be parameters.
macro newList(type T, name list) {
    array<T> list = array<T>()
}
newList!(string, names)
push(names, "Ada")
push(names, "Rui")
post(len(names))

macro assertBetween(expr value, expr low, expr high) {
    if (value < low or value > high) {
        report("out of range: " .: value)
    }
}
assertBetween!(square!(3), 1, 10)
post("in range")

<< In a function, with locals of its own each time.
macro clampTo(name target, expr low, expr high) {
    auto lo = low
    auto hi = high
    if (target < lo) {
        target = lo
    }
    if (target > hi) {
        target = hi
    }
}

number Limit(number value) {
    number v = value
    clampTo!(v, 0, 10)
    return v
}
post(Limit(-5) .: " " .: Limit(5) .: " " .: Limit(50))
