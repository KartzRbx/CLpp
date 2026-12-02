<< Golden test: semantic edges: NaN sorts last, optional fields narrow
<< through paths (box.Item, @Inner.Item), whole-number division.

link @clpp.math as Math
link @clpp.table as Table

array<float> withNan = { 3.0, Math.nan, 1.0, -2.0 }
sort(withNan)
post(withNan)
post(Table.sorted(array<float>(Math.nan, 2.0, 1.0)))

def Box {
    optional<number> Item = null
}
Box box = { Item = 5 }
if (box.Item != null) {
    post(box.Item + 1)
}
if (box.Item) {
    post(box.Item * 2)
}
post(box.Item ? box.Item + 10 : 0)

def Holder {
    optional<Box> Inner = null

    number Read() {
        if (not @Inner) {
            return -1
        }
        if (@Inner.Item) {
            return @Inner.Item
        }
        return 0
    }
}
Holder h = { Inner = Box { Item = 7 } }
post(h.Read())

number n = 7
float whole = (float n) / 2
float good = n / 2.0
void Inside() {
    float alsoBad = 7 / 2.0
    post(alsoBad)
}
post(whole .: " " .: good)
