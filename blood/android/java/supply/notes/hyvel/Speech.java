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
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.function.IntConsumer;
import java.util.stream.Collectors;

import ly.anoma.hex.speech.Parakeet;
import ly.anoma.hex.speech.Whisper;

/**
 * Runs a model on the phone. Hyvel's own Whisper and Parakeet run here, and two at most stay loaded until `rest`. Whistle, and a file
 * a person chose, run in a process of their own that can reach nothing: that is what the service is for.
 */
public final class Speech extends Service {
    private static final int THREADS = Math.min(4, Runtime.getRuntime().availableProcessors());
    private record Model(boolean parakeet, long handle) {}
    /** By their files' paths. */
    private static final Map<String, Model> loaded = new HashMap<>();

    /** Whether this chip multiplies many small numbers at once. It hears several times as fast then: `speech/pick.cpp` asks the same. */
    static boolean quick = quick();

    private static boolean quick() {
        try (var about = Files.lines(new File("/proc/cpuinfo").toPath())) {
            var cores = about.filter(l -> l.startsWith("Features")).map(l -> List.of(l.split("[\\s:]+"))).collect(Collectors.toList());
            return !cores.isEmpty() && cores.stream().allMatch(c -> c.containsAll(List.of("asimddp", "fphp", "asimdhp")));
        } catch (IOException | UncheckedIOException e) { return false; }
    }

    /** On the worker. Null when it failed. `how` is as in `wire.blood`. */
    static byte[] decode(Context c, Dictation to, long job, File file, String how, String languages, String hints, byte[] sound) {
        return apart(how) ? apart(c, to, job, file, how, languages, hints, sound) : here(to, job, file, how, languages, hints, sound);
    }

    private static boolean apart(String how) { return how.equals("whistle") || how.startsWith("own "); }

    private static synchronized byte[] here(Dictation to, long job, File file, String how, String languages, String hints, byte[] sound) {
        try {
            if (!load(file, how)) return null;
            Model model = loaded.get(file.getPath());
            if (to != null && !to.stoppable(job, () -> { if (model.parakeet) Parakeet.abort(job); else Whisper.abort(job); })) return null;
            if (!model.parakeet) return whisper(model.handle, how, languages, hints, ByteBuffer.wrap(sound), job, percent -> { if (to != null) to.tell(Dictation.PROGRESS, job, percent, ""); });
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
        boolean parakeet = how.equals("parakeet");
        long handle;
        try { handle = parakeet ? Parakeet.load(file.getPath(), THREADS) : Whisper.load(null, file.getPath()); }
        catch (LinkageError e) { return false; }
        if (handle == 0) return false;
        loaded.put(file.getPath(), new Model(parakeet, handle));
        if (!parakeet) Whisper.threadPool(handle, THREADS, 0);
        return true;
    }

    /** Lets them go. */
    static synchronized void rest() {
        for (Model m : loaded.values()) if (m.parakeet) Parakeet.free(m.handle); else Whisper.free(m.handle);
        loaded.clear();
    }

    /** Whether a model that just arrived hears on this phone: it listens to a second of silence. One a person chose is tried where it can do no harm. */
    static boolean works(Context c, File file, String how) {
        byte[] silence = new byte[32000];
        if (apart(how)) return apart(c, null, 0, file, how, "en", "", silence) != null;
        boolean works = here(null, -1, file, how, "en", "", silence) != null;
        rest();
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

    /** In the other process, which ends when this lets go of it: at the end, or when the job is given up. */
    private static byte[] apart(Context c, Dictation to, long job, File file, String how, String languages, String hints, byte[] sound) {
        CompletableFuture<IBinder> there = new CompletableFuture<>();
        ServiceConnection line = new ServiceConnection() {
            @Override public void onServiceConnected(ComponentName n, IBinder b) { there.complete(b); }
            @Override public void onServiceDisconnected(ComponentName n) { there.complete(null); }
            @Override public void onNullBinding(ComponentName n) { there.complete(null); }
        };
        // Android holds on to a connection that it refused, too, until it is told to let go.
        java.util.concurrent.atomic.AtomicBoolean bound = new java.util.concurrent.atomic.AtomicBoolean(true);
        Runnable stop = () -> {
            there.complete(null);
            if (bound.getAndSet(false)) c.unbindService(line);
        };
        Parcel in = Parcel.obtain(), out = Parcel.obtain();
        if (!c.bindIsolatedService(new Intent(c, Speech.class), BIND_AUTO_CREATE, UUID.randomUUID().toString().replace("-", ""), Runnable::run, line)) there.complete(null);
        try (ParcelFileDescriptor weights = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
             SharedMemory shared = SharedMemory.create(null, sound.length)) {
            if (to != null && !to.stoppable(job, stop)) return null;
            IBinder other = there.get(10, TimeUnit.SECONDS);
            if (other == null) return null;
            ByteBuffer map = shared.mapReadWrite();
            map.put(sound);
            SharedMemory.unmap(map);
            shared.setProtect(OsConstants.PROT_READ);
            in.writeStrongBinder(new Binder() {
                @Override protected boolean onTransact(int percent, Parcel a, Parcel b, int flags) {
                    if (to != null) to.tell(Dictation.PROGRESS, job, percent, "");
                    return true;
                }
            });
            for (String s : new String[] {how, languages, hints}) in.writeString(s);
            in.writeTypedObject(weights, 0);
            in.writeTypedObject(shared, 0);
            byte[] said = other.transact(1, in, out, 0) ? out.createByteArray() : null;
            return said != null && said.length <= 1 << 16 ? said : null;
        } catch (Exception e) { return null; // Whatever it did, it did over there.
        } finally {
            stop.run();
            in.recycle();
            out.recycle();
        }
    }

    @Override public IBinder onBind(Intent intent) {
        return !Process.isIsolated() ? null : new Binder() {
            @Override protected boolean onTransact(int code, Parcel in, Parcel out, int flags) throws RemoteException {
                if (code != 1) return super.onTransact(code, in, out, flags);
                IBinder progress = in.readStrongBinder();
                String how = in.readString(), languages = in.readString(), hints = in.readString();
                byte[] said = null;
                try (var file = new ParcelFileDescriptor.AutoCloseInputStream(in.readTypedObject(ParcelFileDescriptor.CREATOR));
                     SharedMemory shared = in.readTypedObject(SharedMemory.CREATOR)) {
                    ByteBuffer weights = file.getChannel().map(FileChannel.MapMode.READ_ONLY, 0, file.getChannel().size()), sound = shared.mapReadOnly();
                    if (how.equals("whistle")) {
                        System.loadLibrary("whistle");
                        said = whistle(weights, sound, languages.equals("auto") ? null : languages, hints.isEmpty() ? null : hints.replace(", ", "\n").getBytes(StandardCharsets.UTF_8));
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

    private static native byte[] whistle(ByteBuffer model, ByteBuffer sound, String language, byte[] hints);

    @Override public void onDestroy() {
        super.onDestroy();
        if (Process.isIsolated()) Process.killProcess(Process.myPid());
    }
}
