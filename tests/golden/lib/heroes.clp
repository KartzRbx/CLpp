<< A module that exports a def and also returns a table (Lua style).

enum class Log {
    Ok(number arg),
    Error(string message),
    Peding,
}


Log Division(number a, number b) {
    if (b == 0) {
        return Log::Error("division by zero")
    }
    return Log::Ok(a / b)
}

match (Division(10, 0)) {
    Log::Ok(result) => post("result: " .: result),
    Log::Error(message) => post("error: " .: message),
    Log::Peding => post("pending")
}



<<{
!name Hero
!desc Hero Classe: essa classe serve para criar um herói
!params Name: string / Level: number
!return Title = func() -> string {}
}>>
export def Hero {
    string Name
    number Level = 1


    string Title() {
        return `${@Name} (lv ${@Level})`
    }
}

<< Another name for the def, used from the linking file as Heroes.Unit.
<<{
    !name Unit
}>>
export def Unit = Hero

Unit teste = {
    Name = "Fulano gala seca",
    Level = 1000
}






number created = 0

return {
    Greet = func(string name) -> string {
        created += 1
        return "hi " .: name
    },
    Count = func() -> number {
        return created
    },
    Version = 3
}
