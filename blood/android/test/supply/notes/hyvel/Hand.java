package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Looper;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.EditText;

import org.robolectric.Robolectric;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.android.controller.ActivityController;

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
        // Nothing takes its time: what moves without end would keep a test from its own.
        android.provider.Settings.Global.putFloat(RuntimeEnvironment.getApplication().getContentResolver(), android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 0);
        android.animation.ValueAnimator.class.getMethod("setDurationScale", float.class).invoke(null, 0f);
        screen = Robolectric.buildActivity(SettingsActivity.class, new Intent().putExtra("page", page)).setup();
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
            Dictation.disk.submit(() -> {}).get();
            Errands.MODELS.submit(() -> {}).get();
            Errands.UPDATES.submit(() -> {}).get();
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

    View root() { return screen.get().getWindow().getDecorView(); }

    static void each(View v, List<View> out) {
        if (v.getVisibility() != View.VISIBLE) return;
        out.add(v);
        if (v instanceof ViewGroup g) for (int i = 0; i < g.getChildCount(); i++) each(g.getChildAt(i), out);
    }

    /** What the page is drawn on. The keyboard to try has another. */
    Surface page() {
        List<View> all = new ArrayList<>();
        each(root(), all);
        for (View v : all) if (v instanceof Surface s) return s;
        throw new AssertionError("no page");
    }

    /** All that can be named, also what has scrolled away. */
    List<Reader.Node> all() { return page().reader.all(); }

    private static boolean called(Reader.Node n, String name) { return n.name().equals(name) || n.name().startsWith(name + "\n"); }

    /** What can be used under this name, or null. */
    Reader.Node find(String name) {
        for (Reader.Node n : all()) if (!n.fixed() && !n.role().reads() && called(n, name)) return n;
        return null;
    }

    /** Whether this is on the page, also where nothing can be pressed. */
    boolean says(String words) { return all().stream().anyMatch(n -> called(n, words) || n.name().endsWith("\n" + words)); }

    /** Whether the switch or the choice with this name is on. */
    boolean on(String name) { return find(name).on(); }

    void press(String name) throws Exception {
        Reader.Node n = find(name);
        if (n == null) throw new AssertionError("nothing here is called " + name + ": " + names());
        assertTrue(act(n));
        settle();
    }

    /** Presses it, and waits for nothing that other threads do. */
    boolean act(Reader.Node n) {
        boolean does = page().reader.performAction(n.id(), AccessibilityNodeInfo.ACTION_CLICK, null);
        Shadows.shadowOf(Looper.getMainLooper()).idle();
        return does;
    }

    /** The file that a person picks or makes, for what the screen asked with this code. */
    void picks(int code, File file) { screen.get().onActivityResult(code, Activity.RESULT_OK, new Intent().setData(Uri.fromFile(file))); }

    /** A finger that goes from one place to another, in pixels; or taps, where they are the same. */
    void drag(float x, float y, float toX, float toY) throws Exception {
        long now = android.os.SystemClock.uptimeMillis();
        Surface on = page();
        on.dispatchTouchEvent(android.view.MotionEvent.obtain(now, now, 0, x, y, 0));
        if (x != toX || y != toY) for (int i = 1; i <= 8; i++) on.dispatchTouchEvent(android.view.MotionEvent.obtain(now, now + 16 * i, 2, x + (toX - x) * i / 8, y + (toY - y) * i / 8, 0));
        on.dispatchTouchEvent(android.view.MotionEvent.obtain(now, now + 200, 1, toX, toY, 0));
        settle();
    }

    /** The field that is being written in, or the line to try the keyboard in, or null. */
    EditText field() {
        List<View> all = new ArrayList<>();
        each(root(), all);
        for (View v : all) if (v instanceof EditText e) return e;
        return null;
    }

    /** Writes in the field with this name, and stays in it. */
    EditText write(String name, String text) throws Exception {
        if (field() == null || !name.contentEquals(field().getContentDescription())) press(name);
        EditText e = field();
        assertEquals(name, e.getContentDescription().toString());
        e.setText(text);
        settle();
        return e;
    }

    List<String> names() { return all().stream().filter(n -> !n.fixed()).map(Reader.Node::name).toList(); }
}
