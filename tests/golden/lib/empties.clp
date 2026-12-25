<< Linked by empty_literals.clp: the types here are of another file.

export def Shelf {
    dictionary<string, bool> Names
    optional<dictionary<string, bool>> Maybe

    void Clear() {
        @Names = {}
        @Maybe = {}
    }
}

export bool Has(dictionary<string, bool> names, string name) {
    return find(names, name)
}

export dictionary<string, bool> Nothing() {
    return {}
}
