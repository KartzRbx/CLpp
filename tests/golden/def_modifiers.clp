<< Golden test: abstract defs (only a base and a type) and final defs (never a
<< base), plus Table.fill (like table.create in Luau).

link @clpp.table as Table

abstract def Shape {
    string Name

    float Area() {
        return 0.0
    }

    string Describe() {
        return `${@Name}: ${@Area()}`
    }
}

def Square:Shape {
    float Side = 1.0

    float Area() {
        return @Side * @Side
    }
}

final def Circle:Shape {
    float Radius = 1.0

    float Area() {
        return 3.0 * @Radius * @Radius
    }
}

<< An abstract def is a type: arrays, parameters and variables can use it.
array<Shape> shapes = { Square { Name = "square", Side = 2.0 }, Circle { Name = "circle", Radius = 2.0 } }
float Total(array<Shape> list) {
    float sum = 0.0
    for (Shape s in list) {
        sum += s.Area()
    }
    return sum
}
for (Shape s in shapes) {
    post(s.Describe())
}
post(Total(shapes))
Shape first = shapes[0]
post(first.Name)

<< Table.fill(count, value): like table.create(count, value) in Luau.
array<number> zeros = Table.fill(4, 0)
zeros[2] = 7
post(zeros)
array<string> names = Table.fill(2, "?")
post(names)
