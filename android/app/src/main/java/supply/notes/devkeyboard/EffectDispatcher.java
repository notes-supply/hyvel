package supply.notes.devkeyboard;

import android.os.Handler;
import android.os.Looper;
import android.view.KeyEvent;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.LongConsumer;

/**
 * Decodes the core's effect list (see crates/core/src/effect.rs) and routes
 * each effect to a {@link Target}: the keyboard service, or a local keyboard
 * (emoji search, the transcript editor) whose only editor is its own text.
 * One decoder, so both hosts see the same contract and a unit test can
 * exercise every operation against a recording target, checked against the
 * golden file generated from the Rust enum: a new, renamed or unhandled
 * effect fails the build instead of being silently dropped at runtime.
 */
final class EffectDispatcher {
    private EffectDispatcher() {}

    /** Applied to the editor inside one batch edit. */
    static final Set<String> EDIT_OPS = Set.of(
            "commit_text", "set_composing", "finish_composing", "delete_before", "set_selection", "key",
            "context", "editor_action", "replace_before", "resume_composing");

    /** Everything else a host handles. */
    static final Set<String> HOST_OPS = Set.of(
            "read_context", "schedule_timer", "cancel_timer", "redraw", "haptic", "candidates", "suggest", "swipe",
            "swipe_trail", "persist_vocab", "share_word", "notice", "open_settings", "preview_link", "switch_ime", "paste", "app_backspace", "save_clips", "recent_clips",
            "show_panel", "dictation", "status", "voice_record", "voice_pause", "voice_transcribe", "voice_clean", "voice_save",
            "voice_cancel", "voice_insert", "voice_insert_check", "copy_transcript", "session_reset");

    /** Editing operations, applied in one batch per effect list. */
    interface Editor {
        void begin();
        void end();
        /** Guarded: false when the text before the cursor is not `expect` (nothing changed). */
        boolean replaceBefore(String expect, String text);
        /** False when the editor did not accept the call. */
        boolean commit(String text);
        void setComposing(String text);
        boolean resumeComposing(int start, int end, String expect);
        void finishComposing();
        void deleteBefore(int utf16);
        void setSelection(int start, int end);
        /** `key`: wire name (see {@link #keyCode}); `meta`: modifier bits. */
        void key(String key, int meta);
        /** select_all | cut | copy | paste */
        void context(String action);
        void editorAction();
    }

    /** What a host can do; whatever it lacks (a local keyboard has no app, network or clipboard) does nothing. */
    interface Target {
        /** The editor for this list, or null (edits are then dropped and logged). */
        Editor editor();
        default void redraw(boolean layout) {}
        default void readContext() {}
        default void scheduleTimer(long token, long delayMs) {}
        default void cancelTimer(long token) {}
        /** `sound`: also the key click, which follows the phone's touch sounds. */
        default void haptic(String kind, int strength, String style, boolean sound) {}
        default void candidates(JSONArray items, int autocorrect, long strip) {}
        default void suggest(long request) {}
        /** Decode a swipe off the main thread (newest only). */
        default void swipe(long request) {}
        /** Show the swipe trail (and the word so far) while `active`; fade it once not. */
        default void swipeTrail(boolean active, String preview) {}
        default void persistVocab() {}
        default void shareWord(String word, String language) {}
        default void notice(String text) {}
        default void openSettings(String page) {}
        default void previewLink(String url) {}
        default void switchIme() {}
        default void appBackspace() {}
        /** Paste into a raw editor, which has no paste of its own. */
        default void paste() {}
        /** Keep the pinned clips (the core's JSON list; "[]": delete them). */
        default void saveClips(String pinned) {}
        default void recentClips(String recent, long expireMs) {}
        default void showPanel(String panel, JSONObject effect) {}
        /** The dictation draft as its surface presents it; null when there is none. */
        default void dictation(JSONObject view) {}
        default void status(JSONObject status) {}
        /**
         * A dictation effect (`voice_*`, `copy_transcript`), after the batch:
         * `applied` says whether every edit of it reached the editor (an editor
         * existed, no guard rejected, each commit was accepted).
         */
        default void voice(String op, JSONObject effect, boolean applied) {}
        /** The core replaced the session after an internal error. */
        default void sessionReset() {}
        /** A guarded edit found different text; tell the core (after the batch). */
        default void guardedEditRejected() {}
        default void droppedEdit(String op) {}
        default void unknown(String op) {}
        default void malformed(String json, Exception e) {}
    }

