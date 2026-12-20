package supply.notes.devkeyboard;

import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import java.io.*;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.List;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import static org.junit.Assert.*;

/**
 * The encrypted recovery draft keeps a dictation's audio and text across
 * process death, and never silently loses, overwrites or exposes it. Real
 * AES-GCM and filesystem; no microphone or provider.
 */
public class VoiceRecoveryFilesTest {
    @Rule public TemporaryFolder tmp = new TemporaryFolder();
    private static final long NOW = 1_800_000_000_000L;
    private static final String ID = "1b4e28ba-2fa1-11d2-883f-0016d3cca427";

    private final SecretKey key = newKey();

    private static SecretKey newKey() {
        try {
            KeyGenerator generator = KeyGenerator.getInstance("AES");
            generator.init(256);
            return generator.generateKey();
        } catch (Exception e) { throw new AssertionError(e); }
    }

    final class Metadata implements VoiceRecoveryFiles.Metadata {
        final File file;
        boolean failWrite, failDelete;
        Metadata(String name) { file = new File(tmp.getRoot(), name); }
        @Override public byte[] read() throws IOException {
            try (FileInputStream in = new FileInputStream(file)) { return in.readAllBytes(); }
        }
        @Override public void write(byte[] bytes) throws IOException {
            if (failWrite) throw new IOException("Synthetic disk failure");
            Files.write(file.toPath(), bytes);
        }
        @Override public void delete() throws IOException {
            if (failDelete) throw new IOException("Synthetic disk failure");
            Files.deleteIfExists(file.toPath());
        }
        @Override public void setAside() throws IOException {
            Files.move(file.toPath(), new File(file.getPath() + ".unreadable").toPath());
        }
    }
    Metadata metadata, transcripts;
    File audio;
    @Before public void files() {
        metadata = new Metadata("metadata.enc");
        transcripts = new Metadata("transcripts.enc");
        audio = new File(tmp.getRoot(), "audio.enc");
    }
    VoiceRecoveryFiles store() { return new VoiceRecoveryFiles(audio, metadata, transcripts, () -> key); }

    @Test public void liveHandoffCommitsTheTailBeforeUseAndChecksTheDraft() throws Exception {
        var files = store();
        files.start(ID, "recording", "", NOW);
        short[] clip = samples(VoiceSignal.RATE + 345, 2);
        files.append(ID, clip, clip.length);
        expectIo(() -> files.finishRecording("not this draft"));
        assertEquals(clip.length, files.finishRecording(ID));
        var recovered = store();
        assertNotNull(recovered.load(NOW));
        assertArrayEquals(clip, recovered.audio(ID));
        files.delete(ID);
        expectIo(() -> files.finishRecording(ID));
    }

    static short[] samples(int count, int offset) {
        short[] values = new short[count];
        for (int i = 0; i < count; i++) values[i] = (short) (i * 13 + offset);
        return values;
    }
    static void expectIo(Throwing action) throws Exception {
        try { action.run(); fail("expected storage rejection"); }
        catch (IOException expected) { /* data remains owned */ }
    }
    interface Throwing { void run() throws Exception; }

    @Test public void speechHintsStayEncryptedAndSeparateFromTheJournal() throws Exception {
        Metadata file = new Metadata("hints.enc");
        SpeechHints hints = new SpeechHints(file, () -> key);
        assertTrue(hints.read().isEmpty());
        org.json.JSONArray words = new org.json.JSONArray().put("Hyvel").put("New York");
        assertNull(hints.save(List.of(), words));
        assertFalse(new String(file.read(), java.nio.charset.StandardCharsets.ISO_8859_1).contains("Hyvel"));
        store().discardForChange(false);
        var saved = new SpeechHints(file, () -> key).read();
        assertEquals(List.of("Hyvel", "New York"), saved);
        assertArrayEquals(new String[]{"Hyvel", "New York"}, hints.available());
        file.failWrite = true;
        expectIo(() -> hints.save(saved, new org.json.JSONArray().put("Other")));
        assertEquals(saved, hints.read());
        assertNull(hints.save(saved, new org.json.JSONArray()));
        assertFalse(file.file.exists());
    }

