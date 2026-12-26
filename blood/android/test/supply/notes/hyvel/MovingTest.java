package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.content.Context;
import android.widget.CompoundButton;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowToast;

import java.io.File;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.TreeMap;
import java.util.zip.ZipFile;

import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

import supply.notes.keys.FakeKeys;

/** The new app's first start over a folder that the old app wrote (`android/moving`). */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35, qualifiers = "w411dp-h891dp-420dpi")
public final class MovingTest {
    private static final String ADDRESS = "https://speech.example.com/v1", GIPHY = "https://api.giphy.com/v1/gifs/search", SPEECH = "hyvel-dictation-recovery-v1", META = "hyvel-dictation-metadata-v1";
    private static final long MADE = 1_800_000_000_000L;
    /** What is nobody else's to read, as it is written in the old app's folder. */
    private static final String[] PRIVATE = {"synthetic-voice-key", "synthetic-gif-key", "Another pin", "A recent copy", "smögen räkor", "see you in five", "Keep it short"};
    private final Context c = RuntimeEnvironment.getApplication();
    private final Path data = c.getDataDir().toPath();
    private final File inside = c.getNoBackupFilesDir(), old = new File(inside, "dictation-recovery/session.enc");

    private KeyboardTest keyboard;

    private static final class Killed extends Error {}

    @Before public void theOldAppsFolder() throws Exception {
        FakeKeys.install();
        unpack();
    }
    @After public void leave() {
        // Or it goes on in the next test, and what moves on it never ends.
        if (keyboard != null) keyboard.service.onDestroy();
        Moving.did = () -> {};
        Moving.done = false;
        FakeKeys.remove();
    }

