package supply.notes.hyvel;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** Does what dictation orders and says what came of it. It decides nothing; `dictate/wire.blood` has the numbers. */
final class Dictation {
    static final int OPEN = 1, SILENCED = 2, FAILED = 3, EMPTY = 4, PROGRESS = 5, WORDS = 6, REPLY = 7, SAVED = 8, INSERTED = 9,
            REFUSED = 10, NOWHERE = 11, SOUND = 12, FILES = 13, HEARD = 14, LINE = 15, SAID = 16;
    /** Added to these numbers where all of the keyboard's orders cross, as `DICTATION` in `wire.blood`. */
    static final int FIRST = 100;

    private final Context keyboard;
    final Keys keys;
    /** Files, in the order they were asked for, also by the keyboard before this one, whose microphone may still be stopping. */
    static final ExecutorService disk = Executors.newSingleThreadExecutor();
    /** One model or request at a time; and the hello to a provider, which nobody waits behind. */
    private final ExecutorService work = one(), hello = one();
    /** What stops each wanted job. One that isn't here was given up. */
    private final Map<Long, Runnable> wanted = new ConcurrentHashMap<>();
    final Vault vault;
    /** The job the microphone is open for. */
    volatile long recording;
    private static volatile Mic mic;
    /** Whoever gets the sound of the next recording while it is made. */
    private Sound followed;
    /** The recording packed for a provider. Only the worker touches it, so what is left to do for the last recording can't reach the next one's. */
    private Opus packed;
    /** The hello of the last recording that began for a provider. */
    private volatile Hello first;
    private static final long QUICK = 300_000_000;

    Dictation(Context keyboard, Keys keys) {
        this.keyboard = keyboard;
        this.keys = keys;
        vault = new Vault(keyboard);
        // Hyvel was ended while it had someone's call. A microphone that is still stopping gives it back itself.
        disk.execute(() -> {
            try { still(); if (vault.file("call").exists()) Mic.give(keyboard.getSystemService(android.media.AudioManager.class), vault); }
            catch (Throwable stuck) { /* As above. */ }
            try {
                File draft = vault.file("draft");
                if (draft.exists() && History.voice(keyboard).optBoolean("enabled")) {
                    loaded = true;
                    String text;
                    try { text = vault.text("draft", "", ""); } catch (IOException e) { text = "?"; }
                    tell(FILES, 0, Math.abs(System.currentTimeMillis() - draft.lastModified()), recent() + '\0' + text);
                } else tell(FILES, 0, 0, "");
            } catch (Throwable e) { tell(FILES, 0, 0, "\0?"); }
        });
    }

    volatile boolean loaded;
    long saved;

    String recent() {
        try { return new History(keyboard).recent(); }
        catch (Throwable e) { return "?"; }
    }

    void tell(int what, long job, long n, String text) { tell(what, job, n, Errands.bytes(text)); }
    void tell(int what, long job, long n, byte[] bytes) { keys.later(() -> keys.tell(FIRST + what, job, n, bytes)); }

