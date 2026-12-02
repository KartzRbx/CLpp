<< @clpp.vec: the std library written in CL++ (std/vec.clp).
link @clpp.vec
link @clpp.vec as V

Vec.Vec2 position = Vec.V2(3.0, 4.0)
Vec.Vec2 speed = Vec.Vec2 { X = 1.0, Y = -0.5 }

<< Operators come from the value def.
post((position + speed).Show())
post((position - speed).Show())
post((speed * 2.0).Show())
post((position / 2.0).Show())
post((-position).Show())

<< Value equality: same fields, same vector.
post(position == Vec.V2(3.0, 4.0))
post(position != speed)

<< Methods.
post(position.Length())
post(position.Dot(speed))
post(position.Cross(speed))
post(position.Normalize().Show())
post(Vec.V2(0.0, 0.0).Normalize().Show())
post(position.Distance(Vec.V2(0.0, 0.0)))
post(position.Lerp(Vec.V2(5.0, 8.0), 0.5).Show())

<< Moving: += builds a new vector (the old one never changes).
Vec.Vec2 p = Vec.V2(0.0, 0.0)
for (number i in 0 .. 3) {
    p += speed
}
post(p.Show())

<< The same module under another alias.
V.Vec3 x = V.V3(1.0, 0.0, 0.0)
V.Vec3 y = V.V3(0.0, 1.0, 0.0)
post(x.Cross(y).Show())
post(x.Dot(y))
post((x + y).Length() > 1.41)
post((x * 3.0 - y).Show())

Vec.Vec4 color = Vec.V4(1.0, 0.5, 0.25, 1.0)
post((color * 2.0).Show())
post(color.Dot(Vec.V4(1.0, 0.0, 0.0, 0.0)))

<< A vector in a collection and as a field.
array<Vec.Vec2> path = { Vec.V2(0.0, 0.0), Vec.V2(3.0, 4.0), Vec.V2(6.0, 8.0) }
float total = 0.0
for (number i in 1 .. len(path)) {
    total += path[i].Distance(path[i - 1])
}
post(total)

def Ship {
    string Name
    Vec.Vec2 At
}

Ship s = Ship { Name = "Kestrel", At = Vec.V2(1.0, 1.0) }
s.At = s.At + Vec.V2(2.0, 0.0)
post(`${s.Name} at ${s.At.Show()}`)
