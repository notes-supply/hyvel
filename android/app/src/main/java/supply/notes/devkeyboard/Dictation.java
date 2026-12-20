package supply.notes.devkeyboard;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.os.Handler;
import android.os.Looper;
import android.os.PersistableBundle;
import android.os.SystemClock;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.SurroundingText;
import android.widget.Toast;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.util.Arrays;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicReference;

/**
 * The keyboard's side of dictation; the core (crates/core/src/session/voice.rs)
 * decides. It records into the encrypted journal, sends requests, observes the
 * editor for an insertion, copies, and keeps the saved draft in step with the
 * core's. Every effect names the core's ticket and every result returns with
 * it; the core ignores one that is no longer current.
 */
final class Dictation {
    private static final int CONTEXT_CHARS = 64;

    private final KeyboardService svc;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final VoiceRecorder recorder;
    private final VoiceRecoveryFiles files;
    private static final ExecutorService TRANSCRIPTION = Executors.newSingleThreadExecutor(r -> new Thread(r, "hyvel-transcription"));
    private final VoiceClient client;
    private final SecretStore secrets;
    /** The saved draft's id (null: none). Reserved before its files exist. */
    private String draftId;
    /** The snapshot last saved, so an unchanged one is not written again. */
    private String saved = "";

    /** Read from disk, waiting for a field to be restored into. */
    private VoiceRecoveryFiles.Draft pending;
    private boolean loaded, unreadable, recentLoaded, retryDiscard;
    private long recoveryGeneration;
    /** The recording the core asked for (0: none) and its capture once the microphone may open. */
    private long recording;
    private VoiceRecorder.Take take;
    private SpeechWork prepared;
    /** When the recording's audio began (0: the microphone is not open yet). */
    private long since;
    private float shownDb = -120;
    /** The newest loudness from the capture thread; NaN once the main thread took it. */
    private final AtomicReference<Float> newestDb = new AtomicReference<>(Float.NaN);

    Dictation(KeyboardService svc) {
        this.svc = svc;
        recorder = new VoiceRecorder(svc);
        files = VoiceRecoveryFiles.of(svc);
        secrets = new SecretStore(svc);
        client = new VoiceClient(new Natives(), TRANSCRIPTION);
        reload();
    }

    /**
     * Reads the saved transcripts (restored at once) and draft (restored when
     * a safe field opens). Nothing is saved before this finished.
     */
    private void reload() {
        long generation = ++recoveryGeneration;
        pending = null;
        unreadable = false;
        loaded = false;
        retryDiscard = false;
        boolean enabled = svc.voiceEnabled, readRecent = enabled && !recentLoaded;
        VoiceRecoveryFiles.afterDiscard(svc, ok -> {
            VoiceRecoveryFiles.Draft draft = null;
            String list = "[]";
            boolean bad = false;
            if (ok && readRecent) try { list = files.transcripts(); }
            catch (IOException e) { notice("Saved dictations couldn't be read; they were set aside"); }
            if (ok && enabled) try { draft = files.load(System.currentTimeMillis()); }
            catch (IOException e) { bad = true; }
            VoiceRecoveryFiles.Draft found = draft;
            String transcripts = list;
            boolean failed = bad;
            main.post(() -> {
                if (svc.handle() == 0 || generation != recoveryGeneration) return;
                retryDiscard = !ok;
                if (!ok) return;
                if (readRecent) {
                    svc.session("voice_transcripts", "saved", transcripts);
                    recentLoaded = true;
                }
                loaded = true;
                unreadable = failed;
                pending = found;
                restore();
                svc.refreshClipboard();
            });
        });
    }

    void destroy() {
        stopCapture(recording, false);
        client.cancelAll();
    }

    /** The session was replaced: nothing it started continues; its saved draft returns. */
    void reset() {
        destroy();
        draftId = null;
        saved = "";
        recentLoaded = false;
        reload();
    }

