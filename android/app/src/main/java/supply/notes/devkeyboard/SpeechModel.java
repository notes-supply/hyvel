package supply.notes.devkeyboard;

import android.content.Context;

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
import java.util.List;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicLong;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

import ly.anoma.hex.speech.Parakeet;
import ly.anoma.hex.speech.Whisper;

/** Only the runtimes ship in the APK. Each offline model has one pinned, private file. */
record SpeechModel(String id, String label, int size, String digest, String path) {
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
        return null;
    }

    boolean available() { return this != WHISTLE || Whistle.supported(); }
    String megabytes() { return String.format(Locale.ROOT, "%.1f MB", size / 1e6); }
    String description() {
        if (this == WHISTLE) return "English, German, French, Spanish, Italian, Dutch and Polish";
        if (this == ENGLISH) return "English only";
        return this == TINY ? "99 languages" : "99 languages · higher accuracy";
    }

    File file(File dir) { return new File(dir, id + "-" + digest.substring(0, 12)); }
    boolean ready(File dir) { return file(dir).length() == size; }
    boolean usable(File dir) { return available() && ready(dir); }

    interface Source { InputStream open(Download job) throws IOException; }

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
        volatile int percent;
        volatile boolean complete;
        private volatile boolean cancelled;
        volatile String error;
        private Runnable abort;
        private File partial;
        private FileOutputStream output;

        Download(SpeechModel model) { this.model = model; }

        static synchronized boolean start(SpeechModel model, File dir, Source source) {
            if (!model.available() || latest != null && !latest.complete) return false;
            if (latest == null) removeInterrupted(dir);
            Download job = new Download(model);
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
            } catch (IOException | RuntimeException e) {
                failure = source == null
                        ? "Couldn’t download. Check your connection and free space."
                        : "Couldn’t import. Choose the exact " + model.label + " file and check free space.";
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
                FileOutputStream out;
                synchronized (this) {
                    if (cancelled) return;
                    partial = new File(dir, model.id + ".part");
                    output = out = new FileOutputStream(partial);
                }
                MessageDigest hash = MessageDigest.getInstance("SHA-256");
                byte[] buf = new byte[65536];
                int total = 0;
                try (out) {
                    for (int n; !cancelled && (n = in.read(buf)) != -1;) {
                        total += n;
                        if (total > model.size) throw new IOException();
                        hash.update(buf, 0, n);
                        out.write(buf, 0, n);
                        percent = (int) (100L * total / model.size);
                    }
                }
                if (cancelled) return;
                if (total != model.size || !EngineData.hex(hash.digest()).equals(model.digest)) throw new IOException();
                synchronized (this) {
                    if (cancelled) return;
                    Files.move(partial.toPath(), model.file(dir).toPath(), StandardCopyOption.ATOMIC_MOVE);
                    partial = null;
                    output = null;
                    complete = true;
                }
            } catch (NoSuchAlgorithmException e) { throw new AssertionError(e); }
            finally { discardPartial(); }
        }
    }

    private static final AtomicLong JOBS = new AtomicLong();

    /** Hex's JNI engines share process state. Serialize even across an IME restart. */
    static synchronized String transcribe(Context app, VoiceClient.Call call, String engine, String language, short[] audio) {
        if (call.cancelled()) return "";
        File dir = app.getNoBackupFilesDir();
        SpeechModel model = find(engine);
        if (model == null) throw new IllegalArgumentException("Unknown offline model");
        if (!model.ready(dir)) throw new IllegalArgumentException("Set up " + model.label + " in Dictation");
        File weights = model.file(dir);
        if (model == WHISTLE) return Whistle.transcribe(app, call, weights, language, audio);
        String path = weights.getPath();
        long job = JOBS.incrementAndGet();
        int threads = Math.min(4, Runtime.getRuntime().availableProcessors());
        boolean english = model == ENGLISH;
        try {
            long handle = english ? Parakeet.load(path, threads) : Whisper.load(app.getAssets(), path);
            if (handle == 0) throw new IllegalArgumentException("Could not open the speech model");
            try {
                if (!call.onAbort(() -> { if (english) Parakeet.abort(job); else Whisper.abort(job); })) return "";
                byte[] decoded = english ? Parakeet.decode(handle, audio, audio.length, null, job)
                        : Whisper.decode(handle, model == SMALL, audio, audio.length, threads,
                                language.replace('_', ','), false, null, job);
                if (decoded == null) throw new IllegalArgumentException("Offline transcription failed");
                try {
                    int end = decoded.length;
                    // Parakeet appends word timings after the first line.
                    if (english) for (int i = 0; i < end; i++) if (decoded[i] == '\n') end = i;
                    return new String(decoded, 0, end, java.nio.charset.StandardCharsets.UTF_8).trim();
                } finally { java.util.Arrays.fill(decoded, (byte) 0); }
            } finally {
                call.onAbort(null);
                if (english) Parakeet.free(handle); else Whisper.free(handle);
            }
        } catch (LinkageError e) { throw new IllegalArgumentException("Offline transcription unavailable"); }
    }
}
