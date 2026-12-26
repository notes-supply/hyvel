package supply.notes.hyvel;

import android.content.Context;
import android.content.SharedPreferences;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.provider.DocumentsContract;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.InputDevice;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.text.Normalizer;
import java.util.TimeZone;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

/**
 * Whether the person wants a typing log, and the two threads that store it and take it elsewhere. Blood decides what may be
 * in it. Everything here is for the main thread, which never waits for either; answers come back to it.
 */
final class TypingLog {
    private static final String[] AXES = {"pressure", "size", "touch_major", "touch_minor", "tool_major", "tool_minor", "orientation"};
    /** The store has one owner, also when the service and the settings app are both here. */
    static TypingLog one;

    private final Context c;
    private final SharedPreferences chosen;
    private final ExecutorService disk = quiet("hyvel-log"), away = quiet("hyvel-log-export");
    private final long store;
    /** Counts the times the log was cleared. What was recorded before the last one is never stored after it. */
    private volatile long epoch;
    private boolean storing;

    static TypingLog of(Context c) { return one == null ? one = new TypingLog(c.getApplicationContext()) : one; }

    private TypingLog(Context c) {
        this.c = c;
        chosen = c.getSharedPreferences("hyvel-dataset", Context.MODE_PRIVATE);
        epoch = chosen.getLong("epoch", 1);
        store = Core.store(bytes(new File(c.getNoBackupFilesDir(), "personal-dataset").getPath()), epoch);
    }

    private static ExecutorService quiet(String name) {
        return Executors.newSingleThreadExecutor(work -> {
            Thread t = new Thread(work, name);
            t.setPriority(Thread.MIN_PRIORITY + 1);
            return t;
        });
    }

    private static byte[] bytes(String s) { return s.getBytes(StandardCharsets.UTF_8); }

    // Recording.

    private boolean on() { return chosen.getBoolean("enabled", false); }
    private String run() { return on() ? Long.toHexString(new SecureRandom().nextLong() | Long.MIN_VALUE) : ""; }

    void begin(Keys keys) { if (on()) keys.tell(Core.LOG, 1, epoch, run()); }

    /** Turning it off keeps what was typed until then. */
    void use(boolean on) {
        chosen.edit().putBoolean("enabled", on).apply();
        KeyboardService.running(keys -> { keys.tell(Core.LOG, on ? 1 : 0, epoch, run()); keep(keys, true); });
    }

    /** Deletes everything, and says whether it could. If it is on, it goes on. */
    void clear(Consumer<Boolean> done) {
        chosen.edit().putLong("epoch", ++epoch).apply();
        disk.execute(() -> { boolean gone = Core.clear(store, epoch); c.getMainExecutor().execute(() -> done.accept(gone)); });
        // Only now: what it stores from here on is new, and must not be deleted.
        KeyboardService.running(keys -> keys.tell(Core.LOG, 2, epoch, run()));
    }

    /** Stores what was recorded. While the disk is slow the rest waits in Blood, which has a bound for it, unless this is the `last` time. */
    void keep(Keys keys, boolean last) {
        if (storing && !last) return;
        long batch = Core.take(keys.core);
        if (batch == 0) return;
        storing = true;
        disk.execute(() -> {
            Core.keep(store, batch, epoch, room(), System.currentTimeMillis(), SystemClock.elapsedRealtime(), bytes(phone().toString()));
            c.getMainExecutor().execute(() -> storing = false);
        });
    }

    private long room() { return c.getNoBackupFilesDir().getUsableSpace(); }

    /** What there is, as `settings.Log`. */
    void look(Consumer<String> to) {
        boolean on = on();
        disk.execute(() -> { String found = Core.look(store, on, room()); c.getMainExecutor().execute(() -> to.accept(found)); });
    }

    // Exports.

    /** Writes it to a document the person just made, and says what came of it. One that isn't whole is removed again. */
    void export(Uri to, boolean hex, BiConsumer<Boolean, String> done) {
        KeyboardService.running(keys -> keep(keys, true));
        disk.execute(() -> {
            long wall = System.currentTimeMillis();
            // hex reads words as they are composed.
            String words = hex ? Normalizer.normalize(Errands.read(Lexicon.file(c)), Normalizer.Form.NFC) : "";
            JSONObject app = app();
            long export = Core.export(store, hex, wall, SystemClock.elapsedRealtime(), TimeZone.getDefault().getOffset(wall) / 60_000, bytes(app.optString("version") + '\0' + app + '\0' + words));
            away.execute(() -> {
                boolean whole = false, gone = false;
                if (export != 0) try (ParcelFileDescriptor file = c.getContentResolver().openFileDescriptor(to, "wt")) {
                    int left = 1;
                    while (left == 1) left = Core.step(export, file.getFd(), epoch);
                    whole = left == 0;
                } catch (IOException | RuntimeException e) { whole = false; }
                if (!whole) try { gone = DocumentsContract.deleteDocument(c.getContentResolver(), to); } catch (IOException | RuntimeException e) { /* Then the person is told to. */ }
                boolean ok = whole;
                String said = Core.end(export, epoch, whole ? 0 : gone ? 1 : 2);
                c.getMainExecutor().execute(() -> done.accept(ok, said));
            });
        });
    }

    // What this phone is, for whoever reads the log.

    private JSONObject app() {
        try {
            var info = c.getPackageManager().getPackageInfo(c.getPackageName(), 0);
            return new JSONObject().put("version", info.versionName).put("version_code", info.getLongVersionCode());
        } catch (JSONException | android.content.pm.PackageManager.NameNotFoundException e) { return new JSONObject(); }
    }

    private JSONObject phone() {
        DisplayMetrics m = c.getResources().getDisplayMetrics();
        Display d = c.getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        try {
            return new JSONObject().put("app", app())
                    .put("device", new JSONObject().put("manufacturer", Build.MANUFACTURER).put("model", Build.MODEL).put("android_api", Build.VERSION.SDK_INT))
                    .put("display", new JSONObject().put("density", m.density).put("density_dpi", m.densityDpi).put("xdpi", m.xdpi).put("ydpi", m.ydpi)
                            .put("width_px", m.widthPixels).put("height_px", m.heightPixels).put("refresh_hz", d == null ? JSONObject.NULL : d.getRefreshRate()))
                    .put("input_devices", screens());
        } catch (JSONException e) { throw new IllegalStateException(e); }
    }

    /** Every touchscreen, and the range of each axis it has. */
    private static JSONArray screens() throws JSONException {
        JSONArray out = new JSONArray();
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice d = InputDevice.getDevice(id);
            if (d == null || !d.supportsSource(InputDevice.SOURCE_TOUCHSCREEN)) continue;
            JSONObject axes = new JSONObject();
            for (int a = 0; a < AXES.length; a++) {
                InputDevice.MotionRange r = d.getMotionRange(Surface.AXES[a], InputDevice.SOURCE_TOUCHSCREEN);
                axes.put(AXES[a], r == null ? JSONObject.NULL : new JSONObject().put("min", r.getMin()).put("max", r.getMax()).put("flat", r.getFlat()).put("fuzz", r.getFuzz()).put("resolution", r.getResolution()));
            }
            out.put(new JSONObject().put("id", id).put("axes", axes));
        }
        return out;
    }
}
