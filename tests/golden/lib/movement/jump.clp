<< MovementJump.luau, ported: a second jump request in the air, inside the
<< window and after the minimum air time, becomes a double jump (once until
<< the character lands).

link @clpp.math as Math
link "./settings.clp" as Settings
link "./types.clp" as Types
link "./locomotion.clp" as Locomotion

float JumpVelocity(Types.Humanoid humanoid) {
    if (humanoid.UseJumpPower) {
        return humanoid.JumpPower
    }
    return Math.sqrt(2.0 * Settings.Gravity * humanoid.JumpHeight)
}

void Reset(Types.Context ctx) {
    ctx.JumpPhase = Types.JumpPhase::None
    ctx.AirborneAt = null
    ctx.Animator.Stop("DoubleJumpAir")
}

void DoubleJump(Types.Context ctx) {
    ctx.JumpPhase = Types.JumpPhase::DoubleJumped

    Types.Vec3 velocity = ctx.Root.Velocity
    float up = JumpVelocity(ctx.Humanoid) * Settings.DoubleJumpVelocityMultiplier
    ctx.Humanoid.ChangeState(Types.HumanoidState::Jumping)

    << After ChangeState: the Humanoid rewrites the velocity in the same frame.
    push(ctx.Deferred, func() -> void {
        ctx.Root.Velocity = Types.Vec3 { X = velocity.X, Y = up, Z = velocity.Z }
    })

    push(ctx.Effects, "effect JumpEffect")
    push(ctx.Effects, "effect Dash")
    push(ctx.Effects, "sound DoubleJump")
    ctx.Animator.Play("DoubleJump")
}

export void OnJumpRequest(Types.Context ctx) {
    if (ctx.Dashing or ctx.Humanoid.Health <= 0.0) {
        return
    }

    float now = ctx.Now
    if (now - ctx.LastJumpRequestAt < Settings.JumpDebounce) {
        return
    }
    ctx.LastJumpRequestAt = now

    if (not Locomotion.IsAirborne(ctx)) {
        if (ctx.JumpPhase == Types.JumpPhase::None) {
            ctx.JumpPhase = Types.JumpPhase::FirstJump
            ctx.JumpStartedAt = now
            ctx.Animator.Play("Jump")
        }
        return
    }

    if (ctx.JumpPhase != Types.JumpPhase::FirstJump) {
        return
    }
    if (now - ctx.JumpStartedAt > Settings.DoubleJumpWindow) {
        return
    }
    optional<float> airborneAt = ctx.AirborneAt
    guard (airborneAt != null) else {
        return
    }
    if (now - airborneAt < Settings.DoubleJumpMinAirTime) {
        return
    }
    DoubleJump(ctx)
}

export void OnStateChanged(Types.Context ctx, Types.HumanoidState next) {
    match (next) {
        Types.HumanoidState::Jumping, Types.HumanoidState::Freefall => {
            if (ctx.AirborneAt == null) {
                ctx.AirborneAt = ctx.Now
            }
        }
        Types.HumanoidState::Landed, Types.HumanoidState::Running => Reset(ctx)
        _ => {}
    }
}
