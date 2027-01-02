package supply.notes.hyvel;

import android.database.Cursor;
import android.database.DatabaseUtils;
import android.database.sqlite.SQLiteDatabase;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.GeneralSecurityException;
import java.security.Key;
import java.security.SecureRandom;
import java.util.Arrays;

import javax.crypto.spec.SecretKeySpec;

final class Dictations {
    private static final String KEY = "dictations-key";
    private static final int MAX = 512 * 1024;
    private static final long ROOM = 128L << 20;
    private static volatile long deleted;
    private final long opened = deleted;
    private SQLiteDatabase db;
    private final Vault vault;
    private final String keep;
    private Key key;

    Dictations(Vault vault, String keep) {
        this.vault = vault;
        this.keep = keep;
    }

    SQLiteDatabase open() throws IOException {
        db = SQLiteDatabase.openDatabase(vault.file("dictations.db"), new SQLiteDatabase.OpenParams.Builder()
                .addOpenFlags(SQLiteDatabase.CREATE_IF_NECESSARY).setJournalMode("DELETE").build());
        try {
            if (DatabaseUtils.longForQuery(db, "PRAGMA secure_delete=ON", null) != 1) throw new IOException();
            if (key != null) return db;
            byte[] data = vault.history(KEY);
            if (data != null) use(data);
            else if (db.getVersion() != 0 && count() != 0) {
                db.close();
                vault.aside("dictations.db");
                deleted++;
                vault.history("suggestions");
                return open();
            }
            move();
            if (!keep.equals("all")) shorten();
            return db;
        } catch (Throwable bad) { if (db.isOpen()) db.close(); throw bad; }
    }

    private void use(byte[] data) {
        key = new SecretKeySpec(data, "AES");
        Arrays.fill(data, (byte) 0);
    }

    private void move() throws IOException {
        if (db.getVersion() == 0) {
            db.beginTransaction();
            try {
                db.execSQL("CREATE TABLE said(stamp INTEGER UNIQUE, recorded INTEGER, entry BLOB NOT NULL)");
                db.execSQL("CREATE TABLE totals(n INTEGER, bytes INTEGER)");
                db.execSQL("INSERT INTO totals VALUES(0,0)");
                db.execSQL("CREATE TRIGGER added AFTER INSERT ON said BEGIN UPDATE totals SET n=n+1, bytes=bytes+length(new.entry); END");
                db.execSQL("CREATE TRIGGER removed AFTER DELETE ON said BEGIN UPDATE totals SET n=n-1, bytes=bytes-length(old.entry); END");
                db.execSQL("CREATE TRIGGER changed AFTER UPDATE ON said BEGIN UPDATE totals SET bytes=bytes+length(new.entry)-length(old.entry); END");
                db.setVersion(1);
                db.setTransactionSuccessful();
            } finally { db.endTransaction(); }
            Moving.did.run();
        }
        File old = vault.file("transcripts");
        if (!old.exists()) return;
        JSONArray list;
        try {
            if (old.length() > 5L << 20) throw new JSONException("");
            byte[] data = vault.history("transcripts");
            if (data == null) return;
            list = new JSONArray(new String(data, StandardCharsets.UTF_8));
            if (list.length() > 20) throw new JSONException("");
            long first = Math.max(100, old.lastModified());
            JSONArray oldest = new JSONArray();
            for (int i = list.length() - 1; i >= 0; i--) oldest.put(list.getJSONObject(i).put("stamp", first - i));
            list = oldest;
        } catch (JSONException bad) {
            vault.aside("transcripts");
            return;
        }
        if (count() == 0) save(list, false);
        Files.delete(old.toPath());
        Moving.did.run();
    }

    private static String name(long stamp) { return "said-" + stamp; }

