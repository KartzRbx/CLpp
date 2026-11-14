<< Fixture for editors/vscode/test/extension.test.js: every def feature the
<< editor resolves (hover, go to definition, completion).
link "./lib/geo.clp" as Geo

def Box<T> {
    T Value
    array<T> History

    void Set(T value) {
        push(@History, @Value)
        @Value = value
    }

    Box<T> Self() {
        return @this
    }
}

def Pair<K, V> {
    K Key
    V Value

    V Get() {
        return @Value
    }
}

def Inventory {
    array<string> Items
    number Gold = 5
}

def Player:Pair<number, string> {
    string Name
    number Health = 100
    Geo.Vec2 Pos
    Inventory Bag = { Gold = 10 }
    optional<Inventory> Spare

    Player Twice() {
        post(@Key .: @Bag.Gold)
        return @this
    }
}

def Hero:Player {
    number Level = 1
}

Box<number> count = {}
count.Set(7)
post(count.Value)
Player p = { Name = "Ada", Key = 1, Pos = { X = 1, Y = 2 } }
post(p.Bag.Gold .: p.Pos.Sum() .: p.Twice().Name .: p.Key .: p.Get())
array<Player> party = { p }
post(party[0].Health)
Hero hero = Hero { Name = "Zed", Level = 3 }
post(hero.Level .: hero.Key)
optional<Player> maybe = { Name = "Cy" }
if (maybe != null) {
    post(maybe.Name)
}
for (Player member in party) {
    post(member.Bag.Items)
}
auto boxed = count.Self()
post(boxed.Value)
