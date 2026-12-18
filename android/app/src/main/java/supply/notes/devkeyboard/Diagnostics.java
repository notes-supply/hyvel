package supply.notes.devkeyboard;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.os.Build;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Explicit local report, not telemetry or a raw logcat/config export. */
final class Diagnostics {
    private static final DiagnosticLog LOG = new DiagnosticLog();
    private static final String PREFS = "hyvel-diagnostics";
    private Diagnostics() {}

    static void record(DiagnosticLog.Event event, long... values) {
        LOG.record(System.currentTimeMillis(), event, values);
    }

    /** A dictation request answered (`ok`) or failed after `totalMs`; cancelled ones are not reported. */
    static void voice(Context context, boolean cleanup, boolean ok, long totalMs) {
        try {
            LOG.voice(System.currentTimeMillis(), cleanup ? DiagnosticLog.Stage.CLEANUP : DiagnosticLog.Stage.TRANSCRIPTION,
                    ok ? DiagnosticLog.Outcome.COMPLETE : DiagnosticLog.Outcome.FAILED, totalMs);
            checkpoint(context);
        } catch (JSONException ignored) { /* fixed keys and finite integers */ }
    }

    static void beginVoice(Context context) { LOG.clearVoice(); checkpoint(context); }

    private static JSONObject capture(Context context) throws JSONException {
        return LOG.snapshot().put("captured_at_ms", System.currentTimeMillis())
                .put("app", app(context)).put("performance", Perf.summary());
    }

    /** Only lifecycle/stage checkpoints write to disk, never each touch or draw. */
    static void checkpoint(Context context) {
        try {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                    .putString("capture", capture(context).toString()).apply();
        } catch (JSONException ignored) { }
    }

    static String report(Context context) {
        try {
            JSONObject report = new JSONObject().put("report_schema", 1)
                    .put("device", new JSONObject().put("manufacturer", Build.MANUFACTURER)
                            .put("model", Build.MODEL).put("android_api", Build.VERSION.SDK_INT)
                            .put("abis", new JSONArray(java.util.Arrays.asList(Build.SUPPORTED_ABIS))))
                    .put("current_process", capture(context))
                    .put("haptics", new Haptics(context).diagnostics())
                    .put("event_value_fields", eventFields())
                    .put("recent_process_exits", exits(context));
            String saved = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("capture", "");
            if (!saved.isEmpty() && saved.length() <= 65536) {
                try { report.put("last_checkpoint", new JSONObject(saved)); }
                catch (JSONException invalidCheckpoint) { /* keep the usable live report */ }
            }
            return report.toString(2);
        } catch (JSONException e) { return "Diagnostic report unavailable"; }
    }

    private static JSONObject eventFields() throws JSONException {
        return new JSONObject()
                .put("SERVICE_CREATED", new JSONArray().put("duration_ms"))
                .put("EDITOR_STARTED", new JSONArray().put("kind_0_text_1_password_2_raw").put("private").put("restarting"))
                .put("EDITOR_FLAGS", new JSONArray().put("input_type").put("ime_options").put("effective_kind").put("field_private"))
                .put("VIEW_HIDDEN", new JSONArray().put("frames_while_shown"))
                .put("VOICE_INSERT_OBSERVED", new JSONArray().put("editor_kind").put("usable_observation"))
                .put("VOICE_INSERT_RESULT", new JSONArray().put("ipc_applied"));
    }

