package supply.notes.devkeyboard;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.io.IOException;
import java.util.ArrayDeque;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.TimeUnit;

/**
 * A dictation request cancelled at any point (queued, encoding, connecting)
 * is never sent and never delivered, and its audio is cleared. Synthetic
 * transports only.
 */
public class VoiceClientTest {
    private static final String CLOUD = "{\"voice\":{\"engine\":\"cloud\"}}";
    private static final String LOCAL = "{\"voice\":{\"engine\":\"tiny\",\"languages\":\"auto\"}}";
    static class Env implements VoiceClient.Env {
        final List<String> delivered = new CopyOnWriteArrayList<>();
        volatile int posts;

        @Override public String local(VoiceClient.Call call, String engine, String language, short[] audio) {
            return engine + "/" + language;
        }
        @Override public String url(String settings, boolean cleanup) { return "https://example.test/v1/audio/transcriptions"; }
        @Override public String key(String url) { return "test-key-not-live"; }
        @Override public byte[] body(String settings, String boundary, short[] pcm) { return new byte[] {1}; }
        @Override public byte[] cleanBody(String settings, String text, String context) { return new byte[] {2}; }
        @Override public String parse(int status, byte[] body, String original, String context) {
            return "{\"ok\":true,\"text\":\"" + (original == null ? "transcript" : "Cleaned.") + "\"}";
        }
        @Override public VoiceClient.Response post(VoiceClient.Call call, String url, String key, String type, byte[] body)
                throws IOException {
            posts++;
            return new VoiceClient.Response(200, new byte[0]);
        }
        @Override public void deliver(long ticket, boolean ok, String text, long totalMs, boolean cleanup) {
            delivered.add(ticket + ":" + ok + ":" + text);
        }
    }

    private static short[] audio() {
        short[] pcm = new short[1600];
        for (int i = 0; i < pcm.length; i++) pcm[i] = (short) (i * 7 + 1);
        return pcm;
    }

    private static boolean cleared(short[] a) {
        for (short v : a) if (v != 0) return false;
        return true;
    }

    @Test public void digitalSilenceReachesNeitherAProviderNorAnOfflineModel() {
        Env env = new Env() {
            @Override public String url(String settings, boolean cleanup) { throw new AssertionError(); }
            @Override public String local(VoiceClient.Call call, String engine, String language, short[] audio) {
                throw new AssertionError("silence reached " + engine);
            }
        };
        VoiceClient client = new VoiceClient(env, Runnable::run);
        for (String engine : new String[]{"whistle", "tiny", "cloud"}) {
            short[] pcm = new short[VoiceSignal.RATE];
            // The API 36 emulator without a host microphone gives -8..7.
            for (int i = 0; i < pcm.length; i++) pcm[i] = (short) (i % 16 - 8);
            env.delivered.clear();
            String settings = LOCAL.replace("tiny", engine);
            client.send(client.open(1), settings, pcm, null, null);
            assertTrue(cleared(pcm));
            client.send(client.open(2), settings, new short[VoiceSignal.RATE], null, null);
            assertEquals(List.of("1:true:", "2:true:"), env.delivered);
        }

        // Quiet input after a long pause remains usable.
        Env quiet = new Env();
        client = new VoiceClient(quiet, Runnable::run);
        short[] pcm = new short[VoiceSignal.RATE * 10];
        for (int i = VoiceSignal.RATE * 9; i < pcm.length; i++)
            pcm[i] = (short) (32 * Math.sin(2 * Math.PI * 200 * i / VoiceSignal.RATE));
        client.send(client.open(3), LOCAL, pcm, null, null);
        assertEquals(List.of("3:true:tiny/auto"), quiet.delivered);
    }

    @Test public void offlineNeverRequestsCloudEvenOnFailureOrCleanup() {
        Env env = new Env() {
            @Override public String url(String settings, boolean cleanup) { throw new AssertionError(); }
            @Override public String local(VoiceClient.Call call, String engine, String language, short[] audio) {
                if (call.ticket == 2) throw new IllegalArgumentException("model unavailable");
                return super.local(call, engine, language, audio);
            }
        };
        VoiceClient client = new VoiceClient(env, Runnable::run);
        short[] pcm = audio();
        var engines = new java.util.ArrayList<String>();
        for (SpeechModel m : SpeechModel.LOCAL) engines.add(m.id());
        engines.add("local-base.en-59721011-" + "ab".repeat(32));
        for (String engine : engines) {
            String local = LOCAL.replace("tiny", engine);
            env.delivered.clear();
            client.send(client.open(1), local, pcm, null, null);
            assertTrue(cleared(pcm));
            short[] failed = audio();
            client.send(client.open(2), local, failed, null, null);
            assertTrue(cleared(failed));
            client.send(client.open(3), local, null, "original", "{}");
            assertEquals(List.of("1:true:" + engine + "/auto", "2:false:model unavailable",
                    "3:false:Offline cleanup unavailable"), env.delivered);
            pcm = audio();
        }
        assertEquals(0, env.posts);
    }

