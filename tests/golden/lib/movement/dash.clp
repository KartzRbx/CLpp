<< MovementDash.luau, ported: dash in the input direction (or forward), stop
<< before walls, pick the animation from the direction, spawn ghosts while
<< it runs and clean up through the janitor.

link @clpp.math as Math
link "./settings.clp" as Settings
link "./types.clp" as Types
link "./locomotion.clp" as Locomotion

<< State shared by the Heartbeat callback and the janitor cleanup. Each lambda
<< keeps its own copy of what it captured, so values both of them change live
<< in an object (objects are shared, like Luau tables).
def DashRun {
    Types.Vec3 Direction
    float Elapsed
    float GhostClock
    string Uid = ""
}

Types.Vec3 Direction(Types.Context ctx) {
    Types.Vec3 move = ctx.Humanoid.MoveDirection.Flat()
    if (not move.IsZero()) {
        return move
    }
    return ctx.Root.Look.Flat()
}

string AnimationKey(Types.Context ctx, Types.Vec3 direction) {
    if (Locomotion.IsAirborne(ctx)) {
        return "DashAir"
    }
    Types.Vec3 look = ctx.Root.Look.Flat()
    Types.Vec3 right = ctx.Root.Right().Flat()
    float forward = direction.Dot(look)
    float side = direction.Dot(right)

    if (Math.abs(forward) >= Math.abs(side)) {
        if (forward >= 0.0) {
            return "FrontDash"
        }
        return "BackwardDash"
    }
    if (side >= 0.0) {
        return "RightDash"
    }
    return "LeftDash"
}

<< Distance to the wall ahead (at two heights of the body); Math.huge = free.
export float WallDistance(Types.Context ctx, Types.Vec3 direction) {
    float closest = Math.huge
    for (float height in array<float>(0.0, 1.5)) {
        Types.Vec3 origin = ctx.Root.Position.Plus(Types.Vec3 { Y = height })
        optional<Types.RayHit> hit = Types.Raycast(ctx.Walls, origin, direction.Times(Settings.DashWallLookahead))
        if (hit != null and Math.abs(hit.Normal.Y) < Settings.DashWallNormalThreshold) {
            closest = Math.min(closest, hit.Position.Minus(origin).Magnitude())
        }
    }
    return closest
}

void SpawnGhost(Types.Context ctx) {
    ctx.Ghosts += 1
}

<< janitor:Remove("DashStep") runs the cleanup: Runner callback and mover.
void Finish(Types.Context ctx) {
    ctx.Dashing = false
    remove(ctx.Attributes, Settings.DashingAttribute)
    ctx.Janitor.Remove("DashStep")
}

export bool CanDash(Types.Context ctx) {
    if (ctx.Dashing or ctx.Humanoid.Health <= 0.0) {
        return false
    }
    return ctx.Now - ctx.LastDashAt >= Settings.DashCooldown
}

export bool Start(Types.Context ctx) {
    if (not CanDash(ctx)) {
        return false
    }

    Types.Vec3 direction = Direction(ctx)
    string key = AnimationKey(ctx, direction)
    bool isAir = key == "DashAir"

    float speed = Settings.DashDistance / Settings.DashDuration
    if (isAir) {
        speed *= Settings.DashAirSpeedMultiplier
        ctx.Root.Velocity = ctx.Root.Velocity.Plus(Types.Vec3 { Y = Settings.DashAirUpwardVelocity })
    }

    if (WallDistance(ctx, direction) <= Settings.DashWallStopDistance) {
        return false
    }

    ctx.Dashing = true
    ctx.LastDashAt = ctx.Now
    ctx.Attributes[Settings.DashingAttribute] = true
    ctx.Root.LookAt(direction)

    ctx.Animator.StopGroup("Locomotion")
    ctx.Animator.Play(key)
    push(ctx.Effects, "effect Dash")
    push(ctx.Effects, "sound Dash")

    << LinearVelocity in Plane mode: only the horizontal velocity is forced.
    ctx.Mover = Types.Vec3 { X = direction.X * speed, Z = direction.Z * speed }

    DashRun run = { Direction = direction }
    run.Uid = ctx.Heartbeat.Add(func(float dt) -> void {
        run.Elapsed += dt
        run.GhostClock += dt

        if (run.GhostClock >= Settings.DashGhostInterval) {
            run.GhostClock = 0.0
            SpawnGhost(ctx)
        }

        if (run.Elapsed >= Settings.DashDuration or WallDistance(ctx, run.Direction) <= Settings.DashWallStopDistance) {
            Finish(ctx)
        }
    })

    << Character died or was replaced mid-dash: the janitor undoes everything.
    ctx.Janitor.Add("DashStep", func() -> void {
        if (run.Uid != "") {
            ctx.Heartbeat.Remove(run.Uid)
        }
        run.Uid = ""
        ctx.Mover = null
    })
    return true
}
