<< Golden test: freeze(), unfreeze() and isfreeze() on arrays, dictionaries
<< and objects. A write to a frozen value is an error; reads still work.

def Config {
    number Speed = 16
    string Mode = "walk"
}

array<number> levels = freeze(array<number>(1, 2, 3))
post(isfreeze(levels))
post(levels[1] .: " " .: len(levels))

dictionary<string, number> limits = { Max = 10 }
post(isfreeze(limits))
freeze(limits)
post(isfreeze(limits))
post(limits["Max"])

Config config = freeze(Config {})
post(config.Speed .: " " .: config.Mode)

<< Every kind of write is refused.
string Try(auto change) {
    try {
        change()
        return "changed"
    } catch (e) {
        return e
    }
}

post(Try(func() -> void { levels[0] = 9 }))
post(Try(func() -> void { push(levels, 4) }))
post(Try(func() -> void { pop(levels) }))
post(Try(func() -> void { insert(levels, 0, 7) }))
post(Try(func() -> void { remove(levels, 0) }))
post(Try(func() -> void { sort(levels) }))
post(Try(func() -> void { limits["Max"] = 99 }))
post(Try(func() -> void { remove(limits, "Max") }))
post(Try(func() -> void { config.Speed = 40 }))
post(levels)

<< unfreeze makes it writable again.
unfreeze(levels)
push(levels, 4)
post(levels)
post(isfreeze(levels))
config = unfreeze(config)
config.Speed = 40
post(config.Speed)

<< freeze is shallow, like Luau's table.freeze: what is inside stays writable.
dictionary<string, array<number>> nested = freeze({ Scores = array<number>(1) })
push(nested["Scores"], 2)
post(nested["Scores"])

<< A copy is a new, unfrozen value.
array<number> copy = {}
for (number n in levels) {
    push(copy, n)
}
post(isfreeze(copy))

<< Methods cannot change a frozen object either.
def Counter {
    number Count
    void Add() {
        @Count += 1
    }
}
Counter counter = freeze(Counter {})
post(Try(func() -> void { counter.Add() }))
