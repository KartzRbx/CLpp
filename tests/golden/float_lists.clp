<< A whole number that goes into a collection of floats, an optional<float> or a
<< float loop variable becomes a float: `x / 2` never truncates.
enum class Shape {
    Circle(float radius),
    Point
}

def Track {
    array<float> Times = { 1, 2 }
    dictionary<string, float> Best = { ["a"] = 3 }
    optional<float> Limit = 5
    optional<float> Open
}

def Loop {
    array<number> Values = { 1, 2 }

    array<number> Items() {
        return @Values
    }
}

float First(array<float> values) {
    return values[0] / 2
}

array<float> Give(number n) {
    return { n, 5 }
}

optional<float> Maybe(bool yes) {
    if (yes) {
        return 7
    }
    return null
}

void Show(optional<float> x) {
    if (x != null) {
        post(x / 2)
    } else {
        post("nothing")
    }
}

number five = 5

<< Literals
array<float> fs = { 1, 3, five, 2.5, -7 }
post(fs)
post(fs[1] / 2)
post(array<float>(1, five))
post(array<float>({ 9 })[0] / 2)
array<array<float>> grid = { { 1, 2 }, { five } }
post(grid[1][0] / 2)
array<float> picked = five > 3 ? { 3 } : { 4 }
post(picked[0] / 2)
array<float> chosen = { five > 3 ? 3 : 4 }
post(chosen[0] / 2)
dictionary<string, array<float>> lists = { a = { 1, 2 } }
post(lists["a"][0] / 2)

<< Changes
push(fs, 3)
push(fs, five, 11)
insert(fs, 0, 9)
fs[1] = 15
post(fs)
fs[0] += 2
fs[0]++
post(fs[0] / 8)
push(grid, array<float>(7))
grid[0] = { five }
grid[0][0] = 3
post(grid)
number stored = 0
array<number> ns = { 0 }
stored = ns[0] = 7
post(stored / 2)

<< The array stays the same one.
array<float> same = fs
same[0] = 1
push(same, 1)
post(fs[0] / 2)
post(len(fs) == len(same))

<< Dictionaries
dictionary<string, float> d = { ["a"] = 1, b = five }
d["c"] = 3
post(d["a"] / 2)
post(d["b"] / 2)
post(d["c"] / 2)

<< optional<float>
optional<float> o = 4
Show(o)
o = 5
Show(o)
o = null
Show(o)
Show(9)
Show(Maybe(true))
Show(Maybe(false))
array<optional<float>> holes = { 1, null }
holes[1] = 3
Show(holes[0])
Show(holes[1])

<< Loop variables
for (float k in { 1, 2 }) {
    post(k / 2)
    k = 3
    post(k / 2)
}
for (float k in Loop {}) {
    post(k / 4)
}
for (float k in array<float>(5)) {
    post(k / 2)
    k = 3
    post(k / 2)
}
for (number k in { 5 }) {
    k = 7
    post(k / 2)
}

<< Fields, arguments and results
Track track = Track {}
post(track.Times[0] / 2)
post(track.Best["a"] / 2)
Show(track.Limit)
Show(track.Open)
track.Open = 1
Show(track.Open)
push(track.Times, 5)
track.Best["z"] = 7
post(track.Times)
post(track.Best["z"] / 2)
post(First({ 3 }))
post(Give(3)[0] / 2)
auto make = func(number n) -> array<float> { return { n } }
post(make(3)[0] / 2)
match (Shape::Circle(3)) {
    Shape::Circle(r) => post(r / 2)
    _ => post("none")
}

<< Whole numbers stay whole elsewhere, and sized floats are not rounded.
array<number> whole = { 1, 3 }
push(whole, 5)
post(whole)
array<u8> bytes = { 1, 200 }
post(bytes[1] / 3)
array<f32> small = { 1, 0.1 }
post(small)
post(small[0] / 4)
