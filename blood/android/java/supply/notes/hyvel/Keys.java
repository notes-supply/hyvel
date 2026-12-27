package supply.notes.hyvel;

import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.Choreographer;
import android.view.KeyEvent;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.SurroundingText;
import android.widget.Toast;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.function.ToIntFunction;

/** One keyboard: its state in Blood, the view it is on, its clock, and the field it writes in. */
abstract class Keys extends Drawn {
    /** How much text on each side of the cursor is asked for. */
    static final int CONTEXT = 1024;
    /** A selection that is longer isn't kept for undo, and nothing is looked for so far from the cursor. */
    private static final int LONGEST = 1 << 13, FAR = 1 << 15;

    private static final byte[] NOTHING = {};

    private ByteBuffer orders = Surface.room(1 << 14);
    private final ToIntFunction<ByteBuffer> ordered = out -> Core.orders(core, SystemClock.uptimeMillis(), out);
    private final Handler clock = new Handler(Looper.getMainLooper());
    private final Runnable tick = () -> { Times.idle(false); if (shown()) { due = true; surface.ask(); } else tell(Core.TICK, 0, 0, ""); };
    private final Choreographer frames = Choreographer.getInstance();
    /** From the start of a frame, in nanoseconds: until then, what is left of it is for things that can wait. */
    private static final long SPARE = 4_000_000;
    private long until, guess;
    private final Runnable ponder = () -> { if (core != 0) ponder(); };
    private final Choreographer.FrameCallback spare = at -> { until = at + SPARE; clock.post(ponder); };
    /** Whether the last batch of edits all went in. */
    boolean went;

    Keys(long core) { this.core = core; }

    @Override void seen(boolean yes) { tell(Core.SEEN, yes ? 1 : 0, 0, ""); }

    @Override String name() { return "Hyvel keyboard"; }
    @Override void press(int id, boolean hold) { tell(Core.PRESS, id, hold ? 1 : 0, ""); }
    @Override void look(int id) { tell(Core.FOCUS, id, 0, ""); }
    @Override void leaf(int id, boolean on) { tell(Core.PAGE, on ? 1 : 0, 0, ""); }
    @Override void back() { tell(Core.BACK, 0, 0, ""); }

    /** Android is done with this keyboard. What other threads still bring for it is dropped. */
    void end() {
        clock.removeCallbacksAndMessages(null);
        frames.removeFrameCallback(spare);
        long gone = core;
        core = 0;
        Core.close(gone);
    }

    /** Reads a guess at a swipe once this frame is handed over, and goes on after the next one. */
    private void ponder() {
        long now = SystemClock.uptimeMillis(), began = Times.begin();
        Times.busy(Times.READS);
        boolean more;
        do more = Core.ponder(core, now); while (more && System.nanoTime() < until);
        Times.busy(Times.ELSE);
        guess += System.nanoTime() - began;
        if (more) frames.postFrameCallback(spare); else { Times.add(Times.GUESS, guess); guess = 0; }
        obey();
        Times.done("reading between frames", began);
    }

    /** Where it writes now, or null. */
    abstract InputConnection field();
    /** Does the field's own action, such as sending. */
    abstract void act();
    /** An order for the app around the keyboard. */
    abstract void host(int what, int amount, String text);

    /** Says what happened, and does what Blood orders for it. */
    void tell(int what, long a, long b, String text) { tell(what, a, b, text.getBytes(StandardCharsets.UTF_8)); }

    void tell(int what, long a, long b, byte[] text) {
        boolean first = !busy;
        long began = first ? Times.begin() : 0;
        if (what == Core.FIELD || what == Core.LEFT) owes = false;
        hear(what, a, b, SystemClock.uptimeMillis(), text);
        obey();
        if (first) Times.done(NEWS[Math.min(what, NEWS.length - 1)], began);
    }

    private void hear(int what, long a, long b, long ms, byte[] text) {
        int was = Times.busy(Times.READS);
        Core.tell(core, what, a, b, ms, text);
        Times.busy(was);
    }

    /** What `tell` tells, for `Times`. */
    private static final String[] NEWS = {"", "a field", "where the cursor is", "the app's text", "a change the app refused", "something due", "leaving the field", "the phone's looks", "the settings", "hiding",
            "the clock", "a copy", "the clipboard", "the kept copies", "an address", "the password manager", "", "GIPHY's answer", "a picture", "the GIPHY key", "your words", "Android's dictionary",
            "dictation's words", "a menu", "Back", "a screen reader", "a screen reader", "a screen reader", "autofill", "your words", "a real keyboard", "the typing log", "learned touch", "dictation's setup", "appearing", "appearing", "the GIFs", "dictation"};


    /** The same from another thread. */
    void later(int what, long a, long b, String text) { later(() -> tell(what, a, b, text)); }
    void later(Runnable what) { clock.post(() -> { if (core != 0) what.run(); }); }

    /** Words for the person that no part of Blood can know of. */
    void sayLater(String text) { clock.post(() -> { if (surface != null) Toast.makeText(surface.getContext(), text, Toast.LENGTH_LONG).show(); }); }

