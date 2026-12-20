package supply.notes.devkeyboard;

import static org.junit.Assert.*;
import org.json.JSONObject;
import org.junit.Test;

public class WordActionsTest {
    private static WordActions entry(boolean saved, boolean learned, int observations) throws Exception {
        return new WordActions(new JSONObject().put("word", "ShorLine").put("key", "shorline")
                .put("saved", saved).put("learned", learned).put("observations", observations)
                .put("legacy", false).put("display_known", true).put("preferred", "ShorLine")
                .put("never", true).put("suppressed", false));
    }

    @Test public void menuAndRowForgetTheSamePassiveEvidence() throws Exception {
        for (WordActions word : new WordActions[] {entry(false, false, 1), entry(false, true, 3)}) {
            assertEquals("forget_learning", word.forgetLearning().op());
            assertTrue(word.actions().contains(word.forgetLearning()));
            assertFalse(word.actions().stream().anyMatch(a -> a.op().equals("forget")));
        }
        assertNull(entry(false, false, 0).forgetLearning());
        WordActions saved = entry(true, false, 0);
        assertNull(saved.forgetLearning());
        assertTrue(saved.actions().stream().anyMatch(a -> a.op().equals("forget")));
    }
}
