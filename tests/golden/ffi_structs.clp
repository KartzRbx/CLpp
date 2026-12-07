<< Native code with C structs, arrays and callbacks.

<< An extern def is laid out as a C struct.
extern def Div {
    i32 Quot
    i32 Rem
}

extern def Slot {
    i32 Value
}

extern def Pair {
    f64 A
    f64 B
}

<< A small struct comes back as an object.
extern "c" Div div(i32 top, i32 bottom)

<< Arrays and structs go by pointer: what C writes comes back.
extern "c" u64 memcpy(Pair into, Pair from, u64 size)
extern "c" u64 memset(array<u8> bytes, i32 value, u64 size)

<< A func<...> parameter is a C callback: its parameters, then its result.
extern "c" void qsort(array<i32> items, u64 count, u64 size, func<Slot, Slot, i32> compare)

Div d = div(17, 5)
post(d.Quot)
post(d.Rem)

Pair into = Pair { A = 0.0, B = 0.0 }
memcpy(into, Pair { A = 1.5, B = -2.25 }, 16)
post(into.A)
post(into.B)

array<u8> bytes = { 1, 2, 3, 4 }
memset(bytes, 9, 2)
post(bytes)

array<i32> numbers = { 5, 3, 9, 1, 7 }
qsort(numbers, 5, 4, func(Slot a, Slot b) -> i32 { return a.Value - b.Value })
post(numbers)

<< Callbacks see the program's variables while C runs them.
number calls = 0
qsort(numbers, 5, 4, func(Slot a, Slot b) -> i32 {
    calls += 1
    return b.Value - a.Value
})
post(numbers)
post(calls > 0)

<< An error in a callback ends the native call with that error.
try {
    qsort(numbers, 5, 4, func(Slot a, Slot b) -> i32 {
        report("stop sorting")
        return 0
    })
} catch (e) {
    post("caught: " .: e)
}
post(numbers)
