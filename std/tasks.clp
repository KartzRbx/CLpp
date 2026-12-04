<< @clpp.tasks: cooperative tasks and channels for game logic, written in CL++.
<< link @clpp.tasks   then   Tasks.Scheduler game = {}
<< A task is a function `func () -> bool` called once per tick: it does a
<< little work and returns true to keep running, false when it is done.
<< Nothing runs at the same time, so tasks never need locks.

<< Values sent by one task and received by another, in the order they were sent.
export def Channel<T> {
    array<T> Values
    number Head

    void Send(T value) {
        push(@Values, value)
    }

    << True when a value is waiting to be received.
    bool HasValue() {
        return @Head < len(@Values)
    }

    << Takes the oldest value; an error when nothing was sent.
    T Receive() {
        if (@Head >= len(@Values)) {
            report("Channel.Receive: nothing to receive (check HasValue() first)")
        }
        T value = @Values[@Head]
        @Head += 1
        if (@Head > 32 and @Head * 2 > len(@Values)) {
            @Values = @Values[@Head .. len(@Values)]
            @Head = 0
        }
        return value
    }

    << Takes every waiting value, oldest first.
    array<T> ReceiveAll() {
        array<T> out = @Values[@Head .. len(@Values)]
        @Values = {}
        @Head = 0
        return out
    }

    number Count() {
        return len(@Values) - @Head
    }

    bool IsEmpty() {
        return @Head >= len(@Values)
    }

    << The waiting values, without taking them.
    array<T> Items() {
        return @Values[@Head .. len(@Values)]
    }
}

<< Runs tasks one tick at a time, in the order they were spawned.
export def Scheduler {
    array<string> Names
    array<func> Steps
    array<number> WakeAt
    array<bool> Done
    << Ticks run so far.
    number Now
    << The name of the task running now; "" between ticks.
    string Current
    number CurrentIndex = -1

    << Adds a task; it first runs on the next tick.
    void Spawn(string name, func step) {
        push(@Names, name)
        push(@Steps, step)
        push(@WakeAt, @Now + 1)
        push(@Done, false)
    }

    << Called by a running task: it skips the next `ticks` ticks.
    void Sleep(number ticks) {
        if (@CurrentIndex < 0) {
            report("Scheduler.Sleep: only a running task can sleep")
        }
        @WakeAt[@CurrentIndex] = @Now + ticks + 1
    }

    << Ends the task with this name; true when it was running.
    bool Stop(string name) {
        number i = 0
        while (i < len(@Names)) {
            if (@Names[i] == name and not @Done[i]) {
                @Done[i] = true
                return true
            }
            i += 1
        }
        return false
    }

    << True while the task with this name has not finished.
    bool Has(string name) {
        number i = 0
        while (i < len(@Names)) {
            if (@Names[i] == name and not @Done[i]) {
                return true
            }
            i += 1
        }
        return false
    }

    << Tasks that have not finished yet.
    number Count() {
        number alive = 0
        for (bool done in @Done) {
            if (not done) {
                alive += 1
            }
        }
        return alive
    }

    << One tick: every awake task runs once. Tasks spawned during the tick
    << start on the next one. True while some task is still running.
    bool Tick() {
        @Now += 1
        number total = len(@Steps)
        number i = 0
        while (i < total) {
            if (not @Done[i] and @WakeAt[i] <= @Now) {
                @Current = @Names[i]
                @CurrentIndex = i
                func step = @Steps[i]
                bool keep = step()
                if (not keep) {
                    @Done[i] = true
                }
            }
            i += 1
        }
        @Current = ""
        @CurrentIndex = -1
        @Forget()
        return @Count() > 0
    }

    << Ticks until every task is done, at most `limit` ticks; returns how many ran.
    number Run(number limit) {
        number ran = 0
        while (ran < limit and @Count() > 0) {
            @Tick()
            ran += 1
        }
        return ran
    }

    << Drops finished tasks now and then, so long games stay fast.
    private void Forget() {
        if (len(@Done) < 64 or @Count() * 2 > len(@Done)) {
            return
        }
        array<string> names = {}
        array<func> steps = {}
        array<number> wake = {}
        array<bool> done = {}
        number i = 0
        while (i < len(@Done)) {
            if (not @Done[i]) {
                push(names, @Names[i])
                push(steps, @Steps[i])
                push(wake, @WakeAt[i])
                push(done, false)
            }
            i += 1
        }
        @Names = names
        @Steps = steps
        @WakeAt = wake
        @Done = done
    }
}
