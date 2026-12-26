package supply.notes.hyvel;

import android.app.AlertDialog;
import android.os.Looper;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.TextView;

import org.robolectric.Robolectric;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.shadows.ShadowAlertDialog;

import java.io.File;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;

/** Uses the settings app by the names a screen reader has for things. */
final class Hand {
    ActivityController<SettingsActivity> screen;

    Hand(String settings) throws Exception { this(settings, null); }

    /** Opened at a page, as the keyboard does it. */
    Hand(String settings, String page) throws Exception {
        if (settings != null) Files.writeString(file().toPath(), settings);
        SettingsActivity.app = Core.settings();
        screen = Robolectric.buildActivity(SettingsActivity.class, new android.content.Intent().putExtra("page", page)).setup();
        settle();
    }

    static File file() { return new File(RuntimeEnvironment.getApplication().getFilesDir(), "settings.json"); }
    static String saved() throws Exception { return Files.readString(file().toPath()); }

    /** Errands run on threads of their own, and what comes of one may ask for the next. */
    static void settle() throws Exception {
        for (int i = 0; i < 8; i++) {
            Shadows.shadowOf(Looper.getMainLooper()).idle();
            KeyboardService.DISK.submit(() -> {}).get();
            Errands.IO.submit(() -> {}).get();
            Errands.MODELS.submit(() -> {}).get();
            Fetch.LINE.submit(() -> {}).get();
        }
        Shadows.shadowOf(Looper.getMainLooper()).idle();
    }

    /** Until something another thread does has happened: Robolectric takes seconds to load what it needs, and a busy disk to store. */
    static void await(java.util.function.BooleanSupplier done) throws Exception {
        for (long end = System.nanoTime() + 30_000_000_000L; !done.getAsBoolean(); Thread.sleep(2)) {
            if (System.nanoTime() > end) throw new AssertionError("it never happened");
            settle();
        }
        settle();
    }

    View root() {
        AlertDialog d = ShadowAlertDialog.getLatestAlertDialog();
        return (d != null && d.isShowing() ? d.getWindow() : screen.get().getWindow()).getDecorView();
    }

    static void each(View v, List<View> out) {
        if (v.getVisibility() != View.VISIBLE) return;
        out.add(v);
        if (v instanceof ViewGroup g) for (int i = 0; i < g.getChildCount(); i++) each(g.getChildAt(i), out);
    }

    /** What Android's own node says of a view: its description, or its words and those in it. */
    static String name(View v) {
        AccessibilityNodeInfo node = v.createAccessibilityNodeInfo();
        CharSequence said = node.getContentDescription() != null ? node.getContentDescription() : node.getText();
        if (said != null && said.length() > 0) return said.toString();
        if (node.getHintText() != null) return node.getHintText().toString();
        StringBuilder all = new StringBuilder();
        if (v instanceof ViewGroup g) for (int i = 0; i < g.getChildCount(); i++) if (g.getChildAt(i) instanceof TextView t && t.getVisibility() == View.VISIBLE) all.append(t.getText());
        return all.toString();
    }

    View find(String name) {
        List<View> all = new ArrayList<>();
        each(root(), all);
        for (View v : all) if ((v.isClickable() || v.isFocusable()) && (name(v).equals(name) || name(v).startsWith(name + "\n"))) return v;
        return null;
    }

    /** Whether this is on the screen, also where nothing can be pressed. */
    boolean says(String words) {
        List<View> all = new ArrayList<>();
        each(root(), all);
        return all.stream().anyMatch(v -> name(v).equals(words));
    }

    View press(String name) throws Exception {
        View v = find(name);
        if (v == null) throw new AssertionError("nothing here is called " + name + ": " + names());
        v.performClick();
        settle();
        return v;
    }

    List<String> names() {
        List<View> all = new ArrayList<>();
        List<String> out = new ArrayList<>();
        each(root(), all);
        for (View v : all) if (v.isClickable()) out.add(name(v));
        return out;
    }
}
