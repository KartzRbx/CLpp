<< value:is<T> and value:isnt<T>: type tests while the program runs.
def Shape {
    string Name
}
def Circle : Shape {
    number R
}
def Square : Shape {
    number Side
}
enum class Color { Red, Green }

Shape Make(number n) {
    if (n == 1) {
        return Circle { Name = "c", R = 2 }
    }
    return Square { Name = "s", Side = 3 }
}

Shape s = Make(1)
post(s:is<Circle>)
post(s:isnt<Circle>)
post(Make(2):is<Circle | Square>)
if (s:is<Circle>) {
    post("radius " .: s.R)
}
optional<string> maybe = null
post(maybe:is<string>)
post(maybe:is<optional<string>>)
array<number> nums = { 1, 2, 300 }
post(nums:is<array<number>>)
post(nums:is<array<u8>>)
number big = 300
post(big:is<u8>)
post(big:is<i16>)

Color c = Color::Red
post(c:is<Color>)
post(Make(1):isnt<Square>)

<< A ternary's ':' has spaces, so it is not a type test.
number x = 1
post(x > 0 ? x : -x)

<< After guard, the type stays narrowed.
void Describe(Shape shape) {
    guard (shape:is<Square>) else {
        post(shape.Name .: " is not a square")
        return
    }
    post("side " .: shape.Side)
}
Describe(Make(1))
Describe(Make(2))
post(s:isnt<Square> and Make(2):isnt<Circle>)
