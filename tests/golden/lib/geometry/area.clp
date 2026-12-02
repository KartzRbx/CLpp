<< A package used by packages.clp through `link "pkg:geometry/area.clp"`.

export def Rect {
    float W
    float H

    float Area() {
        return @W * @H
    }
}

export float Circle(float r) {
    return 3.0 * r * r
}