    private void unpack() throws Exception {
        Moving.did = () -> {};
        Moving.done = false;
        for (String name : new String[] {"hyvel-secrets", "hyvel-gif-secrets", "hyvel-moving", "hyvel-ui", "hyvel-updates", "hyvel-dataset", "hyvel-diagnostics"}) c.deleteSharedPreferences(name);
        for (File dir : new File[] {c.getFilesDir(), inside}) Errands.clear(dir);
        FakeKeys.KEYS.clear();
        try (ZipFile zip = new ZipFile("moving/old-app.zip")) {
            for (var e : java.util.Collections.list(zip.entries())) {
                Path to = e.getName().startsWith("data/") ? data.resolve(e.getName().substring(5)) : Path.of(System.getProperty("java.io.tmpdir"), "hyvel-" + e.getName());
                Files.createDirectories(to.getParent());
                Files.copy(zip.getInputStream(e), to, java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            }
        }
        FakeKeys.read(new File(System.getProperty("java.io.tmpdir"), "hyvel-keys"));
    }

    /** The first start, or the next one. */
    private void start() { Moving.done = false; new Vault(c).all(""); }

    private String kept(String name, String with) throws Exception {
        byte[] plain = new Vault(c).read(name, with);
        return plain == null ? null : new String(plain, StandardCharsets.UTF_8);
    }

    /** Every file there is, by its place. */
    private Map<String, byte[]> files() throws Exception {
        Map<String, byte[]> all = new TreeMap<>();
        try (var walk = Files.walk(data)) { for (Path p : (Iterable<Path>) walk::iterator) if (Files.isRegularFile(p)) all.put(data.relativize(p).toString(), Files.readAllBytes(p)); }
        return all;
    }

    private void nothingIsReadable() throws Exception {
        for (var f : files().entrySet()) {
            String text = new String(f.getValue(), StandardCharsets.UTF_8);
            // Settings are kept as they are written, in both apps.
            for (String secret : PRIVATE) if (!(f.getKey().equals("files/settings.json") && secret.equals("Keep it short"))) assertFalse(secret + " in " + f.getKey(), text.contains(secret));
        }
    }

    private void allIsThere() throws Exception {
        assertEquals("synthetic-voice-key", kept("key", ADDRESS));
        assertEquals("synthetic-gif-key", kept("gif key", GIPHY));
        assertEquals("[\"A pin\",\"Another pin\"]", kept("pins", ""));
        JSONArray recents = new JSONArray(kept("recents", ""));
        assertEquals(1, recents.length());
        assertEquals("A recent copy", recents.getJSONObject(0).getString("text"));
        assertEquals("Hyvel\nsmögen räkor", kept("hints", ""));
        JSONArray said = new JSONArray(kept("transcripts", ""));
        assertEquals(2, said.length());
        assertEquals("See you in five.", said.getJSONObject(0).getString("cleaned"));
        JSONObject draft = new JSONObject(kept("draft", ""));
        assertTrue(draft.isNull("words") && draft.getJSONObject("options").getBoolean("clean"));
        assertEquals("org.example.notes", draft.getJSONObject("place").getString("app"));
        assertEquals(MADE, new Vault(c).file("draft").lastModified());
        File[] sound = new Vault(c).all("sound");
        assertEquals(3, sound.length);
        for (int i = 0, at = 0; i < sound.length; i++) {
            byte[] second = new Vault(c).read(sound[i].getName(), "");
            for (int b = 0; b < second.length; b += 2, at++) assertEquals(at % 500 * 20 - 5000, (short) (second[b] & 255 | second[b + 1] << 8));
            if (i == 2) assertEquals(2 * 16000 + 4000, at);
        }
        nothingIsReadable();
    }

    private void theOldIsGone() throws Exception {
        Set<String> left = files().keySet();
        for (String name : left) assertFalse(name, name.contains(".enc") && !name.contains("session-review") || name.contains("secrets") || name.contains(".part") || name.contains("no_backup/typing/"));
        assertEquals(Set.of("hyvel-vault"), FakeKeys.KEYS.keySet());
    }

    @Test public void allOfItMovesInAndTheRestStaysAsItIs() throws Exception {
        Map<String, byte[]> before = files();
        // The set-aside draft is another test's.
        new File(inside, "dictation-recovery/session-review.enc").delete();
        start();
        allIsThere();
        theOldIsGone();
        for (String same : new String[] {"files/settings.json", "files/personal-vocab.json", "no_backup/personal-vocab-before-import.json", "no_backup/typing-learning", "no_backup/personal-dataset/seg-1.jsonl",
                "shared_prefs/hyvel-updates.xml", "shared_prefs/hyvel-dataset.xml", "shared_prefs/hyvel-ui.xml"}) assertArrayEquals(same, before.get(same), files().get(same));
        assertNull(ShadowToast.getLatestToast());
        // Later starts have nothing to do, and do nothing.
        int[] did = {0};
        Moving.did = () -> did[0]++;
        start();
        assertEquals(0, did[0]);
    }

    /** Whether each thing can be read, in the old place or in the new one. */
    private void nothingIsLost() throws Exception {
        Moving.done = true;
        for (String[] one : new String[][] {{"shared_prefs/hyvel-secrets.xml", "key", ADDRESS}, {"shared_prefs/hyvel-gif-secrets.xml", "gif key", GIPHY}, {"no_backup/pinned-clips.enc", "pins", ""}, {"no_backup/recent-clips.enc", "recents", ""},
                {"no_backup/speech-hints.enc", "hints", ""}, {"no_backup/dictation-recovery/transcripts.enc", "transcripts", ""}, {"no_backup/dictation-recovery/session.enc", "draft", ""}}) {
            assertTrue(one[1], Files.exists(data.resolve(one[0])) || kept(one[1], one[2]) != null);
        }
        // Until the old draft is gone, so is none of its sound.
        assertTrue(!old.exists() || new File(inside, "dictation-recovery/audio.enc").exists());
        for (var used : Map.of("hyvel-pinned-clips-v1", "no_backup/pinned-clips.enc", SPEECH, "no_backup/dictation-recovery/session.enc", "hyvel-voice-api-key", "shared_prefs/hyvel-secrets.xml").entrySet())
            assertTrue(used.getKey(), !Files.exists(data.resolve(used.getValue())) || FakeKeys.KEYS.containsKey(used.getKey()));
        nothingIsReadable();
    }

    private boolean dies(int at) {
        int[] left = {at};
        Moving.did = () -> { if (--left[0] == 0) throw new Killed(); };
        try { start(); return false; } catch (Killed e) { return true; } finally { Moving.did = () -> {}; }
    }

    @Test public void beingKilledAfterAnyWriteLosesNothing() throws Exception {
        int[] steps = {0};
        Moving.did = () -> steps[0]++;
        start();
        assertTrue("only " + steps[0] + " writes", steps[0] >= 24);
        Random r = new Random(1);
        for (int at = 1; at <= steps[0]; at++) {
            unpack();
            assertTrue(dies(at));
            nothingIsLost();
            // Again somewhere on the way, and then to the end.
            if (dies(1 + r.nextInt(steps[0]))) nothingIsLost();
            start();
            allIsThere();
            new File(inside, "dictation-recovery/session-review.enc").delete();
            theOldIsGone();
            assertTrue(c.getSharedPreferences("hyvel-moving", 0).getBoolean("done", false));
        }
        // And one that never gets further than one write.
        unpack();
        for (int i = 0; dies(1); i++) { nothingIsLost(); assertTrue("it never ends", i < 100); }
        allIsThere();
    }

    @Test public void aKeystoreThatDoesNotAnswerLosesNothingAndIsToldOnce() throws Exception {
        Map<String, byte[]> before = files();
        FakeKeys.broken = true;
        start();
        Hand.settle();
        assertEquals("Couldn’t read some of what Hyvel kept from before the update. It’s still here, and Hyvel will try again.", ShadowToast.getTextOfLatestToast());
        for (String sealed : before.keySet()) if (sealed.contains(".enc") || sealed.contains("secrets")) assertArrayEquals(sealed, before.get(sealed), files().get(sealed));
        ShadowToast.reset();
        start();
        Hand.settle();
        assertNull(ShadowToast.getLatestToast());
        // It answers again, and someone has pinned a clip and saved another key by then.
        FakeKeys.broken = false;
        Moving.done = true;
        for (String[] since : new String[][] {{"pins", "", "[\"New\",\"A pin\"]"}, {"key", "https://other.example.com", "another-synthetic-key"}}) {
            byte[] plain = Errands.bytes(since[2]);
            new Vault(c).write(since[0], since[1], plain, plain.length);
        }
        start();
        assertEquals("[\"New\",\"A pin\",\"Another pin\"]", kept("pins", ""));
        assertEquals("another-synthetic-key", kept("key", "https://other.example.com"));
        assertEquals("Hyvel\nsmögen räkor", kept("hints", ""));
        assertFalse(old.exists());
    }

    @Test public void aDamagedFileStaysAndEverythingElseMoves() throws Exception {
        File pins = new File(inside, "pinned-clips.enc");
        try (var f = new RandomAccessFile(pins, "rw")) { f.seek(20); int b = f.read(); f.seek(20); f.write(b ^ 1); }
        byte[] damaged = Files.readAllBytes(pins.toPath());
        start();
        Hand.settle();
        assertEquals("Couldn’t read your pinned clips from before the update. It’s still here, and Hyvel will try again.", ShadowToast.getTextOfLatestToast());
        assertArrayEquals(damaged, Files.readAllBytes(pins.toPath()));
        assertTrue(FakeKeys.KEYS.containsKey("hyvel-pinned-clips-v1"));
        assertNull(kept("pins", ""));
        assertEquals("synthetic-voice-key", kept("key", ADDRESS));
        // Whoever turns the history off means these too.
        Hand h = new Hand(Hand.saved());
        h.press("Clipboard");
        h.press("Clipboard history");
        h.press("Turn off and delete");
        assertFalse(pins.exists());
    }

    @Test public void aRecordingCutShortMovesWithoutItsLastSecond() throws Exception {
        try (var f = new RandomAccessFile(new File(inside, "dictation-recovery/audio.enc"), "rw")) { f.setLength(f.length() - 5); }
        start();
        assertEquals(2, new Vault(c).all("sound").length);
        assertFalse(old.exists());
    }

    @Test public void aDraftBegunSinceStaysAndTheOldOneWaits() throws Exception {
        Moving.done = true;
        new Vault(c).write("draft", "", Errands.bytes("{\"another\":1}"), 13);
        start();
        assertEquals("{\"another\":1}", kept("draft", ""));
        assertTrue(old.exists());
        new Vault(c).drop("draft");
        start();
        allIsThere();
    }

    // ---- what a person sees ----

    private static byte[] seal(String alias, String with, byte[] plain, int mode, byte[] iv) throws Exception {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(mode, new SecretKeySpec(FakeKeys.KEYS.get(alias), "AES"), new GCMParameterSpec(128, iv));
        cipher.updateAAD(Errands.bytes(with));
        return cipher.doFinal(plain);
    }

    /** The unfinished dictation is an hour old. */
    private void recent(File draft) throws Exception {
        byte[] sealed = Files.readAllBytes(draft.toPath()), iv = Arrays.copyOf(sealed, 12);
        JSONObject kept = new JSONObject(new String(seal(SPEECH, META, Arrays.copyOfRange(sealed, 12, sealed.length), Cipher.DECRYPT_MODE, iv), StandardCharsets.UTF_8));
        byte[] now = seal(SPEECH, META, Errands.bytes(kept.put("created", System.currentTimeMillis() - 3_600_000).toString()), Cipher.ENCRYPT_MODE, new byte[12]);
        try (var out = Files.newOutputStream(old.toPath())) { out.write(new byte[12]); out.write(now); }
    }

    /** Models as long as they should be, and empty. */
    private void models() throws Exception {
        for (String line : Files.readAllLines(Path.of(System.getProperty("java.io.tmpdir"), "hyvel-models"))) {
            String[] part = line.split("=");
            try (var f = new RandomAccessFile(new File(inside, part[0]), "rw")) { f.setLength(Long.parseLong(part[1])); }
        }
    }

    private static boolean has(KeyboardTest k, String start) { return k.surface.reader.all().stream().anyMatch(n -> n.name().contains(start)); }
    /** Some of it comes from other threads. */
    private static void wait(KeyboardTest k, String start) throws Exception {
        for (int i = 0; i < 100 && !has(k, start); i++) { Thread.sleep(10); org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(20)); k.settle(); }
    }
    private static String names(KeyboardTest k) { return k.surface.reader.all().stream().map(Reader.Node::name).toList().toString(); }

