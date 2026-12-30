package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.provider.Settings;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.io.File;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** Getting a model onto the phone, and Android's side of turning dictation on. What the page asks for is tested in Blood. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35, qualifiers = "w411dp-h891dp-420dpi")
public final class VoiceTest {
    private static final String AT = "https://huggingface.co/a/model", RECORD = android.Manifest.permission.RECORD_AUDIO;
    private final Context app = RuntimeEnvironment.getApplication();
    private final File inside = app.getNoBackupFilesDir();
    /** What the errands said: how it ended, or how much was here. */
    private final List<String> told = Collections.synchronizedList(new ArrayList<>());
    private final List<String> asked = Collections.synchronizedList(new ArrayList<>());

    @Before public void begin() { Errands.patience = 1; TypingLog.one = null; }
    @After public void end() { Phoney.server(null); }

    private static String digest(String s) throws Exception { return java.util.HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(s.getBytes(StandardCharsets.ISO_8859_1))); }

    /** Asks for `whole`, of which the server gives `answers`, one for each request. */
    private int get(String whole, String... answers) throws Exception {
        told.clear();
        asked.clear();
        Phoney.server(a -> {
            // Nobody else's business is counted here.
            if (!a.url().equals(AT)) return "";
            asked.add(a.with().getOrDefault("Range", ""));
            return asked.size() <= answers.length ? answers[asked.size() - 1] : "";
        });
        new Errands(app, (what, n, text) -> { assertEquals("model", text); told.add(what + " " + n); }).run(31, 0, new String[] {AT, "model", whole.length() + "", digest(whole), "parakeet"});
        Errands.MODELS.submit(() -> {}).get();
        String last = told.get(told.size() - 1);
        assertTrue(last, last.startsWith("28 "));
        return Integer.parseInt(last.substring(3));
    }

    @Test public void aHelperNeedsNoTrialButAModelDoes() {
        assertTrue(Speech.works(app, new File(inside, "nothing"), ""));
        assertFalse(Speech.works(app, new File(inside, "nothing"), "tinyasr a b"));
    }

    private String here() { String[] all = inside.list((d, n) -> n.startsWith("model") || n.startsWith("older")); java.util.Arrays.sort(all); return String.join(" ", all); }

    @Test public void aModelGoesOnWhereTheLineBrokeAndIsTriedBeforeItIsUsed() throws Exception {
        String whole = "0123456789".repeat(300_000);
        Files.writeString(new File(inside, "older.part").toPath(), "half of another");
        assertEquals(0, get(whole, Phoney.broken(whole.substring(0, 1_500_000)), "", whole.substring(1_500_000)));
        assertEquals(List.of("", "bytes=1500000-", "bytes=1500000-"), asked);
        assertEquals(whole, Files.readString(new File(inside, "model").toPath()));
        assertEquals("nothing half is left", "model", here());
        assertTrue(told.toString(), told.contains("27 3000000"));
    }

    @Test public void aMissingModelKeepsItsBytesAndRetriesTheRange() throws Exception {
        String whole = "abcdefghij".repeat(100);
        assertEquals(Errands.WORKS, get(whole, Phoney.broken(whole.substring(0, 400)), Phoney.MISSING, Phoney.GONE, whole.substring(400)));
        assertEquals(List.of("", "bytes=400-", "bytes=400-", "bytes=400-"), asked);
    }

    @Test public void aRefusedRangeStartsOverAndAnIgnoredRangeResetsProgress() throws Exception {
        String whole = "abcdefghij".repeat(100);
        assertEquals(Errands.WORKS, get(whole, Phoney.broken(whole.substring(0, 400)), Phoney.RANGE, whole));
        assertEquals(List.of("", "bytes=400-", ""), asked);
        assertEquals(Errands.WORKS, get(whole, Phoney.broken(whole.substring(0, 400)), Phoney.WHOLE + whole));
        assertEquals("27 0", told.get(told.indexOf("27 400") + 1));
    }

    @Test public void whatIsHereStaysWhenTheConnectionIsLostForGood() throws Exception {
        String whole = "abcdefghij".repeat(100);
        assertEquals(1, get(whole, Phoney.broken(whole.substring(0, 400))));
        assertEquals("after " + asked + " and " + told, "model.part", here());
        // Another day.
        assertEquals(0, get(whole, whole.substring(400)));
        assertEquals("bytes=400-", asked.get(0));
        assertEquals("model", here());
    }

    @Test public void somethingElseOrAModelThisPhoneCannotRunIsThrownAway() throws Exception {
        assertEquals(4, get("expected", "tampered"));
        assertEquals("", here());
        assertEquals(3, get("unfit for this", "unfit for this"));
        assertEquals("", here());
    }

    @Test public void aModelThatIsGivenUpSaysNothingMore() throws Exception {
        var gate = new java.util.concurrent.CountDownLatch(1);
        Phoney.server(a -> { try { gate.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); } return "0123"; });
        Errands errands = new Errands(app, (what, n, text) -> told.add(what + " " + n));
        errands.run(31, 0, new String[] {AT, "model", "4", digest("0123"), "parakeet"});
        errands.run(32, 0, new String[] {""});
        gate.countDown();
        Errands.MODELS.submit(() -> {}).get();
        assertEquals("[]", told.toString());
        assertEquals("", here());
    }

    @Test public void aModelApartThatAndroidRefusesToRunIsUnfitAndLetGoOfOnce() throws Exception {
        File picked = new File(inside, "picked");
        Files.writeString(picked.toPath(), "a model");
        List<String> did = new ArrayList<>();
        Context refuses = new android.content.ContextWrapper(app) {
            @Override public boolean bindIsolatedService(Intent i, int flags, String name, java.util.concurrent.Executor by, android.content.ServiceConnection to) { did.add("bind"); return false; }
            @Override public void unbindService(android.content.ServiceConnection from) { did.add("unbind"); }
        };
        assertFalse(Speech.works(refuses, picked, "own whisper"));
        assertEquals(List.of("bind", "unbind"), did);
    }

    /** Whisper Tiny, as large as it is and with nothing in it. */
    private void tiny() throws Exception { try (var f = new RandomAccessFile(new File(inside, "tiny-818710568da3"), "rw")) { f.setLength(32152673); } }

    @Test public void oneTapUsesWhatIsHereAndAsksForTheMicrophone() throws Exception {
        tiny();
        // They never chose; an older Hyvel wrote the rest.
        Hand h = new Hand("{\"voice\":{\"engine\":\"whisper\"}}");
        h.press("Dictation");
        h.press("Dictation");
        assertTrue(Hand.saved(), Hand.saved().contains("\"enabled\":true") && Hand.saved().contains("\"engine\":\"tiny\""));
        var screen = Shadows.shadowOf(h.screen.get());
        assertEquals(RECORD, screen.getLastRequestedPermission().requestedPermissions[0]);
        // They say no. What is left is one button, and it asks again.
        int code = screen.getLastRequestedPermission().requestCode;
        h.screen.get().onRequestPermissionsResult(code, new String[] {RECORD}, new int[] {PackageManager.PERMISSION_DENIED});
        assertFalse("Android's own page doesn't open by itself", opened(screen).contains(Settings.ACTION_APPLICATION_DETAILS_SETTINGS));
        h.press("Allow the microphone");
        // Refused for good: Android says no at once, and shows nothing.
        h.screen.get().onRequestPermissionsResult(code, new String[] {RECORD}, new int[] {PackageManager.PERMISSION_DENIED});
        assertTrue(opened(screen).contains(Settings.ACTION_APPLICATION_DETAILS_SETTINGS));
        Shadows.shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(RECORD);
        h.screen.pause().resume();
        Hand.settle();
        assertNull(h.names().toString(), h.find("Allow the microphone"));
        assertFalse("it was opened from the home screen", h.screen.get().isFinishing());
    }

    @Test public void aModelThatArrivesWhenNobodyLooksIsInUse() throws Exception {
        Hand h = new Hand("{\"languages\":[\"en\"]}");
        h.press("Dictation");
        h.press("Other choices");
        // The download has its own tests. Here it only has to be under way.
        var gate = new java.util.concurrent.CountDownLatch(1);
        Errands.MODELS.submit(() -> { gate.await(); return null; });
        Phoney.server(a -> "");
        h.act(h.find("Parakeet"));
        SettingsActivity screen = h.screen.get();
        h.screen.pause().stop().destroy();
        var tell = SettingsActivity.class.getDeclaredMethod("tell", int.class, long.class, String.class);
        tell.setAccessible(true);
        tell.invoke(screen, 28, 0L, "parakeet-7dd44c74a331");
        gate.countDown();
        assertTrue(Hand.saved(), Hand.saved().contains("\"engine\":\"parakeet\"") && Hand.saved().contains("\"enabled\":true"));
    }

    /** Every screen that was asked for since. Android's question is one, too. */
    private static List<String> opened(org.robolectric.shadows.ShadowActivity from) {
        List<String> out = new ArrayList<>();
        for (Intent i; (i = from.getNextStartedActivity()) != null; ) out.add(i.getAction());
        return out;
    }
}
