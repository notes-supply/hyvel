package supply.notes.hyvel;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.graphics.Canvas;
import android.graphics.ImageDecoder;
import android.graphics.Path;
import android.graphics.drawable.AnimatedImageDrawable;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputContentInfo;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** The pictures of the GIF panel by their numbers, GIPHY's answers, and handing a GIF to an app. Blood decides which. */
final class Gifs implements Player.Pictures {
    private static final String TYPE = "image/gif", GIPHY = "https://api.giphy.com/v1/gifs/search";
    /** GIPHY's own mark, as `POWERED` in `gif_panel.blood`. */
    private static final int MARK = 1;

    private final Context c;
    private final Keys keys;
    private final ExecutorService work = Executors.newFixedThreadPool(2);
    private final Handler main = new Handler(Looper.getMainLooper());
    private final java.util.Map<Integer, Drawable> pictures = new java.util.HashMap<>();
    /** Wanted, and not dropped again meanwhile. */
    private final java.util.Set<Integer> wanted = java.util.concurrent.ConcurrentHashMap.newKeySet();
    private final Path edge = new Path();

    Gifs(Context c, Keys keys) {
        this.c = c;
        this.keys = keys;
        load(MARK, "giphy.png", true);
    }

    void close() { work.shutdownNow(); }

    /** Whether GIPHY can be asked. */
    void look() {
        list();
        KeyboardService.DISK.execute(() -> {
            boolean has = false;
            try { has = key() != null; } catch (IOException e) { /* No key that can be used. */ }
            keys.later(Core.KEYED, has ? 1 : 0, 0, "");
        });
    }

    /** Which of Hyvel's own are here. */
    void list() {
        KeyboardService.DISK.execute(() -> {
            String[] all = Fetch.dir(c).list((dir, name) -> name.endsWith(".gif"));
            if (all != null) keys.later(Core.OWN_GIFS, 0, 0, String.join("\0", all));
        });
    }

    private String key() throws IOException {
        byte[] key = new Vault(c).read("gif key", GIPHY);
        // A person's own key goes first.
        return key != null ? new String(key, StandardCharsets.UTF_8) : Giphy.KEY.isEmpty() ? null : Giphy.KEY;
    }

    void ask(int ticket, String address) {
        work.execute(() -> {
            String json = "", trouble = "";
            try { json = new String(get(address + "&api_key=" + URLEncoder.encode(String.valueOf(key()), "UTF-8"), 1 << 20), StandardCharsets.UTF_8); }
            catch (IOException e) { trouble = e.getMessage() != null && e.getMessage().startsWith("!") ? e.getMessage().substring(1) : "Couldn’t load GIFs. Tap to retry"; }
            keys.later(Core.GIFS, ticket, 0, json + '\0' + trouble);
        });
    }

