package supply.notes.devkeyboard;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.os.ProxyFileDescriptorCallback;
import android.os.storage.StorageManager;
import android.provider.OpenableColumns;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.LinkedHashMap;
import java.util.UUID;

/** Only selected images get a URI. The receiver can seek, without an on-disk cache. */
public final class GifProvider extends ContentProvider {
    static final String MIME = "image/gif";
    private static final LinkedHashMap<Uri, byte[]> transfers = new LinkedHashMap<>();
    private static Handler reader;

    static synchronized Uri offer(Context c, byte[] bytes) {
        Uri uri = new Uri.Builder().scheme("content").authority(c.getPackageName() + ".gifs")
                .appendPath(UUID.randomUUID().toString()).appendPath("reaction.gif").build();
        if (transfers.size() == 3) transfers.remove(transfers.keySet().iterator().next());
        transfers.put(uri, bytes);
        new Handler(Looper.getMainLooper()).postDelayed(() -> discard(uri), 120_000);
        return uri;
    }

    static synchronized void discard(Uri uri) { transfers.remove(uri); }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) { return MIME; }

    @Override public Cursor query(Uri uri, String[] projection, String sel, String[] args, String order) {
        String[] columns = projection != null ? projection : new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
        MatrixCursor cursor = new MatrixCursor(columns);
        byte[] bytes;
        synchronized (GifProvider.class) { bytes = transfers.get(uri); }
        if (bytes != null) {
            var row = cursor.newRow();
            for (String column : columns) {
                if (OpenableColumns.DISPLAY_NAME.equals(column)) row.add("reaction.gif");
                else if (OpenableColumns.SIZE.equals(column)) row.add(bytes.length);
                else row.add(null);
            }
        }
        return cursor;
    }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        byte[] bytes;
        synchronized (GifProvider.class) {
            bytes = transfers.get(uri);
            if (!"r".equals(mode) || bytes == null) throw new FileNotFoundException();
            if (reader == null) {
                HandlerThread thread = new HandlerThread("hyvel-gif-reader");
                thread.start();
                reader = new Handler(thread.getLooper());
            }
        }
        try {
            return getContext().getSystemService(StorageManager.class).openProxyFileDescriptor(
                    ParcelFileDescriptor.MODE_READ_ONLY, new ProxyFileDescriptorCallback() {
                        @Override public long onGetSize() { return bytes.length; }
                        @Override public int onRead(long offset, int size, byte[] data) {
                            if (offset >= bytes.length) return 0;
                            int n = Math.min(size, bytes.length - (int) offset);
                            System.arraycopy(bytes, (int) offset, data, 0, n);
                            return n;
                        }
                        @Override public void onRelease() {}
                    }, reader);
        } catch (IOException e) { throw new FileNotFoundException(); }
    }

    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
}