    /** No pending or in-flight journal read may outlive the consent change.
     * If startup was interrupted, read the retained transcripts after cleanup. */
    void retireRecovery() {
        draftId = null;
        saved = "";
        if (!svc.voiceEnabled) recentLoaded = false;
        reload();
    }

    // ---- the saved draft -----------------------------------------------------------

    /** Restore the saved draft into the core when a safe field is open. */
    void restore() {
        if (!loaded || pending == null || svc.handle() == 0 || svc.currentEditor == null || svc.privateContext()
                || !snapshot().isEmpty()) return;
        VoiceRecoveryFiles.Draft draft = pending;
        pending = null;
        svc.session("voice_restore", "snapshot", draft.snapshot());
        String restored = snapshot();
        if (restored.isEmpty()) {
            unreadable = true; // kept on disk until an explicit discard
        } else {
            draftId = draft.id();
            saved = restored;
        }
    }

    private String snapshot() { return NativeCore.read("voice_snapshot", "handle", svc.handle()); }

    private String transcripts() { return NativeCore.read("voice_transcripts", "handle", svc.handle()); }

    /**
     * After every effect list while a draft has files: save its snapshot, or
     * delete them once the core retired it. (Transcripts are saved on `voice_save`.)
     */
    void checkpoint() {
        if (!loaded || draftId == null || svc.handle() == 0) return;
        String snapshot = snapshot(), id = draftId;
        if (snapshot.equals(saved)) return;
        saved = snapshot;
        if (snapshot.isEmpty()) draftId = null;
        VoiceRecoveryFiles.IO.execute(() -> {
            try {
                if (snapshot.isEmpty()) files.delete(id);
                else files.checkpoint(id, snapshot);
            } catch (IOException e) {
                notice(snapshot.isEmpty() ? "Saved dictation could not be removed" : "Dictation recovery could not be saved");
            }
        });
    }

    /** The transcripts and draft are written now; the core waits for this before inserting. */
    private void save(long ticket) {
        String list = transcripts(), snapshot = snapshot(), id = draftId;
        if (id != null) saved = snapshot;
        VoiceRecoveryFiles.IO.execute(() -> {
            try {
                files.saveTranscripts(list);
                if (id != null) files.checkpoint(id, snapshot);
                result(ticket, "saved", "");
            } catch (IOException e) {
                result(ticket, "failed", "storage unavailable");
            }
        });
    }

    /**
     * The voice button when no draft exists: false while the saved draft is
     * still loading or cannot be read (the surface then offers to discard it).
     */
    boolean mayStart() {
        boolean idle = svc.lastStatus == null || svc.lastStatus.optString("voice", "idle").equals("idle");
        if (retryDiscard) reload();
        // When voice is off this button opens Settings, even during recovery.
        if (!svc.voiceEnabled || !idle) return true;
        if (loaded && !unreadable) {
            SpeechModel model = svc.localModel;
            if (model == null || model.usable(svc.getNoBackupFilesDir())) return true;
            svc.notice(model.available() ? "Set up " + model.label() + " in Dictation" : "Choose another model for this device");
            svc.openSettings("voice");
            return false;
        }
        if (!loaded) svc.notice("Loading unfinished dictation; try again in a moment");
        else if (svc.panels != null) svc.panels.showUnreadable();
        return false;
    }

    void discardUnreadable() {
        VoiceRecoveryFiles.IO.execute(() -> {
            try {
                files.delete(null);
                main.post(() -> {
                    unreadable = false;
                    pending = null;
                    if (svc.panels != null) svc.panels.dictation(svc.lastDictation);
                    svc.notice("Saved unfinished dictation discarded");
                });
            } catch (IOException e) {
                notice("Saved dictation could not be discarded");
            }
        });
    }

    // ---- effects -------------------------------------------------------------------

