package supply.notes.devkeyboard;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.SecureRandom;
import java.util.Arrays;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.RejectedExecutionException;

/**
 * Dispatches each ticket on one worker. Local transcription finishes before
 * any endpoint or API key lookup. Cloud uses HTTPS (plain HTTP only to
 * loopback, per the Rust endpoint policy), no redirects, no retries, bounded
 * responses. Each request belongs to a ticket opened on the main thread, so
 * a cancel at any point (queued, encoding, connecting, waiting) means it is
 * never sent or never delivered. Bodies, parsing and the endpoint policy are
 * the core's; the API key only enters the Authorization header and is never
 * logged. Deadlines are the session's: on one, it cancels the ticket.
 */
final class VoiceClient {
    /** The native side of a request, and where its outcome goes. */
    interface Env {
        /** The policy-checked URL, or IllegalArgumentException saying why not. */
        String url(String settings, boolean cleanup);
        String local(Call call, String engine, String language, short[] audio);
        /** The saved API key for `url`'s endpoint, or null. */
        String key(String url);
        byte[] body(String settings, String boundary, short[] pcm);
        byte[] cleanBody(String settings, String text, String context);
        /** `{"ok","text"}` or `{"ok":false,"error"}`; `original` null for a transcription. */
        String parse(int status, byte[] body, String original, String context);
        default Response post(Call call, String url, String key, String type, byte[] body) throws IOException {
            return VoiceClient.post(call, url, key, type, body);
        }
        /** On the worker; the receiver checks the ticket is still current. */
        void deliver(long ticket, boolean ok, String text, long totalMs, boolean cleanup);
    }

    record Response(int status, byte[] body) {}

    /**
     * Cancellation of one ticket. Publishing the connection and cancelling
     * are atomic: a cancel either prevents its use or disconnects it.
     */
    static final class Call {
        final long ticket;
        final SpeechWork prepared;
        private HttpURLConnection conn;
        private boolean cancelled;
        private Runnable abort;

        synchronized boolean onAbort(Runnable action) {
            abort = cancelled ? null : action;
            return !cancelled;
        }

        Call(long ticket) { this(ticket, null); }

        Call(long ticket, SpeechWork prepared) {
            this.ticket = ticket;
            this.prepared = prepared;
        }

        void release() {
            if (prepared != null) prepared.close();
        }

        synchronized void cancel() {
            cancelled = true;
            if (conn != null) conn.disconnect();
            if (abort != null) abort.run();
            abort = null;
            release();
        }

        synchronized boolean cancelled() { return cancelled; }

        /** Publishes `c` for cancellation; false if already cancelled. */
        synchronized boolean attach(HttpURLConnection c) {
            if (cancelled) return false;
            conn = c;
            return true;
        }

        /** The response was read in full: its socket may be reused. */
        synchronized boolean completed(HttpURLConnection c) {
            if (conn == c) conn = null;
            return !cancelled;
        }
    }

    private static final int MAX_RESPONSE = (1 << 20) + 1;
    /** A backstop under the session's own deadlines. */
    private static final int CONNECT_MS = 15_000, READ_MS = 60_000;

    private final Env env;
    private final Executor worker;
    private final Map<Long, Call> calls = new ConcurrentHashMap<>();

    VoiceClient(Env env, Executor worker) {
        this.env = env;
        this.worker = worker;
    }

    /** The call of `ticket`, from now on cancellable (main thread). */
    Call open(long ticket) {
        return open(ticket, null);
    }

    Call open(long ticket, SpeechWork prepared) {
        Call call = new Call(ticket, prepared);
        calls.put(ticket, call);
        return call;
    }

    void cancel(long ticket) {
        Call c = calls.remove(ticket);
        if (c != null) c.cancel();
    }

    void cancelAll() {
        for (Long ticket : calls.keySet()) cancel(ticket);
    }

    boolean retire(Call call) {
        call.release();
        return calls.remove(call.ticket, call);
    }

    /** Transcribe `pcm` (cleared once encoded) or, with `original`, clean it up. */
    void send(Call call, String settings, short[] pcm, String original, String context) {
        try {
            worker.execute(() -> run(call, settings, pcm, original, context));
        } catch (RejectedExecutionException e) {
            if (pcm != null) Arrays.fill(pcm, (short) 0);
            retire(call);
            finish(call, false, "Dictation worker unavailable", 0, original != null);
        }
    }