    @Test public void savingAnOlderVocabularyRequiresReviewOfTheCurrentList() throws Exception {
        Metadata file = new Metadata("hints.enc");
        var first = new SpeechHints(file, () -> key);
        var second = new SpeechHints(file, () -> key);
        var original = first.read();
        var mine = new org.json.JSONArray().put("Elin");
        var theirs = new org.json.JSONArray().put("Flynn");
        var clear = new org.json.JSONArray();
        assertNull(second.save(original, theirs));
        byte[] before = file.read();
        assertNull(first.save(original, theirs));
        assertArrayEquals(before, file.read());
        var conflict = first.save(original, mine);
        assertEquals(List.of("Flynn"), conflict.saved());
        assertEquals(conflict, first.save(original, clear));
        assertArrayEquals(before, file.read());
        assertNull(second.save(conflict.saved(), clear));
        assertNull(first.save(conflict.saved(), clear));
        assertTrue(first.save(conflict.saved(), mine).saved().isEmpty());
        assertFalse(file.file.exists());
        assertNull(first.save(List.of(), mine));
        assertEquals(List.of("Elin"), second.read());
    }

    @Test public void engineSwitchRetainsRecentsButVoiceOffDiscardsAllPendingRecovery() throws Exception {
        for (boolean keepRecent : new boolean[]{true, false}) {
            VoiceRecoveryFiles first = store();
            first.start(ID, "review", "", NOW);
            first.append(ID, samples(VoiceSignal.RATE, 7), VoiceSignal.RATE);
            first.saveTranscripts("[\"recent\"]");
            // The settings process may have no live keyboard and no loaded draft.
            store().discardForChange(keepRecent);
            VoiceRecoveryFiles reopened = store();
            assertNull(reopened.load(NOW));
            assertFalse(audio.exists());
            assertFalse(metadata.file.exists());
            assertEquals(keepRecent ? "[\"recent\"]" : "[]", reopened.transcripts());
            assertEquals(keepRecent, transcripts.file.exists());
        }
    }

    @Test public void processDeathBetweenConsentAndDeletionReplaysOnceBeforeRecovery() throws Exception {
        ConfigStore prefs = new ConfigStore(tmp.getRoot(), s -> s);
        VoiceRecoveryFiles first = store();
        first.start(ID, "review", "", NOW);
        first.saveTranscripts("[\"recent\"]");
        long old = ConfigStore.discardVersion();
        assertNull(prefs.save("{\"voice\":{\"engine\":\"tiny\"}}", ConfigStore.Discard.DRAFT));
        assertFalse(prefs.finishDiscard(first, old));
        assertNotNull(first.load(NOW));
        // A later settings write goes through the core and drops host fields.
        String changed = "{\"theme\":\"nord\"}";
        assertNull(prefs.save(changed));
        ConfigStore reopened = new ConfigStore(tmp.getRoot(), s -> s);
        assertTrue(reopened.finishDiscard(store(), ConfigStore.discardVersion()));
        assertNull(store().load(NOW));
        assertEquals("[\"recent\"]", store().transcripts());
        assertEquals(changed, reopened.read());
        store().start(ID, "new", "", NOW);
        assertTrue(reopened.finishDiscard(store(), ConfigStore.discardVersion()));
        assertEquals("new", store().load(NOW).snapshot());

        // Turning off cannot be weakened by a later switch before cleanup runs.
        assertNull(reopened.save("{}", ConfigStore.Discard.ALL));
        assertNull(reopened.save(changed, ConfigStore.Discard.DRAFT));
        metadata.failDelete = true;
        expectIo(() -> prefs.finishDiscard(store(), ConfigStore.discardVersion()));
        assertEquals("[]", store().transcripts());
        metadata.failDelete = false;
        assertTrue(prefs.finishDiscard(store(), ConfigStore.discardVersion()));
        assertNull(store().load(NOW));
        assertEquals("[]", store().transcripts());
        assertEquals(changed, prefs.read());
    }

