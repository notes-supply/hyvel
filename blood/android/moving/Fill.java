package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import android.content.Context;
import android.util.AtomicFile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import supply.notes.keys.FakeKeys;

/**
 * The old app, writing what someone's phone could hold: its own classes write every file, and its own core makes and checks
 * what is in them. All of it is made up. `fill.sh` packs it for the tests of the app that takes over.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class Fill {
    private final Context c = RuntimeEnvironment.getApplication();

    private static JSONObject ok(JSONObject answer) { assertTrue(answer.toString(), answer.optBoolean("ok")); return answer; }

    /** A draft as the old core wrote it once it has taken this one in. */
    private static String draft(String settings, JSONObject options, String phase, String original, String cleaned, String text) throws Exception {
        long session = NativeCore.create(settings, false);
        NativeCore.call(session, "voice_restore", "snapshot", new JSONObject().put("version", 2).put("phase", phase).put("options", options)
                .put("original", original).put("cleaned", cleaned == null ? JSONObject.NULL : cleaned).put("text", text).toString());
        String snapshot = NativeCore.read("voice_snapshot", "handle", session);
        NativeCore.destroy(session);
        assertFalse(snapshot.isEmpty());
        return snapshot;
    }

    @Test public void fill() throws Exception {
        FakeKeys.install();
        File inside = c.getNoBackupFilesDir();
        // Settings, each stored as the settings screen does it.
        UserSettings s = new UserSettings(new ConfigStore(c));
        assertNull(s.set("languages", new JSONArray(List.of("sv", "en"))));
        assertNull(s.set("writing_style", "casual"));
        assertNull(s.set("keyboard_height", 110));
        assertNull(s.set("shortcuts", new JSONObject().put("base:q", "=>")));
        assertNull(s.setTheme("nord", new JSONObject().put("radius", "3")));
        assertNull(s.set("clipboard_history", true));
        assertNull(s.set("clipboard.retention", "forever"));
        assertNull(s.set("gif_search", true));
        assertNull(s.set("voice.endpoint", "https://speech.example.com/v1/"));
        assertNull(s.set("voice.cleanup_prompt", "Keep it short."));
        // Agreed to the cloud once, then went to a model on the phone and stayed there.
        assertNull(s.setVoice("cloud", true));
        assertEquals(SecretStore.SaveResult.SAVED, new SecretStore(c).save(s.voiceEndpoint(), "synthetic-voice-key"));
        assertNull(s.setVoice("tiny", true));
        assertTrue(new ConfigStore(c).finishDiscard(VoiceRecoveryFiles.of(c), ConfigStore.discardVersion()));
        String settings = s.json();

        // Words: accepted, preferred, never corrected and hidden, and the copy an import leaves.
        ok(NativeCore.ask("load_stored_vocab", "vocab", null));
        for (String change : new String[] {"{\"op\":\"accept\",\"word\":\"Zorblequa\"}", "{\"op\":\"prefer\",\"word\":\"github\",\"form\":\"GitHub\"}",
                "{\"op\":\"never_correct\",\"word\":\"teh\"}", "{\"op\":\"suppress\",\"word\":\"mirvexo\"}", "{\"op\":\"observe\",\"word\":\"halvkänd\"}"}) ok(NativeCore.ask("vocab_apply", "change", change));
        File words = new File(c.getFilesDir(), "personal-vocab.json");
        AppData.write(new AtomicFile(words), NativeCore.read("export_vocab"));
        AppData.write(new AtomicFile(new File(inside, "personal-vocab-before-import.json")), "{\"version\":2,\"accepted\":{\"before\":{\"display\":\"before\",\"count\":1,\"origin\":\"saved\"}}}");

        assertEquals(SecretStore.SaveResult.SAVED, SecretStore.gifs(c).save(GifSearch.API, "synthetic-gif-key"));

        // Clips, as the core gives them back once it has read them.
        JSONObject clips = NativeCore.ask("filter_clipboard", "settings", settings, "pinned", "[\"A pin\",\"Another pin\"]",
                "recent", "[{\"text\":\"A recent copy\",\"source\":{\"locked\":false,\"password\":false,\"private\":false},\"at\":{\"wall\":1700000000000,\"time\":5000,\"boot\":7}}]",
                "boot", 7, "time", 9000L, "wall", 1700000004000L);
        ClipboardFiles files = new ClipboardFiles(c);
        files.pins(clips.getString("pinned"));
        files.recents(clips.getString("recent"));
        var read = new java.util.concurrent.CompletableFuture<String>();
        files.load((pins, recents) -> read.complete(pins + recents));
        assertTrue(read.get().contains("Another pin") && read.get().contains("A recent copy"));

        assertNull(new SpeechHints(inside).save(List.of(), new JSONArray(List.of("Hyvel", "smögen räkor"))));

        // Finished dictations, and one that isn't.
        VoiceRecoveryFiles voice = VoiceRecoveryFiles.of(c);
        long session = NativeCore.create(settings, false);
        NativeCore.call(session, "voice_transcripts", "saved", "[{\"original\":\"see you in five\",\"cleaned\":\"See you in five.\",\"version\":\"cleaned\"},{\"original\":\"an older one\",\"cleaned\":null,\"version\":\"original\"}]");
        voice.saveTranscripts(NativeCore.read("voice_transcripts", "handle", session));
        NativeCore.destroy(session);
        JSONObject options = new JSONObject(settings).getJSONObject("voice").put("mode", "clean");
        String place = VoiceContext.snapshot(1, 0, "org.example.notes", "prose");
        long made = 1_800_000_000_000L;
        // First one that is being read back, set aside for a test of its own.
        voice.start("00000000-0000-0000-0000-000000000001", draft(settings, options, "review", "half a thought", "Half a thought.", "Half a thought."), place, made);
        File held = new File(inside, "dictation-recovery");
        Files.move(new File(held, "session.enc").toPath(), new File(held, "session-review.enc").toPath());
        voice.delete(null);
        String id = "00000000-0000-0000-0000-000000000002";
        voice.start(id, draft(settings, options, "audio", "", null, ""), place, made);
        short[] sound = new short[2 * VoiceSignal.RATE + 4000];
        for (int i = 0; i < sound.length; i++) sound[i] = (short) (i % 500 * 20 - 5000);
        voice.append(id, sound, sound.length);
        voice.flush(id);

        // What isn't sealed: recent emoji, updates, the typing log's switch.
        c.getSharedPreferences("hyvel-ui", Context.MODE_PRIVATE).edit().putString("recent_emoji", NativeCore.read("emoji_recent_merge", "newest", "😀", "older", "🦐\u0001👍🏽")).commit();
        org.robolectric.Shadows.shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS);
        assertTrue(UpdateJob.enable(c));
        DatasetRecorder.get(c).setEnabled(true);
        Diagnostics.checkpoint(c);
        // Models, by the names the old app gave them. The tests make them as long as they should be.
        String own = "local-base.en-147964211-" + "a1".repeat(32);
        assertNotNull(SpeechModel.find(own));
        StringBuilder names = new StringBuilder();
        for (String model : new String[] {"tiny", "whistle", "whisper", "parakeet", own}) names.append(SpeechModel.find(model).file(inside).getName()).append('=').append(SpeechModel.find(model).size()).append('\n');
        // What typing taught and the log: other parts of the new app read them, so nothing here may touch them.
        Files.writeString(new File(inside, "typing-learning").toPath(), "HYL1 made up");
        Files.createDirectories(new File(inside, "personal-dataset").toPath());
        Files.writeString(new File(inside, "personal-dataset/seg-1.jsonl").toPath(), "{\"made\":\"up\"}\n");
        // Only copies: models unpacked from the APK, and a download that never ended.
        Files.createDirectories(new File(inside, "typing/0123456789abcdef").toPath());
        Files.writeString(new File(inside, "typing/0123456789abcdef/en.hextm").toPath(), "unpacked");
        Files.writeString(new File(inside, "speech-123.part").toPath(), "half a model");

        Path to = Path.of(System.getenv("FILL"));
        Files.writeString(to.resolve("models"), names);
        FakeKeys.write(to.resolve("keys").toFile());
        for (File dir : new File[] {c.getFilesDir(), inside, new File(c.getDataDir(), "shared_prefs")}) {
            try (var all = Files.walk(dir.toPath())) {
                for (Path from : (Iterable<Path>) all::iterator) {
                    Path here = to.resolve("data").resolve(c.getDataDir().toPath().relativize(from).toString());
                    if (Files.isDirectory(from)) Files.createDirectories(here); else Files.copy(from, here);
                }
            }
        }
    }
}
