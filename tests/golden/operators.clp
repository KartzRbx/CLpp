<< Golden test: operators defined by defs. `operator +` is a method; the
<< derived ones (!=, >, <=, >=) come from == and <.

def Vec2 {
    float X
    float Y

    Vec2 operator +(Vec2 other) {
        return Vec2 { X = @X + other.X, Y = @Y + other.Y }
    }

    Vec2 operator -(Vec2 other) {
        return Vec2 { X = @X - other.X, Y = @Y - other.Y }
    }

    Vec2 operator *(float k) {
        return Vec2 { X = @X * k, Y = @Y * k }
    }

    Vec2 operator -() {
        return Vec2 { X = -@X, Y = -@Y }
    }

    bool operator ==(Vec2 other) {
        return @X == other.X and @Y == other.Y
    }

    string Show() {
        return `(${@X}, ${@Y})`
    }
}

def Money {
    number Cents

    bool operator <(Money other) {
        return @Cents < other.Cents
    }

    Money operator +(Money other) {
        return Money { Cents = @Cents + other.Cents }
    }

    Money operator %(number parts) {
        return Money { Cents = @Cents % parts }
    }
}

Vec2 a = { X = 1.0, Y = 2.0 }
Vec2 b = { X = 3.0, Y = 5.0 }
post((a + b).Show())
post((b - a).Show())
post((a * 3.0).Show())
post((-a).Show())
post((a + b * 2.0).Show())
post(a == Vec2 { X = 1.0, Y = 2.0 })
post(a != b)
post(a == null)

Vec2 position = { X = 0.0, Y = 0.0 }
Vec2 step = { X = 0.5, Y = 1.0 }
for (number i in 0 .. 4) {
    position += step
}
post(position.Show())

Money cheap = { Cents = 150 }
Money pricey = { Cents = 990 }
post(cheap < pricey)
post(cheap > pricey)
post(cheap <= pricey)
post(pricey >= cheap)
post((cheap + pricey).Cents)
post((pricey % 7).Cents)

<< An inherited operator works on the child.
def Coin:Money {
    string Name = "coin"
}
Coin c1 = { Cents = 5 }
Coin c2 = { Cents = 10 }
post(c1 < c2)