    /** `went`: the edits just before this all went into the field; null when there is none. */
    void obey(int what, long job, String text, Boolean went) {
        switch (what) {
            case 1, 2 -> {
                recording = job;
                String[] model = text.split("\0", -1);
                Sound sound = followed == null ? new Sound(false, null) : followed;
                if (followed == null) work.execute(() -> Speech.load(new File(keyboard.getNoBackupFilesDir(), model[0]), model[1]));
                followed = null;
                disk.execute(() -> record(job, what == 2, sound));
            }
            case 3 -> close();
            case 4 -> {
                if (recording == job) close();
                giveUp(job);
            }
            case 5 -> start(job, () -> decode(job, text.split("\0", -1)));
            case 6 -> start(job, () -> post(job, text.split("\0", -1)));
            case 7 -> disk.execute(() -> {
                try { vault.write("draft", "", text); } catch (IOException e) { keys.sayLater("Dictation recovery could not be saved"); }
            });
            case 8 -> {
                hush();
                work.execute(() -> packed = null);
                close();
                disk.execute(() -> {
                    try {
                        quiet();
                        vault.drop("sound");
                        vault.drop("draft");
                    } catch (IOException e) { keys.sayLater("Saved dictation could not be removed"); }
                });
            }
            case 9 -> disk.execute(() -> {
                try {
                    new History(keyboard).save(text);
                    loaded = true;
                    saved = job;
                    if (text.startsWith("-")) tell(17, saved, 0, recent());
                    tell(SAVED, job, 0, "");
                } catch (Throwable e) { tell(FAILED, job, 0, ""); }
            });
            case 10 -> tell(went == null ? NOWHERE : went ? INSERTED : REFUSED, job, 0, "");
            case 11 -> Clips.copy(keyboard, "Hyvel transcript", text, Clips.OWN, true);
            case 12 -> {
                Sound sound = followed = new Sound(true, null);
                start(job, () -> follow(job, text.split("\0", -1), sound));
            }
            case 21 -> { loaded = true; KeyboardService.refresh(keyboard); }
            case 20 -> disk.execute(() -> {
                try {
                    if (Agent.offer(keyboard, text, false)) keys.sayLater("Review a spelling in Dictation");
                } catch (IOException e) { keys.sayLater("Couldn’t save the suggestion"); }
                catch (SecurityException ignored) {}
            });
            case 19 -> KeyboardService.DISK.execute(() -> Errands.spend(keyboard, text));
            case 17 -> {
                String[] f = text.split("\0", -1);
                hush();
                hello.execute(first = new Hello(f[0]));
                if (f[1].isEmpty()) return;
                Sound sound = followed = new Sound(true, followed);
                work.execute(() -> (packed = new Opus()).follow(sound, this::bits));
            }
            case 18 -> {
                Sound sound = followed = new Sound(true, null);
                wanted.put(job, sound::end);
                new Thread(() -> call(job, text.split("\0", -1), sound), "hyvel-live").start();
            }
            default -> throw new IllegalStateException("dictation order " + what);
        }
    }

    /** Closes the microphone, even if it is stuck, and lets the model go unless there is work for it. Nobody here waits for that. */
    private void close() {
        recording = 0;
        disk.execute(() -> {
            try { quiet(); }
            catch (IOException ignored) {}
        });
        keyboard.getMainExecutor().execute(() -> { if (wanted.isEmpty() && recording == 0) work.execute(Speech::rest); });
    }

    private void start(long job, Runnable task) {
        wanted.put(job, () -> {});
        work.execute(() -> {
            if (wanted.containsKey(job)) task.run();
            wanted.remove(job);
            if (wanted.isEmpty() && recording == 0) Speech.rest();
        });
    }

    private void giveUp(long job) {
        Runnable stop = wanted.remove(job);
        if (stop != null) stop.run();
    }

    /** The keyboard has ended. What was spoken waits on the disk for the next one, and nothing of it goes anywhere without that. */
    void end() {
        hush();
        for (long job : wanted.keySet()) giveUp(job);
    }

    /** A thread that goes when it has had nothing to do for a while. */
    private static ExecutorService one() {
        ThreadPoolExecutor one = new ThreadPoolExecutor(1, 1, 10, TimeUnit.SECONDS, new LinkedBlockingQueue<>());
        one.allowCoreThreadTimeOut(true);
        return one;
    }

    /** Leaves a way to stop `job`; false if it was given up already. */
    boolean stoppable(long job, Runnable stop) { return wanted.replace(job, stop) != null; }

    // On the disk's thread.

    /**
     * Waits until the last recording has kept its end, whichever keyboard began it. It ends by itself after its next step, unless Android left it
     * waiting for one.
     */
    private static void still() throws IOException {
        if (mic == null) return;
        try {
            mic.join(200);
            if (mic.isAlive()) { mic.halt(); mic.join(3000); }
        }
        catch (InterruptedException e) { Thread.currentThread().interrupt(); }
        if (mic.isAlive()) throw new IOException("the microphone is still stopping");
        mic = null;
    }

    /** The same for a recording of this keyboard's. What is left to do for an old one must not stop the next one's. */
    private void quiet() throws IOException { if (mic != null && mic.to == this) still(); }

