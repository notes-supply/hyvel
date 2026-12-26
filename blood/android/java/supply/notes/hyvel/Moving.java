package supply.notes.hyvel;

import android.content.Context;
import android.content.SharedPreferences;
import android.util.AtomicFile;
import android.util.Base64;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.Key;
import java.security.KeyStore;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Takes over what the app before Blood (builds up to 130 or so) had sealed: API keys, clips, dictations and their vocabulary.
 * The rest of what it kept is still used where it lies. A few versions later this file can go, with its calls in `Vault` and
 * `Errands` and with `android/moving`.
 *
 * The new file is written and read back before the old one goes, and doing that twice changes nothing, so it may end anywhere.
 * What can't be read stays where it is. It is tried again at every start, and the person hears of it once.
 */
final class Moving {
    private static final String KEYS = "hyvel-voice-api-key", PINS = "hyvel-pinned-clips-v1", RECENTS = "hyvel-recent-clips-v1",
            HINTS = "hyvel-offline-speech-hints-v1", SPEECH = "hyvel-dictation-recovery-v1";
    /** Runs whenever something was written or is gone: the tests end it there. */
    static Runnable did = () -> {};
    static boolean done;

    private final Context c;
    private final Vault to;
    private final File from;
    private final List<String> lost = new ArrayList<>();
    private boolean waits;

    private Moving(Context c, Vault to) {
        this.c = c;
        this.to = to;
        from = c.getNoBackupFilesDir();
    }

    /** Whoever opens the vault first does this, on a thread that may wait; everyone else waits for it. */
    static synchronized void in(Context c, Vault to) {
        if (done) return;
        done = true;
        SharedPreferences state = c.getSharedPreferences("hyvel-moving", Context.MODE_PRIVATE);
        if (!state.getBoolean("done", false)) new Moving(c, to).all(state);
    }

    private interface Step { void run() throws IOException, GeneralSecurityException, JSONException; }

    private void all(SharedPreferences state) {
        one("API key", () -> key("hyvel-secrets", "key"));
        one("GIPHY key", () -> key("hyvel-gif-secrets", "gif key"));
        one("pinned clips", () -> list("pinned-clips.enc", PINS, PINS, "pins"));
        one("recent copies", () -> list("recent-clips.enc", RECENTS, RECENTS, "recents"));
        one("dictation vocabulary", this::hints);
        one("recent dictations", () -> list("dictation-recovery/transcripts.enc", SPEECH, "hyvel-dictation-transcripts-v1", "transcripts"));
        one("unfinished dictation", this::draft);
        retire(KEYS, prefs("hyvel-secrets"), prefs("hyvel-gif-secrets"));
        retire(PINS, new File(from, "pinned-clips.enc"), new File(from, "pinned-clips.enc.unreadable"));
        retire(RECENTS, new File(from, "recent-clips.enc"));
        retire(HINTS, new File(from, "speech-hints.enc"), new File(from, "speech-hints.enc.unreadable"));
        retire(SPEECH, new File(from, "dictation-recovery/session.enc"), new File(from, "dictation-recovery/transcripts.enc"), new File(from, "dictation-recovery/transcripts.enc.unreadable"));
        copies();
        if (lost.isEmpty() && !waits) state.edit().putBoolean("done", true).apply();
        else if (!lost.isEmpty() && !state.getBoolean("told", false)) c.getMainExecutor().execute(() -> {
            // Android shows two lines.
            Toast.makeText(c, "Couldn’t read " + (lost.size() > 2 ? "some of what Hyvel kept" : "your " + String.join(" and ", lost)) + " from before the update. It’s still here, and Hyvel will try again.", Toast.LENGTH_LONG).show();
            state.edit().putBoolean("told", true).apply();
        });
    }

    private void one(String name, Step step) {
        try { step.run(); }
        // Neither the reason nor what was in it is for a log.
        catch (IOException | GeneralSecurityException | JSONException | RuntimeException e) { lost.add(name); }
    }

    // ---- what was sealed ----

