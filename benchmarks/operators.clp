<< Operators on value defs: Vec2 additions and scaling (method calls per operator).
value def Vec2 {
    float X
    float Y

    Vec2 operator +(Vec2 other) {
        return Vec2 { X = @X + other.X, Y = @Y + other.Y }
    }

    Vec2 operator *(float k) {
        return Vec2 { X = @X * k, Y = @Y * k }
    }
}

Vec2 position = Vec2 { X = 0.0, Y = 0.0 }
Vec2 speed = Vec2 { X = 0.5, Y = 0.25 }
number step = 0
while (step < 100000) {
    position = position + speed * 2.0
    step += 1
}
post(position.X .: " " .: position.Y)
