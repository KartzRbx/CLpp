<< Attributes: !deprecated, !mustuse and !test change what the checker and
<< `clpp-boot test` say, never what the program does.

!deprecated("use Start")
void Begin() {
    post("begin")
}

void Start() {
    post("start")
}

!mustuse
number Roll(number sides) {
    return sides / 2 + 1
}

def Game {
    number Score

    !mustuse
    number Bonus() {
        return @Score * 2
    }

    !deprecated
    void Clear() {
        @Score = 0
    }
}

!test
void RollIsInRange() {
    assert(Roll(6) >= 1, "a roll is at least 1")
}

Start()
number first = Roll(6)
Game game = { Score = first }
post(game.Bonus() + Roll(10))
game.Clear()
post(game.Score)
RollIsInRange()
post("done")
