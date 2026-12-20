package supply.notes.devkeyboard;

import java.io.BufferedInputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

import org.json.JSONObject;

record SpeechModel(String id, String label, int size, String digest, String path, WhisperFile custom) {
    record WhisperFile(boolean englishOnly, boolean small) {}

    SpeechModel(String id, String label, int size, String digest, String path) {
        this(id, label, size, digest, path, null);
    }

    static final SpeechModel TINY = new SpeechModel("tiny", "Whisper Tiny", 32152673,
            "818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7",
            "ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-tiny-q5_1.bin");
    static final SpeechModel WHISTLE = new SpeechModel("whistle", "Whistle", 16919407,
            "b6e02f048568ac5d01a2042556c658061e699acbc0aa2a1439f52f3d461dffeb",
            "Cactus-Compute/whistle/resolve/88cb00eeb8928ddbcd410b491584f938ba030b07/whistle.cact");
    static final SpeechModel SMALL = new SpeechModel("whisper", "Whisper Small", 190085487,
            "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
            "ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin");
    static final SpeechModel ENGLISH = new SpeechModel("parakeet", "Parakeet", 135373280,
            "7dd44c74a331d788a4e5f8b16913b3feb29ced22cf5613aad0e0f6cd30516296",
            "handy-computer/parakeet-tdt_ctc-110m-gguf/resolve/1c3f0d5378fdd358905cc410a93ed9e64f52d170/parakeet-tdt_ctc-110m-Q8_0.gguf");

    static final List<SpeechModel> LOCAL = List.of(TINY, WHISTLE, SMALL, ENGLISH);

    static SpeechModel find(String id) {
        for (SpeechModel m : LOCAL) if (m.id.equals(id)) return m;
        if (id != null && id.startsWith("local-")) return local(NativeCore.ask("local_whisper", "id", id));
        return null;
    }

    private static SpeechModel local(JSONObject response) {
        JSONObject data = response.optJSONObject("model");
        if (data == null) return null;
        String digest = data.optString("digest");
        String variant = data.optString("variant");
        String label = "Whisper " + variant;
        return new SpeechModel(data.optString("id"), label, data.optInt("size"), digest, null,
                new WhisperFile(data.optBoolean("english_only"), variant.equals("Small")));
    }

    static List<SpeechModel> imported(File dir) {
        List<SpeechModel> models = new ArrayList<>();
        String[] files = dir.list((d, name) -> name.startsWith("local-"));
        if (files != null) for (String file : files) {
            SpeechModel model = find(file);
            if (model != null && model.ready(dir)) models.add(model);
        }
        models.sort(Comparator.comparing(SpeechModel::label).thenComparing(SpeechModel::id));
        return models;
    }

    private static final class UnsupportedModel extends IOException {
        UnsupportedModel(SpeechModel model) { super(model.label + " needs an ARM64 phone."); }
    }

    static SpeechModel inspect(android.content.Context app, Download job, File file, String digest) throws IOException {
        for (SpeechModel m : LOCAL) if (m.digest.equals(digest)) {
            if (!m.available()) throw new UnsupportedModel(m);
            return m;
        }
        SpeechModel model = local(NativeCore.ask("inspect_whisper", "file", file.getPath(), "digest", digest));
        if (model == null || !IsolatedSpeech.check(app, job, file)) throw new IOException();
        return model;
    }

    boolean englishOnly() { return this == ENGLISH || custom != null && custom.englishOnly(); }
    boolean available() { return this != WHISTLE || Whistle.supported(); }
    String megabytes() { return String.format(Locale.ROOT, "%.1f MB", size / 1e6); }
    String description() {
        if (this == WHISTLE) return "English, German, French, Spanish, Italian, Dutch and Polish";
        if (englishOnly()) return "English only";
        if (custom != null) return "Multilingual";
        return this == TINY ? "99 languages" : "99 languages · higher accuracy";
    }

    File file(File dir) { return new File(dir, custom == null ? id + "-" + digest.substring(0, 12) : id); }
    boolean ready(File dir) { return file(dir).isFile() && file(dir).length() == size; }
    boolean usable(File dir) { return available() && ready(dir); }

    interface Source { InputStream open(Download job) throws IOException; }
    interface Inspect { SpeechModel identify(Download job, File file, String digest) throws IOException; }

    static Source document(android.content.ContentResolver resolver, android.net.Uri uri) {
        return job -> {
            android.os.CancellationSignal signal = new android.os.CancellationSignal();
            if (!job.onCancel(signal::cancel)) return null;
            var descriptor = resolver.openAssetFileDescriptor(uri, "r", signal);
            if (descriptor == null) return null;
            try { return descriptor.createInputStream(); } // stream owns the descriptor
            catch (IOException | RuntimeException e) { descriptor.close(); throw e; }
        };
    }

    /** One download at a time, independent of activity recreation. Never holds an activity or any audio. */
    static final class Download {
        static volatile Download latest;
        final SpeechModel model;
        private final Inspect inspect;
        volatile SpeechModel installed;
        volatile int copied;
        volatile boolean checking;
        volatile int percent;
        volatile boolean complete;
        private volatile boolean cancelled;
        volatile String error;
        private Runnable abort;
        private File partial;
        private FileOutputStream output;

        Download(SpeechModel model) { this(model, null); }

        private Download(SpeechModel model, Inspect inspect) {
            this.model = model;
            this.inspect = inspect;
        }

        static boolean start(SpeechModel model, File dir, Source source) {
            return model.available() && model.custom == null && begin(new Download(model), dir, source);
        }

        static boolean fromFile(File dir, Source source, Inspect inspect) {
            return source != null && inspect != null && begin(new Download(null, inspect), dir, source);
        }

