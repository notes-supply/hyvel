package supply.notes.devkeyboard;

/**
 * A bounded local editor and effect boundary. It has no app editor,
 * clipboard, network, vocabulary or launcher capability. Even custom key
 * actions can only edit this transient text or operate its keyboard.
 */
final class LocalInput implements EffectDispatcher.Editor {
    static final int MAX_QUERY_UNITS = 96;

    interface Host {
        void changed(String query);
        void done();
        /** A batch ended: the session hears the new selection. */
        void edited();
    }

    private final Host host;
    private final int maxUnits;
    private String text = "";
    private String beforeBatch = "";
    private int start, end;
    private int composingStart = -1, composingEnd = -1;
    private boolean closed;
    private boolean done;

    LocalInput(Host host, int maxUnits) {
        this.host = host;
        this.maxUnits = maxUnits;
    }

    void load(String value) {
        if (value.length() > maxUnits)
            throw new IllegalArgumentException("Local text out of bounds");
        text = beforeBatch = value;
        start = end = value.length();
        finishComposing();
    }

    String query() { return text; }
    int selectionStart() { return start; }
    int selectionEnd() { return end; }
    int composingStart() { return composingStart; }
    int composingEnd() { return composingEnd; }
    String beforeCursor() { return text.substring(0, Math.min(start, end)); }
    String afterCursor() { return text.substring(Math.max(start, end)); }

    void clear() {
        if (closed) return;
        boolean changed = !text.isEmpty();
        load("");
        done = false;
        if (changed) host.changed("");
    }

    void dispose() {
        closed = true;
        load("");
        done = false;
    }

    /** This text as an effect list's editor; null once disposed. */
    EffectDispatcher.Editor editor() { return closed ? null : this; }
    boolean closed() { return closed; }

    @Override public void begin() { beforeBatch = text; }

    @Override public void end() {
        if (closed) return;
        host.edited();
        if (!beforeBatch.equals(text)) host.changed(text);
        if (done) {
            done = false;
            host.done();
        }
    }

    @Override public boolean replaceBefore(String expect, String replacement) {
        if (start != end || start < expect.length()
                || !text.regionMatches(start - expect.length(), expect, 0, expect.length())) return false;
        return replace(start - expect.length(), start, replacement, false);
    }

    @Override public boolean commit(String replacement) {
        replace(composingStart < 0 ? Math.min(start, end) : composingStart,
                composingEnd < 0 ? Math.max(start, end) : composingEnd, replacement, false);
        return true;
    }

    @Override public void setComposing(String replacement) {
        replace(composingStart < 0 ? Math.min(start, end) : composingStart,
                composingEnd < 0 ? Math.max(start, end) : composingEnd, replacement, true);
    }

    @Override public boolean resumeComposing(int lo, int hi, String expect) {
        if (composingStart >= 0 || !range(lo, hi) || start != end || end != hi
                || !text.substring(lo, hi).equals(expect)) return false;
        composingStart = lo;
        composingEnd = hi;
        return true;
    }

    @Override public void finishComposing() { composingStart = composingEnd = -1; }

    @Override public void deleteBefore(int utf16) {
        // The native editor owns grapheme segmentation. Apply its UTF-16 span
        // exactly, including an entire tone/ZWJ sequence; never delete a Java char.
        int lo = Math.min(start, end);
        if (utf16 > 0 && utf16 <= lo && boundary(lo - utf16)) {
            text = text.substring(0, lo - utf16) + text.substring(lo);
            start -= utf16;
            end -= utf16;
            finishComposing();
        }
    }

    @Override public void setSelection(int lo, int hi) {
        if (boundary(lo) && boundary(hi)) { start = lo; end = hi; }
    }

    @Override public void key(String key, int meta) {
        if (key.equals("enter") || key.equals("escape")) done = true;
        else if (meta == 0 && key.equals("left") && start == end && start > 0) {
            start = end = text.offsetByCodePoints(start, -1);
        } else if (meta == 0 && key.equals("right") && start == end && end < text.length()) {
            start = end = text.offsetByCodePoints(end, 1);
        } else if (meta == 0 && key.equals("home")) start = end = 0;
        else if (meta == 0 && key.equals("end")) start = end = text.length();
        // A normal backspace arrives as delete_before from the native editor.
        // Raw editor chords, forward-delete and clipboard shortcuts have no
        // external destination here. An empty-line fallback is a no-op.
    }

    @Override public void context(String action) {
        if (action.equals("select_all")) { start = 0; end = text.length(); }
    }

    @Override public void editorAction() { done = true; }

    private boolean replace(int lo, int hi, String replacement, boolean composing) {
        if (!range(lo, hi)) return false;
        String line = replacement.replace('\r', ' ').replace('\n', ' ').replace('\t', ' ');
        if (text.length() - (hi - lo) + line.length() > maxUnits) return false;
        text = text.substring(0, lo) + line + text.substring(hi);
        start = end = lo + line.length();
        composingStart = composing ? lo : -1;
        composingEnd = composing ? end : -1;
        return true;
    }

    private boolean range(int lo, int hi) { return lo <= hi && boundary(lo) && boundary(hi); }

    private boolean boundary(int at) {
        return at >= 0 && at <= text.length() && !(at > 0 && at < text.length()
                && Character.isHighSurrogate(text.charAt(at - 1)) && Character.isLowSurrogate(text.charAt(at)));
    }
}
