package supply.notes.hyvel;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.net.Uri;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.math.BigInteger;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.Signature;
import java.security.cert.CertificateFactory;
import java.util.Arrays;
import java.util.Base64;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.LongConsumer;

/** Files, the network and the Keystore for the settings app: one errand at a time, and each says what came of it. */
final class Errands {
    static final String INSTALL = "supply.notes.hyvel.INSTALL";
    static final ExecutorService IO = Executors.newSingleThreadExecutor();
    /** A model takes minutes, and an update can, so each has a thread of its own. All that touches the updates' files runs on theirs. */
    static final ExecutorService MODELS = Executors.newSingleThreadExecutor(), UPDATES = Executors.newSingleThreadExecutor();
    /** What stops the update under way, and the model. */
    private static volatile Update stop = new Update();
    private static volatile AtomicBoolean quit = new AtomicBoolean();

    /** A number of `settings/orders.blood`, an amount and some text: what Blood asks, or what it is told. */
    interface Told { void by(int what, long n, String text); }

    private final Context c;
    private final Told told;
    private final Vault vault;

    Errands(Context c, Told told) {
        this.c = c.getApplicationContext();
        this.told = told;
        vault = new Vault(this.c);
    }

    static byte[] bytes(String s) { return s.getBytes(StandardCharsets.UTF_8); }

    /** Everything the settings app asks for now. Doing one may lead to more. */
    static void asks(long app, Told does) {
        for (int n; (n = Core.orders(app, 0, NONE)) > 0; ) {
            // Doing one may lead here again, so what is asked for now has room of its own.
            ByteBuffer asks = Surface.room(n);
            Core.orders(app, 0, asks);
            while (asks.hasRemaining()) does.by(asks.getInt(), asks.getInt(), Surface.text(asks));
        }
    }
    private static final ByteBuffer NONE = Surface.room(0);

    /** The numbers are `settings/orders.blood`'s. False for one that needs a screen. */
    boolean run(int what, long n, String[] t) {
        switch (what) {
            // On the keyboard's thread for files: it writes the words too.
            case 3 -> KeyboardService.DISK.execute(() -> {
                told.by(9, replace(words(n == 1), t[0]) == null ? 1 : 0, "");
                if (n == 0) Lexicon.EDITION.incrementAndGet();
                c.getMainExecutor().execute(KeyboardService::reload);
            });
            case 30 -> KeyboardService.DISK.execute(() -> Lexicon.forgetTouch(c));
            case 23 -> KeyboardService.DISK.execute(() -> told.by(20, n, read(words(n == 1))));
            case 25 -> give(Uri.parse(t[0]), t[1]);
            case 12 -> IO.execute(() -> told.by(19, 0, t[0] + '\0' + asset(c, t[0])));
            case 13 -> IO.execute(() -> {
                try { vault.write(t[0], t[1], t[2]); told.by(16, 1, t[0]); heard(); } catch (IOException e) { told.by(16, 0, t[0]); }
            });
            case 14 -> IO.execute(() -> {
                try {
                    byte[] plain = vault.key(t[0], t[1]);
                    told.by(17, plain == null ? 0 : 1, t[0] + '\0' + (n == 1 && plain != null ? new String(plain, StandardCharsets.UTF_8) : ""));
                } catch (IOException e) { told.by(17, 2, t[0]); }
            });
            case 15 -> IO.execute(() -> { try { vault.drop(t[0]); Moving.forget(c, t[0]); told.by(18, 1, t[0]); heard(); } catch (IOException e) { told.by(18, 0, t[0]); } });
            case 16 -> IO.execute(() -> told.by(10, 0, Watch.releases(c, t[0])));
            case 17 -> IO.execute(() -> told.by(11, proven(t[1], t[0]) ? 1 : 0, ""));
            case 18 -> {
                stop.cancel();
                Update mine = stop = new Update();
                UPDATES.execute(() -> mine.fetch(c, updates(), t[0], t[1].split(" "), (event, amount, text) ->
                        c.getMainExecutor().execute(() -> { if (!mine.get()) told.by(event, amount, text); })));
            }
            case 19 -> {
                stop.cancel();
                UPDATES.execute(() -> c.getMainExecutor().execute(SettingsActivity::stopped));
            }
            case 20 -> { File part = new File(models(), "import.part"); if (t[0].isEmpty()) part.delete(); else part.renameTo(new File(models(), t[0])); }
            case 21 -> { if (!new File(models(), t[0]).delete()) told.by(0, 0, "Could not remove model"); }
            case 22 -> UPDATES.execute(() -> install(t[0].split(" ")));
            case 31 -> { AtomicBoolean mine = another(); MODELS.execute(() -> {
                int how = get(t[0], t[1], Long.parseLong(t[2]), t[3], t[4], mine);
                if (!mine.get()) told.by(28, how, t[1]);
            }); }
            case 32 -> { another(); parts(""); MODELS.execute(() -> parts("")); }
            case 54 -> KeyboardService.DISK.execute(() -> spend(c, String.join("\0", t)));
            case 45, 47, 48, 49, 55 -> Dictation.disk.execute(() -> history(what, n, t));
            case 46, 51 -> IO.execute(() -> history(what, n, t));
            case 52 -> LISTS.execute(() -> list(t[0], t[1], t[2], t[3], "", t[4]));
            case 43 -> LISTS.execute(() -> list(t[0], t[1], t[2], t[3], t[4], null));
            case 44 -> KeyboardService.DISK.execute(() -> {
                if (n == 1) spent(c).delete();
                told.by(43, 0, month() + '\0' + read(spent(c)));
            });
            default -> { return false; }
        }
        return true;
    }

