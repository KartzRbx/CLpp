!as Player

export def Player {
    string Name
    number ID

    string GetPlayerName(){
        return @Name
    }

}


return {
    Teste = func() -> void {
        post("Hoi")
    }
}
