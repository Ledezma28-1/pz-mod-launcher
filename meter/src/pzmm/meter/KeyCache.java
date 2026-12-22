package pzmm.meter;

import java.util.HashMap;
import java.util.Map;
import java.util.WeakHashMap;
import java.util.function.Supplier;

final class KeyCache {
    private final Map<Object, Map<String, String>> keys = new WeakHashMap<>();

    String get(Object fn, String event, Supplier<String> make) {
        Map<String, String> byEvent = keys.get(fn);
        String key = byEvent == null ? null : byEvent.get(event);
        if (key != null) return key;
        key = make.get();

        if (key.startsWith("?")) return key;
        if (byEvent == null) keys.put(fn, byEvent = new HashMap<>(2));
        byEvent.put(event, key);
        return key;
    }
}
