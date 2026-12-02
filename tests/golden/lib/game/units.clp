link "./entity.clp" as Base

export def Warrior:Base.Entity {
    number Armor = 5

    void Hit(number damage) {
        number taken = damage - @Armor
        if (taken < 0) {
            taken = 0
        }
        @Health -= taken
        push(@Log, `${@Name} blocked ${damage - taken}`)
    }
}

export def Knight:Warrior {
    string Title = "Sir"

    string Describe() {
        return `${@Title} ${@Name} (${@Health} hp, armor ${@Armor})`
    }
}
