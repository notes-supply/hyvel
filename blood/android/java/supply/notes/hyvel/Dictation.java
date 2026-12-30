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
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Does what dictation orders and says what came of it. It decides nothing; `dictate/wire.blood` has the numbers. */
final class Dictation {
    static final int OPEN = 1, SILENCED = 2, FAILED = 3, EMPTY = 4, PROGRESS = 5, WORDS = 6, REPLY = 7, SAVED = 8, INSERTED = 9,
            REFUSED = 10, NOWHERE = 11, SOUND = 12, FILES = 13, HEARD = 14, LINE = 15;
    /** Added to these numbers where all of the keyboard's orders cross, as `DICTATION` in `wire.blood`. */
    static final int FIRST = 100;

    private final Context keyboard;
    final Keys keys;
    /** Files, in the order they were asked for, also by the keyboard before this one, whose microphone may still be stopping. */
    private static final ExecutorService disk = Executors.newSingleThreadExecutor();
    /** One model or request at a time. */
    private final ExecutorService work = Executors.newSingleThreadExecutor();
    /** What stops each wanted job. One that isn't here was given up. */
    private final Map<Long, Runnable> wanted = new ConcurrentHashMap<>();
    final Vault vault;
    /** The job the microphone is open for. */
    volatile long recording;
    private static volatile Mic mic;
    /** Whoever gets the sound of the next recording while it is made. */
    private Sound followed;
    /** The recording packed for a provider. */
    private volatile Opus packed;
    /** The provider took longer than this many ms to say hello, as one never does over a good line. Only the worker asks. */
    private static final long SLOW = 300;
    private boolean slow;

    Dictation(Context keyboard, Keys keys) {
        this.keyboard = keyboard;
        this.keys = keys;
        vault = new Vault(keyboard);
        // Hyvel was ended while it had someone's call. A microphone that is still stopping gives it back itself.
        disk.execute(() -> {
            try { still(); if (vault.file("call").exists()) Mic.give(keyboard.getSystemService(android.media.AudioManager.class), vault); }
            catch (IOException stuck) { /* As above. */ }
        });
        disk.execute(() -> tell(FILES, 0, Math.abs(System.currentTimeMillis() - vault.file("draft").lastModified()), found("transcripts") + '\0' + found("draft")));
    }

    private String found(String name) {
        try { return vault.text(name, "", ""); }
        catch (IOException e) {
            // Never written over: a list is set aside, a draft waits for a second tap.
            if (name.equals("transcripts")) vault.file(name).renameTo(vault.file("unreadable-" + name));
            return "?";
        }
    }

    void tell(int what, long job, long n, String text) { tell(what, job, n, Errands.bytes(text)); }
    void tell(int what, long job, long n, byte[] bytes) { keys.later(() -> keys.tell(FIRST + what, job, n, bytes)); }

