<< Golden test: type aliases of defs (local and linked) and the table a
<< linked module returns.

link "./lib/heroes.clp" as Heroes

def Champion = Heroes.Hero
def Soldier = Champion
def Score = number



Champion teste = {
    Level = 10
}

post(teste.Title())

<< Target-typed creation through an alias.
Champion ada = { Name = "Ada", Level = 7 }
post(ada.Title())

<< Explicit construction through an alias of an alias.
Soldier bob = Soldier { Name = "Bob" }
post(bob.Title())

<< The linked module's own alias.
Champion cy = { Name = "Cy" }
post(cy.Title())
<<[
    error: dictionary has no member 'Title'
  --> C:\Users\gtofr\OneDrive\Documentos\Works\CL++\tests\golden\aliases.clp:26
   |
26 | post(cy.Title())
   | ^^^^^^^^^^^^^^^^

PS C:\Users\gtofr\OneDrive\Documentos\Works\CL++>


    O erro primeiro tinha que vir do tipo inexistente!
]>>

<< A parameter typed with an alias accepts the def.
string Describe(Champion hero) {
    return hero.Name .: " is level " .: hero.Level
}
post(Describe(bob))

Score points = 41
points += 1
post(points)

<< Members of the returned table: functions and values.
post(Heroes.Greet("Ada"))
post(Heroes.Greet("Bob"))
post(Heroes.Count())
post(Heroes.Version)
auto greet = Heroes.Greet
post(greet("Cy"))
