package supply.notes.hyvel;

/** The small speech engine, for one worker thread at a time; only `abort` may come from another. `speech/tiny` has the other end. */
final class Tiny {
    static { System.loadLibrary("tiny"); }

    private Tiny() {}

    static native long load(String voice, String tongues, String[] packs, int threads);
    static native void free(long handle);
    static native byte[] decode(long handle, short[] pcm, String languages, String hints, long job);
    static native boolean begin(long handle, String languages, String hints);
    static native byte[] feed(long handle, short[] pcm, boolean last);
    static native void leave(long handle);
    static native void abort(long job);
}
