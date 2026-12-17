package supply.notes.devkeyboard;

import android.content.Context;

/** A private native keyboard session whose only editor is bounded local text. */
final class LocalKeyboard implements KeyboardView.Host, EffectDispatcher.Target, LocalInput.Host {
    interface Listener {
        void changed(String query);
        void done();
        default void selected(int at) {}
    }
    interface EmojiListener extends Listener {
        void deleteInApp();
    }

    private final EffectDispatcher.Timers timers = new EffectDispatcher.Timers(token -> {
        if (this.handle != 0 && !this.paused) session("timer", "token", token);
    });
    private final KeyboardView view;
    private final LocalInput input;
    private final Listener listener;
    private final boolean liftToType;
    private final Haptics tactile;
    private long handle;
    private int dispatchDepth;
    private boolean edited, reset, done, draining, paused;

    LocalKeyboard(Context context, Theme theme, String settingsJson,
            boolean liftToType, Listener listener) {
        this(context, theme, settingsJson, liftToType, listener, LocalInput.MAX_QUERY_UNITS, false);
    }
    LocalKeyboard(Context context, Theme theme, String settingsJson,
            boolean liftToType, Listener listener, int maxUnits, boolean multiline) {
        this.listener = listener;
        tactile = new Haptics(context);
        this.liftToType = liftToType;
        input = new LocalInput(this, maxUnits, multiline);
        handle = NativeCore.create(settingsJson, listener instanceof EmojiListener);
        view = new KeyboardView(context, this, theme);
        restart();
    }

    KeyboardView view() { return view; }
    String query() { return input.query(); }
    int cursor() { return input.selectionEnd(); }
    void load(String text) { input.load(text); restart(); }
    void select(int at) {
        if (handle == 0) return;
        session("cancel_all");
        input.finishComposing();
        input.setSelection(at, at);
        session("update_selection", "sel_start", at, "sel_end", at, "cand_start", -1, "cand_end", -1);
        readContext();
    }

    void clear() {
        if (handle == 0) return;
        timers.clear();
        session("cancel_all");
        input.clear();
        view.resetAccessibilityContext();
        restart();
    }

    /** Hide the keys without recreating their native session or transient query. */
    void pause() {
        if (handle == 0 || paused) return;
        paused = true;
        done = false;
        view.setTouchable(false);
        timers.clear();
        session("cancel_all");
        view.resetAccessibilityContext();
    }

    void resume() {
        if (handle == 0 || !paused) return;
        paused = false;
        view.setTouchable(true);
    }

    /** Physical key input, when the IME's panel explicitly owns the query. */
    void type(String text) {
        if (handle != 0 && text != null && !text.isEmpty()) {
            session("insert_text", "text", text, "origin", "typing");
        }
    }

    void backspace() { if (handle != 0) session("toolbar", "action", "backspace"); }

    void navigate(String key) {
        if (handle == 0) return;
        input.key(key, 0);
        select(input.selectionEnd());
        if (handle != 0) listener.selected(input.selectionEnd());
    }

    /** No pending hold/repeat, native session or query survives panel retirement. */
    void dispose() {
        timers.clear();
        input.dispose();
        view.resetAccessibilityContext();
        view.setTouchable(false);
        long retired = handle;
        handle = 0;
        edited = reset = done = false;
        if (retired != 0) NativeCore.destroy(retired);
    }

    private void restart() {
        if (handle == 0) return;
        // Only the emoji picker gives its main Backspace an app destination.
        // Previews and transcript edits use the ordinary local text editor.
        int kind = listener instanceof EmojiListener ? 8 : 3;
        session("start_input", "kind", kind, "multiline", false, "enter_action", true, "private", true,
                "search", false, "sel_start", input.selectionStart(), "sel_end", input.selectionEnd(),
                "before", input.beforeCursor(), "after", input.afterCursor(), "restarting", false);
    }

    @Override public long handle() { return handle; }
    @Override public boolean liftToType() { return liftToType; }

    @Override public void applyEffects(String effects) {
        if (handle == 0) return;
        dispatchDepth++;
        try { if (!input.closed()) EffectDispatcher.apply(effects, this); }
        finally { dispatchDepth--; }
        if (dispatchDepth != 0 || draining) return;
        draining = true;
        try {
            if (reset) {
                reset = edited = done = false;
                timers.clear();
                input.clear();
                view.resetAccessibilityContext();
                restart();
                view.overlayChanged();
            }
            if (edited && handle != 0) {
                edited = false;
                session("update_selection", "sel_start", input.selectionStart(), "sel_end", input.selectionEnd(),
                        "cand_start", input.composingStart(), "cand_end", input.composingEnd());
                readContext();
            }
        } finally { draining = false; }
        if (handle != 0 && !paused) listener.selected(input.selectionEnd());
        // A listener can remove/dispose this keyboard. Defer that until the
        // complete native effect batch and editor acknowledgements have ended.
        if (done && handle != 0 && !paused) {
            done = false;
            listener.done();
        }
    }

    @Override public void changed(String query) { if (handle != 0) listener.changed(query); }
    @Override public void done() {
        if (handle == 0 || paused) return;
        if (dispatchDepth != 0 || draining) done = true;
        else listener.done();
    }
    @Override public void edited() { edited = true; }

    @Override public void redraw(boolean layout) {
        if (handle == 0) return;
        if (layout) view.refreshSnapshot();
        else view.refreshPressed();
    }

    @Override public void readContext() {
        if (handle != 0) session("provide_context", "sel_start", input.selectionStart(),
                "sel_end", input.selectionEnd(), "before", input.beforeCursor(), "after", input.afterCursor());
    }

    @Override public EffectDispatcher.Editor editor() { return input.editor(); }

    @Override public void appBackspace() {
        if (handle != 0 && !paused && listener instanceof EmojiListener emoji) emoji.deleteInApp();
    }

    @Override public void scheduleTimer(long token, long delayMs) {
        if (handle != 0 && !paused) timers.schedule(token, delayMs);
    }

    @Override public void cancelTimer(long token) { timers.cancel(token); }

    @Override public void haptic(String kind, int strength, String style, boolean sound) {
        if (handle != 0 && !paused) tactile.play(view, kind, strength, style, sound);
    }

    @Override public void sessionReset() { reset = true; }
    @Override public void guardedEditRejected() {
        if (handle != 0) session("guarded_edit_rejected");
    }
}
