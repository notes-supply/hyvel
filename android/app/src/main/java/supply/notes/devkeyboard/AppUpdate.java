package supply.notes.devkeyboard;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Network;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InterruptedIOException;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.PublicKey;
import java.security.cert.CertificateFactory;
import java.util.Base64;
import java.util.TreeMap;
import java.util.function.IntConsumer;
import java.util.regex.Pattern;

record AppUpdate(String version, long code, long size, String digest) {
    private static final String REPO = "https://github.com/notes-supply/hyvel/releases/";
    private static final String FEED = "https://api.github.com/repos/notes-supply/hyvel/releases?per_page=30";
    private static final Pattern APK = Pattern.compile("hyvel-([0-9]+\\.[0-9]+\\.[0-9]+(?:-[a-zA-Z0-9.-]+)?)-([1-9][0-9]{0,9})\\.apk");

    String name() { return "hyvel-" + version + "-" + code + ".apk"; }
    String cacheName() {
        return EngineData.hex(EngineData.sha256().digest(saved().getBytes(StandardCharsets.UTF_8))) + ".apk";
    }
    static String releaseUrl(String version) { return REPO + "tag/v" + version; }
    String url() { return REPO + "download/v" + version + "/" + name(); }
    String saved() { return name() + " " + size + " " + digest; }

    private boolean valid() {
        return size > 0 && size <= 256L << 20 && digest.matches("sha256:[0-9a-f]{64}");
    }

    // Only keep the signed asset's identity. Never follow a URL from disk or a release description.
    static AppUpdate restore(String saved, long installed) {
        String[] parts = saved.split(" ", 3);
        var match = APK.matcher(parts[0]);
        if (parts.length != 3 || !match.matches()) return null;
        try {
            var a = new AppUpdate(match.group(1), Long.parseLong(match.group(2)), Long.parseLong(parts[1]), parts[2]);
            return a.valid() && a.code > installed ? a : null;
        } catch (NumberFormatException e) { return null; }
    }

    // A feed digest alone is not proof of origin. Verify the release with the APK signer
    // Android already trusts, without downloading a manifest or accepting a key from GitHub.
    private void authenticate(String body, PublicKey key) {
        String marker = "<!-- hyvel-android-v1:";
        int start = body.indexOf(marker);
        if (start < 0 || start != body.lastIndexOf(marker)) throw new SecurityException();
        start += marker.length();
        int end = body.indexOf(" -->", start);
        if (end < 0 || end - start > 1024) throw new SecurityException();
        try {
            var verifier = java.security.Signature.getInstance("SHA256withRSA");
            verifier.initVerify(key);
            String message = "Hyvel Android release v1\nsupply.notes.devkeyboard.dev\n" + saved() + "\n";
            verifier.update(message.getBytes(StandardCharsets.UTF_8));
            if (!verifier.verify(Base64.getDecoder().decode(body.substring(start, end))))
                throw new SecurityException();
        } catch (GeneralSecurityException | IllegalArgumentException e) { throw new SecurityException(e); }
    }

