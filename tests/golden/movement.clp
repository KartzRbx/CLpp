<< Golden test: the Anime Castel movement domain (Luau) ported to CL++ and run
<< frame by frame at 60 FPS: locomotion, sprint hold/toggle, jump and double
<< jump, dash (direction, walls, air, cooldown, ghosts), suppression and
<< character rebinding. Every behaviour is checked, not just printed.

link "./lib/movement/settings.clp" as Settings
link "./lib/movement/types.clp" as Types
link "./lib/movement/locomotion.clp" as Locomotion
link "./lib/movement/jump.clp" as Jump
link "./lib/movement/dash.clp" as Dash
link "./lib/movement/client.clp" as Movement

const float DT = 1.0 / 60.0

number passed = 0
number failed = 0

void Check(string label, bool ok) {
    if (ok) {
        passed += 1
        post("  ok    " .: label)
    } else {
        failed += 1
        post("  FAIL  " .: label)
    }
}

void Section(string title) {
    post("")
    post("== " .: title)
}

void SetState(Types.Context ctx, Types.HumanoidState next) {
    ctx.Humanoid.ChangeState(next)
    Jump.OnStateChanged(ctx, next)
}

<< What the Roblox Humanoid and physics do in one frame.
void Physics(Types.Context ctx, float dt) {
    Types.Humanoid humanoid = ctx.Humanoid
    Types.Root root = ctx.Root

    float vx = 0.0
    float vz = 0.0
    optional<Types.Vec3> mover = ctx.Mover
    if (mover != null) {
        vx = mover.X
        vz = mover.Z
    } else if (ctx.ControlsEnabled and humanoid.Health > 0.0) {
        Types.Vec3 move = humanoid.MoveDirection.Flat()
        vx = move.X * humanoid.WalkSpeed
        vz = move.Z * humanoid.WalkSpeed
    }

    bool airborne = Locomotion.IsAirborne(ctx)
    float vy = root.Velocity.Y
    if (airborne) {
        vy -= Settings.Gravity * dt
    }
    root.Velocity = Types.Vec3 { X = vx, Y = vy, Z = vz }
    root.Position = root.Position.Plus(root.Velocity.Times(dt))

    if (airborne) {
        if (humanoid.State == Types.HumanoidState::Jumping and vy < 0.0) {
            SetState(ctx, Types.HumanoidState::Freefall)
        }
        if (root.Position.Y <= 0.0 and vy <= 0.0) {
            root.Position.Y = 0.0
            root.Velocity.Y = 0.0
            SetState(ctx, Types.HumanoidState::Landed)
            SetState(ctx, Types.HumanoidState::Running)
        }
    }
}

<< One frame: Heartbeat callbacks, physics, deferred tasks, locomotion.
string Frame(Types.Context ctx) {
    ctx.Heartbeat.Step(DT)
    Physics(ctx, DT)
    array<auto> deferred = ctx.Deferred
    ctx.Deferred = {}
    for (auto task in deferred) {
        task()
    }
    ctx.Now += DT
    return Locomotion.Step(ctx)
}

string Run(Types.Context ctx, number frames) {
    string key = ""
    for (number i in 0 .. frames) {
        key = Frame(ctx)
    }
    return key
}

<< UserInputService jump: the client hears the request first, then the
<< Humanoid jumps when it stands on the ground.
void PressJump(Movement.Client client, Types.Context ctx) {
    client.OnJumpInput()
    if (not Locomotion.IsAirborne(ctx) and ctx.ControlsEnabled and ctx.Humanoid.Health > 0.0) {
        ctx.Root.Velocity.Y = ctx.Humanoid.JumpPower
        SetState(ctx, Types.HumanoidState::Jumping)
    }
}

Types.Vec3 Dir(float x, float z) {
    return Types.Vec3 { X = x, Z = z }
}

Movement.Client client = {}
Types.Context ctx = client.BindCharacter("Ada")

