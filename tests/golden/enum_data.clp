<< Enums with data: variants carry fields; match takes them apart.
link "./lib/outcome.clp" as Results

enum class Shape {
    Circle(float r),
    Rect(float w, float h),
    Point
}

float Area(Shape s) {
    match (s) {
        Shape::Circle(r) => return 3.0 * r * r
        Shape::Rect(w, h) => return w * h
        Shape::Point => return 0.0
    }
    return -1.0
}

array<Shape> shapes = { Shape::Circle(2.0), Shape::Rect(3.0, 4.0), Shape::Point }
for (Shape s in shapes) {
    post(`${s} has area ${Area(s)}`)
}

<< `_` skips a field; a variant alone matches it whatever its fields.
void Describe(Shape s) {
    match (s) {
        Shape::Rect(_, h) => post("a rect " .: h .: " tall")
        Shape::Circle => post("some circle")
        _ => post("something else")
    }
}
Describe(Shape::Rect(1.0, 9.0))
Describe(Shape::Circle(5.0))
Describe(Shape::Point)

<< Equality compares the variant and its fields.
post(Shape::Circle(2.0) == Shape::Circle(2.0))
post(Shape::Circle(2.0) == Shape::Circle(3.0))
post(Shape::Circle(2.0) != Shape::Rect(2.0, 2.0))
post(Shape::Point == Shape::Point)

<< Fields can be any type, including other enums and objects.
def Item {
    string Name
}

enum class Event {
    Picked(Item item, number count),
    Moved(Shape area),
    Quit
}

array<Event> log = { Event::Picked(Item { Name = "gem" }, 3), Event::Moved(Shape::Rect(2.0, 5.0)), Event::Quit }
for (Event e in log) {
    match (e) {
        Event::Picked(item, count) => post("picked " .: count .: " " .: item.Name)
        Event::Moved(area) => post("moved inside " .: Area(area))
        Event::Quit => post("quit")
    }
}

<< A linked enum, created by a linked function.
for (number b in { 2, 0 }) {
    Results.Outcome result = Results.Divide(10, b)
    match (result) {
        Results.Outcome::Ok(value) => post("ok " .: value)
        Results.Outcome::Failed(reason, code) => post("failed: " .: reason .: " (" .: code .: ")")
        Results.Outcome::Pending => post("pending")
    }
}

<< Bound names belong to their case: the same name in two cases.
Shape last = Shape::Rect(1.5, 2.0)
match (last) {
    Shape::Circle(x) => post("circle " .: x)
    Shape::Rect(x, y) => post("rect " .: x .: " by " .: y)
    _ => post("point")
}

<< In a dictionary, and as a value passed around.
dictionary<string, Shape> named = { "sun" = Shape::Circle(10.0), "door" = Shape::Rect(1.0, 2.0) }
post(Area(named["sun"]) + Area(named["door"]))
