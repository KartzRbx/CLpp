link @clpp.text as Text
link @clpp.math as Math

<< templates with expressions inside
number hp = 30
bool shielded = true
post(`hp ${hp > 50 ? "high" : "low"} shield=${shielded} next=${hp + 5} ${"nested"}`)
post(`escaped \${hp} and a backtick \` here`)

<< string escapes
post("tab\there \"quoted\" back\\slash")
post(len("a\nb"))

<< do-while and guard
number tries = 0
do {
    tries += 1
} while (tries < 3)
post(tries)

number Safe(number x) {
    guard (x >= 0) else {
        return -1
    }
    return x * 2
}
post(Safe(4) .: " " .: Safe(-4))

<< arrays of arrays
array<array<number>> grid = { { 1, 2 }, { 3, 4 } }
grid[1][0] = 30
post(grid)
post(len(grid[0]))
number sum = 0
for (array<number> row in grid) {
    for (number cell in row) {
        sum += cell
    }
}
post(sum)

<< dictionary iteration keeps insertion order
dictionary<string, number> order = {}
order["z"] = 1
order["a"] = 2
order["m"] = 3
array<string> keys = {}
for (string k in order) {
    push(keys, k)
}
post(Text.join(keys, ""))
remove(order, "a")
order["a"] = 9
post(order)

<< ranges and slices
post(Text.join(Text.split("a,b,,c", ","), "|"))
array<number> nums = { 5, 1, 4 }
sort(nums)
post(nums)
post(nums[0 .. 2])
for (number i in 3 .. 0) {
    post("never " .: i)
}

<< numbers
post(7 / 2)
post(7.0 / 2)
post(-7 / 2)
post(-7 % 3)
post(7 % -3)
post(Math.pow(2, 10))
post(Math.floor(-2.5) .: " " .: Math.round(2.5) .: " " .: Math.round(-2.5))
post(0.1 + 0.2)
post(1e3)
post(0xFF + 0b101)
post(1_000_000)
float nan = 0.0 / 0.0
post(nan == nan)

<< compound assignment on fields and indexes
def Stats {
    number Kills
    array<number> Scores = {}
}
Stats s = {}
s.Kills += 2
s.Kills *= 3
push(s.Scores, 1)
s.Scores[0] += 10
post(s.Kills .: " " .: s.Scores[0])

<< equality of objects and values
Stats t = {}
post(s == s)
post(s == t)
post(array<number>(1) == array<number>(1))
post("a" .: 1 .: true .: null)
f32 ratio = 0.1
post(ratio)
f16 half = 0.3
post(half)
post(0.1 + 0.2)
post(2.5)
post(1.0 / 3.0)

f32 third = 1.0 / 3.0
post(third)
post(`r=${ratio}`)
