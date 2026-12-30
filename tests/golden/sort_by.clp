<< sort(items, before): any list, by any rule. Values that tie keep their order.
def Player {
    string Name
    number Points
}

def Boss:Player {
    number Level
}

void Show(array<Player> players) {
    string line = ""
    for (Player p in players) {
        line = line .: p.Name .: "=" .: p.Points .: " "
    }
    post(line)
}

bool ByName(Player a, Player b) {
    return a.Name < b.Name
}

array<Player> board = {
    Player { Name = "Caio", Points = 10 },
    Player { Name = "Ana", Points = 30 },
    Player { Name = "Eva", Points = 10 },
    Player { Name = "Bia", Points = 30 },
    Player { Name = "Davi", Points = 20 }
}

<< Most points first.
sort(board, func(Player a, Player b) -> bool { return a.Points > b.Points })
Show(board)

<< A named function, and a list seen through another variable.
array<Player> same = board
sort(same, ByName)
Show(board)

<< Two rules: points, then name.
sort(board, func(Player a, Player b) -> bool {
    if (a.Points != b.Points) {
        return a.Points > b.Points
    }
    return a.Name > b.Name
})
Show(board)

<< `>=` answers true both ways: still an order, never an error.
array<number> many = {}
for (number i in 0 .. 40) {
    push(many, i * 7 % 10)
}
sort(many, func(number a, number b) -> bool { return a >= b })
post(many)

<< The rule can use what is around it.
dictionary<string, number> price = { sword = 50, apple = 2, shield = 30 }
array<string> items = { "sword", "apple", "shield" }
bool cheapest = true
sort(items, func(string a, string b) -> bool {
    return cheapest ? price[a] < price[b] : price[a] > price[b]
})
post(items)

array<float> times = { 2.5, 0.5, 1.5 }
sort(times, func(float a, float b) -> bool { return a > b })
post(times)

<< A rule for the base def orders the defs that inherit from it.
array<Boss> bosses = {
    Boss { Name = "Zed", Points = 1, Level = 3 },
    Boss { Name = "Ike", Points = 2, Level = 9 }
}
sort(bosses, ByName)
post(bosses[0].Name)

array<number> none = {}
sort(none, func(number a, number b) -> bool { return a < b })
post(len(none))

<< An error in the rule leaves the list as it was.
array<number> kept = { 3, 1, 2 }
try {
    sort(kept, func(number a, number b) -> bool {
        if (a == 2 or b == 2) {
            report("no rule for 2")
        }
        return a < b
    })
} catch (any e) {
    post(e)
}
post(kept)
