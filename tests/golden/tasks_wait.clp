<< Golden test: waiting by real time with @clpp.tasks (Wait, Delay, Loop).
link @clpp.tasks as Tasks
link @clpp.time as Time

Tasks.Scheduler game = {}
float start = Time.clock()

<< Waits 0.1 s between beeps; the blinker waits 0.45 s. Both run "at the
<< same time": a Wait pauses only its own task.
number beeps = 0
game.Spawn("beeper", func() -> bool {
    beeps += 1
    post("beep " .: beeps)
    game.Wait(0.1)
    return beeps < 3
})

number blinks = 0
game.Spawn("blinker", func() -> bool {
    blinks += 1
    post("blink " .: blinks)
    game.Wait(0.45)
    return blinks < 2
})

<< Runs once, after 0.7 s.
game.Delay("late", 0.7, func() -> bool {
    post("late task")
    return false
})

game.Loop(0)
float took = Time.clock() - start
post("waited at least 0.7 s: " .: (took >= 0.7))
post("slept instead of spinning: " .: (game.Now < 20))
post("tasks left: " .: game.Count())
