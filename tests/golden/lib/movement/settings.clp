<< MovementSettings.luau, ported. The Luau module returns a frozen table; a
<< CL++ module can do the same, and `Settings.WalkSpeed` reads it through the
<< link alias.


return {
    WalkSpeed = 16.0,
    SprintSpeed = 40.0,

    << Below these the character counts as standing still.
    MoveDirectionThreshold = 0.05,
    FlatVelocityThreshold = 1.5,

    << Jump
    JumpDebounce = 0.1,
    DoubleJumpWindow = 1.5,
    DoubleJumpMinAirTime = 0.08,
    DoubleJumpVelocityMultiplier = 2.0,

    << Dash
    DashDistance = 48.0,
    DashDuration = 0.5,
    DashCooldown = 0.85,
    DashAirSpeedMultiplier = 1.2,
    DashAirUpwardVelocity = 32.0,
    DashWallLookahead = 6.0,
    DashWallStopDistance = 1.25,
    DashWallNormalThreshold = 0.35,
    DashGhostInterval = 0.06,
    DashingAttribute = "MovementDashing",

    << Workspace.Gravity
    Gravity = 196.2
}
