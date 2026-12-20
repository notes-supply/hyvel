package supply.notes.devkeyboard;

import android.content.Context;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.concurrent.Executor;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.IntConsumer;

import ly.anoma.hex.speech.Parakeet;
import ly.anoma.hex.speech.Whisper;

final class OfflineDecoder implements SpeechWork.Decoder {
    private static final AtomicLong JOBS = new AtomicLong();
    private final long job = JOBS.incrementAndGet();
    private static final int THREADS = Math.min(4, Runtime.getRuntime().availableProcessors());
    private final SpeechModel model;
    private final File dir;
    private volatile long handle;
    private String[] hints;

    private OfflineDecoder(SpeechModel model, File dir) {
        this.model = model;
        this.dir = dir;
    }

    static SpeechWork prepare(String engine, File dir, Executor worker, int capacity) {
        SpeechModel model = SpeechModel.find(engine);
        if (model == null || model == SpeechModel.WHISTLE || model.custom() != null) return null;
        return new SpeechWork(engine, worker, new OfflineDecoder(model, dir), capacity,
                model == SpeechModel.ENGLISH ? NativeCore::voiceSplit : null);
    }

    static String transcribe(Context app, VoiceClient.Call call, String engine, String language, short[] audio,
                             IntConsumer progress) {
        if (call.cancelled()) return "";
        if (call.prepared != null) return call.prepared.finish(engine, language, audio, progress);
        File dir = app.getNoBackupFilesDir();
        SpeechModel model = SpeechModel.find(engine);
        if (model == null) throw new IllegalArgumentException("Unknown offline model");
        if (model == SpeechModel.WHISTLE || model.custom() != null) {
            requireModel(model, dir);
            return IsolatedSpeech.transcribe(app, call, model, model.file(dir), language, audio,
                    new SpeechHints(dir).available(), progress);
        }
        try (OfflineDecoder decoder = new OfflineDecoder(model, dir)) {
            decoder.load();
            if (!call.onAbort(decoder::abort)) return "";
            try { return decoder.decode(language, audio, progress); }
            finally { call.onAbort(null); }
        }
    }

    private static void requireModel(SpeechModel model, File dir) {
        if (!model.ready(dir)) throw new IllegalArgumentException("Set up " + model.label() + " in Dictation");
    }

    @Override public void load() {
        if (handle != 0) return;
        requireModel(model, dir);
        hints = new SpeechHints(dir).available();
        String path = model.file(dir).getPath();
        try {
            if (model == SpeechModel.ENGLISH) {
                handle = Parakeet.load(path, THREADS);
            } else {
                handle = Whisper.load(null, path);
                if (handle != 0) Whisper.threadPool(handle, THREADS, 0L);
            }
            if (handle == 0) throw new IllegalArgumentException("Could not open the speech model");
        } catch (LinkageError e) { throw new IllegalArgumentException("Offline transcription unavailable"); }
    }

    static boolean readable(ByteBuffer weights) {
        long ctx = Whisper.load(weights, null);
        if (ctx == 0) return false;
        Whisper.free(ctx);
        return true;
    }

    static String transcribeWhisper(ByteBuffer weights, ByteBuffer audio, boolean small, String language,
                                     String[] hints, IntConsumer progress) {
        long ctx = Whisper.load(weights, null);
        if (ctx == 0) return null;
        try {
            Whisper.threadPool(ctx, THREADS, 0L);
            short[] pcm = new short[audio.remaining() / Short.BYTES];
            audio.order(ByteOrder.nativeOrder()).asShortBuffer().get(pcm);
            try { return text(whisper(ctx, small, pcm, language, hints, JOBS.incrementAndGet(), progress), false); }
            finally { Arrays.fill(pcm, (short) 0); }
        } finally { Whisper.free(ctx); }
    }

    private static byte[] whisper(long ctx, boolean small, short[] pcm, String language, String[] hints,
                                  long job, IntConsumer progress) {
        return Whisper.decode(ctx, small, pcm, pcm.length, THREADS, language.replace('_', ','), false,
                hints.length == 0 ? null : String.join(", ", hints) + ".", job, progress);
    }

    @Override public String decode(String language, short[] pcm, IntConsumer progress) {
        boolean english = model == SpeechModel.ENGLISH;
        byte[] decoded;
        try {
            decoded = english ? Parakeet.decode(handle, pcm, pcm.length, hints, job)
                    : whisper(handle, model == SpeechModel.SMALL, pcm, language, hints, job, progress);
        } catch (LinkageError e) { throw new IllegalArgumentException("Offline transcription unavailable"); }
        return text(decoded, english);
    }

    private static String text(byte[] decoded, boolean english) {
        if (decoded == null) throw new IllegalArgumentException("Offline transcription failed");
        try {
            int end = decoded.length;
            if (english) for (int i = 0; i < end; i++) if (decoded[i] == '\n') end = i;
            return new String(decoded, 0, end, StandardCharsets.UTF_8).trim();
        } finally { Arrays.fill(decoded, (byte) 0); }
    }

    @Override public void abort() {
        if (handle == 0) return;
        if (model == SpeechModel.ENGLISH) Parakeet.abort(job); else Whisper.abort(job);
    }

    @Override public void close() {
        if (handle == 0) return;
        if (model == SpeechModel.ENGLISH) Parakeet.free(handle); else Whisper.free(handle);
        handle = 0;
        hints = null;
    }
}
