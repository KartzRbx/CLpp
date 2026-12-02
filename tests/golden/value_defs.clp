<< Golden test: value defs. Fields never change after creation and == compares
<< the fields, so a value behaves the same whether it is shared or copied.

value def Vec2 {
    float X
    float Y

    Vec2 operator +(Vec2 other) {
        return Vec2 { X = @X + other.X, Y = @Y + other.Y }
    }

    Vec2 operator *(float k) {
        return Vec2 { X = @X * k, Y = @Y * k }
    }

    Vec2 WithX(float x) {
        return Vec2 { X = x, Y = @Y }
    }

    string Show() {
        return `(${@X}, ${@Y})`
    }
}

def Ref {
    float X
}

Vec2 a = { X = 1.0, Y = 2.0 }
Vec2 same = { X = 1.0, Y = 2.0 }
post(a == same)
post(a != same)
post(a == Vec2 { X = 1.0, Y = 3.0 })

<< Plain defs still compare identity.
Ref r1 = { X = 1.0 }
Ref r2 = { X = 1.0 }
post(r1 == r2)

<< "Changing" a value makes a new one; the old one stays as it was.
Vec2 moved = a.WithX(5.0)
post(a.Show() .: " " .: moved.Show())

Vec2 position = { X = 0.0, Y = 0.0 }
Vec2 start = position
position += Vec2 { X = 1.0, Y = 1.0 } * 3.0
post(start.Show() .: " -> " .: position.Show())

<< Values work as dictionary keys and in arrays by content.
array<Vec2> path = { Vec2 { X = 0.0, Y = 0.0 }, Vec2 { X = 1.0, Y = 0.0 } }
post(find(path, Vec2 { X = 1.0, Y = 0.0 }))
