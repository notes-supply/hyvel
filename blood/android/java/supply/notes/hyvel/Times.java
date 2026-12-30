package supply.notes.hyvel;

import android.os.Build;
import android.os.Debug;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.Display;
import android.view.FrameMetrics;
import android.view.View;
import android.view.Window;

import java.util.Arrays;
import java.util.Locale;
import java.util.Map;
import java.util.TreeSet;
import java.util.stream.Stream;

/**
 * How long the keyboard and dictation took lately, for the diagnostics page. It never knows what was typed or said. It is
 * always on, so it only writes numbers into arrays. Main thread, but for `dictated` and `felt`.
 */
final class Times {
    /** From the moment a finger did something until all that came of it was done; the doing of it; and the last again by what it was. */
    static final int WAIT = 0, TOUCH = 1, KEY = 2, BUTTON = 3, WORD = 4, MOVE = 5;
    /** All of a frame on this thread; waiting for the app to say what its text is; and what is read between frames. */
    static final int FRAME = 6, APP = 7, GUESS = 8;
    /** Android's answer to a vibration and a click, which only their own thread waits for. */
    private static final int FELT = 9;
    private static final String[] NAMES = {"Finger to done", "Touch", "- a key and its suggestions", "- a button", "- a swiped word", "- a move", "Drawing", "Waiting for the app", "Read between frames", "Vibration and sound"};
    private static final Ring[] LAST = rings(NAMES.length);

    /** The last few of something, in nanoseconds. */
    private static final class Ring {
        private final long[] all = new long[512];
        private int seen;

        synchronized void add(long nanos) { all[seen++ % all.length] = nanos; }
        synchronized int count() { return Math.min(seen, all.length); }

        synchronized long[] sorted() {
            long[] some = Arrays.copyOf(all, count());
            Arrays.sort(some);
            return some;
        }

        long median() { long[] some = sorted(); return some.length == 0 ? 0 : some[some.length / 2]; }

        String say() {
            long[] some = sorted();
            int n = some.length;
            return n == 0 ? "not measured" : text("%.2f / %.2f / %.2f", some[n / 2] / 1e6, some[(int) (n * .95)] / 1e6, some[(int) (n * .99)] / 1e6);
        }

        /** Of the times between things, how many of them there are in a second. */
        String rate() { return Math.round(1e9 / Math.max(1, median())) + " a second"; }
    }

    private static Ring[] rings(int n) { return Stream.generate(Ring::new).limit(n).toArray(Ring[]::new); }

    private static String text(String how, Object... with) { return String.format(Locale.ROOT, how, with); }

    private Times() {}

    static void add(int what, long nanos) { LAST[what].add(nanos); }
    static void felt(long nanos) { add(FELT, nanos); }

    // What this thread is busy with, from `begin` to `done`. An order from Blood goes by its number in `wire.blood`: asking for the
    // app's text, a vibration and the typing log are 10, 20 and 50 there. The changes to that text, 1 to 9, are all `TELLS`.

    static final int ELSE = 0, TELLS = 1, READS = 2, DRAWS = 3, PAINTS = 4, ASKS = 10, FEELS = 20, LOGS = 50;
    private static final long[] spent = new long[128];
    private static int busy;
    private static long since, worked;

    /** The parts of a key press that are told apart, and the last few of each. */
    private static final int[] PARTS = {READS, TELLS, ASKS, FEELS, LOGS, ELSE};
    private static final Ring[] PART = rings(PARTS.length);

    private static final Map<Integer, String> NAMED = Map.of(ELSE, "the rest", TELLS, "telling the app", READS, "finding the words", DRAWS, "laying it out",
            PAINTS, "painting", ASKS, "waiting for the app", FEELS, "vibration and sound", LOGS, "the typing log");
    private static String name(int what) { return NAMED.getOrDefault(what, "order " + what); }

    static long begin() {
        Arrays.fill(spent, 0);
        busy = ELSE;
        worked = Debug.threadCpuTimeNanos();
        return since = System.nanoTime();
    }

    /** From here on it is busy with this. Says what it was busy with, for whoever goes back to that. */
    static int busy(int what) {
        long now = System.nanoTime();
        spent[busy] += now - since;
        since = now;
        int was = busy;
        busy = what;
        return was;
    }

    /** What held up this thread, for how long, how much of that it worked and didn't wait, and which part of it was the longest. */
    private record Held(String what, long took, long worked, int most, long of, long when) {}
    private static final Held[] held = new Held[6];

    /** What began then is done. What is worth telling is kept by how long it took. */
    static long done(String what, long began) {
        busy(ELSE);
        long took = since - began;
        int i = held.length - 1;
        if (took < 4_000_000 || held[i] != null && took <= held[i].took) return took;
        int most = ELSE;
        for (int n = 0; n < spent.length; n++) if (spent[n] > spent[most]) most = n;
        for (; i > 0 && (held[i - 1] == null || held[i - 1].took < took); i--) held[i] = held[i - 1];
        held[i] = new Held(what, took, Debug.threadCpuTimeNanos() - worked, most, spent[most], SystemClock.elapsedRealtime());
        return took;
    }

