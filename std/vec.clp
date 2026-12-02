<< @clpp.vec: 2D, 3D and 4D vectors as value defs with operators.
<< link @clpp.vec as Vec   then   Vec.Vec2 p = { X = 1.0, Y = 2.0 }

link @clpp.math as Math

export value def Vec2 {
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

    Vec2 operator /(float k) {
        return Vec2 { X = @X / k, Y = @Y / k }
    }

    Vec2 operator -() {
        return Vec2 { X = -@X, Y = -@Y }
    }

    float Dot(Vec2 other) {
        return @X * other.X + @Y * other.Y
    }

    << The z of the 3D cross product: positive when other is to the left.
    float Cross(Vec2 other) {
        return @X * other.Y - @Y * other.X
    }

    float Length() {
        return Math.sqrt(@X * @X + @Y * @Y)
    }

    float Distance(Vec2 other) {
        return (other - @this).Length()
    }

    << Same direction, length 1 (zero stays zero).
    Vec2 Normalize() {
        float size = @Length()
        if (size == 0.0) {
            return @this
        }
        return Vec2 { X = @X / size, Y = @Y / size }
    }

    Vec2 Lerp(Vec2 target, float t) {
        return Vec2 { X = @X + (target.X - @X) * t, Y = @Y + (target.Y - @Y) * t }
    }

    << Angle in radians from the +X axis.
    float Angle() {
        return Math.atan2(@Y, @X)
    }

    Vec2 Rotate(float radians) {
        float c = Math.cos(radians)
        float s = Math.sin(radians)
        return Vec2 { X = @X * c - @Y * s, Y = @X * s + @Y * c }
    }

    string Show() {
        return `(${@X}, ${@Y})`
    }
}

export value def Vec3 {
    float X
    float Y
    float Z

    Vec3 operator +(Vec3 other) {
        return Vec3 { X = @X + other.X, Y = @Y + other.Y, Z = @Z + other.Z }
    }

    Vec3 operator -(Vec3 other) {
        return Vec3 { X = @X - other.X, Y = @Y - other.Y, Z = @Z - other.Z }
    }

    Vec3 operator *(float k) {
        return Vec3 { X = @X * k, Y = @Y * k, Z = @Z * k }
    }

    Vec3 operator /(float k) {
        return Vec3 { X = @X / k, Y = @Y / k, Z = @Z / k }
    }

    Vec3 operator -() {
        return Vec3 { X = -@X, Y = -@Y, Z = -@Z }
    }

    float Dot(Vec3 other) {
        return @X * other.X + @Y * other.Y + @Z * other.Z
    }

    Vec3 Cross(Vec3 other) {
        return Vec3 {
            X = @Y * other.Z - @Z * other.Y,
            Y = @Z * other.X - @X * other.Z,
            Z = @X * other.Y - @Y * other.X
        }
    }

    float Length() {
        return Math.sqrt(@X * @X + @Y * @Y + @Z * @Z)
    }

    float Distance(Vec3 other) {
        return (other - @this).Length()
    }

    Vec3 Normalize() {
        float size = @Length()
        if (size == 0.0) {
            return @this
        }
        return Vec3 { X = @X / size, Y = @Y / size, Z = @Z / size }
    }

    Vec3 Lerp(Vec3 target, float t) {
        return Vec3 { X = @X + (target.X - @X) * t, Y = @Y + (target.Y - @Y) * t, Z = @Z + (target.Z - @Z) * t }
    }

    string Show() {
        return `(${@X}, ${@Y}, ${@Z})`
    }
}

export value def Vec4 {
    float X
    float Y
    float Z
    float W

    Vec4 operator +(Vec4 other) {
        return Vec4 { X = @X + other.X, Y = @Y + other.Y, Z = @Z + other.Z, W = @W + other.W }
    }

    Vec4 operator -(Vec4 other) {
        return Vec4 { X = @X - other.X, Y = @Y - other.Y, Z = @Z - other.Z, W = @W - other.W }
    }

    Vec4 operator *(float k) {
        return Vec4 { X = @X * k, Y = @Y * k, Z = @Z * k, W = @W * k }
    }

    float Dot(Vec4 other) {
        return @X * other.X + @Y * other.Y + @Z * other.Z + @W * other.W
    }

    float Length() {
        return Math.sqrt(@Dot(@this))
    }

    string Show() {
        return `(${@X}, ${@Y}, ${@Z}, ${@W})`
    }
}

<< Shortcuts: Vec.V2(1.0, 2.0) instead of Vec.Vec2 { X = 1.0, Y = 2.0 }.
export Vec2 V2(float x, float y) {
    return Vec2 { X = x, Y = y }
}

export Vec3 V3(float x, float y, float z) {
    return Vec3 { X = x, Y = y, Z = z }
}

export Vec4 V4(float x, float y, float z, float w) {
    return Vec4 { X = x, Y = y, Z = z, W = w }
}