    @Test public void aRequestIsSentOnceAndDeliveredWithItsTicket() {
        Env env = new Env();
        VoiceClient client = new VoiceClient(env, Runnable::run);
        short[] pcm = audio();
        client.send(client.open(4), CLOUD, pcm, null, "{}");
        client.send(client.open(5), CLOUD, null, "original", "{}");
        assertEquals(List.of("4:true:transcript", "5:true:Cleaned."), env.delivered);
        assertTrue("audio is cleared once encoded", cleared(pcm));
    }

    @Test public void aCancelWhileQueuedOrEncodingNeverSendsOrDelivers() throws Exception {
        Env env = new Env();
        ArrayDeque<Runnable> queued = new ArrayDeque<>();
        VoiceClient client = new VoiceClient(env, queued::add);
        short[] pcm = audio();
        client.send(client.open(1), CLOUD, pcm, null, "{}");
        client.cancel(1);
        while (!queued.isEmpty()) queued.remove().run();
        assertTrue(cleared(pcm));

        CountDownLatch encoding = new CountDownLatch(1), release = new CountDownLatch(1);
        Env blocked = new Env() {
            @Override public byte[] body(String settings, String boundary, short[] pcm) {
                encoding.countDown();
                try { release.await(5, TimeUnit.SECONDS); } catch (InterruptedException e) { throw new AssertionError(e); }
                return new byte[] {1};
            }
        };
        ExecutorService worker = Executors.newSingleThreadExecutor();
        VoiceClient slow = new VoiceClient(blocked, worker);
        slow.send(slow.open(2), CLOUD, audio(), null, "{}");
        assertTrue(encoding.await(5, TimeUnit.SECONDS));
        slow.cancelAll();
        release.countDown();
        worker.shutdown();
        assertTrue(worker.awaitTermination(5, TimeUnit.SECONDS));
        assertEquals("nothing uploaded", 0, env.posts + blocked.posts);
        assertTrue(env.delivered.isEmpty() && blocked.delivered.isEmpty());

        short[] rejected = audio();
        new VoiceClient(env, r -> { throw new RejectedExecutionException("shut down"); })
                .send(new VoiceClient.Call(3), CLOUD, rejected, null, "{}");
        assertTrue("rejected audio is cleared", cleared(rejected));
    }

    /** Every transport failure is said plainly; nothing from the exception or provider is echoed. */
    @Test public void failuresAreNamedPlainly() {
        assertEquals("no network connection", VoiceClient.reason(new java.net.UnknownHostException("api.example")));
        assertEquals("no network connection", VoiceClient.reason(new java.net.ConnectException("refused")));
        assertEquals("the provider did not answer in time", VoiceClient.reason(new java.net.SocketTimeoutException("x")));
        assertEquals("network error (not retried)", VoiceClient.reason(new IOException("secret detail")));
        Env env = new Env() {
            @Override public VoiceClient.Response post(VoiceClient.Call call, String url, String key, String type, byte[] body)
                    throws IOException {
                throw new java.net.UnknownHostException("api.example");
            }
        };
        new VoiceClient(env, Runnable::run).send(new VoiceClient.Call(7), CLOUD, audio(), null, "{}");
        assertEquals(List.of("7:false:no network connection"), env.delivered);
    }

    /**
     * A cancel that lands while the connection opens: the call refuses it

     * (post then disconnects it unused); one already published is
     * disconnected by the cancel itself.
     */
    @Test public void aCancelWhileConnectingNeverLetsTheConnectionSend() throws Exception {
        class Conn extends java.net.HttpURLConnection {
            boolean disconnected;
            Conn() throws java.net.MalformedURLException { super(new java.net.URL("http://127.0.0.1:9/")); }
            @Override public void disconnect() { disconnected = true; }
            @Override public boolean usingProxy() { return false; }
            @Override public void connect() { throw new AssertionError("connected after cancel"); }
        }
        VoiceClient.Call early = new VoiceClient.Call(1);
        early.cancel();
        assertFalse("a cancelled call must not publish a connection", early.attach(new Conn()));
        try {
            VoiceClient.post(early, "http://127.0.0.1:9/", "k", "application/json", new byte[] {1});
            throw new AssertionError("posted after cancel");
        } catch (IOException expected) { /* never connected */ }

        VoiceClient.Call late = new VoiceClient.Call(2);
        Conn published = new Conn();
        assertTrue(late.attach(published));
        late.cancel();
        assertTrue("cancel disconnects the published connection", published.disconnected);
        assertFalse(late.completed(published));
    }
}
