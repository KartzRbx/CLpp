<< comptime { }: computed once, before the program runs. On the VM the
<< compiler runs the block and writes only the value into the bytecode.

number Fib(number n) {
    if (n < 2) {
        return n
    }
    return Fib(n - 1) + Fib(n - 2)
}

string Repeat(string text, number times) {
    string out = ""
    for (number i in 0 .. times) {
        out = out .: text
    }
    return out
}

enum class Level { Low, High }

const number SIZE = comptime { return 1024 * 512 }
const number FIB = comptime { return Fib(25) }

number Area(number side) {
    number squares = comptime {
        number total = 0
        for (number i in 1 .. 11) {
            total += i * i
        }
        return total
    }
    return side * side + squares
}

post(SIZE)
post(FIB)
post(Area(3))
post(comptime { return Repeat("ab", 3) .: "!" })
post(comptime { return 1.5 * 4.0 })
post(comptime { return Fib(10) > 50 })
post(comptime { return "line\ttab \"quoted\"" })
post(comptime { return Level::High == Level::High })
for (number i in 0 .. 3) {
    post(comptime { return Fib(12) } + i)
}

<< Arrays (also nested) are computed once too, and frozen: every use of
<< the comptime shares the same array.
const array<number> SQUARES = comptime {
    array<number> out = array<number>()
    for (number i in 1 .. 6) {
        push(out, i * i)
    }
    return out
}
post(SQUARES)
post(len(SQUARES) .: " " .: SQUARES[4])
post(isfreeze(SQUARES))
array<array<string>> GRID = comptime {
    return { { "a", "b" }, {}, { Repeat("c", 2) } }
}
post(GRID)
post(isfreeze(GRID[0]))
try {
    push(SQUARES, 36)
} catch (e) {
    post("frozen: " .: e)
}
array<float> copy = comptime { return { 0.5, 1.5 } }
post(copy)
