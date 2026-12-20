package supply.notes.devkeyboard;

import android.content.Context;
import android.util.AtomicFile;

import org.json.JSONObject;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import javax.crypto.Cipher;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Dictation on disk, AES-GCM under a Keystore key in no-backup storage, with
 * no editor identity or API key: the one unfinished draft (the core's
 * snapshot, the destination metadata and the audio journal; gone after a
 * day) and the recent transcripts (the core's bounded list; kept until
 * dismissed). The journal is framed one second at a time, so a crash loses
 * at most the unsaved second; a torn frame is cut before resuming.
 * Unreadable data is never overwritten: a draft only by an explicit discard,
 * a transcript list is set aside. Every caller uses {@link #IO}, so writes
 * land in the order they were made.
 */
final class VoiceRecoveryFiles {
    interface Key { SecretKey get() throws Exception; }

    interface Metadata {
        byte[] read() throws IOException;
        void write(byte[] bytes) throws IOException;
        void delete() throws IOException;
        /** Keeps unreadable data out of the way of new writes. */
        default void setAside() throws IOException { delete(); }
    }

    record Draft(String id, String snapshot, String context, long created) {}

    static final ExecutorService IO = Executors.newSingleThreadExecutor(r -> new Thread(r, "hyvel-voice-recovery"));
    static final long LIFETIME_MS = 24 * 60 * 60 * 1000L;
    static final int MAX_SAMPLES = (25 * 1024 * 1024 - 44) / 2;
    private static final String META_AAD = "hyvel-dictation-metadata-v1", LIST_AAD = "hyvel-dictation-transcripts-v1";
    private static VoiceRecoveryFiles app;

    private final File audio;
    private final Metadata metadata, transcripts;
    private final Key key;
    private Draft draft;
    private int sequence, samples, pending;
    private final short[] buffer = new short[VoiceSignal.RATE];

    VoiceRecoveryFiles(File audio, Metadata metadata, Metadata transcripts, Key key) {
        this.audio = audio;
        this.metadata = metadata;
        this.transcripts = transcripts;
        this.key = key;
    }

    /** The process's files (one draft for every keyboard service). */
    static synchronized VoiceRecoveryFiles of(Context context) {
        if (app != null) return app;
        File dir = new File(context.getApplicationContext().getNoBackupFilesDir(), "dictation-recovery");
        dir.mkdirs();
        app = new VoiceRecoveryFiles(new File(dir, "audio.enc"), stored(new File(dir, "session.enc"), 1 << 20),
                stored(new File(dir, "transcripts.enc"), 4 << 20), () -> SecretStore.key("hyvel-dictation-recovery-v1"));
        return app;
    }

    /** An atomically replaced file, read back after each write. */
    static Metadata stored(File file, int max) {
        AtomicFile meta = new AtomicFile(file);
        return new Metadata() {
            @Override public byte[] read() throws IOException {
                if (meta.getBaseFile().length() > max) throw new IOException("Recovery record is oversized");
                return meta.readFully();
            }

            @Override public void write(byte[] bytes) throws IOException {
                FileOutputStream out = meta.startWrite();
                try {
                    out.write(bytes);
                    out.getFD().sync();
                    meta.finishWrite(out);
                } catch (IOException e) {
                    meta.failWrite(out);
                    throw e;
                }
                if (!Arrays.equals(meta.readFully(), bytes)) throw new IOException("Recovery metadata was not published");
            }

            @Override public void delete() throws IOException {
                meta.delete();
                if (meta.getBaseFile().exists()) throw new IOException("Recovery metadata could not be deleted");
            }

            @Override public void setAside() throws IOException {
                File aside = new File(file.getPath() + ".unreadable");
                if (!meta.getBaseFile().renameTo(aside)) throw new IOException("Unreadable record could not be set aside");
            }
        };
    }

    /** The saved recent transcripts (the core's JSON; "[]" when none). */
    synchronized String transcripts() throws IOException { return readList(transcripts, key, LIST_AAD); }

    synchronized void saveTranscripts(String list) throws IOException { saveList(transcripts, key, LIST_AAD, list); }

    /**
     * A sealed JSON list ("[]" when none). An unreadable list is set aside,
     * so a new one can be saved without overwriting it.
     */
    static String readList(Metadata file, Key key, String aad) throws IOException {
        byte[] plain;
        try {
            plain = open(key, file.read(), aad);
        } catch (FileNotFoundException e) {
            return "[]";
        } catch (IOException e) {
            file.setAside();
            throw e;
        }
        try { return new String(plain, StandardCharsets.UTF_8); }
        finally { Arrays.fill(plain, (byte) 0); }
    }

    /** Seals and replaces the list; "[]" deletes it. */
    static void saveList(Metadata file, Key key, String aad, String list) throws IOException {
        if (list.equals("[]")) {
            file.delete();
            return;
        }
        byte[] plain = list.getBytes(StandardCharsets.UTF_8);
        try { file.write(seal(key, plain, aad)); }
        finally { Arrays.fill(plain, (byte) 0); }
    }

    static byte[] seal(Key key, byte[] plain, String aad) throws IOException {
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, key.get());
            cipher.updateAAD(aad.getBytes(StandardCharsets.UTF_8));
            byte[] sealed = cipher.doFinal(plain);
            byte[] out = Arrays.copyOf(cipher.getIV(), 12 + sealed.length);
            System.arraycopy(sealed, 0, out, 12, sealed.length);
            return out;
        } catch (Exception e) {
            throw new IOException("Recovery encryption unavailable", e);
        }
    }

    static byte[] open(Key key, byte[] sealed, String aad) throws IOException {
        if (sealed.length < 28) throw new IOException("Incomplete recovery record");
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, key.get(), new GCMParameterSpec(128, sealed, 0, 12));
            cipher.updateAAD(aad.getBytes(StandardCharsets.UTF_8));
            return cipher.doFinal(sealed, 12, sealed.length - 12);
        } catch (Exception e) {
            throw new IOException("Recovery record could not be authenticated", e);
        }
    }

    /** The saved draft, or null (none, or expired and deleted). Throws when it cannot be read. */
    synchronized Draft load(long now) throws IOException {
        if (draft == null) {
            byte[] plain;
            try {
                plain = open(key, metadata.read(), META_AAD);
            } catch (FileNotFoundException e) {
                return null;
            }
            try {
                JSONObject v = new JSONObject(new String(plain, StandardCharsets.UTF_8));
                Draft d = new Draft(v.getString("id"), v.getString("snapshot"), v.getString("context"), v.getLong("created"));
                UUID.fromString(d.id());
                if (v.getInt("version") != 1 || d.snapshot().length() > 512 * 1024 || d.context().length() > 512)
                    throw new IOException("Invalid recovery record");
                draft = d;
            } catch (IOException e) {
                throw e;
            } catch (Exception e) {
                throw new IOException("Invalid recovery record", e);
            } finally {
                Arrays.fill(plain, (byte) 0);
            }
        }
        if (draft.created() <= 0 || Math.abs(now - draft.created()) > LIFETIME_MS) {
            delete(null);
            return null;
        }
        return draft;
    }

    /** A new draft with an empty journal; never replaces an unfinished one. */
    synchronized Draft start(String id, String snapshot, String context, long now) throws IOException {
        if (load(now) != null) throw new IOException("An unfinished dictation already exists");
        try (FileOutputStream out = new FileOutputStream(audio)) { out.getFD().sync(); }
        sequence = samples = pending = 0;
        Draft d = new Draft(id, snapshot, context, now);
        write(d);
        return draft = d;
    }

    private void write(Draft d) throws IOException {
        byte[] plain;
        try {
            plain = new JSONObject().put("version", 1).put("id", d.id()).put("snapshot", d.snapshot())
                    .put("context", d.context()).put("created", d.created()).toString().getBytes(StandardCharsets.UTF_8);
        } catch (Exception e) {
            throw new IOException("Recovery could not be saved", e);
        }
        try { metadata.write(seal(key, plain, META_AAD)); }
        finally { Arrays.fill(plain, (byte) 0); }
    }

    /** The draft's latest snapshot; false when `id` is no longer the draft. */
    synchronized boolean checkpoint(String id, String snapshot) throws IOException {
        if (draft == null || !draft.id().equals(id)) return false;
        Draft d = new Draft(id, snapshot, draft.context(), draft.created());
        write(d);
        draft = d;
        return true;
    }

    /** Recorder-thread chunks; each complete second is written at once. */
    synchronized void append(String id, short[] chunk, int count) throws IOException {
        if (draft == null || !draft.id().equals(id)) return;
        if (count < 0 || count > chunk.length || samples + pending + count > MAX_SAMPLES)
            throw new IOException("Recording exceeds recovery capacity");
        for (int at = 0; at < count; ) {
            int n = Math.min(count - at, buffer.length - pending);
            System.arraycopy(chunk, at, buffer, pending, n);
            pending += n;
            at += n;
            if (pending == buffer.length) flush(id);
        }
    }

    synchronized void flush(String id) throws IOException {
        if (draft == null || !draft.id().equals(id) || pending == 0) return;
        byte[] plain = new byte[pending * 2];
        for (int i = 0; i < pending; i++) {
            plain[i * 2] = (byte) buffer[i];
            plain[i * 2 + 1] = (byte) (buffer[i] >> 8);
        }
        try (RandomAccessFile out = new RandomAccessFile(audio, "rw")) {
            byte[] frame = seal(key, plain, id + ":" + sequence);
            long before = out.length();
            out.seek(before);
            try {
                out.writeInt(frame.length);
                out.write(frame);
                out.getFD().sync();
            } catch (IOException e) {
                out.setLength(before); // never a torn frame ahead of a retry
                throw e;
            }
            samples += pending;
            sequence++;
            pending = 0;
            Arrays.fill(buffer, (short) 0);
        } finally {
            Arrays.fill(plain, (byte) 0);
        }
    }

    synchronized int finishRecording(String id) throws IOException {
        if (draft == null || !draft.id().equals(id)) throw new IOException("Dictation was discarded");
        flush(id);
        return samples;
    }

    /** Every saved sample, after cutting a frame torn by a crash. */
    synchronized short[] audio(String id) throws IOException {
        finishRecording(id);
        short[] all = new short[0];
        int n = 0, seq = 0;
        try (RandomAccessFile in = new RandomAccessFile(audio, "rw")) {
            if (in.length() > 26 * 1024 * 1024) throw new IOException("Recovery audio is oversized");
            all = new short[(int) Math.min(MAX_SAMPLES, in.length() / 2)]; // frames outweigh their samples
            for (long good = 0; good < in.length(); good = in.getFilePointer(), seq++) {
                int length = in.length() - good >= 4 ? in.readInt() : -1;
                if (length < 0 || in.length() - in.getFilePointer() < length) {
                    in.setLength(good);
                    break;
                }
                if (length < 28 || length > VoiceSignal.RATE * 2 + 28) throw new IOException("Invalid recovery audio");
                byte[] frame = new byte[length];
                in.readFully(frame);
                byte[] plain = open(key, frame, id + ":" + seq);
                if (plain.length % 2 != 0 || n + plain.length / 2 > all.length) throw new IOException("Invalid audio length");
                for (int i = 0; i < plain.length; i += 2) all[n++] = (short) ((plain[i] & 255) | (plain[i + 1] << 8));
                Arrays.fill(plain, (byte) 0);
            }
            in.getFD().sync();
        } catch (IOException e) {
            Arrays.fill(all, (short) 0);
            throw e;
        }
        samples = n;
        sequence = seq;
        short[] out = Arrays.copyOf(all, n);
        Arrays.fill(all, (short) 0);
        return out;

    }

    /** Retry interrupted cleanup before loading any saved data. Registration
     * is on the main thread, the optional continuation on the recovery queue. */
    static void afterDiscard(Context context, java.util.function.Consumer<Boolean> next) {
        Context app = context.getApplicationContext();
        long version = ConfigStore.discardVersion();
        IO.execute(() -> {
            boolean ok;
            try {
                if (!new ConfigStore(app).finishDiscard(of(app), version)) return;
                ok = true;
            } catch (IOException e) {
                ok = false;
                app.getMainExecutor().execute(() -> android.widget.Toast.makeText(app,
                        "Could not remove saved dictation data", android.widget.Toast.LENGTH_LONG).show());
            }
            if (next != null) next.accept(ok);
        });
    }

    /** Switching preserves recent transcripts. Voice off removes both stores. */
    synchronized void discardForChange(boolean keepRecent) throws IOException {
        try { delete(null); }
        finally { if (!keepRecent) transcripts.delete(); }
    }

    /** Deletes the draft `id` (null: whatever is there, even unreadable). */
    synchronized void delete(String id) throws IOException {
        if (id != null && (draft == null || !draft.id().equals(id))) return;
        if (audio.exists() && !audio.delete()) throw new IOException("Recovery audio could not be deleted");
        metadata.delete();
        draft = null;
        sequence = samples = pending = 0;
        Arrays.fill(buffer, (short) 0);
    }
}
