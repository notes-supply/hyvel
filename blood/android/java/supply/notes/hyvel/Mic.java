package supply.notes.hyvel;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioFocusRequest;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioPlaybackConfiguration;
import android.media.AudioRecord;
import android.media.AudioRecordingConfiguration;
import android.media.MediaRecorder.AudioSource;
import android.os.Build;

import java.io.IOException;
import java.util.Arrays;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** One opening of the microphone: 16 kHz, 16 bits, one channel. Each step of 40 ms is told, each second is kept. */
final class Mic extends Thread {
    private static final int RATE = 16000, STEP = RATE / 25 * 2;
    private final Context context;
    private final AudioManager audio;
    final Dictation to;
    private final long job;
    private final Sound sound;
    private int files;
    private volatile AudioRecord in;
    private boolean took;

    Mic(Context context, Dictation to, long job, int files, Sound sound) {
        super("hyvel-mic");
        this.context = context;
        audio = context.getSystemService(AudioManager.class);
        this.to = to;
        this.job = job;
        this.files = files;
        this.sound = sound;
    }

    /** Ends a read that is stuck. Android then waits until the microphone's own thread has let go, which takes a frame or several. */
    void halt() {
        AudioRecord open = in;
        try { if (open != null) open.stop(); }
        catch (IllegalStateException e) { /* It isn't open yet, or not any more. */ }
    }

    private void open(int source) {
        if (in != null) in.release();
        int least = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT);
        in = new AudioRecord(source, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, Math.max(least, RATE));
        in.startRecording();
    }

    /**
     * In a call Android lets only the app that asked for the phone's mode last hear. It notices who that is when the mode changes, so this goes
     * through ringing, the one other mode that an app may ask for. False if the system has the mode, as in a phone call: then nothing changes.
     */
    private boolean take() throws IOException {
        took = true;
        // Whoever has the mode also says where the call is heard. Android 12 keeps a call on its Bluetooth headset by itself, and could drop it there
        // when this lets go of it.
        AudioDeviceInfo at = audio.getCommunicationDevice();
        if (at != null && (Build.VERSION.SDK_INT >= 33 || at.getType() != AudioDeviceInfo.TYPE_BLUETOOTH_SCO))
            try { audio.setCommunicationDevice(at); } catch (IllegalArgumentException e) { /* It was unplugged just now, or can't be chosen. */ }
        if (!become(audio, AudioManager.MODE_RINGTONE) || audio.getMode() != AudioManager.MODE_RINGTONE) return false;
        to.vault.file("call").createNewFile();
        become(audio, AudioManager.MODE_IN_COMMUNICATION);
        return true;
    }

    /** The call is its own app's again. Had this process ended first, Android would give back the microphone but not where the call is heard. */
    static void give(AudioManager audio, Vault vault) {
        if (audio.getMode() == AudioManager.MODE_IN_COMMUNICATION) become(audio, AudioManager.MODE_RINGTONE);
        become(audio, AudioManager.MODE_NORMAL);
        audio.clearCommunicationDevice();
        vault.file("call").delete();
    }

    /**
     * Asks for a mode and, if that changes the phone's, waits until it has. Of two requests at once Android sees only the last. False if it never came.
     */
    private static boolean become(AudioManager audio, int mode) {
        CountDownLatch changed = new CountDownLatch(1);
        int was = audio.getMode();
        // Word of the change before this one may only come now.
        AudioManager.OnModeChangedListener see = m -> { if (m != was) changed.countDown(); };
        audio.addOnModeChangedListener(Runnable::run, see);
        audio.setMode(mode);
        try { return audio.getMode() == was || changed.await(1500, TimeUnit.MILLISECONDS); }
        catch (InterruptedException e) { Thread.currentThread().interrupt(); return false; }
        finally { audio.removeOnModeChangedListener(see); }
    }

    /** Whether something plays, other than the clicks of buttons. */
    private boolean plays() {
        for (AudioPlaybackConfiguration c : audio.getActivePlaybackConfigurations())
            if (c.getAudioAttributes().getUsage() != AudioAttributes.USAGE_ASSISTANCE_SONIFICATION) return true;
        return false;
    }

    static String name(int n) { return String.format(java.util.Locale.ROOT, "sound-%05d", n); }

    @Override public void run() {
        try { capture(); }
        finally { to.tell(18, job, 0, ""); }
    }

    private void capture() {
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            sound.stop();
            to.tell(Dictation.FAILED, job, 0, "Hyvel may not use the microphone");
            return;
        }
        AudioFocusRequest focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANT)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()).build();
        audio.requestAudioFocus(focus);
        byte[] second = new byte[25 * STEP];
        int filled = 0, mode = audio.getMode(), beside = 0, silenced = -1;
        String failure = null;
        try {
            // In a call, as calls do: no other app hears it, and what the phone itself plays is taken out. A quiet room is clearer as it is.
            open(mode == AudioManager.MODE_IN_COMMUNICATION ? AudioSource.VOICE_COMMUNICATION : AudioSource.VOICE_RECOGNITION);
            for (int n = 0; to.recording == job; n++) {
                byte[] step = new byte[STEP];
                for (int got = 0, r; got < STEP; got += r) if ((r = in.read(step, got, STEP - got)) <= 0) throw new IllegalStateException();
                if (n % 12 == 0) {
                    // Another app's recording doesn't fail this one; it fills it with silence.
                    AudioRecordingConfiguration now = in.getActiveRecordingConfiguration();
                    if (now != null && now.isClientSilenced() && (took || mode != AudioManager.MODE_IN_COMMUNICATION || !take())) {
                        silenced = audio.getMode();
                        break;
                    }
                    // What stops for a dictation has done so by the second look. A game or a stream goes on.
                    beside = in.getAudioSource() == AudioSource.VOICE_RECOGNITION && plays() ? beside + 1 : 0;
                    if (beside == 2) open(AudioSource.VOICE_COMMUNICATION);
                }
                if (n == 0) to.tell(Dictation.OPEN, job, to.kept(), "");
                System.arraycopy(step, 0, second, filled, STEP);
                filled += STEP;
                if (filled == second.length) {
                    to.vault.write(name(files++), "", second, filled);
                    filled = 0;
                }
                sound.add(step);
                to.tell(Dictation.SOUND, job, 0, step);
            }
        } catch (IOException e) {
            failure = "Recording paused: recovery storage unavailable";
        } catch (RuntimeException e) {
            failure = "Microphone unavailable";
        } finally {
            sound.stop();
            if (in != null) in.release();
            if (took) give(audio, to.vault);
            audio.abandonAudioFocusRequest(focus);
            if (silenced >= 0) to.tell(Dictation.SILENCED, job, silenced, "");
            if (failure != null) to.tell(Dictation.FAILED, job, 0, failure);
            try { if (filled > 0) to.vault.write(name(files), "", second, filled); }
            catch (IOException e) { to.keys.sayLater("Latest recording could not be saved"); }
            Arrays.fill(second, (byte) 0);
        }
    }
}