    /** The core's timers on the main thread: tokens scheduled, cancelled and fired back. */
    static final class Timers {
        private final Handler main = new Handler(Looper.getMainLooper());
        private final Map<Long, Runnable> pending = new HashMap<>();
        private final LongConsumer fire;

        Timers(LongConsumer fire) { this.fire = fire; }

        void schedule(long token, long delayMs) {
            cancel(token);
            Runnable r = () -> {
                pending.remove(token);
                fire.accept(token);
            };
            pending.put(token, r);
            main.postDelayed(r, delayMs);
        }

        void cancel(long token) {
            Runnable r = pending.remove(token);
            if (r != null) main.removeCallbacks(r);
        }

        void clear() {
            for (Runnable r : pending.values()) main.removeCallbacks(r);
            pending.clear();
        }
    }

    static int keyCode(String key) {
        switch (key) {
            case "left": return KeyEvent.KEYCODE_DPAD_LEFT;
            case "right": return KeyEvent.KEYCODE_DPAD_RIGHT;
            case "up": return KeyEvent.KEYCODE_DPAD_UP;
            case "down": return KeyEvent.KEYCODE_DPAD_DOWN;
            case "home": return KeyEvent.KEYCODE_MOVE_HOME;
            case "end": return KeyEvent.KEYCODE_MOVE_END;
            case "page_up": return KeyEvent.KEYCODE_PAGE_UP;
            case "page_down": return KeyEvent.KEYCODE_PAGE_DOWN;
            case "tab": return KeyEvent.KEYCODE_TAB;
            case "escape": return KeyEvent.KEYCODE_ESCAPE;
            case "enter": return KeyEvent.KEYCODE_ENTER;
            case "del": return KeyEvent.KEYCODE_DEL;
            case "forward_del": return KeyEvent.KEYCODE_FORWARD_DEL;
            default:
                if (key.startsWith("char:") && key.length() == 6) {
                    char c = key.charAt(5);
                    if (c >= '0' && c <= '9') return KeyEvent.KEYCODE_0 + (c - '0');
                    if (c >= 'a' && c <= 'z') return KeyEvent.KEYCODE_A + (c - 'a');
                }
                return KeyEvent.KEYCODE_UNKNOWN;
        }
    }