    /** The keyboard reads again what it was told of the vault: whether there is a GIPHY key, and the words to listen for. */
    private void heard() { c.getMainExecutor().execute(KeyboardService::reload); }

    private static final ExecutorService LISTS = Executors.newCachedThreadPool();
    private static final int LONGEST_LIST = 2 << 20;

    private void history(int what, long n, String[] t) {
        History h = new History(c);
        try {
            Agent.check(c, false);
            switch (what) {
                case 55 -> told.by(55, h.count(t[0].equals("month")), t[0]);
                case 45 -> told.by(45, h.count(false), Integer.toString(Core.suggestions(bytes(vault.suggestions()))));
                case 46 -> told.by(46, n, h.page(t[1], Integer.parseInt(t[0])));
                case 47 -> {
                    h.delete(Long.parseLong(t[0]));
                    KeyboardService.refresh(c);
                    told.by(47, 0, "");
                }
                case 48 -> told.by(48, 0, vault.suggestions());
                case 49 -> {
                    synchronized (Dictations.class) {
                        if (t[0].equals(vault.suggestions())) vault.drop("suggestions");
                    }
                    told.by(53, 0, "");
                }
                case 51 -> told.by(51, 0, h.sample());
            }
        } catch (IOException | JSONException | RuntimeException e) {
            if (what == 46 || what == 51 || what == 45) told.by(what, n, "");
            else told.by(0, 0, "Couldn’t open your dictations");
        }
    }

    void archive(Uri uri) {
        IO.execute(() -> {
            try (var out = c.getContentResolver().openOutputStream(uri, "wt")) {
                new History(c).archive(out);
            } catch (IOException | RuntimeException e) { told.by(0, 0, "Couldn’t export your dictations"); return; }
            told.by(0, 0, "Dictations exported");
        });
    }

    void proposed(Uri uri, CharSequence text) {
        IO.execute(() -> {
            if (uri == null) { told.by(48, 0, text == null || text.length() > 65536 ? "" : text.toString()); return; }
            if (!"content".equals(uri.getScheme())) { told.by(48, 0, ""); return; }
            try (InputStream in = c.getContentResolver().openInputStream(uri)) { told.by(48, 0, text(in, 65536)); }
            catch (IOException | RuntimeException e) { told.by(48, 0, ""); }
        });
    }

    private void list(String url, String name, String with, String shows, String ticket, String sample) {
        int status = 0;
        String body = "";
        HttpURLConnection line = null;
        try {
            JSONObject v = History.agreed(c, with, 1);
            byte[] key = vault.key(name, with);
            if (key == null) throw new IOException();
            line = line(url, 10_000, sample == null ? 15_000 : 90_000);
            String[] as = shows.split(": ", 2);
            line.setRequestProperty(as[0], as[1] + new String(key, StandardCharsets.US_ASCII));
            if (sample != null) {
                Agent.check(c, false);
                if (!v.optString("cleanup_model", "gpt-6-luna").equals(new JSONObject(sample).getString("model"))) throw new IOException();
                line.setDoOutput(true);
                line.setRequestProperty("Content-Type", "application/json");
                try (var out = line.getOutputStream()) { out.write(bytes(sample)); }
            }
            status = line.getResponseCode();
            if (status == 200) try (InputStream in = line.getInputStream()) { body = text(in, LONGEST_LIST); }
        } catch (IOException | JSONException | RuntimeException e) { status = 0; }
        finally { if (line != null) line.disconnect(); }
        if (sample != null) told.by(52, status, body);
        else told.by(42, status, with + '\0' + ticket + '\0' + body);
    }

