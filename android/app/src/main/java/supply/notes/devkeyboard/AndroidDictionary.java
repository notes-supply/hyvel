package supply.notes.devkeyboard;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.database.ContentObserver;
import android.database.Cursor;
import android.os.Handler;
import android.provider.UserDictionary.Words;

import org.json.JSONArray;

import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

/** An enabled IME can use UserDictionary without an extra permission. All
 * provider calls, including observer registration, stay off the input thread. */
final class AndroidDictionary {
    private static final String[] COLUMNS = {Words.WORD, Words.SHORTCUT, Words.LOCALE};
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Handler main;
    private final ContentResolver resolver;
    private final long handle;
    private final Consumer<Boolean> publish;
    private final Runnable writeFailed;
    private final ContentObserver observer;
    private boolean enabled, sharing, retry;
    private volatile long generation, consent;
    private boolean registered; // worker only

    AndroidDictionary(ContentResolver resolver, Handler main, long handle,
            Consumer<Boolean> publish, Runnable writeFailed) {
        this.resolver = resolver;
        this.main = main;
        this.handle = handle;
        this.publish = publish;
        this.writeFailed = writeFailed;
        observer = new ContentObserver(main) {
            @Override public void onChange(boolean selfChange) {
                if (!enabled) return;
                // A deleted word or shortcut must stop working immediately.
                if (!main.hasCallbacks(refresh)) {
                    generation++;
                    publish.accept(false);
                }
                main.removeCallbacks(refresh);
                main.postDelayed(refresh, 60);
            }
        };
    }

    void configure(boolean use, boolean share) {
        if (sharing != (use && share)) {
            sharing = use && share;
            consent++;
        }
        if (enabled == use) return;
        enabled = use;
        generation++;
        main.removeCallbacks(refresh);
        if (use) load();
        else worker.execute(() -> {
            unregister();
            // Release the worker's reference even if a stale read finished
            // after access was disabled. The session dropped its own on save.
            NativeCore.ask("prepare_dictionary", "handle", handle, "entries", new JSONArray());
        });
    }

    void onShow() {
        if (enabled && retry) load();
    }

    void close() {
        configure(false, false);
        worker.shutdown();
    }

    private void unregister() {
        if (!registered) return;
        try { resolver.unregisterContentObserver(observer); }
        catch (RuntimeException ignored) { /* Provider no longer available. */ }
        registered = false;
    }

    private final Runnable refresh = this::load;

    private void load() {
        retry = false;
        long request = ++generation;
        worker.execute(() -> {
            if (request != generation) return;
            if (!registered) {
                try {
                    resolver.registerContentObserver(Words.CONTENT_URI, true, observer);
                    registered = true;
                } catch (RuntimeException ignored) { /* Refresh at the next show. */ }
            }
            boolean ready = prepare(request);
            boolean watch = registered;
            main.post(() -> {
                if (request != generation) return;
                retry = !watch || !ready;
                publish.accept(ready);
            });
        });
    }

    private boolean prepare(long request) {
        JSONArray rows = new JSONArray();
        try (Cursor cursor = resolver.query(Words.CONTENT_URI, COLUMNS, null, null,
                Words.FREQUENCY + " DESC, " + Words._ID + " DESC")) {
            if (cursor == null) return false;
            // Bound the snapshot even if a different keyboard added oversized entries.
            int budget = 1 << 20;
            for (int i = 0; i < 20_000 && cursor.moveToNext(); i++) {
                if (request != generation) return false;
                String word = value(cursor, 0), shortcut = value(cursor, 1), locale = value(cursor, 2);
                if (word.isEmpty() || word.length() > 1024 || shortcut.length() > 96 || locale.length() > 128) continue;
                budget -= word.length() + shortcut.length() + locale.length();
                if (budget < 0) break;
                rows.put(new JSONArray().put(word).put(shortcut).put(locale));
            }
        } catch (RuntimeException ignored) {
            return false; // No word, shortcut or exception text in logs.
        }
        return request == generation && NativeCore.ask("prepare_dictionary", "handle", handle,
                "entries", rows).optBoolean("ok");
    }

    private static String value(Cursor cursor, int index) {
        String s = cursor.getString(index);
        return s == null ? "" : NativeCore.wellFormed(s);
    }

    /** Android returns locales such as en_GB, en-US or null (all languages). */
    static boolean covers(String locale, String language) {
        if (locale == null || locale.trim().isEmpty()) return true;
        String saved = Locale.forLanguageTag(locale.trim().replace('_', '-')).getLanguage();
        String target = Locale.forLanguageTag(language).getLanguage();
        return saved.equals(target) || (saved.equals("no") && target.equals("nb"));
    }

    /** Insert only. Hyvel never overwrites a shortcut or removes provider entries. */
    void share(String word, String language) {
        if (!sharing) return;
        long ticket = consent;
        worker.execute(() -> {
            if (ticket != consent) return;
            try {
                try (Cursor c = resolver.query(Words.CONTENT_URI, new String[]{Words.LOCALE},
                        Words.WORD + " = ? COLLATE NOCASE", new String[]{word}, null)) {
                    if (c == null) throw new IllegalStateException();
                    while (c.moveToNext()) {
                        if (ticket != consent || covers(c.getString(0), language)) return;
                    }
                }
                ContentValues values = new ContentValues();
                values.put(Words.WORD, word);
                values.put(Words.FREQUENCY, 250);
                values.put(Words.LOCALE, Locale.forLanguageTag(language).toString());
                if (ticket != consent) return;
                if (resolver.insert(Words.CONTENT_URI, values) != null) return;
            } catch (RuntimeException ignored) { /* Leave Hyvel's local entry alone. */ }
            main.post(() -> { if (ticket == consent) writeFailed.run(); });
        });
    }
}
