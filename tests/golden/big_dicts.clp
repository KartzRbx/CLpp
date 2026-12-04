<< Large dictionaries use a hash index: lookups, changes, removals and
<< insertion order must behave exactly like small ones.

<< string keys, past the size where the index starts
dictionary<string, number> counts = {}
number i = 0
while (i < 400) {
    string key = "k" .: (i % 40)
    if (find(counts, key)) {
        counts[key] += 1
    } else {
        counts[key] = 1
    }
    i += 1
}
post(len(counts) .: " " .: counts["k7"] .: " " .: find(counts, "k40"))

<< removing keeps the order of the rest, and lookups still work
remove(counts, "k0")
remove(counts, "k20")
array<string> first = {}
for (string key in counts) {
    if (len(first) < 4) {
        push(first, key)
    }
}
post(first)
post(len(counts) .: " " .: find(counts, "k20") .: " " .: counts["k39"])
counts["k20"] = 99
post(counts["k20"] .: " " .: len(counts))

<< float keys, whole and fractional
dictionary<float, string> halves = {}
number n = 0
while (n < 30) {
    float key = n * 0.5
    halves[key] = "h" .: n
    n += 1
}
post(halves[1.5] .: " " .: halves[2.0] .: " " .: find(halves, 2.25) .: " " .: len(halves))
halves[2.0] = "two"
post(halves[2.0] .: " " .: len(halves))