    /** A finger has lifted off a key, and all that came of it is `done`. */
    static void typed() {
        long rest = 0;
        for (long part : spent) rest += part;
        for (int i = 0; i < PARTS.length - 1; i++) { PART[i].add(spent[PARTS[i]]); rest -= spent[PARTS[i]]; }
        PART[PARTS.length - 1].add(rest);
    }

    // Frames, by what they were for. `Doing` in `keyboard.blood` has the numbers.

    static final int SWIPING = 1, DICTATING = 3;

    private static final class Frames {
        final String name;
        /** From the beginning to the screen; this thread's part, the drawing thread's and the GPU's. */
        final Ring whole = new Ring(), main = new Ring(), render = new Ring(), gpu = new Ring();
        /** From one frame to the next, by which of `ASKED` it was; and from one word of a moving finger to the next. */
        final Ring[] apart = rings(ASKED.length);
        final Ring told = new Ring();
        /** How many the screen shows in a second and how many of them Android gives us, in thousandths. */
        final Ring screen = new Ring(), given = new Ring();
        int late;
        /** The slowest one: all of it, until it began, the three parts, and as how many-th since the picture last stood still. */
        long[] worst = new long[6];

        Frames(String name) { this.name = name; }

        String say() {
            if (whole.count() == 0) return name + ": not measured";
            StringBuilder rates = new StringBuilder();
            for (int i = 0; i < ASKED.length; i++) if (apart[i].count() > 0) rates.append(rates.length() == 0 ? "" : ", ").append(apart[i].rate()).append(" when asked for ").append(ASKED[i]);
            return text("%s: %s\n- %d shown, %d late; main %.2f, render %.2f, GPU %.2f", name, whole.say(), whole.seen, late, main.median() / 1e6, render.median() / 1e6, gpu.median() / 1e6)
                    + text("\n- %s; the screen at %.0f, Hyvel at %.0f%s", rates.length() == 0 ? "no two in a row" : rates, screen.median() / 1e3, given.median() / 1e3, told.count() == 0 ? "" : ", the finger told " + told.rate())
                    + text("\n- the slowest: %.1f, number %d in a row; %.1f before it began, main %.1f, render %.1f, GPU %.1f", worst[0] / 1e6, worst[5], worst[1] / 1e6, worst[2] / 1e6, worst[3] / 1e6, worst[4] / 1e6);
        }
    }

    /** What Android is asked for: nothing, as many frames as there are, or what is enough for a picture that moves by itself. */
    private static final String[] ASKED = {"nothing", "the most", "the usual"};
    private static int asked(float rate) { return rate == View.REQUESTED_FRAME_RATE_CATEGORY_NORMAL ? 2 : rate == View.REQUESTED_FRAME_RATE_CATEGORY_HIGH ? 1 : 0; }

    private static final Frames[] KINDS = {new Frames("Typing"), new Frames("Swiping"), new Frames("Scrolling"), new Frames("Dictating")};
    /** What the last few frames were for, and which of `ASKED`, by the time they began: Android tells of a frame when it is over. */
    private static final long[] began = new long[8];
    private static final int[] was = new int[8], asks = new int[8];
    private static int frames, now, row, missed;
    private static long before, moved;

    /** Listens to the keyboard's window for as long as there is one. */
    static void watch(Window w) {
        w.addOnFrameMetricsAvailableListener((same, m, dropped) -> { missed += dropped; drawn(m, w.getDecorView().getDisplay()); }, new Handler(Looper.getMainLooper()));
    }

    static void drawn(FrameMetrics m, Display on) {
        long at = m.getMetric(FrameMetrics.VSYNC_TIMESTAMP), all = m.getMetric(FrameMetrics.TOTAL_DURATION);
        for (int i = 0; i < began.length; i++) {
            if (began[i] != at || m.getMetric(FrameMetrics.FIRST_DRAW_FRAME) == 1) continue;
            Frames f = KINDS[was[i]];
            long main = m.getMetric(FrameMetrics.INPUT_HANDLING_DURATION) + m.getMetric(FrameMetrics.ANIMATION_DURATION) + m.getMetric(FrameMetrics.LAYOUT_MEASURE_DURATION) + m.getMetric(FrameMetrics.DRAW_DURATION);
            long render = m.getMetric(FrameMetrics.SYNC_DURATION) + m.getMetric(FrameMetrics.COMMAND_ISSUE_DURATION) + m.getMetric(FrameMetrics.SWAP_BUFFERS_DURATION), gpu = m.getMetric(FrameMetrics.GPU_DURATION);
            f.whole.add(all);
            f.main.add(main);
            f.render.add(render);
            f.gpu.add(gpu);
            if (all > m.getMetric(FrameMetrics.DEADLINE)) f.late++;
            // Longer than this, and nothing moved in between.
            if (at - before < 40_000_000) { f.apart[asks[i]].add(at - before); row++; } else row = 1;
            before = at;
            if (all > f.worst[0]) f.worst = new long[] {all, m.getMetric(FrameMetrics.UNKNOWN_DELAY_DURATION), main, render, gpu, row};
            if (on == null) return;
            f.screen.add((long) (on.getMode().getRefreshRate() * 1000));
            f.given.add((long) (on.getRefreshRate() * 1000));
            return;
        }
    }

