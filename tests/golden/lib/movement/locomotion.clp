<< MovementLocomotion.luau, ported: Idle/Walk/Run/Fall and the walk speed,
<< every frame.

link "./settings.clp" as Settings
link "./types.clp" as Types

export bool IsAirborne(Types.Context ctx) {
    match (ctx.Humanoid.State) {
        Types.HumanoidState::Jumping, Types.HumanoidState::Freefall => return true
        _ => return false
    }
    return false
}

float FlatSpeed(Types.Root root) {
    Types.Vec3 flat = Types.Vec3 { X = root.Velocity.X, Z = root.Velocity.Z }
    return flat.Magnitude()
}

export string Resolve(Types.Context ctx) {
    if (IsAirborne(ctx)) {
        return "Fall"
    }
    
    bool moving = ctx.Humanoid.MoveDirection.Magnitude() > Settings.MoveDirectionThreshold
        and FlatSpeed(ctx.Root) > Settings.FlatVelocityThreshold
    if (not moving) {
        return "Idle"
    }
    if (ctx.Sprinting) {
        return "Run"
    }
    return "Walk"
}

export string Step(Types.Context ctx) {
    float speed = Settings.WalkSpeed
    if (ctx.Sprinting) {
        speed = Settings.SprintSpeed
    }
    if (ctx.Humanoid.WalkSpeed != speed) {
        ctx.Humanoid.WalkSpeed = speed
    }

    string key = Resolve(ctx)
    << Dash and the double jump hold their action animation in the air.
    if (ctx.Dashing or (key == "Fall" and ctx.JumpPhase == Types.JumpPhase::DoubleJumped)) {
        return key
    }
    if (ctx.Animator.GetPlaying() != key) {
        ctx.Animator.Play(key)
    }
    return key
}
