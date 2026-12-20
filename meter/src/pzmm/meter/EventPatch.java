package pzmm.meter;

import me.zed_0xff.zombie_buddy.Patch;

@Patch(className = "zombie.Lua.Event", methodName = "trigger")
public final class EventPatch {
    private EventPatch() {}

    @Patch.OnEnter
    public static void enter(@Patch.This Object event) {
        Meter.eventEnter(event);
    }

    @Patch.OnExit(onThrowable = Throwable.class)
    public static void exit() {
        Meter.eventExit();
    }
}