    /** Frames wait for the clock, or something that keeps moving would run it on. */
    private KeyboardTest keyboard() throws Exception {
        org.robolectric.shadows.ShadowChoreographer.setPaused(true);
        org.robolectric.shadows.ShadowChoreographer.setFrameDelay(java.time.Duration.ofMillis(8));
        keyboard = new KeyboardTest();
        keyboard.open(null, KeyboardTest.TEXT, "");
        return keyboard;
    }

    @Test public void theKeyboardGoesOnWhereItWas() throws Exception {
        models();
        recent(old);
        KeyboardTest k = keyboard();
        wait(k, "Paused. Continue recording");
        assertTrue("the unfinished dictation waits: " + names(k), has(k, "Paused. Continue recording"));
        nothingIsReadable();
        assertEquals(3, new Vault(c).all("sound").length);
    }

    @Test public void aTranscriptBeingReadIsThereToInsert() throws Exception {
        models();
        recent(new File(inside, "dictation-recovery/session-review.enc"));
        // The sound that is there belongs to the other draft.
        try (var f = new RandomAccessFile(new File(inside, "dictation-recovery/audio.enc"), "rw")) { f.setLength(0); }
        KeyboardTest k = keyboard();
        wait(k, "Half a thought.");
        assertTrue(names(k), has(k, "Half a thought."));
    }