    /** `went`: the edits just before this all went into the field; null when there is none. */
    void obey(int what, long job, String text, Boolean went) {
        switch (what) {
            case 1, 2 -> {
                recording = job;
                String[] model = text.split("\0", -1);
                Sound sound = followed == null ? new Sound(false) : followed;
                if (followed == null) work.execute(() -> Speech.load(new File(keyboard.getNoBackupFilesDir(), model[0]), model[1]));
                followed = null;
                disk.execute(() -> record(job, what == 2, sound));
            }
            case 3 -> close();
            case 4 -> {
                if (recording == job) close();
                Runnable stop = wanted.remove(job);
                if (stop != null) stop.run();
            }
            case 5 -> start(job, () -> decode(job, text.split("\0", -1)));
            case 6 -> start(job, () -> post(job, text.split("\0", -1)));
            case 7 -> disk.execute(() -> {
                try { vault.write("draft", "", text); } catch (IOException e) { keys.sayLater("Dictation recovery could not be saved"); }
            });
            case 8 -> {
                packed = null;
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
                    if (text.equals("[]")) vault.drop("transcripts");
                    else vault.write("transcripts", "", text);
                    tell(SAVED, job, 0, "");
                } catch (IOException e) { tell(FAILED, job, 0, "storage unavailable"); }
            });
            case 10 -> tell(went == null ? NOWHERE : went ? INSERTED : REFUSED, job, 0, "");
            case 11 -> Clips.copy(keyboard, "Hyvel transcript", text, Clips.OWN, true);
            case 12 -> {
                Sound sound = followed = new Sound(true);
                start(job, () -> follow(job, text.split("\0", -1), sound));
            }
            case 17 -> {
                String[] f = text.split("\0", -1);
                Sound sound = f[1].isEmpty() ? null : (followed = new Sound(true));
                Opus one = packed = sound == null ? null : new Opus();
                work.execute(() -> { reach(f[0]); if (one != null) one.follow(sound, Opus.fitting(keyboard, slow)); });
            }
            default -> throw new IllegalStateException("dictation order " + what);
        }
    }

    /** Closes the microphone, even if it is stuck, and lets the model go unless there is work for it. Nobody here waits for that. */
    private void close() {
        recording = 0;
        disk.execute(() -> { try { quiet(); } catch (IOException stuck) { /* Whoever needs it next is told. */ } });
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
            if (recording != job) { sound.end(); return; }
            if (!more) vault.drop("sound");
            mic = new Mic(keyboard, this, job, vault.all("sound").length, sound);
            mic.start();
        } catch (IOException e) { sound.end(); tell(FAILED, job, 0, "The recording couldn't start"); }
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
            byte[] sound = disk.submit(() -> sound(from, until)).get();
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
            long size = disk.submit(() -> { quiet(); return size(); }).get();
            Opus one = packed;
            boolean fits = one != null && (how.equals("opus") || one.bits == Opus.LEAST);
            if (!fits || one.file(size) == null) {
                byte[] sound = sound(job, 0, "");
                if (sound == null) return null;
                try { (one = new Opus()).whole(sound, how.equals("opus") ? Opus.fitting(keyboard, slow) : Opus.LEAST); }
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
        private HttpURLConnection on;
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
            if (on != null && how.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) on.disconnect();
            now = n;
        }
        /** There is no other yet, and nothing comes back over one that is gone. */
        @Override public synchronized void onLost(Network n) {
            if (!n.equals(now)) return;
            now = null;
            if (on != null) on.disconnect();
        }

        synchronized boolean there() { return now != null; }
        /** Waits for a network. False if it was stopped meanwhile. */
        synchronized boolean comes() throws InterruptedException { while (now == null && !stopped) wait(); return !stopped; }
        /** From now on this goes with the network. False if it was stopped already. */
        synchronized boolean carries(HttpURLConnection c) { on = c; return !stopped; }
        synchronized void stop() { stopped = true; if (on != null) on.disconnect(); notifyAll(); }
        @Override public void close() { all.unregisterNetworkCallback(this); }
    }

    /** Says hello to a provider while someone still speaks, so that the recording finds the line open. It sends no key and no sound. */
    private void reach(String url) {
        long began = System.nanoTime();
        try (Line line = new Line()) {
            HttpURLConnection c = Errands.line(url, 8_000, 5_000);
            c.setRequestMethod("HEAD");
            if (line.there() && line.carries(c)) c.getResponseCode();
        } catch (IOException e) { /* Then the recording opens its own. */ }
        slow = System.nanoTime() - began > SLOW * 1_000_000;
    }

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
                tell(LINE, job, 0, "");
                if (!line.comes()) return;
                tell(LINE, job, 1, "");
                began = System.nanoTime();
            }
            List<byte[]> all = new ArrayList<>(Arrays.asList(body));
            all.add(0, Errands.bytes(f[4]));
            all.add(Errands.bytes(f[5]));
            for (byte[] part : all) size += part.length;
            c = Errands.line(f[0], 15_000, 60_000);
            if (!line.carries(c)) return;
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

    private static byte[] wav(int bytes) {
        return ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN).put("RIFF".getBytes()).putInt(36 + bytes).put("WAVEfmt ".getBytes())
                .putInt(16).putShort((short) 1).putShort((short) 1).putInt(16000).putInt(32000).putShort((short) 2).putShort((short) 16)
                .put("data".getBytes()).putInt(bytes).array();
    }
}
