<< defer: runs when its block ends (return, break, continue, the end or an
<< error), the last one first.

void Work(string name) {
    post("open " .: name)
    defer post("close " .: name)
    defer {
        post("flush " .: name)
    }
    post("work " .: name)
}
Work("log")

<< The returned value is taken before the defers run.
number Counter() {
    number n = 1
    defer n += 100
    return n
}
post(Counter())

number Pick(number x) {
    defer post("leaving Pick")
    if (x > 0) {
        number x = 99
        return x
    }
    return -1
}
post(Pick(5))
post(Pick(-5))

<< On an error the defers run, then the error goes on.
void Fails() {
    defer post("cleanup after error")
    report("boom")
}
try {
    Fails()
} catch (e) {
    post("caught: " .: e)
}

<< Typed errors keep their object through a defer.
def NotFound {
    string Message
}
void Find() {
    defer post("search closed")
    report(NotFound { Message = "no key" })
}
try {
    Find()
} catch (NotFound e) {
    post("not found: " .: e.Message)
}

<< An error inside a defer replaces how the block was ending.
number Replace() {
    defer report("defer failed")
    return 1
}
try {
    post(Replace())
} catch (e) {
    post("caught: " .: e)
}

<< Loops: each iteration is a block.
for (number i in 0 .. 4) {
    defer post("end " .: i)
    if (i == 1) {
        continue
    }
    if (i == 3) {
        break
    }
    post("body " .: i)
}

<< Nested blocks and nested loops.
void Nested() {
    defer post("outer done")
    for (number i in 0 .. 2) {
        defer post("i done " .: i)
        for (number j in 0 .. 3) {
            defer post("  j done " .: j)
            if (j == 1) {
                break
            }
        }
    }
    {
        defer post("inner block done")
        post("inside the block")
    }
    post("after the block")
}
Nested()

<< A defer inside a defer, a loop inside a defer, and a try around.
void Deep() {
    defer {
        defer post("deep 2")
        for (number k in 0 .. 3) {
            if (k == 2) {
                break
            }
            post("deep loop " .: k)
        }
        post("deep 1")
    }
    try {
        defer post("try body done")
        report("inside try")
    } catch (e) {
        post("caught: " .: e)
    }
}
Deep()

<< Methods and lambdas.
def File {
    string Name
    bool Open

    void Use() {
        @Open = true
        defer @Open = false
        post(@Name .: " open: " .: @Open)
    }
}
File f = File { Name = "save.dat", Open = false }
f.Use()
post(f.Name .: " open: " .: f.Open)

auto run = func (number x) -> number {
    defer post("lambda done")
    return x * 2
}
post(run(21))

<< Inside a match arm.
void Arm(string word) {
    match (word) {
        "a" => {
            defer post("arm a done")
            post("arm a")
        }
        _ => post("other")
    }
}
Arm("a")
Arm("z")
