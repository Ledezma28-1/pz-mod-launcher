package pzmm.meter;

import me.zed_0xff.zombie_buddy.Patch;

@Patch(className = "zombie.Lua.LuaManager", methodName = "RunLua")
public final class LoadPatch {
    private LoadPatch() {}

    @Patch.OnEnter
    public static void enter(@Patch.Argument(0) String file) {
        Meter.loadEnter(file);
    }

    @Patch.OnExit(onThrowable = Throwable.class)
    public static void exit() {
        Meter.loadExit();
    }
}
