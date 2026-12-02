export def Entity {
    string Name
    number Health = 100
    array<string> Log = {}

    void Hit(number damage) {
        @Health -= damage
        push(@Log, `${@Name} took ${damage}`)
    }

    bool Alive() {
        return @Health > 0
    }

    string Describe() {
        return `${@Name} (${@Health} hp)`
    }
}