    void effect(String op, JSONObject e, boolean applied) throws JSONException {
        long ticket = e.getLong("ticket");
        switch (op) {
            case "voice_record" -> record(ticket, e.getInt("max_seconds") * VoiceSignal.RATE,
                    e.getBoolean("resume"), e.getString("engine"));
            case "voice_pause", "voice_cancel" -> {
                stopCapture(ticket, op.equals("voice_cancel"));
                client.cancel(ticket);
            }
            case "voice_transcribe" -> transcribe(ticket, e.getString("settings"), e.getLong("recording"));
            case "voice_clean" -> clean(ticket, e.getString("settings"), e.getString("text"));
            case "voice_save" -> save(ticket);
            case "voice_insert" -> observe(ticket);
            case "voice_insert_check" -> {
                // IPC acknowledgement, not proof the app shows the text; the transcript stays recent.
                Diagnostics.record(DiagnosticLog.Event.VOICE_INSERT_RESULT, applied ? 1 : 0);
                svc.session("voice_insert_checked", "ticket", ticket, "applied", applied);
            }
            case "copy_transcript" -> copy(ticket, e.getString("text"));
            default -> svc.unknown(op);
        }
    }

    private SpeechWork finishCapture(long ticket, boolean discard) {
        if (ticket == 0 || ticket != recording) return null;
        if (take != null) {
            if (discard) take.cancel(); else take.stop();
        }
        recording = 0;
        take = null;
        SpeechWork work = prepared;
        prepared = null;
        return work;
    }

    private void stopCapture(long ticket, boolean discard) {
        SpeechWork work = finishCapture(ticket, discard);
        if (work != null) work.close();
    }

    private void result(long ticket, String outcome, String text) {
        main.post(() -> {
            if (svc.handle() == 0) return;
            if (!outcome.equals("limit")) stopCapture(ticket, false);
            svc.session("voice_result", "ticket", ticket, "outcome", outcome, "text", text);
            if (outcome.equals("text")) svc.refreshClipboard();
        });
    }

    private void notice(String text) {
        main.post(() -> { if (svc.handle() != 0) svc.notice(text); });
    }

    /** A new journal, or more audio for the saved one, up to `max` samples in all. */
    private void record(long ticket, int max, boolean resume, String engine) {
        if (!resume) {
            Diagnostics.beginVoice(svc);
            draftId = UUID.randomUUID().toString(); // a Discard during the start retires exactly this one
            saved = snapshot();
        }
        String id = draftId, snapshot = saved;
        String context = resume ? null : VoiceContext.capture(svc.currentEditor,
                svc.lastStatus == null ? "prose" : svc.lastStatus.optString("content_profile", "prose"));
        recording = ticket;
        take = null;
        since = 0;
        feedback();

        VoiceRecoveryFiles.IO.execute(() -> {
            int have;
            try {
                if (!resume) files.start(id, snapshot, context, System.currentTimeMillis());
                if (!VoiceRecorder.awaitIdle()) throw new IOException("Microphone is still stopping");
                short[] audio = files.audio(id);
                have = audio.length;
                Arrays.fill(audio, (short) 0);
            } catch (IOException | InterruptedException e) {
                result(ticket, "failed", resume ? "Saved recording could not be read"
                        : "Could not start recoverable dictation; existing data was not overwritten");
                return;
            }
            SpeechWork work = have >= max ? null : OfflineDecoder.prepare(engine,
                    svc.getNoBackupFilesDir(), TRANSCRIPTION, have == 0 ? max : 0);
            main.post(() -> {
                if (recording != ticket || !id.equals(draftId)) {
                    if (work != null) work.close();
                    return;
                }
                if (have >= max) result(ticket, "full", "");
                else {
                    prepared = work;
                    take = recorder.start(ticket, max - have, capture(ticket, id, have, work));
                }
            });
        });
    }