    void load(int number, String source, boolean small) {
        wanted.add(number);
        work.execute(() -> {
            try {
                if (!wanted.contains(number)) return;
                byte[] bytes = bytes(c, source, small ? 1 << 20 : 4 << 20);
                Drawable d = ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes)), (decoder, info, s) -> {
                    int most = Math.max(info.getSize().getWidth(), info.getSize().getHeight()), room = small ? 240 : 560;
                    if (most > room) decoder.setTargetSampleSize((most + room - 1) / room);
                });
                main.post(() -> show(number, d));
            } catch (IOException e) { /* Its name stays in its place. */ }
        });
    }

    private void show(int number, Drawable d) {
        if (!wanted.contains(number)) return;
        d.setBounds(0, 0, d.getIntrinsicWidth(), d.getIntrinsicHeight());
        pictures.put(number, d);
        if (d instanceof AnimatedImageDrawable moving && android.animation.ValueAnimator.areAnimatorsEnabled()) moving.start();
        keys.tell(Core.PICTURE, number, 0, "");
    }

    void drop(int number) {
        wanted.remove(number);
        if (pictures.remove(number) instanceof AnimatedImageDrawable moving) moving.stop();
    }

    boolean has(Drawable d) { return pictures.containsValue(d); }

    @Override public void draw(Canvas on, int number, float x, float y, float w, float h, float radius) {
        Drawable d = pictures.get(number);
        if (d == null) return;
        // Android may have made another view since.
        d.setCallback(keys.surface);
        float size = Math.min(w / d.getIntrinsicWidth(), h / d.getIntrinsicHeight());
        on.save();
        on.translate(x + (w - size * d.getIntrinsicWidth()) / 2, y + (h - size * d.getIntrinsicHeight()) / 2);
        on.scale(size, size);
        edge.rewind();
        edge.addRoundRect(0, 0, d.getIntrinsicWidth(), d.getIntrinsicHeight(), radius / size, radius / size, Path.Direction.CW);
        on.clipPath(edge);
        d.draw(on);
        on.restore();
    }

    /** One of Hyvel's own, one of GIPHY's own addresses, which Blood has checked, or GIPHY's mark. */
    private static byte[] bytes(Context c, String source, int most) throws IOException {
        if (source.startsWith("https://")) return get(source, most);
        if (!source.endsWith(".gif")) try (InputStream in = c.getAssets().open(source)) { return in.readAllBytes(); }
        ByteBuffer file = Fetch.open(c, source);
        if (file == null) throw new IOException("not here");
        byte[] all = new byte[file.remaining()];
        file.get(all);
        return all;
    }

    /** A message that starts with "!" is for the person. */
    private static byte[] get(String url, int most) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        try {
            c.setInstanceFollowRedirects(false);
            c.setUseCaches(false);
            c.setConnectTimeout(5000);
            c.setReadTimeout(7000);
            int status = c.getResponseCode();
            if (status == 429) throw new IOException("!GIPHY limit reached. Try later.");
            if (status == 401 || status == 403) throw new IOException("!Check your GIPHY key in Settings");
            if (status != 200) throw new IOException("status");
            try (InputStream in = c.getInputStream()) {
                byte[] all = in.readNBytes(most + 1);
                if (all.length > most) throw new IOException("too large");
                return all;
            }
        } finally { c.disconnect(); }
    }

    /** Into the field if it takes pictures, or else to another app. */
    void give(String source, boolean share) {
        InputConnection to = keys.field();
        work.execute(() -> {
            try {
                File dir = new File(c.getCacheDir(), "gifs"), file = new File(dir, UUID.randomUUID() + ".gif");
                dir.mkdirs();
                File[] old = dir.listFiles();
                if (old != null) for (File f : old) if (f.lastModified() < System.currentTimeMillis() - 86_400_000) f.delete();
                Files.write(file.toPath(), bytes(c, source, 4 << 20));
                Uri uri = new Uri.Builder().scheme("content").authority(c.getPackageName() + ".gifs").appendPath(file.getName()).build();
                main.post(() -> {
                    if (!share && to == keys.field() && to != null && to.commitContent(new InputContentInfo(uri, new ClipDescription("GIF", new String[] {TYPE}), null), InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null)) return;
                    Intent send = new Intent(Intent.ACTION_SEND).setType(TYPE).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    send.setClipData(ClipData.newRawUri("GIF", uri));
                    c.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                });
            } catch (IOException e) { keys.sayLater("Couldn’t insert this GIF"); }
        });
    }

    /** Hands out the GIFs above, each only to the app it was given to. */
    public static final class Shared extends ContentProvider {
        private File file(Uri uri) {
            String name = String.valueOf(uri.getLastPathSegment());
            return name.matches("[0-9a-f-]{36}\\.gif") ? new File(new File(getContext().getCacheDir(), "gifs"), name) : null;
        }

        @Override public boolean onCreate() { return true; }
        @Override public String getType(Uri uri) { return TYPE; }
        @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
            if (!mode.equals("r") || file(uri) == null) throw new FileNotFoundException();
            return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
        }
        @Override public Cursor query(Uri uri, String[] columns, String where, String[] with, String order) {
            MatrixCursor out = new MatrixCursor(columns != null ? columns : new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
            if (file(uri) != null) out.newRow().add(OpenableColumns.DISPLAY_NAME, "reaction.gif").add(OpenableColumns.SIZE, file(uri).length());
            return out;
        }
        @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
        @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
        @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
    }
}
