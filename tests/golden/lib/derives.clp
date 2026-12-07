<< Macros other files use: `export macro`, called as Derives.name!(...) or
<< named in !derive(Derives.name).

<< Not exported: only the macros of this file may call it.
macro label(expr text) => "[" .: text .: "]"

export macro tagged(expr text) => label!(text) .: "!"

export macro clampTo(name target, expr low, expr high) {
    if (target < low) {
        target = low
    }
    if (target > high) {
        target = high
    }
}

<< `def T` macros are used with !derive: they write members of the def.
export macro Describe(def T) {
    string Describe() {
        string out = nameof!(T) .: " {"
        fields!(T, field) {
            out = out .: " " .: nameof!(field) .: " = " .: @field
        }
        return out .: " }"
    }
}

export macro Equals(def T) {
    bool Equals(T other) {
        fields!(T, field) {
            if (@field != other.field) {
                return false
            }
        }
        return true
    }
}
