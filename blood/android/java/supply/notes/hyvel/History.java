package supply.notes.hyvel;

import android.content.Context;
import android.database.sqlite.SQLiteException;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.io.OutputStream;
import java.io.ByteArrayOutputStream;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;
import java.util.HashMap;
import java.util.Locale;

final class History {
    private final Context context;
    private final Vault vault;

    History(Context context) {
        this.context = context;
        vault = new Vault(context);
    }

    static JSONObject voice(Context context) { return voice(context, true); }

    private static JSONObject voice(Context context, boolean reading) {
        try {
            JSONObject all = new JSONObject(Errands.stored(context));
            JSONObject voice = all.optJSONObject("voice");
            if (voice != null && (!reading || !all.optString("_discard_dictation").equals("all"))) return voice;
        } catch (JSONException ignored) {}
        return new JSONObject();
    }

    static JSONObject agreed(Context context, String endpoint, int level) throws IOException {
        JSONObject v = voice(context, false);
        String url = v.optString("endpoint", "https://api.openai.com/v1").strip().replaceAll("/+$", "");
        if (!v.optBoolean("enabled") || !v.optString("engine", "cloud").equals("cloud") || v.optInt("consent_version") < level ||
                !url.equals(endpoint)) throw new IOException();
        return v;
    }

    private Dictations entries() {
        JSONObject settings = voice(context, false);
        return new Dictations(vault, settings.optBoolean("enabled") ? settings.optString("keep") : "all");
    }

    private boolean empty() { return !vault.file("dictations.db").exists() && !vault.file("transcripts").exists(); }

    void save(String text) throws IOException {
        if (!voice(context, false).optBoolean("enabled")) throw new IOException();
        if (text.startsWith("-")) {
            try { long id = Long.parseLong(text.substring(1)); if (id <= 0) throw new IOException(); delete(id); }
            catch (NumberFormatException bad) { throw new IOException(bad); }
            return;
        }
        change(text, 0);
    }

    private void change(String text, long remove) throws IOException {
        synchronized (Dictations.class) {
            Dictations all = entries();
            try (var db = all.open()) {
                if (remove > 0) all.delete(remove);
                else {
                    boolean editing = text.startsWith("=");
                    all.save(editing ? new JSONArray().put(new JSONObject(text.substring(1))) : new JSONArray(text), editing);
                }
            } catch (JSONException | SQLiteException e) { throw new IOException(e); }
        }
    }

    void delete(long stamp) throws IOException {
        try {
            JSONObject words = new JSONObject(vault.text("draft", "", "{}")).optJSONObject("words");
            if (words != null) {
                long id = words.optLong("stamp");
                if (stamp != 0 && id == 0) {
                    String original = words.getString("original");
                    Dictations all = entries();
                    for (int i = 0; i < 20 && all.next(0, 20); i++) {
                        if (original.equals(all.item.getString("original"))) { id = all.stamp; break; }
                    }
                }
                if (stamp == 0 || stamp == id) {
                    vault.drop("draft");
                    vault.drop("sound");
                }
            }
        } catch (IOException | JSONException ignored) { if (stamp == 0) vault.drop("draft"); }
        if (stamp > 0) change("", stamp);
        else Dictations.clear(vault);
    }

    long count(boolean beforeMonth) throws IOException {
        synchronized (Dictations.class) {
            if (empty()) return 0;
            Dictations all = entries();
            try (var db = all.open()) { return beforeMonth ? all.beforeMonth() : all.count(); }
            catch (SQLiteException e) { throw new IOException(e); }
        }
    }

    String recent() throws IOException {
        if (empty() || !voice(context).optBoolean("enabled")) return "[]";
        Dictations all = entries();
        try {
            JSONArray rows = new JSONArray();
            while (rows.length() < 20 && all.next(0, 20)) rows.put(all.item);
            return rows.toString();
        } catch (SQLiteException e) { throw new IOException(e); }
    }

