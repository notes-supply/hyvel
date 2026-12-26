package supply.notes.hyvel;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioRecord;
import android.media.AudioRecordingConfiguration;
import android.media.MediaRecorder;

import java.io.IOException;
import java.util.Arrays;

/** One opening of the microphone: 16 kHz, 16 bits, one channel. Each step of 40 ms is told, each second is kept. */
final class Mic extends Thread {
    private static final int RATE = 16000, STEP = RATE / 25 * 2;
    private final Context context;
    private final Dictation to;
    private final long job;
    private int files;
    private volatile AudioRecord in;

    Mic(Context context, Dictation to, long job, int files) {
        super("hyvel-mic");
        this.context = context;
        this.to = to;
        this.job = job;
        this.files = files;
    }

    /** Ends a read that is stuck. Android then waits until the microphone's own thread has let go, which takes a frame or several. */
    void halt() {
        AudioRecord open = in;
        try { if (open != null) open.stop(); }
        catch (IllegalStateException e) { /* It isn't open yet, or not any more. */ }
    }

    static String name(int n) { return String.format(java.util.Locale.ROOT, "sound-%05d", n); }

    @Override public void run() {
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            to.tell(Dictation.FAILED, job, 0, "Hyvel may not use the microphone");
            return;
        }
        AudioManager audio = context.getSystemService(AudioManager.class);
        AudioFocusRequest focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANT)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()).build();
        audio.requestAudioFocus(focus);
        byte[] second = new byte[25 * STEP];
        int filled = 0;
        try {
            int least = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
            in = new AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, RATE, AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT, Math.max(least, RATE));
            in.startRecording();
            to.tell(Dictation.OPEN, job, to.kept(), "");
            for (int n = 0; to.recording == job; n++) {
                // Another app's call doesn't fail this recording; it fills it with silence.
                AudioRecordingConfiguration now = n % 12 == 0 ? in.getActiveRecordingConfiguration() : null;
                if (now != null && now.isClientSilenced()) {
                    to.tell(Dictation.SILENCED, job, 0, "");
                    break;
                }
                byte[] step = new byte[STEP];
                for (int got = 0, r; got < STEP; got += r) if ((r = in.read(step, got, STEP - got)) <= 0) throw new IllegalStateException();
                System.arraycopy(step, 0, second, filled, STEP);
                filled += STEP;
                if (filled == second.length) {
                    to.vault.write(name(files++), "", second, filled);
                    filled = 0;
                }
                to.tell(Dictation.SOUND, job, 0, step);
            }
        } catch (IOException e) {
            to.tell(Dictation.FAILED, job, 0, "Recording paused: recovery storage unavailable");
        } catch (RuntimeException e) {
            to.tell(Dictation.FAILED, job, 0, "Microphone unavailable");
        } finally {
            if (in != null) in.release();
            audio.abandonAudioFocusRequest(focus);
            try { if (filled > 0) to.vault.write(name(files), "", second, filled); }
            catch (IOException e) { to.keys.sayLater("Latest recording could not be saved"); }
            Arrays.fill(second, (byte) 0);
        }
    }
}
