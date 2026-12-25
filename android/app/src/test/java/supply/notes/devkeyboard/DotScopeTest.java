package supply.notes.devkeyboard;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class DotScopeTest {
    private static final float FRAME = 1 / 120f; // the Fold7's display rate

    /** The dictation row's scope on the Fold7's cover screen: 322 × 48 dp at 2.625. */
    private static DotScope scope() {
        DotScope s = new DotScope();
        s.layout(Math.round(322 * 2.625f), Math.round(48 * 2.625f), 2.625f);
        s.reset();
        return s;
    }

    /** Speech-like loudness: syllables at about 4 Hz between pauses (hex's demo voice). */
    private static float voice(float t) {
        float phrase = t % 2.4f;
        if (phrase > 1.7f) return -62;
        double shape = Math.pow(Math.max(0, Math.sin(Math.PI * phrase / 1.7)), .4), syllable = .5 + .5 * Math.sin(2 * Math.PI * 4.3 * phrase);
        return (float) (-58 + 28 * (.08 + .82 * shape * Math.pow(syllable, 1.6)));
    }

    @Test
    public void theSpringIsCriticallyDampedItSettlesWithoutOvershoot() {
        float[] s = {0, 0};
        float omega = (float) (2 * Math.PI / .28), max = 0;
        for (int i = 0; i < 240; i++) {
            DotScope.spring(s, 0, 1, omega, DotScope.STEP);
            max = Math.max(max, s[0]);
        }
        assertTrue("never past its target", max <= 1);
        assertEquals("settled within a second", 1, s[0], 1e-3);
    }

    @Test
    public void loudnessRisesQuicklyAndFallsBackSlowly() {
        DotScope s = scope();
        for (int i = 0; i < 240; i++) s.advance(FRAME, DotScope.RECORDING, -62, false); // a quiet room
        float rise = 0;
        while (s.envelope() < .5f && rise < 1) {
            s.advance(FRAME, DotScope.RECORDING, -25, false);
            rise += FRAME;
        }
        assertTrue("speech shows within 80 ms, took " + rise, rise < .08f);
        for (int i = 0; i < 60; i++) s.advance(FRAME, DotScope.RECORDING, -25, false);
        float fall = 0;
        while (s.envelope() > .1f && fall < 2) {
            s.advance(FRAME, DotScope.RECORDING, -62, false);
            fall += FRAME;
        }
        assertTrue("the release (" + fall + " s) is slower than the attack (" + rise + " s)", fall > 3 * rise);
        assertTrue("and still ends", fall < 1);
    }

    @Test
    public void reducedMotionShowsTheCurrentColourInOneFrame() {
        DotScope s = scope();
        s.advance(DotScope.STEP, DotScope.PROCESSING, -120, true);
        assertEquals("processing", 1, s.cool(), 0);
        s.advance(0, DotScope.RECORDING, -30, true);
        assertEquals("recording clears the processing colour", 0, s.cool(), 0);
        s.advance(0, DotScope.PAUSED, -120, true);
        assertEquals("paused", 0, dots(s, 0));
        s.advance(0, DotScope.RECORDING, -30, true);
        assertEquals("recording clears the paused colour", 0, dots(s, DotScope.LEVELS));
    }

    /** The dots in the ordinary colour (`from` 0) or the paused one (`from` LEVELS). */
    private static int dots(DotScope s, int from) {
        int n = 0;
        for (int b = from; b < from + DotScope.LEVELS; b++) n += s.count[b];
        return n;
    }

    /** The farthest or nearest of those dots from the field's middle. */
    private static double span(DotScope s, int from, boolean farthest) {
        float left = Float.MAX_VALUE, right = 0, top = Float.MAX_VALUE, bottom = 0;
        for (int p = 0; p < s.points.length; p += 2) {
            left = Math.min(left, s.points[p]);
            right = Math.max(right, s.points[p]);
            top = Math.min(top, s.points[p + 1]);
            bottom = Math.max(bottom, s.points[p + 1]);
        }
        double best = farthest ? 0 : Double.MAX_VALUE;
        for (int p = 2 * s.start[from]; p < 2 * (s.start[from] + dots(s, from)); p += 2) {
            double d = Math.hypot(s.points[p] - (left + right) / 2, s.points[p + 1] - (top + bottom) / 2);
            best = farthest ? Math.max(best, d) : Math.min(best, d);
        }
        return best;
    }

    @Test
    public void aPauseTakesTheWholeFieldFromTheMiddleAndResumingGivesItBack() {
        for (float width : new float[]{200, 322, 325, 700}) {
            DotScope s = new DotScope();
            s.layout(Math.round(width * 2.625f), Math.round(48 * 2.625f), 2.625f);
            s.reset();
            for (int i = 0; i < 240; i++) s.advance(FRAME, DotScope.RECORDING, voice(i * FRAME), false);
            assertEquals("none while recording", 0, dots(s, DotScope.LEVELS));
            for (int i = 0; i < 12; i++) s.advance(FRAME, DotScope.PAUSED, -120, false);
            assertTrue("on its way after 0.1 s", dots(s, 0) > 0 && dots(s, DotScope.LEVELS) > 0);
            assertTrue("from the middle out", span(s, DotScope.LEVELS, true) < span(s, 0, false));
            for (int i = 0; i < 120; i++) s.advance(FRAME, DotScope.PAUSED, -120, false);
            assertEquals("everywhere within a second", 0, dots(s, 0));
            for (int i = 0; i < 120; i++) s.advance(FRAME, DotScope.RECORDING, -30, false);
            assertEquals("gone within a second", 0, dots(s, DotScope.LEVELS));
        }
    }

    @Test
    public void aVoiceLightsTheDots() {
        DotScope s = scope();
        for (int i = 0; i < 360; i++) s.advance(FRAME, DotScope.RECORDING, voice(i * FRAME), false);
        int lit = 0;
        for (int b = DotScope.LEVELS / 2; b < DotScope.LEVELS; b++) lit += s.count[b];
        assertTrue(lit > 0);
    }

    @Test
    public void nothingHeardIsAFlatLineAroundAMarkInThePausedColour() {
        DotScope s = scope();
        for (int i = 0; i < 240; i++) s.advance(FRAME, DotScope.RECORDING, voice(i * FRAME), false);
        for (int i = 0; i < 60; i++) s.advance(FRAME, DotScope.PROCESSING, -120, false);
        for (int i = 0; i < 240; i++) s.advance(FRAME, DotScope.UNHEARD, -120, false);
        assertTrue("at rest", s.settled());
        flatAroundAMark(s);
        // Without animations one frame has to do, with nothing left over from the work before it.
        s.reset();
        for (int i = 0; i < 60; i++) s.advance(.05f, DotScope.RECORDING, -25, true);
        s.advance(DotScope.STEP, DotScope.PROCESSING, -120, true);
        s.advance(DotScope.STEP, DotScope.UNHEARD, -120, true);
        flatAroundAMark(s);
    }

    private static void flatAroundAMark(DotScope s) {
        assertEquals("all in the paused colour", 0, dots(s, 0));
        float middle = 322 * 2.625f / 2, line = 48 * 2.625f / 2, pitch = DotScope.PITCH_DP * 2.625f;
        boolean mark = false;
        for (int p = 2 * s.start[DotScope.LEVELS + DotScope.LEVELS / 2]; p < s.points.length; p += 2) {
            boolean flat = Math.abs(s.points[p + 1] - line) < pitch / 2, inMark = Math.abs(s.points[p] - middle) < 4 * pitch;
            assertTrue("bright only on the line or in the mark", flat || inMark);
            mark |= inMark && !flat;
        }
        assertTrue("the mark stands out", mark);
    }

    /**
     * A frame allocates nothing; prints its cost on this JVM (the report's
     * number; a phone is slower, about 3–5×).
     */
    @Test
    public void aFrameAllocatesNothing() throws ReflectiveOperationException {
        DotScope s = scope();
        for (int i = 0; i < 2000; i++) s.advance(FRAME, DotScope.RECORDING, voice(i * FRAME), false); // warm up
        // The host JVM's allocation counter (android.jar hides java.lang.management from the compiler).
        Object threads = Class.forName("java.lang.management.ManagementFactory").getMethod("getThreadMXBean").invoke(null);
        java.lang.reflect.Method bytes = Class.forName("com.sun.management.ThreadMXBean")
                .getMethod("getCurrentThreadAllocatedBytes");
        long a = (long) bytes.invoke(threads), overhead = (long) bytes.invoke(threads) - a;
        long before = (long) bytes.invoke(threads), t0 = System.nanoTime();
        int frames = 1200;
        for (int i = 0; i < frames; i++) s.advance(FRAME, DotScope.RECORDING, voice(i * FRAME), false);
        long ns = (System.nanoTime() - t0) / frames, allocated = (long) bytes.invoke(threads) - before - overhead;
        System.out.println("DotScope frame: " + s.cols + "×" + s.rows + " dots, " + ns / 1000.0 + " µs, "
                + allocated + " bytes allocated over " + frames + " frames");
        assertEquals(0, allocated);
    }
}