    @Test public void reopenAfterDeathKeepsCompleteSecondsAndDropsATornAppend() throws Exception {
        VoiceRecoveryFiles first = store();
        var draft = first.start(ID, "synthetic snapshot", "{\"field\":\"text\"}", NOW);
        short[] captured = samples(VoiceSignal.RATE + 517, 17);
        first.append(draft.id(), captured, captured.length);
        assertFalse("encrypted at rest", new String(metadata.read(), java.nio.charset.StandardCharsets.UTF_8).contains("synthetic snapshot"));
        // Abrupt process death: the unfinished subsecond chunk is not yet durable.
        VoiceRecoveryFiles reopened = store();
        assertEquals(draft, reopened.load(NOW + 1000));
        assertArrayEquals(Arrays.copyOf(captured, VoiceSignal.RATE), reopened.audio(draft.id()));
        short[] tail = samples(333, 29);
        reopened.append(draft.id(), tail, tail.length);
        reopened.flush(draft.id());
        long complete = audio.length();
        try (DataOutputStream out = new DataOutputStream(new FileOutputStream(audio, true))) {
            out.writeInt(200); out.write(new byte[37]); // death during the next append
        }
        VoiceRecoveryFiles again = store();
        again.load(NOW + 2000);
        short[] expected = Arrays.copyOf(captured, VoiceSignal.RATE + tail.length);
        System.arraycopy(tail, 0, expected, VoiceSignal.RATE, tail.length);
        assertArrayEquals("resume neither loses nor duplicates", expected, again.audio(draft.id()));
        assertEquals("the torn append is removed before resume", complete, audio.length());
    }

    @Test public void theOriginalSurvivesAFailedWriteAndAnOldDraftNeverOverwritesItsReplacement() throws Exception {
        VoiceRecoveryFiles files = store();
        var old = files.start(ID, "audio only", "", NOW);
        assertTrue(files.checkpoint(old.id(), "original transcript"));
        metadata.failWrite = true;
        expectIo(() -> files.checkpoint(old.id(), "cleaned transcript"));
        metadata.failWrite = false;
        assertEquals("original transcript", store().load(NOW).snapshot());

        files.delete(old.id());
        var next = files.start(java.util.UUID.randomUUID().toString(), "new", "", NOW + 1);
        files.append(old.id(), new short[] {8, 9}, 2);
        files.flush(old.id());
        assertFalse(files.checkpoint(old.id(), "late old result"));
        files.delete(old.id());
        assertEquals(next, files.load(NOW + 1));
        assertEquals(0, files.audio(next.id()).length);
        expectIo(() -> files.start(ID, "must not overwrite unfinished", "", NOW + 2));
    }

    /** Recent transcripts outlive the draft, encrypted; an unreadable list is set aside, not overwritten. */
    @Test public void recentTranscriptsAreKeptEncryptedAndAnUnreadableListIsSetAside() throws Exception {
        VoiceRecoveryFiles files = store();
        assertEquals("[]", files.transcripts());
        String list = "[{\"original\":\"never lost\",\"cleaned\":null,\"edited\":null,\"version\":\"original\"}]";
        files.saveTranscripts(list);
        assertFalse("encrypted at rest", new String(transcripts.read(), java.nio.charset.StandardCharsets.UTF_8).contains("never lost"));
        files.start(ID, "audio only", "", NOW);
        files.delete(ID);
        assertEquals("a discarded draft keeps the transcripts", list, store().transcripts());
        byte[] sealed = transcripts.read();
        sealed[sealed.length - 1] ^= 1;
        Files.write(transcripts.file.toPath(), sealed);
        expectIo(() -> store().transcripts());
        assertTrue("set aside", new File(transcripts.file.getPath() + ".unreadable").exists());
        assertEquals("[]", store().transcripts());
        store().saveTranscripts(list);
        assertEquals(list, store().transcripts());
    }

    @Test public void tamperingOrAnotherKeyFailsClosedWithoutDeletingTheDraft() throws Exception {

        VoiceRecoveryFiles files = store();
        files.start(ID, "unfinished", "", NOW);
        expectIo(() -> new VoiceRecoveryFiles(audio, metadata, transcripts, VoiceRecoveryFilesTest::newKey).load(NOW));
        byte[] meta = metadata.read();
        meta[meta.length - 1] ^= 1;
        Files.write(metadata.file.toPath(), meta);
        VoiceRecoveryFiles blocked = store();
        expectIo(() -> blocked.load(NOW));
        expectIo(() -> blocked.start(ID, "new", "", NOW));
        assertArrayEquals("nothing overwritten", meta, metadata.read());
    }
}
