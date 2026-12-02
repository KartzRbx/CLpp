<< assert and assertEqual: silent when right, an error with the details when wrong.

number Double(number x) {
    return x * 2
}

assert(Double(2) == 4, "double of 2")
assertEqual(Double(21), 42)
assertEqual("ab" .: "c", "abc")
assertEqual({ 1, 2, 3 }, { 1, 2, 3 })
assertEqual({ "a" = 1 }, { "a" = 1 })
post("all right so far")

<< A failing check raises an error that try/catch can see.
string Failure(number which) {
    try {
        if (which == 0) {
            assert(1 > 2, "one is not bigger")
        }
        if (which == 1) {
            assertEqual(Double(3), 7)
        }
        if (which == 2) {
            assertEqual("5", "five")
        }
        if (which == 3) {
            assertEqual({ 1, 2 }, { 1, 3 })
        }
        if (which == 4) {
            assertEqual("line 1\nline 2\nline 3", "line 1\nline two\nline 3")
        }
        if (which == 5) {
            assertEqual(0.1 + 0.2, 0.3)
        }
    } catch (e) {
        return e
    }
    return "no error"
}

for (number i in 0 .. 6) {
    post("-- " .: i)
    post(Failure(i))
}

<< Objects: the same object, or a value def with the same fields.
value def Point {
    number X
    number Y
}
def Box {
    number Size
}
assertEqual(Point { X = 1, Y = 2 }, Point { X = 1, Y = 2 })
Box b = Box { Size = 1 }
assertEqual(b, b)
try {
    assertEqual(Box { Size = 1 }, Box { Size = 1 })
} catch (e) {
    post("two boxes are two objects")
}