    private static byte[] open(String alias, byte[] sealed, String with) throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        Key key = store.getKey(alias, null);
        if (key == null || sealed.length < 28) throw new IOException("nothing to open");
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE, key, new GCMParameterSpec(128, sealed, 0, 12));
        cipher.updateAAD(with.getBytes(StandardCharsets.UTF_8));
        return cipher.doFinal(sealed, 12, sealed.length - 12);
    }

    private static String text(byte[] plain) { return new String(plain, StandardCharsets.UTF_8); }

    private void write(String name, String with, byte[] plain) throws IOException {
        to.write(name, with, plain, plain.length);
        did.run();
        if (!Arrays.equals(plain, to.read(name, with))) throw new IOException("not written");
    }

    private void gone(File old) throws IOException {
        // It may have left its next version beside it.
        new AtomicFile(old).delete();
        if (old.exists()) throw new IOException("not deleted");
        did.run();
    }

    private File prefs(String name) { return new File(c.getDataDir(), "shared_prefs/" + name + ".xml"); }

    private void forgetPrefs(String name) {
        if (!prefs(name).exists()) return;
        c.deleteSharedPreferences(name);
        did.run();
    }

    private void key(String name, String as) throws IOException, GeneralSecurityException {
        SharedPreferences old = c.getSharedPreferences(name, Context.MODE_PRIVATE);
        String address = old.getString("endpoint", null);
        // A key saved since goes first.
        if (address != null && !to.file(as).exists()) {
            byte[] iv = Base64.decode(old.getString("iv", ""), Base64.NO_WRAP), rest = Base64.decode(old.getString("ct", ""), Base64.NO_WRAP), sealed = Arrays.copyOf(iv, iv.length + rest.length);
            System.arraycopy(rest, 0, sealed, iv.length, rest.length);
            write(as, address, open(KEYS, sealed, address));
        }
        forgetPrefs(name);
    }

    /** What was kept since stays in front of what comes in. Both apps write these lists alike. */
    private void list(String name, String alias, String with, String as) throws IOException, GeneralSecurityException, JSONException {
        File old = new File(from, name);
        if (!old.exists()) return;
        byte[] plain = open(alias, new AtomicFile(old).readFully(), with), since = to.read(as, "");
        if (since == null) write(as, "", plain);
        else {
            JSONArray all = new JSONArray(text(since)), more = new JSONArray(text(plain));
            Set<String> has = new HashSet<>();
            for (int i = 0; i < all.length(); i++) has.add(all.get(i).toString());
            int before = has.size();
            for (int i = 0; i < more.length(); i++) if (has.add(more.get(i).toString())) all.put(more.get(i));
            if (has.size() > before) write(as, "", Errands.bytes(all.toString()));
        }
        gone(old);
    }

    private void hints() throws IOException, GeneralSecurityException, JSONException {
        File old = new File(from, "speech-hints.enc");
        if (!old.exists()) return;
        JSONArray all = new JSONArray(text(open(HINTS, new AtomicFile(old).readFully(), HINTS)));
        List<String> lines = new ArrayList<>();
        for (int i = 0; i < all.length(); i++) lines.add(all.getString(i));
        if (!to.file("hints").exists()) write("hints", "", Errands.bytes(String.join("\n", lines)));
        gone(old);
    }

    /** The draft goes last, so that one that is there has all of its sound. */
    private void draft() throws IOException, GeneralSecurityException, JSONException {
        File old = new File(from, "dictation-recovery/session.enc"), sound = new File(from, "dictation-recovery/audio.enc");
        if (old.exists()) {
            JSONObject kept = new JSONObject(text(open(SPEECH, new AtomicFile(old).readFully(), "hyvel-dictation-metadata-v1")));
            byte[] hints = to.read("hints", ""), draft = Errands.bytes(draft(new JSONObject(kept.getString("snapshot")), kept.getString("context"), hints == null ? "" : text(hints)).toString());
            if (to.file("draft").exists()) {
                // Someone began another one since. This one waits until that is done.
                if (!Arrays.equals(draft, to.read("draft", ""))) { waits = true; return; }
            } else {
                int seconds = sound.exists() ? sound(sound, kept.getString("id")) : 0;
                for (File other : to.all("sound")) if (other.getName().compareTo(Mic.name(seconds)) >= 0) gone(other);
                write("draft", "", draft);
            }
            // Its age decides how long it stays.
            if (!to.file("draft").setLastModified(kept.getLong("created"))) throw new IOException("no age");
            gone(old);
        }
        if (sound.exists()) gone(sound);
    }

    /** A second of sound a frame, in both apps. The last one may have been cut short, and was never heard of. */
    private int sound(File sound, String id) throws IOException, GeneralSecurityException {
        try (DataInputStream in = new DataInputStream(new FileInputStream(sound))) {
            for (int n = 0; ; n++) {
                int length = in.available() < 4 ? Integer.MAX_VALUE : in.readInt();
                if (length > in.available()) return n;
                byte[] frame = new byte[length];
                in.readFully(frame);
                byte[] second = open(SPEECH, frame, id + ":" + n);
                if (!Arrays.equals(second, to.read(Mic.name(n), ""))) write(Mic.name(n), "", second);
            }
        }
    }

    /** `dictate`'s `Draft`, of the old one's snapshot. */
    private static JSONObject draft(JSONObject was, String place, String hints) throws JSONException {
        JSONObject v = was.getJSONObject("options");
        JSONObject options = new JSONObject().put("engine", v.getString("engine")).put("endpoint", v.getString("endpoint")).put("model", v.getString("model")).put("languages", v.getString("languages"))
                .put("clean", v.getString("mode").equals("clean")).put("cleanup_model", v.getString("cleanup_model")).put("fast", v.getString("cleanup_service_tier").equals("fast"))
                .put("prompt", v.optString("cleanup_prompt")).put("capitals", v.getBoolean("sentence_capitals")).put("period", v.getBoolean("final_period")).put("hints", hints.replace("\n", ", "));
        JSONObject words = null;
        if (!was.getString("phase").equals("audio")) {
            String used = was.getString("text"), version = "original";
            for (String other : new String[] {"cleaned", "edited"}) if (!was.isNull(other) && was.getString(other).equals(used)) version = other;
            words = new JSONObject().put("original", was.getString("original")).put("cleaned", was.isNull("cleaned") ? JSONObject.NULL : was.getString("cleaned")).put("version", version);
            if (version.equals("edited")) words.put("edited", used);
        }
        return new JSONObject().put("options", options).put("place", new JSONObject(place)).put("words", words == null ? JSONObject.NULL : words);
    }

    // ---- what is left ----

    /** A key that opens nothing any more goes too. */
    private void retire(String alias, File... opens) {
        for (File f : opens) if (f.exists()) return;
        try {
            KeyStore store = KeyStore.getInstance("AndroidKeyStore");
            store.load(null);
            if (!store.containsAlias(alias)) return;
            store.deleteEntry(alias);
            did.run();
        } catch (GeneralSecurityException | IOException e) { /* It opens nothing. */ }
    }

    /** Typing models unpacked from the APK, downloads that never ended, and what the old app measured of itself. */
    private void copies() {
        List<File> all = new ArrayList<>(List.of(new File(from, "typing"), new File(c.getCacheDir(), "hyvel-update.part")));
        File[] halves = from.listFiles((dir, name) -> name.startsWith("speech-") && name.endsWith(".part"));
        if (halves != null) all.addAll(Arrays.asList(halves));
        for (File f : all) if (f.exists()) { Errands.clear(f); did.run(); }
        forgetPrefs("hyvel-diagnostics");
    }

    /** The person deletes this. Whatever of it couldn't be read goes as well, or it could come back. */
    static synchronized void forget(Context c, String name) {
        File in = c.getNoBackupFilesDir();
        switch (name) {
            case "key" -> c.deleteSharedPreferences("hyvel-secrets");
            case "gif key" -> c.deleteSharedPreferences("hyvel-gif-secrets");
            case "pins" -> new AtomicFile(new File(in, "pinned-clips.enc")).delete();
            case "recents" -> new AtomicFile(new File(in, "recent-clips.enc")).delete();
            case "draft" -> { for (String f : new String[] {"session.enc", "audio.enc"}) new AtomicFile(new File(in, "dictation-recovery/" + f)).delete(); }
            case "all" -> { forget(c, "draft"); new AtomicFile(new File(in, "dictation-recovery/transcripts.enc")).delete(); }
            default -> { /* The old app had nothing of that name. */ }
        }
    }
}