    /** Swedish and German were in the app before this one. Here they come by themselves, and whatever is in the way, typing goes on. */
    @Test public void theWordsOfTheirLanguagesComeWithoutThemDoingAnything() throws Exception {
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new java.util.ArrayList<>());
        Errands.patience = 1;
        for (String how : new String[] {"online", "offline", "full"}) {
            unpack();
            Fetch.STUCK.clear();
            old.delete();
            Files.writeString(Hand.file().toPath(), new JSONObject(Hand.saved()).put("languages", new JSONArray(List.of("sv", "de"))).toString());
            boolean full = how.equals("full");
            if (full) Files.createSymbolicLink(Fetch.dir(c).toPath(), Path.of("/proc"));
            FetchTest.network(how.equals("offline") ? null : a -> Phoney.github(a, asked));
            keyboard = new KeyboardTest();
            keyboard.bare = true;
            keyboard.open(null, KeyboardTest.TEXT, "");
            Hand.settle();
            keyboard.type("ocg ihc ");
            assertEquals(how, "ocg ihc ", keyboard.text().toLowerCase(java.util.Locale.ROOT));
            if (full) { assertTrue("it tries again", FetchTest.run()); Files.delete(Fetch.dir(c).toPath()); Fetch.look(c); Hand.settle(); }
            FetchTest.network(a -> Phoney.github(a, asked));
            assertFalse(how, FetchTest.run());
            keyboard.read();
            keyboard.type("ocg ihc ");
            assertEquals(how, "ocg ihc och ich ", keyboard.text().toLowerCase(java.util.Locale.ROOT));
            assertNull(how, ShadowToast.getTextOfLatestToast());
            assertEquals(how + ": theirs is still theirs", "synthetic-gif-key", kept("gif key", GIPHY));
            keyboard.service.onDestroy();
            // What it still writes is this phone's, not the next one's.
            Hand.settle();
        }
        keyboard = null;
        FetchTest.network(null);
    }

    @Test public void theKeyboardHasTheClipsWordsAndEmoji() throws Exception {
        old.delete();
        KeyboardTest k = keyboard();
        Hand.settle();
        k.type("zorbleq");
        assertTrue("a saved word: " + names(k), has(k, "Zorblequa"));
        k.press("Clipboard");
        wait(k, "A recent copy");
        assertTrue(names(k), has(k, "A recent copy") && has(k, "See you in five."));
        k.press("Pinned");
        assertTrue(names(k), has(k, "A pin") && has(k, "Another pin"));
        k.press("Back");
        k.press("Emoji");
        wait(k, "grinning face");
        assertTrue(names(k), has(k, "shrimp"));
    }

    /** What `now` lacks of `was`, by its path. The new app leaves out whatever is as it would be anyway. */
    private static void missing(String at, JSONObject was, JSONObject now, java.util.List<String> out) throws Exception {
        for (var names = was.keys(); names.hasNext(); ) {
            String name = names.next();
            Object old = was.get(name), left = now == null ? null : now.opt(name);
            if (old instanceof JSONObject o) missing(at + name + ".", o, (JSONObject) left, out);
            else if (left == null || !left.toString().equals(old.toString())) out.add(at + name + "=" + old);
        }
    }

    @Test public void everySettingIsStillThereOnceOneOfThemChanged() throws Exception {
        JSONObject was = new JSONObject(Hand.saved());
        Hand h = new Hand(Hand.saved());
        h.press("Look");
        assertEquals("110%", ((android.widget.SeekBar) h.find("Key height")).getStateDescription());
        h.press("Number row");
        java.util.List<String> gone = new java.util.ArrayList<>();
        missing("", was, new JSONObject(Hand.saved()), gone);
        // The change, and what anyone has who never chose.
        assertEquals(java.util.List.of("language=auto", "autocorrect=true", "swipe=true", "learn_touch=true", "fast_taps=false", "learn_words=true", "android_dictionary=true", "share_dictionary=false",
                "clipboard.clear_on_lock=false", "clipboard.lock_screen=false", "clipboard.passwords=false", "clipboard.private=false", "clipboard.sensitive=false", "haptics=25", "vibration_style=hyvel", "release_tick=true",
                "gesture_ticks=true", "cursor_speed=100", "word_delete_ms=2000", "word_pause_ms=150", "word_delete_rate=3", "key_sound=true", "hold_ms=300", "delete_rate=20", "number_row=true", "wide_layout=split",
                "voice.consent_version=0", "voice.model=gpt-transcribe", "voice.mode=literal", "voice.cleanup_model=gpt-6-luna", "voice.cleanup_service_tier=auto", "voice.sentence_capitals=true", "voice.final_period=true"), gone);
    }

    @Test public void theSettingsAppHasTheKeysTheVocabularyAndTheSwitches() throws Exception {
        models();
        Hand h = new Hand(Hand.saved());
        h.press("Dictation");
        assertTrue(h.names().toString(), ((CompoundButton) h.find("Dictation")).isChecked());
        h.press("Names and words");
        assertEquals("Hyvel\nsmögen räkor", ((android.widget.EditText) h.find("Names and phrases")).getText().toString());
        h.press("Cancel");
        h.press("Back");
        h.press("Toolbar");
        assertNotNull(h.names().toString(), h.find("API key (saved)"));
        h.press("Back");
        h.press("Words");
        assertNotNull(h.names().toString(), h.find("Zorblequa"));
        h.press("Back");
        h.press("About");
        assertTrue(((CompoundButton) h.find("Notify about updates")).isChecked());
    }
}
