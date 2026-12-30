package supply.notes.hyvel;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLConnection;
import java.net.URLStreamHandler;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

import supply.notes.keys.FakeKeys;

/** What a phone has and this computer hasn't: a Keystore, servers that answer, and files that were fetched before. */
public final class Phoney {
    static void keystore(boolean on) { if (on) FakeKeys.install(); else FakeKeys.remove(); }

    /** One request, as a server got it. */
    record Asked(String url, Map<String, String> with, byte[] body) {}

    private static Function<Asked, String> server;
    private static boolean installed;

    /** Every https address is answered by `s`; null is no network. Java takes such a thing once. */
    static void server(Function<Asked, String> s) {
        server = s;
        if (installed) return;
        installed = true;
        URL.setURLStreamHandlerFactory(scheme -> !scheme.equals("https") ? null : new URLStreamHandler() {
            @Override protected int getDefaultPort() { return 443; }
            @Override protected URLConnection openConnection(URL url) { return new Line(url); }
        });
    }

    /** A file that is fetched: its name on the phone, and its bytes here. */
    private static byte[] file(String name) throws java.io.IOException {
        String plain = name.replaceFirst("-[0-9a-f]{8}\\.", ".");
        return Files.readAllBytes(Path.of(plain.endsWith(".gif") ? "../../data/gifs" : "out/test/pressed", plain));
    }

    /** As if everything the settings ask for had come before. */
    static void fetched(android.content.Context c) throws Exception {
        for (Fetch.Wanted w : Fetch.wanted(c)) {
            Path to = Fetch.dir(c).toPath().resolve(w.name());
            Files.createDirectories(to.getParent());
            if (!Files.exists(to)) Files.write(to, file(to.getFileName().toString()));
        }
    }

    /** GitHub's answer for a file that is fetched, or for the rest of it. `asked` gets the request. */
    static String github(Asked a, List<Asked> asked) {
        asked.add(a);
        String name = a.url.substring(a.url.lastIndexOf('/') + 1), from = a.with.getOrDefault("Range", "bytes=0-");
        if (!a.url.startsWith("https://raw.githubusercontent.com/notes-supply/hyvel/")) return "";
        try { return new String(file(name), StandardCharsets.ISO_8859_1).substring(Integer.parseInt(from.substring(6, from.length() - 1))); }
        catch (java.io.IOException e) { return ""; }
    }

    /** An answer that leads elsewhere. */
    static String moved(String to) { return MOVED + to; }
    private static final char MOVED = 'ā';

    /** An answer whose line breaks after this much. */
    static String broken(String part) { return part + BREAK; }
    private static final char BREAK = '\u0100';

    static final String MISSING = "ā404", GONE = "ā410", RANGE = "ā416", WHOLE = "ā200";
    static final String SAME = "ā304", TAG = "W/\"version\"";

    private static final class Line extends HttpURLConnection {
        private final ByteArrayOutputStream body = new ByteArrayOutputStream();
        private final Map<String, String> with = new HashMap<>();
        private String answer;

        Line(URL url) { super(url); }
        @Override public void setRequestProperty(String name, String value) { with.put(name, value); }
        @Override public OutputStream getOutputStream() { return body; }
        @Override public int getResponseCode() throws java.io.IOException {
            if (server == null) throw new java.net.UnknownHostException(url.getHost());
            if (answer == null) answer = server.apply(new Asked(url.toString(), with, body.toByteArray()));
            if (answer.equals(MISSING)) return 404;
            if (answer.equals(GONE)) return 410;
            if (answer.equals(RANGE)) return 416;
            if (answer.startsWith(WHOLE)) return 200;
            return answer.equals(SAME) ? 304 : answer.isEmpty() ? 500 : answer.charAt(0) == MOVED ? 302 : with.containsKey("Range") ? 206 : 200;
        }
        @Override public String getHeaderField(String name) { return name.equals("ETag") ? TAG : name.equals("Location") && answer.charAt(0) == MOVED ? answer.substring(1) : null; }
        @Override public InputStream getInputStream() throws java.io.IOException {
            getResponseCode();
            boolean breaks = answer.indexOf(BREAK) >= 0;
            return new java.io.FilterInputStream(new ByteArrayInputStream(answer.replace(WHOLE, "").replace(BREAK + "", "").getBytes(StandardCharsets.ISO_8859_1))) {
                @Override public int read(byte[] to, int at, int most) throws java.io.IOException {
                    int n = super.read(to, at, most);
                    if (n < 0 && breaks) throw new java.io.IOException("the line broke");
                    return n;
                }
            };
        }
        @Override public void disconnect() {}
        @Override public boolean usingProxy() { return false; }
        @Override public void connect() {}
    }
}
