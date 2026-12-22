package pzmm.meter;

import java.util.function.LongSupplier;

final class SelfTimer {
    interface Sink {
        void add(String key, long selfNs, long selfBytes, boolean error);
    }

    private final LongSupplier clock;
    private final LongSupplier bytes;
    private String[] keys = new String[32];
    private long[] start = new long[32];
    private long[] child = new long[32];
    private long[] startBytes = new long[32];
    private long[] childBytes = new long[32];
    private boolean[] pass = new boolean[32];
    private int depth;

    SelfTimer(LongSupplier clock, LongSupplier bytes) {
        this.clock = clock;
        this.bytes = bytes;
    }

    void enter(String key) {
        if (depth == keys.length) grow();
        pass[depth] = depth > 0 && key.equals(keys[depth - 1]) && child[depth - 1] == 0 && !pass[depth - 1];
        keys[depth] = key;
        start[depth] = clock.getAsLong();
        startBytes[depth] = bytes.getAsLong();
        child[depth] = 0;
        childBytes[depth] = 0;
        depth++;
    }

    void exit(boolean error, Sink sink) {
        if (depth == 0) return;
        depth--;
        if (pass[depth]) {
            child[depth - 1] += child[depth];
            childBytes[depth - 1] += childBytes[depth];
            keys[depth] = null;
            return;
        }
        long total = clock.getAsLong() - start[depth];
        long totalBytes = bytes.getAsLong() - startBytes[depth];
        if (depth > 0) {
            child[depth - 1] += total;
            childBytes[depth - 1] += totalBytes;
        }
        sink.add(keys[depth], total - child[depth], totalBytes - childBytes[depth], error);
        keys[depth] = null;
    }

    private void grow() {
        int n = keys.length * 2;
        keys = java.util.Arrays.copyOf(keys, n);
        start = java.util.Arrays.copyOf(start, n);
        child = java.util.Arrays.copyOf(child, n);
        startBytes = java.util.Arrays.copyOf(startBytes, n);
        childBytes = java.util.Arrays.copyOf(childBytes, n);
        pass = java.util.Arrays.copyOf(pass, n);
    }
}
