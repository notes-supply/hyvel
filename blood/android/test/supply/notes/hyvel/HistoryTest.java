package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.content.Context;
import android.database.sqlite.SQLiteDatabase;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;

import supply.notes.keys.FakeKeys;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class HistoryTest {
    private final Context c = RuntimeEnvironment.getApplication();
    private final Vault vault = new Vault(c);
    private final History history = new History(c);

    @Before public void begin() {
        Phoney.server(null);
        FakeKeys.install();
        keep("recent");
    }

    @After public void end() {
        Phoney.server(null);
        Moving.did = () -> {};
        FakeKeys.remove();
    }

    private void keep(String period) {
        assertNull(Errands.replace(new File(c.getFilesDir(), "settings.json"), "{\"voice\":{\"enabled\":true,\"consent_version\":1,\"keep\":\"" + period + "\"}}"));
    }

    private SQLiteDatabase database() { return SQLiteDatabase.openOrCreateDatabase(vault.file("dictations.db"), null); }

    private byte[] sealed(long stamp) {
        try (var db = database(); var cursor = db.rawQuery("SELECT entry FROM said WHERE stamp=?", new String[]{Long.toString(stamp)})) {
            assertTrue(cursor.moveToNext());
            return cursor.getBlob(0);
        }
    }

    private void oldList() throws Exception {
        JSONArray old = new JSONArray();
        for (int i = 0; i < 20; i++) old.put(new JSONObject().put("original", "made up " + i).put("version", "original"));
        vault.write("transcripts", "", old.toString());
    }

    @Test public void oldListMovesOnceAndEachNewDictationChangesOnlyOneRow() throws Exception {
        oldList();
        long first = vault.file("transcripts").lastModified();
        assertEquals(20, new JSONArray(history.recent()).length());
        assertFalse(vault.file("transcripts").exists());
        byte[] before = sealed(first);
        assertFalse(new String(before).contains("made up"));
        history.save("[{\"original\":\"one more\",\"stamp\":" + (first + 1) + "}]");
        assertArrayEquals(before, sealed(first));
        assertEquals(20, history.count(false));
        assertFalse(history.recent().contains("made up 19"));
        keep("all");
        history.save("[{\"original\":\"very old\",\"stamp\":1}]");
        assertEquals(21, history.count(false));
        assertEquals(20, new JSONArray(history.recent()).length());
        keep("month");
        assertEquals(20, history.count(false));
        history.delete(first);
        assertEquals(19, history.count(false));
        history.delete(0);
        assertEquals(0, history.count(false));
    }

    private static final class Killed extends Error {}

    @Test public void aRestartAfterEachMigrationWriteKeepsTheWholeListExactlyOnce() throws Exception {
        oldList();
        int[] steps = {0};
        Moving.did = () -> steps[0]++;
        history.recent();
        Moving.did = () -> {};
        assertTrue(steps[0] >= 24);
        for (int step = 1; step <= steps[0]; step++) {
            history.delete(0);
            oldList();
            int[] left = {step};
            Moving.did = () -> { if (--left[0] == 0) throw new Killed(); };
            try { assertThrows(Killed.class, history::recent); }
            finally { Moving.did = () -> {}; }
            var next = new History(c);
            var all = new JSONArray(next.recent());
            assertEquals(20, next.count(false));
            for (int i = 0; i < 20; i++) assertEquals("made up " + i, all.getJSONObject(i).getString("original"));
            assertFalse(vault.file("transcripts").exists());
        }
    }

    @Test public void aSwappedOrTruncatedEntryIsSkippedEverywhereAndCountedInTheExport() throws Exception {
        history.save("""
            [{"stamp":1,"original":"first"},{"stamp":2,"original":"second"},{"stamp":3,"original":"third"},{"stamp":4,"original":"last"}]
            """);
        try (var db = database()) {
            db.execSQL("UPDATE said SET entry=(SELECT entry FROM said WHERE stamp=1) WHERE stamp=2");
            db.execSQL("UPDATE said SET entry=x'00' WHERE stamp=3");
        }
        var recent = new JSONArray(history.recent());
        assertEquals(2, recent.length());
        assertEquals("last", recent.getJSONObject(0).getString("original"));
        assertEquals("first", recent.getJSONObject(1).getString("original"));
        assertEquals(2, new JSONObject(history.page("", 0)).getJSONArray("rows").length());
        assertEquals(1, new JSONObject(history.page("FIRST", 0)).getJSONArray("rows").length());
        var zip = new java.io.ByteArrayOutputStream();
        history.archive(zip);
        var files = new java.util.HashMap<String, String>();
        try (var in = new java.util.zip.ZipInputStream(new java.io.ByteArrayInputStream(zip.toByteArray()))) {
            for (var entry = in.getNextEntry(); entry != null; entry = in.getNextEntry()) files.put(entry.getName(), Errands.text(in, 100000));
        }
        assertEquals(2, files.get("dictations.jsonl").lines().count());
        assertTrue(files.get("GUIDE.md").contains("left out of this export: 2"));
    }

    @Test public void aShorterTimeCountsOnlyWhatWillBeDeletedAndWaitsForConsent() throws Exception {
        keep("all");
        JSONArray rows = new JSONArray();
        long now = System.currentTimeMillis();
        for (int i = 0; i < 23; i++) rows.put(new JSONObject().put("original", "made up " + i).put("stamp", now - i));
        rows.put(new JSONObject().put("original", "older").put("stamp", 1));
        history.save(rows.toString());
        Hand h = new Hand(null);
        h.press("Dictation");
        h.press("Keep dictations: Last 20");
        assertTrue(h.names().toString(), h.says("Delete 4 dictations?"));
        h.press("Cancel");
        assertEquals(24, history.count(false));
        h.press("Keep dictations: 30 days");
        assertTrue(h.names().toString(), h.says("Delete 1 dictation?"));
        assertEquals(24, history.count(false));
        h.press("Delete");
        assertEquals(23, history.count(false));
        h.press("Keep dictations: Until I delete them");
        assertFalse(h.says("Delete"));
        assertEquals(23, history.count(false));
        h.press("Keep dictations: Last 20");
        h.press("Delete");
        assertEquals(20, history.count(false));
    }

    private boolean remains(byte[] sealed) throws Exception {
        var hex = java.util.HexFormat.of();
        String marker = hex.formatHex(sealed, 12, 44);
        for (File file : vault.all("dictations.db")) {
            if (hex.formatHex(Files.readAllBytes(file.toPath())).contains(marker)) return true;
        }
        return false;
    }

    @Test public void deletedCiphertextIsGoneFromTheDatabaseAndItsJournal() throws Exception {
        keep("all");
        JSONArray rows = new JSONArray();
        for (int i = 1; i <= 25; i++) rows.put(new JSONObject().put("original", "sample " + i + " long enough ".repeat(100)).put("stamp", i));
        history.save(rows.toString());
        byte[] one = sealed(1), two = sealed(2), last = sealed(25);
        assertTrue(remains(one) && remains(two) && remains(last));
        history.delete(1);
        assertFalse(remains(one));
        assertTrue(remains(two));
        keep("recent");
        assertEquals(20, history.count(false));
        assertFalse(remains(two));
        assertTrue(remains(last));
        history.delete(0);
        assertFalse(remains(last));
        assertFalse(vault.file("dictations-key").exists());
    }

    @Test public void aLateEditDoesNotBringBackADeletedDictation() throws Exception {
        String row = "{\"stamp\":321,\"original\":\"deleted\"}";
        history.save("[" + row + "]");
        vault.write("draft", "", "{\"words\":" + row + "}");
        history.delete(321);
        history.save("=" + row);
        assertEquals("[]", history.recent());
        assertFalse(vault.file("draft").exists());
    }

    @Test public void aFullPhoneDoesNotLoseTheOnlyCopy() throws Exception {
        vault.write("transcripts", "", "[{\"original\":\"still here\"}]");
        File block = vault.file("dictations-key.part");
        assertTrue(block.mkdir());
        assertThrows(IOException.class, history::recent);
        assertTrue(vault.file("transcripts").exists());
        assertFalse(block.exists());
        assertTrue(history.recent().contains("still here"));
        vault.write("transcripts", "", "damaged");
        assertTrue(history.recent().contains("still here"));
        assertTrue(vault.file("unreadable-transcripts").exists());
    }

    static final String WORDS = """
        {"suggestions":[{"word":"OpenCode","heard_as":["open code","opencoat"]},{"word":"Hyvel","heard_as":["hi vel"]}]}
        """;

    static void example(Context c) throws Exception {
        android.content.pm.PackageInfo mail = new android.content.pm.PackageInfo();
        mail.packageName = "org.example.mail";
        mail.applicationInfo = new android.content.pm.ApplicationInfo();
        mail.applicationInfo.packageName = mail.packageName;
        mail.applicationInfo.nonLocalizedLabel = "Mail";
        org.robolectric.Shadows.shadowOf(c.getPackageManager()).installPackage(mail);
        new Vault(c).write("transcripts", "", """
            [{"original":"Send the OpenCode notes to Mira.","version":"original","detail":{"heard":"send the open code notes to Mira","app":"org.example.mail","field":"email","provider":"On device","model":"Whisper Base","languages":"en","duration_ms":3700,"repairs":[{"start":9,"end":18,"heard":"open code","word":"OpenCode"}],"written":"Send the OpenCode notes to Mina."}},
            {"original":"I’ll bring the drawings to the studio at noon and leave a copy of the ground floor plan for the team to review on Friday."},
            {"original":"Try the new version of Hyvel on Monday."}]
            """);
    }

    @Test public void fileComputerAndPreviewAgree() throws Exception {
        example(c);
        var zip = new java.io.ByteArrayOutputStream();
        history.archive(zip);
        var files = new java.util.HashMap<String, String>();
        try (var in = new java.util.zip.ZipInputStream(new java.io.ByteArrayInputStream(zip.toByteArray()))) {
            for (var entry = in.getNextEntry(); entry != null; entry = in.getNextEntry()) files.put(entry.getName(), Errands.text(in, 100000));
        }
        assertEquals(3, files.size());
        assertTrue(files.get("GUIDE.md").contains(c.getPackageName() + ".agent/words"));
        assertTrue(files.get("words.json").contains("accepted"));
        assertEquals(3, files.get("dictations.jsonl").lines().count());
        var out = new java.io.ByteArrayOutputStream();
        var uri = android.net.Uri.parse("content://example.agent/dictations");
        assertThrows(SecurityException.class, () -> Agent.read(c, uri, out));
        assertNull(Errands.replace(Hand.file(), "{\"voice\":{\"enabled\":true,\"consent_version\":1,\"computer\":true}}"));
        var guard = org.robolectric.Shadows.shadowOf(c.getSystemService(android.app.KeyguardManager.class));
        guard.setIsDeviceLocked(true);
        assertThrows(SecurityException.class, () -> Agent.read(c, uri, out));
        assertThrows(SecurityException.class, () -> Agent.offer(c, WORDS, true));
        guard.setIsDeviceLocked(false);
        Agent.read(c, uri, out);
        assertEquals(files.get("dictations.jsonl"), out.toString("UTF-8"));
        out.reset();
        Agent.read(c, android.net.Uri.parse(uri + "?limit=1&search=MINA"), out);
        assertEquals(1, out.toString("UTF-8").lines().count());
        assertTrue(out.toString("UTF-8").contains("OpenCode"));
        out.reset();
        Agent.read(c, android.net.Uri.parse(uri + "?since=99999999999999"), out);
        assertEquals(0, out.size());
        assertThrows(IOException.class, () -> Agent.offer(c, "{\"voice\":{},\"suggestions\":[]}", true));
        assertThrows(IOException.class, () -> Agent.offer(c, WORDS + " ".repeat(65536), true));
        assertTrue(Agent.offer(c, WORDS, true));
        assertFalse(Agent.offer(c, WORDS, false));
        assertFalse(Lexicon.file(c).exists());
        Hand h = new Hand(null);
        h.press("Dictation");
        assertTrue(h.names().toString(), h.says("2 suggestions to look at"));
        h.press("Improve with an agent");
        assertTrue(h.names().toString(), h.says("What would change"));
        assertFalse(Lexicon.file(c).exists());
        h.press("Save words");
        assertTrue(Errands.read(Lexicon.file(c)).contains("opencoat"));
        assertFalse(vault.file("suggestions").exists());
    }

    @Test public void aConflictingProposalCannotBlockTheNextOne() throws Exception {
        String words = """
            {"version":2,"accepted":{"code":{"display":"Code","count":1,"origin":"saved","heard_as":["open code"]}}}
            """;
        assertNull(Errands.replace(Lexicon.file(c), words));
        assertTrue(Agent.offer(c, WORDS, false));
        Hand h = new Hand(null);
        h.press("Dictation");
        h.press("Improve with an agent");
        assertFalse(h.says("What would change"));
        assertEquals(words, Errands.read(Lexicon.file(c)));
        assertTrue(Agent.offer(c, WORDS.replace("open code", "open coat"), false));
        Hand.await(() -> h.says("2 suggestions to look at"));
        h.press("Improve with an agent");
        assertTrue(h.names().toString(), h.says("What would change"));
    }

    @Test public void detailsAndDeletionAreTheSameAsInVoice() throws Exception {
        example(c);
        Hand h = new Hand(null);
        h.press("Dictation");
        h.press("Your dictations");
        assertTrue(h.names().toString(), h.names().toString().contains(" · Mail"));
        h.press("Send the OpenCode notes to Mina.");
        assertTrue(h.names().toString(), h.says("send the open code notes to Mira"));
        assertTrue(h.names().toString(), h.says("You · Mira → Mina"));
        assertTrue(h.names().toString(), h.says("Hyvel · open code → OpenCode"));
        h.press("Delete");
        h.press("Delete");
        assertFalse(history.recent().contains("Mina"));
        h.press("Delete all");
        h.press("Delete all");
        assertEquals("[]", history.recent());
    }

    @Test public void aSharedJsonCannotApplyItselfOrReplaceSettings() throws Exception {
        Hand h = new Hand(null);
        String previous = Hand.saved();
        var intent = new android.content.Intent(android.content.Intent.ACTION_SEND).setType("application/json");
        h.screen.newIntent(intent.putExtra(android.content.Intent.EXTRA_TEXT, "{\"voice\":{\"computer\":true},\"suggestions\":[]}"));
        Hand.settle();
        assertEquals(previous, Hand.saved());
        assertFalse(h.says("What would change"));
        h.screen.newIntent(intent.putExtra(android.content.Intent.EXTRA_TEXT, WORDS));
        Hand.settle();
        assertTrue(h.names().toString(), h.says("What would change"));
        h.press("Cancel");
        assertFalse(Lexicon.file(c).exists());
        assertEquals(previous, Hand.saved());
    }

    @Test public void analysisWaitsForSendAndOnlyShowsThePreview() throws Exception {
        example(c);
        vault.write("key", "https://api.openai.com/v1", "synthetic-key");
        var asked = new java.util.concurrent.CopyOnWriteArrayList<Phoney.Asked>();
        Phoney.server(a -> {
            if (a.url().endsWith("/models")) return "{\"data\":[]}";
            asked.add(a);
            return "{\"choices\":[{\"finish_reason\":\"stop\",\"message\":{\"role\":\"assistant\",\"content\":" + JSONObject.quote(WORDS) + "}}]}";
        });
        Hand h = new Hand(null);
        h.press("Dictation");
        h.press("Improve with an agent");
        h.press("Ask your provider");
        assertTrue(asked.isEmpty());
        h.press("Send");
        Hand.await(() -> h.says("What would change"));
        assertEquals(1, asked.size());
        assertEquals("https://api.openai.com/v1/responses", asked.get(0).url());
        var post = new JSONObject(new String(asked.get(0).body(), java.nio.charset.StandardCharsets.UTF_8));
        assertEquals("gpt-6-luna", post.getString("model"));
        assertTrue(post.getJSONArray("input").toString().contains("Mina"));
        assertFalse(post.getBoolean("store"));
        assertFalse(Lexicon.file(c).exists());
    }

    @Test public void reenablingDictationNeedsNoRunningKeyboardToClearTheDiscard() throws Exception {
        history.save("[{\"original\":\"before\",\"stamp\":1}]");
        var settings = new Errands(c, (what, n, text) -> {});
        assertNull(settings.save("{\"_discard_dictation\":\"all\"}"));
        assertNull(settings.save("{\"voice\":{\"enabled\":true,\"computer\":true}}"));
        Dictation.disk.submit(() -> {}).get();
        assertEquals(0, history.count(false));
        Agent.check(c, true);
        history.save("[{\"original\":\"after\",\"stamp\":2}]");
        assertEquals(1, history.count(false));
    }

    @Test public void aLostKeySetsTheOldListAsideAndAllowsNewDictations() throws Exception {
        oldList();
        FakeKeys.KEYS.clear();
        history.save("[{\"original\":\"after\",\"stamp\":2}]");
        assertEquals(1, history.count(false));
        assertTrue(vault.file("unreadable-transcripts").exists());
    }

    @Test public void aLostKeySetsTheDatabaseAndSuggestionsAsideOnlyOnce() throws Exception {
        history.save("[{\"original\":\"before\",\"stamp\":1}]");
        vault.write("suggestions", "", "earlier");
        FakeKeys.KEYS.clear();
        int notices = org.robolectric.shadows.ShadowToast.shownToastCount();
        assertEquals(0, new JSONObject(history.page("", 0)).getJSONArray("rows").length());
        history.save("[{\"original\":\"after\",\"stamp\":2}]");
        assertEquals(1, history.count(false));
        assertFalse(vault.file("suggestions").exists());
        assertTrue(vault.file("unreadable-dictations-key").exists());
        assertTrue(vault.file("unreadable-dictations.db").exists());
        assertTrue(vault.file("unreadable-suggestions").exists());
        assertTrue(history.recent().contains("after"));
        Hand.settle();
        assertEquals(notices + 1, org.robolectric.shadows.ShadowToast.shownToastCount());
        history.delete(0);
        assertEquals(0, vault.all("unreadable-").length);
    }

    @Test public void aMissingDataKeyDoesNotStopTheNextSave() throws Exception {
        history.save("[{\"original\":\"before\",\"stamp\":1}]");
        vault.drop("dictations-key");
        history.save("[{\"original\":\"after\",\"stamp\":2}]");
        assertEquals(1, history.count(false));
        assertTrue(history.recent().contains("after"));
    }

    @Test public void newDictationsWaitForATemporaryKeystoreOutage() throws Exception {
        history.save("[{\"original\":\"before\",\"stamp\":1}]");
        FakeKeys.broken = true;
        try { assertThrows(IOException.class, history::recent); }
        finally { FakeKeys.broken = false; }
        assertTrue(history.recent().contains("before"));
    }

    @Test public void deletingAllStopsAnOpenComputerOrExportEvenIfAnotherDictationArrives() throws Exception {
        for (boolean computer : new boolean[]{true, false}) {
            assertNull(Errands.replace(new File(c.getFilesDir(), "settings.json"), "{\"voice\":{\"enabled\":true,\"computer\":true,\"keep\":\"all\"}}"));
            JSONArray list = new JSONArray();
            for (int i = 1; i <= 330; i++) list.put(new JSONObject().put("stamp", i).put("original", "word " + i));
            history.save(list.toString());
            var out = new java.io.ByteArrayOutputStream() {
                int lines;
                @Override public void write(int b) {
                    super.write(b);
                    if (b == '\n' && ++lines == 1) {
                        try {
                            Dictation.disk.submit(() -> {
                                var other = new History(c);
                                other.delete(0);
                                other.save("[{\"original\":\"new dictation\",\"stamp\":1}]");
                                return true;
                            }).get(5, java.util.concurrent.TimeUnit.SECONDS);
                        } catch (Exception e) { throw new AssertionError(e); }
                    }
                }
            };
            history.stream(out, 0, 50000, "", computer, Integer.MAX_VALUE);
            assertEquals(1, out.lines);
            assertTrue(history.recent().contains("new dictation"));
        }
    }

    @Test public void thePageAndANewDictationCanUseTheSameHistory() throws Exception {
        history.save("[{\"original\":\"before\",\"stamp\":1}]");
        var writing = new java.util.concurrent.CountDownLatch(1);
        var finish = new java.util.concurrent.CountDownLatch(1);
        var pool = java.util.concurrent.Executors.newFixedThreadPool(2);
        Moving.did = () -> {
            writing.countDown();
            try { finish.await(); } catch (InterruptedException e) { throw new AssertionError(e); }
        };
        try {
            var save = pool.submit(() -> { history.save("[{\"original\":\"after\",\"stamp\":2}]"); return true; });
            assertTrue(writing.await(5, java.util.concurrent.TimeUnit.SECONDS));
            var reading = pool.submit(() -> new History(c).page("", 0));
            assertThrows(java.util.concurrent.TimeoutException.class, () -> reading.get(4500, java.util.concurrent.TimeUnit.MILLISECONDS));
            finish.countDown();
            assertTrue(save.get());
            assertTrue(reading.get().contains("after"));
        } finally {
            finish.countDown();
            pool.shutdownNow();
        }
    }

    @Test public void aLostSuggestionsKeyLeavesRoomForTheNextReview() throws Exception {
        String offer = "{\"suggestions\":[{\"word\":\"OpenCode\",\"heard_as\":[\"open code\"]}]}";
        assertTrue(Agent.offer(c, offer, false));
        FakeKeys.KEYS.clear();
        assertTrue(Agent.offer(c, offer, false));
        assertEquals(offer, vault.text("suggestions", "", ""));
        assertFalse(Agent.offer(c, offer, false));
        assertTrue(vault.file("unreadable-suggestions").exists());
    }

    @Test public void searchAndExportReachAcrossBatchesWithoutSkippingOrRepeatingEntries() throws Exception {
        keep("all");
        JSONArray list = new JSONArray();
        for (int i = 1; i <= 560; i++) list.put(new JSONObject().put("stamp", i).put("original", "sample " + i + " words ".repeat(310)));
        history.save(list.toString());
        String result = history.page("sample 9 words", 0);
        assertEquals(9, new JSONObject(result).getJSONArray("rows").getJSONObject(0).getJSONObject("item").getLong("stamp"));
        var out = new java.io.ByteArrayOutputStream();
        assertEquals(0, history.stream(out, 5, 550, "", false, Integer.MAX_VALUE));
        long stamp = 560;
        for (String line : out.toString("UTF-8").split("\n")) assertEquals(stamp--, new JSONObject(line).getLong("stamp"));
        assertEquals(10, stamp);
    }

    @Test public void rereadingTheTurnOnRequestCannotDeleteLaterDictations() throws Exception {
        var settings = new Errands(c, (what, n, text) -> {});
        String on = "{\"voice\":{\"enabled\":true,\"consent_version\":1},\"_discard_dictation\":\"all\"}";
        assertNull(settings.save("{}"));
        assertNull(settings.save(on));
        Dictation.disk.submit(() -> {}).get();
        history.save("[{\"original\":\"new words\",\"stamp\":1}]");
        assertNull(settings.save(on));
        Dictation.disk.submit(() -> {}).get();
        assertTrue(history.recent().contains("new words"));
    }

    @Test public void afterSettingsSawAPendingDiscardAnotherSettingLeavesNewDictationsAlone() throws Exception {
        String on = "{\"voice\":{\"enabled\":true,\"consent_version\":1},\"_discard_dictation\":\"all\"}";
        Hand h = new Hand(on);
        h.press("Typing");
        Errands.discarded(c);
        Dictation.disk.submit(() -> {}).get();
        history.save("[{\"original\":\"new words\",\"stamp\":1}]");
        h.press("Auto-correct");
        assertTrue(history.recent().contains("new words"));
    }

    @Test public void theFirstNewDictationSurvivesMovingTheOldListEvenAtTheSameTime() throws Exception {
        oldList();
        long first = vault.file("transcripts").lastModified();
        history.save("[{\"original\":\"first new\",\"stamp\":" + first + "}]");
        var rows = new JSONArray(history.recent());
        assertEquals(20, rows.length());
        assertEquals("first new", rows.getJSONObject(0).getString("original"));
        assertEquals("made up 0", rows.getJSONObject(1).getString("original"));
        assertNotEquals(rows.getJSONObject(1).getLong("stamp"), rows.getJSONObject(0).getLong("stamp"));
    }

    @Test public void settingTheClockBackKeepsTheLastTwentyInTheOrderTheyWereSaved() throws Exception {
        oldList();
        for (int i = 1; i <= 21; i++) history.save("[{\"original\":\"later " + i + "\",\"stamp\":" + (100 - i) + "}]");
        var rows = new JSONArray(history.recent());
        for (int i = 0; i < 20; i++) assertEquals("later " + (21 - i), rows.getJSONObject(i).getString("original"));
        var out = new java.io.ByteArrayOutputStream();
        history.stream(out, 97, 50, "", false, Integer.MAX_VALUE);
        assertEquals(2, out.toString("UTF-8").lines().count());
    }

    @Test public void evenTwoRecordingsAtTheSameTimeHaveSeparateRows() throws Exception {
        history.save("[{\"original\":\"first\",\"stamp\":77}]");
        history.save("[{\"original\":\"second\",\"stamp\":77}]");
        var rows = new JSONArray(history.recent());
        assertEquals(2, rows.length());
        assertEquals("second", rows.getJSONObject(0).getString("original"));
        history.delete(rows.getJSONObject(0).getLong("stamp"));
        assertEquals("first", new JSONArray(history.recent()).getJSONObject(0).getString("original"));
    }

    @Test public void settingsShowThatTheDatabaseWasSetAside() throws Exception {
        assertTrue(vault.file("unreadable-dictations.db").createNewFile());
        Hand h = new Hand(null);
        h.press("Dictation");
        assertTrue(h.names().toString(), h.names().stream().anyMatch(n -> n.contains("set aside")));
    }

    @Test public void settingTheDatabaseAsideStopsAnOpenReader() throws Exception {
        history.save("[{\"original\":\"first\",\"stamp\":1},{\"original\":\"second\",\"stamp\":2}]");
        var reader = new Dictations(vault, "all");
        assertTrue(reader.next(0, 20));
        FakeKeys.KEYS.clear();
        assertEquals(0, history.count(false));
        assertFalse(reader.next(0, 20));
    }

    @Test public void retentionAndSinceUseRecordingTimeAndEditingKeepsSaveOrder() throws Exception {
        keep("all");
        long now = System.currentTimeMillis();
        var first = new JSONObject().put("stamp", 55).put("original", "first").put("detail", new JSONObject().put("at", now));
        var second = new JSONObject().put("stamp", 77).put("original", "second").put("detail", new JSONObject().put("at", 999));
        history.save(new JSONArray().put(first).put(second).toString());
        history.save("=" + first.put("cleaned", "First."));
        assertEquals(77, new JSONArray(history.recent()).getJSONObject(0).getLong("stamp"));
        assertEquals(1, history.count(true));
        var out = new java.io.ByteArrayOutputStream();
        history.stream(out, now, 10, "", false, Integer.MAX_VALUE);
        assertEquals(55, new JSONObject(out.toString("UTF-8")).getLong("stamp"));
        keep("month");
        assertEquals(1, history.count(false));
        assertEquals("First.", new JSONArray(history.recent()).getJSONObject(0).getString("cleaned"));
    }

    @Test public void rereadingTheProviderChangeCannotDeleteALaterDraft() throws Exception {
        var settings = new Errands(c, (what, n, text) -> {});
        String cloud = "{\"voice\":{\"enabled\":true,\"consent_version\":1},\"_discard_dictation\":\"draft\"}";
        assertNull(settings.save("{\"voice\":{\"engine\":\"tiny\",\"enabled\":true}}"));
        vault.write("draft", "", "old");
        assertNull(settings.save(cloud));
        Dictation.disk.submit(() -> {}).get();
        assertFalse(vault.file("draft").exists());
        vault.write("draft", "", "new");
        assertNull(settings.save(cloud));
        Dictation.disk.submit(() -> {}).get();
        assertEquals("new", vault.text("draft", "", ""));
    }

    @Test public void aPendingDiscardHidesHistoryButDoesNotRevokeConsent() throws Exception {
        history.save("[{\"original\":\"before\",\"stamp\":1}]");
        assertNull(Errands.replace(Hand.file(), "{\"voice\":{\"enabled\":true,\"consent_version\":1,\"computer\":true},\"_discard_dictation\":\"all\"}"));
        History.agreed(c, "https://api.openai.com/v1", 1);
        assertThrows(IOException.class, () -> History.agreed(c, "https://api.openai.com/v1", 2));
        assertThrows(SecurityException.class, () -> Agent.check(c, true));
        assertEquals("[]", history.recent());
        assertEquals(0, new JSONObject(history.page("", 0)).getJSONArray("rows").length());
    }

    @Test public void failureToClearTheDiscardIsReported() throws Exception {
        assertNull(Errands.replace(Hand.file(), "{\"voice\":{\"enabled\":true,\"consent_version\":1},\"_discard_dictation\":\"all\"}"));
        File blocked = new File(Hand.file() + ".tmp");
        assertTrue(blocked.mkdir());
        int before = org.robolectric.shadows.ShadowToast.shownToastCount();
        Errands.discarded(c);
        Dictation.disk.submit(() -> {}).get();
        Hand.settle();
        assertEquals(before + 1, org.robolectric.shadows.ShadowToast.shownToastCount());
        assertTrue(Hand.saved().contains("_discard_dictation"));
        History.agreed(c, "https://api.openai.com/v1", 1);
        Errands.discarded(c);
        Dictation.disk.submit(() -> {}).get();
        assertFalse(Hand.saved().contains("_discard_dictation"));
    }

    @Test public void aProviderExceptionIsARecoverableStorageFailure() throws Exception {
        vault.write("key", "endpoint", "synthetic");
        FakeKeys.unavailable = true;
        try {
            assertThrows(IOException.class, () -> vault.write("draft", "", "words"));
            assertThrows(IOException.class, () -> vault.read("key", "endpoint"));
            assertThrows(IOException.class, () -> vault.key("key", "endpoint"));
        } finally { FakeKeys.unavailable = false; }
        assertEquals("synthetic", vault.text("key", "endpoint", ""));
    }

    @Test public void evenAnUncheckedDiskFailureAnswersLoadingRecordingAndSaving() throws Exception {
        var answers = new java.util.ArrayList<String>();
        var context = new android.content.ContextWrapper(c) {
            @Override public File getNoBackupFilesDir() {
                if (Thread.currentThread() == disk) throw new IllegalStateException();
                return super.getNoBackupFilesDir();
            }
            final Thread disk = Dictation.disk.submit(Thread::currentThread).get();
        };
        var d = new Dictation(context, new Keys(1) {
            @Override android.view.inputmethod.InputConnection field() { return null; }
            @Override void act() {}
            @Override void host(int what, int amount, String text) {}
            @Override void tick(long ms) {}
            @Override void tell(int what, long job, long n, byte[] text) { answers.add((what - Dictation.FIRST) + " " + job); }
        });
        d.obey(1, 23, "\0", null);
        d.obey(9, 24, "[{\"original\":\"words\",\"stamp\":1}]", null);
        Hand.settle();
        assertEquals(java.util.List.of(Dictation.FILES + " 0", Dictation.FAILED + " 23", Dictation.FAILED + " 24"), answers);
    }

    @Test public void deletingAnOldDictationBeforeTheKeyboardOpensAlsoDeletesItsUnstampedDraft() throws Exception {
        oldList();
        vault.write("draft", "", "{\"options\":{},\"place\":{},\"words\":{\"original\":\"made up 0\",\"cleaned\":\"Cleaned\",\"version\":\"cleaned\"}}");
        long stamp = vault.file("transcripts").lastModified();
        history.delete(stamp - 1);
        assertTrue(vault.file("draft").exists());
        history.delete(stamp);
        assertFalse(vault.file("draft").exists());
        assertEquals(18, history.count(false));
    }
}
