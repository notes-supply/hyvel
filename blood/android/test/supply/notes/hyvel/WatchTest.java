package supply.notes.hyvel;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.job.JobScheduler;
import android.content.Context;
import android.content.SharedPreferences;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.zip.DeflaterOutputStream;

import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

/** Looking for updates in the background, with the old app's names: a person who asked for it before the update is still asked for. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35, qualifiers = "w411dp-h891dp-420dpi")
public final class WatchTest {
    private static final String DIGEST = "sha256:" + "ab".repeat(32), OFFER = "hyvel-99.0.1-alpha-9001.apk 41000000 " + DIGEST;
    private final Context c = RuntimeEnvironment.getApplication();
    private final SharedPreferences kept = c.getSharedPreferences("hyvel-updates", 0);
    private final NotificationManager notices = c.getSystemService(NotificationManager.class);

    @Before public void allow() { shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS); }

    private long build() throws Exception { return c.getPackageManager().getPackageInfo(c.getPackageName(), 0).getLongVersionCode(); }

    @Test public void theSwitchPlansTheJobTodaysAppPlannedAndStopsIt() throws Exception {
        Hand h = new Hand("{}");
        h.press("About");
        h.press("Notify about updates");
        var job = c.getSystemService(JobScheduler.class).getPendingJob(115);
        assertEquals("supply.notes.devkeyboard.UpdateJob", job.getService().getClassName());
        assertTrue(job.isPersisted() && job.getIntervalMillis() == 3 * 3_600_000 && kept.getBoolean("alerts", false));
        assertNotNull(notices.getNotificationChannel("hyvel-updates"));
        h.press("Notify about updates");
        assertNull(c.getSystemService(JobScheduler.class).getPendingJob(115));
        assertFalse(kept.getBoolean("alerts", true));
    }

    @Test public void someoneWhoAskedBeforeTheUpdateNeedNotAskAgain() throws Exception {
        kept.edit().putBoolean("alerts", true).putLong("installed", 1).putString("offer", OFFER).commit();
        java.io.File old = new java.io.File(c.getCacheDir(), "updates/0123.apk");
        old.getParentFile().mkdirs();
        java.nio.file.Files.writeString(old.toPath(), "the file this build came in");
        Hand h = new Hand("{}");
        h.press("About");
        assertTrue(h.on("Notify about updates"));
        assertNotNull(c.getSystemService(JobScheduler.class).getPendingJob(115));
        assertNull("found by the build before", h.find("Download · 41.0 MB"));
        assertFalse(old.exists());
    }

    @Test public void theKeyboardMovesADailyPlanToTheOneOfThisBuildAndLeavesThatAlone() throws Exception {
        var jobs = c.getSystemService(JobScheduler.class);
        var daily = new android.app.job.JobInfo.Builder(115, new android.content.ComponentName(c, "supply.notes.devkeyboard.UpdateJob")).setPeriodic(86_400_000).setPersisted(true).build();
        jobs.schedule(daily);
        org.robolectric.Robolectric.buildService(supply.notes.devkeyboard.KeyboardService.class).create();
        Hand.settle();
        assertSame("nobody asked for it", daily, jobs.getPendingJob(115));
        kept.edit().putBoolean("alerts", true).commit();
        org.robolectric.Robolectric.buildService(supply.notes.devkeyboard.KeyboardService.class).create();
        Hand.settle();
        var now = jobs.getPendingJob(115);
        assertEquals(3 * 3_600_000, now.getIntervalMillis());
        org.robolectric.Robolectric.buildService(supply.notes.devkeyboard.KeyboardService.class).create();
        Hand.settle();
        assertSame("the time that passed still counts", now, jobs.getPendingJob(115));
    }

    /** What GitHub answers now. Nothing leaves the computer. */
    private String github = "";
    @Before public void fakeGithub() { Phoney.server(a -> a.url().startsWith("https://api.github.com/repos/notes-supply/hyvel/releases") ? github : ""); }
    @org.junit.After public void noGithub() { Phoney.server(null); }

    /** A release as the release script makes it, proven by `key`. */
    private static String release(java.security.PrivateKey key) throws Exception {
        var proof = java.security.Signature.getInstance("SHA256withRSA");
        proof.initSign(key);
        proof.update(Errands.bytes("Hyvel Android release v1\nsupply.notes.devkeyboard.dev\n" + OFFER + "\n"));
        String apk = OFFER.split(" ")[0], tag = "v99.0.1-alpha";
        return new org.json.JSONArray().put(new org.json.JSONObject().put("tag_name", tag).put("draft", false)
                .put("body", "News.\n<!-- hyvel-android-v1:" + java.util.Base64.getEncoder().encodeToString(proof.sign()) + " -->")
                .put("assets", new org.json.JSONArray().put(new org.json.JSONObject().put("name", apk).put("state", "uploaded").put("size", 41000000).put("digest", DIGEST)
                        .put("browser_download_url", "https://github.com/notes-supply/hyvel/releases/download/" + tag + "/" + apk)))).toString();
    }

    /** Runs the job as Android would, and says whether it told Android that it is done. */
    private boolean look() throws Exception {
        var job = org.robolectric.Robolectric.setupService(supply.notes.devkeyboard.UpdateJob.class);
        assertTrue(job.onStartJob(org.robolectric.shadow.api.Shadow.newInstanceOf(android.app.job.JobParameters.class)));
        Hand.settle();
        return shadowOf(job).getIsJobFinished();
    }

    @Test public void theJobAnnouncesAProvenReleaseOnceAndThePageHasItAtOnce() throws Exception {
        // The certificate of a synthetic signer, and its key.
        var store = java.security.KeyStore.getInstance("PKCS12");
        try (var in = getClass().getResourceAsStream("/signer.p12")) { store.load(in, "synthetic".toCharArray()); }
        var signer = (java.security.PrivateKey) store.getKey("a", "synthetic".toCharArray());
        var info = shadowOf(c.getPackageManager()).getInternalMutablePackageInfo(c.getPackageName());
        info.signingInfo = org.robolectric.shadow.api.Shadow.newInstanceOf(android.content.pm.SigningInfo.class);
        shadowOf(info.signingInfo).setSignatures(new android.content.pm.Signature[] {new android.content.pm.Signature(store.getCertificate("a").getEncoded())});
        kept.edit().putBoolean("alerts", true).putLong("installed", build()).commit();

        var stranger = java.security.KeyPairGenerator.getInstance("RSA").generateKeyPair().getPrivate();
        for (String bad : new String[] {release(stranger), "[]", "not json"}) {
            github = bad;
            assertTrue(look());
            assertEquals(bad, 0, shadowOf(notices).size());
            assertEquals("", kept.getString("offer", ""));
        }

        github = release(signer);
        assertTrue(look());
        Notification n = shadowOf(notices).getNotification(115);
        assertEquals("Hyvel 99.0.1-alpha is available", n.extras.getString(Notification.EXTRA_TITLE));
        assertEquals("Review build 9001 and choose when to download.", n.extras.getString(Notification.EXTRA_TEXT));
        assertEquals("about", shadowOf(n.contentIntent).getSavedIntent().getStringExtra("page"));
        notices.cancelAll();
        List<String> conditions = new ArrayList<>();
        Phoney.server(a -> {
            conditions.add(a.with().get("If-None-Match"));
            return Phoney.SAME;
        });
        assertTrue(look());
        assertEquals("told once", 0, shadowOf(notices).size());
        Hand h = new Hand("{}");
        h.press("About");
        assertNotNull(h.names().toString(), h.find("Download · 41.0 MB"));
        assertEquals("without asking GitHub again", 1, conditions.size());
        h.press("Check again");
        assertEquals(List.of(Phoney.TAG, Phoney.TAG), conditions);
        assertNotNull(h.find("Download · 41.0 MB"));
        assertFalse(h.says("Couldn’t check GitHub. Try again later."));
        shadowOf(info.signingInfo).setSignatures(new android.content.pm.Signature[] {new android.content.pm.Signature(new byte[64])});
        h.press("Check again");
        assertNull(h.find("Download · 41.0 MB"));
    }

    @Test public void aDownloadLeadsStraightToInstallAndAFileFromSomeoneElseBackToTheDownload() throws Exception {
        String apk = "not from Hyvel's signer ".repeat(5000);
        kept.edit().putLong("installed", build()).putString("offer", OFFER.split(" ")[0] + " " + apk.length() + " sha256:" + Errands.sum(java.nio.ByteBuffer.wrap(apk.getBytes()))).commit();
        Phoney.server(a -> a.url().endsWith(OFFER.split(" ")[0]) ? apk : "");
        shadowOf(c.getPackageManager()).setCanRequestPackageInstalls(true);
        Hand h = new Hand("{}");
        h.press("About");
        h.press("Download · 0.1 MB");
        assertNotNull(h.names().toString(), h.find("Install update"));
        h.press("Install update");
        assertNotNull(h.names().toString(), h.find("Download · 0.1 MB"));
        assertTrue(h.names().toString(), h.says("The saved update couldn’t be verified. Download it again."));
    }

    private static byte[] compressed(byte[] bytes) throws Exception {
        var data = new ByteArrayOutputStream();
        try (var out = new DeflaterOutputStream(data)) { out.write(bytes); }
        return data.toByteArray();
    }

    private static byte[] patch(byte[] base, byte[] apk) throws Exception {
        byte[] steps = compressed(ByteBuffer.allocate(12).putInt(0).putInt(base.length).putInt(apk.length - base.length).array());
        byte[] changes = Arrays.copyOf(apk, base.length);
        for (int i = 0; i < changes.length; i++) changes[i] -= base[i];
        byte[] delta = compressed(changes), tail = compressed(Arrays.copyOfRange(apk, base.length, apk.length));
        int a = 40 + steps.length, b = a + delta.length;
        return ByteBuffer.allocate(b + tail.length).putInt(a).putInt(b)
                .put(base.length == 0 ? new byte[32] : MessageDigest.getInstance("SHA-256").digest(base))
                .put(steps).put(delta).put(tail).array();
    }

    private static String asset(String name, byte[] bytes) throws Exception {
        return name + " " + bytes.length + " sha256:" + Errands.sum(ByteBuffer.wrap(bytes));
    }

    @Test public void brokenDownloadsResumeAndOnlyTheOfferedApkReachesInstall() throws Exception {
        Errands.patience = 1;
        shadowOf(c.getPackageManager()).setCanRequestPackageInstalls(true);
        var installed = Files.createTempFile(c.getCacheDir().toPath(), "old", ".apk");
        c.getApplicationInfo().sourceDir = installed.toString();
        String name = OFFER.split(" ")[0];
        var target = c.getCacheDir().toPath().resolve("updates/" + name);
        byte[] apk = new byte[350000];
        new java.util.Random(48).nextBytes(apk);
        Arrays.fill(apk, 0, 100000, (byte) 0);
        byte[] old = Arrays.copyOf(apk, 250000);
        old[42]++;
        for (String mode : List.of("delta", "full", "wrong base", "wrong result", "corrupt", "bad digest", "missing", "no patch")) {
            Files.deleteIfExists(target);
            Files.write(installed, mode.equals("wrong base") ? apk : old);
            String small = mode.equals("full") ? "full.patch" : "from-" + build() + ".patch";
            byte[] result = apk.clone();
            if (mode.equals("wrong result")) result[17]++;
            byte[] patch = patch(mode.equals("full") ? new byte[0] : old, result);
            if (mode.equals("corrupt")) patch[47] ^= 32;
            String offer = asset(name, apk);
            if (!mode.equals("no patch")) offer += " " + asset(small, patch);
            kept.edit().putLong("installed", build()).putString("offer", offer).commit();
            List<String> requests = new ArrayList<>();
            Phoney.server(a -> {
                boolean full = a.url().endsWith(name);
                String file = full ? name : small;
                String range = a.with().get("Range");
                requests.add(file + " " + range);
                if (!a.url().endsWith(file)) return "";
                if (!full && mode.equals("missing")) return Phoney.MISSING;
                if (!full && mode.equals("bad digest")) return "x".repeat(patch.length);
                String data = new String(full ? apk : patch, StandardCharsets.ISO_8859_1);
                return range == null ? Phoney.broken(data.substring(0, 40000)) : data.substring(40000);
            });
            Hand h = new Hand("{}", "about");
            h.press("Download · " + (mode.equals("no patch") ? "0.4" : mode.equals("full") ? "0.3" : "0.1") + " MB");
            assertNotNull(mode + requests + h.names(), h.find("Install update"));
            assertArrayEquals(mode, apk, Files.readAllBytes(target));
            if (!mode.equals("no patch")) assertEquals(mode, small + " null", requests.get(0));
            String expected = mode.equals("delta") || mode.equals("full") ? small : name;
            assertEquals(mode, expected + " bytes=40000-", requests.get(requests.size() - 1));
            if (expected.equals(small)) assertEquals(mode, 2, requests.size());
            if (mode.equals("missing")) assertEquals(mode, 3, requests.size());
            if (mode.equals("bad digest")) assertEquals(mode, 4, requests.size());
            h.screen.pause().stop().destroy();
        }
    }

    @Test public void aLostPatchPicksUpOnTheNextTapEvenWithSomeOfTheApkHere() throws Exception {
        Errands.patience = 1;
        String name = OFFER.split(" ")[0];
        byte[] apk = new byte[500000];
        new java.util.Random(27).nextBytes(apk);
        Arrays.fill(apk, 0, 300000, (byte) 0);
        byte[] patch = patch(new byte[0], apk);
        String data = new String(patch, StandardCharsets.ISO_8859_1);
        kept.edit().putLong("installed", build()).putString("offer", asset(name, apk) + " " + asset("full.patch", patch)).commit();
        List<Phoney.Asked> requests = new ArrayList<>();
        Phoney.server(a -> {
            requests.add(a);
            return requests.size() == 1 ? Phoney.broken(data.substring(0, 80000)) : "";
        });
        Hand h = new Hand("{}", "about");
        h.press("Download · 0.2 MB");
        assertTrue(requests.toString(), requests.stream().allMatch(a -> a.url().endsWith("full.patch")));
        assertNotNull(h.names().toString(), h.find("Download · 0.1 MB"));
        var file = c.getCacheDir().toPath().resolve("updates/" + name);
        Files.write(file.resolveSibling(name + ".part"), Arrays.copyOf(apk, 1000));
        h.screen.pause().resume();
        requests.clear();
        Phoney.server(a -> { requests.add(a); return data.substring(80000); });
        h.press("Download · 0.1 MB");
        assertEquals(1, requests.size());
        assertEquals("bytes=80000-", requests.get(0).with().get("Range"));
        assertArrayEquals(apk, Files.readAllBytes(file));
    }

    @Test public void aPatchThatIsOfNoUseIsFetchedOnlyOnce() throws Exception {
        Errands.patience = 1;
        String name = OFFER.split(" ")[0];
        byte[] apk = new byte[500000];
        new java.util.Random(31).nextBytes(apk);
        Arrays.fill(apk, 0, 300000, (byte) 0);
        // Made for another app than the one that is installed here.
        byte[] patch = patch(new byte[] {1, 2, 3}, apk);
        String from = "from-" + build() + ".patch", data = new String(patch, StandardCharsets.ISO_8859_1), all = new String(apk, StandardCharsets.ISO_8859_1);
        kept.edit().putLong("installed", build()).putString("offer", asset(name, apk) + " " + asset(from, patch)).commit();
        List<String> patches = new ArrayList<>(), rest = new ArrayList<>();
        Phoney.server(a -> {
            if (a.url().endsWith(".patch")) { patches.add(a.url()); return data; }
            rest.add(a.with().getOrDefault("Range", ""));
            return rest.size() == 1 ? Phoney.broken(all.substring(0, 100000)) : rest.size() <= 6 ? "" : all.substring(100000);
        });
        Hand h = new Hand("{}", "about");
        h.press("Download · 0.2 MB");
        assertNotNull(h.names().toString(), h.find("Download · 0.4 MB"));
        assertTrue(h.names().toString(), h.names().stream().anyMatch(n -> n.startsWith("Download failed")));
        h.press("Download · 0.4 MB");
        assertEquals(1, patches.size());
        assertEquals("bytes=100000-", rest.get(rest.size() - 1));
        assertArrayEquals(apk, Files.readAllBytes(c.getCacheDir().toPath().resolve("updates/" + name)));
    }

    @Test public void anUpdateOnItsWayHoldsNothingElseUp() throws Exception {
        String name = OFFER.split(" ")[0];
        byte[] apk = new byte[300000];
        kept.edit().putLong("installed", build()).putString("offer", asset(name, apk)).commit();
        var asked = new java.util.concurrent.CountDownLatch(1);
        var goesOn = new java.util.concurrent.CountDownLatch(1);
        Phoney.server(a -> { asked.countDown(); try { goesOn.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); } return ""; });
        Errands errands = new Errands(c, (what, n, text) -> {});
        errands.run(18, 0, new String[] {"https://github.com/notes-supply/hyvel/releases/download/v1/", asset(name, apk)});
        try {
            asked.await();
            Vault vault = new Vault(c);
            vault.file("pins").getParentFile().mkdirs();
            Files.writeString(vault.file("pins").toPath(), "what someone copied");
            errands.run(15, 0, new String[] {"pins"});
            Errands.IO.submit(() -> {}).get(5, TimeUnit.SECONDS);
            assertFalse(vault.file("pins").exists());
        } finally { errands.run(19, 0, new String[0]); goesOn.countDown(); }
    }

    @Test public void aCompletePatchStaysUntilThePhoneCanSaveTheApk() throws Exception {
        Errands.patience = 1;
        String name = OFFER.split(" ")[0];
        byte[] apk = new byte[300000], patch = patch(new byte[0], apk);
        kept.edit().putLong("installed", build()).putString("offer", asset(name, apk) + " " + asset("full.patch", patch)).commit();
        var file = c.getCacheDir().toPath().resolve("updates/" + name);
        Files.createDirectories(file);
        Files.write(file.resolveSibling(name + ".patch.part"), patch);
        List<Phoney.Asked> requests = new ArrayList<>();
        Phoney.server(a -> { requests.add(a); return ""; });
        Hand h = new Hand("{}", "about");
        h.press("Verify download");
        assertTrue(requests.toString(), requests.isEmpty());
        Files.delete(file);
        h.press("Verify download");
        assertArrayEquals(apk, Files.readAllBytes(file));
        assertTrue(requests.toString(), requests.isEmpty());
    }

    @Test public void aNewOfferWaitsForTheOldDownloadToFinishBeforeCleaningUp() throws Exception {
        Errands.patience = 1;
        String name = OFFER.split(" ")[0];
        byte[] apk = new byte[300000];
        kept.edit().putLong("installed", build()).putString("offer", asset(name, apk)).commit();
        var resumed = new CountDownLatch(1);
        var finish = new CountDownLatch(1);
        Phoney.server(a -> {
            if (!a.with().containsKey("Range")) return Phoney.broken("\0".repeat(90000));
            resumed.countDown();
            try { finish.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); }
            return "\0".repeat(210000);
        });
        Hand h = new Hand("{}", "about");
        var part = c.getCacheDir().toPath().resolve("updates/" + name + ".part");
        try {
            h.act(h.find("Download · 0.3 MB"));
            assertTrue(resumed.await(2, TimeUnit.SECONDS));
            Watch.found(c, OFFER.replace("99.0.1-alpha-9001", "99.0.2-alpha-9002"), "New", 1);
            assertEquals(90000, Files.size(part));
        } finally {
            finish.countDown();
            Hand.settle();
        }
        assertFalse(Files.exists(part));
        assertFalse(Files.exists(part.resolveSibling(name)));
        assertNotNull(h.names().toString(), h.find("Download · 41.0 MB"));
        assertTrue(h.says("Update to 99.0.2-alpha"));
    }

    @Test public void aLateAnswerCannotEndTheNextDownload() throws Exception {
        byte[] apk = new byte[300000];
        kept.edit().putLong("installed", build()).putString("offer", asset(OFFER.split(" ")[0], apk)).commit();
        Hand h = new Hand("{}", "about");
        var first = new CountDownLatch(1);
        Phoney.server(a -> {
            try { first.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); }
            return "a".repeat(apk.length);
        });
        try { h.act(h.find("Download · 0.3 MB")); } finally { first.countDown(); }
        Errands.UPDATES.submit(() -> {}).get();
        var next = new CountDownLatch(1);
        Errands.UPDATES.submit(() -> { next.await(); return null; });
        try {
            assertTrue(h.page().reader.performAction(h.find("Cancel download").id(), android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK, null));
            assertTrue(h.act(h.find("Download · 0.3 MB")));
            assertNotNull(h.names().toString(), h.find("Cancel download"));
            h.act(h.find("Cancel download"));
        } finally {
            next.countDown();
            Hand.settle();
        }
    }

    @Test public void cancelDoesNotWaitForAnotherTry() throws Exception {
        Errands.patience = 1;
        byte[] apk = new byte[300000];
        String name = OFFER.split(" ")[0];
        kept.edit().putLong("installed", build()).putString("offer", asset(name, apk)).commit();
        var first = new CountDownLatch(1);
        Phoney.server(a -> {
            if (!a.with().containsKey("Range")) return Phoney.broken("a".repeat(90000));
            Errands.patience = 60000;
            first.countDown();
            return "";
        });
        Hand h = new Hand("{}", "about");
        h.act(h.find("Download · 0.3 MB"));
        assertTrue(first.await(2, TimeUnit.SECONDS));
        h.act(h.find("Cancel download"));
        Errands.UPDATES.submit(() -> {}).get(2, TimeUnit.SECONDS);
        Hand.settle();
        assertNotNull(h.names().toString(), h.find("Download · 0.2 MB"));
        assertNull(h.find("Cancel download"));
        assertNull(h.find("Install update"));
    }

    @Test public void withoutPermissionNothingIsAskedOfTheNetworkAndThePageSaysWhy() throws Exception {
        shadowOf(RuntimeEnvironment.getApplication()).denyPermissions(android.Manifest.permission.POST_NOTIFICATIONS);
        kept.edit().putBoolean("alerts", true).putLong("installed", build()).commit();
        assertFalse(org.robolectric.Robolectric.setupService(supply.notes.devkeyboard.UpdateJob.class).onStartJob(null));
        Hand h = new Hand("{}");
        h.press("About");
        assertNotNull(h.find("Notification settings"));
    }
}
