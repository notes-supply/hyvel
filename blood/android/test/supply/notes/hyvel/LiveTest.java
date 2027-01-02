package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.view.inputmethod.InputConnection;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Base64;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

import javax.net.ssl.KeyManagerFactory;
import javax.net.ssl.SSLContext;
import javax.net.ssl.TrustManagerFactory;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class LiveTest {
    private static final String AT = "http://localhost/v1", READY = "{\"type\":\"session.updated\"}";
    private final List<String> told = Collections.synchronizedList(new ArrayList<>());
    private final BlockingQueue<String> heard = new LinkedBlockingQueue<>();
    private ServerSocket server;
    private Dictation dictation;

    private interface Serves { void with(DataInputStream in, OutputStream out) throws Exception; }

    @Before public void begin() throws Exception {
        Phoney.keystore(true);
        assertNull(Errands.replace(Hand.file(), "{\"voice\":{\"enabled\":true,\"consent_version\":2,\"endpoint\":\"" + AT + "\"}}"));
        server = new ServerSocket(0, 5, InetAddress.getLoopbackAddress());
        dictation = new Dictation(RuntimeEnvironment.getApplication(), new Keys(1) {
            @Override InputConnection field() { return null; }
            @Override void act() {}
            @Override void host(int what, int amount, String text) {}
            @Override void tick(long ms) {}
            @Override void tell(int what, long a, long b, byte[] text) { told.add((what - Dictation.FIRST) + " " + a + " " + new String(text, StandardCharsets.UTF_8)); }
        });
        dictation.vault.write("key", AT, "synthetic-key");
    }

    @After public void end() throws Exception {
        server.close();
        Phoney.keystore(false);
    }

    private void serve(Serves how) {
        new Thread(() -> {
            try (Socket one = server.accept()) { how.with(new DataInputStream(one.getInputStream()), one.getOutputStream()); }
            catch (Exception e) { heard.add("broke " + e); }
        }).start();
    }

    private static String line(DataInputStream in) throws IOException {
        StringBuilder all = new StringBuilder();
        for (int c; (c = in.readUnsignedByte()) != '\n'; ) if (c != '\r') all.append((char) c);
        return all.toString();
    }

    private String greet(DataInputStream in, OutputStream out) throws IOException {
        StringBuilder all = new StringBuilder();
        String key = "";
        for (String one; !(one = line(in)).isEmpty(); all.append(one).append('\n')) if (one.startsWith("Sec-WebSocket-Key: ")) key = one.substring(19);
        assertEquals(16, Base64.getDecoder().decode(key).length);
        out.write(("HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nsec-websocket-accept: " + Live.accepts(key) + "\r\n\r\n").getBytes());
        return all.toString();
    }

    private static String message(DataInputStream in, int kind) throws IOException {
        assertEquals(128 | kind, in.readUnsignedByte());
        int b = in.readUnsignedByte();
        assertTrue("a client masks", b > 127);
        long n = b & 127;
        if (n == 126) n = in.readUnsignedShort(); else if (n == 127) n = in.readLong();
        byte[] mask = in.readNBytes(4), all = in.readNBytes((int) n);
        for (int i = 0; i < n; i++) all[i] ^= mask[i & 3];
        return new String(all, StandardCharsets.UTF_8);
    }

    private static void say(OutputStream out, int first, String text) throws IOException {
        byte[] all = text.getBytes(StandardCharsets.UTF_8);
        ByteBuffer head = ByteBuffer.allocate(10).put((byte) first);
        if (all.length < 126) head.put((byte) all.length); else if (all.length < 1 << 16) head.put((byte) 126).putShort((short) all.length); else head.put((byte) 127).putLong(all.length);
        out.write(head.array(), 0, head.position());
        out.write(all);
    }

    private String url() { return "ws://localhost:" + server.getLocalPort() + "/v1/realtime?intent=transcription"; }

    private void until(String what) throws Exception {
        for (long end = System.nanoTime() + 20_000_000_000L; !told.contains(what); Thread.sleep(5)) {
            Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
            if (System.nanoTime() > end) throw new AssertionError("never " + what + ": " + told + heard);
        }
    }

    private Sound call(long job) throws Exception {
        dictation.obey(18, job, String.join("\0", url(), AT, "key", "Authorization: Bearer ", "opens", "\"session.updated\"", "<", ">", "ends"), null);
        var field = Dictation.class.getDeclaredField("followed");
        field.setAccessible(true);
        return (Sound) field.get(dictation);
    }

    @Test public void aKeyIsAnsweredAsTheStandardSays() { assertEquals("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", Live.accepts("dGhlIHNhbXBsZSBub25jZQ==")); }

    @Test public void whatIsSpokenGoesOutWhileItIsSpokenAndTheWordsComeBack() throws Exception {
        String large = "å".repeat(50_000);
        serve((in, out) -> {
            heard.add(greet(in, out));
            heard.add(message(in, 1));
            Thread.sleep(100);
            assertEquals("no sound before the provider is ready", 0, in.available());
            say(out, 129, READY);
            StringBuilder all = new StringBuilder();
            for (String one; !(one = message(in, 1)).equals("ends"); ) { assertTrue(one, one.startsWith("<") && one.endsWith(">")); all.append(one, 1, one.length() - 1).append(' '); }
            heard.add(all.toString());
            say(out, 137, "still there?");
            assertEquals("still there?", message(in, 10));
            say(out, 1, "Hello ");
            say(out, 137, "");
            assertEquals("", message(in, 10));
            say(out, 128, "there");
            say(out, 129, large);
            assertEquals(-1, in.read());
            heard.add("closed");
        });
        Sound sound = call(7);
        byte[] step = new byte[1280];
        for (int i = 0; i < 640; i++) { step[2 * i] = (byte) (30 * i); step[2 * i + 1] = (byte) (30 * i >> 8); }
        for (int i = 0; i < 5; i++) sound.add(step.clone());
        sound.stop();
        until("16 7 Hello there");
        until("16 7 " + large);
        String head = heard.poll(5, TimeUnit.SECONDS);
        assertTrue(head, head.startsWith("GET /v1/realtime?intent=transcription HTTP/1.1\nHost: localhost:" + server.getLocalPort() + "\n") && head.contains("\nAuthorization: Bearer synthetic-key\n"));
        assertEquals("opens", heard.poll(5, TimeUnit.SECONDS));
        ByteBuffer all = ByteBuffer.allocate(5 * 1920).order(ByteOrder.LITTLE_ENDIAN);
        for (String one : heard.poll(5, TimeUnit.SECONDS).split(" ")) all.put(Base64.getDecoder().decode(one));
        assertEquals("half as many again", 0, all.remaining());
        for (int i = 2; i < 960; i++) assertEquals("evenly spread, " + i, 20 * i - 30, all.getShort(2 * i), 1);
        dictation.obey(4, 7, "", null);
        assertEquals("closed", heard.poll(5, TimeUnit.SECONDS));
        Thread.sleep(50);
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
        assertFalse(told.toString(), told.stream().anyMatch(t -> t.startsWith("3 ")));
    }

    @Test public void aLineThatBreaksOrIsRefusedSaysSoOnce() throws Exception {
        List<Serves> all = List.of((in, out) -> {
            for (String one; !(one = line(in)).isEmpty(); ) { }
            out.write("HTTP/1.1 401 Unauthorized\r\n\r\n".getBytes());
        }, (in, out) -> {
            for (String one; !(one = line(in)).isEmpty(); ) { }
            out.write("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: wrong\r\n\r\n".getBytes());
        }, (in, out) -> { greet(in, out); }, (in, out) -> {
            greet(in, out);
            say(out, 136, "");
        }, (in, out) -> {
            greet(in, out);
            out.write(new byte[] {(byte) 129, 127, 127, 0, 0, 0, 0, 0, 0, 0});
        }, (in, out) -> {
            greet(in, out);
            say(out, 129, READY);
            for (int i = 0; i < 3; i++) message(in, 1);
        });
        for (int i = 0; i < all.size(); i++) {
            serve(all.get(i));
            Sound sound = call(20 + i);
            for (int n = 0; n < 60; n++) sound.add(new byte[1280]);
            until("3 " + (20 + i) + " the connection broke");
            assertEquals(1, told.stream().filter(t -> t.startsWith("3 ")).count());
            told.clear();
            sound.add(new byte[1280]);
        }
    }

    @Test public void aLineTooSlowForSoundIsGivenUp() throws Exception {
        BlockingQueue<String> done = new LinkedBlockingQueue<>();
        serve((in, out) -> {
            greet(in, out);
            say(out, 129, READY);
            done.poll(20, TimeUnit.SECONDS);
        });
        Sound sound = call(3);
        for (int n = 0; n < 25 * 120; n++) sound.add(new byte[1280]);
        until("3 3 the connection broke");
        done.add("");
    }

    @Test public void onlyAProviderWithACertificateOfItsOwnIsSpokenTo() throws Exception {
        SSLContext was = SSLContext.getDefault(), now = SSLContext.getInstance("TLS");
        KeyStore keys = KeyStore.getInstance("PKCS12");
        try (var in = new FileInputStream(new File("out/test/signer.p12"))) { keys.load(in, "synthetic".toCharArray()); }
        KeyManagerFactory own = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
        own.init(keys, "synthetic".toCharArray());
        KeyStore trusted = KeyStore.getInstance("PKCS12");
        trusted.load(null, null);
        trusted.setCertificateEntry("a", keys.getCertificate("a"));
        TrustManagerFactory trust = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
        trust.init(trusted);
        now.init(own.getKeyManagers(), trust.getTrustManagers(), null);
        SSLContext.setDefault(now);
        try (ServerSocket sealed = now.getServerSocketFactory().createServerSocket(0, 5, InetAddress.getLoopbackAddress())) {
            new Thread(() -> { try (Socket one = sealed.accept()) { heard.add("read " + one.getInputStream().read()); } catch (IOException e) { heard.add("refused"); } }).start();
            Live live = new Live();
            IOException no = assertThrows(IOException.class, () -> live.open("wss://localhost:" + sealed.getLocalPort() + "/v1?a", "Authorization: Bearer synthetic-key"));
            assertTrue(no.toString(), no.toString().contains("No subjectAltNames on the certificate match"));
            assertEquals("refused", heard.poll(5, TimeUnit.SECONDS));
            live.close();
        } finally { SSLContext.setDefault(was); }
    }
}