    private static File spent(Context c) { return new File(c.getNoBackupFilesDir(), "spent.tsv"); }
    private static String month() { return java.time.YearMonth.now().toString(); }

    static void spend(Context c, String what) {
        replace(spent(c), Core.text(out -> Core.spend(bytes(month() + '\0' + what + '\0' + read(spent(c))), out)));
    }

    /** The model on its way is given up for another, which this can stop. */
    private static AtomicBoolean another() {
        synchronized (quit) { quit.set(true); quit.notifyAll(); }
        return quit = new AtomicBoolean();
    }

    /** Throws away what is half here, but for this one. */
    private void parts(String but) {
        for (File f : files(models())) if (f.getName().endsWith(".part") && !f.getName().equals(but + ".part")) f.delete();
    }

    File models() { return c.getNoBackupFilesDir(); }
    File updates() { return new File(c.getCacheDir(), "updates"); }

    // ---- files ----

    /** Hold this to write settings.json, or to take the discard out of it once dictation has done it. */
    static final Object SETTINGS = new Object();

    /** Null, or why nothing changed. A discard that dictation hasn't done yet outlives every change made meanwhile, and "all" outranks "draft". */
    String save(String next) {
        synchronized (SETTINGS) {
            File file = new File(c.getFilesDir(), "settings.json");
            String was = read(file), mark = "_discard_dictation";
            JSONObject all, old, voice;
            try { old = new JSONObject(was); } catch (JSONException bad) { old = new JSONObject(); }
            try {
                all = new JSONObject(next);
                String pending = old.optString(mark);
                old = old.optJSONObject("voice");
                voice = all.optJSONObject("voice");
                if (all.has(mark) || !pending.isEmpty()) {
                    boolean same = all.optString(mark).equals("all")
                            ? (old != null && old.optBoolean("enabled")) == (voice != null && voice.optBoolean("enabled"))
                            : old == null || voice == null || old.optString("engine", "cloud").equals(voice.optString("engine", "cloud"));
                    if (same) all.remove(mark);
                    if (pending.equals("all") || !pending.isEmpty() && !all.has(mark)) all.put(mark, pending);
                    next = all.toString();
                }
            } catch (JSONException e) { throw new IllegalStateException(e); }
            String failed = replace(file, next);
            if (failed != null) return failed;
            for (String name : new String[] {"config.toml", "config.last-good.toml"}) new File(c.getFilesDir(), name).delete();
            if (all.has(mark)) discarded(c);
            if (old != null && voice != null && !old.optString("keep").equals(voice.optString("keep"))) {
                KeyboardService.refresh(c);
                told.by(53, 0, "");
            }
            return null;
        }
    }

    static void notice(Context c, String text) {
        c.getMainExecutor().execute(() -> android.widget.Toast.makeText(c, text, android.widget.Toast.LENGTH_LONG).show());
    }

    static void discarded(Context c) {
        Dictation.disk.execute(() -> {
            File file = new File(c.getFilesDir(), "settings.json");
            String mark = "_discard_dictation";
            try {
                String what = new JSONObject(read(file)).optString(mark);
                if (what.isEmpty()) return;
                Vault vault = new Vault(c);
                if (what.equals("all")) new History(c).delete(0);
                vault.drop("draft");
                vault.drop("sound");
                Moving.forget(c, what);
                synchronized (SETTINGS) {
                    JSONObject all = new JSONObject(read(file));
                    if (!what.equals(all.optString(mark))) return;
                    all.remove(mark);
                    if (replace(file, all.toString()) != null) throw new IOException();
                }
            } catch (IOException | JSONException e) { notice(c, "Couldn’t remove dictations"); }
        });
    }

