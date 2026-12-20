package supply.notes.devkeyboard;

import android.app.Service;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;
import android.os.ResultReceiver;
import android.os.SharedMemory;
import android.system.ErrnoException;
import android.system.OsConstants;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/** Cactus has no cancel or free operation. Each binding owns one isolated process. */
public final class Whistle extends Service {
    static boolean supported() {
        // The device's supported ABI list can include translated ARM apps on x86.
        String arch = System.getProperty("os.arch");
        return Process.is64Bit() && ("aarch64".equals(arch) || "arm64".equals(arch));
    }

    private static final class Request extends ResultReceiver implements ServiceConnection {
        final CompletableFuture<IBinder> connected = new CompletableFuture<>();
        final CompletableFuture<String> result = new CompletableFuture<>();

        Request() { super(null); }

        void stop() {
            connected.complete(null);
            result.complete(null);
        }

        @Override public void onServiceConnected(ComponentName name, IBinder service) { connected.complete(service); }
        @Override public void onServiceDisconnected(ComponentName name) { stop(); }
        @Override public void onBindingDied(ComponentName name) { stop(); }
        @Override public void onNullBinding(ComponentName name) { stop(); }
        @Override protected void onReceiveResult(int code, Bundle data) {
            result.complete(data == null ? null : data.getString("text"));
        }
    }

    /** Runs on the existing voice worker. Cancellation only wakes it, even during native decode. */
    static String transcribe(Context app, VoiceClient.Call call, File model, String language, short[] pcm, String[] hints) {
        if (call.cancelled()) return "";
        if (!supported()) throw new IllegalArgumentException("Whistle requires ARM64");
        Request request = new Request();
        if (!call.onAbort(request::stop)) return "";
        try {
            String instance = UUID.randomUUID().toString().replace("-", "");
            boolean bound = app.bindIsolatedService(new Intent(app, Whistle.class), BIND_AUTO_CREATE,
                    instance, Runnable::run, request);
            try {
                if (!bound) throw new IOException();
                IBinder service = request.connected.get(10, TimeUnit.SECONDS);
                if (call.cancelled()) return "";
                if (service == null) throw new IOException();
                send(service, request, model, language, pcm, hints);
                String text = request.result.get(60, TimeUnit.SECONDS);
                if (call.cancelled()) return "";
                if (text == null) throw new IOException();
                return text;
            } finally { app.unbindService(request); }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } catch (Exception e) {
            // VoiceClient displays IllegalArgumentException messages. Keep platform errors private.
        } finally { call.onAbort(null); }
        if (call.cancelled()) return "";
        throw new IllegalArgumentException("Offline transcription failed");
    }

    private static void send(IBinder service, Request request, File model, String language, short[] pcm, String[] hints)
            throws IOException, ErrnoException, RemoteException {
        try (ParcelFileDescriptor file = ParcelFileDescriptor.open(model, ParcelFileDescriptor.MODE_READ_ONLY);
             SharedMemory audio = SharedMemory.create(null, pcm.length * Short.BYTES)) {
            ByteBuffer buffer = audio.mapReadWrite();
            try { buffer.order(ByteOrder.nativeOrder()).asShortBuffer().put(pcm); }
            finally { SharedMemory.unmap(buffer); }
            if (!audio.setProtect(OsConstants.PROT_READ)) throw new IOException();
            Parcel data = Parcel.obtain();
            try {
                data.writeTypedObject(request, 0);
                data.writeTypedObject(file, 0);
                data.writeTypedObject(audio, 0);
                data.writeString("auto".equals(language) ? null : language);
                data.writeByteArray(hints.length == 0 ? null : String.join("\n", hints).getBytes(StandardCharsets.UTF_8));
                if (request.result.isDone()) return;
                if (!service.transact(IBinder.FIRST_CALL_TRANSACTION, data, null, IBinder.FLAG_ONEWAY))
                    throw new IOException();
            } finally { data.recycle(); }
        }
    }

    @Override public IBinder onBind(Intent intent) {
        if (!Process.isIsolated()) return null;
        return new Binder() {
            // A one-way call runs on a Binder worker. The service main thread remains free to exit.
            @Override protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
                if (code != FIRST_CALL_TRANSACTION) return super.onTransact(code, data, reply, flags);
                ResultReceiver receiver = data.readTypedObject(ResultReceiver.CREATOR);
                Bundle result = new Bundle();
                ParcelFileDescriptor weights = data.readTypedObject(ParcelFileDescriptor.CREATOR);
                try (var file = new ParcelFileDescriptor.AutoCloseInputStream(weights);
                     SharedMemory audio = data.readTypedObject(SharedMemory.CREATOR)) {
                    System.loadLibrary("whistle");
                    FileChannel channel = file.getChannel();
                    ByteBuffer model = channel.map(FileChannel.MapMode.READ_ONLY, 0, channel.size());
                    ByteBuffer pcm = audio.mapReadOnly();
                    try { result.putString("text", transcript(decode(model, pcm, data.readString(), data.createByteArray()))); }
                    finally { SharedMemory.unmap(pcm); }
                } catch (Exception | LinkageError e) {
                    // An empty result bundle reports failure without returning diagnostic text.
                }
                receiver.send(0, result);
                return true;
            }
        };
    }

    static String transcript(byte[] json) throws JSONException {
        if (json == null) return null;
        Object text = new JSONObject(new String(json, StandardCharsets.UTF_8)).opt("text");
        // Stay below 64 KiB on Binder even for the core's 16,000 supplementary characters.
        return text instanceof String s && s.length() <= 32_000 ? s.trim() : null;
    }

    @Override public void onDestroy() {
        super.onDestroy();
        if (Process.isIsolated()) Process.killProcess(Process.myPid());
    }

    private static native byte[] decode(ByteBuffer model, ByteBuffer pcm, String language, byte[] hints);
}
