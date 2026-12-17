package supply.notes.devkeyboard;

import android.content.Context;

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
    private String defaults = "{}";
    private final UnaryOperator<String> carryOver;

    ConfigStore(Context context) {
        this(context.getFilesDir(), old -> NativeCore.read("settings_carry_over", "old", old));
        // A fresh install follows the phone. Stored bilingual settings keep their old pair.
        String code = TypingLanguage.localeCode(java.util.Locale.getDefault());
        String speech = switch (code) {
            case "en", "sv", "fr", "it", "de", "pt", "es" -> code;
            case "nb" -> "no";
            case "en-GB" -> "en";
            case "fr-CA", "fr-CH" -> "fr";
            default -> "auto";
        };
        String second = code.equals("en-GB") ? "" : "en";
        defaults = "{\"arrangement\":\"auto\",\"voice\":{\"engine\":\"tiny\",\"languages\":\"" + speech
                + "\"},\"primary\":\"" + code + "\",\"secondary\":\"" + second + "\"}";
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
    synchronized String save(String json) {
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
