package pzmm.meter;

import me.zed_0xff.zombie_buddy.Patch;

@Patch(className = "se.krka.kahlua.integration.LuaCaller", methodName = "pcall")
public final class PcallPatch {
    private PcallPatch() {}

    @Patch.OnEnter
    public static void enter(@Patch.Argument(1) Object fn) {
        Meter.enter(fn);
    }

    @Patch.OnExit(onThrowable = Throwable.class)
    public static void exit(@Patch.Thrown Throwable thrown, @Patch.Return Object result) {
        Meter.exit(thrown != null || Results.failed(result));
    }
}
