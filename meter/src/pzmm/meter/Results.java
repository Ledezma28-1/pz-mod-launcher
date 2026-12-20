package pzmm.meter;

import java.lang.reflect.Method;

public final class Results {
    private static Method isSuccess;

    private Results() {}

    public static boolean failed(Object result) {
        if (result instanceof Object[] r) return r.length > 0 && Boolean.FALSE.equals(r[0]);
        if (result == null || !result.getClass().getName().endsWith("LuaReturn")) return false;
        try {
            if (isSuccess == null) isSuccess = result.getClass().getMethod("isSuccess");
            return Boolean.FALSE.equals(isSuccess.invoke(result));
        } catch (ReflectiveOperationException | RuntimeException e) {
            return false;
        }
    }
}
