package supply.notes.devkeyboard;

import org.json.JSONException;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * The stored settings as the settings screen reads and changes them. Each
 * change is checked by the Rust model (which also fills in every default)
 * and stored at once. Keys name the JSON fields; `voice.x` is inside `voice`.
 */
final class UserSettings {
    private final ConfigStore store;
    private JSONObject values;
    private long version;
    private int packCount;

    UserSettings(ConfigStore store) {
        this.store = store;
        load();
    }

    private void load() {
        String stored = store.read();
        version = store.version();
        values = canonical(stored);
        if (values == null) values = canonical("{}");
        if (values == null) values = new JSONObject();
    }

    /** Every default filled in, or null when the model rejects them. */
    private JSONObject canonical(String json) {
        try {
            JSONObject r = NativeCore.ask("settings", "settings", json);
            packCount = r.optInt("pack_count");
            return r.getBoolean("ok") ? new JSONObject(r.getString("settings")) : null;
        } catch (JSONException e) {
            return null;
        }
    }

    /** Stored elsewhere meanwhile: true when reloaded. */
    boolean reloadIfChanged() {
        if (store.version() == version) return false;
        load();
        return true;
    }

    /** The object holding `key` (empty when its section is missing). */
    private JSONObject section(String key) {
        int dot = key.indexOf('.');
        JSONObject s = dot < 0 ? values : values.optJSONObject(key.substring(0, dot));
        return s == null ? new JSONObject() : s;
    }

    private static String field(String key) {
        return key.substring(key.indexOf('.') + 1);
    }

    String get(String key) { return section(key).optString(field(key)); }

    boolean bool(String key) { return section(key).optBoolean(field(key)); }

    int integer(String key) { return section(key).optInt(field(key)); }

    java.util.List<String> languages() {
        return TypingLanguage.codes(values.optJSONArray("languages"));
    }

    String packSummary() {
        return packs().size() + " of " + packCount + " enabled";
    }

    java.util.List<String> packOrder() {
        return TypingLanguage.codes(values.optJSONArray("pack_order"));
    }

    java.util.Set<String> packs() {
        JSONArray saved = values.optJSONArray("word_packs");
        java.util.Set<String> ids = new java.util.LinkedHashSet<>();
        if (saved != null) for (int i = 0; i < saved.length(); i++) ids.add(saved.optString(i));
        return ids;
    }

    String setPack(String id, boolean enabled) {
        reloadIfChanged();
        java.util.Set<String> ids = packs();
        if (enabled) ids.add(id); else ids.remove(id);
        return set("word_packs", new JSONArray(ids));
    }

    /** A copy of object `key` (empty when missing). */
    JSONObject object(String key) {
        JSONObject o = section(key).optJSONObject(field(key));
        try {
            return new JSONObject(o == null ? "{}" : o.toString());
        } catch (JSONException e) {
            return new JSONObject();
        }
    }

    /** Every setting, as the native core reads them. */
    String json() { return values.toString(); }

    /** Null when stored, else the reason (nothing changed). */
    String set(String key, Object value) {
        return set(key, value, null);
    }

    /** A preset and its overrides must reach disk together. */
    String setTheme(String name, JSONObject custom) {
        return set("theme", name, custom);
    }

    private String set(String key, Object value, JSONObject custom) {
        // Another settings window can be open alongside this one.
        reloadIfChanged();
        try {
            JSONObject next = new JSONObject(values.toString());
            int dot = key.indexOf('.');
            (dot < 0 ? next : next.getJSONObject(key.substring(0, dot))).put(field(key), value);
            // A lone predictive keyboard had no start-mode choice. Let Rust select
            // Automatic if the new list can mix, keeping an explicit start otherwise.
            if (key.equals("languages") && languages().size() == 1
                    && !TypingLanguage.get(get("language")).model().isEmpty()) next.put("language", "auto");
            if (custom != null) next.put("theme_custom", custom);
            return store(next.toString(), ConfigStore.Discard.NONE);
        } catch (JSONException e) {
            return e.toString();
        }
    }

    /** Engine and consent change together. Never transfer local approval to a provider. */
    String setVoice(String engine, boolean accepted) {
        reloadIfChanged();
        try {
            JSONObject next = new JSONObject(values.toString());
            JSONObject voice = next.getJSONObject("voice").put("engine", engine).put("enabled", false).put("consent_version", 0);
            if (!SpeechLanguages.supports(engine, voice.optString("languages"))) {
                voice.put("languages", "auto");
            }
            JSONObject r = NativeCore.ask("voice_consent", "settings", next.toString(), "accepted", accepted);
            if (!r.getBoolean("ok")) return r.optString("error");
            boolean wasOn = bool("voice.enabled");
            ConfigStore.Discard discard = ConfigStore.Discard.NONE;
            if (accepted != wasOn) discard = ConfigStore.Discard.ALL;
            else if (!engine.equals(get("voice.engine"))) discard = ConfigStore.Discard.DRAFT;
            return store(r.getString("settings"), discard);
        } catch (JSONException e) {
            return e.toString();
        }
    }

    /** The configured HTTPS endpoint the API key belongs to, or null when it is not valid. */
    String voiceEndpoint() {
        try {
            JSONObject u = NativeCore.ask("voice_url", "settings", values.toString());
            if (!u.getBoolean("ok")) return null;
            String url = u.getString("url");
            return url.substring(0, url.length() - "/audio/transcriptions".length());
        } catch (JSONException e) {
            return null;
        }
    }

    /** Check `next` with the model and store its canonical form; null, or why nothing changed. */
    private String store(String next, ConfigStore.Discard discard) throws JSONException {
        JSONObject r = NativeCore.ask("settings", "settings", next);
        if (!r.getBoolean("ok")) return r.optString("error");
        String canonical = r.getString("settings");
        String err = store.save(canonical, discard);
        if (err != null) return err;
        values = new JSONObject(canonical);
        version = store.version();
        return null;
    }
}
