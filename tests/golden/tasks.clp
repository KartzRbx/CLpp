<< Golden test: @clpp.tasks, cooperative tasks and channels.
link @clpp.tasks

def Walker {
    string Name
    number Steps

    bool Step() {
        @Steps -= 1
        post(@Name .: " walks, " .: @Steps .: " left")
        return @Steps > 0
    }
}

Tasks.Scheduler game = {}
Tasks.Channel<string> mail = {}
Walker ada = Walker { Name = "Ada", Steps = 3 }

game.Spawn("ada", func () -> bool {
    bool going = ada.Step()
    if (not going) {
        mail.Send("ada arrived")
    }
    return going
})

game.Spawn("sleeper", func () -> bool {
    post("sleeper wakes at tick " .: game.Now)
    game.Sleep(2)
    return game.Now < 5
})

game.Spawn("postman", func () -> bool {
    while (mail.HasValue()) {
        post("postman got: " .: mail.Receive())
        return false
    }
    return true
})

number ticks = game.Run(20)
post("ran " .: ticks .: " ticks, " .: game.Count() .: " tasks left")

<< Stop ends a task before it finishes.
Tasks.Scheduler loop = {}
loop.Spawn("forever", func () -> bool {
    post("tick " .: loop.Now)
    return true
})
loop.Tick()
loop.Tick()
post(loop.Has("forever"))
post(loop.Stop("forever"))
post(loop.Tick())

Tasks.Channel<number> numbers = {}
numbers.Send(1)
numbers.Send(2)
numbers.Send(3)
post(numbers.Receive())
post(numbers.Items())
post(numbers.ReceiveAll())
post(numbers.IsEmpty())
try {
    numbers.Receive()
} catch (e) {
    post(e)
}
