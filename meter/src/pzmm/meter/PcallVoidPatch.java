package pzmm.meter;

import me.zed_0xff.zombie_buddy.Patch;

@Patch(className = "se.krka.kahlua.integration.LuaCaller", methodName = "pcallvoid")
public final class PcallVoidPatch {
    private PcallVoidPatch() {}

    @Patch.OnEnter
    public static void enter(@Patch.Argument(1) Object fn) {
        Meter.enter(fn);
    }

    @Patch.OnExit(onThrowable = Throwable.class)
    public static void exit(@Patch.Thrown Throwable thrown) {
        Meter.exit(thrown != null);
    }
}
