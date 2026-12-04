<< Golden test: the cases the VM answers on a fast path must behave as the
<< interpreter does (numbers, push, defaults, operators, enum fields).
<< Whole numbers and floats.
post(7 / 2)
post(7 % 3)
post(-7 % 3)
post(2.5 * 2.0)
post(1.0 / 4.0)
post((3 < 4) .: " " .: (4 <= 4) .: " " .: (5 > 6) .: " " .: (2 >= 3))
post(1 == 1.0)
float zeroF = 0.0
float nan = zeroF / zeroF
post((nan < 1.0) .: " " .: (nan > 1.0) .: " " .: (nan <= 1.0) .: " " .: (nan >= 1.0) .: " " .: (nan == nan))
number zero = 0
try {
    post(1 / zero)
} catch (e) {
    post(e)
}
try {
    post(5 % zero)
} catch (e) {
    post(e)
}

<< push and len, also on a frozen array.
array<number> items = {}
push(items, 1)
push(items, 2)
post(len(items))
freeze(items)
try {
    push(items, 3)
} catch (e) {
    post(e)
}
post(len(items))

<< Defaults written as constants, inherited ones, and computed ones.
def Base {
    number Lives = 3
    string Tag = "base"
}
def Child : Base {
    float Speed = 1.5
}
def Computed {
    number Size = 2 * 21
    array<number> Marks = {}
}
Child c = Child {}
post(c.Lives .: " " .: c.Tag .: " " .: c.Speed)
Computed one = Computed {}
Computed two = Computed {}
push(one.Marks, 1)
post(one.Size .: " " .: len(one.Marks) .: " " .: len(two.Marks))
Base b = Base { Lives = 9 }
post(b.Lives .: " " .: b.Tag)

<< Operators on defs, inherited by a child def.
def Money {
    number Cents

    Money operator +(Money other) {
        return Money { Cents = @Cents + other.Cents }
    }

    bool operator <(Money other) {
        return @Cents < other.Cents
    }
}
def Tip : Money {
}
Money total = Money { Cents = 150 } + Tip { Cents = 50 }
post(total.Cents)
post(Tip { Cents = 1 } < Money { Cents = 2 })
post(Money { Cents = 3 } >= Money { Cents = 3 })

<< Enum fields in match.
enum class Hit {
    Damage(number amount),
    Miss
}
number taken = 0
for (Hit h in array<Hit>(Hit::Damage(4), Hit::Miss, Hit::Damage(6))) {
    match (h) {
        Hit::Damage(amount) => taken += amount
        Hit::Miss => post("miss")
    }
}
post(taken)
