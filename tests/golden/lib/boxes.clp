!as Boxes

export def Box<T> {
    T Value
    number Count = 1

    T Get() {
        return @Value
    }
}
