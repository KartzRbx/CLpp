<< Iterators: for (T x in obj) over a def calls its array<T> Items() once,
<< when the loop starts, and loops over what it returns.

def Inventory {
    array<string> Names

    array<string> Items() {
        return @Names
    }

    number CountLong() {
        number n = 0
        for (string name in @this) {
            if (len(name) > 5) {
                n += 1
            }
        }
        return n
    }
}

Inventory inv = Inventory { Names = { "sword", "shield", "bow", "lantern" } }
for (string item in inv) {
    post("item " .: item)
}
post(inv.CountLong())

<< A generic container.
def Bag<T> {
    array<T> Values

    void Add(T value) {
        push(@Values, value)
    }

    array<T> Items() {
        return @Values
    }
}

Bag<number> bag = Bag<number> { Values = {} }
bag.Add(4)
bag.Add(5)
bag.Add(6)
number total = 0
for (number v in bag) {
    total += v
}
post(total)

<< Items can compute the values.
def Countdown {
    number From

    array<number> Items() {
        array<number> out = {}
        number n = @From
        while (n > 0) {
            push(out, n)
            n -= 1
        }
        return out
    }
}

for (auto n in Countdown { From = 3 }) {
    post("count " .: n)
}

<< Called once per loop: break, continue and nested loops behave as usual.
number calls = 0
def Tracked {
    array<number> Items() {
        calls += 1
        return { 1, 2, 3, 4 }
    }
}
Tracked t = Tracked { }
for (number a in t) {
    if (a == 2) {
        continue
    }
    if (a == 4) {
        break
    }
    for (number b in t) {
        if (b > 2) {
            break
        }
        post(a .: "-" .: b)
    }
}
post("Items called " .: calls .: " times")

<< Inherited Items, and a function returning an iterable def.
def Team:Inventory {
    string Leader
}
Team team = Team { Names = { "Ada", "Linus" }, Leader = "Ada" }
for (string member in team) {
    post("member " .: member)
}

Countdown Make(number n) {
    return Countdown { From = n }
}
number sum = 0
for (number k in Make(4)) {
    sum += k
}
post(sum)

<< With defer: each iteration is a block.
for (string item in Inventory { Names = { "x", "y" } }) {
    defer post("done " .: item)
    post("use " .: item)
}
