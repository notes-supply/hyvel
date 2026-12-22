package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.ImageDecoder;
import android.graphics.drawable.Drawable;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.io.InterruptedIOException;
import java.net.HttpURLConnection;
import java.net.URI;
import java.net.URLEncoder;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** No editor or clipboard access. Only an explicit GIPHY submission calls search. */
final class GifSearch {
    static final String API = "https://api.giphy.com/v1/gifs/search";
    static final boolean BUNDLED = !BuildConfig.GIPHY_API_KEY.isEmpty();
    static final int PAGE = 24;
    static final int MAX_QUERY = 50;
    static final int MAX_BYTES = 4 << 20;
    private static final String[] PACK = {
            "Laugh 😂 lol lmao haha funny tears skratta rolig risa jajaja",
            "Melting 🫠 awkward welp tired cringe trött derretido",
            "Love 🥰 heart kiss cute aww happy kärlek älskar hjärta amor corazón",
            "Eyes 👀 looking see stare watching ögon ojos",
            "Dead 💀 skull died lol rip funny död muerto",
            "Party 🥳 celebrate birthday dance confetti yay fest hurra fiesta cumpleaños",
            "Sob 😭 sad crying tears ledsen llorar triste",
            "Fire 🔥 hot lit burn flame eld fuego",
            "Clap 👏 applause bravo congrats yay win great bra glad aplausos",
            "Please 🥺 beg pls pretty sad cute puppy snälla por favor",
            "Popcorn 🍿 drama watching tea snack hungry eating palomitas",
            "Mindblown 🤯 mind blown wow shocked surprise omg what oj sorpresa",
            "Hi 👋 wave hello hey welcome bye goodbye hej hejdå hola adiós",
            "Thanks 🙏 thank you ty grateful pray tack gracias",
            "Nope 🙂‍↔️ no nah stop head shake disagree nej",
            "Yes 🙂‍↕️ agree nod sure ok okay ja sí si",
            "Hmm 🤔 thinking curious confused what fundera pensar",
            "Salute 🫡 respect yes sir understood roger saludo",
            "Kiss 😘 blow love heart puss beso",
            "Oops 😅 sorry nervous laugh sweat awkward förlåt perdón",
            "Rage 😡 angry mad grrr arg enfadado",
            "Sleep 😴 tired good night sleepy zzz trött godnatt dormir",
            "Cool 😎 sunglasses swag nice chill genial",
            "Wow 😱 shocked scared scream panic omg help rädd miedo"
    };

    record Item(String title, String preview, String full, String link) {
        boolean local() { return link == null; }
    }

    static List<Item> local(String query) {
        String[] words = query.toLowerCase(Locale.ROOT).trim().split("\\s+");
        List<Item> matches = new ArrayList<>();
        outer: for (String tags : PACK) {
            String lower = " " + tags.toLowerCase(Locale.ROOT);
            for (String word : words) if (!lower.contains(" " + word)) continue outer;
            String name = tags.substring(0, tags.indexOf(' '));
            String file = "gifs/" + name.toLowerCase(Locale.ROOT) + ".gif";
            matches.add(new Item(name, file, file, null));
        }
        return matches;
    }

    static String url(String query, String key, int offset) throws IOException {
        return API + "?rating=pg&limit=" + PAGE + "&offset=" + offset
                + "&q=" + encode(query.trim()) + "&api_key=" + encode(key);
    }

    private static String encode(String s) throws IOException { return URLEncoder.encode(s, "UTF-8"); }

    /** Keep provider URLs intact, but never let a response choose arbitrary network destinations. */
    private static String checked(String value, boolean media) throws IOException {
        try {
            URI uri = URI.create(value);
            String host = uri.getHost();
            if ("https".equals(uri.getScheme()) && uri.getRawUserInfo() == null && uri.getPort() < 0
                    && host != null && (media ? host.matches("media[0-9]*\\.giphy\\.com")
                    : host.equals("giphy.com")) && uri.getPath().length() > 1) return value;
        } catch (IllegalArgumentException ignored) {}
        throw new IOException("Invalid GIF URL");
    }

