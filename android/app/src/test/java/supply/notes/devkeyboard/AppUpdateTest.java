package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

public class AppUpdateTest {
    private static final byte[] APK = {1, 2, 3};

    private static JSONObject release(int build) throws Exception {
        String name = "hyvel-0.7.54-alpha-" + build + ".apk";
        JSONObject asset = new JSONObject().put("name", name).put("state", "uploaded")
                .put("size", APK.length).put("digest", "sha256:" + EngineData.hex(EngineData.sha256().digest(APK)))
                .put("browser_download_url", "https://github.com/notes-supply/hyvel/releases/download/v0.7.54-alpha/" + name);
        return new JSONObject().put("tag_name", "v0.7.54-alpha").put("draft", false).put("prerelease", true)
                .put("assets", new JSONArray().put(new JSONObject().put("name", "manifest.json")).put(asset));
    }

    @Test public void offersOnlyTheHighestPublicBuildAboveTheInstalledCode() throws Exception {
        JSONArray releases = new JSONArray().put(release(99)).put(release(113).put("draft", true))
                .put(release(112)).put(release(111));
        assertEquals(112, AppUpdate.newer(releases, 99).code());
        assertNull(AppUpdate.newer(releases, 112));
        assertNull(AppUpdate.newer(releases, 113));
    }

    @Test public void missingOrUntrustedAssetsAreNotAnUpToDateResult() throws Exception {
        JSONObject other = release(112);
        other.getJSONArray("assets").getJSONObject(1).put("browser_download_url", "https://example.org/hyvel.apk");
        JSONArray invalid = new JSONArray().put(other).put(release(111).put("tag_name", "v0.7.53-alpha"));
        assertThrows(IOException.class, () -> AppUpdate.newer(invalid, 100));
    }

    @Test public void rotatingDuringDownloadKeepsOneRequestAndDeliversTheApkToTheNewScreen() throws Exception {
        AppUpdate release = AppUpdate.newer(new JSONArray().put(release(112)), 111);
        File apk = new File("112.apk");
        var notified = new ArrayList<String>();
        var job = AppUpdate.Session.attach(null, message -> notified.add("original"));
        job.finish(release, null, "");
        notified.clear();
        assertTrue(job.begin());
        Runnable complete = () -> job.finish(release, apk, "");

        job.detach();
        var rotated = AppUpdate.Session.attach(job, message -> notified.add("rotated"));
        assertEquals(release, rotated.release);
        assertTrue(rotated.running);
        assertFalse(rotated.begin());
        complete.run();
        assertEquals(List.of("rotated"), notified);
        assertFalse(rotated.running);
        assertEquals(release, rotated.release);
        assertEquals(apk, rotated.apk);
    }

    @Test public void checksBothLengthAndDigestBeforeOpeningTheInstaller() throws Exception {
        AppUpdate update = AppUpdate.newer(new JSONArray().put(release(112)), 111);
        var file = Files.createTempFile("update", ".apk");
        try {
            for (byte[] bad : new byte[][]{{1, 2}, {1, 2, 3, 4}, {1, 2, 4}}) {
                assertThrows(IOException.class, () -> update.copy(new ByteArrayInputStream(bad), file.toFile()));
            }
            update.copy(new ByteArrayInputStream(APK), file.toFile());
            assertArrayEquals(APK, Files.readAllBytes(file));
        } finally { Files.delete(file); }
    }
}