    private static PublicKey installedKey(Context app) {
        try {
            var info = app.getPackageManager().getPackageInfo(app.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            var certificate = new ByteArrayInputStream(signer(info).toByteArray());
            return CertificateFactory.getInstance("X.509").generateCertificate(certificate).getPublicKey();
        } catch (GeneralSecurityException | PackageManager.NameNotFoundException e) { throw new SecurityException(e); }
    }

    record Check(AppUpdate offer, String notes) {}

    static Check newer(JSONArray releases, long installed, PublicKey key) throws JSONException, IOException {
        var history = new TreeMap<Long, String>();
        String body = "";
        AppUpdate best = null;
        boolean incomplete = false;
        for (int i = 0; i < releases.length(); i++) {
            JSONObject release = releases.getJSONObject(i);
            if (release.getBoolean("draft")) continue;
            String tag = release.getString("tag_name");
            JSONArray assets = release.getJSONArray("assets");
            String description = release.optString("body", "");
            long publicCode = installed;
            for (int j = 0; j < assets.length(); j++) {
                JSONObject asset = assets.getJSONObject(j);
                var match = APK.matcher(asset.getString("name"));
                if (!match.matches()) continue;
                long code = Long.parseLong(match.group(2));
                AppUpdate next = new AppUpdate(match.group(1), code, asset.optLong("size"), asset.optString("digest"));
                boolean complete = next.valid() && tag.equals("v" + next.version)
                        && next.url().equals(asset.optString("browser_download_url"))
                        && "uploaded".equals(asset.optString("state"));
                if (complete) publicCode = Math.max(publicCode, code);
                if (best != null && code < best.code) continue;
                if (best == null || code > best.code) incomplete = false;
                else if (!best.equals(next)) incomplete = true;
                best = next;
                body = description;
                if (!complete) incomplete = true;
            }
            if (publicCode > installed) {
                String text = ReleaseNotes.clean(description);
                if (!text.isEmpty()) history.put(publicCode, "## Hyvel " + tag.substring(1) + "\n\n" + text);
            }
        }
        if (best == null || incomplete) throw new IOException("No complete public APK");
        if (best.code <= installed) return new Check(null, "");
        best.authenticate(body, key);
        return new Check(best, ReleaseNotes.history(history.descendingMap().values()));
    }

    /** One request, including GitHub's single redirect to its asset storage. */
    static final class Call {
        private volatile boolean cancelled;
        private volatile HttpURLConnection connection;

        private boolean publishing;

        // Only the decision is locked. Network and disk operations never block a UI cancellation.
        synchronized boolean cancel() {
            if (publishing) return false;
            cancelled = true;
            HttpURLConnection current = connection;
            if (current != null) new Thread(current::disconnect, "hyvel-stop-update").start();
            return true;
        }

        synchronized void beginPublish() throws InterruptedIOException {
            check();
            publishing = true;
        }

        void check() throws InterruptedIOException {
            if (cancelled) throw new InterruptedIOException();
        }

        private HttpURLConnection open(Network network, URL url) throws IOException {
            HttpURLConnection c = (HttpURLConnection) (network == null ? url.openConnection() : network.openConnection(url));
            connection = c;
            check();
            c.setInstanceFollowRedirects(false);
            c.setConnectTimeout(15000);
            c.setReadTimeout(30000);
            c.setRequestProperty("User-Agent", "Hyvel");
            c.setUseCaches(false);
            return c;
        }

        Check releases(Context app, Network network, long installed) throws IOException, JSONException {
            try {
                var c = open(network, new URL(FEED));
                if (c.getResponseCode() != 200) throw new IOException();
                try (var in = c.getInputStream()) {
                    var releases = new JSONArray(new String(AppData.readBounded(in, 2 << 20), StandardCharsets.UTF_8));
                    return newer(releases, installed, installedKey(app));
                }
            } finally { close(); }
        }

        private InputStream asset(String url) throws IOException {
            var c = open(null, new URL(url));
            int status = c.getResponseCode();
            if (status == 302 || status == 307) {
                String location = c.getHeaderField("Location");
                close();
                if (location == null || !location.startsWith("https://release-assets.githubusercontent.com/"))
                    throw new IOException("Unexpected asset host");
                c = open(null, new URL(location));
            }
            if (c.getResponseCode() != 200) throw new IOException();
            return c.getInputStream();
        }

        private void close() {
            if (connection != null) connection.disconnect();
            connection = null;
        }
    }

    File file(Context app) { return new File(new File(app.getCacheDir(), "updates"), cacheName()); }

    void download(Context app, Call call, IntConsumer progress) throws IOException {
        File apk = file(app), dir = apk.getParentFile();
        if (!dir.mkdirs() && !dir.isDirectory()) throw new IOException();
        // The staging file is outside the directory exposed by FileProvider.
        File part = new File(app.getCacheDir(), "hyvel-update.part");
        try {
            try (InputStream in = call.asset(url()); var out = new FileOutputStream(part)) {
                transfer(in, out, call, progress);
            }
            checkPackage(app, part);
            call.beginPublish();
            Files.move(part.toPath(), apk.toPath(), StandardCopyOption.ATOMIC_MOVE);
        } finally {
            call.close();
            part.delete();
        }
    }

    /** A cache entry can survive process death. Verify again immediately before granting Android access. */
    void verify(Context app, Call call) throws IOException {
        File apk = file(app);
        try (InputStream in = new FileInputStream(apk)) {
            transfer(in, null, call, ignored -> {});
        }
        checkPackage(app, apk);
    }

    private void checkPackage(Context app, File apk) {
        PackageManager pm = app.getPackageManager();
        PackageInfo archive = pm.getPackageArchiveInfo(apk.getPath(), PackageManager.GET_SIGNING_CERTIFICATES);
        try {
            PackageInfo installed = pm.getPackageInfo(app.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (archive == null || !installed.packageName.equals(archive.packageName)
                    || !version.equals(archive.versionName) || archive.getLongVersionCode() != code
                    || installed.getLongVersionCode() >= code || !signer(installed).equals(signer(archive)))
                throw new SecurityException();
        } catch (PackageManager.NameNotFoundException e) { throw new SecurityException(e); }
    }

    private static Signature signer(PackageInfo info) {
        if (info.signingInfo == null || info.signingInfo.hasMultipleSigners()) throw new SecurityException();
        Signature[] signatures = info.signingInfo.getApkContentsSigners();
        if (signatures == null || signatures.length != 1) throw new SecurityException();
        return signatures[0];
    }

    static final class BadDownload extends IOException {}

    void transfer(InputStream in, OutputStream out, Call call, IntConsumer progress) throws IOException {
        MessageDigest hash = EngineData.sha256();
        byte[] buffer = new byte[65536];
        long total = 0;
        int previous = 0;
        for (int n; (n = in.read(buffer)) != -1;) {
            call.check();
            total += n;
            if (total > size) throw new BadDownload();
            hash.update(buffer, 0, n);
            if (out != null) out.write(buffer, 0, n);
            int percent = (int) (total * 100 / size);
            if (percent != previous) progress.accept(previous = percent);
        }
        if (total != size || !digest.equals("sha256:" + EngineData.hex(hash.digest()))) throw new BadDownload();
    }
}