    /** A frame begins at this time of Android's. `rate` is what a view requests with it. */
    static void frame(long at, int doing, float rate) {
        began[frames % began.length] = at;
        asks[frames % asks.length] = asked(rate);
        was[frames++ % was.length] = now = doing;
        idle(true);
    }

    /** A finger that swipes or scrolls was heard of at this time. */
    static void moved(long at) {
        if (now == SWIPING || now == SWIPING + 1) { if (at - moved < 40_000_000) KINDS[now].told.add(at - moved); }
        moved = at;
    }

    // What happens while nobody does anything: on the screen, and off it.

    private static final long STILL = 2000;
    private static final long[] idle = new long[2];
    private static final int[] drew = new int[2], woke = new int[2];
    private static boolean seen;
    private static long touched = SystemClock.elapsedRealtime();

    /** A frame, or something else that this phone had to wake for. */
    static void idle(boolean frame) {
        int i = seen ? 0 : 1;
        if (now == DICTATING || seen && SystemClock.elapsedRealtime() - touched < STILL) return;
        if (frame) drew[i]++; else woke[i]++;
    }

    static void touched() { settle(); }
    static void seen(boolean on) { settle(); seen = on; }

    private static void settle() {
        long now = SystemClock.elapsedRealtime();
        if (seen) idle[0] += Math.max(0, now - touched - STILL); else idle[1] += now - touched;
        touched = now;
    }

    // Dictation.

    private static volatile String spoken = "not measured", tidied = "not measured";

    static void dictated(boolean cleanup, boolean ok, long nanos, long sent) {
        String took = text("%.2f s%s%s", nanos / 1e9, sent == 0 ? "" : text(", %d kB sent", (sent + 500) / 1000), ok ? "" : ", failed");
        if (cleanup) tidied = took; else spoken = took;
    }

    static void followed(long bytes, long worked, long ended) {
        spoken = text("%.2f s after the last word, %.2f s of work for each second while it was spoken", (System.nanoTime() - ended) / 1e9, worked / 1e9 * Sound.SECOND / Math.max(1, bytes));
    }

    /** `on` is the screen this is read on. */
    static String say(Display on) {
        StringBuilder out = new StringBuilder("Keyboard · p50 / p95 / p99 in ms");
        for (int i = 0; i < NAMES.length; i++) {
            out.append(text("\n%s: %s%s", NAMES[i], LAST[i].say(), LAST[i].count() == 0 ? "" : ", of " + LAST[i].count()));
            if (i == KEY && LAST[i].count() > 0) for (int p = 0; p < PARTS.length; p++) out.append(text("\n-- %s: %s", name(PARTS[p]), PART[p].say()));
        }
        out.append("\n\nFrames, from their start to the screen · p50 / p95 / p99 in ms");
        for (Frames f : KINDS) out.append('\n').append(f.say());
        if (missed > 0) out.append(text("\nAndroid left out %d frames", missed));
        if (on != null) {
            TreeSet<Integer> rates = new TreeSet<>();
            for (Display.Mode m : on.getSupportedModes()) rates.add(Math.round(m.getRefreshRate()));
            out.append(text("\nThis screen can do %s a second%s", rates.toString().replaceAll("[\\[\\]]", ""), Build.VERSION.SDK_INT < 36 ? "" : on.hasArrSupport() ? ", and all between" : ", and none between"));
        }
        settle();
        out.append(text("\n\nWhile nobody touched it\nOn the screen: %d frames and %d wake-ups in %.1f minutes\nOff the screen: %d frames and %d wake-ups in %.1f minutes", drew[0], woke[0], idle[0] / 6e4, drew[1], woke[1], idle[1] / 6e4));
        out.append("\n\nLongest hold-ups");
        if (held[0] == null) out.append("\nnone");
        for (Held h : held) {
            if (h == null) break;
            out.append(text("\n%s: %.1f ms, of which it worked %.1f; %.1f were %s; %d minutes ago", h.what, h.took / 1e6, h.worked / 1e6, h.of / 1e6, name(h.most), (SystemClock.elapsedRealtime() - h.when) / 60_000));
        }
        out.append(text("\nAndroid cleared memory %s times and stopped us for it %s times, %s ms in all", Debug.getRuntimeStat("art.gc.gc-count"), Debug.getRuntimeStat("art.gc.blocking-gc-count"), Debug.getRuntimeStat("art.gc.blocking-gc-time")));
        return out + "\n\nLast dictation\nTranscription: " + spoken + "\nCleanup: " + tidied;
    }
}
