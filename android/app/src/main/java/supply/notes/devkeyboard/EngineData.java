package supply.notes.devkeyboard;

import android.content.Context;
import android.util.Log;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.HashSet;

/**
 * Model data shipped in the APK, unpacked once per version into no-backup
 * app storage, verified, and loaded from there: the typing core's models
 * (assets/typing, listed in SHA256SUMS as `sha256sum` writes it), which
 * suggestions, corrections, swipes and the language guess come from.
 */
final class EngineData {
    private static final String TAG = "HyvelEngine";

    private EngineData() {}

    /** Reads a file under an asset directory (the APK's, or a test's). */
    interface Source {
        InputStream open(String path) throws IOException;
    }

    /** One `SHA256SUMS` line: path under the asset directory and its sha256. */
    private static final class Entry {
        final String path, sha256;

        Entry(String path, String sha256) {
            this.path = path;
            this.sha256 = sha256;
        }
    }

    /** IO thread. Publish the full selection together after verification. */
    static void loadTyping(Context app) {
        UserSettings settings = new UserSettings(new ConfigStore(app));
        File dir;
        java.util.List<String> codes = settings.languages();
        String[] models = codes.stream().map(code -> TypingLanguage.get(code).asset()).distinct().toArray(String[]::new);
        try {
            dir = install(p -> app.getAssets().open("typing/" + p), new File(app.getNoBackupFilesDir(), "typing"),
                    "SHA256SUMS", models);
        } catch (IOException e) {
            Log.w(TAG, "typing models not installed; typing goes without suggestions", e);
            return;
        }
        Log.i(TAG, "typing: " + NativeCore.ask("load_typing", "dir", dir.getAbsolutePath(),
                "languages", new org.json.JSONArray(codes)));
    }

    /**
     * The verified files of this build under `root`: unpacked from `src`
     * into a directory named after the manifest's hash (once), older
     * versions removed. Throws if the manifest is missing or a file does
     * not match it (nothing half-written is left to load).
     */
    static File install(Source src, File root, String manifestName, String... models) throws IOException {
        String manifest = new String(AppData.readAll(src.open(manifestName)), StandardCharsets.UTF_8);
        List<Entry> entries = parse(manifest);
        // Keep only the selected models and shared sidecars. Hash the subset
        // in manifest order so reordering languages is a cache hit.
        if (models.length != 0) {
            Set<String> selected = new HashSet<>(java.util.Arrays.asList(models));
            entries.removeIf(e -> !e.path.equals("never-suggest.tsv")
                    && !selected.contains(e.path.split("\\.", 2)[0]));
        }
        StringBuilder selectedManifest = new StringBuilder();
        for (Entry e : entries) selectedManifest.append(e.sha256).append("  ").append(e.path).append('\n');
        byte[] manifestBytes = selectedManifest.toString().getBytes(StandardCharsets.UTF_8);
        String version = hex(sha256().digest(manifestBytes)).substring(0, 16);
        File dir = new File(root, version);
        ensureVerified(src, entries, dir);
        File[] all = root.listFiles();
        if (all != null) {
            for (File f : all) if (!f.getName().equals(version)) deleteTree(f);
        }
        return dir;
    }

    private static List<Entry> parse(String manifest) throws IOException {
        List<Entry> out = new ArrayList<>();
        for (String line : manifest.split("\n")) {
            line = line.trim();
            if (line.isEmpty() || line.startsWith("#")) continue;
            String[] f = line.split("\\s+");
            if (f.length != 2 || !f[0].matches("[0-9a-f]{64}")) throw new IOException("bad manifest line: " + line);
            // sha256sum's own format: hash, then the name (`*` marks binary mode).
            String path = f[1].startsWith("*") ? f[1].substring(1) : f[1];
            if (path.contains("..") || path.startsWith("/")) throw new IOException("bad manifest path: " + path);
            out.add(new Entry(path, f[0]));
        }
        return out;
    }

    /** A completion marker can survive an interrupted write. Check the bytes before reuse. */
    private static void ensureVerified(Source src, List<Entry> entries, File dir) throws IOException {
        if (dir.isDirectory()) {
            try {
                verify(p -> new FileInputStream(new File(dir, p)), entries, null);
                return;
            } catch (IOException damaged) {
                // Rebuild once from the APK on this same I/O worker.
            }
        }
        File tmp = new File(dir.getParentFile(), dir.getName() + ".tmp");
        deleteTree(tmp);
        deleteTree(dir);
        try {
            verify(src, entries, tmp);
            if (!tmp.renameTo(dir)) throw new IOException("rename failed");
        } finally {
            deleteTree(tmp);
        }
    }

    /** Stream each selected file once, copying only when installing from assets. */
    private static void verify(Source source, List<Entry> entries, File destination) throws IOException {
        MessageDigest md = sha256();
        byte[] buf = new byte[1 << 16];
        for (Entry e : entries) {
            File out = destination == null ? null : new File(destination, e.path);
            if (out != null && !out.getParentFile().mkdirs() && !out.getParentFile().isDirectory()) {
                throw new IOException("cannot create " + out.getParent());
            }
            try (InputStream in = source.open(e.path);
                 FileOutputStream copy = out == null ? null : new FileOutputStream(out)) {
                int n;
                while ((n = in.read(buf)) > 0) {
                    if (copy != null) copy.write(buf, 0, n);
                    md.update(buf, 0, n);
                }
            }
            if (!hex(md.digest()).equals(e.sha256)) throw new IOException("verification failed: " + e.path);
        }
    }

    private static MessageDigest sha256() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (java.security.NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    static String hex(byte[] d) {
        StringBuilder sb = new StringBuilder(d.length * 2);
        for (byte x : d) {
            sb.append(Character.forDigit((x & 0xff) >>> 4, 16));
            sb.append(Character.forDigit(x & 15, 16));
        }
        return sb.toString();
    }

    static void deleteTree(File f) {
        File[] kids = f.listFiles();
        if (kids != null) for (File k : kids) deleteTree(k);
        //noinspection ResultOfMethodCallIgnored
        f.delete();
    }
}
