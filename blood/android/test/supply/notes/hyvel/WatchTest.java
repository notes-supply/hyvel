package supply.notes.hyvel;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.job.JobScheduler;
import android.content.Context;
import android.content.SharedPreferences;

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
    private int asked;
    @Before public void fakeGithub() { Phoney.server(a -> { asked++; return a.url().startsWith("https://api.github.com/repos/notes-supply/hyvel/releases") ? github : ""; }); }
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
        assertTrue(look());
        assertEquals("told once", 0, shadowOf(notices).size());
        int before = asked;
        Hand h = new Hand("{}");
        h.press("About");
        assertNotNull(h.names().toString(), h.find("Download · 41.0 MB"));
        assertEquals("without asking GitHub again", before, asked);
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

    @Test public void withoutPermissionNothingIsAskedOfTheNetworkAndThePageSaysWhy() throws Exception {
        shadowOf(RuntimeEnvironment.getApplication()).denyPermissions(android.Manifest.permission.POST_NOTIFICATIONS);
        kept.edit().putBoolean("alerts", true).putLong("installed", build()).commit();
        assertFalse(org.robolectric.Robolectric.setupService(supply.notes.devkeyboard.UpdateJob.class).onStartJob(null));
        Hand h = new Hand("{}");
        h.press("About");
        assertNotNull(h.find("Notification settings"));
    }
}
