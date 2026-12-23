import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.DigestInputStream;
import java.security.KeyStore;
import java.security.MessageDigest;
import java.security.PrivateKey;
import java.security.Signature;
import java.util.Arrays;
import java.util.Base64;
import java.util.HexFormat;
import java.util.regex.Pattern;
import java.util.zip.ZipFile;

/** Offline release step. Sign only the identity of an already signed Hyvel APK. */
class SignUpdate {
    private static final String APP = "supply.notes.devkeyboard.dev";
    private static final Pattern PACKAGE = Pattern.compile("^package: name='" + Pattern.quote(APP)
            + "' versionCode='([1-9][0-9]{0,9})' versionName='([0-9]+\\.[0-9]+\\.[0-9]+(?:-[a-zA-Z0-9.-]+)?)'");

    private static String sdk(String tool, String... args) throws Exception {
        Path bin = Path.of(System.getenv("ANDROID_HOME"), "build-tools", "36.0.0", tool);
        var command = new ProcessBuilder(bin.toString()).redirectError(ProcessBuilder.Redirect.INHERIT);
        command.command().addAll(Arrays.asList(args));
        Process process = command.start();
        String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        if (process.waitFor() != 0) throw new IOException(tool + " rejected the APK");
        return output;
    }

    private static char[] password(String file) throws IOException {
        try (var reader = Files.newBufferedReader(Path.of(file))) {
            return reader.readLine().toCharArray();
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 4 || args.length > 5)
            throw new IllegalArgumentException("Expected APK keystore alias store-password-file [key-password-file]");
        Path apk = Path.of(args[0]).toRealPath();
        String report = sdk("apksigner", "verify", "--print-certs", apk.toString());
        var info = PACKAGE.matcher(sdk("aapt2", "dump", "badging", apk.toString()));
        if (!info.find()) throw new IllegalArgumentException("Expected a Hyvel package");
        String name = "hyvel-" + info.group(2) + "-" + info.group(1) + ".apk";
        if (!apk.getFileName().toString().equals(name)) throw new IllegalArgumentException("Expected " + name);

        var sha = MessageDigest.getInstance("SHA-256");
        long size;
        try (var input = new DigestInputStream(Files.newInputStream(apk), sha)) {
            size = input.transferTo(OutputStream.nullOutputStream());
        }
        String digest = HexFormat.of().formatHex(sha.digest());
        var store = KeyStore.getInstance(Path.of(args[1]).toFile(), password(args[3]));
        var cert = store.getCertificate(args[2]);
        String fingerprint = HexFormat.of().formatHex(sha.digest(cert.getEncoded()));
        if (report.contains("Signer #2 ") || report.lines().noneMatch(
                line -> line.equals("Signer #1 certificate SHA-256 digest: " + fingerprint)))
            throw new SecurityException("The selected signing certificate does not match the APK");

        String message = "Hyvel Android release v1\n" + APP + "\n" + name + " " + size + " sha256:" + digest + "\n";
        Signature proof = Signature.getInstance("SHA256withRSA");
        proof.initSign((PrivateKey) store.getKey(args[2], password(args[args.length - 1])));
        proof.update(message.getBytes(StandardCharsets.UTF_8));
        try (var zip = new ZipFile(apk.toFile())) {
            var notes = zip.getEntry("assets/release.md");
            if (notes == null) throw new IOException("Missing release notes");
            System.out.println(new String(zip.getInputStream(notes).readAllBytes(), StandardCharsets.UTF_8));
        }
        System.out.println("<!-- hyvel-android-v1:" + Base64.getEncoder().encodeToString(proof.sign()) + " -->");
    }
}
