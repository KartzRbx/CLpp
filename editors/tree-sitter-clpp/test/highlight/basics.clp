number lives = 3
<< <- type.builtin
<<     ^ variable
def Hero {
<< <- keyword
<<   ^ type.definition
    string Name
<<         ^ property
    void Heal(number amount) {
<<       ^ function.method
<<                   ^ variable.parameter
        @Name = "healed"
<<       ^ property
    }
}
Hero ada = Hero { Name = "Ada" }
<< <- type
ada.Heal(2)
<<   ^ function.method.call
post(`hp ${lives}`)
<< <- function.builtin
<<    ^ string
