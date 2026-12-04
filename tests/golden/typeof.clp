<< typeof(path) as a type: the declared type of a variable or a field.
def Pos {
    float X
    float Y
}

def Hero {
    string Name
    Pos At
    number Lives = 3
}

Hero ada = Hero { Name = "Ada", At = Pos { X = 1.0, Y = 2.0 } }

<< An alias that follows whatever type `ada.At` has.
def Place = typeof(ada.At)

Place home = Pos { X = 0.0, Y = 0.0 }
typeof(ada.Lives) bonus = 2
typeof(ada) copy = ada

void Report() {
    typeof(home) local = Pos { X = 5.0, Y = 6.0 }
    typeof(local.X) total = local.X + local.Y
    post("local total: " .: total)
}

post(ada.Name .: " has " .: (ada.Lives + bonus) .: " lives")
post("home: " .: home.X .: ", " .: home.Y)
post("copy: " .: copy.Name)
Report()
