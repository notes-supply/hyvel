package supply.notes.devkeyboard;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.util.function.Consumer;
import java.util.regex.Pattern;

/** Public releases include prereleases. The signed APK name carries Android's version code (docs/ci.md). */
record AppUpdate(String version, long code, String url, long size, String digest) {
    private static final String RELEASES = "https://api.github.com/repos/notes-supply/hyvel/releases";
    private static final String DOWNLOAD = "https://github.com/notes-supply/hyvel/releases/download/";
    private static final Pattern APK = Pattern.compile("hyvel-([0-9]+\\.[0-9]+\\.[0-9]+(?:-[a-zA-Z0-9.-]+)?)-([0-9]{1,10})\\.apk");

    /** Main-thread state retained across settings recreation. Only the current screen observes it. */
    static final class Session {
        AppUpdate release;
        File apk;
        boolean running;
        private Consumer<String> changed;

        static Session attach(Object retained, Consumer<String> changed) {
            Session session = retained instanceof Session previous ? previous : new Session();
            session.changed = changed;
            return session;
        }

        void detach() { changed = null; }

        boolean begin() {
            if (running || apk != null) return false;
            running = true;
            return true;
        }

        void finish(AppUpdate release, File apk, String message) {
            running = false;
            this.release = release;
            this.apk = apk;
            if (changed != null) changed.accept(message);
        }
    }

    static AppUpdate check(Context app) throws IOException, JSONException, PackageManager.NameNotFoundException {
        long installed = app.getPackageManager().getPackageInfo(app.getPackageName(), 0).getLongVersionCode();
        try (InputStream in = open(RELEASES)) {
            return newer(new JSONArray(new String(AppData.readBounded(in, 2 << 20), StandardCharsets.UTF_8)), installed);
        }
    }

    static AppUpdate newer(JSONArray releases, long installed) throws JSONException, IOException {
        AppUpdate best = null;
        for (int i = 0; i < releases.length(); i++) {
            JSONObject release = releases.getJSONObject(i);
            if (release.getBoolean("draft")) continue;
            String tag = release.getString("tag_name");
            JSONArray assets = release.getJSONArray("assets");
            for (int j = 0; j < assets.length(); j++) {
                JSONObject asset = assets.getJSONObject(j);
                String name = asset.getString("name");
                var match = APK.matcher(name);
                if (!match.matches() || !tag.equals("v" + match.group(1))) continue;
                long code = Long.parseLong(match.group(2));
                String url = DOWNLOAD + tag + "/" + name;
                long size = asset.optLong("size");
                String digest = asset.optString("digest");
                if (!url.equals(asset.optString("browser_download_url")) || !"uploaded".equals(asset.optString("state"))
                        || size <= 0 || !digest.matches("sha256:[0-9a-f]{64}")) continue;
                if (best == null || code > best.code) best = new AppUpdate(match.group(1), code, url, size, digest);
            }
        }
        if (best == null) throw new IOException("No public APK");
        return best.code > installed ? best : null;
    }

    private static InputStream open(String url) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(15000);
        c.setReadTimeout(30000);
        c.setUseCaches(false);
        if (c.getResponseCode() == 200 && "https".equals(c.getURL().getProtocol())) return c.getInputStream();
        c.disconnect();
        throw new IOException();
    }

    File download(Context app) throws IOException {
        File dir = new File(app.getCacheDir(), "updates");
        if (!dir.mkdirs() && !dir.isDirectory()) throw new IOException();
        File apk = File.createTempFile("hyvel-", ".apk", dir);
        try (InputStream in = open(url)) {
            copy(in, apk);
            PackageManager pm = app.getPackageManager();
            PackageInfo info = pm.getPackageArchiveInfo(apk.getPath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (info == null || !app.getPackageName().equals(info.packageName) || info.getLongVersionCode() != code
                    || info.signingInfo == null || info.signingInfo.hasMultipleSigners()
                    || !pm.hasSigningCertificate(info.packageName, info.signingInfo.getApkContentsSigners()[0].toByteArray(),
                            PackageManager.CERT_INPUT_RAW_X509)) throw new SecurityException();
            // Repeated downloads replace only a complete, verified copy of this build.
            return Files.move(apk.toPath(), new File(dir, code + ".apk").toPath(), StandardCopyOption.ATOMIC_MOVE).toFile();
        } catch (IOException | RuntimeException e) {
            apk.delete();
            throw e;
        }
    }

    void copy(InputStream in, File apk) throws IOException {
        MessageDigest hash = EngineData.sha256();
        byte[] buffer = new byte[65536];
        long total = 0;
        try (var out = new FileOutputStream(apk)) {
            for (int n; (n = in.read(buffer)) != -1;) {
                total += n;
                if (total > size) throw new IOException();
                hash.update(buffer, 0, n);
                out.write(buffer, 0, n);
            }
        }
        if (total != size || !digest.equals("sha256:" + EngineData.hex(hash.digest()))) throw new IOException();
    }
}
