package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.Signature;
import java.util.Base64;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.BeforeClass;
import org.junit.Test;

public class AppUpdateTest {
    private static final byte[] APK = {1, 2, 3};

    private static KeyPair key;

    @BeforeClass public static void makeTestKey() throws Exception {
        key = KeyPairGenerator.getInstance("RSA").generateKeyPair();
    }

    private static AppUpdate newer(JSONArray releases, long installed) throws Exception {
        return AppUpdate.newer(releases, installed, key.getPublic()).offer();
    }

    private static String notice(JSONObject asset) throws Exception {
        String message = "Hyvel Android release v1\nsupply.notes.devkeyboard.dev\n"
                + asset.getString("name") + " " + asset.getLong("size") + " " + asset.getString("digest") + "\n";
        Signature proof = Signature.getInstance("SHA256withRSA");
        proof.initSign(key.getPrivate());
        proof.update(message.getBytes(StandardCharsets.UTF_8));
        return "<!-- hyvel-android-v1:" + Base64.getEncoder().encodeToString(proof.sign()) + " -->";
    }

    private static JSONObject release(int build) throws Exception {
        String name = "hyvel-0.7.54-alpha-" + build + ".apk";
        JSONObject asset = new JSONObject().put("name", name).put("state", "uploaded")
                .put("size", APK.length).put("digest", "sha256:" + EngineData.hex(EngineData.sha256().digest(APK)))
                .put("browser_download_url", "https://github.com/notes-supply/hyvel/releases/download/v0.7.54-alpha/" + name);
        return new JSONObject().put("tag_name", "v0.7.54-alpha").put("draft", false).put("prerelease", true)
                .put("body", "Release notes.\r\n\r\n" + notice(asset) + "\r\n")
                .put("assets", new JSONArray().put(new JSONObject().put("name", "manifest.json")).put(asset));
    }

    @Test public void offersOnlyTheHighestPublicBuildAboveTheInstalledCode() throws Exception {
        JSONArray releases = new JSONArray().put(release(99)).put(release(113).put("draft", true))
                .put(release(112)).put(release(111));
        assertEquals(112, newer(releases, 99).code());
        assertNull(newer(releases, 112));
        assertNull(newer(releases, 113));
    }

    @Test public void notesCoverOnlyNewerPublicBuildsNewestFirstAndNeverChangeTheApkIdentity() throws Exception {
        JSONObject newest = release(115);
        String body = newest.getString("body");
        JSONArray feed = new JSONArray().put(release(113).put("body", "First"))
                .put(release(116).put("draft", true)).put(newest).put(release(112))
                .put(release(114).put("body", "Second"));
        var result = AppUpdate.newer(feed, 112, key.getPublic());
        assertEquals("## Hyvel 0.7.54-alpha\n\nRelease notes.\n\n## Hyvel 0.7.54-alpha\n\nSecond"
                + "\n\n## Hyvel 0.7.54-alpha\n\nFirst", result.notes());
        newest.put("body", "x".repeat(1_000_000) + body);
        var large = AppUpdate.newer(feed, 112, key.getPublic());
        assertTrue(large.notes().length() <= 32768);
        assertTrue(large.notes().endsWith("First"));
        assertEquals(result.offer().saved(), large.offer().saved());
        assertEquals(result.offer().cacheName(), large.offer().cacheName());
        assertEquals("", AppUpdate.newer(feed, 115, key.getPublic()).notes());
    }

