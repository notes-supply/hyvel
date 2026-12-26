package ly.anoma.hex.speech;

/** Package and signatures match Hex's JNI exports. */
public final class Parakeet {
    static { System.loadLibrary("speech"); }
    private Parakeet() {}
    public static native long load(String file, int threads);
    public static native void free(long handle);
    public static native byte[] decode(long handle, short[] pcm, int count, String[] vocabulary, long job);
    public static native void abort(long job);
}
