<< QA: a small arena game using every feature of the language plan at once:
<< vectors and value defs, operators, collections, enums with data, match
<< bindings, iterators, defer, typed errors, generics, assert and a package.
link @clpp.vec
link @clpp.collections
link "pkg:geometry/area.clp" as Area

enum class Action {
    Move(float dx, float dy),
    Attack(string target, number damage),
    Wait
}

def OutOfArena {
    string Message
}

def Unit {
    string Name
    number Hp
    Vec.Vec2 At

    void Apply(Action a, Area.Rect bounds) {
        match (a) {
            Action::Move(dx, dy) => {
                Vec.Vec2 next = @At + Vec.V2(dx, dy)
                if (next.X < 0.0 or next.Y < 0.0 or next.X > bounds.W or next.Y > bounds.H) {
                    report(OutOfArena { Message = `${@Name} would leave the arena` })
                }
                @At = next
            }
            Action::Attack(target, damage) => post(`${@Name} hits ${target} for ${damage}`)
            Action::Wait => post(`${@Name} waits`)
        }
    }
}

def Squad {
    Collections.Queue<Unit> Turns

    array<Unit> Items() {
        return @Turns.Items()
    }
}

Area.Rect arena = Area.Rect { W = 10.0, H = 10.0 }
post("arena area " .: arena.Area())

Squad squad = Squad { Turns = {} }
squad.Turns.Push(Unit { Name = "Ada", Hp = 30, At = Vec.V2(1.0, 1.0) })
squad.Turns.Push(Unit { Name = "Bob", Hp = 25, At = Vec.V2(8.0, 8.0) })

array<Action> plan = { Action::Move(2.0, 0.5), Action::Attack("slime", 7), Action::Move(5.0, 5.0), Action::Wait }

number turn = 0
Collections.Set<string> moved = {}
for (Action a in plan) {
    Unit u = squad.Turns.Pop()
    defer squad.Turns.Push(u)
    try {
        u.Apply(a, arena)
        match (a) {
            Action::Move => moved.Add(u.Name)
            _ => post(`${u.Name} stays at ${u.At.Show()}`)
        }
    } catch (OutOfArena e) {
        post("blocked: " .: e.Message)
    }
    turn += 1
}

for (Unit u in squad) {
    post(`${u.Name} at ${u.At.Show()}, ${u.Hp} hp`)
}
post("moved: " .: moved.Count())
assertEqual(turn, 4)
assert(squad.Turns.Count() == 2, "both units are back in the queue")
Vec.Vec2 gap = squad.Turns.Peek().At - Vec.V2(0.0, 0.0)
post(`first unit is ${gap.Length()} from the corner`)
