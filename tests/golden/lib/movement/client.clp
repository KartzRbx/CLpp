<< MovementClient.luau, ported: input handlers, sprint hold/toggle,
<< suppression reasons and character binding.

link "./types.clp" as Types
link "./jump.clp" as Jump
link "./dash.clp" as Dash

export def Client {
    bool SprintToggle = false
    dictionary<string, bool> Suppressions = {}
    optional<Types.Context> Context = null

    bool IsSuppressed() {
        return len(@Suppressions) > 0
    }

    void Suppress(string reason) {
        bool wasSuppressed = @IsSuppressed()
        @Suppressions[reason] = true
        if (not wasSuppressed) {
            optional<Types.Context> ctx = @Context
            if (ctx != null) {
                ctx.Sprinting = false
                ctx.ControlsEnabled = false
            }
        }
    }

    void Release(string reason) {
        if (not find(@Suppressions, reason)) {
            return
        }
        remove(@Suppressions, reason)
        optional<Types.Context> ctx = @Context
        if (not @IsSuppressed() and ctx != null) {
            ctx.ControlsEnabled = true
        }

        <<[
            if (not @IsSuppressed() and ctx) {
                ctx.ControlsEnabled = true
            }

            o ctx quando está solo, quando eu coloco um contexto solo assim e para verificar se existe é a mesma coisa de fazer ctx != null
        ]>>
    }

    bool IsDashing() {
        optional<Types.Context> ctx = @Context
        return ctx != null and ctx.Dashing
    }

    void OnSprintInput(bool isDown) {
        optional<Types.Context> ctx = @Context
        if (ctx == null or @IsSuppressed()) {
            return
        }
        if (@SprintToggle) {
            if (isDown) {
                ctx.Sprinting = not ctx.Sprinting
            }
            return
        }
        ctx.Sprinting = isDown
    }

    bool OnDashInput() {
        optional<Types.Context> ctx = @Context

        if (ctx == null or @IsSuppressed()) {
            return false
        }
        return Dash.Start(ctx)
    }

    void OnJumpInput() {
        optional<Types.Context> ctx = @Context
        if (ctx == null or @IsSuppressed()) {
            return
        }
        Jump.OnJumpRequest(ctx)
    }

    << A new character: the old one's janitor undoes whatever was running.
    Types.Context BindCharacter(string name) {
        optional<Types.Context> old = @Context
        if (old != null) {
            old.Janitor.Cleanup()
        }
        Types.Context ctx = { Name = name }
        @Context = ctx
        return ctx
    }
}
