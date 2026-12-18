package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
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

    @Test public void incompleteNewestBuildNeverClaimsWeAreUpToDateOrOffersAnOlderDownload() throws Exception {
        for (String field : List.of("size", "digest", "browser_download_url", "state")) {
            JSONObject incomplete = release(113);
            incomplete.getJSONArray("assets").getJSONObject(1).remove(field);
            JSONArray feed = new JSONArray().put(incomplete).put(release(112));
            assertThrows(IOException.class, () -> AppUpdate.newer(feed, 111));
            assertThrows(IOException.class, () -> AppUpdate.newer(feed, 112));
        }
    }

    @Test public void conflictingCopiesOfANewerBuildAreNotAValidOffer() throws Exception {
        JSONObject other = release(113);
        other.getJSONArray("assets").getJSONObject(1).put("size", APK.length + 1);
        JSONArray feed = new JSONArray().put(release(113)).put(other);
        assertThrows(IOException.class, () -> AppUpdate.newer(feed, 111));
    }

    @Test public void cachedOfferKeepsTheExactAssetAndExpiresOnUpgrade() throws Exception {
        AppUpdate offer = AppUpdate.newer(new JSONArray().put(release(112)), 111);
        assertEquals(offer, AppUpdate.restore(offer.saved(), 111));
        assertNull(AppUpdate.restore(offer.saved(), 112));
        assertNull(AppUpdate.restore(offer.saved(), 119));
        assertNull(AppUpdate.restore("", 1));
        assertNull(AppUpdate.restore("not an offer", 1));
        assertNull(AppUpdate.restore("../" + offer.saved(), 111));
        assertNull(AppUpdate.restore(offer.saved().replace(offer.digest(), "sha256:abcd"), 111));
        assertNull(AppUpdate.restore(offer.saved().replace(" 3 ", " -1 "), 111));
    }

    @Test public void checksBothLengthAndDigestOnDownloadAndBeforeOpeningTheInstaller() throws Exception {
        AppUpdate update = AppUpdate.newer(new JSONArray().put(release(112)), 111);
        for (byte[] bad : new byte[][]{{1, 2}, {1, 2, 3, 4}, {1, 2, 4}}) {
            for (var out : new ByteArrayOutputStream[]{null, new ByteArrayOutputStream()}) {
                assertThrows(IOException.class, () -> update.transfer(new ByteArrayInputStream(bad), out,
                        new AppUpdate.Call(), ignored -> {}));
            }
        }
        var progress = new ArrayList<Integer>();
        var output = new ByteArrayOutputStream();
        update.transfer(new ByteArrayInputStream(APK), output, new AppUpdate.Call(), progress::add);
        assertArrayEquals(APK, output.toByteArray());
        assertEquals(List.of(100), progress);
        update.transfer(new ByteArrayInputStream(APK), null, new AppUpdate.Call(), ignored -> {});
    }

    @Test public void anAssetReplacementCannotReuseThePreviousVerifiedDownload() throws Exception {
        AppUpdate first = AppUpdate.newer(new JSONArray().put(release(115)), 114);
        AppUpdate changed = new AppUpdate(first.version(), first.code(), first.size(), "sha256:" + "f".repeat(64));
        assertEquals(first.name(), changed.name());
        assertNotEquals(first.cacheName(), changed.cacheName());
        assertEquals(first.cacheName(), AppUpdate.restore(first.saved(), 114).cacheName());
    }

    @Test public void aCancellationAndAPublishCannotBothSucceed() throws Exception {
        var before = new AppUpdate.Call();
        assertTrue(before.cancel());
        assertThrows(java.io.InterruptedIOException.class, before::beginPublish);
        var after = new AppUpdate.Call();
        after.beginPublish();
        assertFalse(after.cancel());
    }

    @Test public void cancellationStopsEvenIfTheStreamReturnsMoreData() throws Exception {
        var request = new AppUpdate.Call();
        var output = new ByteArrayOutputStream();
        var stream = new ByteArrayInputStream(APK) {
            @Override public int read(byte[] b, int off, int len) {
                return super.read(b, off, 1);
            }
        };
        AppUpdate update = AppUpdate.newer(new JSONArray().put(release(112)), 111);
        assertThrows(java.io.InterruptedIOException.class, () -> update.transfer(stream, output, request, p -> request.cancel()));
        assertEquals(1, output.size());
    }
}
