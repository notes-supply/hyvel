package supply.notes.devkeyboard;

import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyPairGenerator;
import java.security.cert.CertificateFactory;
import org.json.JSONArray;

public final class Legacy {
    public static void main(String[] args) throws Exception {
        var feed = new JSONArray(Files.readString(Path.of(System.getenv("FEED"))));
        long code = Long.parseLong(System.getenv("CODE"));
        var factory = CertificateFactory.getInstance("X.509");
        try (var in = Files.newInputStream(Path.of(System.getenv("SIGNER")))) {
            var key = factory.generateCertificate(in).getPublicKey();
            for (long v = 116; v < code; v++) {
                var offer = AppUpdate.newer(feed, v, key).offer();
                if (offer == null || offer.code() != code || !offer.name().equals(System.getenv("APK")))
                    throw new AssertionError(v + " was not offered " + code);
            }
            for (long v : new long[] {code, code + 1})
                if (AppUpdate.newer(feed, v, key).offer() != null)
                    throw new AssertionError(v + " was offered an update");
        }
        var other = KeyPairGenerator.getInstance("RSA").generateKeyPair().getPublic();
        try {
            AppUpdate.newer(feed, 116, other);
            throw new AssertionError("Wrong key accepted");
        } catch (SecurityException expected) {
            System.out.println("Java updater accepted build " + code + " and rejected another key");
        }
    }
}
