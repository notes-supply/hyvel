package supply.notes.devkeyboard;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.ParcelFileDescriptor;
import android.os.ProxyFileDescriptorCallback;
import android.os.storage.StorageManager;
import android.provider.OpenableColumns;
import android.system.ErrnoException;
import android.system.OsConstants;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.UUID;

/** Android owns the exact URI grant. It can outlive the picker, other shares and the IME process. */
public final class GifProvider extends ContentProvider {
    static final String MIME = "image/gif";
    private static final String NAME = "reaction.gif";

    // Encode the selected asset or unmodified public CDN URL as a single path segment.
    // No API request, key, search text, or persisted copy of the media.
    record Transfer(String source, int length) {
        String token() {
            return length + "." + Base64.getUrlEncoder().withoutPadding()
                    .encodeToString(source.getBytes(StandardCharsets.UTF_8));
        }

        static Transfer parse(String token) throws IOException {
            int dot = token.indexOf('.');
            if (dot <= 0) throw new IOException();
            try {
                int length = Integer.parseInt(token.substring(0, dot));
                if (length < 14 || length > GifSearch.MAX_BYTES) throw new IOException();
                byte[] raw = Base64.getUrlDecoder().decode(token.substring(dot + 1));
                String source = new String(raw, StandardCharsets.UTF_8);
                GifSearch.checkSource(source);
                return new Transfer(source, length);
            } catch (IllegalArgumentException invalid) { throw new IOException(); }
        }
    }

    static Uri offer(Context c, GifSearch.Item item, int length) {
        return new Uri.Builder().scheme("content").authority(c.getPackageName() + ".gifs")
                .appendPath(UUID.randomUUID().toString()).appendPath(new Transfer(item.full(), length).token())
                .appendPath(NAME).build();
    }

    private static Transfer resolve(Uri uri) {
        var path = uri.getPathSegments();
        if (path.size() != 3 || !NAME.equals(path.get(2))) return null;
        try { return Transfer.parse(path.get(1)); }
        catch (IOException invalid) { return null; }
    }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) { return MIME; }

    @Override public Cursor query(Uri uri, String[] projection, String sel, String[] args, String order) {
        String[] columns = projection != null ? projection : new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor cursor = new MatrixCursor(columns);
        Transfer transfer = resolve(uri);
        if (transfer != null) {
            var row = cursor.newRow();
            for (String column : columns) {
                if (OpenableColumns.DISPLAY_NAME.equals(column)) row.add(NAME);
                else if (OpenableColumns.SIZE.equals(column)) row.add(transfer.length);
                else row.add(null);
            }
        }
        return cursor;
    }

    // Loading an online selection must not block a receiver reading a bundled reaction.
    private Handler offline, online;

    private synchronized Handler reader(boolean local) {
        Handler handler = local ? offline : online;
        if (handler == null) {
            HandlerThread thread = new HandlerThread(local ? "hyvel-reactions" : "hyvel-giphy");
            thread.start();
            handler = new Handler(thread.getLooper());
            if (local) offline = handler;
            else online = handler;
        }
        return handler;
    }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        Transfer transfer = resolve(uri);
        if (!"r".equals(mode) || transfer == null) throw new FileNotFoundException();
        try {
            return getContext().getSystemService(StorageManager.class).openProxyFileDescriptor(
                    ParcelFileDescriptor.MODE_READ_ONLY, new ProxyFileDescriptorCallback() {
                        private byte[] bytes;
                        @Override public long onGetSize() { return transfer.length; }
                        @Override public int onRead(long offset, int size, byte[] data) throws ErrnoException {
                            if (offset >= transfer.length) return 0;
                            if (bytes == null) {
                                try {
                                    byte[] image = GifSearch.image(getContext(), transfer.source, false);
                                    if (image.length != transfer.length) throw new IOException();
                                    bytes = image;
                                } catch (IOException e) { throw new ErrnoException("read", OsConstants.EIO); }
                            }
                            int n = Math.min(size, bytes.length - (int) offset);
                            System.arraycopy(bytes, (int) offset, data, 0, n);
                            return n;
                        }
                        @Override public void onRelease() { bytes = null; }
                    }, reader(transfer.source.startsWith("gifs/")));
        } catch (IOException e) { throw new FileNotFoundException(); }
    }

    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
}
