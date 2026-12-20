package pzmm.meter;

import me.zed_0xff.zombie_buddy.Patch;

@Patch(className = "se.krka.kahlua.integration.LuaCaller", methodName = "protectedCall")
public final class ProtectedCallPatch {
    private ProtectedCallPatch() {}

    @Patch.OnEnter
    public static void enter(@Patch.Argument(1) Object fn) {
        Meter.enter(fn);
    }

    @Patch.OnExit(onThrowable = Throwable.class)
    public static void exit(@Patch.Thrown Throwable thrown, @Patch.Return Object result) {
        Meter.exit(thrown != null || Results.failed(result));
    }
}
