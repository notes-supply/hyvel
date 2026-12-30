package supply.notes.hyvel;

import android.app.Service;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Binder;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;
import android.os.SharedMemory;
import android.system.OsConstants;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.IntConsumer;

import ly.anoma.hex.speech.Parakeet;
import ly.anoma.hex.speech.Whisper;

import org.json.JSONObject;

/**
 * Runs a model on the phone. Hyvel's own Whisper, Parakeet and TinyASR run here, and two at most stay loaded until `rest`. Whistle, and a file
 * a person chose, run in a process of their own that can reach nothing: that is what the service is for.
 */
public final class Speech extends Service {
    private static final int THREADS = Math.min(4, Runtime.getRuntime().availableProcessors());
    private enum Kind { WHISPER, PARAKEET, TINY }
    private record Model(Kind kind, long handle) {}
    /** By their files' paths. */
    private static final Map<String, Model> loaded = new HashMap<>();

    /** On the worker. Null when it failed. `how` is as in `wire.blood`. */
    static byte[] decode(Context c, Dictation to, long job, File file, String how, String languages, String hints, byte[] sound) {
        return apart(how) ? apart(c, to, job, file, how, languages, hints, sound) : here(to, job, file, how, languages, hints, sound);
    }

    private static Kind kind(String how) { return how.startsWith("tinyasr") ? Kind.TINY : how.equals("parakeet") ? Kind.PARAKEET : Kind.WHISPER; }

    private static boolean apart(String how) { return how.equals("whistle") || how.startsWith("own "); }

    private static synchronized byte[] here(Dictation to, long job, File file, String how, String languages, String hints, byte[] sound) {
        try {
            if (!load(file, how)) return null;
            Model model = loaded.get(file.getPath());
            if (to != null && !to.stoppable(job, () -> { switch (model.kind) { case TINY -> Tiny.abort(job); case PARAKEET -> Parakeet.abort(job); default -> Whisper.abort(job); } })) return null;
            if (model.kind == Kind.TINY) {
                short[] pcm = shorts(ByteBuffer.wrap(sound));
                try { return Tiny.decode(model.handle, pcm, languages, hints, job); } finally { Arrays.fill(pcm, (short) 0); }
            }
            if (model.kind == Kind.WHISPER) return whisper(model.handle, how, languages, hints, ByteBuffer.wrap(sound), job, percent -> { if (to != null) to.tell(Dictation.PROGRESS, job, percent, ""); });
            short[] pcm = shorts(ByteBuffer.wrap(sound));
            byte[] said = Parakeet.decode(model.handle, pcm, pcm.length, hints.isEmpty() ? new String[0] : hints.split(", "), job);
            Arrays.fill(pcm, (short) 0);
            // When each word was said follows on the next lines.
            int end = 0;
            while (said != null && end < said.length && said[end] != '\n') end++;
            return said == null ? null : Arrays.copyOf(said, end);
        } catch (LinkageError e) { return null; }
    }

    /** Opens a model of Hyvel's own, so its words come sooner once the speaking is done. */
    static synchronized boolean load(File file, String how) {
        if (loaded.containsKey(file.getPath())) return true;
        if (loaded.size() == 2) rest();
        if (how.isEmpty() || apart(how)) return false;
        Kind kind = kind(how);
        long handle;
        try {
            handle = switch (kind) {
                case TINY -> tiny(file, how.split(" "));
                case PARAKEET -> Parakeet.load(file.getPath(), THREADS);
                case WHISPER -> Whisper.load(null, file.getPath());
            };
        } catch (LinkageError e) { return false; }
        if (handle == 0) return false;
        loaded.put(file.getPath(), new Model(kind, handle));
        if (kind == Kind.WHISPER) Whisper.threadPool(handle, THREADS, 0);
        return true;
    }

    private static long tiny(File file, String[] how) {
        File dir = file.getParentFile(), english = how.length > 3 ? new File(dir, how[3]) : null;
        String[] packs = english != null && english.exists() ? new String[] {file.getPath(), english.getPath()} : new String[] {file.getPath()};
        return Tiny.load(new File(dir, how[1]).getPath(), new File(dir, how[2]).getPath(), packs, 2);
    }

    /** Lets them go. */
    static synchronized void rest() {
        for (Model m : loaded.values()) switch (m.kind) { case TINY -> Tiny.free(m.handle); case PARAKEET -> Parakeet.free(m.handle); default -> Whisper.free(m.handle); }
        loaded.clear();
    }

    /** Whether a model that just arrived hears on this phone: it listens to a second of silence. One a person chose is tried where it can do no harm. */
    static boolean works(Context c, File file, String how) {
        if (how.isEmpty()) return true;
        boolean works = decode(c, null, -1, file, how, kind(how) == Kind.TINY ? "auto" : "en", "", new byte[32000]) != null;
        if (!apart(how)) rest();
        return works;
    }

    private static short[] shorts(ByteBuffer sound) {
        short[] pcm = new short[sound.remaining() / 2];
        sound.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer().get(pcm);
        return pcm;
    }

