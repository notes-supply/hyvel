package supply.notes.devkeyboard;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.Signature;
import android.content.pm.SigningInfo;

import org.json.JSONArray;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.shadow.api.Shadow;

import java.io.File;
import java.io.RandomAccessFile;
import java.lang.reflect.InvocationTargetException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.PublicKey;
import java.security.cert.CertificateFactory;
import java.util.regex.Pattern;

/** An updater that people have, at work on the new APK: finding it, and the last look before Android's installer. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class Accept {
    private final Context c = RuntimeEnvironment.getApplication();
    private final Path at = Path.of(System.getenv("AT"));

    /** Older ones answer with the offer itself. */
    private static AppUpdate newer(JSONArray feed, long installed, PublicKey key) throws Exception {
        var m = AppUpdate.class.getDeclaredMethod("newer", JSONArray.class, long.class, PublicKey.class);
        m.setAccessible(true);
        try {
            Object found = m.invoke(null, feed, installed, key);
            if (found == null || found instanceof AppUpdate) return (AppUpdate) found;
            var offer = found.getClass().getDeclaredMethod("offer");
            offer.setAccessible(true);
            return (AppUpdate) offer.invoke(found);
        } catch (InvocationTargetException e) { throw (Exception) e.getCause(); }
    }

    private static PackageInfo info(PackageInfo of, String name, long code, byte[] signer) {
        of.packageName = "supply.notes.devkeyboard.dev";
        of.versionName = name;
        of.setLongVersionCode(code);
        of.signingInfo = Shadow.newInstanceOf(SigningInfo.class);
        shadowOf(of.signingInfo).setSignatures(new Signature[] {new Signature(signer)});
        return of;
    }

    @Test public void takesTheNewApp() throws Exception {
        File apk = new File(System.getenv("APK"));
        byte[] signer = Files.readAllBytes(at.resolve("signer.der"));
        PublicKey key = CertificateFactory.getInstance("X.509").generateCertificate(new java.io.ByteArrayInputStream(signer)).getPublicKey();
        JSONArray feed = new JSONArray(Files.readString(at.resolve("feed.json")));
        // What Android's own tools read in the APK.
        var says = Pattern.compile("package: name='([^']+)' versionCode='(\\d+)' versionName='([^']+)'.*").matcher(Files.readString(at.resolve("badging")).trim());
        assertTrue(says.matches());
        assertEquals("supply.notes.devkeyboard.dev", says.group(1));
        long code = Long.parseLong(says.group(2));

        AppUpdate offer = null;
        for (long have = 116; have < code; have++) {
            offer = newer(feed, have, key);
            assertEquals("on build " + have, code, offer.code());
            assertEquals(offer, AppUpdate.restore(offer.saved(), have));
        }
        assertNull(newer(feed, code, key));
        PublicKey another = java.security.KeyPairGenerator.getInstance("RSA").generateKeyPair().getPublic();
        assertThrows(SecurityException.class, () -> newer(feed, 116, another));

        // Downloaded, and looked at again just before it is installed.
        var pm = shadowOf(c.getPackageManager());
        info(pm.getInternalMutablePackageInfo(c.getPackageName()), "0.7.58-alpha", 116, signer);
        File here = offer.file(c);
        here.getParentFile().mkdirs();
        Files.copy(apk.toPath(), here.toPath());
        pm.setPackageArchiveInfo(here.getPath(), info(new PackageInfo(), says.group(3), code, signer));
        AppUpdate found = offer;
        found.verify(c, new AppUpdate.Call());
        // Someone else's key, or one bit that isn't as it was, and it is refused.
        pm.setPackageArchiveInfo(here.getPath(), info(new PackageInfo(), says.group(3), code, new byte[] {1}));
        assertThrows(SecurityException.class, () -> found.verify(c, new AppUpdate.Call()));
        try (var f = new RandomAccessFile(here, "rw")) { f.seek(1000); int b = f.read(); f.seek(1000); f.write(b ^ 1); }
        assertThrows(java.io.IOException.class, () -> found.verify(c, new AppUpdate.Call()));
        System.out.println("the updater of " + System.getenv("REF") + " takes " + apk.getName() + " (" + apk.length() + " bytes) on builds 116 to " + (code - 1));
    }
}
