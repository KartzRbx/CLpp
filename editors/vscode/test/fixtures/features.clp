<< Fixture for editors/vscode/test/extension.test.js: auto types, field
<< initializers, inherited doc comments and color literals.

def Base {
    string Name
    number Health = 100

    <<{
        !name GetValue
        !desc Aki cria uma breve descrição
        !params Aki insere os parametros
        !return Insere o return da função
        !example Aki insere exemplo
    }>>
    number GetValue() {
        return @Health
    }
}

def Derived:Base {
    number GetValue() {
        return 2
    }
}

def Player {
    string Name
    number Health
    string Tint = "#FF8800"
}

Player p = Player { Name = "Ada", Health = 50 }
auto x = Player { Name = "Bob", Health = 10, Tint = "rgb(0, 128, 255)" }
post(x.Name)
auto d = Derived { Name = "Zed" }
post(d.GetValue())
array<string> palette = { "#0f0", "rgba(255, 0, 0, 0.5)", "hsl(120, 100%, 50%)", "#11223380" }
post(palette)
auto partial = Player {
    Name = "Eve"

}
post(partial)
