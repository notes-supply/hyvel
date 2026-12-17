package supply.notes.devkeyboard;

import org.junit.Test;
import static org.junit.Assert.*;

public class AndroidDictionaryTest {
    @Test public void onlyWordsAvailableInTheTargetLanguagePreventAnInsert() {
        for (String saved : new String[]{null, "", "en", "en_US", "EN-gb"})
            assertTrue(AndroidDictionary.covers(saved, "en-GB"));
        assertTrue(AndroidDictionary.covers("no_NO", "nb"));
        assertFalse(AndroidDictionary.covers("el_GR", "en"));
    }
}