Section("locomotion")
Check("starts idle", Run(ctx, 2) == "Idle")
ctx.Humanoid.MoveDirection = Dir(0.0, -1.0)
Check("walks with input", Run(ctx, 10) == "Walk")
Check("walk speed is 16", ctx.Humanoid.WalkSpeed == 16.0)
Check("moved forward (-Z)", ctx.Root.Position.Z < -2.0)
client.OnSprintInput(true)
Check("sprint hold runs", Run(ctx, 5) == "Run")
Check("sprint speed is 40", ctx.Humanoid.WalkSpeed == 40.0)
client.OnSprintInput(false)
Check("release walks again", Run(ctx, 5) == "Walk")
ctx.Humanoid.MoveDirection = Dir(0.0, 0.0)
Check("no input is idle", Run(ctx, 3) == "Idle")
Check("animations played", Text.join(ctx.Animator.Played, " ") == "Idle Walk Run Walk Idle")

Section("sprint toggle")
client.SprintToggle = true
client.OnSprintInput(true)
client.OnSprintInput(false)
Check("press toggles on, release keeps it", ctx.Sprinting)
client.OnSprintInput(true)
Check("second press toggles off", not ctx.Sprinting)
client.SprintToggle = false

Section("jump and double jump")
ctx.Now += 1.0
PressJump(client, ctx)
Check("first jump", ctx.JumpPhase == Types.JumpPhase::FirstJump and ctx.Animator.Last() == "Jump")
Check("airborne after jumping", Locomotion.IsAirborne(ctx))
Run(ctx, 2)
PressJump(client, ctx)
Check("too soon: debounce keeps first jump", ctx.JumpPhase == Types.JumpPhase::FirstJump)
Run(ctx, 6)
PressJump(client, ctx)
Check("double jump in the window", ctx.JumpPhase == Types.JumpPhase::DoubleJumped)
Check("double jump animation", ctx.Animator.Last() == "DoubleJump")
Frame(ctx)
Check("deferred velocity is JumpPower x2", ctx.Root.Velocity.Y > 90.0)
Check("locomotion holds the action in the air", Locomotion.Step(ctx) == "Fall" and ctx.Animator.Last() == "DoubleJump")
PressJump(client, ctx)
Check("no triple jump", len(ctx.Effects) == 3 and ctx.JumpPhase == Types.JumpPhase::DoubleJumped)
Run(ctx, 120)
Check("landed resets the phase", ctx.JumpPhase == Types.JumpPhase::None and ctx.AirborneAt == null)
Check("back on the ground", ctx.Root.Position.Y == 0.0 and not Locomotion.IsAirborne(ctx))

Section("double jump window")
ctx.Humanoid.JumpPower = 400.0
ctx.Now += 1.0
PressJump(client, ctx)
Run(ctx, 100)
PressJump(client, ctx)
Check("late second jump is refused", ctx.JumpPhase == Types.JumpPhase::FirstJump)
Run(ctx, 400)
ctx.Humanoid.JumpPower = 50.0
Check("landed again", not Locomotion.IsAirborne(ctx))

Section("dash forward")
ctx.Now += 1.0
float startZ = ctx.Root.Position.Z
Check("can dash", Dash.CanDash(ctx))
Check("dash starts", client.OnDashInput())
Check("front dash animation", ctx.Animator.Last() == "FrontDash")
Check("dashing attribute set", find(ctx.Attributes, Settings.DashingAttribute))
Check("client sees the dash", client.IsDashing())
Check("cooldown blocks a second dash", not client.OnDashInput())
client.OnJumpInput()
Check("jump is ignored while dashing", ctx.JumpPhase == Types.JumpPhase::None and ctx.Animator.Last() == "FrontDash")
Run(ctx, 40)
float travelled = startZ - ctx.Root.Position.Z
post("  dash travelled " .: Types.Round(travelled) .: " studs, " .: ctx.Ghosts .: " ghosts")
Check("dash ended", not ctx.Dashing and not client.IsDashing())
Check("travelled about DashDistance", travelled > 46.0 and travelled < 50.0)
Check("ghosts were spawned", ctx.Ghosts >= 7)
Check("attribute cleared", not find(ctx.Attributes, Settings.DashingAttribute))
Check("Heartbeat callback removed", ctx.Heartbeat.Count() == 0)
Check("janitor emptied", ctx.Janitor.Count() == 0)
Check("mover removed", ctx.Mover == null)

