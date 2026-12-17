package supply.notes.devkeyboard;

import android.text.InputType;
import android.view.inputmethod.EditorInfo;
import org.junit.Test;
import static org.junit.Assert.*;

/** Android field capabilities and privacy requests. */
public class EditorPolicyTest {
    @Test public void wrappingSearchCanSubmitUnlessTheAppReservesEnter() {
        EditorInfo info = new EditorInfo();
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
        info.imeOptions = EditorInfo.IME_ACTION_SEARCH | EditorInfo.IME_FLAG_NO_FULLSCREEN;
        assertEquals(Integer.valueOf(EditorInfo.IME_ACTION_SEARCH), EditorPolicy.enterAction(info));
        assertTrue(EditorPolicy.search(info));
        assertFalse(EditorPolicy.customAction(info));
        info.imeOptions |= EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        assertNull(EditorPolicy.enterAction(info));
        info.imeOptions = EditorInfo.IME_ACTION_NONE;
        assertNull(EditorPolicy.enterAction(info));
        info.imeOptions = EditorInfo.IME_ACTION_UNSPECIFIED;
        assertNull(EditorPolicy.enterAction(info));
        info.imeOptions = EditorInfo.IME_ACTION_SEARCH;
        info.actionLabel = "Publish";
        info.actionId = 381;
        assertEquals(Integer.valueOf(381), EditorPolicy.enterAction(info));
        assertTrue(EditorPolicy.search(info));
        assertTrue(EditorPolicy.customAction(info));
        info.actionId = EditorInfo.IME_ACTION_SEARCH;
        assertTrue(EditorPolicy.search(info));
        assertTrue(EditorPolicy.customAction(info));
        info.imeOptions |= EditorInfo.IME_FLAG_NO_ENTER_ACTION;
        assertNull(EditorPolicy.enterAction(info));
    }

    private static EditorInfo omalauncherBridge() {
        // Pinned upstream KeyboardSink.onCreateInputConnection, not private
        // editor text or a screenshot-derived guess at Android flags.
        EditorInfo info = new EditorInfo();
        info.packageName = "dev.omalauncher";
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        info.initialSelStart = -1; info.initialSelEnd = -1;
        return info;
    }

    private static void assertPassword(EditorInfo info) {
        assertEquals(1, EditorPolicy.kind(info));
        assertTrue(EditorPolicy.privateMode(info));
    }

    /** One terminal bridge is a raw field; the same flags anywhere else stay a password. */
    @Test public void onlyTheTerminalBridgeEscapesThePasswordGuard() {
        EditorInfo info = omalauncherBridge();
        assertEquals(2, EditorPolicy.kind(info));
        assertFalse(EditorPolicy.privateMode(info));
        info.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        assertTrue("an explicit private request still holds", EditorPolicy.privateMode(info));
        for (String pkg : new String[] {"com.example.login", "dev.omalauncher.other", null}) {
            info = omalauncherBridge(); info.packageName = pkg;
            assertPassword(info);
        }
        info = omalauncherBridge(); info.initialSelStart = 0; info.initialSelEnd = 0;
        assertPassword(info); // a real document
        info = omalauncherBridge();
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD;
        assertPassword(info);
    }

    @Test public void genuinePasswordsAndIncognitoKeepTheirGuards() {
        assertEquals(5, EditorPolicy.kind(InputType.TYPE_CLASS_TEXT
                | InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS | InputType.TYPE_TEXT_FLAG_MULTI_LINE));
        for (int variation : new int[] {InputType.TYPE_TEXT_VARIATION_PASSWORD,
                InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD}) {
            EditorInfo info = new EditorInfo();
            info.inputType = InputType.TYPE_CLASS_TEXT | variation;
            assertPassword(info);
        }
        assertEquals(1, EditorPolicy.kind(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_VARIATION_PASSWORD));
        EditorInfo incognito = new EditorInfo();
        incognito.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI;
        incognito.imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        assertTrue(EditorPolicy.privateMode(incognito));
        // A URL field is its own kind (the comma key types /), never a password.
        assertEquals(7, EditorPolicy.kind(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI));
    }
}