        private static synchronized boolean begin(Download job, File dir, Source source) {
            if (latest != null && !latest.complete) return false;
            if (latest == null) removeInterrupted(dir);
            latest = job;
            new Thread(() -> job.fetch(dir, source), "hyvel-model").start();
            return true;
        }

        /** Only the first installer in a process can safely reclaim abandoned files. */
        static void removeInterrupted(File dir) {
            for (SpeechModel m : LOCAL) new File(dir, m.id + ".part").delete();
            File[] legacy = dir.listFiles((d, name) -> name.startsWith("speech-") && name.endsWith(".part"));
            if (legacy != null) for (File f : legacy) f.delete();
        }

        synchronized boolean onCancel(Runnable action) {
            if (cancelled) return false;
            abort = action;
            return true;
        }

        // A provider can ignore cancellation or block even in close(). Free
        // our local file before the next job gets the slot. A late return
        // from read() can only reach the old, closed stream.
        private synchronized void discardPartial() {
            if (output != null) {
                try { output.close(); } catch (IOException ignored) {}
                output = null;
            }
            if (partial != null) {
                partial.delete();
                partial = null;
            }
        }

        synchronized void cancel() {
            if (complete) return;
            cancelled = true;
            Runnable stop = abort;
            abort = null;
            discardPartial();
            complete = true;
            if (stop != null) new Thread(() -> {
                try { stop.run(); } catch (RuntimeException ignored) {}
            }, "hyvel-model-cancel").start();
        }

        private void fetch(File dir, Source source) {
            String failure = null;
            try {
                if (cancelled) return;
                if (source != null) {
                    try (InputStream in = source.open(this)) {
                        if (in == null) throw new IOException();
                        if (!onCancel(() -> { try { in.close(); } catch (IOException ignored) {} })) return;
                        importFile(in, dir);
                    }
                    return;
                }
                HttpURLConnection c = (HttpURLConnection) new URL("https://huggingface.co/" + model.path).openConnection();
                try {
                    if (!onCancel(c::disconnect)) return;
                    c.setConnectTimeout(15000);
                    c.setReadTimeout(30000);
                    c.setUseCaches(false);
                    if (c.getResponseCode() != 200 || !"https".equals(c.getURL().getProtocol())) throw new IOException();
                    try (InputStream in = c.getInputStream()) { install(in, dir); }
                } finally { c.disconnect(); }
            } catch (UnsupportedModel e) {
                failure = e.getMessage();
            } catch (IOException | RuntimeException e) {
                if (source == null) failure = "Couldn’t download. Check your connection and free space.";
                else if (model != null) failure = "Couldn’t import. Choose the exact " + model.label + " file and check free space.";
                else failure = checking ? "Can’t read this model. Choose a complete Whisper GGML file."
                        : "Couldn’t copy the file. Check free space and the 512 MiB limit.";
            } finally {
                synchronized (this) {
                    if (!complete) error = failure;
                    abort = null;
                    complete = true;
                }
            }
        }

        /** Older Hyvel APKs contain Tiny. Only copy its verified bytes.
         * Bound the work to find it, and never extract archive paths. */
        void importFile(InputStream source, File dir) throws IOException {
            BufferedInputStream in = new BufferedInputStream(source);
            in.mark(4);
            boolean apk = model == TINY && in.read() == 'P' && in.read() == 'K' && in.read() == 3 && in.read() == 4;
            in.reset();
            if (!apk) { install(in, dir); return; }
            try (ZipInputStream zip = new ZipInputStream(in)) {
                byte[] buf = new byte[65536];
                int budget = 128 * 1024 * 1024;
                for (int i = 0; !cancelled && i < 4096; i++) {
                    ZipEntry entry = zip.getNextEntry();
                    if (entry == null) break;
                    if ("assets/whisper-tiny.bin".equals(entry.getName())) {
                        install(zip, dir);
                        return;
                    }
                    for (int n; !cancelled && (n = zip.read(buf)) != -1;) {
                        budget -= n;
                        if (budget < 0) throw new IOException();
                    }
                }
            }
            if (!cancelled) throw new IOException();
        }

        void install(InputStream in, File dir) throws IOException {
            try {
                int limit = model == null ? 512 * 1024 * 1024 : model.size;
                FileOutputStream out;
                File staging;
                synchronized (this) {
                    if (cancelled) return;
                    partial = staging = File.createTempFile("speech-", ".part", dir);
                    output = out = new FileOutputStream(partial);
                }
                MessageDigest hash = MessageDigest.getInstance("SHA-256");
                byte[] buf = new byte[65536];
                int total = 0;
                try (out) {
                    for (int n; !cancelled && (n = in.read(buf)) != -1;) {
                        total += n;
                        if (total > limit) throw new IOException();
                        hash.update(buf, 0, n);
                        out.write(buf, 0, n);
                        if (model == null) copied = total;
                        else percent = (int) (100L * total / limit);
                    }
                }
                if (cancelled) return;
                String digest = EngineData.hex(hash.digest());
                checking = true;
                SpeechModel target = model == null ? inspect.identify(this, staging, digest) : model;
                if (target == null || total != target.size || !digest.equals(target.digest)) throw new IOException();
                synchronized (this) {
                    if (cancelled) return;
                    Files.move(staging.toPath(), target.file(dir).toPath(), StandardCopyOption.ATOMIC_MOVE);
                    installed = target;
                    partial = null;
                    output = null;
                    complete = true;
                }
            } catch (NoSuchAlgorithmException e) { throw new AssertionError(e); }
            finally { discardPartial(); }
        }
    }
}