    private static byte[] whisper(long model, String how, String languages, String hints, ByteBuffer sound, long job, IntConsumer progress) {
        short[] pcm = shorts(sound);
        try {
            return Whisper.decode(model, how.endsWith("small"), pcm, pcm.length, THREADS, languages, false, hints.isEmpty() ? null : hints + ".", job, progress);
        } finally { Arrays.fill(pcm, (short) 0); }
    }

    private interface Talk { byte[] with(IBinder other) throws Exception; }
    private interface Fill { void in(Parcel p); }

    /** With the other process, which ends when this lets go of it: at the end, or when the job is given up. */
    private static byte[] there(Context c, Dictation to, long job, Runnable last, Talk talk) {
        CompletableFuture<IBinder> there = new CompletableFuture<>();
        ServiceConnection line = new ServiceConnection() {
            @Override public void onServiceConnected(ComponentName n, IBinder b) { there.complete(b); }
            @Override public void onServiceDisconnected(ComponentName n) { there.complete(null); }
            @Override public void onNullBinding(ComponentName n) { there.complete(null); }
        };
        // Android holds on to a connection that it refused, too, until it is told to let go.
        AtomicBoolean bound = new AtomicBoolean(true);
        Runnable stop = () -> {
            there.complete(null);
            if (bound.getAndSet(false)) c.unbindService(line);
            last.run();
        };
        if (!c.bindIsolatedService(new Intent(c, Speech.class), BIND_AUTO_CREATE, UUID.randomUUID().toString().replace("-", ""), Runnable::run, line)) there.complete(null);
        try {
            if (to != null && !to.stoppable(job, stop)) return null;
            IBinder other = there.get(10, TimeUnit.SECONDS);
            byte[] said = other == null ? null : talk.with(other);
            return said != null && said.length <= 1 << 16 ? said : null;
        } catch (Exception e) { return null; // Whatever it did, it did over there.
        } finally { stop.run(); }
    }

    private static byte[] ask(IBinder other, int what, Fill fill) throws RemoteException {
        Parcel in = Parcel.obtain(), out = Parcel.obtain();
        try {
            fill.in(in);
            return other.transact(what, in, out, 0) ? out.createByteArray() : null;
        } finally {
            in.recycle();
            out.recycle();
        }
    }

    private static byte[] apart(Context c, Dictation to, long job, File file, String how, String languages, String hints, byte[] sound) {
        return there(c, to, job, () -> {}, other -> {
            try (ParcelFileDescriptor weights = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
                 SharedMemory shared = SharedMemory.create(null, sound.length)) {
                ByteBuffer map = shared.mapReadWrite();
                map.put(sound);
                SharedMemory.unmap(map);
                shared.setProtect(OsConstants.PROT_READ);
                return ask(other, WHOLE, in -> {
                    in.writeStrongBinder(new Binder() {
                        @Override protected boolean onTransact(int percent, Parcel a, Parcel b, int flags) {
                            if (to != null) to.tell(Dictation.PROGRESS, job, percent, "");
                            return true;
                        }
                    });
                    for (String s : new String[] {how, languages, hints}) in.writeString(s);
                    in.writeTypedObject(weights, 0);
                    in.writeTypedObject(shared, 0);
                });
            }
        });
    }

    private static final int WHOLE = 1, BEGIN = 2, FEED = 3;

    static byte[] follow(Context c, Dictation to, long job, File file, String how, String languages, String hints, Sound sound) {
        return apart(how) ? followThere(c, to, job, file, languages, hints, sound) : followHere(to, job, file, how, languages, hints, sound);
    }

    private static final int STEP = Sound.SECOND / 25 * 26, SHORT = Sound.SECOND / 25 * 8;

    private static synchronized byte[] followHere(Dictation to, long job, File file, String how, String languages, String hints, Sound sound) {
        try {
            if (!load(file, how)) return null;
            long model = loaded.get(file.getPath()).handle, fed = 0, worked = 0;
            boolean tiny = kind(how) == Kind.TINY;
            int step = tiny ? SHORT : STEP;
            AtomicBoolean wanted = new AtomicBoolean(true);
            if (!to.stoppable(job, () -> { wanted.set(false); sound.end(); })) return null;
            try {
                if (!(tiny ? Tiny.begin(model, languages, hints) : begin(model, hints.isEmpty() ? new String[0] : hints.split(", ")))) return null;
                while (wanted.get()) {
                    byte[] some = sound.take(step, 2 * STEP);
                    short[] pcm = shorts(ByteBuffer.wrap(some));
                    long began = System.nanoTime();
                    byte[] said = tiny ? Tiny.feed(model, pcm, some.length == 0) : feed(model, pcm, some.length == 0);
                    worked += System.nanoTime() - began;
                    Arrays.fill(pcm, (short) 0);
                    if (said == null) return null;
                    if (some.length == 0) {
                        Times.followed(fed, worked, sound.endedAt());
                        return said;
                    }
                    fed += some.length;
                    to.tell(Dictation.HEARD, job, fed * 1000 / Sound.SECOND, said);
                }
                return null;
            } finally { if (tiny) Tiny.leave(model); else leave(model); }
        } catch (LinkageError | InterruptedException e) { return null; }
    }

