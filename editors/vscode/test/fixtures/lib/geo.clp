export def Vec2 {
    number X
    number Y

    number Sum() {
        return @X + @Y
    }
}

export def Holder<T> {
    T Item
}