    static String stored(Context c) {
        File file = new File(c.getFilesDir(), "settings.json");
        if (file.exists()) return read(file);
        synchronized (SETTINGS) {
            if (file.exists()) return read(file);
            File old = new File(c.getFilesDir(), "config.toml");
            String toml = read(old);
            if (toml.isEmpty()) return "";
            String json = Core.text(out -> Core.carried(bytes(toml), out));
            if (replace(file, json) == null) old.delete();
            return json;
        }
    }

    static String settings(Context c) { return stored(c) + "\0\0" + Locale.getDefault().toLanguageTag(); }

    private File words(boolean copy) { return copy ? new File(c.getNoBackupFilesDir(), "personal-vocab-before-import.json") : Lexicon.file(c); }

    /** Fills a file a person chose. */
    private void give(Uri to, String text) {
        IO.execute(() -> {
            // "w" alone may leave the end of a longer file.
            try (OutputStream out = c.getContentResolver().openOutputStream(to, "wt")) {
                out.write(bytes(text));
                told.by(0, 0, "Exported");
            } catch (IOException | RuntimeException e) { told.by(0, 0, "Not exported: the file couldn’t be written, and may be incomplete"); }
        });
    }

    /** What is in a folder; nothing if there is none. */
    static File[] files(File dir) {
        File[] all = dir.listFiles();
        return all == null ? new File[0] : all;
    }

    static void clear(File tree) {
        for (File f : files(tree)) clear(f);
        tree.delete();
    }

