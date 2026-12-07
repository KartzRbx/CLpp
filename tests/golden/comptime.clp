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
