package supply.notes.devkeyboard;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * The entire Rust/Java boundary (crates/android/src/lib.rs). What the host
 * tells a session is one JSON command ({@link #call}: an op and its named
 * arguments) answered by the session's effect list (see
 * crates/core/src/effect.rs and the golden protocol file the unit tests
 * check), which {@link EffectDispatcher} applies. What the host asks is one
 * JSON question ({@link #ask}, {@link #read}). Only touch, drawing, the
 * worker lanes and byte streams have entries of their own. Session calls
 * happen on the main thread; compute, model loading and bodies on workers.
 */
final class NativeCore {
    static final int PROTOCOL_VERSION = 42;

    static {
        System.loadLibrary("keyboardcore");
    }

    private NativeCore() {}

    /** Session command `op` with its arguments as name/value pairs (and the session clock's time): effects. */
    static String call(long handle, String op, Object... args) {
        return handle == 0 ? "[]" : session(handle, json(op, true, args));
    }

    /** Question `op`'s JSON answer; {@code {"ok":false,"error"}} when it cannot be read. */
    static JSONObject ask(String op, Object... args) {
        try {
            return new JSONObject(query(json(op, false, args)));
        } catch (JSONException e) {
            try {
                return new JSONObject().put("ok", false).put("error", "internal error");
            } catch (JSONException unreachable) {
                return new JSONObject();
            }
        }
    }

    /** Question `op`'s text answer (export_vocab, voice_snapshot, settings_carry_over, emoji_recent_merge). */
    static String read(String op, Object... args) {
        return query(json(op, false, args));
    }

    private static String json(String op, boolean timed, Object[] args) {
        JSONObject o = new JSONObject();
        try {
            o.put("op", op);
            if (timed) o.put("time", SessionClock.now());
            for (int i = 0; i + 1 < args.length; i += 2) {
                Object v = args[i + 1];
                o.put((String) args[i], v == null ? JSONObject.NULL : v instanceof String s ? wellFormed(s) : v);
            }
        } catch (JSONException e) {
            throw new IllegalArgumentException(op, e);
        }
        return o.toString();
    }

    /** Lone surrogates (text cut mid-pair) become U+FFFD, so the rest of the command decodes intact. */
    static String wellFormed(String s) {
        StringBuilder b = null;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (Character.isHighSurrogate(c) && i + 1 < s.length() && Character.isLowSurrogate(s.charAt(i + 1))) {
                if (b != null) b.append(c).append(s.charAt(i + 1));
                i++;
                continue;
            }
            boolean lone = Character.isSurrogate(c);
            if (lone && b == null) b = new StringBuilder(s.length()).append(s, 0, i);
            if (b != null) b.append(lone ? '�' : c);
        }
        return b == null ? s : b.toString();
    }

    static native int protocolVersion();

    // Session lifecycle. `handle` is an opaque id owned by its host; calls
    // with a destroyed id are no-ops (workers keep the session alive while running).
    static native long create(String settings, boolean emojiSearch);
    static native void destroy(long handle);
    private static native String session(long handle, String command);
    private static native String query(String question);

    /**
     * One whole MotionEvent (masked `action`), packed by {@link MotionPacker}:
     * `pointers` × `perPointer` samples of {@link MotionPacker#STRIDE} floats.
     * Down/up act on the pointer at `actionIndex`; moves on every pointer.
     * `historyDropped`: batched samples per pointer left out (beyond the bound).
     */
    static native String motion(long handle, int action, int actionIndex, int boundsGen, long timeMs, int deviceId,
            float[] packed, int pointers, int perPointer, int historyDropped);

    // Drawing: the keys' height for the screen (smallest width, orientation),
    // the snapshot, pressed keys and hit-testing for accessibility.
    static native int measure(long handle, int widthPx, int smallestWidthDp, boolean landscape, float density);
    static native String snapshot(long handle);
    static native int[] pressedKeys(long handle);
    static native int keyAt(long handle, float x, float y);

    /** Worker: a suggestion request or (`swipe`) a swipe's words; true when parked for the `ready` command. */
    static native boolean compute(long handle, boolean swipe, long request);

    // Dictation bodies (workers): null with an IllegalArgumentException on
    // bad settings. `voiceParse`: the transcription's answer (`original`
    // null) or the cleanup's of `original`, {"ok","text"} or {"ok":false,"error"}.
    static native int voiceSplit(short[] pcm, int start, int end);
    static native byte[] voiceBody(String settings, String boundary, short[] pcm);
    static native byte[] voiceCleanBody(String settings, String text, String context);
    static native String voiceParse(int status, byte[] body, String original, String context);


    /** IO only: apply a previewed import; `writer.save` persists before publication ({"ok"} or {"ok":false,"error"}). */
    static native String applyVocabImport(String json, String revision, VocabFiles writer);

    // Personal dataset (opt-in; see DatasetRecorder). JSON lines every
    // session released for `epoch` since the last drain (destroyed sessions
    // included), or null; the storage worker. The export's reading view
    // (exporter thread; one at a time): begin, feed every segment, finish.
    static native byte[] datasetDrain(long epoch);
    static native void datasetReadingBegin();
    static native void datasetReadingFeed(byte[] chunk, int len, boolean segmentEnd);
    static native byte[] datasetReadingFinish();
    // "Export for hex" (exporter thread; one at a time): begin with the
    // phone's UTC offset, feed every segment (the converted lines come
    // back), finish with this app's version (the rest; `#name` lines start
    // each file).
    static native void hexExportBegin(int utcOffsetMinutes);
    static native byte[] hexExportFeed(byte[] chunk, int len, boolean segmentEnd);
    static native byte[] hexExportFinish(String appVersion);

    // Emoji catalogue (emoji worker): `{"ok","id","sequences":[…]}`, then one
    // glyph-mask entry per sequence, which retires `id`:
    // `{"ok","id","entries":[{"e","n","sv","b"}],"categories":[{"name","entries"}]}`.
    static native String emojiLoad(byte[] tsv);
    static native String emojiFilter(long id, boolean[] supported);
}
