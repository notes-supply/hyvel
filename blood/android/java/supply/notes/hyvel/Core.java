package supply.notes.hyvel;

import android.os.SystemClock;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.function.ToIntFunction;

/** The Blood library. Main thread only, but where it says otherwise. */
final class Core {
    static { System.loadLibrary("hyvel"); }

    /** What `tell` can say. `keyboard/wire.blood` has the numbers. */
    static final int FIELD = 1, SAW = 2, READ = 3, REFUSED = 4, TICK = 5, LEFT = 6, PHONE = 7, SETTINGS = 8, HIDDEN = 9, LOOK = 10, COPYING = 11,
            CLIPBOARD = 12, CLIPS = 13, MANAGER = 15, GIFS = 17, PICTURE = 18, KEYED = 19, WORDS = 20, DICTIONARY = 21,
            HINTS = 22, CHOSEN = 23, BACK = 24, PRESS = 25, FOCUS = 26, PAGE = 27, FILLS = 28, KEPT = 29, TYPED = 30, LOG = 31, TOUCH = 32, SET_UP = 33, SHOWN = 34, SEEN = 35, OWN_GIFS = 36;

    static native long open();
    /** The settings app. It goes through the same doors, with the numbers of `settings/orders.blood` and `screen/wire.blood`. */
    static native long settings();
    /** Frees it. Whoever has its number takes 0 instead, which stands for a keyboard that has ended. */
    static native void close(long host);
    static native void tell(long host, int what, long a, long b, long ms, byte[] text);
    /** Tells the settings app. */
    static void told(long app, int what, long n, byte[] text) { tell(app, what, n, 0, SystemClock.uptimeMillis(), text); }
    static void told(long app, int what, long n, String text) { told(app, what, n, Errands.bytes(text)); }
    /** True if the finger was on a key until now, and not on a button. */
    static native boolean touch(long host, int finger, int phase, float x, float y, long ms);
    /** Reads a little of the swipe under the finger. True while there is more to read. */
    static native boolean ponder(long host, long ms);
    /** How tall it is where there is this much room, in dp. */
    static native float fit(long host, float width, float height);

    // These say how many bytes they have. If that is more than `out` holds, nothing is in it: `all` asks again with more room.

    /** What Blood wants done. */
    static native int orders(long host, long now, ByteBuffer out);
    /** Draws a frame that began at `ms`. `Surface.frame` reads what it says of each layer. */
    static native int draw(long host, long ms, ByteBuffer out);
    /** The marks of one of them, for `Player`. */
    static native int marks(long host, int layer, ByteBuffer out);
    /** What a screen reader can name; `Reader` reads it. */
    static native int nodes(long host, long ms, ByteBuffer out);
    /** What there is to know of the settings app besides its picture. `keys` is the keyboard to try, which wears what the page has, or 0. */
    static native int stage(long app, long keys, long ms, ByteBuffer out);
    /** The words that nobody has measured yet, one to a line, each after its weight. */
    static native int words(long app, ByteBuffer out);

    // And these say text, for `text`. Any thread may call them.

    /** The page to come back to, by name. */
    static native int place(long app, ByteBuffer out);
    /** Packets of Opus, each after its length, as a file for a provider: bytes, not text. `samples` went in, at 16 kHz. */
    static native int ogg(byte[] packets, int samples, ByteBuffer out);
    /** What a file can be called as a dictation model; nothing if it is none. */
    static native int imported(ByteBuffer file, byte[] digest, ByteBuffer out);
    /** The files that the settings need and the APK hasn't, one to a line: its name, size, digest and address. */
    static native int wanted(byte[] settings, ByteBuffer out);
    static native int spend(byte[] what, ByteBuffer out);

    /** All that one of those has to say, from here to the limit: in `room`, or in a larger one that takes its place. */
    static ByteBuffer all(ByteBuffer room, ToIntFunction<ByteBuffer> from) {
        int n = from.applyAsInt(room);
        if (n > room.capacity()) n = from.applyAsInt(room = Surface.room(2 * n));
        room.clear();
        room.limit(n);
        return room;
    }

    static String text(ToIntFunction<ByteBuffer> from) { return StandardCharsets.UTF_8.decode(all(Surface.room(1 << 14), from)).toString(); }

    /** `speech/dot.h`. Any thread. */
    static native boolean quick();
    /** The keyboard's colours: its keys (0), the words in its strip (1), the quieter ones there (2), and what is behind it all (3). */
    static native int ink(long host, int which);

    // The typing models, dictionaries and emoji.

    /** An empty box for typing models. Any thread, and one at a time for each box. */
    static native long models();
    /** A language from its mapped file, for `learn`, or 0. Any thread, and more than one at a time. */
    static native long read(ByteBuffer file);
    /** Adds the language to the box. False if there is none. */
    static native boolean learn(long models, long language);
    /** Unpacks a dictionary, for `convert`, and says how long it is: 0 if it is damaged, more than `out` holds if that is too small. Any thread. */
    static native int unpack(ByteBuffer file, ByteBuffer out);
    /** Hands the box over; to nobody when `host` is 0. */
    static native void equip(long host, long models, long ms);
    /** A box with the emoji of the table for which `drawn` has a "1". Any thread. */
    static native long emoji(byte[] drawn, byte[] table);
    /** Hands the box over, with the emoji used last; to nobody when `host` is 0. */
    static native void stock(long host, long emoji, byte[] recents, long ms);
    /** Answers order 47 with the language's dictionary, a mapped file, or null if there is none. */
    static native void convert(long host, ByteBuffer dictionary, long ms);

    // The typing log. `TypingLog` has its threads.

    /** What was recorded and not stored yet, in a box for `keep`, or 0. */
    static native long take(long host);
    /** How the next touch touches: ten numbers, as `hyvel_feel` in `android/log.blood` has them. */
    static native void feel(long host, float[] how);
    /** Where the log is kept. One thread at a time, as `keep`, `clear`, `look` and `export`. */
    static native long store(byte[] dir, long epoch);
    static native void keep(long store, long batch, long epoch, long room, long wall, long elapsed, byte[] about);
    /** False if anything is left. */
    static native boolean clear(long store, long epoch);
    /** What there is, as `settings.Log`. */
    static native int look(long store, boolean on, long room, ByteBuffer out);
    /** Begins an export of what is stored now, or 0. Any thread may do its steps, one at a time. */
    static native long export(long store, boolean hex, long wall, long elapsed, long offset, byte[] text);
    /** 0 once all of it is in the file `to`, 1 while there is more, 2 if it can't go on. */
    static native int step(long export, int to, long epoch);
    /** What to tell the person of it. `left`: the file is whole (0), was not and is removed again (1), or lies there incomplete (2). */
    static native int end(long export, long epoch, int left, ByteBuffer out);
}
