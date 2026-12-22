package pzmm.meter;

import java.io.IOException;
import java.lang.management.GarbageCollectorMXBean;
import java.lang.management.ManagementFactory;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLongArray;
import java.util.concurrent.atomic.LongAdder;
import java.util.function.LongSupplier;

public final class Meter {
    static final int BUCKETS = 101;
    static final int SLOW_FRAME_MS = 20;
    static final int MAX_SLOW = 50;
    static final int SLOW_COSTS = 12;

    static final class Stat {
        final String file;
        final String event;
        final String function;
        final String mod;
        final int line;
        long ns;
        long calls;
        long maxNs;
        long errors;
        long bytes;
        long frameNs;

        Stat(String file, String event, String function, String mod, int line) {
            this.file = file;
            this.event = event;
            this.function = function;
            this.mod = mod;
            this.line = line;
        }
    }

    static final Map<String, Stat> calls = new ConcurrentHashMap<>();
    static final Map<String, Long> load = new ConcurrentHashMap<>();
    static final AtomicLongArray histogram = new AtomicLongArray(BUCKETS);
    static final List<String> slow = new ArrayList<>();
    static final List<String> system = new ArrayList<>();
    static LongSupplier clock = System::nanoTime;
    static volatile long started = clock.getAsLong();
    static volatile boolean memory;
    static final LongAdder overheadNs = new LongAdder();
    static volatile double gameStartS = -1;
    static long frames;
    static long framesNs;
    static long maxFrameNs;
    static long lastFrame;
    static long pausedNs;
    private static boolean ticked;
    private static volatile boolean paused;
    private static volatile Thread frameThread;
    private static final List<Map.Entry<String, Stat>> touched = new ArrayList<>();

    private static final ThreadLocal<SelfTimer> timers = ThreadLocal.withInitial(
            () -> new SelfTimer(() -> clock.getAsLong(), () -> memory ? allocated() : 0L));
    private static final ThreadLocal<KeyCache> keys = ThreadLocal.withInitial(KeyCache::new);
    private static final ThreadLocal<java.util.ArrayDeque<String>> event =
            ThreadLocal.withInitial(java.util.ArrayDeque::new);
    private static final ThreadLocal<SelfTimer> loads =
            ThreadLocal.withInitial(() -> new SelfTimer(() -> clock.getAsLong(), () -> 0L));

    private static final SelfTimer.Sink toCalls = (key, ns, bytes, error) -> {
        Stat s = calls.get(key);
        if (s == null || paused) return;
        synchronized (s) {
            s.ns += ns;
            s.calls++;
            if (ns > s.maxNs) s.maxNs = ns;
            if (error) s.errors++;
            s.bytes += bytes;
        }
        if (ns > 0 && Thread.currentThread() == frameThread) {
            if (s.frameNs == 0) touched.add(Map.entry(key, s));
            s.frameNs += ns;
        }
    };

    private Meter() {}

    private static volatile boolean running;

    static void start() {
        if (running) return;
        synchronized (Meter.class) {
            if (running) return;
            running = true;
        }
        Thread t = new Thread(Meter::loop, "pzmm-meter");
        t.setDaemon(true);
        t.start();
    }

    private static void loop() {
        Path folder = null;
        String list = "";
        int tick = 0;
        while (true) {
            try {
                Thread.sleep(1000);
                if (folder == null) {
                    Object fs = Class.forName("zombie.ZomboidFileSystem").getField("instance").get(null);
                    String cache = fs == null ? null : (String) fs.getClass().getMethod("getCacheDir").invoke(fs);
                    if (cache == null) continue;
                    folder = Path.of(cache, "mod_storage", "pzmm_meter");
                    list = read(folder.resolve("pzmm-meter-list.txt"));
                    memory = read(folder.resolve("pzmm-meter-config.txt")).contains("memory=1");
                }
                sampleSystem();
                if (++tick % 5 == 0) write(folder, list);
            } catch (InterruptedException e) {
                return;
            } catch (Exception | LinkageError e) {
            }
        }
    }

    private static String read(Path p) {
        try {
            return Files.readString(p, StandardCharsets.UTF_8).strip();
        } catch (IOException e) {
            return "";
        }
    }

