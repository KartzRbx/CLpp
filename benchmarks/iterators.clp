<< Iterators, defer and enums with data: for-in over a def's Items(), match with bindings.
enum class Event {
    Gain(number amount),
    Loss(number amount),
    Idle
}

def Log {
    array<Event> Events

    array<Event> Items() {
        return @Events
    }
}

Log log = Log { Events = {} }
number i = 0
while (i < 30000) {
    if (i % 3 == 0) {
        push(log.Events, Event::Gain(i % 7))
    } else if (i % 3 == 1) {
        push(log.Events, Event::Loss(i % 5))
    } else {
        push(log.Events, Event::Idle)
    }
    i += 1
}

number Total(Log source) {
    number total = 0
    number seen = 0
    defer seen += 1
    for (Event e in source) {
        match (e) {
            Event::Gain(amount) => total += amount
            Event::Loss(amount) => total -= amount
            Event::Idle => total += 0
        }
    }
    return total
}

number sum = 0
number round = 0
while (round < 5) {
    sum += Total(log)
    round += 1
}
post(sum)
