package supply.notes.devkeyboard;

import android.text.InputType;
import android.view.inputmethod.EditorInfo;

/** Field capabilities, independent of the editor's ability to return text. */
final class EditorPolicy {
    private EditorPolicy() {}

    /** The command assigned to Enter, or null when the editor wants a return key. */
    static Integer enterAction(EditorInfo info) {
        if (info == null || (info.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) != 0) return null;
        if (customAction(info)) return info.actionId;
        int action = info.imeOptions & EditorInfo.IME_MASK_ACTION;
        return action == EditorInfo.IME_ACTION_NONE || action == EditorInfo.IME_ACTION_UNSPECIFIED ? null : action;
    }

    static boolean search(EditorInfo info) {
        return (info.imeOptions & EditorInfo.IME_MASK_ACTION) == EditorInfo.IME_ACTION_SEARCH;
    }

    static boolean customAction(EditorInfo info) {
        return info.actionLabel != null && info.actionLabel.length() > 0;
    }

    static int kind(EditorInfo info) {
        return omalauncherRawBridge(info) ? 2 : kind(info.inputType);
    }

    /**
     * Omalauncher's KeyboardSink is a non-document BaseInputConnection: it
     * sends commits/keys into Linux, and deliberately uses visible-password
     * flags to avoid corrections. This is not an app-wide password exception.
     * Match its package, flags and absent document selection together.
     */
    private static boolean omalauncherRawBridge(EditorInfo info) {
        int type = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        int options = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        return "dev.omalauncher".equals(info.packageName) && info.inputType == type
                && (info.imeOptions & ~EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) == options
                && info.initialSelStart < 0 && info.initialSelEnd < 0;
    }

    static int kind(int inputType) {
        int cls = inputType & InputType.TYPE_MASK_CLASS;
        int variation = inputType & InputType.TYPE_MASK_VARIATION;
        if (cls == InputType.TYPE_NULL) return 2;
        if (cls == InputType.TYPE_CLASS_TEXT && (variation == InputType.TYPE_TEXT_VARIATION_PASSWORD
                || variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                || variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)
                || cls == InputType.TYPE_CLASS_NUMBER && variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD)
            return 1;
        if (cls != InputType.TYPE_CLASS_TEXT) return 4;
        // Addresses, filters and fields asking for no suggestions: words are
        // suggested but never corrected, learned or recorded (the core's
        // `EditorKind::Email`, `Url` and `Address`; the comma key of an
        // e-mail field types @, of a URL field /).
        if (variation == InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
                || variation == InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS) return 6;
        if (variation == InputType.TYPE_TEXT_VARIATION_URI) return 7;
        if (variation == InputType.TYPE_TEXT_VARIATION_FILTER
                || variation == InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS
                || (inputType & InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS) != 0) return 5;
        return 0;
    }

    static boolean privateMode(EditorInfo info) {
        return kind(info) == 1 || (info.imeOptions & EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) != 0;
    }
}
