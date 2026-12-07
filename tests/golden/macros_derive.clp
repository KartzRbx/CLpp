<< Macros phase 2: macros from another file and !derive.
link "./lib/derives.clp" as Derives

number health = 140
Derives.clampTo!(health, 0, 100)
post(health)
post(Derives.tagged!("ready"))

<< A macro of this file with a def parameter.
macro FieldCount(def T) {
    number FieldCount() {
        number count = 0
        fields!(T, f) {
            count += 1
        }
        return count
    }
}

!derive(Derives.Describe, Derives.Equals, FieldCount)
def Hero {
    string Name
    number Health = 100

    void Hit(number damage) {
        @Health -= damage
    }
}

Hero ada = Hero { Name = "Ada" }
Hero copy = Hero { Name = "Ada" }
post(ada.Describe())
post(ada.Equals(copy))
ada.Hit(30)
post(ada.Describe())
post(ada.Equals(copy))
post(ada.FieldCount())

<< Works on value defs too.
!derive(Derives.Describe)
value def Point {
    float X
    float Y
}
post(Point { X = 1.5, Y = 2.0 }.Describe())