    /** Apply one effect list. Redraws and context reads run once, after the batch. */
    static void apply(String json, Target t) {
        if (json == null) return;
        JSONArray fx;
        try {
            fx = new JSONArray(json);
        } catch (JSONException e) {
            t.malformed(json, e);
            return;
        }
        java.util.List<Runnable> actions = new java.util.ArrayList<>();
        Editor ed = null;
        boolean batch = false, guardRejected = false, layout = false, pressed = false, readContext = false,
                reset = false;
        // Whether every edit of this list reached the editor and was accepted.
        boolean[] applied = {true};
        try {
            for (int i = 0; i < fx.length(); i++) {
                // One bad effect is reported and skipped; the rest of the batch
                // (timers, redraws) still runs.
                String op = null;
                try {
                    JSONObject e = fx.getJSONObject(i);
                    op = e.getString("op");
                    if (EDIT_OPS.contains(op)) {
                        if (guardRejected) continue;
                        if (ed == null) {
                            ed = t.editor();
                            if (ed == null) {
                                t.droppedEdit(op);
                                applied[0] = false;
                                if (op.equals("resume_composing")) guardRejected = true;
                                continue;
                            }
                            ed.begin();
                            batch = true;
                        }
                        if (op.equals("commit_text")) {
                            if (!ed.commit(e.getString("text"))) applied[0] = false;
                        } else if (!applyEdit(ed, op, e)) {
                            guardRejected = true;
                            applied[0] = false;
                        }
                        continue;
                    }
                    switch (op) {
                        case "redraw":
                            if (e.getBoolean("layout")) layout = true; else pressed = true;
                            break;
                        case "read_context": readContext = true; break;
                        case "schedule_timer": t.scheduleTimer(e.getLong("token"), e.getLong("delay_ms")); break;
                        case "cancel_timer": t.cancelTimer(e.getLong("token")); break;
                        case "haptic": t.haptic(e.getString("kind"), e.getInt("strength"), e.getString("style"), e.optBoolean("sound")); break;
                        case "candidates":
                            t.candidates(e.getJSONArray("items"), e.isNull("autocorrect") ? -1 : e.getInt("autocorrect"),
                                    e.optLong("strip", 0));
                            break;
                        case "suggest": t.suggest(e.getLong("request")); break;
                        case "swipe": t.swipe(e.getLong("request")); break;
                        case "swipe_trail":
                            t.swipeTrail(e.getBoolean("active"), e.isNull("preview") ? null : e.getString("preview"));
                            break;
                        case "persist_vocab": t.persistVocab(); break;
                        case "share_word": {
                            String word = e.getString("word"), language = e.getString("language");
                            actions.add(() -> { if (applied[0]) t.shareWord(word, language); });
                            break;
                        }
                        case "notice": t.notice(e.getString("text")); break;
                        case "open_settings": t.openSettings(e.optString("page")); break;
                        case "preview_link": t.previewLink(e.getString("url")); break;
                        case "switch_ime": t.switchIme(); break;
                        case "save_clips": t.saveClips(e.getString("pinned")); break;
                        case "recent_clips": t.recentClips(e.optString("recent", null), e.optLong("expire_ms", -1)); break;
                        case "show_panel": t.showPanel(e.getString("panel"), e); break;
                        case "dictation": t.dictation(e.isNull("view") ? null : e.getJSONObject("view")); break;
                        case "status": t.status(e.getJSONObject("status")); break;
                        case "voice_record", "voice_pause", "voice_transcribe", "voice_clean", "voice_save", "voice_cancel",
                                "voice_insert", "voice_insert_check", "copy_transcript": {
                            // They may re-enter the core; `applied` is read once the batch has ended.
                            String name = op;
                            actions.add(() -> t.voice(name, e, applied[0]));
                            break;
                        }
                        case "paste": actions.add(t::paste); break;
                        case "app_backspace": actions.add(t::appBackspace); break;

                        case "session_reset": reset = true; t.sessionReset(); break;
                        default: t.unknown(op);
                    }
                } catch (JSONException e) {
                    t.malformed(json, e);
                    // An unreadable edit did not reach the editor; other effects do not edit.
                    if (op == null || EDIT_OPS.contains(op)) applied[0] = false;
                }
            }
        } finally {
            if (batch) ed.end();
        }
        if (layout || reset) t.redraw(true);
        else if (pressed) t.redraw(false);
        if (guardRejected) t.guardedEditRejected();
        else if (readContext) t.readContext();
        // These callbacks re-enter the core and can return another edit list.
        // Finish the outer batch/status first; reset retires its ownership.
        if (!reset) for (Runnable action : actions) action.run();
    }

    /** False when a guarded edit found different text and changed nothing (commits are applied by the caller). */
    private static boolean applyEdit(Editor ed, String op, JSONObject e) throws JSONException {
        switch (op) {
            case "replace_before": return ed.replaceBefore(e.getString("expect"), e.getString("text"));
            case "set_composing": ed.setComposing(e.getString("text")); break;
            case "resume_composing": return ed.resumeComposing(e.getInt("start"), e.getInt("end"), e.getString("expect"));
            case "finish_composing": ed.finishComposing(); break;
            case "delete_before": ed.deleteBefore(e.getInt("utf16")); break;
            case "set_selection": ed.setSelection(e.getInt("start"), e.getInt("end")); break;
            case "key": ed.key(e.getString("key"), e.getInt("meta")); break;
            case "context": ed.context(e.getString("action")); break;
            case "editor_action": ed.editorAction(); break;
            default: throw new JSONException("edit op without a handler: " + op);
        }
        return true;
    }
}
