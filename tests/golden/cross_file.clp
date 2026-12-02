link "./lib/game/units.clp" as Units
link "./lib/game/entity.clp" as Base
link @clpp.text as Text

array<Base.Entity> party = {}
push(party, Base.Entity { Name = "Rat" })
push(party, Units.Warrior { Name = "Bob" })
push(party, Units.Knight { Name = "Ada", Armor = 8 })

for (Base.Entity e in party) {
    e.Hit(10)
    e.Hit(3)
}
for (Base.Entity e in party) {
    post(e.Describe() .: " alive=" .: e.Alive())
    post(e.Log)
}

<< string processing
string csv = "name,score\nada,12\nbob,7\n  cy , 30 \n"
dictionary<string, number> scores = {}
array<string> lines = Text.split(csv, "\n")
for (number i in 1 .. len(lines)) {
    string row = Text.trim(lines[i])
    if (row == "") {
        continue
    }
    array<string> cells = Text.split(row, ",")
    scores[Text.trim(cells[0])] = Text.toNumber(Text.trim(cells[1]))
}
post(scores)
string best = ""
number top = -1
for (string name in scores) {
    if (scores[name] > top) {
        top = scores[name]
        best = name
    }
}
post(`best: ${Text.upper(best)} with ${top}`)
post(Text.reverse("éàü abc"))
post(len("héllo"))
post("héllo"[1])
post(Text.padLeft(Text.format("{}/{}", 3, 10), 8, "."))
post(Text.count("banana", "an"))
post(Text.indexOf("banana", "nan"))
post("a" < "b")
post("abc"[0 .. 2])

<< optionals everywhere
optional<Base.Entity> FindByName(array<Base.Entity> list, string name) {
    for (Base.Entity e in list) {
        if (e.Name == name) {
            return e
        }
    }
    return null
}
optional<Base.Entity> who = FindByName(party, "Bob")
post(who ? who.Name : "none")
optional<Base.Entity> ghost = FindByName(party, "Ghost")
post(ghost == null)
string label = ghost ? ghost.Name : "nobody"
post(label)