    static String key(String file, String event, int line) {
        return file + "|" + event + "|" + line;
    }

    public static void enter(Object fn) {
        if (!running) start();
        long t0 = System.nanoTime();
        String ev = event.get().peek();
        String evName = ev == null ? "" : ev;
        timers.get().enter(fn == null ? register(null, evName) : keys.get().get(fn, evName, () -> register(fn, evName)));
        overheadNs.add(System.nanoTime() - t0);
    }

    private static String register(Object fn, String ev) {
        Closure c = Closure.of(fn);
        String key = c == null ? key("?", ev, 0) : key(c.file, ev, c.line);
        calls.computeIfAbsent(key, k -> c == null ? new Stat("?", ev, null, null, 0) : new Stat(c.file, ev, c.name, c.mod, c.line));
        return key;
    }

    public static void exit(boolean error) {
        long t0 = System.nanoTime();
        timers.get().exit(error, toCalls);
        overheadNs.add(System.nanoTime() - t0);
    }

    public static void eventEnter(Object e) {
        String name = Closure.eventName(e);
        if ("OnTick".equals(name)) {
            ticked = true;
            paused = false;
        } else if (gameStartS < 0 && "OnGameStart".equals(name)) {
            clear();
            gameStartS = (clock.getAsLong() - started) / 1e9;
        } else if (gameStartS >= 0 && "OnMainMenuEnter".equals(name)) {
            reset();
        }
        event.get().push(name == null ? "" : name);
    }

    public static void eventExit() {
        event.get().poll();
    }

    private static void clear() {
        for (Stat s : calls.values()) {
            synchronized (s) {
                s.ns = 0;
                s.calls = 0;
                s.maxNs = 0;
                s.errors = 0;
                s.bytes = 0;
            }
        }
        for (int i = 0; i < BUCKETS; i++) histogram.set(i, 0);
        synchronized (slow) {
            slow.clear();
            slowMs.clear();
        }
        for (Map.Entry<String, Stat> e : touched) e.getValue().frameNs = 0;
        touched.clear();
        overheadNs.reset();
        frames = 0;
        framesNs = 0;
        maxFrameNs = 0;
        lastFrame = 0;
        pausedNs = 0;
        ticked = false;
        paused = false;
    }

    static void reset() {
        clear();
        synchronized (system) {
            system.clear();
        }
        gameStartS = -1;
        started = clock.getAsLong();
    }

    public static void loadEnter(String file) {
        loads.get().enter(file == null ? "?" : file.replace('\\', '/'));
    }

    public static void loadExit() {
        loads.get().exit(false, (key, ns, bytes, error) -> load.merge(key, ns, Long::max));
    }

    public static void frame() {
        frameThread = Thread.currentThread();
        long now = clock.getAsLong();
        paused = gameStartS >= 0 && !ticked && lastFrame != 0;
        ticked = false;
        if (paused) {
            pausedNs += now - lastFrame;
        } else if (lastFrame != 0) {
            double ms = (now - lastFrame) / 1_000_000.0;
            frames++;
            framesNs += now - lastFrame;
            maxFrameNs = Math.max(maxFrameNs, now - lastFrame);
            histogram.incrementAndGet((int) Math.min(Math.floor(ms), BUCKETS - 1));
            if (ms >= SLOW_FRAME_MS) keepSlow(slowFrame(now, ms), ms);
        }
        for (Map.Entry<String, Stat> e : touched) e.getValue().frameNs = 0;
        touched.clear();
        lastFrame = now;
    }

    private static final List<Double> slowMs = new ArrayList<>();

    private static void keepSlow(String frame, double ms) {
        synchronized (slow) {
            if (slow.size() < MAX_SLOW) {
                slow.add(frame);
                slowMs.add(ms);
                return;
            }
            int min = 0;
            for (int i = 1; i < slowMs.size(); i++) if (slowMs.get(i) < slowMs.get(min)) min = i;
            if (ms > slowMs.get(min)) {
                slow.set(min, frame);
                slowMs.set(min, ms);
            }
        }
    }