    // GIPHY can omit a rendition or return an empty URL. Keep the provider's
    // exact URL and apply the same destination and download limits to alternatives.
    private static String rendition(JSONObject images, String fallback, String... names) throws IOException {
        for (String name : names) {
            JSONObject image = images.optJSONObject(name);
            if (image == null || image.isNull("url")) continue;
            String url = image.optString("url");
            if (!url.isBlank()) return checked(url, true);
        }
        if (fallback != null) return fallback;
        throw new IOException("Missing GIF image");
    }

    static List<Item> parse(String json) throws JSONException, IOException {
        JSONArray data = new JSONObject(json).getJSONArray("data");
        if (data.length() > PAGE) throw new IOException("Unexpected result count");
        List<Item> items = new ArrayList<>(data.length());
        for (int i = 0; i < data.length(); ++i) {
            JSONObject result = data.getJSONObject(i), images = result.getJSONObject("images");
            String title = result.optString("title", "");
            String preview = rendition(images, null, "fixed_height_small", "fixed_width_small", "fixed_height", "downsized");
            String full = rendition(images, preview, "downsized", "fixed_height", "fixed_width");
            items.add(new Item(title.isBlank() ? "GIPHY result " + (i + 1) : title,
                    preview, full, checked(result.getString("url"), false)));
        }
        return items;
    }

    static final class Failure extends IOException {
        final boolean openSettings;
        Failure(String message, boolean openSettings) {
            super(message);
            this.openSettings = openSettings;
        }
    }

    static List<Item> search(Context context, String query, int offset) throws IOException, JSONException {
        SecretStore saved = SecretStore.gifs(context);
        boolean personal = saved.status(API) == SecretStore.Status.SAVED;
        String key = personal ? saved.get(API) : BuildConfig.GIPHY_API_KEY;
        if (key == null || key.isEmpty()) throw new Failure("Check your GIPHY key in Settings", true);
        return parse(new String(get(url(query, key, offset), 1 << 20, personal), StandardCharsets.UTF_8));
    }

    record Image(Drawable drawable, int length) {}

    static Image decode(Context host, Item item, boolean small) throws IOException {
        byte[] bytes = image(host, small ? item.preview : item.full, small);
        Drawable d = ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes)),
                (decoder, info, source) -> {
                    int edge = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                    int target = small ? 240 : 560;
                    if (edge > target) decoder.setTargetSampleSize((edge + target - 1) / target);
                });
        return new Image(d, bytes.length);
    }

    static void checkSource(String source) throws IOException {
        if (!source.matches("gifs/[a-z]+\\.gif")) checked(source, true);
    }

    static byte[] image(Context c, String source, boolean preview) throws IOException {
        checkSource(source);
        int limit = preview ? 1 << 20 : MAX_BYTES;
        byte[] bytes;
        if (source.startsWith("gifs/")) {
            try (var in = c.getAssets().open(source)) { bytes = AppData.readBounded(in, limit); }
        } else bytes = get(source, limit, false);
        validate(bytes, preview ? 512 : 2048);
        return bytes;
    }

    static void validate(byte[] bytes, int max) throws IOException {
        if (bytes.length < 14 || bytes[0] != 'G' || bytes[1] != 'I' || bytes[2] != 'F'
                || bytes[3] != '8' || bytes[4] != '9' && bytes[4] != '7' || bytes[5] != 'a')
            throw new IOException("Invalid GIF");
        for (int i = 6; i <= 8; i += 2) {
            int side = (bytes[i] & 255) | ((bytes[i + 1] & 255) << 8);
            if (side == 0 || side > max) throw new IOException("Invalid GIF size");
        }
    }

    private static byte[] get(String url, int limit, boolean personal) throws IOException {
        if (Thread.currentThread().isInterrupted()) throw new InterruptedIOException();
        HttpURLConnection conn = (HttpURLConnection) URI.create(url).toURL().openConnection();
        try {
            conn.setInstanceFollowRedirects(false);
            conn.setUseCaches(false);
            conn.setConnectTimeout(5000);
            conn.setReadTimeout(7000);
            int status = conn.getResponseCode();
            if (status == 429) throw new Failure("GIPHY limit reached. Try later.", false);
            if (status == 401 || status == 403)
                throw new Failure(personal ? "Check your GIPHY key in Settings"
                        : "GIPHY access unavailable. Try again later.", personal);
            if (status != 200 || conn.getContentLengthLong() > limit) throw new IOException("GIF unavailable");
            try (var in = conn.getInputStream()) { return AppData.readBounded(in, limit); }
        } finally { conn.disconnect(); }
    }
}