    private void run(Call call, String settings, short[] pcm, String original, String context) {
        long start = System.nanoTime();
        boolean cleanup = original != null;
        byte[] body = null;
        Response r = null;
        try {
            if (call.cancelled()) return;
            // Some models produce plausible text even on digital silence.
            if (pcm != null && !VoiceSignal.hasSignal(pcm)) {
                finish(call, true, "", start, false);
                return;
            }
            org.json.JSONObject voice = new org.json.JSONObject(settings).getJSONObject("voice");
            String engine = voice.getString("engine");
            if (!engine.equals("cloud")) {
                if (cleanup) throw new IllegalArgumentException("Offline cleanup unavailable");
                String text = env.local(call, engine, voice.getString("languages"), pcm);
                finish(call, true, text, start, false);
                return;
            }
            String url = env.url(settings, cleanup), type = "application/json";
            String key = env.key(url);
            if (key == null) throw new IllegalArgumentException("No API key saved for this endpoint (settings › Voice)");
            if (cleanup) {
                body = env.cleanBody(settings, original, context);
            } else {
                byte[] random = new byte[12];
                new SecureRandom().nextBytes(random);
                StringBuilder boundary = new StringBuilder("HyvelBoundary");
                for (byte b : random) boundary.append(String.format("%02x", b));
                body = env.body(settings, boundary.toString(), pcm);
                Arrays.fill(pcm, (short) 0);
                type = "multipart/form-data; boundary=" + boundary;
            }
            if (call.cancelled()) return;
            r = env.post(call, url, key, type, body);
            if (call.cancelled()) return;
            org.json.JSONObject parsed = new org.json.JSONObject(env.parse(r.status(), r.body(), original, context));
            boolean ok = parsed.optBoolean("ok");
            finish(call, ok, parsed.optString(ok ? "text" : "error"), start, cleanup);
        } catch (IllegalArgumentException | IOException | org.json.JSONException e) {
            if (!call.cancelled()) finish(call, false, reason(e), start, cleanup);
        } finally {
            if (pcm != null) Arrays.fill(pcm, (short) 0);
            if (body != null) Arrays.fill(body, (byte) 0);
            if (r != null) Arrays.fill(r.body(), (byte) 0);
            retire(call);
        }
    }

    /** What the user is told; never a provider's or exception's own text, except the core's checks. */
    static String reason(Exception e) {
        if (e instanceof IllegalArgumentException) return e.getMessage();
        if (e instanceof java.net.UnknownHostException || e instanceof java.net.ConnectException
                || e instanceof java.net.NoRouteToHostException) return "no network connection";
        if (e instanceof java.net.SocketTimeoutException) return "the provider did not answer in time";
        if (e instanceof javax.net.ssl.SSLException) return "the secure connection to the provider failed";
        return e instanceof IOException ? "network error (not retried)" : "the provider's answer could not be read";
    }

    private void finish(Call call, boolean ok, String text, long start, boolean cleanup) {

        long ms = start == 0 ? 0 : (System.nanoTime() - start) / 1_000_000;
        if (!call.cancelled()) env.deliver(call.ticket, ok, text, ms, cleanup);
    }

    /** One blocking POST; IOException on transport failure or cancellation. */
    static Response post(Call call, String url, String key, String type, byte[] body) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        if (!call.attach(c)) {
            c.disconnect();
            throw new IOException("cancelled");
        }
        boolean complete = false;
        try {
            c.setInstanceFollowRedirects(false);
            c.setUseCaches(false);
            c.setConnectTimeout(CONNECT_MS);
            c.setReadTimeout(READ_MS);
            c.setDoOutput(true);
            c.setRequestMethod("POST");
            c.setFixedLengthStreamingMode(body.length);
            c.setRequestProperty("Content-Type", type);
            c.setRequestProperty("Accept", "application/json");
            c.setRequestProperty("Authorization", "Bearer " + key);
            try (OutputStream out = c.getOutputStream()) {
                if (call.cancelled()) throw new IOException("cancelled");
                out.write(body);
            }
            int status = c.getResponseCode();
            byte[] response = new byte[0];
            try (InputStream in = status >= 400 ? c.getErrorStream() : c.getInputStream()) {
                ByteArrayOutputStream buf = new ByteArrayOutputStream();
                byte[] chunk = new byte[8192];
                for (int n; in != null && buf.size() <= MAX_RESPONSE && (n = in.read(chunk)) > 0; ) buf.write(chunk, 0, n);
                response = buf.toByteArray();
            }
            complete = response.length <= MAX_RESPONSE; // the core rejects an oversized one
            if (!call.completed(c)) {
                Arrays.fill(response, (byte) 0);
                throw new IOException("cancelled");
            }
            return new Response(status, response);
        } finally {
            // A fully read response returns its socket to the pool; anything else disconnects.
            if (!complete) {
                c.disconnect();
                call.completed(c);
            }
        }
    }
}