    private void record(long job, boolean more, Sound sound) {
        try {
            still();
            if (recording != job) { sound.stop(); tell(18, job, 0, ""); return; }
            if (!more) vault.drop("sound");
            mic = new Mic(keyboard, this, job, vault.all("sound").length, sound);
            mic.start();
        } catch (Throwable e) { sound.stop(); tell(FAILED, job, 0, "The recording couldn't start"); }
    }

    /** Bytes of sound on disk. A sealed file is 28 bytes longer than what is in it. */
    private long size() {
        long bytes = 0;
        for (File f : vault.all("sound")) bytes += f.length() - 28;
        return bytes;
    }

    /** The same in milliseconds. */
    long kept() { return size() / 32; }

    /** The kept sound between two moments; all of the rest when `until` is empty. */
    private byte[] sound(long from, String until) throws IOException {
        if (until.isEmpty()) quiet();
        long at = 0, end = until.isEmpty() ? Long.MAX_VALUE : 32 * Long.parseLong(until);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        for (File f : vault.all("sound")) {
            long size = f.length() - 28, a = Math.max(0, 32 * from - at), b = Math.min(size, end - at);
            if (a < b) out.write(vault.read(f.getName(), ""), (int) a, (int) (b - a));
            at += size;
        }
        return out.toByteArray();
    }

    // On the worker.

    /** Null, once told why, when there is nothing to work on. */
    private byte[] sound(long job, long from, String until) {
        try {
            // Of a job that was given up, nobody may wait for the microphone: it is the next one's.
            byte[] sound = disk.submit(() -> wanted.containsKey(job) ? sound(from, until) : new byte[0]).get();
            if (sound.length > 0) return sound;
            tell(EMPTY, job, 0, "");
        } catch (ExecutionException | InterruptedException e) { tell(FAILED, job, 0, "Saved recording could not be read"); }
        return null;
    }

    private void decode(long job, String[] f) {
        byte[] sound = sound(job, Long.parseLong(f[4]), f[5]);
        if (sound == null) return;
        long began = System.nanoTime();
        byte[] words = Speech.decode(keyboard, this, job, new File(keyboard.getNoBackupFilesDir(), f[0]), f[1], f[2], f[3], sound);
        Arrays.fill(sound, (byte) 0);
        Times.dictated(false, words != null, System.nanoTime() - began, 0);
        if (words == null) tell(FAILED, job, 0, "Offline transcription failed");
        else if (f[1].equals("whistle")) tell(REPLY, job, 200, words);
        else tell(WORDS, job, 0, words);
    }

    private void follow(long job, String[] f, Sound sound) {
        byte[] words = Speech.follow(keyboard, this, job, new File(keyboard.getNoBackupFilesDir(), f[0]), f[1], f[2], f[3], sound);
        sound.end();
        if (words == null) tell(FAILED, job, 0, "Offline transcription failed"); else tell(WORDS, job, 0, words);
    }

    /** The recording as a provider can read it. Null, once told why, when there is none or it can't be packed. */
    private byte[][] body(long job, String how) {
        if (how.isEmpty()) return new byte[0][];
        if (how.equals("wave")) {
            byte[] sound = sound(job, 0, "");
            return sound == null ? null : new byte[][] {wav(sound.length), sound};
        }
        try {
            long size = disk.submit(() -> { if (!wanted.containsKey(job)) return 0L; quiet(); return size(); }).get();
            Opus one = packed;
            boolean fits = one != null && (how.equals("opus") || one.bits == Opus.LEAST);
            if (!fits || one.file(size) == null) {
                byte[] sound = sound(job, 0, "");
                if (sound == null) return null;
                try { (one = new Opus()).whole(sound, how.equals("opus") ? this::bits : () -> Opus.LEAST); }
                finally { Arrays.fill(sound, (byte) 0); }
                size = sound.length;
                packed = one;
            }
            return new byte[][] {one.file(size)};
        } catch (IOException e) { tell(REPLY, job, 5, "");
        } catch (ExecutionException | InterruptedException e) { tell(FAILED, job, 0, "Saved recording could not be read"); }
        return null;
    }

