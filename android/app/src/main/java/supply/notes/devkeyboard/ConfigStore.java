package supply.notes.devkeyboard;

import android.content.Context;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.function.UnaryOperator;

/**
 * The user's settings as JSON in app-private storage. The Rust model fills
 * in defaults and checks values; this class only persists text. On the first
 * start after the upgrade from the configuration file, the settings a person
 * chose there carry over once and the old files are deleted.
 */
final class ConfigStore {
    private final File file, old, oldGood;
    // Host-only marker in the same atomic replacement as the voice settings.
    // Rust ignores this field when it canonicalizes keyboard preferences.
    private static final String PENDING = "_discard_dictation";
    private static final Object WRITES = new Object();
    enum Discard { NONE, DRAFT, ALL }
    // A job already on the recovery queue must not acknowledge a later change
    // ahead of that change's final writes.
    private static volatile long discardVersion;
    static long discardVersion() { return discardVersion; }
    private String defaults = "{}";
    private final UnaryOperator<String> carryOver;

    ConfigStore(Context context) {
        this(context.getFilesDir(), old -> NativeCore.read("settings_carry_over", "old", old));
        // A fresh install follows the phone. Rust also reads the original two-language settings.
        String code = TypingLanguage.localeCode(java.util.Locale.getDefault());
        String speech = switch (code) {
            case "en", "sv", "fr", "it", "de", "pt", "es" -> code;
            case "nb" -> "no";
            case "en-GB" -> "en";
            case "fr-CA", "fr-CH" -> "fr";
            default -> "auto";
        };
        org.json.JSONArray languages = new org.json.JSONArray().put(code);
        if (!code.equals("en") && !code.equals("en-GB")) languages.put("en");
        defaults = "{\"arrangement\":\"auto\",\"voice\":{\"engine\":\"tiny\",\"languages\":\"" + speech
                + "\"},\"languages\":" + languages + "}";
    }

    ConfigStore(File dir, UnaryOperator<String> carryOver) {
        file = new File(dir, "settings.json");
        old = new File(dir, "config.toml");
        oldGood = new File(dir, "config.last-good.toml");
        this.carryOver = carryOver;
    }

    /** Changes whenever the stored file is replaced. */
    long version() {
        return file.lastModified();
    }

    /** The stored settings ("{}": the defaults). */
    synchronized String read() {
        if (!file.exists() && old.exists()) {
            String src = readText(old);
            if (src != null && save(carryOver.apply(src)) == null) {
                old.delete();
                oldGood.delete();
            }
        }
        String s = readText(file);
        return s == null ? defaults : s;
    }

    /** Replace the stored settings atomically; null, or why they were not stored. */
    String save(String json) { return save(json, Discard.NONE); }

    String save(String json, Discard discard) {
        synchronized (WRITES) {
            try {
                boolean changed = discard != Discard.NONE;
                JSONObject pending = pending();
                if (pending != null) {
                    if (pending.getString(PENDING).equals("all")) discard = Discard.ALL;
                    else if (discard == Discard.NONE) discard = Discard.DRAFT;
                }
                if (discard != Discard.NONE) {
                    json = new JSONObject(json).put(PENDING, discard == Discard.ALL ? "all" : "draft").toString();
                }
                String error = replace(json);
                if (error == null && changed) discardVersion++;
                return error;
            } catch (IOException | JSONException e) { return "could not update the stored settings"; }
        }
    }

    private JSONObject pending() throws IOException, JSONException {
        if (!file.exists()) return null;
        String stored = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
        if (!stored.contains(PENDING)) return null;
        JSONObject data = new JSONObject(stored);
        return data.has(PENDING) ? data : null;
    }

    /** Runs on the recovery queue before opening a journal. Replaying a deletion is harmless. */
    boolean finishDiscard(VoiceRecoveryFiles files, long version) throws IOException {
        synchronized (WRITES) {
            if (version != discardVersion) return false;
            try {
                JSONObject data = pending();
                if (data == null) return true;
                files.discardForChange(data.getString(PENDING).equals("draft"));
                data.remove(PENDING);
                String error = replace(data.toString());
                if (error != null) throw new IOException(error);
                return true;
            } catch (JSONException e) { throw new IOException(e); }
        }
    }

    private String replace(String json) {
        File tmp = new File(file.getPath() + ".tmp");
        try {
            Files.write(tmp.toPath(), json.getBytes(StandardCharsets.UTF_8));
            Files.move(tmp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE);
            return null;
        } catch (IOException e) {
            tmp.delete();
            return "could not write the settings (" + e.getMessage() + "); nothing changed";
        }
    }

    private static String readText(File f) {
        try {
            return f.exists() ? new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8) : null;
        } catch (IOException e) {
            return null;
        }
    }
}
