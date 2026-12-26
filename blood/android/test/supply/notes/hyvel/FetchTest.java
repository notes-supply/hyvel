package supply.notes.hyvel;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.content.Context;
import android.net.ConnectivityManager;
import android.net.NetworkInfo;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.shadow.api.Shadow;
import org.robolectric.shadows.ShadowNetworkInfo;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Random;
import java.util.function.Function;

/** The words of a language and the GIFs arrive by themselves, whatever the network, GitHub and the phone do meanwhile. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35, qualifiers = "w411dp-h891dp-420dpi")
public final class FetchTest {
    private static final int JOB = 116;
    private final Context c = RuntimeEnvironment.getApplication();
    private final JobScheduler jobs = c.getSystemService(JobScheduler.class);
    private final List<Phoney.Asked> asked = Collections.synchronizedList(new ArrayList<>());
    private final Function<Phoney.Asked, String> github = a -> Phoney.github(a, asked);
    private KeyboardTest keyboard;

    @Before public void begin() {
        Errands.patience = 1;
        TypingLog.one = null;
        Fetch.STUCK.clear();
        network(null);
    }
    @After public void end() {
        network(null);
        if (keyboard != null) keyboard.service.onDestroy();
    }

    /** Null is no network. */
    static void network(Function<Phoney.Asked, String> server) {
        Phoney.server(server);
        shadowOf(RuntimeEnvironment.getApplication().getSystemService(ConnectivityManager.class)).setActiveNetworkInfo(server == null ? null
                : ShadowNetworkInfo.newInstance(NetworkInfo.DetailedState.CONNECTED, ConnectivityManager.TYPE_WIFI, 0, true, NetworkInfo.State.CONNECTED));
    }

    private static Fetch start() {
        Fetch job = Robolectric.setupService(Fetch.class);
        assertTrue(job.onStartJob(Shadow.newInstanceOf(JobParameters.class)));
        return job;
    }

    /** Runs the job until it ends. True if it wants to be run again later. */
    private static boolean through() throws Exception {
        Fetch job = start();
        Hand.await(() -> shadowOf(job).getIsJobFinished());
        assertTrue(shadowOf(job).getIsJobFinished());
        return shadowOf(job).getIsRescheduleNeeded();
    }

    /** The same for the job that waits, as Android does once there is a network. */
    static boolean run() throws Exception {
        JobScheduler jobs = RuntimeEnvironment.getApplication().getSystemService(JobScheduler.class);
        JobInfo waits = jobs.getPendingJob(JOB);
        assertNotNull("a job waits", waits);
        assertEquals(JobInfo.NETWORK_TYPE_ANY, waits.getNetworkType());
        assertTrue("also after a restart, and soon", waits.isPersisted() && waits.isExpedited() && !waits.isPeriodic());
        jobs.cancel(JOB);
        return through();
    }

    /** The names of what is here, without their digests. */
    private String here() {
        String[] all = Fetch.dir(c).list();
        if (all == null) return "";
        Arrays.sort(all);
        return String.join(" ", all).replaceAll("-[0-9a-f]{8}", "");
    }

    private File file(String name) { return Arrays.stream(Fetch.dir(c).listFiles()).filter(f -> f.getName().startsWith(name + "-")).findFirst().orElseThrow(); }

    private KeyboardTest keyboard(String settings) throws Exception {
        keyboard = new KeyboardTest();
        keyboard.bare = true;
        keyboard.open(settings, KeyboardTest.TEXT, "");
        Hand.settle();
        return keyboard;
    }

    /** The quieter words under a language on its page. */
    private static String about(Hand h, String language) {
        List<android.view.View> all = new ArrayList<>();
        Hand.each(h.root(), all);
        for (android.view.View v : all) if (v instanceof android.widget.TextView t && t.getText().toString().startsWith(language + "\n")) return t.getText().toString().substring(language.length() + 1);
        throw new AssertionError("nothing under " + language);
    }

    @Test public void whoTypesInEnglishNeedsNothing() throws Exception {
        KeyboardTest k = keyboard("{\"languages\":[\"en\"]}");
        assertNull(jobs.getPendingJob(JOB));
        k.type("teh ");
        assertEquals("the ", k.text().toLowerCase(java.util.Locale.ROOT));
        assertEquals("", here());
    }

    @Test public void wordsComeInTheMiddleOfAWordAndNobodyDidAnything() throws Exception {
        KeyboardTest k = keyboard("{\"languages\":[\"en\",\"sv\"]}");
        // Without its words nothing is corrected, least of all Swedish as if it were English.
        k.type("teh ocg hel");
        assertEquals("teh ocg hel", k.text().toLowerCase(java.util.Locale.ROOT));
        assertNull(org.robolectric.shadows.ShadowToast.getLatestToast());
        network(github);
        assertFalse(run());
        k.read();
        assertEquals("sv.pressed", here());
        assertEquals("teh ocg hel", k.text().toLowerCase(java.util.Locale.ROOT));
        k.type("lo teh ocg ");
        assertEquals("teh ocg hello the och ", k.text().toLowerCase(java.util.Locale.ROOT));
        assertNull("nothing is left to do", jobs.getPendingJob(JOB));
        // It asked for one file, and told nothing of who asks.
        assertEquals(1, asked.size());
        assertEquals(java.util.Map.of("User-Agent", "Hyvel"), asked.get(0).with());
        assertEquals(0, asked.get(0).body().length);
    }

    @Test public void itGoesOnWhereItWasStopped() throws Exception {
        keyboard("{\"languages\":[\"de\"]}");
        jobs.cancel(JOB);
        // Android stops the job while the network breaks.
        var broke = new java.util.concurrent.CountDownLatch(1);
        network(a -> {
            String all = Phoney.github(a, asked);
            if (asked.size() > 1) { broke.countDown(); return ""; }
            return Phoney.broken(all.substring(0, 400_000));
        });
        Errands.patience = 60_000;
        Fetch first = start();
        assertTrue(broke.await(1, java.util.concurrent.TimeUnit.SECONDS) || asked.size() == 1);
        assertTrue("Android is to run it again", first.onStopJob(null));
        Hand.settle();
        assertFalse(shadowOf(first).getIsJobFinished());
        assertEquals("de.pressed.part", here());
        Errands.patience = 1;
        network(github);
        assertFalse(through());
        assertEquals("bytes=400000-", asked.get(asked.size() - 1).with().get("Range"));
        assertEquals("de.pressed", here());
    }

    @Test public void whatIsDamagedOrGoneComesAgain() throws Exception {
        network(github);
        KeyboardTest k = keyboard("{\"languages\":[\"sv\",\"en\"]}");
        run();
        for (String how : new String[] {"a bit", "its end", "all"}) {
            k.service.onDestroy();
            File words = file("sv");
            byte[] all = Files.readAllBytes(words.toPath());
            if (how.equals("a bit")) { all[500_000] ^= 4; Files.write(words.toPath(), all); }
            if (how.equals("its end")) Files.write(words.toPath(), Arrays.copyOf(all, 700_000));
            if (how.equals("all")) words.delete();
            k = keyboard(null);
            k.type("ocg ");
            assertEquals(how, "ocg ", k.text().toLowerCase(java.util.Locale.ROOT));
            assertFalse(run());
            k.read();
            k.type("ocg ");
            assertEquals(how, "ocg och ", k.text().toLowerCase(java.util.Locale.ROOT));
        }
        // The first part of one, too: then it begins again.
        k.service.onDestroy();
        File words = file("sv");
        words.delete();
        Files.write(Path.of(words + ".part"), new byte[300_000]);
        k = keyboard(null);
        assertFalse(run());
        assertEquals("sv.pressed", here());
    }

    @Test public void anotherFileThanPromisedIsNeverUsedAndThePageOffersAnotherTry() throws Exception {
        network(a -> Phoney.github(a, asked).replace('a', 'b'));
        Hand h = new Hand("{\"languages\":[\"en\",\"sv\"]}", "languages");
        assertEquals("Getting its words", about(h, "Swedish"));
        assertFalse("nothing wakes the phone for this again", run());
        assertNull(jobs.getPendingJob(JOB));
        assertEquals("", here());
        assertEquals("Couldn’t get its words", about(h, "Swedish"));
        network(github);
        h.press("Try again: Swedish");
        assertEquals("Getting its words", about(h, "Swedish"));
        run();
        Hand.settle();
        assertEquals("Svenska · Automatic", about(h, "Swedish"));
        assertNull(h.find("Try again: Swedish"));
    }

    @Test public void aFullPhoneIsToldAndTriesAgainByItself() throws Exception {
        // Nothing can be written there, and there is no room.
        Files.createSymbolicLink(Fetch.dir(c).toPath(), Path.of("/proc"));
        network(github);
        Hand h = new Hand("{\"languages\":[\"de\"]}", "languages");
        assertTrue(run());
        assertEquals("Couldn’t get its words: the phone is full", about(h, "German"));
        Files.delete(Fetch.dir(c).toPath());
        assertFalse(through());
        assertEquals("Deutsch", about(h, "German"));
    }

    @Test public void aFileThatCannotBeHadKeepsNoneOfTheOthersWaiting() throws Exception {
        network(a -> a.url().contains("/de-") ? "" : Phoney.github(a, asked));
        Hand h = new Hand("{\"languages\":[\"de\",\"sv\",\"it\"]}", "languages");
        assertTrue("it tries again by itself", run());
        assertTrue(through());
        assertEquals("it.pressed sv.pressed", here());
        assertEquals("Couldn’t get its words", about(h, "German"));
        network(null);
        h.screen.pause().resume();
        Hand.settle();
        assertEquals("Its words come once there is internet", about(h, "German"));
    }

    @Test public void whatIsChosenWhileOthersComeIsGotToo() throws Exception {
        Hand h = new Hand("{\"languages\":[\"sv\"]}", "languages");
        // While Swedish is on its way, Italian is chosen.
        boolean[] chosen = {false};
        network(a -> {
            if (!chosen[0]) try { chosen[0] = true; Files.writeString(Hand.file().toPath(), "{\"languages\":[\"sv\",\"it\"]}"); Fetch.look(c); KeyboardService.DISK.submit(() -> {}).get(); } catch (Exception e) { throw new IllegalStateException(e); }
            return Phoney.github(a, asked);
        });
        run();
        assertEquals("it.pressed sv.pressed", here());
    }

    @Test public void onlyTheSameServerIsAskedWhereItLeadsOn() throws Exception {
        keyboard("{\"languages\":[\"nb\"]}");
        List<String> all = Collections.synchronizedList(new ArrayList<>());
        for (String to : new String[] {"https://example.org/a", "http://raw.githubusercontent.com/a", "/again", "https://raw.githubusercontent.com:444/x"}) {
            network(a -> { all.add(a.url()); return Phoney.moved(to); });
            assertTrue(to, through());
        }
        assertTrue(all.toString(), all.stream().allMatch(u -> u.startsWith("https://raw.githubusercontent.com")));
        network(a -> a.url().endsWith("/moved") ? Phoney.github(new Phoney.Asked(a.url().replace("/moved", ""), a.with(), a.body()), asked) : Phoney.moved(a.url() + "/moved"));
        assertFalse(through());
        assertEquals("nb.pressed", here());
    }

    @Test public void aLanguageThatIsTakenOffKeepsItsWordsUntilTheNextStart() throws Exception {
        network(github);
        KeyboardTest k = keyboard("{\"languages\":[\"ja\",\"sv\"],\"language\":\"ja\"}");
        run();
        k.read();
        k.type("nihongo ");
        assertEquals("日本語", k.text());
        assertEquals("ja.pressed sv.pressed", here());
        Files.writeString(Hand.file().toPath(), "{\"languages\":[\"en\"]}");
        KeyboardService.reload();
        Fetch.look(c);
        Hand.settle();
        assertEquals("ja.pressed sv.pressed", here());
        assertEquals(1, c.getCodeCacheDir().list((d, n) -> n.startsWith("ja")).length);
        k.service.onDestroy();
        k = keyboard(null);
        assertEquals("", here());
        assertEquals("and its dictionary", 0, c.getCodeCacheDir().list((d, n) -> n.startsWith("ja")).length);
        assertNull(jobs.getPendingJob(JOB));
    }

    /** Name, then size: what the settings ask for now. */
    private List<String[]> wanted() { return Core.wanted(Errands.bytes(Errands.settings(c))).lines().map(l -> l.split(" ")).toList(); }

    /** `HYVEL_SEED` and `HYVEL_ROUNDS` play others. */
    @Test public void whateverGoesWrongAllOfItIsHereInTheEndAndNothingElseIsEverUsed() throws Exception {
        long seed = Long.parseLong(System.getenv().getOrDefault("HYVEL_SEED", "500000"));
        int rounds = Integer.parseInt(System.getenv().getOrDefault("HYVEL_ROUNDS", "25"));
        String[] sets = {"\"zh\"", "\"sv\",\"zh\"", "\"nb\",\"en\"", "\"en\"", "\"zh\",\"nb\",\"sv\""};
        for (int round = 0; round < rounds; round++) {
            Random r = new Random(seed + round);
            StringBuilder past = new StringBuilder("seed " + (seed + round));
            Errands.clear(Fetch.dir(c));
            Fetch.STUCK.clear();
            jobs.cancel(JOB);
            // Android was asked to run it again.
            boolean again = false;
            Files.writeString(Hand.file().toPath(), "{\"languages\":[" + sets[0] + "]}");
            Fetch.look(c);
            for (int step = 0; step < 10; step++) {
                if (r.nextInt(3) == 0) {
                    String set = sets[r.nextInt(sets.length)];
                    past.append(", ").append(set);
                    Files.writeString(Hand.file().toPath(), "{\"languages\":[" + set + "]}");
                    if (r.nextInt(3) == 0) Fetch.tidy(c); else Fetch.look(c);
                }
                Hand.settle();
                File[] all = Fetch.dir(c).listFiles();
                if (all != null && all.length > 0 && r.nextInt(3) == 0) {
                    File one = all[r.nextInt(all.length)];
                    past.append(", harm ").append(one.getName());
                    byte[] bytes = Files.readAllBytes(one.toPath());
                    if (bytes.length > 0) bytes[r.nextInt(bytes.length)] ^= 1;
                    Files.write(one.toPath(), Arrays.copyOf(bytes, r.nextBoolean() ? bytes.length : bytes.length / 2));
                    if (!one.getName().endsWith(".part")) assertNull(past.toString(), Fetch.open(c, one.getName()));
                    Hand.settle();
                }
                boolean lacks = wanted().stream().anyMatch(w -> !new File(Fetch.dir(c), w[0]).exists() && Fetch.STUCK.getOrDefault(w[0], 0) != Errands.BROKEN);
                boolean waits = again || jobs.getPendingJob(JOB) != null;
                assertTrue(past + ": something is missing, and Android knows of it", waits || !lacks);
                int how = r.nextInt(6);
                past.append(", ").append(how);
                network(how == 0 ? null : a -> {
                    String whole = Phoney.github(a, asked);
                    return how == 1 || whole.isEmpty() ? "" : how == 2 ? Phoney.broken(whole.substring(0, whole.length() / 3)) : how == 3 ? whole.replace('e', 'f') : whole;
                });
                if (!waits) continue;
                jobs.cancel(JOB);
                if (r.nextInt(4) == 0) { past.append(" stopped"); assertTrue(start().onStopJob(null)); Hand.settle(); again = true; } else again = through();
            }
            network(github);
            Fetch.again(c);
            Hand.settle();
            for (int i = 0; i < 3 && (again || jobs.getPendingJob(JOB) != null); i++) { jobs.cancel(JOB); again = through(); }
            for (String[] w : wanted()) assertNotNull(past + ": " + w[0], Fetch.open(c, w[0]));
            for (String[] w : wanted()) assertFalse(past + ": half of " + w[0], new File(Fetch.dir(c), w[0] + ".part").exists());
        }
    }

    @Test public void theReactionsFillTheirPageInTheirOrderAndADamagedOneComesAgain() throws Exception {
        KeyboardTest k = keyboard("{\"languages\":[\"en\"],\"gif_search\":true}");
        k.press("Find a GIF");
        assertTrue(names(k).contains("24 GIFs are on their way"));
        // The fourth doesn't come yet.
        network(a -> a.url().endsWith("/eyes.gif") ? "" : Phoney.github(a, asked));
        assertTrue(run());
        k.settle();
        assertTrue(names(k).toString(), names(k).containsAll(List.of("Preview Laugh", "Preview Love", "21 more are on their way")));
        assertTrue(through());
        k.settle();
        assertTrue(names(k).toString(), names(k).contains("One more is on its way") && names(k).indexOf("Preview Love") + 1 == names(k).indexOf("Preview Dead"));
        network(github);
        assertFalse(through());
        k.settle();
        assertTrue(names(k).toString(), names(k).indexOf("Preview Love") + 1 == names(k).indexOf("Preview Eyes") && names(k).stream().noneMatch(n -> n.contains("way")));
        assertEquals("in their order", "laugh", name(asked.get(0)));
        // One that is damaged is seen once it is to be shown.
        k.press("Back");
        File party = file("party");
        byte[] all = Files.readAllBytes(party.toPath());
        all[60_000] ^= 1;
        Files.write(party.toPath(), all);
        k.press("Find a GIF");
        for (int i = 0; i < 100 && party.exists(); i++) { Thread.sleep(10); Hand.settle(); k.settle(); }
        assertTrue(names(k).toString(), names(k).contains("One more is on its way"));
        assertFalse(run());
        k.settle();
        assertTrue(names(k).toString(), names(k).contains("Preview Party") && names(k).stream().noneMatch(n -> n.contains("way")));
    }

    private static String name(Phoney.Asked a) { return a.url().substring(a.url().lastIndexOf('/') + 1).replace(".gif", ""); }
    private static List<String> names(KeyboardTest k) { return k.surface.reader.all().stream().map(Reader.Node::name).toList(); }
}