    private VoiceRecorder.Listener capture(long ticket, String id, int have, SpeechWork work) {
        return new VoiceRecorder.Listener() {
            @Override public void ready() {
                if (work != null) work.ready();
                main.post(() -> {
                    if (recording != ticket) return;
                    since = SystemClock.elapsedRealtime() - have * 1000L / VoiceSignal.RATE;
                    feedback();
                });
            }

            @Override public void loudness(float db) {
                if (newestDb.getAndSet(db).isNaN()) main.post(() -> {
                    float newest = newestDb.getAndSet(Float.NaN);
                    if (recording == ticket && !Float.isNaN(newest)) {
                        shownDb = newest;
                        feedback();
                    }
                });
            }

            @Override public void chunk(short[] chunk, int count) throws IOException {
                files.append(id, chunk, count);
                if (work != null) work.append(chunk, count);
            }

            @Override public void ended(String how, String failure) {
                try { files.flush(id); }
                catch (IOException e) { notice("Latest recording could not be saved"); }
                if (how.equals("failed")) Diagnostics.record(DiagnosticLog.Event.RECORDING_FAILED);
                if (!how.equals("stopped")) result(ticket, how, failure == null ? "" : failure);
            }
        };
    }

    void feedback() {
        long seconds = since == 0 ? -1 : (SystemClock.elapsedRealtime() - since) / 1000;
        svc.dictationFeedback(seconds, since == 0 ? -120 : shownDb,
                prepared == null ? 0 : prepared.processedSeconds());
    }

    /** The whole journal, once capture has stopped and saved its end; empty is never sent. */
    private void transcribe(long ticket, String settings, long captureTicket) {
        VoiceClient.Call call = client.open(ticket, finishCapture(captureTicket, false));
        String id = draftId;
        VoiceRecoveryFiles.IO.execute(() -> {
            short[] pcm;
            try {
                if (!VoiceRecorder.awaitIdle()) throw new IOException("Microphone is still stopping");
                pcm = call.prepared == null ? null : call.prepared.recorded(files.finishRecording(id));
                if (pcm == null) pcm = files.audio(id);
            } catch (IOException | InterruptedException e) {
                if (client.retire(call)) result(ticket, "failed", "Saved recording could not be read");
                return;
            }
            if (call.cancelled()) Arrays.fill(pcm, (short) 0);
            else if (pcm.length == 0) {
                if (client.retire(call)) result(ticket, "empty", "");
            }
            else client.send(call, settings, pcm, null, null);
        });
    }

    /** The cleanup of the (already saved) original, with the destination noted at the start. */
    private void clean(long ticket, String settings, String text) {
        VoiceClient.Call call = client.open(ticket);
        String id = draftId;
        VoiceRecoveryFiles.IO.execute(() -> {
            String context = "{}";
            try {
                VoiceRecoveryFiles.Draft draft = files.load(System.currentTimeMillis());
                if (draft != null && draft.id().equals(id)) context = draft.context();
            } catch (IOException e) {
                // the cleanup goes without destination metadata
            }
            client.send(call, settings, null, text, context);
        });
    }


    /** Native bodies and parsing, the Keystore's key, and the result back on the main thread. */
    private final class Natives implements VoiceClient.Env {
        @Override public String local(VoiceClient.Call call, String engine, String language, short[] audio) {
            return OfflineDecoder.transcribe(svc.getApplicationContext(), call, engine, language, audio,
                    percent -> main.post(() -> {
                        if (svc.handle() != 0 && !call.cancelled())
                            svc.session("voice_progress", "ticket", call.ticket, "percent", percent);
                    }));
        }

        @Override public String url(String settings, boolean cleanup) {
            JSONObject u = NativeCore.ask("voice_url", "settings", settings, "cleanup", cleanup);
            if (!u.optBoolean("ok")) throw new IllegalArgumentException(u.optString("error", "internal error"));
            return u.optString("url");
        }

        @Override public String key(String url) {
            for (String path : new String[] {"/audio/transcriptions", "/chat/completions", "/responses"}) {
                if (url.endsWith(path)) return secrets.get(url.substring(0, url.length() - path.length()));
            }
            return null;
        }

        @Override public byte[] body(String settings, String boundary, short[] pcm) {
            return NativeCore.voiceBody(settings, boundary, pcm);
        }

        @Override public byte[] cleanBody(String settings, String text, String context) {
            return NativeCore.voiceCleanBody(settings, text, context);
        }

