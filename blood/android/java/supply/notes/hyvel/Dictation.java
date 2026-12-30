package supply.notes.hyvel;

import android.content.Context;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Does what dictation orders and says what came of it. It decides nothing; `dictate/wire.blood` has the numbers. */
final class Dictation {
    static final int OPEN = 1, SILENCED = 2, FAILED = 3, EMPTY = 4, PROGRESS = 5, WORDS = 6, REPLY = 7, SAVED = 8, INSERTED = 9,
            REFUSED = 10, NOWHERE = 11, SOUND = 12, FILES = 13, HEARD = 14;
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
    private Sound followed;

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

    /** Milliseconds of sound on disk. A sealed file is 28 bytes longer than what is in it. */
    long kept() {
        long bytes = 0;
        for (File f : vault.all("sound")) bytes += f.length() - 28;
        return bytes / 32;
    }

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
        Times.dictated(false, words != null, System.nanoTime() - began);
        if (words == null) tell(FAILED, job, 0, "Offline transcription failed");
        else if (f[1].equals("whistle")) tell(REPLY, job, 200, words);
        else tell(WORDS, job, 0, words);
    }

    private void follow(long job, String[] f, Sound sound) {
        byte[] words = Speech.follow(keyboard, this, job, new File(keyboard.getNoBackupFilesDir(), f[0]), f[1], f[2], f[3], sound);
        sound.end();
        if (words == null) tell(FAILED, job, 0, "Offline transcription failed"); else tell(WORDS, job, 0, words);
    }

    /** One POST: no redirects, no retries. Below 100 the status says why there is no answer. */
    private void post(long job, String[] f) {
        byte[] sound = f[3].isEmpty() ? null : sound(job, 0, "");
        if (sound == null && !f[3].isEmpty()) return;
        int status = 0;
        long began = System.nanoTime();
        ByteArrayOutputStream answer = new ByteArrayOutputStream();
        HttpURLConnection c = null;
        try {
            byte[] key = null;
            try { key = vault.key(f[6], f[1]); }
            catch (IOException another) { /* It was saved for another endpoint. */ }
            if (key == null) {
                tell(REPLY, job, 4, "");
                return;
            }
            c = Errands.line(f[0], 15_000, 60_000);
            if (!stoppable(job, c::disconnect)) return;
            byte[] head = Errands.bytes(f[4]), tail = Errands.bytes(f[5]), wav = sound == null ? new byte[0] : wav(sound.length);
            c.setDoOutput(true);
            c.setFixedLengthStreamingMode(head.length + wav.length + (sound == null ? 0 : sound.length) + tail.length);
            c.setRequestProperty("Content-Type", f[2]);
            String[] shows = f[7].split(": ", 2);
            c.setRequestProperty(shows[0], shows[1] + new String(key, StandardCharsets.US_ASCII));
            try (OutputStream out = c.getOutputStream()) {
                out.write(head);
                out.write(wav);
                if (sound != null) out.write(sound);
                out.write(tail);
            }
            status = c.getResponseCode();
            if (status == 200) try (InputStream in = c.getInputStream()) {
                byte[] some = new byte[8192];
                for (int n; answer.size() <= 1 << 20 && (n = in.read(some)) > 0; ) answer.write(some, 0, n);
            }
        } catch (java.net.UnknownHostException | java.net.ConnectException | java.net.NoRouteToHostException e) { status = 1;
        } catch (java.net.SocketTimeoutException e) { status = 2;
        } catch (javax.net.ssl.SSLException e) { status = 3;
        } catch (IOException e) { status = 0;
        } finally {
            if (sound != null) Arrays.fill(sound, (byte) 0);
            if (c != null && status != 200) c.disconnect();
        }
        Times.dictated(f[3].isEmpty(), status == 200, System.nanoTime() - began);
        tell(REPLY, job, status, answer.toByteArray());
    }

    private static byte[] wav(int bytes) {
        return ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN).put("RIFF".getBytes()).putInt(36 + bytes).put("WAVEfmt ".getBytes())
                .putInt(16).putShort((short) 1).putShort((short) 1).putInt(16000).putInt(32000).putShort((short) 2).putShort((short) 16)
                .put("data".getBytes()).putInt(bytes).array();
    }
}
