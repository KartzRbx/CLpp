<< A whole number given to a float parameter, or returned as a float, becomes a
<< float: `x / 2` never truncates.
float Half(float x) {
    return x / 2
}

float Give() {
    return 5
}

float Guarded(number n) {
    defer { post("done") }
    return n
}

void Change(float x) {
    x = 3
    post(x / 2)
}

f32 Small(f32 x) {
    return x / 4
}

def Shape {
    float Size = 9

    float Scaled(float by) {
        return @Size * by / 2
    }
}

number five = 5
post(Half(5))
post(Half(five))
post(five / 2)
post(Give() / 2)
post(Guarded(7) / 2)
Change(8)
post(Small(2))
Shape shape = Shape {}
post(shape.Scaled(1))

auto third = func(float x) -> float { return x / 3 }
post(third(1) * 3)
auto whole = func(number x) -> number { return x / 3 }
post(whole(7))

<< The inner function has its own return type.
float Outer(float x) {
    auto inner = func(number n) -> number { return n / 2 }
    return inner(5) + x
}
post(Outer(1))
