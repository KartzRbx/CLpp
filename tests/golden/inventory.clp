<< Inventory system: stacking, weight limits, sorting, removal, events.

link @clpp.text as Text
link @clpp.table as Table
link @clpp.math as Math

export enum class Rarity {
    Common,
    Rare,
    Epic
}

def Item {
    string Id
    string Name
    number Count = 1
    number MaxStack = 99
    float Weight = 1.0
    Rarity Rarity = Rarity::Common
}

def Inventory {
    array<Item> Slots = {}
    float MaxWeight = 50.0
    array<auto> Listeners = {}

    float TotalWeight() {
        float total = 0.0
        for (Item item in @Slots) {
            total += item.Weight * item.Count
        }
        return total
    }

    void Emit(string message) {
        for (auto listener in @Listeners) {
            listener(message)
        }
    }

    optional<Item> Find(string id) {
        for (Item item in @Slots) {
            if (item.Id == id) {
                return item
            }
        }
        return null
    }

    << Adds what fits; returns how many were left over.
    number Add(Item incoming) {
        number left = incoming.Count
        optional<Item> existing = @Find(incoming.Id)
        if (existing) {
            number space = existing.MaxStack - existing.Count
            number moved = Math.min(space, left)
            existing.Count += moved
            left -= moved
        }
        while (left > 0) {
            float weightLeft = @MaxWeight - @TotalWeight()
            number byWeight = Math.floor(weightLeft / incoming.Weight)
            number amount = Math.min(Math.min(left, incoming.MaxStack), byWeight)
            if (amount <= 0) {
                break
            }
            push(@Slots, Item {
                Id = incoming.Id,
                Name = incoming.Name,
                Count = amount,
                MaxStack = incoming.MaxStack,
                Weight = incoming.Weight,
                Rarity = incoming.Rarity
            })
            left -= amount
        }
        @Emit(`added ${incoming.Count - left} ${incoming.Name}`)
        return left
    }

    bool Remove(string id, number count) {
        number index = len(@Slots) - 1
        number need = count
        while (index >= 0 and need > 0) {
            Item slot = @Slots[index]
            if (slot.Id == id) {
                number taken = Math.min(slot.Count, need)
                slot.Count -= taken
                need -= taken
                if (slot.Count == 0) {
                    remove(@Slots, index)
                }
            }
            index -= 1
        }
        return need == 0
    }

    array<string> Describe() {
        array<string> lines = {}
        for (Item item in @Slots) {
            string tag = ""
            match (item.Rarity) {
                Rarity::Common => tag = ""
                Rarity::Rare => tag = " [rare]"
                Rarity::Epic => tag = " [EPIC]"
            }
            push(lines, `${item.Name} x${item.Count}${tag}`)
        }
        sort(lines)
        return lines
    }
}

Inventory bag = {}
array<string> log = {}
push(bag.Listeners, func (string message) -> void { push(log, message) })

Item potion = { Id = "potion", Name = "Potion", MaxStack = 10, Weight = 0.5 }
Item sword = { Id = "sword", Name = "Sword", MaxStack = 1, Weight = 8.0, Rarity = Rarity::Epic }
Item gem = { Id = "gem", Name = "Gem", Count = 3, Weight = 0.1, Rarity = Rarity::Rare }

potion.Count = 25
post("left: " .: bag.Add(potion))
sword.Count = 3
post("left: " .: bag.Add(sword))
post("left: " .: bag.Add(gem))
post("weight: " .: bag.TotalWeight())
post(Text.join(bag.Describe(), ", "))
post("removed 12 potions: " .: bag.Remove("potion", 12))
post("removed 9 potions: " .: bag.Remove("potion", 9))
post(Text.join(bag.Describe(), ", "))
post(len(bag.Slots))
post(log)

<< Heavy item that does not fit at all.
Item anvil = { Id = "anvil", Name = "Anvil", Weight = 100.0 }
post("anvil left: " .: bag.Add(anvil))
post(bag.Find("anvil") == null)
optional<Item> g = bag.Find("gem")
if (g) {
    post("gems: " .: g.Count)
}
post(Table.sum(array<number>(1, 2, 3)))
