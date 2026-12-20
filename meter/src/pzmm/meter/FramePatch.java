package pzmm.meter;

import me.zed_0xff.zombie_buddy.Patch;

@Patch(className = "zombie.GameWindow", methodName = "frameStep")
public final class FramePatch {
    private FramePatch() {}

    @Patch.OnEnter
    public static void enter() {
        Meter.frame();
    }
}
