!as Main
!style

link "./Player.clp" as Player

Player.Player newUser = Player.Player {
    Name =  "Teste"
}

Player.Teste()

const string name = newUser.GetPlayerName()

if (type(name) == "string") {
    post("Name: " .: name)
} else {
    post("Name is not a string")

}

post(newUser)
post(newUser.Name)