    private static byte[] followThere(Context c, Dictation to, long job, File file, String languages, String hints, Sound sound) {
        return there(c, to, job, sound::end, other -> {
            try (ParcelFileDescriptor weights = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)) {
                if (ask(other, BEGIN, in -> { in.writeString(languages); in.writeString(hints); in.writeTypedObject(weights, 0); }) == null) return null;
            }
            StringBuilder all = new StringBuilder();
            long fed = 0, worked = 0;
            for (long least = 2 * Sound.SECOND;;) {
                byte[] some = sound.take((int) least, 8 * Sound.SECOND);
                long began = System.nanoTime();
                byte[] said = ask(other, FEED, in -> in.writeByteArray(some));
                long took = System.nanoTime() - began;
                if (said == null) return null;
                worked += took;
                JSONObject heard = new JSONObject(new String(said, StandardCharsets.UTF_8));
                String text = heard.optString("text");
                if (!text.isEmpty()) all.append(all.length() == 0 ? "" : " ").append(text);
                if (some.length == 0) {
                    Times.followed(fed, worked, sound.endedAt());
                    return Errands.bytes(all.toString());
                }
                fed += some.length;
                least = Math.min(8 * Sound.SECOND, Math.max(Sound.SECOND, 2 * took * Sound.SECOND / 1_000_000_000));
                to.tell(Dictation.HEARD, job, fed * 1000 / Sound.SECOND, all + "\0" + heard.optString("pending"));
            }
        });
    }

    private static native boolean begin(long model, String[] words);
    private static native byte[] feed(long model, short[] sound, boolean last);
    private static native void leave(long model);

    @Override public IBinder onBind(Intent intent) {
        return !Process.isIsolated() ? null : new Binder() {
            @Override protected boolean onTransact(int code, Parcel in, Parcel out, int flags) throws RemoteException {
                if (code == BEGIN || code == FEED) {
                    out.writeByteArray(code == BEGIN ? begin(in.readString(), in.readString(), in.readTypedObject(ParcelFileDescriptor.CREATOR)) : feed(in.createByteArray()));
                    return true;
                }
                if (code != WHOLE) return super.onTransact(code, in, out, flags);
                IBinder progress = in.readStrongBinder();
                String how = in.readString(), languages = in.readString(), hints = in.readString();
                byte[] said = null;
                try (var file = new ParcelFileDescriptor.AutoCloseInputStream(in.readTypedObject(ParcelFileDescriptor.CREATOR));
                     SharedMemory shared = in.readTypedObject(SharedMemory.CREATOR)) {
                    ByteBuffer weights = file.getChannel().map(FileChannel.MapMode.READ_ONLY, 0, file.getChannel().size()), sound = shared.mapReadOnly();
                    if (how.equals("whistle")) {
                        System.loadLibrary("whistle");
                        said = ready(weights) ? whistle(sound, spoken(languages), terms(hints), false) : null;
                    } else {
                        long model = Whisper.load(weights, null);
                        if (model != 0) said = whisper(model, how, languages, hints, sound, 1, percent -> {
                            Parcel none = Parcel.obtain();
                            try { progress.transact(percent, none, null, IBinder.FLAG_ONEWAY); }
                            catch (RemoteException gone) { Process.killProcess(Process.myPid()); }
                            finally { none.recycle(); }
                        });
                    }
                } catch (Exception | LinkageError e) { said = null; }
                out.writeByteArray(said);
                return true;
            }
        };
    }

    private static String spoken(String languages) { return languages.equals("auto") ? null : languages; }
    private static byte[] terms(String hints) { return hints.isEmpty() ? null : hints.replace(", ", "\n").getBytes(StandardCharsets.UTF_8); }

    private ByteBuffer weights;
    private String language;
    private byte[] known;

    private byte[] begin(String languages, String hints, ParcelFileDescriptor file) {
        language = spoken(languages);
        known = terms(hints);
        try (var in = new ParcelFileDescriptor.AutoCloseInputStream(file)) {
            System.loadLibrary("whistle");
            weights = in.getChannel().map(FileChannel.MapMode.READ_ONLY, 0, in.getChannel().size());
            return ready(weights) ? new byte[0] : null;
        } catch (Exception | LinkageError e) { return null; }
    }

    private byte[] feed(byte[] sound) {
        ByteBuffer some = ByteBuffer.allocateDirect(sound.length);
        some.put(sound);
        try { return whistle(some, language, known, true); }
        catch (LinkageError e) { return null; }
    }

    private static native boolean ready(ByteBuffer model);
    private static native byte[] whistle(ByteBuffer sound, String language, byte[] hints, boolean live);

    @Override public void onDestroy() {
        super.onDestroy();
        if (Process.isIsolated()) Process.killProcess(Process.myPid());
    }
}
