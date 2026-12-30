package supply.notes.hyvel;

import java.io.BufferedInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URI;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.Base64;

import javax.net.ssl.SSLParameters;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.SSLSocketFactory;

// https://www.rfc-editor.org/rfc/rfc6455
final class Live {
    private static final int TEXT = 1, CLOSE = 8, PING = 9, PONG = 10, PATIENCE = 8_000, HEAD = 1 << 14, MOST = 1 << 20;
    private static final SecureRandom random = new SecureRandom();
    private final Socket line = new Socket();
    private volatile Socket through = line;
    private DataInputStream in;
    private OutputStream out;
    private long sent;
    private int before;

    void open(String url, String shows) throws IOException {
        URI at = URI.create(url);
        boolean sealed = at.getScheme().equals("wss");
        int port = at.getPort() > 0 ? at.getPort() : sealed ? 443 : 80;
        line.setSendBufferSize(1 << 16);
        line.setTcpNoDelay(true);
        line.connect(new InetSocketAddress(at.getHost(), port), PATIENCE);
        line.setSoTimeout(PATIENCE);
        if (sealed) {
            SSLSocket tls = (SSLSocket) ((SSLSocketFactory) SSLSocketFactory.getDefault()).createSocket(line, at.getHost(), port, true);
            SSLParameters how = tls.getSSLParameters();
            how.setEndpointIdentificationAlgorithm("HTTPS");
            tls.setSSLParameters(how);
            tls.startHandshake();
            through = tls;
        }
        in = new DataInputStream(new BufferedInputStream(through.getInputStream()));
        out = through.getOutputStream();
        byte[] nonce = new byte[16];
        random.nextBytes(nonce);
        String key = Base64.getEncoder().encodeToString(nonce);
        out.write(("GET " + at.getRawPath() + "?" + at.getRawQuery() + " HTTP/1.1\r\nHost: " + at.getRawAuthority() + "\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: "
                + key + "\r\n" + shows + "\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
        out.flush();
        String[] head = head().split("\r\n");
        boolean right = false;
        for (String one : head) {
            String[] pair = one.split(":", 2);
            right |= pair.length == 2 && pair[0].equalsIgnoreCase("Sec-WebSocket-Accept") && pair[1].trim().equals(accepts(key));
        }
        if (!head[0].startsWith("HTTP/1.1 101") || !right) throw new IOException(head[0]);
        line.setSoTimeout(0);
    }

    static String accepts(String key) {
        try { return Base64.getEncoder().encodeToString(MessageDigest.getInstance("SHA-1").digest((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").getBytes(StandardCharsets.US_ASCII))); }
        catch (GeneralSecurityException e) { throw new IllegalStateException(e); }
    }

    private String head() throws IOException {
        StringBuilder all = new StringBuilder();
        for (int ends = 0; ends < 4; ) {
            if (all.length() > HEAD) throw new IOException("too long");
            char c = (char) in.readUnsignedByte();
            ends = c != (ends % 2 == 0 ? '\r' : '\n') ? c == '\r' ? 1 : 0 : ends + 1;
            all.append(c);
        }
        return all.toString();
    }

    void send(String text) throws IOException { send(TEXT, text.getBytes(StandardCharsets.UTF_8)); }

    private synchronized void send(int kind, byte[] what) throws IOException {
        int n = what.length;
        ByteBuffer all = ByteBuffer.allocate(n + 14).put((byte) (128 | kind));
        if (n < 126) all.put((byte) (128 | n));
        else if (n < 1 << 16) all.put((byte) (128 | 126)).putShort((short) n);
        else all.put((byte) (128 | 127)).putLong(n);
        byte[] mask = new byte[4];
        random.nextBytes(mask);
        all.put(mask);
        for (int i = 0; i < n; i++) all.put((byte) (what[i] ^ mask[i & 3]));
        out.write(all.array(), 0, all.position());
        out.flush();
        sent += all.position();
    }

    synchronized long sent() { return sent; }

    byte[] next() throws IOException {
        ByteArrayOutputStream all = new ByteArrayOutputStream();
        while (true) {
            int a = in.readUnsignedByte(), b = in.readUnsignedByte(), kind = a & 15;
            long n = b == 126 ? in.readUnsignedShort() : b == 127 ? in.readLong() : b;
            if ((a & 112) != 0 || b > 127 || n < 0 || n > MOST - all.size() || kind >= CLOSE && b > 125) throw new IOException("not a message");
            byte[] some = new byte[(int) n];
            in.readFully(some);
            if (kind == CLOSE) return null;
            if (kind == PING) send(PONG, some);
            if (kind >= CLOSE) continue;
            all.write(some);
            if ((a & 128) != 0) return all.toByteArray();
        }
    }

    String sound(byte[] some) {
        ByteBuffer out = ByteBuffer.allocate(some.length / 4 * 6).order(ByteOrder.LITTLE_ENDIAN);
        for (int i = 0; i + 3 < some.length; i += 4) {
            int a = before, b = at(some, i), c = at(some, i + 2);
            out.putShort((short) a).putShort((short) ((a + 2 * b) / 3)).putShort((short) ((2 * b + c) / 3));
            before = c;
        }
        return Base64.getEncoder().encodeToString(out.array());
    }

    private static int at(byte[] some, int i) { return (short) (some[i] & 255 | some[i + 1] << 8); }

    void close() {
        for (Socket one : new Socket[] {line, through}) try { one.close(); } catch (IOException e) { }
    }
}
