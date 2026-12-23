package supply.notes.devkeyboard;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class DotScopeTest {
    private static final float FRAME = 1 / 120f; // the Fold7's display rate

    /** The suggestion row's scope on the Fold7's cover screen: 190 × 36 dp at 2.625. */
    private static DotScope scope() {
        DotScope s = new DotScope();
        s.layout(Math.round(190 * 2.625f), Math.round(36 * 2.625f), 2.625f);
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
        s.advance(DotScope.STEP, DotScope.FAILED, -120, true);
        assertEquals("failed", 1, s.fail(), 0);
        s.advance(DotScope.STEP, DotScope.PROCESSING, -120, true);
        assertEquals("retry clears the error", 0, s.fail(), 0);
        assertEquals("processing", 1, s.cool(), 0);
        s.advance(0, DotScope.RECORDING, -30, true);
        assertEquals("recording clears the processing colour", 0, s.cool(), 0);
    }

    @Test
    public void theFieldAnimatesWhileDictatingAndStopsWhenIdle() {
        DotScope s = scope();
        for (int i = 0; i < 360; i++) s.advance(FRAME, DotScope.RECORDING, voice(i * FRAME), false);
        assertTrue(s.animating());
        int lit = 0;
        for (int b = DotScope.LEVELS / 2; b < DotScope.LEVELS; b++) lit += s.count[b];        assertTrue("a voice lights dots", lit > 0);
        int frames = 0;
        while (s.animating() && frames < 1000) {
            s.advance(FRAME, DotScope.IDLE, -120, false);
            frames++;
        }
        assertFalse("a pause settles and asks for no more frames (" + frames + ")", s.animating());
        int error = DotScope.stageOf("paused", true, false);
        s.advance(FRAME, error, -120, false);
        assertTrue("a failure turns coral", s.animating());
        for (int i = 0; i < 240; i++) s.advance(FRAME, error, -120, false);
        assertEquals(1, s.fail(), .01);
        int pause = DotScope.stageOf("paused", false, false);
        for (int i = 0; i < 240; i++) s.advance(FRAME, pause, -120, false);
        assertEquals("a normal pause clears the error colour", 0, s.fail(), .01);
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