    // Two numbers, and two texts, as `wire.blood` reads them.

    static long pair(int a, int b) { return (long) a << 32 | b & 0xFFFFFFFFL; }

    /** Null when the app won't say. */
    static SurroundingText around(InputConnection ic) { return ic == null ? null : placed(ic, CONTEXT, CONTEXT); }

    /** The same with its place in the whole text, or null. Web pages and some apps leave that out here, but tell it with all of their text. */
    private static SurroundingText placed(InputConnection ic, int before, int after) {
        SurroundingText t = around(ic, before, after);
        if (t == null || t.getOffset() >= 0) return t == null || t.getSelectionStart() < 0 || t.getSelectionEnd() < 0 ? null : t;
        long began = System.nanoTime();
        ExtractedText all = ic.getExtractedText(new ExtractedTextRequest(), 0);
        Times.add(Times.APP, System.nanoTime() - began);
        if (all == null || all.text == null || all.startOffset < 0) return null;
        int length = all.text.length(), a = Math.min(all.selectionStart, all.selectionEnd), b = Math.max(all.selectionStart, all.selectionEnd);
        if (a < 0 || b > length) return null;
        int from = Math.max(0, a - before), to = Math.min(length, b + after);
        // Not in the middle of an emoji.
        if (from > 0 && from < a && Character.isLowSurrogate(all.text.charAt(from))) from++;
        if (to < length && to > b && Character.isLowSurrogate(all.text.charAt(to))) to--;
        return new SurroundingText(all.text.subSequence(from, to), a - from, b - from, all.startOffset + from);
    }

    /** So many characters before and after the cursor. All of us waits until the app answers. */
    private static SurroundingText around(InputConnection ic, int before, int after) {
        long began = System.nanoTime();
        int was = Times.busy(Times.ASKS);
        SurroundingText t = ic.getSurroundingText(before, after, 0);
        Times.busy(was);
        Times.add(Times.APP, System.nanoTime() - began);
        return t;
    }

    static long at(SurroundingText t) { return pair(t.getOffset() + t.getSelectionStart(), t.getOffset() + t.getSelectionEnd()); }

    /** What is before the cursor, after it and selected, as `report` in `wire.blood` reads it. */
    static String text(SurroundingText t) {
        int a = Math.min(t.getSelectionStart(), t.getSelectionEnd()), b = Math.max(t.getSelectionStart(), t.getSelectionEnd());
        return t.getText().subSequence(0, a) + "\0" + t.getText().subSequence(b, t.getText().length()) + "\0" + (b - a > LONGEST ? "" : t.getText().subSequence(a, b));
    }

    /** Its bits: nothing follows, and the selection is all there. An emoji that would be cut in two is left out, so there may be more after one less. */
    static int bits(SurroundingText t) {
        int a = Math.min(t.getSelectionStart(), t.getSelectionEnd()), b = Math.max(t.getSelectionStart(), t.getSelectionEnd());
        return (t.getText().length() - b < CONTEXT - 1 ? 1 : 0) | (b - a > LONGEST ? 0 : 2);
    }

    private boolean busy;

    /** Does everything Blood ordered, and what it orders in answer to that. The numbers are `wire.blood`'s. */
    @Override void obey() {
        // Doing an order can say something, which orders more: the loop that is running does that too.
        if (busy) return;
        busy = true;
        while (batch()) {}
        busy = false;
    }

    /** False when there was nothing to do. */
    private boolean batch() {
        orders = Core.all(orders, ordered);
        if (!orders.hasRemaining()) return false;
        InputConnection ic = field();
        int refused = 0;
        // The app hears of a batch only when there is something to change: most orders come with a frame, and are no business of its.
        boolean read = false, act = false, edits = false;
        went = ic != null;
        while (orders.hasRemaining()) {
            int what = orders.getInt(), amount = orders.getInt();
            String text = Surface.text(orders);
            Times.busy(what < 10 ? Times.TELLS : what);
            if (what == 8) act = refused == 0;
            else if (what == 10) read = true;
            // The first edit that finds other text stops the rest of its batch.
            else if (what < 10) {
                if (ic == null || refused != 0) continue;
                // This calls the app, so only an edit may do it, or every frame would wake the app too.
                if (!edits) ic.beginBatchEdit();
                edits = true;
                if (!edit(ic, what, amount, text)) { refused = what; went = false; }
            }
            else if (what == 21) { if (surface != null) { surface.ask(); surface.reader.changed(); } }
            else if (what == 39) { if (surface != null && surface.reader.listens()) surface.announceForAccessibility(text); }
            else if (what == 22) wake(amount);
            else if (what == 60) frames.postFrameCallback(spare);
            else if (what == 23) { if (surface != null) surface.requestLayout(); }
            else host(what, amount, text);
        }
        Times.busy(Times.TELLS);
        if (edits) ic.endBatchEdit();
        // Some apps let go of the composing word only when the batch ends.
        if (act) act();
        Times.busy(Times.ELSE);
        if (refused != 0) hear(Core.REFUSED, refused == 5 ? 1 : 0, 0, SystemClock.uptimeMillis(), NOTHING);
        else if (read) {
            owes = true;
            if (surface == null || !surface.swipes()) read();
        }
        return true;
    }

