<< A module that returns a table of functions sharing state through an object.

def State {
    number Count
}

State state = {}

return {
    Add = func(number amount) -> number {
        state.Count += amount
        return state.Count
    },
    Get = func() -> number {
        return state.Count
    },
    Name = "counter",
    Limit = 10,
    Ratio = 0.5,
    Enabled = true
}
