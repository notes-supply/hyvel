package supply.notes.devkeyboard;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** One control stands for Stop, then Resume, or for Skip, then Insert. */
public class DictationPressTest {
    private final DictationRow.Press press = new DictationRow.Press();

    @Test public void aHeldButtonNeverDoesWhatItBecomes() {
        press.down("skip_cleanup");
        assertFalse(press.click("insert"));
        press.down("stop_transcription");
        assertFalse(press.click("resume"));
        press.down("transcribe");
        assertFalse(press.click(null));
    }

    @Test public void anOrdinaryTapAndTheNextOneWork() {
        press.down("skip_cleanup");
        assertTrue(press.click("skip_cleanup"));
        press.down("skip_cleanup");
        assertFalse(press.click("insert"));
        press.down("insert");
        assertTrue(press.click("insert"));
    }

    @Test public void aScreenReaderClickHasNoTouchBeforeIt() {
        assertTrue(press.click("insert"));
        assertFalse(press.click(null));
    }
}
