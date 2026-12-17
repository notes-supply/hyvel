package supply.notes.devkeyboard;

/** Read-only measurements of 16-bit microphone audio. */
final class VoiceSignal {
    static final int RATE = 16000;

    /** Ignore a flat signal with any DC offset, including the -8..7
     * dither measured on Android 16 with a muted mic. A quiet phrase
     * after a long pause still counts. This does not classify speech. */
    static boolean hasSignal(short[] pcm) {
        int low = Short.MAX_VALUE, high = Short.MIN_VALUE;
        for (short sample : pcm) {
            low = Math.min(low, sample);
            high = Math.max(high, sample);
            if (high - low > 16) return true;
        }
        return false;
    }

    /** RMS of `count` samples (DC removed) in dBFS, -120 for silence. */
    static float loudness(short[] pcm, int count) {
        if (count < 0 || count > pcm.length) throw new IllegalArgumentException("Invalid audio window");
        if (count == 0) return -120;
        double mean = 0, energy = 0;
        for (int i = 0; i < count; i++) mean += pcm[i];
        mean /= count;
        for (int i = 0; i < count; i++) {
            double v = (pcm[i] - mean) / 32768.0;
            energy += v * v;
        }
        return energy <= 0 ? -120 : (float) Math.max(-120, 10 * Math.log10(energy / count));
    }
}
