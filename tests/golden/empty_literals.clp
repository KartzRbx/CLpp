<< `{}` is an empty dictionary wherever a dictionary is expected, and an
<< empty array elsewhere. find() tells them apart: false or -1.
link "./lib/empties.clp" as Lib
link @clpp.text as Text

def Names = dictionary<string, bool>

def Hero {
    string Name = "nobody"
}

def Team {
    Hero Lead
}

def Box<T> {
    T Value
}

enum class Shape {
    Named(dictionary<string, bool> tags, array<string> list),
    Empty
}

def Store {
    dictionary<string, bool> Names
    optional<dictionary<string, bool>> Maybe
    array<string> List
    func<dictionary<string, bool>, bool> Check
    func<dictionary<string, bool>> Make

    void Reset() {
        @Names = {}
        @Maybe = {}
        @List = {}
    }

    bool Has(dictionary<string, bool> names) {
        return find(names, "x")
    }
}

bool Take(dictionary<string, bool> names) {
    return find(names, "x")
}

number TakeList(array<string> names) {
    return find(names, "x")
}

dictionary<string, bool> Give() {
    return {}
}

array<string> GiveList() {
    return {}
}

optional<dictionary<string, bool>> GiveMaybe(bool some) {
    if (some) {
        return {}
    }
    return null
}

post("assignments")
dictionary<string, bool> d = { x = true }
d = {}
post(find(d, "x"))
d["y"] = true
post(d)
auto inferred = Give()
inferred = {}
post(find(inferred, "x"))
Names named = {}
named = {}
post(find(named, "x"))
optional<dictionary<string, bool>> maybe = {}
if (maybe != null) {
    post(find(maybe, "x"))
}

post("indexes")
dictionary<string, dictionary<string, number>> deep = {}
deep["a"] = {}
deep["a"]["b"] = 2
post(deep)
array<dictionary<string, bool>> many = { {}, { x = true } }
many[1] = {}
push(many, {})
push(many, {}, {})
insert(many, 0, {})
for (dictionary<string, bool> one in many) {
    post(find(one, "x"))
}

post("fields")
Store store = Store {
    Names = {}, Maybe = {}, List = {},
    Check = func (dictionary<string, bool> names) -> bool { return find(names, "x") },
    Make = func () -> dictionary<string, bool> { return {} }
}
post(find(store.Names, "x"))
store.Names["x"] = true
store.Reset()
post(find(store.Names, "x"))
post(find(store.List, "x"))
optional<dictionary<string, bool>> kept = store.Maybe
if (kept != null) {
    post(find(kept, "x"))
}
store.Names = {}
post(find(store.Names, "x"))
Box<dictionary<string, bool>> box = Box<dictionary<string, bool>> { Value = {} }
post(find(box.Value, "x"))
box.Value = {}
post(find(box.Value, "x"))
Lib.Shelf shelf = Lib.Shelf { Names = {}, Maybe = {} }
shelf.Names = {}
post(find(shelf.Names, "x"))
shelf.Clear()
post(find(shelf.Names, "x"))

post("arguments and returns")
post(Take({}))
post(store.Has({}))
post(store.Check({}))
post(find(store.Make(), "x"))
post(Lib.Has({}, "x"))
post(find(Lib.Nothing(), "x"))
post(find(Give(), "x"))
optional<dictionary<string, bool>> given = GiveMaybe(true)
if (given != null) {
    post(find(given, "x"))
}
auto make = func (dictionary<string, bool> names) -> dictionary<string, bool> {
    names = {}
    if (Take(names)) {
        return names
    }
    return {}
}
post(find(make({}), "x"))
post(`${Take({})} ${TakeList({})}`)

post("nested and chosen")
bool yes = len(args()) == 0
d = yes ? {} : { x = true }
post(find(d, "x"))
post(Take(not yes ? d : {}))
dictionary<string, dictionary<string, bool>> nested = { a = {}, b = { x = true } }
post(find(nested["a"], "x"))
dictionary<string, array<dictionary<string, bool>>> lists = { a = { {} }, b = {} }
post(find(lists["a"][0], "x"))
post(find(lists["b"], {}))
d = dictionary<string, bool>({})
post(find(d, "x"))
match (Shape::Named({}, {})) {
    Shape::Named(tags, list) => {
        post(find(tags, "x"))
        post(find(list, "x"))
    }
    Shape::Empty => post("empty")
}
assertEqual(Give(), {})
{
    defer d["z"] = true
    d = {}
    post(find(d, "x"))
}

post("arrays stay arrays")
array<string> names = {}
names = {}
post(find(names, "x"))
post(TakeList({}))
post(find(GiveList(), "x"))
array<array<string>> rows = {}
push(rows, {})
push(rows[0], "x")
post(rows)
rows[0] = {}
post(rows)
array<dictionary<string, bool>> none = array<dictionary<string, bool>>({})
post(len(none))
auto free = {}
post(find(free, "x"))
post(Text.join({}, ","))

post("defs")
Hero hero = {}
post(hero.Name)
Team team = { Lead = {} }
post(team.Lead.Name)
