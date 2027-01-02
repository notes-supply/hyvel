package supply.notes.hyvel;

import android.app.KeyguardManager;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.Binder;
import android.os.ParcelFileDescriptor;

import org.json.JSONObject;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.OutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class Agent extends ContentProvider {
    private static final ExecutorService work = Executors.newFixedThreadPool(2);

    static void check(Context c, boolean computer) {
        JSONObject v = History.voice(c);
        KeyguardManager guard = c.getSystemService(KeyguardManager.class);
        if (!v.optBoolean("enabled") || computer && !v.optBoolean("computer") || guard.isDeviceLocked() ||
                guard.isDeviceSecure() && guard.isKeyguardLocked()) throw new SecurityException();
    }

    static boolean offer(Context c, String text, boolean computer) throws IOException {
        if (Core.suggestions(Errands.bytes(text)) == 0) throw new IOException();
        synchronized (Dictations.class) {
            check(c, computer);
            Vault vault = new Vault(c);
            if (!vault.suggestions().isEmpty()) return false;
            vault.write("suggestions", "", text);
        }
        c.getMainExecutor().execute(() -> SettingsActivity.hear(53, 0, ""));
        return true;
    }

    static void read(Context c, Uri uri, OutputStream out) throws IOException {
        check(c, true);
        History history = new History(c);
        switch (uri.getPath()) {
            case "/guide" -> out.write(Errands.bytes(history.guide()));
            case "/words" -> out.write(Errands.bytes(history.words()));
            case "/dictations" -> {
                String after = uri.getQueryParameter("since"), n = uri.getQueryParameter("limit"), query = uri.getQueryParameter("search");
                long since = after == null ? 0 : Long.parseLong(after);
                int limit = n == null ? 50000 : Integer.parseInt(n);
                if (since < 0 || limit < 0 || limit > 50000 || query != null && query.length() > 256) throw new IOException();
                history.stream(out, since, limit, query == null ? "" : query, true, Integer.MAX_VALUE);
            }
            default -> throw new FileNotFoundException();
        }
    }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (Binder.getCallingUid() != 2000) throw new SecurityException();
        Context c = getContext();
        check(c, true);
        boolean write = "/suggestions".equals(uri.getPath());
        if (write ? !mode.equals("w") : !mode.equals("r")) throw new FileNotFoundException();
        ParcelFileDescriptor[] ends;
        try { ends = ParcelFileDescriptor.createReliablePipe(); }
        catch (IOException e) { throw new FileNotFoundException(); }
        ParcelFileDescriptor mine = ends[write ? 0 : 1];
        work.execute(() -> {
            try {
                if (write) {
                    String text = Errands.text(new ParcelFileDescriptor.AutoCloseInputStream(mine), 65536);
                    mine.checkError();
                    if (!offer(c, text, true)) throw new IOException();
                } else read(c, uri, new ParcelFileDescriptor.AutoCloseOutputStream(mine));
                mine.close();
            } catch (IOException | RuntimeException e) {
                try { mine.closeWithError("Hyvel could not complete this request"); } catch (IOException ignored) {}
            }
        });
        return ends[write ? 1 : 0];
    }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) { return null; }
    @Override public Cursor query(Uri u, String[] p, String s, String[] a, String o) { throw new UnsupportedOperationException(); }
    @Override public Uri insert(Uri u, ContentValues v) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri u, String s, String[] a) { throw new UnsupportedOperationException(); }
}