    /** What the network does while something is on its way. Android calls it on a thread of its own. */
    private final class Line extends ConnectivityManager.NetworkCallback implements AutoCloseable {
        private final ConnectivityManager all = keyboard.getSystemService(ConnectivityManager.class);
        private Network now;
        private Runnable on;
        private boolean stopped;

        Line() {
            all.registerDefaultNetworkCallback(this);
            Network first = all.getActiveNetwork();
            synchronized (this) { if (now == null) now = first; }
        }

        @Override public synchronized void onAvailable(Network n) {
            if (now != null) return;
            now = n;
            notifyAll();
        }
        /**
         * Android calls this after the other, and here says what the network is. What is on its way still goes over the one before. That one goes on
         * working when Wi-Fi takes over from mobile data; the other way round it is what stopped working.
         */
        @Override public synchronized void onCapabilitiesChanged(Network n, NetworkCapabilities how) {
            if (n.equals(now)) return;
            if (how.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) drop();
            now = n;
        }
        /** There is no other yet, and nothing comes back over one that is gone. */
        @Override public synchronized void onLost(Network n) {
            if (!n.equals(now)) return;
            now = null;
            drop();
        }

        synchronized boolean there() { return now != null; }
        /** Waits for a network. False if it was stopped meanwhile. */
        synchronized boolean comes() throws InterruptedException { while (now == null && !stopped) wait(); return !stopped; }
        /** From now on this goes with the network. False if it was stopped already. */
        synchronized boolean carries(Runnable ends) { on = ends; return !stopped; }
        synchronized void stop() { stopped = true; drop(); notifyAll(); }
        /** The main thread asks for this too, and Android's, and neither may wait for a line to close. */
        private void drop() { if (on != null) new Thread(on).start(); }
        @Override public void close() { all.unregisterNetworkCallback(this); }
    }

    /** A hello to a provider while someone still speaks, so that the recording finds the line open. It has no key and no sound. */
    private final class Hello implements Runnable {
        private final String url;
        final CountDownLatch over = new CountDownLatch(1);
        /** It took as little as it does over a good line. */
        volatile boolean quick;
        private volatile boolean stopped;
        private volatile Line line;

        Hello(String url) { this.url = url; }

        @Override public void run() {
            if (stopped) return;
            long began = System.nanoTime();
            try (Line line = this.line = new Line()) {
                History.agreed(keyboard, url, 1);
                HttpURLConnection c = Errands.line(url, 8_000, 5_000);
                c.setRequestMethod("HEAD");
                if (!stopped && line.there() && line.carries(c::disconnect) && c.getResponseCode() > 0) quick = System.nanoTime() - began < QUICK;
            } catch (IOException e) { /* Then the recording opens its own. */ }
            finally { line = null; over.countDown(); }
        }

        void stop() {
            stopped = true;
            Line now = line;
            if (now != null) now.stop();
            over.countDown();
        }
    }

    private void hush() { if (first != null) first.stop(); }

    private int bits() { Hello one = first; return Opus.fitting(keyboard, one == null || !one.quick); }

