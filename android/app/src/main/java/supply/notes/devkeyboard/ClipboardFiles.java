package supply.notes.devkeyboard;

import android.content.Context;
import android.provider.Settings;

import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.BiConsumer;
import java.util.function.Supplier;

/** One queue across service lifetimes, including settings changes while the IME is stopped. */
final class ClipboardFiles {
    private static final ExecutorService IO = Executors.newSingleThreadExecutor(r -> new Thread(r, "hyvel-clips"));
    private final Sealed pins, recents;

    ClipboardFiles(Context context) {
        Context app = context.getApplicationContext();
        pins = new Sealed(app, "pinned-clips", true);
        recents = new Sealed(app, "recent-clips", false);
    }

    ClipboardFiles(Sealed pins, Sealed recents) {
        this.pins = pins;
        this.recents = recents;
    }

    static int boot(Context context) {
        try { return Settings.Global.getInt(context.getContentResolver(), Settings.Global.BOOT_COUNT, -1); }
        catch (SecurityException unavailable) { return -1; }
    }

    void load(BiConsumer<String, String> loaded) {
        IO.execute(() -> loaded.accept(pins.read(), recents.read()));
    }

    void pins(String list) { IO.execute(() -> pins.replace(list)); }

    void recents(String list) { IO.execute(() -> recents.replace(list)); }

    void applySettings(Context app, String settings) {
        load((pinned, recent) -> {
            JSONObject kept = NativeCore.ask("filter_clipboard", "settings", settings,
                    "pinned", pinned, "recent", recent, "boot", boot(app),
                    "time", SessionClock.now(), "wall", System.currentTimeMillis());
            String p = kept.optString("pinned", pinned), r = kept.optString("recent", recent);
            if (!p.equals(pinned)) pins.replace(p);
            if (!r.equals(recent)) recents.replace(r);
        });
    }

    /**
     * `lasting`: the owner asked to keep these. A storage or Keystore fault
     * leaves what was saved, and an unreadable file is set aside. Anything
     * else is dropped, as an old file could hold an expired copy.
     */
    record Sealed(String name, boolean lasting, Supplier<VoiceRecoveryFiles.Metadata> file, VoiceRecoveryFiles.Key key,
            Runnable forget) {
        Sealed(Context app, String name, boolean lasting) {
            this(name, lasting, () -> VoiceRecoveryFiles.stored(new File(app.getNoBackupFilesDir(), name + ".enc"), 4 << 20),
                    () -> SecretStore.key(alias(name)), () -> SecretStore.removeKey(alias(name)));
        }

        private static String alias(String name) { return "hyvel-" + name + "-v1"; }

        String read() {
            // A Keystore fault says nothing about the file. Leave it for the next start.
            if (lasting) try { key.get(); } catch (Exception fault) { return "[]"; }
            try { return VoiceRecoveryFiles.readList(file.get(), key, alias(name)); }
            catch (IOException | RuntimeException unreadable) {
                if (!lasting) erase();
                return "[]";
            }
        }

        void replace(String list) {
            if (!list.equals("[]")) {
                try {
                    VoiceRecoveryFiles.saveList(file.get(), key, alias(name), list);
                    return;
                } catch (IOException | RuntimeException failed) {
                    if (lasting) return;
                }
            }
            erase();
        }

        /** Without its key, a file set aside earlier is gone too. */
        private void erase() {
            try { file.get().delete(); }
            catch (IOException | RuntimeException failed) { /* Retire the key independently. */ }
            forget.run();
        }
    }
}