    private static String slowFrame(long now, double ms) {
        long lua = 0;
        for (Map.Entry<String, Stat> e : touched) lua += e.getValue().frameNs;
        touched.sort((a, b) -> Long.compare(b.getValue().frameNs, a.getValue().frameNs));
        StringBuilder sb = new StringBuilder();
        sb.append("{\"at_s\":").append(num((now - started) / 1e9)).append(",\"ms\":").append(num(ms))
                .append(",\"lua_ms\":").append(num(lua / 1e6)).append(",\"costs\":[");
        for (int i = 0; i < Math.min(SLOW_COSTS, touched.size()); i++) {
            if (i > 0) sb.append(',');
            sb.append("{\"key\":");
            str(sb, touched.get(i).getKey());
            sb.append(",\"ms\":").append(num(touched.get(i).getValue().frameNs / 1e6)).append('}');
        }
        return sb.append("]}").toString();
    }

    private static Method allocatedBytes;
    private static Object threadBean;

    static long allocated() {
        try {
            if (allocatedBytes == null) {
                threadBean = ManagementFactory.getThreadMXBean();
                allocatedBytes = Class.forName("com.sun.management.ThreadMXBean")
                        .getMethod("getCurrentThreadAllocatedBytes");
            }
            return (long) allocatedBytes.invoke(threadBean);
        } catch (ReflectiveOperationException | ClassCastException e) {
            return 0;
        }
    }

    static void sampleSystem() {
        long heap = ManagementFactory.getMemoryMXBean().getHeapMemoryUsage().getUsed();
        long gcCount = 0;
        long gcMs = 0;
        for (GarbageCollectorMXBean gc : ManagementFactory.getGarbageCollectorMXBeans()) {
            gcCount += Math.max(0, gc.getCollectionCount());
            gcMs += Math.max(0, gc.getCollectionTime());
        }
        double cpu = -1;
        try {
            Object os = ManagementFactory.getOperatingSystemMXBean();
            Method m = Class.forName("com.sun.management.OperatingSystemMXBean").getMethod("getProcessCpuLoad");
            cpu = (double) m.invoke(os);
        } catch (ReflectiveOperationException | ClassCastException ignored) {
        }
        StringBuilder sb = new StringBuilder();
        sb.append("{\"at_s\":").append(num((clock.getAsLong() - started) / 1e9))
                .append(",\"heap_mb\":").append(num(heap / 1048576.0))
                .append(",\"gc_count\":").append(gcCount)
                .append(",\"gc_ms\":").append(gcMs);
        if (cpu >= 0) sb.append(",\"cpu_process\":").append(num(cpu));
        Integer zombies = Closure.zombies();
        if (zombies != null) sb.append(",\"zombies\":").append(zombies);
        sb.append('}');
        synchronized (system) {
            system.add(sb.toString());
            if (system.size() > 3600) system.remove(0);
        }
    }

    static String report(String list) {
        StringBuilder sb = new StringBuilder(64 * 1024);
        sb.append("{\"format\":1,\"meter\":\"zb\",\"resolution_ns\":1");
        sb.append(",\"elapsed_s\":").append(num((clock.getAsLong() - started) / 1e9));
        sb.append(",\"list\":");
        str(sb, list);
        sb.append(",\"frames\":{\"count\":").append(frames).append(",\"sum_ms\":").append(num(framesNs / 1e6))
                .append(",\"max_ms\":").append(num(maxFrameNs / 1e6)).append(",\"histogram_ms\":[");
        for (int i = 0; i < BUCKETS; i++) {
            if (i > 0) sb.append(',');
            sb.append(histogram.get(i));
        }
        sb.append("],\"slow\":[");
        synchronized (slow) {
            sb.append(String.join(",", slow));
        }
        sb.append("]},\"calls\":[");
        boolean first = true;
        for (Stat s : calls.values()) {
            synchronized (s) {
                if (s.calls == 0) continue;
                if (!first) sb.append(',');
                first = false;
                sb.append("{\"file\":");
                str(sb, s.file);
                if (s.mod != null) {
                    sb.append(",\"mod\":");
                    str(sb, s.mod);
                }
                sb.append(",\"event\":");
                str(sb, s.event);
                if (s.function != null) {
                    sb.append(",\"fn\":");
                    str(sb, s.function);
                }
                sb.append(",\"line\":").append(s.line).append(",\"ns\":").append(s.ns).append(",\"calls\":")
                        .append(s.calls).append(",\"max_ns\":").append(s.maxNs).append(",\"errors\":")
                        .append(s.errors).append(",\"bytes\":").append(s.bytes).append('}');
            }
        }
        sb.append("],\"load\":[");
        first = true;
        for (Map.Entry<String, Long> e : load.entrySet()) {
            if (!first) sb.append(',');
            first = false;
            sb.append("{\"file\":");
            str(sb, e.getKey());
            sb.append(",\"ns\":").append(e.getValue()).append('}');
        }
        sb.append("],\"system\":[");
        synchronized (system) {
            sb.append(String.join(",", system));
        }
        sb.append("],\"before\":[]");
        if (gameStartS >= 0) sb.append(",\"game_start_s\":").append(num(gameStartS));
        sb.append(",\"paused_s\":").append(num(pausedNs / 1e9));
        sb.append(",\"overhead_ns\":").append(overheadNs.sum()).append("}\n");
        return sb.toString();
    }

