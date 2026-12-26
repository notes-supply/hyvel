package supply.notes.hyvel;

import android.content.ContentValues;
import android.content.Context;
import android.database.ContentObserver;
import android.database.Cursor;
import android.os.Handler;
import android.os.Looper;
import android.provider.UserDictionary.Words;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicInteger;

/** The person's words: the file Hyvel keeps them in, and Android's own dictionary, which an enabled keyboard may read. And where they land on the keys. */
final class Lexicon extends ContentObserver {
    private final Context c;
    private final Keys keys;

    Lexicon(Context c, Keys keys) {
        super(new Handler(Looper.getMainLooper()));
        this.c = c;
        this.keys = keys;
        try { c.getContentResolver().registerContentObserver(Words.CONTENT_URI, true, this); }
        catch (RuntimeException e) { /* Some phones have none. */ }
    }

    void close() { c.getContentResolver().unregisterContentObserver(this); }

    static File file(Context c) { return new File(c.getFilesDir(), "personal-vocab.json"); }

    /** How often the settings app wrote the words, and what that was when the keyboard last read them. */
    static final AtomicInteger EDITION = new AtomicInteger();
    private int known;

    /** Hyvel's own words, also after the settings app changed them. */
    void read() {
        KeyboardService.DISK.execute(() -> {
            String words = Errands.read(file(c));
            int edition = EDITION.get();
            keys.later(() -> { known = edition; keys.tell(Core.WORDS, 0, 0, words); });
        });
        readTouch();
    }

    void keep(String json) {
        int from = known;
        KeyboardService.DISK.execute(() -> {
            // Someone else wrote them since: the keyboard is about to hear of it, and keeps them again then.
            if (EDITION.get() != from) return;
            if (Errands.replace(file(c), json) == null) keys.later(Core.KEPT, 0, 0, ""); else keys.sayLater("Couldn’t save your words. Check free space.");
        });
    }

    /** Where someone lands on the keys, as Blood wrote it. It never leaves the phone, not even in a backup. */
    static File touch(Context c) { return new File(c.getNoBackupFilesDir(), "typing-touch"); }

    /** The same from the app before Blood. Once it is stored the new way, this one goes. */
    private static File oldTouch(Context c) { return new File(c.getNoBackupFilesDir(), "typing-learning"); }

    private static byte[] all(File f) { try { return Files.readAllBytes(f.toPath()); } catch (IOException e) { return new byte[0]; } }

    /** How often the settings app threw that away, and what that was when the keyboard last read it. */
    private static final AtomicInteger FORGOTTEN = new AtomicInteger();
    private int remembered = -1;

    /** At the start, and once the settings app threw it away. Otherwise the keyboard knows better than the file. */
    private void readTouch() {
        if (FORGOTTEN.get() == remembered) return;
        KeyboardService.DISK.execute(() -> {
            byte[] now = all(touch(c)), stored = now.length > 0 ? now : all(oldTouch(c));
            int times = FORGOTTEN.get();
            keys.later(() -> { remembered = times; keys.tell(Core.TOUCH, 0, 0, stored); });
        });
    }

    /** If this fails, the next one has all of it again. */
    void keepTouch(String text) {
        int from = remembered;
        KeyboardService.DISK.execute(() -> { if (FORGOTTEN.get() == from && Errands.replace(touch(c), text) == null) oldTouch(c).delete(); });
    }

    /** On the thread for files. */
    static void forgetTouch(Context c) {
        FORGOTTEN.incrementAndGet();
        touch(c).delete();
        oldTouch(c).delete();
    }

    @Override public void onChange(boolean self) { look(); }

    /** Android's words, as many as Hyvel looks through while someone types. */
    void look() {
        KeyboardService.DISK.execute(() -> {
            StringBuilder rows = new StringBuilder();
            try (Cursor found = c.getContentResolver().query(Words.CONTENT_URI, new String[] {Words.WORD, Words.SHORTCUT, Words.LOCALE}, null, null, Words.FREQUENCY + " DESC, " + Words._ID + " DESC")) {
                for (int i = 0; found != null && i < 20_000 && rows.length() < 1 << 20 && found.moveToNext(); i++) {
                    for (int column = 0; column < 3; column++) rows.append(found.getString(column) == null ? "" : found.getString(column).replace("\0", "")).append('\0');
                }
            } catch (RuntimeException e) { return; }
            keys.later(Core.DICTIONARY, 0, 0, rows.toString());
        });
    }

    /** Adds a word that Android doesn't have. It never changes one that is there. */
    void share(String word, String language) {
        KeyboardService.DISK.execute(() -> {
            try {
                Locale own = Locale.forLanguageTag(language);
                try (Cursor found = c.getContentResolver().query(Words.CONTENT_URI, new String[] {Words.LOCALE}, Words.WORD + " = ? COLLATE NOCASE", new String[] {word}, null)) {
                    while (found != null && found.moveToNext()) {
                        String locale = found.getString(0);
                        if (locale == null || locale.isBlank() || Locale.forLanguageTag(locale.replace('_', '-')).getLanguage().equals(own.getLanguage())) return;
                    }
                }
                ContentValues row = new ContentValues();
                row.put(Words.WORD, word);
                row.put(Words.FREQUENCY, 250);
                row.put(Words.LOCALE, own.toString());
                if (c.getContentResolver().insert(Words.CONTENT_URI, row) != null) return;
            } catch (RuntimeException e) { /* Said below. */ }
            keys.sayLater("Couldn’t save this word in Android’s personal dictionary");
        });
    }
}
