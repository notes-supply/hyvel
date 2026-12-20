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

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.function.IntConsumer;

public final class IsolatedSpeech extends Service {
    private static final class Request extends ResultReceiver implements ServiceConnection {
        final CompletableFuture<IBinder> connected = new CompletableFuture<>();
        final CompletableFuture<String> result = new CompletableFuture<>();

        private final IntConsumer progress;

        Request(IntConsumer progress) {
            super(null);
            this.progress = progress;
        }

        void stop() {
            connected.complete(null);
            result.complete(null);
        }

        @Override public void onServiceConnected(ComponentName name, IBinder service) { connected.complete(service); }
        @Override public void onServiceDisconnected(ComponentName name) { stop(); }
        @Override public void onBindingDied(ComponentName name) { stop(); }
        @Override public void onNullBinding(ComponentName name) { stop(); }
        @Override protected void onReceiveResult(int code, Bundle data) {
            if (code == 0) result.complete(data == null ? null : data.getString("text"));
            else if (progress != null && !result.isDone() && code > 0 && code < 100) progress.accept(code);
        }
    }

    private static final int CHECK = IBinder.FIRST_CALL_TRANSACTION;
    private static final int WHISPER = CHECK + 1;
    private static final int WHISTLE = CHECK + 2;

    interface Cancellation { boolean register(Runnable action); }

    static boolean check(Context app, SpeechModel.Download job, File file) {
        return run(app, job::onCancel, file, CHECK, null, null) != null;
    }

    static String transcribe(Context app, VoiceClient.Call call, SpeechModel model, File file,
                             String language, short[] pcm, String[] hints, IntConsumer progress) {
        if (call.cancelled()) return "";
        boolean whistle = model == SpeechModel.WHISTLE;
        if (whistle && !Whistle.supported()) throw new IllegalArgumentException("Whistle requires ARM64");
        Input input = new Input(model.englishOnly() ? "en" : language, pcm, hints, !whistle && model.custom().small());
        String text = run(app, call::onAbort, file, whistle ? WHISTLE : WHISPER, input, progress);
        if (call.cancelled()) return "";
        if (text == null) throw new IllegalArgumentException("Offline transcription failed");
        return text;
    }

    private record Input(String language, short[] pcm, String[] hints, boolean small) {}

    private static String run(Context app, Cancellation cancel, File file, int operation, Input input,
                              IntConsumer progress) {
        Request request = new Request(progress);
        if (!cancel.register(request::stop)) return null;
        try {
            String instance = UUID.randomUUID().toString().replace("-", "");
            boolean bound = app.bindIsolatedService(new Intent(app, IsolatedSpeech.class), BIND_AUTO_CREATE,
                    instance, Runnable::run, request);
            try {
                if (!bound) return null;
                IBinder service = request.connected.get(10, TimeUnit.SECONDS);
                if (service == null || request.result.isDone()) return null;
                send(service, request, file, operation, input);
                return operation == CHECK ? request.result.get(60, TimeUnit.SECONDS) : request.result.get();
            } finally { app.unbindService(request); }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return null;
        } catch (Exception e) {
            return null;
        } finally { cancel.register(null); }
    }

    private static void send(IBinder service, Request request, File model, int operation, Input input)
            throws IOException, ErrnoException, RemoteException {
        try (ParcelFileDescriptor file = ParcelFileDescriptor.open(model, ParcelFileDescriptor.MODE_READ_ONLY);
             SharedMemory audio = input == null ? null : SharedMemory.create(null, input.pcm.length * Short.BYTES)) {
            Parcel data = Parcel.obtain();
            try {
                data.writeTypedObject(request, 0);
                data.writeTypedObject(file, 0);
                if (audio != null) {
                    ByteBuffer buffer = audio.mapReadWrite();
                    try { buffer.order(ByteOrder.nativeOrder()).asShortBuffer().put(input.pcm); }
                    finally { SharedMemory.unmap(buffer); }
                    if (!audio.setProtect(OsConstants.PROT_READ)) throw new IOException();
                    data.writeTypedObject(audio, 0);
                    data.writeString(input.language);
                    data.writeStringArray(input.hints);
                    data.writeBoolean(input.small);
                }
                if (!request.result.isDone() && !service.transact(operation, data, null, IBinder.FLAG_ONEWAY))
                    throw new IOException();
            } finally { data.recycle(); }
        }
    }

    @Override public IBinder onBind(Intent intent) {
        if (!Process.isIsolated()) return null;
        return new Binder() {
            @Override protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
                if (code != CHECK && code != WHISPER && code != WHISTLE) return super.onTransact(code, data, reply, flags);
                ResultReceiver receiver = data.readTypedObject(ResultReceiver.CREATOR);
                Bundle result = new Bundle();
                ParcelFileDescriptor weights = data.readTypedObject(ParcelFileDescriptor.CREATOR);
                try (var file = new ParcelFileDescriptor.AutoCloseInputStream(weights);
                     SharedMemory audio = code == CHECK ? null : data.readTypedObject(SharedMemory.CREATOR)) {
                    FileChannel channel = file.getChannel();
                    ByteBuffer model = channel.map(FileChannel.MapMode.READ_ONLY, 0, channel.size());
                    String text = runModel(code, model, audio, data, percent -> receiver.send(percent, null));
                    if (text != null && text.length() <= 32_000) result.putString("text", text);
                } catch (Exception | LinkageError e) {
                    result.clear();
                }
                receiver.send(0, result);
                return true;
            }
        };
    }

    private static String runModel(int code, ByteBuffer model, SharedMemory audio, Parcel data,
                                   IntConsumer progress) throws Exception {
        if (code == CHECK) return OfflineDecoder.readable(model) ? "" : null;
        ByteBuffer pcm = audio.mapReadOnly();
        try {
            String language = data.readString();
            String[] hints = data.createStringArray();
            if (code == WHISTLE) return Whistle.run(model, pcm, language, hints);
            return OfflineDecoder.transcribeWhisper(model, pcm, data.readBoolean(), language, hints, progress);
        } finally { SharedMemory.unmap(pcm); }
    }

    @Override public void onDestroy() {
        super.onDestroy();
        if (Process.isIsolated()) Process.killProcess(Process.myPid());
    }
}
