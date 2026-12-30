package supply.notes.hyvel;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.content.pm.Signature;
import android.content.pm.SigningInfo;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyStore;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.shadow.api.Shadow;
import supply.notes.devkeyboard.UpdateJob;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class ReleaseCheck {
    private final android.app.Application app = RuntimeEnvironment.getApplication();

    private String look(long build, byte[] signer) throws Exception {
        var info = shadowOf(app.getPackageManager()).getInternalMutablePackageInfo(app.getPackageName());
        info.setLongVersionCode(build);
        info.signingInfo = Shadow.newInstanceOf(SigningInfo.class);
        shadowOf(info.signingInfo).setSignatures(new Signature[] {new Signature(signer)});
        var kept = app.getSharedPreferences("hyvel-updates", 0);
        kept.edit().clear().putBoolean("alerts", true).putLong("installed", build).commit();
        assertTrue(Robolectric.setupService(UpdateJob.class).onStartJob(Shadow.newInstanceOf(android.app.job.JobParameters.class)));
        Hand.settle();
        return kept.contains("checked") ? kept.getString("offer", "") : null;
    }

    @Test public void feed() throws Exception {
        String feed = Files.readString(Path.of(System.getenv("FEED")), StandardCharsets.ISO_8859_1);
        String apk = System.getenv("APK") + " ";
        long code = Long.parseLong(System.getenv("CODE"));
        Phoney.server(a -> a.url().startsWith("https://api.github.com/repos/notes-supply/hyvel/releases?") ? feed : "");
        shadowOf(app).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS);
        byte[] ours = Files.readAllBytes(Path.of(System.getenv("SIGNER")));
        var store = KeyStore.getInstance("PKCS12");
        try (var in = getClass().getResourceAsStream("/signer.p12")) {
            store.load(in, "synthetic".toCharArray());
        }
        for (long v = Math.min(132, code - 1); v < code; v++) {
            String offer = look(v, ours);
            assertTrue(v + " was offered " + offer, offer != null && offer.startsWith(apk));
        }
        for (long v : new long[] {code, code + 1}) assertEquals("Build " + v, "", look(v, ours));
        assertNull("Wrong key accepted", look(code - 1, store.getCertificate("a").getEncoded()));
        System.out.println("Blood updater accepted build " + code + " and rejected another key");
    }
}
