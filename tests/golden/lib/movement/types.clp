<< MovementTypes.luau, ported, plus small stand-ins for the Roblox pieces the
<< movement code talks to (Humanoid, HumanoidRootPart, Animator, janitor,
<< Runner), so the logic runs and can be checked outside of Roblox.

link @clpp.math as Math

<< Two decimals, so printed positions are stable.
export float Round(float value) {
    return Math.round(value * 100.0) / 100.0
}

export def Vec3 {
    float X
    float Y
    float Z

    float Magnitude() {
        return Math.sqrt(@X * @X + @Y * @Y + @Z * @Z)
    }

    Vec3 Plus(Vec3 other) {
        return Vec3 { X = @X + other.X, Y = @Y + other.Y, Z = @Z + other.Z }
    }

    Vec3 Minus(Vec3 other) {
        return Vec3 { X = @X - other.X, Y = @Y - other.Y, Z = @Z - other.Z }
    }

    Vec3 Times(float k) {
        return Vec3 { X = @X * k, Y = @Y * k, Z = @Z * k }
    }

    float Dot(Vec3 other) {
        return @X * other.X + @Y * other.Y + @Z * other.Z
    }

    << `_Flat`: the horizontal part as a unit vector, or zero when too short.
    Vec3 Flat() {
        Vec3 flat = Vec3 { X = @X, Z = @Z }
        float size = flat.Magnitude()
        if (size > 0.01) {
            return flat.Times(1.0 / size)
        }
        return Vec3 {}
    }

    bool IsZero() {
        return @X == 0.0 and @Y == 0.0 and @Z == 0.0
    }

    string Show() {
        return `(${Round(@X)}, ${Round(@Y)}, ${Round(@Z)})`
    }
}

export enum class HumanoidState {
    Running,
    Jumping,
    Freefall,
    Landed,
    Dead
}

<< `export type JumpPhase = "None" | "FirstJump" | "DoubleJumped"`
export enum class JumpPhase {
    None,
    FirstJump,
    DoubleJumped
}

export def Humanoid {
    Vec3 MoveDirection = {}
    HumanoidState State = HumanoidState::Running
    float Health = 100.0
    float WalkSpeed = 16.0
    bool UseJumpPower = true
    float JumpPower = 50.0
    float JumpHeight = 7.2

    void ChangeState(HumanoidState next) {
        @State = next
    }
}

<< HumanoidRootPart: position, facing and velocity.
export def Root {
    Vec3 Position = {}
    Vec3 Look = { Z = -1.0 }
    Vec3 Velocity = {}

    Vec3 Right() {
        return Vec3 { X = -@Look.Z, Z = @Look.X }
    }

    void LookAt(Vec3 direction) {
        @Look = direction
    }
}

<< AnimationModule handle: records what was played.
export def Animator {
    array<string> Played = {}
    string Locomotion = ""
    number Stops

    bool IsLocomotion(string key) {
        match (key) {
            "Idle", "Walk", "Run", "Fall" => return true
            _ => return false
        }
        return false
    }

    void Play(string key) {
        push(@Played, key)
        if (@IsLocomotion(key)) {
            @Locomotion = key
        }
    }

    string GetPlaying() {
        return @Locomotion
    }

    void StopGroup(string group) {
        if (group == "Locomotion") {
            @Locomotion = ""
        }
    }

    void Stop(string key) {
        @Stops += 1
    }

    string Last() {
        if (len(@Played) == 0) {
            return ""
        }
        return @Played[len(@Played) - 1]
    }
}

<< janitor: named cleanup functions; Remove runs one, Cleanup runs all.
export def Janitor {
    dictionary<string, auto> Tasks = {}

    void Add(string name, auto cleanup) {
        @Tasks[name] = cleanup
    }

    void Remove(string name) {
        if (find(@Tasks, name)) {
            auto cleanup = @Tasks[name]
            remove(@Tasks, name)
            cleanup()
        }
    }

    void Cleanup() {
        array<string> names = {}
        for (string name in @Tasks) {
            push(names, name)
        }
        for (string name in names) {
            @Remove(name)
        }
    }

    number Count() {
        return len(@Tasks)
    }
}

<< Runner.Add("Heartbeat", fn): callbacks run every frame until removed. A
<< callback may remove itself (or others) while the frame runs.
export def CallbackType = func
<<[
export def CallbackType = func
VERIFICA COMO ELE VALIDA A CALLBACK COMO PARAMETRO
]>>
export def Runner {
    dictionary<string, CallbackType> Callbacks = {}
    number NextId

    string Add(auto callback) {
        @NextId += 1
        string id = `cb${@NextId}`
        @Callbacks[id] = callback
        return id
    }

    void Remove(string id) {
        if (find(@Callbacks, id)) {
            remove(@Callbacks, id)
        }
    }

    void Step(float dt) {
        array<string> ids = {}
        for (string id in @Callbacks) {
            push(ids, id)
        }
        for (string id in ids) {
            if (find(@Callbacks, id)) {
                auto callback = @Callbacks[id]
                callback(dt)
            }
        }
    }

    number Count() {
        return len(@Callbacks)
    }
}

<< A wall the dash raycast can hit: an infinite plane.
export def Wall {
    string Name
    Vec3 Point
    Vec3 Normal
}

export def RayHit {
    string Name
    Vec3 Position
    Vec3 Normal
}

<< Workspace:Raycast(origin, direction): the closest wall the segment hits.
export optional<RayHit> Raycast(array<Wall> walls, Vec3 origin, Vec3 direction) {
    optional<RayHit> best = null
    float bestDistance = Math.huge
    for (Wall wall in walls) {
        float facing = direction.Dot(wall.Normal)
        if (facing >= 0.0) {
            continue
        }
        float t = wall.Point.Minus(origin).Dot(wall.Normal) / facing
        if (t < 0.0 or t > 1.0) {
            continue
        }
        Vec3 point = origin.Plus(direction.Times(t))
        float distance = point.Minus(origin).Magnitude()
        if (distance < bestDistance) {
            bestDistance = distance
            best = RayHit { Name = wall.Name, Position = point, Normal = wall.Normal }
        }
    }
    return best
}

<< Per-character state, created by the client and passed to every bind.
export def Context {
    string Name
    Humanoid Humanoid = {}
    Root Root = {}
    Animator Animator = {}
    Janitor Janitor = {}
    Runner Heartbeat = {}
    array<Wall> Walls = {}
    dictionary<string, bool> Attributes = {}
    << Effects and sounds that were played, in order.
    array<string> Effects = {}
    << task.defer callbacks, run at the end of the frame.
    array<auto> Deferred = {}
    << The dash LinearVelocity (plane velocity), or null.
    optional<Vec3> Mover = null
    bool ControlsEnabled = true
    << os.clock()
    float Now

    bool Sprinting
    bool Dashing

    JumpPhase JumpPhase = JumpPhase::None
    float JumpStartedAt
    optional<float> AirborneAt = null
    float LastJumpRequestAt = -1000.0

    float LastDashAt = -1000.0
    number Ghosts
}
