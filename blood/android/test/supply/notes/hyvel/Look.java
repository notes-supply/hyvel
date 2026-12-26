package supply.notes.hyvel;

import android.app.ActivityManager;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.net.ConnectivityManager;
import android.net.NetworkInfo;
import android.view.View;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.io.File;
import java.io.FileOutputStream;
import java.io.RandomAccessFile;

/**
 * Draws pages. A name is what to press, in order, parted by "/"; scenes are parted by "|": "Key feel/Try keys|dark:Typing". Before that, "dark:", "wide:",
 * "large:", "rtl:" and "tall:" change the phone, "strong:" gives it memory, a quick chip and Wi-Fi, "offline:" no network, on a "new:" one Hyvel isn't turned on, "{...}:" is
 * settings.json and "[NAME=BYTES,...]:" are dictation models that are here, or "fetched/NAME=BYTES", which with -1, -2 or -4 couldn't be had. "=NAME:" at the start names the picture. A name with "..." after it isn't waited for: a download stays on its way. "NAME~words" writes them in a field.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class Look {
    @Test public void draw() throws Exception {
        Phoney.server(null);
        for (String scene : System.getenv("LOOK").split("\\|")) {
            String phone = "", settings = "{}", rest = scene, called = "";
            if (rest.startsWith("=")) { called = rest.substring(1, rest.indexOf(':')); rest = rest.substring(rest.indexOf(':') + 1); }
            for (String word : new String[] {"dark:", "wide:", "large:", "tall:", "rtl:", "strong:", "new:", "offline:"}) if (rest.contains(word)) { phone += word; rest = rest.replace(word, ""); }
            for (File old : RuntimeEnvironment.getApplication().getNoBackupFilesDir().listFiles()) Errands.clear(old);
            Fetch.STUCK.clear();
            if (rest.startsWith("[")) {
                int end = rest.indexOf("]:");
                Fetch.dir(RuntimeEnvironment.getApplication()).mkdirs();
                for (String one : rest.substring(1, end).split(",")) {
                    File file = new File(RuntimeEnvironment.getApplication().getNoBackupFilesDir(), one.split("=")[0]);
                    long size = Long.parseLong(one.split("=")[1]);
                    if (size < 0) Fetch.STUCK.put(file.getName(), (int) -size); else try (var f = new RandomAccessFile(file, "rw")) { f.setLength(size); }
                }
                rest = rest.substring(end + 2);
            }
            var memory = new ActivityManager.MemoryInfo();
            memory.totalMem = phone.contains("strong") ? 12L << 30 : 3L << 30;
            Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(ActivityManager.class)).setMemoryInfo(memory);
            Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(ConnectivityManager.class)).setDefaultNetworkActive(true);
            NetworkInfo net = org.robolectric.shadows.ShadowNetworkInfo.newInstance(NetworkInfo.DetailedState.CONNECTED, phone.contains("strong") ? ConnectivityManager.TYPE_WIFI : ConnectivityManager.TYPE_MOBILE, 0, true, NetworkInfo.State.CONNECTED);
            Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(ConnectivityManager.class)).setActiveNetworkInfo(phone.contains("offline") ? null : net);
            var app = RuntimeEnvironment.getApplication();
            boolean on = !phone.contains("new");
            var hyvel = new android.view.inputmethod.InputMethodInfo(app.getPackageName(), "supply.notes.devkeyboard.KeyboardService", "Hyvel", null);
            Shadows.shadowOf(app.getSystemService(android.view.inputmethod.InputMethodManager.class)).setEnabledInputMethodInfoList(on ? java.util.List.of(hyvel) : java.util.List.of());
            android.provider.Settings.Secure.putString(app.getContentResolver(), android.provider.Settings.Secure.DEFAULT_INPUT_METHOD, on ? hyvel.getId() : "other/.Keyboard");
            Speech.quick = phone.contains("strong");
            if (rest.startsWith("{")) { int end = rest.indexOf("}:"); settings = rest.substring(0, end + 1); rest = rest.substring(end + 2); }
            RuntimeEnvironment.setQualifiers((phone.contains("rtl") ? "ar-rEG-ldrtl-" : "en-rUS-ldltr-") + (phone.contains("wide") ? "w884dp-h840dp" : "w411dp-h" + (phone.contains("tall") ? 2600 : 891) + "dp") + (phone.contains("dark") ? "-night" : "-notnight") + "-xhdpi");
            RuntimeEnvironment.setFontScale(phone.contains("large") ? 2 : 1);
            Hand h = new Hand(settings);
            if (!rest.isBlank()) for (String name : rest.split("/")) {
                if (name.contains("~")) { ((android.widget.EditText) h.find(name.split("~")[0].trim())).setText(name.split("~")[1]); Hand.settle(); continue; }
                if (!name.endsWith("...")) { h.press(name.trim()); continue; }
                h.find(name.substring(0, name.length() - 3).trim()).performClick();
                Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
            }
            View v = h.root();
            Bitmap b = Bitmap.createBitmap(v.getWidth(), v.getHeight(), Bitmap.Config.ARGB_8888);
            v.draw(new Canvas(b));
            String file = System.getenv("LOOK_OUT") + "/" + (called.isEmpty() ? phone + rest : called).replaceAll("[^A-Za-z0-9]+", "-").replaceAll("^-|-$", "") + ".png";
            try (FileOutputStream out = new FileOutputStream(file)) { b.compress(Bitmap.CompressFormat.PNG, 100, out); }
            System.out.println(file);
            // The app outlives its screen: whatever is open or on its way ends here.
            for (View quit; (quit = h.find("Cancel")) != null; ) { quit.performClick(); Hand.settle(); }
            h.screen.pause().stop().destroy();
        }
    }
}
