package ly.anoma.hex.speech;

import java.nio.ByteBuffer;
import java.util.function.IntConsumer;

/** Package and signatures match Hex's JNI exports. */
public final class Whisper {
    static { System.loadLibrary("hexspeech"); }
    private Whisper() {}
    public static native long load(ByteBuffer weights, String file);
    public static native void free(long handle);
    public static native boolean threadPool(long handle, int threads, long mask);
    public static native byte[] decode(long handle, boolean small, short[] pcm, int count, int threads,
            String language, boolean translate, String prompt, long job, IntConsumer progress);
    public static native void abort(long job);
}
