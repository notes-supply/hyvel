package supply.notes.devkeyboard;

import android.content.Context;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.concurrent.Executor;
import java.util.concurrent.atomic.AtomicLong;

import ly.anoma.hex.speech.Parakeet;
import ly.anoma.hex.speech.Whisper;

final class OfflineDecoder implements SpeechWork.Decoder {
    private static final AtomicLong JOBS = new AtomicLong();
    private final long job = JOBS.incrementAndGet();
    private final int threads = Math.min(4, Runtime.getRuntime().availableProcessors());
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
        if (model == null || model == SpeechModel.WHISTLE) return null;
        return new SpeechWork(engine, worker, new OfflineDecoder(model, dir), capacity,
                model == SpeechModel.ENGLISH ? NativeCore::voiceSplit : null);
    }

    static String transcribe(Context app, VoiceClient.Call call, String engine, String language, short[] audio) {
        if (call.cancelled()) return "";
        if (call.prepared != null) return call.prepared.finish(engine, language, audio);
        File dir = app.getNoBackupFilesDir();
        SpeechModel model = SpeechModel.find(engine);
        if (model == null) throw new IllegalArgumentException("Unknown offline model");
        if (model == SpeechModel.WHISTLE) {
            requireModel(model, dir);
            return Whistle.transcribe(app, call, model.file(dir), language, audio, new SpeechHints(dir).available());
        }
        try (OfflineDecoder decoder = new OfflineDecoder(model, dir)) {
            decoder.load();
            if (!call.onAbort(decoder::abort)) return "";
            try { return decoder.decode(language, audio); }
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
                handle = Parakeet.load(path, threads);
            } else {
                handle = Whisper.load(null, path);
                if (handle != 0) Whisper.threadPool(handle, threads, 0L);
            }
            if (handle == 0) throw new IllegalArgumentException("Could not open the speech model");
        } catch (LinkageError e) { throw new IllegalArgumentException("Offline transcription unavailable"); }
    }

    @Override public String decode(String language, short[] pcm) {
        boolean english = model == SpeechModel.ENGLISH;
        byte[] decoded;
        try {
            decoded = english ? Parakeet.decode(handle, pcm, pcm.length, hints, job)
                    : Whisper.decode(handle, model == SpeechModel.SMALL, pcm, pcm.length, threads,
                            language.replace('_', ','), false,
                            hints.length == 0 ? null : String.join(", ", hints) + ".", job);
        } catch (LinkageError e) { throw new IllegalArgumentException("Offline transcription unavailable"); }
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
