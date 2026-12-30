package supply.notes.hyvel;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.zip.InflaterInputStream;

final class Patch {
    private static DataInputStream stream(File file, long at) throws IOException {
        if (at < 40 || at >= file.length()) throw new IOException("patch offset");
        FileInputStream in = new FileInputStream(file);
        try {
            in.getChannel().position(at);
            return new DataInputStream(new BufferedInputStream(new InflaterInputStream(new BufferedInputStream(in))));
        } catch (IOException e) { in.close(); throw e; }
    }

    private static ByteBuffer base(String path, byte[] digest) throws IOException {
        if (path == null) {
            if (!MessageDigest.isEqual(digest, new byte[32])) throw new IOException("missing base");
            return ByteBuffer.allocate(0);
        }
        try (FileInputStream in = new FileInputStream(path)) {
            FileChannel channel = in.getChannel();
            if (channel.size() > 256L << 20) throw new IOException("base size");
            ByteBuffer bytes = channel.map(FileChannel.MapMode.READ_ONLY, 0, channel.size());
            MessageDigest sha = MessageDigest.getInstance("SHA-256");
            sha.update(bytes.duplicate());
            if (!MessageDigest.isEqual(sha.digest(), digest)) throw new IOException("different base");
            return bytes;
        } catch (NoSuchAlgorithmException e) { throw new IOException(e); }
    }

    static void apply(String installed, File file, File to, long size, AtomicBoolean stopped) throws IOException {
        try (DataInputStream header = new DataInputStream(new FileInputStream(file));
             DataInputStream steps = stream(file, 40);
             DataInputStream changes = stream(file, header.readInt());
             DataInputStream extra = stream(file, header.readInt());
             FileOutputStream target = new FileOutputStream(to);
             BufferedOutputStream out = new BufferedOutputStream(target, 65536)) {
            byte[] digest = new byte[32];
            header.readFully(digest);
            ByteBuffer old = base(installed, digest);
            byte[] block = new byte[65536], source = new byte[block.length];
            while (size > 0) {
                int at = steps.readInt(), add = steps.readInt(), copy = steps.readInt();
                long count = (long) add + copy;
                if (at < 0 || add < 0 || copy < 0 || add > old.limit() - at || count == 0 || count > size)
                    throw new IOException("patch bounds");
                old.position(at);
                size -= count;
                while (add > 0 || copy > 0) {
                    if (stopped.get()) throw new IOException("cancelled");
                    int n = Math.min(block.length, add > 0 ? add : copy);
                    if (add > 0) {
                        changes.readFully(block, 0, n);
                        old.get(source, 0, n);
                        for (int i = 0; i < n; i++) block[i] += source[i];
                        add -= n;
                    } else {
                        extra.readFully(block, 0, n);
                        copy -= n;
                    }
                    out.write(block, 0, n);
                }
            }
            if (steps.read() != -1 || changes.read() != -1 || extra.read() != -1) throw new IOException("trailing data");
            out.flush();
            target.getFD().sync();
        }
    }
}
