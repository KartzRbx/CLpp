<< Golden test: typed catch clauses, tried in order; bases match subclasses;
<< an error no clause takes goes on to the next try.

abstract def Sla {
    number Number
}

def GameError:Sla {
    string Message
}

def NotFound:GameError {
    string Key
}
def NoMoney:GameError {
    number Missing
}
def Unrelated {
    string Message
}
def Lost = NotFound



void Fail(number kind) {
    match (kind) {
        0 => report(NotFound { Number = 1, Message = "no such item", Key = "sword" })
        1 => report(NoMoney { Message = "too poor", Missing = 30 })
        2 => report("plain text error")
        3 => report(Unrelated { Message = "other" })
        _ => post("no error")
    }
}

string Handle(number kind) {
    try {
        Fail(kind)
        return "ok"
    } catch (NotFound e) {
        return "not found: " .: e.Key
    } catch (GameError e) {
        return "game error: " .: e.Message
    } catch (e) {
        return "anything: " .: e
    }
}

for (number kind in 0 .. 5) {
    post(Handle(kind))
}

<< No matching clause: the error reaches the outer try, object included.
string Outer() {
    try {
        try {
            Fail(1)
        } catch (NotFound e) {
            return "wrong clause"
        }
        return "not reached"
    } catch (NoMoney e) {
        return "outer got NoMoney, missing " .: e.Missing
    }
}
post(Outer())

<< A runtime error is not an object: only an untyped catch takes it.
string Runtime() {
    try {
        try {
            array<number> small = { 1 }
            post(small[3])
        } catch (GameError e) {
            return "wrong"
        }
    } catch (e) {
        return "runtime: " .: e
    }
    return ""
}
post(Runtime())

<< An alias works as a catch type.
try {
    Fail(0)
} catch (Lost e) {
    post("alias caught " .: e.Key)
}

<< catch without a binding.
try {
    Fail(2)
} catch {
    post("caught without a name")
}

<< `any` takes everything, as it was reported: the object, or the text.
void Anything(number n) {
    try {
        if (n == 0) {
            report("plain text")
        }
        report(NotFound { Key = "raw" })
    } catch (NoMoney e) {
        post("not this one")
    } catch (any e) {
        post(e:is<NotFound>)
    }
}
Anything(0)
Anything(1)