    /** One POST: no redirects, and Blood decides whether there is another. Below 100 the status says why there is no answer. */
    private void post(long job, String[] f) {
        byte[][] body = body(job, f[3]);
        if (body == null) return;
        int status = 0;
        long began = System.nanoTime(), size = 0;
        ByteArrayOutputStream answer = new ByteArrayOutputStream();
        HttpURLConnection c = null;
        try (Line line = new Line()) {
            byte[] key = null;
            try { key = vault.key(f[6], f[1]); }
            catch (IOException another) { /* It was saved for another endpoint. */ }
            if (key == null) {
                tell(REPLY, job, 4, "");
                return;
            }
            if (!stoppable(job, line::stop)) return;
            if (!line.there()) {
                // What was said is already there, so nobody waits for it to be tidied.
                if (f[3].isEmpty()) {
                    tell(REPLY, job, 1, "");
                    return;
                }
                tell(LINE, job, 0, "");
                if (!line.comes()) return;
                tell(LINE, job, 1, "");
                began = System.nanoTime();
            }
            // A hello that is almost through is worth a moment. One that hangs isn't.
            Hello one = first;
            if (one != null && !one.over.await(1, TimeUnit.SECONDS)) one.stop();
            List<byte[]> all = new ArrayList<>(Arrays.asList(body));
            all.add(0, Errands.bytes(f[4]));
            all.add(Errands.bytes(f[5]));
            for (byte[] part : all) size += part.length;
            History.agreed(keyboard, f[1], 1);
            c = Errands.line(f[0], 15_000, 60_000);
            if (!line.carries(c::disconnect)) return;
            c.setDoOutput(true);
            c.setFixedLengthStreamingMode(size);
            c.setRequestProperty("Content-Type", f[2]);
            String[] shows = f[7].split(": ", 2);
            c.setRequestProperty(shows[0], shows[1] + new String(key, StandardCharsets.US_ASCII));
            try (OutputStream out = c.getOutputStream()) { for (byte[] part : all) out.write(part); }
            status = c.getResponseCode();
            if (status == 200) try (InputStream in = c.getInputStream()) {
                byte[] some = new byte[8192];
                for (int n; answer.size() <= 1 << 20 && (n = in.read(some)) > 0; ) answer.write(some, 0, n);
            }
        } catch (java.net.UnknownHostException | java.net.ConnectException | java.net.NoRouteToHostException e) { status = 1;
        } catch (java.net.SocketTimeoutException e) { status = 2;
        } catch (javax.net.ssl.SSLException e) { status = 3;
        } catch (IOException | InterruptedException e) { status = 0;
        } finally {
            if (f[3].equals("wave")) Arrays.fill(body[1], (byte) 0);
            if (c != null && status != 200) c.disconnect();
        }
        Times.dictated(f[3].isEmpty(), status == 200, System.nanoTime() - began, size);
        tell(REPLY, job, status, answer.toByteArray());
    }

    private static final int LATE = 6 * Sound.SECOND;

    private void call(long job, String[] f, Sound sound) {
        Live live = new Live();
        Thread speaks = null;
        try (Line line = new Line()) {
            if (!stoppable(job, () -> { sound.end(); line.stop(); }) || !line.carries(live::close) || !line.there()) return;
            byte[] key = vault.key(f[2], f[1]);
            if (key == null) return;
            History.agreed(keyboard, f[1], 2);
            live.open(f[0], f[3] + new String(key, StandardCharsets.US_ASCII));
            live.send(f[4]);
            for (byte[] said; wanted.containsKey(job) && (said = live.next()) != null; ) {
                if (speaks == null && new String(said, StandardCharsets.UTF_8).contains(f[5])) (speaks = new Thread(() -> speak(job, f, sound, live), "hyvel-speaks")).start();
                tell(SAID, job, 0, said);
            }
        } catch (IOException | RuntimeException e) {
        } finally {
            live.close();
            boolean broke = wanted.remove(job) != null;
            if (sound.endedAt() > 0) Times.dictated(false, !broke, System.nanoTime() - sound.endedAt(), live.sent());
            sound.end();
            if (broke) tell(FAILED, job, 0, "the connection broke");
        }
    }

    private void speak(long job, String[] f, Sound sound, Live live) {
        try {
            for (byte[] some; (some = sound.take(Sound.SECOND / 10, Sound.SECOND)).length > 0; ) {
                if (!wanted.containsKey(job)) return;
                if (sound.waiting() > LATE) throw new IOException("too slow");
                live.send(f[6] + live.sound(some) + f[7]);
                Arrays.fill(some, (byte) 0);
            }
            if (wanted.containsKey(job)) live.send(f[8]);
        } catch (IOException | InterruptedException e) { live.close(); }
    }

    private static byte[] wav(int bytes) {
        return ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN).put("RIFF".getBytes()).putInt(36 + bytes).put("WAVEfmt ".getBytes())
                .putInt(16).putShort((short) 1).putShort((short) 1).putInt(16000).putInt(32000).putShort((short) 2).putShort((short) 16)
                .put("data".getBytes()).putInt(bytes).array();
    }
}
