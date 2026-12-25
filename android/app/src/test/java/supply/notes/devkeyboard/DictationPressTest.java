package supply.notes.devkeyboard;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

/** One button stands for Skip, then Insert. The core refuses what is no longer on offer. */
public class DictationPressTest {
    private final DictationRow.Press press = new DictationRow.Press();

    @Test public void aHeldButtonDoesWhatItMeantNotWhatItBecame() {
        press.down("skip");
        assertEquals("skip", press.click("insert"));
        press.down(null);
        assertNull(press.click("insert"));
        press.down("insert");
        assertEquals("insert", press.click("insert"));
    }

    @Test public void aScreenReaderClickHasNoTouchBeforeIt() {
        press.down("skip");
        press.click("skip");
        assertEquals("insert", press.click("insert"));
        assertNull(press.click(null));
    }
}
