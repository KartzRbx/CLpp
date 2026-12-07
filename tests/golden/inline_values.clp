<< Small value defs (up to 3 numeric fields) live in VM registers without
<< allocating. They must behave exactly like objects.

value def Point {
    number X
    number Y

    Point operator +(Point other) {
        return Point { X = @X + other.X, Y = @Y + other.Y }
    }

    Point operator -() {
        return Point { X = -@X, Y = -@Y }
    }

    number Sum() {
        return @X + @Y
    }
}

value def Color {
    float R = 1.0
    float G = 0.5
    float B
}

<< A string field: stays an object.
value def Named {
    string Name
    number Size
}

Point a = { X = 1, Y = 2 }
Point b = { X = 1, Y = 2 }
Point c = a + Point { X = 10, Y = 20 }
post(a == b)
post(a != c)
post(c.X)
post(c.Sum())
post((-c).Y)
post(a)

Color white = {}
post(white.R)
post(white.G)
post(white.B)
Color red = { G = 0.0, B = 0.0 }
post(red == Color { R = 1.0, G = 0.0, B = 0.0 })
Color negativeZero = { R = 1.0, G = -0.0, B = 0.0 }
post(red == negativeZero)

array<Point> path = { a, c, Point { X = 5, Y = 5 } }
number total = 0
for (Point p in path) {
    total += p.Sum()
}
post(total)
post(len(path))
post(find(path, b))

dictionary<string, Point> named = { start = a }
post(named["start"].Y)

Named n = { Name = "box", Size = 3 }
post(n.Name .: " " .: n.Size)

auto copy = a
post(copy == a)