Section("dash directions")
array<string> keys = {}
array<Types.Vec3> inputs = array<Types.Vec3>(Dir(1.0, 0.0), Dir(-1.0, 0.0), Dir(0.0, 1.0), Dir(0.0, -1.0))
for (Types.Vec3 input in inputs) {
    ctx.Now += 1.0
    ctx.Root.Look = Dir(0.0, -1.0)
    ctx.Humanoid.MoveDirection = input
    Dash.Start(ctx)
    push(keys, ctx.Animator.Last())
    Run(ctx, 40)
}
ctx.Humanoid.MoveDirection = Dir(0.0, 0.0)
post("  " .: Text.join(keys, ", "))
Check("right, left, back, front", Text.join(keys, ",") == "RightDash,LeftDash,BackwardDash,FrontDash")
Check("dash turns the character", ctx.Root.Look.Z < -0.99)

Section("walls")
Types.Context wallCtx = client.BindCharacter("Bob")
push(wallCtx.Walls, Types.Wall { Name = "Gate", Point = Dir(0.0, -1.0), Normal = Dir(0.0, 1.0) })
Check("wall right in front: no dash", not client.OnDashInput())
wallCtx.Walls = {}
push(wallCtx.Walls, Types.Wall { Name = "Gate", Point = Dir(0.0, -10.0), Normal = Dir(0.0, 1.0) })
Check("free distance is reported", Dash.WallDistance(wallCtx, Dir(0.0, -1.0)) == Math.huge)
Check("dash toward a far wall starts", client.OnDashInput())
Run(wallCtx, 40)
post("  stopped at z = " .: Types.Round(wallCtx.Root.Position.Z))
Check("stopped before the wall", wallCtx.Root.Position.Z > -10.0 and wallCtx.Root.Position.Z < -7.0)
Check("dash finished early", not wallCtx.Dashing)
wallCtx.Walls = {}
push(wallCtx.Walls, Types.Wall { Name = "Ramp", Point = Dir(0.0, -12.0), Normal = Types.Vec3 { Y = 0.8, Z = 0.6 } })
wallCtx.Now += 1.0
Check("a ramp is not a wall", Dash.WallDistance(wallCtx, Dir(0.0, -1.0)) == Math.huge)

Section("air dash")
wallCtx.Walls = {}
wallCtx.Now += 1.0
PressJump(client, wallCtx)
Run(wallCtx, 3)
float upBefore = wallCtx.Root.Velocity.Y
Check("air dash starts", client.OnDashInput())
Check("air dash animation", wallCtx.Animator.Last() == "DashAir")
Check("air dash pushes up", wallCtx.Root.Velocity.Y > upBefore + 31.0)
optional<Types.Vec3> mover = wallCtx.Mover
Check("air dash is faster", mover != null and Types.Round(mover.Magnitude()) == 115.2)
Run(wallCtx, 200)

Section("suppression")
client.OnSprintInput(true)
client.Suppress("Stun")
client.Suppress("Cutscene")
Check("suppressed stops sprinting", not wallCtx.Sprinting)
Check("controls disabled", not wallCtx.ControlsEnabled)
wallCtx.Now += 1.0
Check("dash ignored", not client.OnDashInput())
client.Release("Stun")
Check("still suppressed by the other reason", client.IsSuppressed() and not wallCtx.ControlsEnabled)
client.Release("Unknown")
client.Release("Cutscene")
Check("released", not client.IsSuppressed() and wallCtx.ControlsEnabled)

Section("rebinding mid-dash")
wallCtx.Now += 1.0
Check("dash starts", client.OnDashInput())
Run(wallCtx, 5)
Types.Context next = client.BindCharacter("Cy")
Check("old character's dash was cleaned up", wallCtx.Heartbeat.Count() == 0 and wallCtx.Mover == null)
Check("new character is fresh", next.Name == "Cy" and not next.Dashing and next.Janitor.Count() == 0)

Section("dead character")
next.Humanoid.Health = 0.0
next.Now += 5.0
Check("cannot dash", not Dash.CanDash(next))
PressJump(client, next)
Check("cannot jump", next.JumpPhase == Types.JumpPhase::None)

post("")
post(passed .: " passed, " .: failed .: " failed")
if (failed > 0) {
    report(failed .: " movement check(s) failed")
}

link @clpp.text as Text
link @clpp.math as Math

