<< Golden test: structural interfaces (any def with the members satisfies them),
<< interfaces built from others with &, and type aliases.

def Named = {
    string Name
    string Describe()
}

def Movable = Named & {
    number Speed
    void Move(number steps)
}


def Id = number

def Player {
    string Name
    number Speed = 2
    number X

    string Describe() {
        return `player ${@Name}`
    }

    void Move(number steps) {
        @X += steps * @Speed
    }
}

def Rock {
    string Name
    string Describe() {
        return "a rock"
    }
}

string Show(Named thing) {
    return thing.Name .: ": " .: thing.Describe()
}

void Push(Movable m, number steps) {
    m.Move(steps)
}

Player ada = { Name = "Ada" }
Rock rock = { Name = "Stone" }
post(Show(ada))
post(Show(rock))
Push(ada, 3)
post(ada.X)
array<Named> things = { ada, rock }
for (Named t in things) {
    post(t.Describe())
}
Id count = 5
post(count + 1)
Named n = ada
post(n.Name)
