<< Golden test: !private and !public inside a def. A private member is used
<< only by methods of its def and of defs that inherit from it.

def Account {
    string Owner
    !private
    number Balance = 0
    array<string> History = {}
    !public

    void Deposit(number amount) {
        guard (amount > 0) else {
            return
        }
        @Balance += amount
        @Log(`+${amount}`)
    }

    bool Withdraw(number amount) {
        if (amount > @Balance) {
            return false
        }
        @Balance -= amount
        @Log(`-${amount}`)
        return true
    }

    number Total() {
        return @Balance
    }

    !private void Log(string entry) {
        push(@History, entry)
    }

    string Statement() {
        return `${@Owner}: ${@Balance} (${len(@History)} moves)`
    }
}

def Savings:Account {
    float Rate = 0.1

    << A child can use what its base keeps private.
    void AddInterest() {
        @Deposit(Math.floor(@Balance * @Rate))
    }
}

Account ada = { Owner = "Ada" }
ada.Deposit(100)
post(ada.Withdraw(30))
post(ada.Withdraw(500))
post(ada.Total())
post(ada.Statement())

Savings box = { Owner = "Bob" }
box.Deposit(200)
box.AddInterest()
post(box.Statement())

link @clpp.math as Math