    static String summary(Context context) {
        try {
            JSONObject report = new JSONObject(report(context));
            JSONObject current = report.getJSONObject("current_process"), app = current.getJSONObject("app");
            StringBuilder text = new StringBuilder("Hyvel ").append(app.optString("version"))
                    .append(" · Build ").append(app.optLong("version_code"))
                    .append(app.optBoolean("debuggable") ? " · debug" : " · release")
                    .append("\n").append(app.optString("package"))
                    .append("\nAndroid ").append(Build.VERSION.RELEASE).append(" · API ").append(Build.VERSION.SDK_INT)
                    .append("\n").append(Build.MANUFACTURER).append(' ').append(Build.MODEL)
                    .append(" · ").append(android.os.Process.is64Bit() ? "64-bit" : "32-bit");
            JSONObject source = current;
            JSONObject prior = report.optJSONObject("last_checkpoint");
            if (current.getJSONArray("events").length() == 0 && prior != null) {
                source = prior;
                text.append("\nLast checkpoint · ").append(prior.getJSONObject("app").optString("version"));
            }
            JSONObject perf = source.getJSONObject("performance");
            String[] keys = {"input_to_effects_ms", "touch_handler_us", "snapshot_refresh_us", "draw_us", "context_read_ipc_us", "suggest_worker_us"};
            String[] names = {"Input → effects", "Touch handler", "Snapshot", "Drawing", "Editor read", "Prediction"};
            text.append("\n\nKeyboard · p50 / p95 / p99");
            for (int i = 0; i < keys.length; i++) {
                JSONObject metric = perf.getJSONObject(keys[i]);
                int n = metric.optInt("window_samples");
                text.append("\n").append(names[i]).append(": ");
                if (n == 0) { text.append("not measured"); continue; }
                double divisor = keys[i].endsWith("_us") ? 1000.0 : 1.0;
                text.append(String.format(java.util.Locale.ROOT, "%.2f / %.2f / %.2f ms · %d samples",
                        metric.getLong("p50") / divisor, metric.getLong("p95") / divisor,
                        metric.getLong("p99") / divisor, n));
            }
            JSONObject voice = source.getJSONObject("voice");
            text.append("\n\nLast dictation");
            for (DiagnosticLog.Stage stage : DiagnosticLog.Stage.values()) {
                JSONObject timing = voice.optJSONObject(stage.name());
                text.append("\n").append(stage == DiagnosticLog.Stage.CLEANUP ? "Cleanup" : "Transcription").append(": ");
                if (timing == null) { text.append("not measured"); continue; }
                text.append(String.format(java.util.Locale.ROOT, "%.2f s · %s",
                        timing.getLong("total_ms") / 1000.0, timing.getString("outcome").toLowerCase(java.util.Locale.ROOT)));
            }
            JSONObject haptics = report.getJSONObject("haptics");
            text.append("\n\nHaptics · ").append(haptics.getBoolean("click_primitive") ? "click primitive" : "predefined effects")
                    .append(haptics.getBoolean("touch_feedback_enabled_and_available") ? " · enabled" : " · off/unavailable");
            JSONObject request = haptics.optJSONObject("last_request");
            if (request != null) text.append("\nLast request: ").append(request.getString("kind")).append(' ')
                    .append(request.getInt("strength_percent")).append("% · ").append(request.getString("path"));
            text.append("\n\n").append(source.getJSONArray("events").length()).append(" recent events · ")
                    .append(report.getJSONArray("recent_process_exits").length()).append(" process-exit records");
            return text.toString();
        } catch (JSONException e) { return "Diagnostic summary unavailable"; }
    }

    private static JSONObject app(Context context) throws JSONException {
        try {
            PackageInfo info = context.getPackageManager().getPackageInfo(context.getPackageName(), 0);
            return new JSONObject().put("version", info.versionName).put("version_code", info.getLongVersionCode())
                    .put("package", context.getPackageName())
                    .put("debuggable", (context.getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0);
        } catch (android.content.pm.PackageManager.NameNotFoundException e) { return new JSONObject(); }
    }

    private static JSONArray exits(Context context) throws JSONException {
        JSONArray result = new JSONArray();
        ActivityManager manager = context.getSystemService(ActivityManager.class);
        if (manager == null) return result;
        try {
            for (ApplicationExitInfo exit : manager.getHistoricalProcessExitReasons(context.getPackageName(), 0, 3)) {
                // Deliberately no free-form description or trace stream: these can contain input.
                result.put(new JSONObject().put("at_ms", exit.getTimestamp()).put("reason", exit.getReason())
                        .put("status", exit.getStatus()).put("pss_kb", exit.getPss()).put("rss_kb", exit.getRss()));
            }
        } catch (SecurityException ignored) { }
        return result;
    }

    static void share(Activity activity) {
        Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain")
                .putExtra(Intent.EXTRA_SUBJECT, "Hyvel diagnostic report")
                .putExtra(Intent.EXTRA_TEXT, report(activity));
        activity.startActivity(Intent.createChooser(send, "Share diagnostics"));
    }

    static void clear(Context context) {
        LOG.clear(); Perf.reset();
        Haptics.clearDiagnostics();
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().clear().apply();

    }
}