        @Override public String parse(int status, byte[] body, String original, String context) {
            return NativeCore.voiceParse(status, body, original, context);
        }

        @Override public void deliver(long ticket, boolean ok, String text, long totalMs, boolean cleanup) {
            Diagnostics.voice(svc, cleanup, ok, totalMs);
            result(ticket, ok ? "text" : "failed", text);
        }
    }

    // ---- the editor ----------------------------------------------------------------

    /** Insertion step two: can the current editor take the transcript, and where is it now? */
    private void observe(long ticket) {
        long handle = svc.handle(), field = svc.fieldGeneration;
        EditorInfo target = svc.currentEditor;
        InputConnection ic = svc.getCurrentInputConnection();
        boolean usable = target != null && ic != null && svc.isInputViewShown() && !svc.privateContext() && svc.editorKind != 1;
        // Raw editors are streams: the connection is checked, never read as a document.
        EditorObservation now = !usable ? null : svc.editorKind == 2 ? new EditorObservation(0, 0, null, null) : read(ic);
        // Reads are IPC: no transcript may follow a newly focused field.
        if (handle != svc.handle() || field != svc.fieldGeneration || target != svc.currentEditor || svc.privateContext()) now = null;
        Diagnostics.record(DiagnosticLog.Event.VOICE_INSERT_OBSERVED, svc.editorKind, now != null ? 1 : 0);
        svc.session("voice_insert_observed", "ticket", ticket, "usable", now != null,
                "sel_start", now == null ? -1 : now.selStart, "sel_end", now == null ? -1 : now.selEnd,
                "before", now == null ? null : now.before, "after", now == null ? null : now.after);
    }

    /**
     * The editor as it is now, or null when neither its read nor the
     * selection this field last reported can place the text. A missing read
     * is no password signal; an unknown selection is never permission.
     */
    private EditorObservation read(InputConnection ic) {
        SurroundingText st = ic.getSurroundingText(CONTEXT_CHARS, CONTEXT_CHARS, 0);
        EditorObservation absolute = st == null ? null : EditorObservation.fromSurrounding(st.getText(),
                st.getOffset(), st.getSelectionStart(), st.getSelectionEnd());
        if (absolute != null) return absolute;
        int start = Math.min(svc.lastSelStart, svc.lastSelEnd), end = Math.max(svc.lastSelStart, svc.lastSelEnd);
        if (start < 0) return null;
        // Text without its offset (Android's default) pairs with the reported selection.
        EditorObservation relative = st == null ? null : EditorObservation.fromSurrounding(st.getText(), 0,
                st.getSelectionStart(), st.getSelectionEnd());
        if (relative != null) {
            boolean stale = relative.selEnd - relative.selStart != end - start;
            return stale ? null : new EditorObservation(start, end, relative.before, relative.after);
        }
        CharSequence before = start == end ? ic.getTextBeforeCursor(CONTEXT_CHARS, 0) : null;
        return new EditorObservation(start, end, before == null ? null : before.toString(), null);
    }

    /** Copy, marked as Hyvel's own so clipboard history skips it (it is a recent dictation already); the core closes the draft on success. */
    private void copy(long ticket, String text) {
        boolean copied = false;
        ClipboardManager clipboard = svc.getSystemService(ClipboardManager.class);
        if (!svc.privateContext() && clipboard != null) {
            ClipData clip = ClipData.newPlainText("Hyvel transcript", text);
            PersistableBundle extras = new PersistableBundle();
            extras.putBoolean(KeyboardService.OWN_COPY, true);
            clip.getDescription().setExtras(extras);
            try {
                clipboard.setPrimaryClip(clip);
                copied = true;
            } catch (SecurityException denied) {
                // no text or provider details in logs
            }
        }
        svc.session("voice_copy_result", "ticket", ticket, "success", copied);
        String message = copied ? "Transcript copied. Paste it where you want." : "Transcript could not be copied.";
        svc.notice(message);
        if (!svc.isInputViewShown()) Toast.makeText(svc, message, Toast.LENGTH_LONG).show();
    }
}