    /** Blood wants the app's text. Asking for it takes a frame or two, and nobody needs it before a swipe is over. */
    boolean owes;

    @Override void read() {
        if (!owes) return;
        owes = false;
        SurroundingText t = around(field());
        if (t != null) hear(Core.READ, at(t), bits(t), SystemClock.uptimeMillis(), text(t).getBytes(StandardCharsets.UTF_8));
        // What that leads to is a batch of its own: if the app refuses it, a swipe that comes next must not go with it.
        obey();
    }

    private boolean shown() { return surface != null && surface.isShown(); }

    /** On the screen, the next frame does what is due. Off it there are none, and nothing there is in a hurry. */
    private void wake(int wait) {
        clock.removeCallbacks(tick);
        if (!shown()) clock.postDelayed(tick, Math.max(wait, 16));
        else if (wait > 0) clock.postDelayed(tick, wait);
        else { due = true; surface.ask(); }
    }

    @Override void tick(long ms) {
        if (!due) return;
        due = false;
        hear(Core.TICK, 0, 0, ms, NOTHING);
        obey();
    }

    /** Whether the app has this text there. It may be far from the cursor, and an app only tells what is around that. */
    private static boolean stands(InputConnection ic, int from, String name) {
        SurroundingText t = placed(ic, name.length(), name.length());
        if (t == null || from < 0) return false;
        int first = t.getOffset(), to = from + name.length();
        if (from < first || to > first + t.getText().length()) {
            int a = first + Math.min(t.getSelectionStart(), t.getSelectionEnd()), b = first + Math.max(t.getSelectionStart(), t.getSelectionEnd());
            if (a - from > FAR || to - b > FAR) return false;
            t = placed(ic, Math.max(a - from, 0), Math.max(to - b, 0));
            if (t == null || from < t.getOffset()) return false;
        }
        return t.getText().toString().startsWith(name, from - t.getOffset());
    }

    /** False if the text it names isn't there. Then nothing has changed. */
    private boolean edit(InputConnection ic, int what, int amount, String text) {
        int cut = text.indexOf('\0');
        String first = cut < 0 ? text : text.substring(0, cut), second = cut < 0 ? "" : text.substring(cut + 1);
        switch (what) {
            case 1 -> went &= ic.commitText(text, 1);
            case 2 -> ic.setComposingText(text, 1);
            case 3 -> ic.finishComposingText();
            case 4 -> {
                // One question for both what is before the cursor and what is selected: the app may take a frame's time for each.
                SurroundingText t = around(ic, first.length(), 0);
                if (t == null || t.getSelectionStart() < 0 || t.getSelectionStart() != t.getSelectionEnd()) return false;
                if (!first.contentEquals(t.getText().subSequence(0, t.getSelectionEnd()))) return false;
                ic.deleteSurroundingText(first.length(), 0);
                if (!second.isEmpty()) ic.commitText(second, 1);
            }
            case 5 -> {
                SurroundingText t = placed(ic, first.length(), Math.max(1, second.length()));
                if (t == null || t.getSelectionStart() != t.getSelectionEnd()) return false;
                int end = t.getSelectionEnd();
                String before = t.getText().subSequence(0, end).toString(), after = t.getText().subSequence(end, t.getText().length()).toString();
                if (t.getOffset() + end != amount + first.length() || !before.endsWith(first) || !after.equals(second)) return false;
                return ic.setComposingRegion(amount, amount + first.length());
            }
            case 6 -> {
                int end = second.indexOf('\0');
                String before = second.substring(0, end), name = before + second.substring(end + 1);
                int to = Integer.parseInt(first);
                if (!name.isEmpty() && !stands(ic, amount - before.length(), name)) return false;
                ic.setSelection(amount, to);
                // What comes next goes in there, so it must be true.
                SurroundingText t = placed(ic, 0, 0);
                return t != null && at(t) == pair(amount, to);
            }
            case 7 -> {
                int bits = amount >> 16, meta = 0;
                if ((bits & 1) != 0) meta |= KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_LEFT_ON;
                if ((bits & 2) != 0) meta |= KeyEvent.META_CTRL_ON | KeyEvent.META_CTRL_LEFT_ON;
                if ((bits & 4) != 0) meta |= KeyEvent.META_ALT_ON | KeyEvent.META_ALT_LEFT_ON;
                int flags = KeyEvent.FLAG_SOFT_KEYBOARD | KeyEvent.FLAG_KEEP_TOUCH_MODE;
                long now = SystemClock.uptimeMillis();
                for (int action : new int[] {KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP}) ic.sendKeyEvent(new KeyEvent(now, now, action, amount & 0xFFFF, 0, meta, -1, 0, flags));
            }
            case 9 -> ic.performContextMenuAction(new int[] {android.R.id.selectAll, android.R.id.cut, android.R.id.copy, android.R.id.paste}[amount]);
            default -> throw new IllegalStateException("edit " + what);
        }
        return true;
    }
}