    static void write(Path folder, String list) throws IOException {
        Files.createDirectories(folder);
        Path tmp = folder.resolve("pzmm-meter.json.tmp");
        Files.writeString(tmp, report(list), StandardCharsets.UTF_8);
        try {
            Files.move(tmp, folder.resolve("pzmm-meter.json"), StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE);
        } catch (IOException e) {
            Files.move(tmp, folder.resolve("pzmm-meter.json"), StandardCopyOption.REPLACE_EXISTING);
        }
    }

    static void str(StringBuilder sb, String s) {
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') sb.append('\\').append(c);
            else if (c < 0x20) sb.append(' ');
            else sb.append(c);
        }
        sb.append('"');
    }

    static String num(double d) {
        if (Double.isNaN(d) || Double.isInfinite(d)) return "0";
        return String.format(java.util.Locale.ROOT, "%.3f", d);
    }

    static final class Closure {
        final String file;
        final String name;
        final String mod;
        final int line;

        private Closure(String file, String name, String mod, int line) {
            this.file = file;
            this.name = name;
            this.mod = mod;
            this.line = line;
        }

        private static volatile Field prototype;
        private static Field protoName;
        private static Field lines;
        private static Field origin;
        private static Method originFilename;
        private static Method originMod;
        private static Field eventNameField;
        private static boolean broken;

        static Closure of(Object fn) {
            if (fn == null || broken || !fn.getClass().getName().equals("se.krka.kahlua.vm.LuaClosure")) return null;
            try {
                if (prototype == null) {
                    Field proto = fn.getClass().getField("prototype");
                    Class<?> p = proto.getType();
                    protoName = p.getField("name");
                    lines = p.getField("lines");
                    origin = p.getField("origin");
                    originFilename = origin.getType().getMethod("filename");
                    originMod = origin.getType().getMethod("modId");
                    prototype = proto;
                }
                Object proto = prototype.get(fn);
                Object o = origin.get(proto);
                int[] l = (int[]) lines.get(proto);
                String file = o == null ? "?" : String.valueOf(originFilename.invoke(o)).replace('\\', '/');
                String mod = o == null ? null : (String) originMod.invoke(o);
                return new Closure(file, (String) protoName.get(proto), mod, l != null && l.length > 0 ? l[0] : 0);
            } catch (ReflectiveOperationException | RuntimeException e) {
                broken = true;
                return null;
            }
        }

        static String eventName(Object e) {
            try {
                if (eventNameField == null) eventNameField = e.getClass().getField("name");
                return (String) eventNameField.get(e);
            } catch (ReflectiveOperationException | RuntimeException ex) {
                return null;
            }
        }

        static Integer zombies() {
            try {
                Class<?> world = Class.forName("zombie.iso.IsoWorld");
                Object instance = world.getField("instance").get(null);
                Object cell = world.getMethod("getCell").invoke(instance);
                if (cell == null) return null;
                Object list = cell.getClass().getMethod("getZombieList").invoke(cell);
                return list == null ? null : (Integer) list.getClass().getMethod("size").invoke(list);
            } catch (ReflectiveOperationException | RuntimeException e) {
                return null;
            }
        }
    }
}