    void save(JSONArray list, boolean editing) throws IOException {
        if (key == null) {
            byte[] data = new byte[32];
            new SecureRandom().nextBytes(data);
            vault.write(KEY, "", data, data.length);
            Moving.did.run();
            use(data);
        }
        db.beginTransaction();
        try {
            for (int i = 0; i < list.length(); i++) {
                JSONObject row = list.getJSONObject(i);
                long stamp = row.getLong("stamp");
                if (row.optString("original").trim().isEmpty()) continue;
                long at = time(row, stamp);
                if (!editing && at == stamp) {
                    while (DatabaseUtils.longForQuery(db, "SELECT count(*) FROM said WHERE stamp=?", new String[]{Long.toString(stamp)}) != 0) stamp++;
                    row.put("stamp", stamp);
                }
                byte[] text = Errands.bytes(row.toString());
                if (stamp <= 0 || text.length > MAX) throw new IOException();
                byte[] sealed = Vault.seal(key, name(stamp), text, text.length);
                if (editing) db.execSQL("UPDATE said SET entry=? WHERE stamp=?", new Object[]{sealed, stamp});
                else db.execSQL("INSERT INTO said VALUES(?,?,?) ON CONFLICT(stamp) DO UPDATE SET entry=excluded.entry", new Object[]{stamp, at, sealed});
                Moving.did.run();
            }
            shorten();
            db.setTransactionSuccessful();
        } catch (JSONException | GeneralSecurityException e) { throw new IOException(e); }
        finally { db.endTransaction(); }
        Moving.did.run();
    }

    static long time(JSONObject row, long stamp) {
        JSONObject d = row.optJSONObject("detail");
        return d == null || d.optLong("at") == 0 ? stamp : d.optLong("at");
    }

    void delete(long stamp) { db.execSQL("DELETE FROM said WHERE stamp=?", new Object[]{stamp}); }

    static synchronized void clear(Vault vault) throws IOException {
        deleted++;
        File file = vault.file("dictations.db");
        if (file.exists() && !SQLiteDatabase.deleteDatabase(file)) throw new IOException();
        vault.drop(KEY);
        vault.drop("transcripts");
        vault.drop("unreadable-");
        vault.drop("suggestions");
    }

    private static long oldest() { return System.currentTimeMillis() - 30L * 86400000; }

    long count() { return DatabaseUtils.longForQuery(db, "SELECT n FROM totals", null); }

    long beforeMonth() { return DatabaseUtils.longForQuery(db, "SELECT count(*) FROM said WHERE recorded<=?", new String[]{Long.toString(oldest())}); }

    private void shorten() {
        if (keep.equals("month")) db.execSQL("DELETE FROM said WHERE recorded<=?", new Object[]{oldest()});
        int most = keep.equals("all") || keep.equals("month") ? 50000 : 20;
        long excess = count() - most;
        if (excess > 0) db.execSQL("DELETE FROM said WHERE rowid IN (SELECT rowid FROM said ORDER BY rowid LIMIT ?)", new Object[]{excess});
        while (DatabaseUtils.longForQuery(db, "SELECT bytes FROM totals", null) > ROOM) {
            db.execSQL("DELETE FROM said WHERE rowid=(SELECT min(rowid) FROM said)");
        }
    }

    long stamp;
    private long before = Long.MAX_VALUE;
    String text;
    JSONObject item;
    int lost;
    private int index, size;
    private final long[] stamps = new long[256];
    private final byte[][] entries = new byte[256][];
    private boolean done;

    private boolean batch(long since, int take) throws IOException {
        synchronized (Dictations.class) {
            if (done || opened != deleted) return false;
            index = size = 0;
            String[] args = { Long.toString(since), Long.toString(before), Integer.toString(take) };
            try (var connection = open(); Cursor rows = connection.rawQuery(
                    "SELECT stamp,entry,rowid FROM said WHERE recorded>=? AND rowid<? ORDER BY rowid DESC LIMIT ?", args)) {
                int bytes = 0;
                while (bytes < MAX && rows.moveToNext()) {
                    before = rows.getLong(2);
                    stamps[size] = rows.getLong(0);
                    entries[size] = rows.getBlob(1);
                    bytes += entries[size++].length;
                }
                done = size < take && bytes < MAX;
                return size != 0;
            }
        }
    }

    boolean next(long since, int limit) throws IOException {
        while (limit > 0 && opened == deleted) {
            if (index == size && !batch(since, Math.min(256, limit))) return false;
            stamp = stamps[index];
            byte[] sealed = entries[index];
            entries[index++] = null;
            try {
                if (sealed.length < 28 || sealed.length > MAX + 28) { lost++; continue; }
                text = new String(Vault.open(key, sealed, name(stamp)), StandardCharsets.UTF_8);
                item = new JSONObject(text);
                if (item.getLong("stamp") == stamp && !item.optString("original").isEmpty()) return opened == deleted;
            } catch (GeneralSecurityException | JSONException | IllegalArgumentException bad) {}
            lost++;
        }
        return false;
    }
}