    static String read(File f) { try { return new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8); } catch (IOException e) { return ""; } }

    /** Null, or why it is still the old file. */
    static String replace(File file, String text) {
        try { replace(new File(file.getPath() + ".tmp"), file, ByteBuffer.wrap(bytes(text))); return null; }
        catch (IOException e) { return "could not write the settings (" + e.getMessage() + "); nothing changed"; }
    }

    /** Also a power cut leaves the whole new file or the whole old one. It is written as `part` first. */
    static void replace(File part, File file, ByteBuffer... all) throws IOException {
        try (FileOutputStream out = new FileOutputStream(part)) {
            for (ByteBuffer some : all) while (some.hasRemaining()) out.getChannel().write(some);
            out.getFD().sync();
            Files.move(part.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE);
        } catch (IOException e) { part.delete(); throw e; }
        settle(file.getParentFile());
    }

    /** The names in a folder are kept for good. */
    static void settle(File dir) throws IOException { try (FileChannel names = FileChannel.open(dir.toPath(), StandardOpenOption.READ)) { names.force(true); } }

    static String asset(Context c, String name) {
        try (InputStream in = c.getAssets().open(name)) { return text(in, 4 << 20); } catch (IOException e) { return ""; }
    }

    static String text(InputStream in, int most) throws IOException {
        return StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(all(in, most))).toString();
    }

    /** Fails if there is more than `most`. */
    static byte[] all(InputStream in, int most) throws IOException {
        ByteArrayOutputStream all = new ByteArrayOutputStream();
        byte[] some = new byte[1 << 14];
        for (int n; (n = in.read(some)) != -1; ) {
            if (all.size() + n > most) throw new IOException("too long");
            all.write(some, 0, n);
        }
        return all.toByteArray();
    }

    /** Words to compare with theirs, in a file that a person picked. */
    void pickedWords(Uri file) {
        IO.execute(() -> {
            try (InputStream in = c.getContentResolver().openInputStream(file)) { told.by(15, 0, text(in, 4 << 20)); }
            catch (IOException | SecurityException e) {
                told.by(0, 0, "Import could not be read: unreadable file, invalid UTF-8, or schema file limit exceeded. Vocabulary unchanged.");
            }
        });
    }

    /** A model that a person picked. It gets its name once Blood has looked at it. */
    void pickedModel(Uri file) {
        AtomicBoolean mine = another();
        long[] last = {0};
        told.by(25, 0, "");
        MODELS.execute(() -> {
            parts("");
            File part = new File(models(), "import.part");
            try (InputStream in = c.getContentResolver().openInputStream(file)) {
                copy(in, part, 512L << 20, n -> {
                    if (n - last[0] >= 1 << 20 && !mine.get()) told.by(25, last[0] = n, "");
                    return !mine.get();
                });
                ByteBuffer model = map(part);
                byte[] digest = bytes(sum(model));
                String name = Core.text(out -> Core.imported(model, digest, out));
                // One that isn't Hyvel's own must also open, apart from everything else.
                if (name.startsWith("local-") && !Speech.works(c, part, "own whisper")) name = "";
                if (mine.get()) part.delete(); else told.by(14, 0, name);
            } catch (IOException | SecurityException e) {
                part.delete();
                if (!mine.get()) told.by(26, 0, "Couldn’t copy the file. Check free space and the 512 MiB limit.");
            }
        });
    }

    private interface Progress { boolean at(long bytes); }

    /** Copies at most `most` bytes, unless `progress` says stop. */
    private static void copy(InputStream in, File to, long most, Progress progress) throws IOException {
        try (FileOutputStream out = new FileOutputStream(to)) {
            byte[] some = new byte[1 << 16];
            long total = 0;
            for (int n; (n = in.read(some)) != -1; ) {
                total += n;
                if (total > most || !progress.at(total)) throw new IOException("stopped");
                out.write(some, 0, n);
            }
            out.getFD().sync();
        }
    }

    // ---- the network ----

    /** A request to be: it goes nowhere else, and waits so many ms for an answer and for each part of it. */
    static HttpURLConnection line(String url, int connect, int read) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setInstanceFollowRedirects(false);
        c.setUseCaches(false);
        c.setConnectTimeout(connect);
        c.setReadTimeout(read);
        c.setRequestProperty("User-Agent", "Hyvel");
        return c;
    }

    /** What there is after the first `from` bytes. Unless it `strays`, no other host is asked for it. */
    private static HttpURLConnection connect(URL at, long from, boolean strays, AtomicBoolean stopped) throws IOException {
        for (int hops = 0; hops < 5; hops++) {
            HttpURLConnection c = line(at.toString(), 15_000, 30_000);
            c.setInstanceFollowRedirects(strays);
            if (from > 0) c.setRequestProperty("Range", "bytes=" + from + "-");
            if (stopped instanceof Update update) update.line = c;
            if (stopped.get()) throw new IOException("cancelled");
            int code = c.getResponseCode();
            if (code == 404 || code == 410 || code == 416) return c;
            if ((code == 200 || from > 0 && code == 206) && c.getURL().getProtocol().equals("https")) return c;
            if (strays || code / 100 != 3) break;
            URL next = new URL(at, String.valueOf(c.getHeaderField("Location")));
            if (!next.getProtocol().equals("https") || !next.getHost().equals(at.getHost())) break;
            at = next;
        }
        throw new IOException("status");
    }

    /** How getting a file ended: `settings.Got`. */
    static final int WORKS = 0, LOST = 1, FULL = 2, UNFIT = 3, BROKEN = 4, MISSING = 5;
    /** How long it waits for a connection that broke before it tries again, in the tests less. */
    static long patience = 1000;

    /** Gets a model, and lets it listen once. */
    private int get(String url, String name, long size, String digest, String runs, AtomicBoolean stopped) {
        parts(name);
        File part = new File(models(), name + ".part");
        int how = get(url, part, size, digest, true, stopped, n -> told.by(27, n, name));
        if (how != WORKS) return how;
        if (!Speech.works(c, part, runs)) { part.delete(); return UNFIT; }
        return part.renameTo(new File(models(), name)) ? WORKS : FULL;
    }

    /** Gets a file from where an earlier try stopped, and looks whether it is the one. What is here of it stays when the connection is lost. */
    static int get(String url, File part, long size, String digest, boolean strays, AtomicBoolean stopped, LongConsumer far) {
        return get(url, part, size, digest, strays, stopped, far, false);
    }

    static int get(String url, File part, long size, String digest, boolean strays, AtomicBoolean stopped, LongConsumer far, boolean optional) {
        boolean restarted = false;
        // Each piece gives it more time: only five tries in a row without one are the end.
        for (int tries = 0; part.length() < size; tries++) {
            long had = part.length(), said = had;
            if (tries == 5) return LOST;
            try {
                if (tries > 0) synchronized (stopped) { if (!stopped.get()) stopped.wait(patience << tries); }
                if (stopped.get()) return LOST;
                HttpURLConnection line = connect(new URL(url), had, strays, stopped);
                int code = line.getResponseCode();
                if (code == 416 && had > 0 && !restarted) {
                    line.disconnect();
                    if (!part.delete()) return FULL;
                    restarted = true;
                    far.accept(0);
                    tries = -1;
                    continue;
                }
                if (code >= 400) {
                    line.disconnect();
                    if (optional && (code == 404 || code == 410)) return MISSING;
                    continue;
                }
                boolean append = code == 206;
                try (InputStream in = line.getInputStream(); FileOutputStream out = new FileOutputStream(part, append)) {
                    byte[] some = new byte[1 << 16];
                    long now = append ? had : 0;
                    if (!append && had > 0) far.accept(said = 0);
                    for (int n; now < size && (n = in.read(some, 0, (int) Math.min(some.length, size - now))) != -1; ) {
                        if (stopped.get()) return LOST;
                        out.write(some, 0, n);
                        now += n;
                        if (now - said >= Math.min(1 << 20, size / 20)) far.accept(said = now);
                    }
                    out.getFD().sync();
                }
            } catch (IOException e) {
                if (part.getParentFile().getUsableSpace() < 1 << 20) return FULL;
            } catch (InterruptedException e) { return LOST; }
            if (part.length() > had) tries = 0;
        }
        far.accept(size);
        try { if (part.length() != size || !sum(map(part)).equals(digest)) { part.delete(); return BROKEN; } } catch (IOException e) { return LOST; }
        return stopped.get() ? LOST : WORKS;
    }

    static java.nio.MappedByteBuffer map(File f) throws IOException { try (var in = new java.io.FileInputStream(f)) { return in.getChannel().map(FileChannel.MapMode.READ_ONLY, 0, f.length()); } }

    /** The SHA-256 of all of it. */
    static String sum(ByteBuffer all) throws IOException {
        try {
            MessageDigest sum = MessageDigest.getInstance("SHA-256");
            sum.update(all.duplicate());
            return String.format(Locale.ROOT, "%064x", new BigInteger(1, sum.digest()));
        } catch (GeneralSecurityException e) { throw new IOException(e); }
    }

    // ---- updates ----

    private byte[] signer(String apk) throws PackageManager.NameNotFoundException {
        PackageManager pm = c.getPackageManager();
        var info = apk == null ? pm.getPackageInfo(c.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES) : pm.getPackageArchiveInfo(apk, PackageManager.GET_SIGNING_CERTIFICATES);
        if (info == null || info.signingInfo == null || !info.packageName.equals(c.getPackageName()) || info.signingInfo.getApkContentsSigners().length != 1) throw new SecurityException("signer");
        return info.signingInfo.getApkContentsSigners()[0].toByteArray();
    }

    /** Whether the key that signed the installed app signed this text too. */
    private boolean proven(String text, String signature) {
        try {
            Signature check = Signature.getInstance("SHA256withRSA");
            check.initVerify(CertificateFactory.getInstance("X.509").generateCertificate(new ByteArrayInputStream(signer(null))).getPublicKey());
            check.update(bytes(text));
            return check.verify(Base64.getDecoder().decode(signature));
        } catch (GeneralSecurityException | IllegalArgumentException | PackageManager.NameNotFoundException | SecurityException e) { return false; }
    }

    /** `offer` is `settings.Offer.saved`. The file is checked again, and must come from the installed app's signer. */
    private void install(String[] offer) {
        File apk = new File(updates(), offer[0]), checked = new File(c.getCacheDir(), "checked.apk");
        PackageInstaller installer = c.getPackageManager().getPackageInstaller();
        boolean ok = false;
        try (InputStream in = Files.newInputStream(apk.toPath())) {
            copy(in, checked, Long.parseLong(offer[1]), n -> true);
            if (!("sha256:" + sum(map(checked))).equals(offer[2])
                    || !Arrays.equals(signer(checked.getPath()), signer(null))) throw new SecurityException("not ours");
            int id = installer.createSession(new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL));
            try (PackageInstaller.Session session = installer.openSession(id)) {
                try (var out = session.openWrite("hyvel", 0, checked.length())) { Files.copy(checked.toPath(), out); session.fsync(out); }
                session.commit(PendingIntent.getBroadcast(c, id, new Intent(INSTALL).setPackage(c.getPackageName()), PendingIntent.FLAG_MUTABLE | PendingIntent.FLAG_UPDATE_CURRENT).getIntentSender());
            }
            ok = true;
        } catch (IOException | SecurityException | PackageManager.NameNotFoundException e) { apk.delete(); } finally { checked.delete(); }
        told.by(13, ok ? 1 : 0, "");
    }
}