    @Test public void authenticatesTheReleaseBeforeOfferingToDownload() throws Exception {
        JSONObject next = release(116);
        JSONArray feed = new JSONArray().put(next).put(release(115).put("body", "Unsigned history"));
        assertEquals(116, newer(feed, 115).code());
        var otherKey = KeyPairGenerator.getInstance("RSA").generateKeyPair().getPublic();
        assertThrows(SecurityException.class, () -> AppUpdate.newer(feed, 115, otherKey));
        String valid = next.getString("body");
        for (String invalid : List.of("", valid + valid, valid.replace(" -->", "! -->"),
                release(117).getString("body"), "<!-- hyvel-android-v1:AA== -->")) {
            next.put("body", invalid);
            assertThrows(SecurityException.class, () -> newer(feed, 115));
        }
        next.put("body", valid);
        JSONObject asset = next.getJSONArray("assets").getJSONObject(1);
        asset.put("size", APK.length + 1);
        assertThrows(SecurityException.class, () -> newer(feed, 115));
        asset.put("size", APK.length).put("digest", "sha256:" + "a".repeat(64));
        assertThrows(SecurityException.class, () -> newer(feed, 115));
        // A provider can tamper with both fields at once. The trusted key still decides.
        assertEquals(116, newer(new JSONArray().put(next.put("body", notice(asset))), 115).code());
    }

    @Test public void missingOrUntrustedAssetsAreNotAnUpToDateResult() throws Exception {
        JSONObject other = release(112);
        other.getJSONArray("assets").getJSONObject(1).put("browser_download_url", "https://example.org/hyvel.apk");
        JSONArray invalid = new JSONArray().put(other).put(release(111).put("tag_name", "v0.7.53-alpha"));
        assertThrows(IOException.class, () -> newer(invalid, 100));
    }

    @Test public void incompleteNewestBuildNeverClaimsWeAreUpToDateOrOffersAnOlderDownload() throws Exception {
        for (String field : List.of("size", "digest", "browser_download_url", "state")) {
            JSONObject incomplete = release(113);
            incomplete.getJSONArray("assets").getJSONObject(1).remove(field);
            JSONArray feed = new JSONArray().put(incomplete).put(release(112));
            assertThrows(IOException.class, () -> newer(feed, 111));
            assertThrows(IOException.class, () -> newer(feed, 112));
        }
    }

    @Test public void aMismatchedTagOnTheNewestApkIsAnIncompleteRelease() throws Exception {
        JSONArray releases = new JSONArray().put(release(112)).put(release(113).put("tag_name", "v0.7.53-alpha"));
        assertThrows(IOException.class, () -> newer(releases, 112));
    }

    @Test public void theCacheBindsAllReleaseFieldsEvenIfTwoOffersClaimTheSameBytes() throws Exception {
        AppUpdate first = newer(new JSONArray().put(release(115)), 114);
        AppUpdate other = newer(new JSONArray().put(release(116)), 114);
        assertNotEquals(first.cacheName(), other.cacheName());
        assertNotEquals(first.cacheName(), new AppUpdate(first.version(), first.code(), 4, first.digest()).cacheName());
        assertNotEquals(first.cacheName(), new AppUpdate("0.8.0", first.code(), first.size(), first.digest()).cacheName());
    }

    @Test public void conflictingCopiesOfANewerBuildAreNotAValidOffer() throws Exception {
        JSONObject other = release(113);
        other.getJSONArray("assets").getJSONObject(1).put("size", APK.length + 1);
        JSONArray feed = new JSONArray().put(release(113)).put(other);
        assertThrows(IOException.class, () -> newer(feed, 111));
    }

    @Test public void legacyOfferWithoutNotesStillHasItsPublicReleasePage() {
        String saved = "hyvel-0.7.65-alpha-125.apk 15000000 sha256:" + "a".repeat(64);
        AppUpdate offer = AppUpdate.restore(saved, 124);
        assertEquals(saved, offer.saved());
        assertEquals("https://github.com/notes-supply/hyvel/releases/tag/v0.7.65-alpha",
                AppUpdate.releaseUrl(offer.version()));
    }

    @Test public void cachedOfferKeepsTheExactAssetAndExpiresOnUpgrade() throws Exception {
        AppUpdate offer = newer(new JSONArray().put(release(112)), 111);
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
        AppUpdate update = newer(new JSONArray().put(release(112)), 111);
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
        AppUpdate first = newer(new JSONArray().put(release(115)), 114);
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
        AppUpdate update = newer(new JSONArray().put(release(112)), 111);
        assertThrows(java.io.InterruptedIOException.class, () -> update.transfer(stream, output, request, p -> request.cancel()));
        assertEquals(1, output.size());
    }
}