    private static boolean matches(JSONObject row, String query) {
        if (query.isEmpty()) return true;
        JSONObject d = row.optJSONObject("detail");
        for (String field : new String[]{"original", "cleaned", "heard", "written", "app", "model", "provider"}) {
            JSONObject source = row.has(field) ? row : d;
            if (source != null && source.optString(field, "").toLowerCase(Locale.ROOT).contains(query)) return true;
        }
        return false;
    }

    private String label(String app) {
        if (app.isEmpty()) return "";
        try {
            var pm = context.getPackageManager();
            String label = pm.getApplicationLabel(pm.getApplicationInfo(app, 0)).toString().strip();
            if (!label.isEmpty() && label.length() <= 80 && !label.contains("\n")) return label;
        } catch (android.content.pm.PackageManager.NameNotFoundException | RuntimeException ignored) {}
        return app;
    }

    String page(String search, int offset) throws IOException, JSONException {
        SimpleDateFormat day = new SimpleDateFormat("d MMMM yyyy");
        SimpleDateFormat title = new SimpleDateFormat("d MMMM, HH:mm");
        SimpleDateFormat time = new SimpleDateFormat("HH:mm");
        String query = search.toLowerCase(Locale.ROOT);
        JSONArray rows = new JSONArray();
        var labels = new HashMap<String, String>();
        int left = 256 << 10;
        JSONObject result = new JSONObject().put("rows", rows);
        if (!empty() && voice(context).optBoolean("enabled")) {
            Dictations all = entries();
            while (all.next(0, search.isEmpty() ? 31 : 256)) {
                JSONObject detail = all.item.optJSONObject("detail");
                String id = detail == null ? "" : detail.optString("app");
                String app = labels.get(id);
                if (app == null) labels.put(id, app = label(id));
                if ((!matches(all.item, query) && !app.toLowerCase(Locale.ROOT).contains(query)) || offset-- > 0) continue;
                if (left <= 0 || rows.length() >= 30) { result.put("more", true); break; }
                Date at = new Date(Dictations.time(all.item, all.stamp));
                rows.put(new JSONObject().put("day", day.format(at)).put("time", time.format(at)).put("title", title.format(at)).put("app", app).put("item", all.item));
                left -= all.text.length();
            }
        }
        return result.toString();
    }

    String guide() { return Errands.asset(context, "GUIDE.md").replace("APPLICATION_ID", context.getPackageName()); }

    String words() throws IOException {
        File file = Lexicon.file(context);
        if (!file.exists()) return "{\"version\":2,\"accepted\":{}}";
        if (file.length() > 4 << 20) throw new IOException();
        String words = Errands.read(file);
        if (words.isEmpty()) throw new IOException();
        return words;
    }

    int stream(OutputStream out, long since, int limit, String search, boolean computer, int room) throws IOException {
        String query = search.toLowerCase(Locale.ROOT);
        if (empty()) return 0;
        Dictations all = entries();
        int n = 0;
        while (n < limit && all.next(since, search.isEmpty() ? limit : 256)) {
            if (!matches(all.item, query)) continue;
            Agent.check(context, computer);
            byte[] data = Errands.bytes(all.text);
            if (data.length + 1 > room) break;
            room -= data.length + 1;
            out.write(data);
            out.write('\n');
            n++;
        }
        return all.lost;
    }

    void archive(OutputStream out) throws IOException {
        Agent.check(context, false);
        try (ZipOutputStream zip = new ZipOutputStream(out)) {
            zip.putNextEntry(new ZipEntry("words.json"));
            zip.write(Errands.bytes(words()));
            zip.putNextEntry(new ZipEntry("dictations.jsonl"));
            int lost = stream(zip, 0, 50000, "", false, Integer.MAX_VALUE);
            zip.putNextEntry(new ZipEntry("GUIDE.md"));
            zip.write(Errands.bytes(guide() + "\nUnreadable dictations left out of this export: " + lost + "\n"));
        }
    }

    String sample() throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        stream(out, 0, 100, "", false, 64000);
        if (out.size() == 0) return "";
        byte[] words = Errands.bytes(words());
        if (words.length <= 16000) out.write(words);
        return out.toString("UTF-8");
    }
}
