package supply.notes.hyvel;

import android.content.Context;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.function.IntSupplier;

/**
 * A recording packed for its way to a provider, by the encoder that Android itself has. That takes 17 ms for each second of sound, so it
 * is done while someone speaks, a second at a time, and there is next to nothing left to do when they stop. On the worker.
 */
final class Opus {
    /** Bits a second. Providers hear speech as well at the least as they do unpacked; at the most, weaker models do too. */
    static final int LEAST = 24_000, MOST = 64_000;
    /** How long the encoder may take for anything, in microseconds. It lives in another process, which can end. */
    private static final long PATIENCE = 2_000_000;

    private interface Next { byte[] some() throws InterruptedException; }

    int bits;
    private byte[] file;
    private long size = -1;

    /**
     * As good as the line carries: a quarter of a minute should be gone in less than half a second. Android only guesses how much that is,
     * so it's the least when the provider took its time to say hello.
     */
    static int fitting(Context c, boolean slow) {
        ConnectivityManager all = c.getSystemService(ConnectivityManager.class);
        NetworkCapabilities now = all.getNetworkCapabilities(all.getActiveNetwork());
        return slow || now == null ? LEAST : (int) Math.max(LEAST, Math.min(MOST, 27L * now.getLinkUpstreamBandwidthKbps()));
    }

    /** The file, if that is all of the `size` bytes that were recorded; or null. */
    byte[] file(long size) { return this.size == size ? file : null; }

    /** `bits` is asked for once there is a second of sound. */
    void follow(Sound sound, IntSupplier bits) {
        try { pack(bits, () -> sound.take(Sound.SECOND, 2 * Sound.SECOND)); }
        catch (IOException e) { /* All of it is packed at the end instead. */ }
        finally { sound.end(); }
    }

    void whole(byte[] sound, IntSupplier bits) throws IOException {
        int[] at = {0};
        pack(bits, () -> Arrays.copyOfRange(sound, at[0], at[0] = Math.min(sound.length, at[0] + Sound.SECOND)));
    }

    private void pack(IntSupplier rate, Next next) throws IOException {
        MediaCodec c = null;
        ByteArrayOutputStream head = new ByteArrayOutputStream(), packets = new ByteArrayOutputStream();
        try {
            byte[] some = next.some();
            if (some.length == 0) return;
            bits = rate.getAsInt();
            c = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS);
            MediaFormat how = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, Sound.SECOND / 2, 1);
            how.setInteger(MediaFormat.KEY_BIT_RATE, bits);
            how.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, Sound.SECOND);
            c.configure(how, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
            c.start();
            long fed = 0;
            for (; some.length > 0; some = next.some()) {
                for (int from = 0, n; from < some.length; from += n, fed += n) {
                    n = give(c, some, from, fed, head, packets);
                    take(c, head, packets, 5_000);
                }
                Arrays.fill(some, (byte) 0);
            }
            give(c, new byte[0], 0, fed, head, packets);
            if (!take(c, head, packets, PATIENCE)) throw new IOException("the encoder is stuck");
            if (head.size() == 0) add(head, new byte[0]);
            packets.writeTo(head);
            byte[] all = head.toByteArray();
            int samples = (int) (fed / 2);
            ByteBuffer out = Core.all(Surface.room(all.length + all.length / 64 + 4096), room -> Core.ogg(all, samples, room));
            if (!out.hasRemaining()) throw new IOException("not Opus");
            file = new byte[out.remaining()];
            out.get(file);
            size = fed;
        } catch (IllegalStateException | IllegalArgumentException | InterruptedException e) { throw new IOException(e);
        } finally { if (c != null) c.release(); }
    }

    /** Hands over some of it, or the end when there is none, and says how much. */
    private static int give(MediaCodec c, byte[] some, int from, long at, ByteArrayOutputStream head, ByteArrayOutputStream packets) throws IOException {
        long until = System.nanoTime() + 1000 * PATIENCE;
        int in;
        while ((in = c.dequeueInputBuffer(5_000)) < 0) {
            if (System.nanoTime() > until) throw new IOException("the encoder is stuck");
            take(c, head, packets, 0);
        }
        ByteBuffer room = c.getInputBuffer(in);
        if (room == null) throw new IOException("the encoder is gone");
        int n = Math.min(room.remaining(), some.length - from);
        room.put(some, from, n);
        c.queueInputBuffer(in, 0, n, 1_000_000 * at / Sound.SECOND, some.length == 0 ? MediaCodec.BUFFER_FLAG_END_OF_STREAM : 0);
        return n;
    }

    /** Takes what is ready, until nothing more comes for this many microseconds. True at the end. */
    private static boolean take(MediaCodec c, ByteArrayOutputStream head, ByteArrayOutputStream packets, long wait) throws IOException {
        MediaCodec.BufferInfo about = new MediaCodec.BufferInfo();
        for (int at; (at = c.dequeueOutputBuffer(about, wait)) != MediaCodec.INFO_TRY_AGAIN_LATER; ) {
            if (at < 0) continue;
            byte[] one = new byte[about.size];
            ByteBuffer made = c.getOutputBuffer(at);
            if (made == null) throw new IOException("the encoder is gone");
            made.get(one);
            c.releaseOutputBuffer(at, false);
            // What it says of itself can come in parts. The first is the one that counts.
            boolean says = (about.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0;
            if (one.length > 0 && !(says && head.size() > 0)) add(says ? head : packets, one);
            if ((about.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) return true;
        }
        return false;
    }

    /** As `ogg.blood` reads it: a packet after its length. */
    private static void add(ByteArrayOutputStream to, byte[] one) {
        to.write(one.length);
        to.write(one.length >> 8);
        to.write(one, 0, one.length);
    }
}
