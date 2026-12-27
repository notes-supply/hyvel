package supply.notes.hyvel;

import android.app.KeyguardManager;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.PersistableBundle;
import android.os.SystemClock;
import android.provider.Settings;

import java.io.IOException;

/** The clipboard, the lock and the two sealed lists. Text is only read when Blood asks, and it says for what. */
final class Clips extends BroadcastReceiver implements ClipboardManager.OnPrimaryClipChangedListener {
    /** Marks Hyvel's own copies, so that they never come back as something to keep. The clipboard outlives an update, so the name stays. */
    static final String OWN = "supply.notes.devkeyboard.extra.OWN_COPY", SENSITIVE = "android.content.extra.IS_SENSITIVE";
    private static final String[] SLOTS = {"pins", "recents"};
    /** As in `WANTS` in `wire.blood`. */
    private static final int SECRET = 1, OWNED = 2, SHARE = 3, NOW = 4, PASTE = 5, LONGEST = 10_000;
    /** `HOUR` in `clips.blood`: not even a link that is older is offered. */
    private static final long FRESH = 3_600_000;

    private final Context c;
    private final Keys keys;
    private final Vault vault;
    private final ClipboardManager board;
    private final KeyguardManager guard;
    /** When the copy was made that Blood heard of last. */
    private volatile long heard;
    /** Whatever was copied before that isn't to be shown, which the locked phone doesn't tell of yet. */
    private boolean hides;
    /** And when those were that it said not to offer again, or not to show. The keyboard may start anew while they are on the clipboard. */
    private static final String[] MARKS = {"used", "hidden"};
    private final android.content.SharedPreferences marks;

    Clips(Context c, Keys keys) {
        this.c = c;
        this.keys = keys;
        vault = new Vault(c);
        board = c.getSystemService(ClipboardManager.class);
        marks = c.getSharedPreferences("clipboard", Context.MODE_PRIVATE);
        guard = c.getSystemService(KeyguardManager.class);
        IntentFilter events = new IntentFilter(Intent.ACTION_SCREEN_OFF);
        for (String other : new String[] {Intent.ACTION_SCREEN_ON, Intent.ACTION_USER_PRESENT, Intent.ACTION_TIME_CHANGED}) events.addAction(other);
        c.registerReceiver(this, events);
        board.addPrimaryClipChangedListener(this);
        KeyboardService.DISK.execute(() -> {
            String pins = open(0), recents = open(1);
            keys.later(Core.CLIPS, pins == null ? 0 : 1, 0, (pins == null ? "" : pins) + '\0' + (recents == null ? "[]" : recents));
        });
    }

    void close() {
        c.unregisterReceiver(this);
        board.removePrimaryClipChangedListener(this);
    }

    /** Null when it can't be opened now; that says nothing about what is in it. */
    private String open(int slot) {
        try { return vault.text(SLOTS[slot], "", "[]"); } catch (IOException e) { return null; }
    }

    void seal(int slot, String list) {
        KeyboardService.DISK.execute(() -> {
            try { vault.write(SLOTS[slot], "", list); }
            // Pins stay as they were. Recent copies must never be older than what the person sees.
            catch (IOException e) { if (slot == 1) wipe(slot); }
        });
    }

    void wipe(int slot) { KeyboardService.DISK.execute(() -> { try { vault.drop(SLOTS[slot]); } catch (IOException e) { /* The next change tries again. */ } }); }

    /** Tells the clocks, whether anyone may be looking and whether there is anything to paste. The screen goes off before the lock closes. */
    void look(boolean off) {
        boolean locked = (off || guard.isDeviceLocked() || guard.isKeyguardLocked()) && guard.isDeviceSecure();
        int boot = Settings.Global.getInt(c.getContentResolver(), Settings.Global.BOOT_COUNT, -1);
        keys.tell(Core.LOOK, System.currentTimeMillis(), boot + 1L << 2 | (board.hasPrimaryClip() ? 0 : 2) | (locked ? 1 : 0), Long.toString(SystemClock.elapsedRealtime()));
    }

    @Override public void onReceive(Context c, Intent i) { look(Intent.ACTION_SCREEN_OFF.equals(i.getAction())); }

    private static int source(ClipDescription d) {
        PersistableBundle extras = d == null ? null : d.getExtras();
        return extras == null ? 0 : extras.getBoolean(OWN) ? OWNED : extras.getBoolean(SENSITIVE) ? SECRET : 0;
    }

    @Override public void onPrimaryClipChanged() {
        look(false);
        ClipDescription d = board.getPrimaryClipDescription();
        heard = d == null ? 0 : d.getTimestamp();
        hides = false;
        keys.tell(Core.COPYING, source(d), 0, "");
    }

    /** As `Mark` in `clips.blood`. */
    void mark(int what) { if (heard == 0) hides |= what == 1; else marks.edit().putLong(MARKS[what], heard).apply(); }

    private boolean is(int what, long made) { return made != 0 && marks.getLong(MARKS[what], 0) == made; }

    /** Android tells of a copy only while the keyboard runs, which it doesn't right after an update or when a video needs its memory. */
    void missed() {
        // Nobody waits for the clipboard, and what was kept is read before.
        KeyboardService.DISK.execute(() -> {
            long last = heard;
            ClipDescription d = board.getPrimaryClipDescription();
            if (d == null || d.getTimestamp() == last) return;
            long made = d.getTimestamp(), age = System.currentTimeMillis() - made;
            keys.later(() -> {
                // Something newer was copied in the meantime.
                if (heard != last) return;
                heard = made;
                if (hides) mark(1);
                hides = false;
                if (age >= 0 && age < FRESH && !is(0, made) && !is(1, made)) keys.tell(Core.COPYING, source(d), age, "");
            });
        });
    }

    /** What is on the clipboard now, if it is still what `want` was allowed for. */
    void read(int want) {
        String text = "";
        boolean secret = false;
        try {
            ClipData clip = board.getPrimaryClip();
            if (clip != null && clip.getItemCount() > 0) {
                int source = source(clip.getDescription());
                // Someone who asks for a link or a paste means whatever is there.
                boolean mine = want < SHARE ? source == want : want != NOW || source == 0 && !hides && !is(1, clip.getDescription().getTimestamp());
                secret = source == SECRET;
                ClipData.Item item = clip.getItemAt(0);
                CharSequence words = item.getText();
                String scheme = item.getUri() == null ? null : item.getUri().getScheme();
                // Some apps copy a link as an address and not as text. Only a paste may turn anything else, such as a file's address, into text.
                if (words == null && ("https".equals(scheme) || "http".equals(scheme))) words = item.getUri().toString();
                else if (want == PASTE) words = item.coerceToText(c);
                if (mine && words != null && (want == PASTE || words.length() <= LONGEST)) text = words.toString();
            }
        } catch (SecurityException denied) { /* Then there is nothing. */ }
        keys.tell(Core.CLIPBOARD, want, secret ? 1 : 0, text);
    }

    /** With one of the two marks above on it, or without. */
    static void copy(Context c, String label, String text, String mark, boolean on) {
        ClipData clip = ClipData.newPlainText(label, text);
        PersistableBundle marks = new PersistableBundle();
        marks.putBoolean(mark, on);
        clip.getDescription().setExtras(marks);
        c.getSystemService(ClipboardManager.class).setPrimaryClip(clip);
    }
}
