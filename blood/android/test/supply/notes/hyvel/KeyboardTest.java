package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.inputmethodservice.InputMethodService;
import android.media.AudioManager;
import android.os.Bundle;
import android.os.Looper;
import android.os.SystemClock;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InlineSuggestionsRequest;
import android.widget.EditText;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.io.File;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;

/** The real keyboard, its real library and models, typing in Android's own text field. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35, qualifiers = "w411dp-h891dp-420dpi")
public final class KeyboardTest {
    /** The computer's audio service doesn't know who records. */
    @org.robolectric.annotation.Implements(className = "android.media.AudioRecordingMonitorImpl", isInAndroidSdk = false)
    public static final class NobodyElseRecords {
        @org.robolectric.annotation.Implementation public android.media.AudioRecordingConfiguration getActiveRecordingConfiguration() { return null; }
    }

    /** Another app's call, as Android has it: the last to ask has the mode, which it only notices when the mode changes, and nobody else hears. */
    @org.robolectric.annotation.Implements(AudioManager.class)
    public static final class Call extends org.robolectric.shadows.ShadowAudioManager {
        /** The mode the call is in and the one Hyvel asked for; whose Android thinks it is; and whether the system has it. */
        static volatile int theirs, ours;
        static volatile boolean heard, system;
        static void begin(boolean telecom) { theirs = AudioManager.MODE_IN_COMMUNICATION; ours = 0; heard = false; system = telecom; }
        @org.robolectric.annotation.Implementation protected int getMode() { return ours == 0 || system ? theirs : ours; }
        @org.robolectric.annotation.Implementation protected void setMode(int mode) {
            int was = getMode();
            ours = mode;
            if (getMode() != was) heard = ours != 0;
            super.setMode(was);
            super.setMode(getMode());
        }
    }

    @org.robolectric.annotation.Implements(className = "android.media.AudioRecordingMonitorImpl", isInAndroidSdk = false)
    public static final class OneIsHeard {
        @org.robolectric.annotation.Implementation public android.media.AudioRecordingConfiguration getActiveRecordingConfiguration() {
            var one = Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(AudioManager.class)).createActiveRecordingConfiguration(1, 7, "");
            org.robolectric.util.ReflectionHelpers.setField(one, "mClientSilenced", !Call.heard);
            return one;
        }
    }

    /** Someone speaks into the microphone. Forty milliseconds of sound take as long on the test's own clock. */
    @org.robolectric.annotation.Implements(android.media.AudioRecord.class)
    public static final class Voice {
        /** The keyboard waited for the microphone to stop, which takes a phone several frames. */
        static volatile boolean held, broken;
        /** Those that are open, and how many there were at most. */
        static final java.util.Set<Object> open = java.util.concurrent.ConcurrentHashMap.newKeySet();
        static volatile int most;
        /** Until when a phone is slow to answer. */
        static volatile long stuck;
        static volatile java.util.concurrent.CountDownLatch reading, release;
        /** What was asked for, each time it was opened. */
        static final List<Integer> sources = java.util.Collections.synchronizedList(new ArrayList<>());
        @org.robolectric.annotation.RealObject private android.media.AudioRecord real;
        private long next = SystemClock.uptimeMillis();

        @org.robolectric.annotation.Implementation protected static int native_get_min_buff_size(int rate, int channels, int format) { return 4096; }
        @org.robolectric.annotation.Implementation protected int native_start(int event, int session) {
            sources.add(real.getAudioSource());
            open.add(real);
            most = Math.max(most, open.size());
            return android.media.AudioRecord.SUCCESS;
        }
        @org.robolectric.annotation.Implementation protected void release() { open.remove(real); }
        @org.robolectric.annotation.Implementation protected void stop() { held |= Looper.getMainLooper().isCurrentThread(); }
        @org.robolectric.annotation.Implementation protected int native_read_in_byte_array(byte[] to, int from, int size, boolean blocks) {
            if (reading != null) {
                reading.countDown();
                try { release.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); }
            }
            if (broken) return -1;
            next += 40;
            for (int i = 0; i < size / 2; i++) { short v = (short) (Math.sin(i / 5.0) * 9000); to[from + 2 * i] = (byte) v; to[from + 2 * i + 1] = (byte) (v >> 8); }
            try { for (int i = 0; i < 500 && SystemClock.uptimeMillis() < next; i++) Thread.sleep(2); Thread.sleep(Math.max(0, stuck - System.currentTimeMillis())); } catch (InterruptedException e) { throw new IllegalStateException(e); }
            return size;
        }
    }

    static final int TEXT = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES | InputType.TYPE_TEXT_FLAG_MULTI_LINE;

    private EditText field;
    KeyboardService service;
    private Keys keys;
    /** What the app takes besides text, if it takes any. */
    private List<android.view.inputmethod.InputContentInfo> taken;
    /** How long it takes to change its text, in ms. */
    private int slow;
    private int batches;
    Surface surface;
    /** What the field last told of its selection and its composing word. */
    private int[] told;

    private static Object call(Object on, String name, Class<?>[] types, Object... with) throws Exception {
        var m = InputMethodService.class.getDeclaredMethod(name, types);
        m.setAccessible(true);
        return m.invoke(on, with);
    }

    private static Object get(KeyboardService from, String name) throws Exception {
        var f = KeyboardService.class.getDeclaredField(name);
        f.setAccessible(true);
        return f.get(from);
    }

    /** The field leaves out where in its text the cursor is. */
    boolean placeless;

    /** This phone has the words of its languages only once a test gets them. */
    boolean bare;

    /** `settings` may be null: then the ones that are there stay. */
    void open(String settings, int type, String text) throws Exception {
        if (settings != null) Files.writeString(new File(RuntimeEnvironment.getApplication().getFilesDir(), "settings.json").toPath(), settings);
        if (!bare) Phoney.fetched(RuntimeEnvironment.getApplication());
        Activity app = Robolectric.buildActivity(Activity.class).setup().get();
        field = new EditText(app);
        app.setContentView(field);
        field.setInputType(type);
        field.setText(text);
        field.setSelection(text.length());
        field.requestFocus();
        // By the name Android knows it by.
        service = Robolectric.buildService(supply.notes.devkeyboard.KeyboardService.class).create().get();
        keys = (Keys) get(service, "keys");
        // What Android's window manager would give it.
        Object window = service.getWindow();
        var give = window.getClass().getDeclaredMethod("setToken", android.os.IBinder.class);
        give.setAccessible(true);
        give.invoke(window, new android.os.Binder());
        start();
        read();
    }

    /** The models come from a thread of their own. */
    void read() throws Exception {
        for (Thread t : Thread.getAllStackTraces().keySet()) if (t.getName().equals("hyvel-models")) t.join();
        KeyboardService.DISK.submit(() -> {}).get();
        settle();
    }

    private void start() throws Exception {
        EditorInfo info = new EditorInfo();
        info.packageName = "org.example.notes";
        InputConnection ic = field.onCreateInputConnection(info);
        if (taken != null) {
            info.contentMimeTypes = new String[] {"image/gif"};
            ic = new android.view.inputmethod.InputConnectionWrapper(ic, true) {
                @Override public boolean commitContent(android.view.inputmethod.InputContentInfo what, int flags, Bundle options) { return taken.add(what); }
            };
        }
        if (placeless) ic = new android.view.inputmethod.InputConnectionWrapper(ic, true) {
            @Override public android.view.inputmethod.SurroundingText getSurroundingText(int before, int after, int flags) {
                var t = super.getSurroundingText(before, after, flags);
                return t == null ? null : new android.view.inputmethod.SurroundingText(t.getText(), t.getSelectionStart(), t.getSelectionEnd(), -1);
            }
        };
        ic = new android.view.inputmethod.InputConnectionWrapper(ic, true) {
            @Override public boolean beginBatchEdit() { batches++; return super.beginBatchEdit(); }
            @Override public boolean commitText(CharSequence text, int cursor) { if (slow > 0) try { Thread.sleep(slow); } catch (InterruptedException e) { throw new IllegalStateException(e); } return super.commitText(text, cursor); }
        };
        told = now();
        call(service, "doStartInput", new Class<?>[] {InputConnection.class, EditorInfo.class, boolean.class}, ic, info, false);
        service.showWindow(true);
        settle();
    }

    private void leave() throws Exception {
        service.onFinishInputView(true);
        service.onFinishInput();
        Hand.settle();
    }

    private int[] now() { return new int[] {field.getSelectionStart(), field.getSelectionEnd(), BaseInputConnection.getComposingSpanStart(field.getText()), BaseInputConnection.getComposingSpanEnd(field.getText())}; }

    /** Until another thread is done with something. A busy computer can take seconds for what else takes a moment. */
    void until(java.util.function.BooleanSupplier done) throws InterruptedException {
        for (long end = System.nanoTime() + 30_000_000_000L; !done.getAsBoolean(); settle()) {
            if (System.nanoTime() > end) throw new AssertionError("it never happened: " + names());
            Thread.sleep(5);
        }
    }

    /** Android's reports, and all that waits for this moment. */
    void settle() {
        // A fold or a turn gives the keyboard a new view.
        surface = keys.surface;
        for (int i = 0; i < 4; i++) {
            pass(8);
            int[] now = now();
            if (java.util.Arrays.equals(now, told)) continue;
            int[] old = told;
            told = now;
            service.onUpdateSelection(old[0], old[1], now[0], now[1], now[2], now[3]);
        }
        surface = keys.surface;
        if (surface != null) draw();
    }

    private Bitmap frame;

    private Bitmap draw() {
        View root = surface.getRootView();
        root.measure(View.MeasureSpec.makeMeasureSpec(root.getWidth(), View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(root.getHeight(), View.MeasureSpec.EXACTLY));
        root.layout(0, 0, root.getWidth(), root.getHeight());
        if (frame == null || frame.getWidth() != surface.getWidth() || frame.getHeight() != surface.getHeight())
            frame = Bitmap.createBitmap(surface.getWidth(), surface.getHeight(), Bitmap.Config.ARGB_8888);
        else frame.eraseColor(0);
        surface.draw(new Canvas(frame));
        return frame;
    }

    private Reader.Node node(String name) {
        for (Reader.Node n : surface.reader.all()) if (n.name().equals(name) || name.endsWith(",") && n.name().startsWith(name)) return n;
        throw new AssertionError("no " + name + " among " + names());
    }

    List<String> names() { return surface.reader.all().stream().map(Reader.Node::name).toList(); }

    private static MotionEvent in(Reader.Node n, int phase) {
        long now = SystemClock.uptimeMillis();
        return MotionEvent.obtain(now, now, phase, n.at().exactCenterX(), n.at().exactCenterY(), 0);
    }
    private void finger(int phase, Reader.Node n) { surface.dispatchTouchEvent(in(n, phase)); }
    private void explores(int phase, Reader.Node n) { surface.dispatchHoverEvent(in(n, phase)); }

    void press(String name) {
        Reader.Node n = node(name);
        finger(MotionEvent.ACTION_DOWN, n);
        Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(60));
        finger(MotionEvent.ACTION_UP, n);
        settle();
        Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(60));
        settle();
    }

    void type(String text) {
        for (char c : text.toCharArray()) press(c == ' ' ? "Space," : surface.reader.all().stream().anyMatch(n -> n.name().equals("" + c)) ? "" + c : "" + Character.toUpperCase(c));
    }

    String text() { return field.getText().toString(); }

    /** Frames wait for the clock, or something that keeps moving would run it on. */
    static void framesWait() {
        org.robolectric.shadows.ShadowChoreographer.setPaused(true);
        org.robolectric.shadows.ShadowChoreographer.setFrameDelay(java.time.Duration.ofMillis(8));
    }

    /** Every test is another phone. */
    @Before public void forget() { TypingLog.one = null; }
    @After public void nothingOfItStays() {
        Phoney.keystore(false);
        Phoney.server(null);
    }

    @Test public void aKeyboardThatAndroidEndsIsGoneAndTheNextOneTypes() throws Exception {
        open("{}", TEXT, "");
        press("a");
        keys.later(Core.TICK, 0, 0, "");
        service.onDestroy();
        assertEquals(0, keys.core);
        // What was on its way, and what Android still asks of the old view.
        keys.later(Core.TICK, 0, 0, "");
        Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(2));
        assertTrue(surface.reader.all().isEmpty());
        surface.draw(new Canvas(Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)));
        keys.tell(Core.HIDDEN, 0, 0, "");
        open("{}", TEXT, "");
        for (String key : new String[] {"t", "e", "h", "Space,"}) press(key);
        assertEquals("the ", field.getText().toString().toLowerCase(java.util.Locale.ROOT));
    }

    private void correctsAfterRestart() throws Exception {
        open("{}", TEXT, "");
        type("teh ");
        assertEquals("the ", text().toLowerCase(java.util.Locale.ROOT));
        service.onDestroy();
    }

    @Test public void aPreparedLanguageIsReusedUntilItsSourceChangesOrTheFileIsLostOrDamaged() throws Exception {
        correctsAfterRestart();
        var cache = service.getCodeCacheDir().toPath().resolve("en.laid");
        byte[] whole = Files.readAllBytes(cache);
        var stamp = java.nio.file.attribute.FileTime.fromMillis(1234000);
        Files.setLastModifiedTime(cache, stamp);
        correctsAfterRestart();
        assertEquals(stamp, Files.getLastModifiedTime(cache));

        byte[] bad = whole.clone();
        bad[bad.length / 2] ^= 1;
        Files.write(cache, bad);
        correctsAfterRestart();
        assertArrayEquals(whole, Files.readAllBytes(cache));
        Files.write(cache, java.util.Arrays.copyOf(whole, whole.length / 2));
        correctsAfterRestart();
        assertArrayEquals(whole, Files.readAllBytes(cache));

        long box = Core.models();
        assertTrue(Core.learn(box, Errands.map(new File("out/test/pressed/es.pressed")), Errands.bytes(cache.toString())));
        Core.equip(0, box, 0);
        assertFalse(java.util.Arrays.equals(whole, Files.readAllBytes(cache)));
        correctsAfterRestart();
        assertArrayEquals(whole, Files.readAllBytes(cache));

        Files.delete(cache);
        var part = cache.resolveSibling(".en.laid.blood-tmp-999999-1");
        Files.write(part, new byte[128]);
        correctsAfterRestart();
        assertFalse(Files.exists(part));
        assertArrayEquals(whole, Files.readAllBytes(cache));
    }

    @Test public void whenTheCacheCannotBeWrittenTheModelWorksInMemoryAndTheNextStartTriesAgain() throws Exception {
        var cache = RuntimeEnvironment.getApplication().getCodeCacheDir().toPath().resolve("en.laid");
        Files.createDirectory(cache);
        correctsAfterRestart();
        Files.delete(cache);
        correctsAfterRestart();
        assertTrue(Files.size(cache) > 0);
    }

    @Test public void aSentenceIsCorrectedAndUndone() throws Exception {
        open("{\"writing_style\":\"sentences\"}", TEXT, "");
        type("i saw teh ");
        assertEquals(0, batches);
        assertEquals("I saw the ", text());
        press("Backspace");
        assertTrue(batches > 0);
        assertEquals("I saw teh", text().strip());
        press("Enter");
        type("ok");
        assertEquals("I saw teh\nOk", text().replace(" \n", "\n"));
    }

    @Test public void aWordFromTheStripReplacesWhatWasTyped() throws Exception {
        open("{}", TEXT, "");
        type("keybo");
        press("Suggestion keyboard,");
        assertEquals("keyboard ", text());
    }

    @Test public void foldingTurningAndNightKeepTheWordAndFitTheScreen() throws Exception {
        open("{}", TEXT, "");
        type("hel");
        int folded = surface.getHeight(), width = surface.getWidth(), night = draw().getPixel(20, surface.getHeight() - 20);
        keys.tell(Core.FILLS, 1, 0, "");
        for (String shape : new String[] {"w884dp-h840dp-land-360dpi", "w840dp-h884dp-port-night-360dpi", "w891dp-h411dp-land-notnight-420dpi", "w411dp-h891dp-port-420dpi"}) {
            RuntimeEnvironment.setQualifiers(shape);
            service.onConfigurationChanged(new Configuration(service.getResources().getConfiguration()));
            settle();
            draw();
            assertTrue(shape + " " + surface.getHeight(), surface.getHeight() > 100 && surface.getHeight() < service.getResources().getDisplayMetrics().heightPixels);
        }
        assertEquals(folded, surface.getHeight());
        assertEquals(width, surface.getWidth());
        assertEquals(night, draw().getPixel(20, surface.getHeight() - 20));
        assertTrue("the strip has words again", surface.reader.all().stream().anyMatch(n -> n.name().startsWith("Suggestion")));
        type("lo ");
        assertEquals("hello ", text());
    }

    @Test public void savedSettingsApplyAtOnce() throws Exception {
        open("{}", TEXT, "");
        type("a");
        int light = draw().getPixel(20, surface.getHeight() - 20);
        Files.writeString(new File(service.getFilesDir(), "settings.json").toPath(), "{\"theme\":\"nord\",\"number_row\":false}");
        KeyboardService.reload();
        settle();
        assertNotEquals(light, draw().getPixel(20, surface.getHeight() - 20));
        assertTrue(surface.reader.all().stream().noneMatch(n -> n.name().equals("1")));
        type("nd ");
        assertEquals("and ", text());
    }

    @Test public void aWindowThatIsTooLowForTheKeysIsAskedToGrow() throws Exception {
        open("{}", TEXT, "");
        View root = surface.getRootView();
        int high = root.getHeight(), low = high - 126;
        // What Android does when its buttons get more room while it opens the window: it measures again, in the height it had.
        for (View v = surface; ; v = (View) v.getParent()) { v.forceLayout(); if (v == root) break; }
        root.measure(View.MeasureSpec.makeMeasureSpec(root.getWidth(), View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(low, View.MeasureSpec.AT_MOST));
        root.layout(0, 0, root.getWidth(), low);
        assertEquals(high, surface.getHeight());
        assertEquals(low, root.getHeight());
        Hand.settle();
        assertEquals(high, root.getHeight());
    }

    @Test public void aLearnedWordIsRuledInSettingsAndTheKeyboardFollows() throws Exception {
        open("{}", TEXT, "");
        type("zorblequa zorblequa zorble");
        // They are written once typing pauses.
        Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(5));
        Hand h = new Hand("{}");
        h.press("Words");
        h.press("zorblequa");
        h.press("Save in Hyvel");
        settle();
        press("Backspace");
        press("e");
        assertTrue(surface.reader.all().stream().anyMatch(n -> n.name().startsWith("Suggestion zorblequa")));
        h.press("Don’t suggest");
        assertTrue(Files.readString(Lexicon.file(service).toPath()).contains("\"suppressed\":[\"zorblequa\"]"));
        settle();
        press("Backspace");
        press("e");
        assertTrue(surface.reader.all().stream().noneMatch(n -> n.name().startsWith("Suggestion zorblequa")));
        type(" mirvexo ");
        Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(5));
        Hand.settle();
        String all = Files.readString(Lexicon.file(service).toPath());
        assertTrue(all, all.contains("mirvexo") && all.contains("\"suppressed\":[\"zorblequa\"]"));
    }

    @Test public void whatTheAppBeforeBloodLearnedMovesInAndIsForgottenWithTheRest() throws Exception {
        File inside = RuntimeEnvironment.getApplication().getNoBackupFilesDir(), old = new File(inside, "typing-learning"), file = new File(inside, "typing-touch");
        // On a phone of another size, so it can only be kept for now. A fresh start has room for these keys alone.
        Files.copy(java.nio.file.Path.of("moving/typing-learning"), old.toPath());
        open("{}", TEXT, "");
        // It undid this twice.
        type("teh ");
        assertEquals("teh ", text().toLowerCase(java.util.Locale.ROOT));
        leave();
        assertFalse(old.exists());
        assertTrue("" + file.length(), file.length() > 3000);
        open("{}", TEXT, "");
        type("teh ");
        assertEquals("teh ", text().toLowerCase(java.util.Locale.ROOT));
        // One that comes back, from a write that was cut short, goes as well.
        Files.copy(java.nio.file.Path.of("moving/typing-learning"), old.toPath());
        KeyboardService.DISK.submit(() -> Lexicon.forgetTouch(service)).get();
        assertFalse(old.exists() || file.exists());
    }

    @Test public void whereSomeoneLandsIsKeptUntilTheSettingsForgetIt() throws Exception {
        File file = Lexicon.touch(RuntimeEnvironment.getApplication());
        open("{}", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD, "");
        type("we went to the store ");
        leave();
        assertFalse(file.exists());
        open("{}", TEXT, "");
        type("we went to the store ");
        leave();
        String kept = Files.readString(file.toPath());
        assertTrue(kept, kept.length() > 100);
        // The keyboard still has it when the settings app throws it away, and must not write it again.
        Hand h = new Hand("{}");
        h.press("Words");
        h.press("Forget what I taught it");
        h.press("Forget");
        Hand.settle();
        settle();
        assertFalse(file.exists());
        start();
        type("the store ");
        leave();
        String again = Files.readString(file.toPath());
        assertTrue(kept + " " + again, again.length() > 100 && !again.equals(kept));
    }

    @Test public void anEmojiGoesIntoTheFieldAndBackClosesThePanel() throws Exception {
        open("{}", TEXT, "");
        var gate = new java.util.concurrent.CountDownLatch(1);
        KeyboardService.DISK.execute(() -> { try { gate.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); } });
        try {
            Reader.Node key = node("Emoji");
            finger(MotionEvent.ACTION_DOWN, key);
            finger(MotionEvent.ACTION_UP, key);
            draw();
            node("grinning face");
        } finally { gate.countDown(); }
        press("grinning face");
        assertEquals("\uD83D\uDE00", text());
        // The panel waits for the key to lift, which some apps only get as a call: then the keyboard must not go with it.
        KeyEvent down = new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK), up = new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_BACK);
        assertTrue(service.onKeyDown(KeyEvent.KEYCODE_BACK, down));
        settle();
        node("grinning face");
        assertTrue(service.onKeyUp(KeyEvent.KEYCODE_BACK, up));
        settle();
        node("q");
        press("Emoji");
        assertTrue(service.onKeyDown(KeyEvent.KEYCODE_BACK, down));
        ((android.window.OnBackInvokedCallback) get(service, "back")).onBackInvoked();
        settle();
        node("q");
        assertTrue(((java.util.Set<?>) get(service, "taken")).isEmpty());
        press("Backspace");
        assertEquals("", text());
    }

    @Test public void aLineThatAFontReadsInItsOwnWayGetsNoPicture() throws Exception {
        open("{}", TEXT, "");
        Gifs gifs = (Gifs) get(service, "gifs");
        for (String line : new String[] {"ab 100 50 10 25", "a 100 50", "a 100 50 10 25 30 25", "a 0 50 10 25"}) {
            gifs.paint(7, line, true);
            assertTrue(line, gifs.rows.isEmpty());
            gifs.paint(8, line, false);
        }
        gifs.paint(9, "a 100 50 10 25", false);
        until(() -> !gifs.rows.isEmpty());
        assertEquals(java.util.Set.of(9), gifs.rows.keySet());
    }

    @Test public void emojiStandInTheMiddleOfTheirPlacesAlsoInAPictureOfTheKeyboard() throws Exception { stands("{}"); }
    @Test public void theyDoInArabicToo() throws Exception { stands("{\"languages\":[\"ar\"],\"language\":\"ar\"}"); }

    private void stands(String settings) throws Exception {
        open(settings, TEXT, "");
        press("Emoji");
        until(() -> says("grinning face"));
        settle();
        var rows = ((Gifs) get(service, "gifs")).rows;
        assertEquals(settings.contains("ar"), node("grinning face").at().centerX() > surface.getWidth() / 2);
        until(() -> rows.size() > 1);
        draw();
        var b = android.graphics.Bitmap.createBitmap(surface.getWidth(), surface.getHeight(), android.graphics.Bitmap.Config.ARGB_8888);
        surface.draw(new android.graphics.Canvas(b));
        for (String name : new String[] {"grinning face", "fire", "thumbs up", "smiling face with halo", "kissing face", "star-struck"}) {
            var at = node(name).at();
            int ground = b.getPixel(at.left + 2, at.top + 2), left = at.right, right = at.left, high = at.bottom, low = at.top;
            for (int x = at.left + 2; x < at.right - 2; x++) for (int y = at.top + 2; y < at.bottom - 2; y++) if (b.getPixel(x, y) != ground) {
                left = Math.min(left, x); right = Math.max(right, x); high = Math.min(high, y); low = Math.max(low, y);
            }
            assertTrue(name + " " + at + " is at " + left + "-" + right + ", " + high + "-" + low, right - left > 20 && Math.abs(left + right - 2 * at.centerX()) <= 8 && Math.abs(high + low - 2 * at.centerY()) <= 12);
        }
    }

    @Test public void aPasswordIsTypedPlainlyAndLeavesNothing() throws Exception {
        open("{}", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD, "");
        type("teh zqxv ");
        assertEquals("teh zqxv ", text());
        assertTrue(surface.reader.all().stream().noneMatch(n -> n.name().startsWith("Suggestion") || n.name().startsWith("Next word")));
        leave();
        try (var files = Files.walk(service.getFilesDir().toPath())) {
            for (var f : (Iterable<java.nio.file.Path>) files.filter(Files::isRegularFile)::iterator) assertFalse(f.toString(), new String(Files.readAllBytes(f), "ISO-8859-1").contains("zqxv"));
        }
    }

    @Test public void japaneseIsConvertedFromTheDictionaryInTheApp() throws Exception {
        open("{\"languages\":[\"ja\"],\"language\":\"ja\"}", TEXT, "");
        type("nihongo ");
        assertEquals("日本語", text());
    }

    /** Android throws at an event that nobody is there for: turning TalkBack off ended the keyboard. */
    @Test public void aScreenReaderThatWasTurnedOffIsToldNothing() throws Exception {
        open("{}", TEXT, "");
        var manager = Shadows.shadowOf(service.getSystemService(AccessibilityManager.class));
        manager.setEnabled(true);
        press("a");
        int told = manager.getSentAccessibilityEvents().size();
        assertTrue(told > 0);
        manager.setEnabled(false);
        press("b");
        press("Emoji");
        assertEquals(told, manager.getSentAccessibilityEvents().size());
    }

    @Test public void aScreenReaderExploresLiftsHoldsAndScrolls() throws Exception {
        open("{}", TEXT, "");
        var manager = service.getSystemService(AccessibilityManager.class);
        Shadows.shadowOf(manager).setEnabled(true);
        Shadows.shadowOf(manager).setTouchExplorationEnabled(true);
        for (String name : new String[] {"h", "i"}) {
            Reader.Node other = node("a"), n = node(name);
            explores(MotionEvent.ACTION_HOVER_ENTER, other);
            explores(MotionEvent.ACTION_HOVER_MOVE, n);
            explores(MotionEvent.ACTION_HOVER_EXIT, n);
            // The habit of tapping twice after lifting doesn't press it again.
            assertTrue(surface.reader.performAction(n.id(), AccessibilityNodeInfo.ACTION_CLICK, null));
            settle();
        }
        assertEquals("hi", text());
        Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(2));
        assertTrue(surface.reader.performAction(node("i").id(), AccessibilityNodeInfo.ACTION_CLICK, null));
        assertEquals("hii", text());
        AccessibilityNodeInfo e = surface.reader.createAccessibilityNodeInfo(node("e").id());
        var hold = e.getActionList().stream().filter(a -> a.getLabel() != null && a.getLabel().toString().startsWith("Alternatives")).findFirst().get();
        assertTrue(surface.reader.performAction(node("e").id(), hold.getId(), null));
        assertTrue(surface.reader.performAction(node("é").id(), AccessibilityNodeInfo.ACTION_CLICK, null));
        assertEquals("hiié", text());
        // The menu gets the focus, and can be left without choosing.
        assertTrue(surface.reader.performAction(node("o").id(), hold.getId(), null));
        Reader.Node cell = surface.reader.all().stream().filter(Reader.Node::inMenu).findFirst().get();
        assertTrue(surface.reader.createAccessibilityNodeInfo(cell.id()).isAccessibilityFocused());
        assertTrue("lifting off it types it, too", cell.key());
        assertTrue(surface.reader.performAction(cell.id(), AccessibilityNodeInfo.ACTION_DISMISS, null));
        assertTrue(surface.reader.all().stream().noneMatch(Reader.Node::inMenu));
        // Exploring over a button doesn't press it. Two taps do.
        Reader.Node button = node("Private mode, off");
        explores(MotionEvent.ACTION_HOVER_ENTER, button);
        explores(MotionEvent.ACTION_HOVER_EXIT, button);
        settle();
        assertFalse(node("Private mode, off").on());
        assertTrue(surface.reader.performAction(button.id(), AccessibilityNodeInfo.ACTION_CLICK, null));
        settle();
        assertTrue(node("Private mode, on").on());
        AccessibilityNodeInfo all = surface.reader.createAccessibilityNodeInfo(View.NO_ID);
        assertEquals(surface.reader.all().size(), all.getChildCount());
    }

    @Test public void autofillGetsAStyleItKnowsAndRoomInTheStrip() throws Exception {
        open("{}", TEXT, "");
        Bundle phone = new Bundle();
        assertNull("a phone without this style", service.onCreateInlineSuggestionsRequest(phone));
        phone.putStringArrayList("androidx.autofill.inline.ui.version:key", new ArrayList<>(List.of("androidx.autofill.inline.ui.version:v1")));
        InlineSuggestionsRequest r = service.onCreateInlineSuggestionsRequest(phone);
        assertEquals(6, r.getMaxSuggestionCount());
        Bundle style = r.getInlinePresentationSpecs().get(0).getStyle().getBundle("androidx.autofill.inline.ui.version:v1");
        assertTrue(style.getBoolean("style_v1") && style.getBundle("chip_style").getBoolean("view_style") && style.getBundle("title_style").getBoolean("text_view_style"));
        View row = ((android.view.ViewGroup) surface.getParent()).getChildAt(1);
        assertEquals(View.GONE, row.getVisibility());
        keys.tell(Core.FILLS, 1, 0, "");
        settle();
        assertEquals(View.VISIBLE, row.getVisibility());
        assertTrue(surface.reader.all().stream().noneMatch(n -> n.name().startsWith("Next word")));
        press("Clipboard");
        assertEquals("the panel has its place", View.GONE, row.getVisibility());
    }

    /** Every file of the typing log, once all that was recorded is stored. */
    static String logged() throws Exception {
        var log = TypingLog.of(RuntimeEnvironment.getApplication());
        KeyboardService.running(keys -> log.keep(keys, true));
        // The thread that stores answers in order.
        boolean[] done = {false};
        log.look(found -> done[0] = true);
        Hand.await(() -> done[0]);
        StringBuilder all = new StringBuilder();
        File[] files = new File(RuntimeEnvironment.getApplication().getNoBackupFilesDir(), "personal-dataset").listFiles();
        if (files != null) for (File f : files) all.append(Files.readString(f.toPath()));
        return all.toString();
    }

    @Test public void whatIsQueuedIsStoredWhenAndroidEndsTheKeyboard() throws Exception {
        var log = TypingLog.of(RuntimeEnvironment.getApplication());
        log.use(true);
        open("{}", TEXT, "");
        type("teh last");
        service.onDestroy();
        assertEquals(0, keys.core);
        // Nothing comes from a keyboard that has ended, whoever still asks it.
        log.keep(keys, true);
        log.use(false);
        surface.dispatchTouchEvent(MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 100, 300, 0));
        String all = logged();
        assertTrue(all, all.contains("\"committed\":\"the\"") && all.contains("\"committed\":\"last\"") && all.contains("\"finalized\":true") && all.strip().endsWith("\"type\":\"pause\"}"));
    }

    @Test public void aTypingLogHasTheFingersAndTheWordsAndNothingOfAPassword() throws Exception {
        TypingLog.of(RuntimeEnvironment.getApplication()).use(true);
        open("{}", TEXT, "");
        type("teh ");
        String log = logged();
        String[] lines = log.split("\n");
        var head = new org.json.JSONObject(lines[0]);
        assertEquals("segment", head.getString("type"));
        assertTrue(lines[0], head.getInt("schema_version") == 6 && head.has("created_wall_ms") && head.getJSONObject("display").getInt("density_dpi") == 420 && head.has("input_devices") && head.getJSONObject("app").has("version"));
        assertTrue(log, log.contains("\"committed\":\"the\"") && log.contains("\"typed\":\"teh\"") && log.contains("\"density\":2.625"));
        var gesture = new org.json.JSONObject(java.util.Arrays.stream(lines).filter(l -> l.contains("\"type\":\"gesture\"")).findFirst().get());
        assertTrue(gesture.toString(), gesture.getJSONObject("samples").getJSONArray("tool_type").getInt(0) >= 0 && gesture.getLong("ms") >= SystemClock.elapsedRealtime() - 60_000);
        field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        start();
        type("zqxv ");
        field.setInputType(TEXT);
        start();
        TypingLog.of(service).use(false);
        type("later ");
        String after = logged();
        assertTrue(after, after.startsWith(log) && after.contains("\"type\":\"pause\"") && after.contains("\"type\":\"stop\"") && !after.contains("later") && !after.contains("\"q\""));
    }

    /** Presses a key and keeps it down this long. */
    private void hold(String name, int ms) {
        Reader.Node n = node(name);
        finger(MotionEvent.ACTION_DOWN, n);
        for (int t = 0; t < ms; t += 50) { pass(50); settle(); }
        finger(MotionEvent.ACTION_UP, n);
        settle();
    }

    private static void pass(int ms) { Shadows.shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(ms)); }

    /** A finger over the keys of `word`, with a frame for each of its moves. It lifts only if it is told to. */
    private void swipe(String word, boolean lifts) {
        long down = SystemClock.uptimeMillis();
        float x = 0, y = 0;
        for (int i = 0; i < word.length(); i++) {
            var at = node("" + word.charAt(i)).at();
            float toX = at.exactCenterX(), toY = at.exactCenterY();
            for (int step = i == 0 ? 8 : 1; step <= 8; step++) {
                surface.dispatchTouchEvent(MotionEvent.obtain(down, SystemClock.uptimeMillis(), i == 0 ? MotionEvent.ACTION_DOWN : MotionEvent.ACTION_MOVE, x + (toX - x) * step / 8, y + (toY - y) * step / 8, 0));
                pass(8);
            }
            x = toX;
            y = toY;
        }
        if (lifts) surface.dispatchTouchEvent(MotionEvent.obtain(down, SystemClock.uptimeMillis(), MotionEvent.ACTION_UP, x, y, 0));
        settle();
    }

    /** Android's process can be busy just when a key wants to be felt. */
    @Test public void noKeyWaitsUntilItIsFelt() throws Exception {
        open("{}", TEXT, "");
        var gate = new java.util.concurrent.CountDownLatch(1);
        Haptics.HAND.execute(() -> { try { gate.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); } });
        var felt = Shadows.shadowOf(service.getSystemService(android.os.Vibrator.class));
        type("so ");
        assertEquals("so ", text());
        assertNull(felt.getVibrationAttributesFromLastVibration());
        gate.countDown();
        Haptics.HAND.submit(() -> {}).get();
        assertNotNull("it is felt all the same", felt.getVibrationAttributesFromLastVibration());
    }

    /** An app that takes its time, and a finger that lifts off a button and not off a key. */
    @Test public void aHoldUpIsToldWithWhatItWasAndNotWhatWasTyped() throws Exception {
        slow = 30;
        open("{}", TEXT, "");
        press("Text editing");
        press("Text editing, on");
        type("zorble ");
        String said = Times.say(null);
        assertTrue(said, said.matches("(?s).*\na key: [0-9.]+ ms, of which it worked [0-9.]+; [3-9][0-9.]+ were telling the app; 0 minutes ago.*"));
        assertTrue(said, said.matches("(?s).*\n- a button: [0-9.]+ / .*") && !said.contains("zorble"));
    }

    /** Android tells of a frame that began at `at` and took so long: until it began, on this thread, on the next and on the GPU, in ms. */
    private static void drawn(long at, int... took) throws Exception {
        var make = android.view.FrameMetrics.class.getDeclaredConstructor();
        make.setAccessible(true);
        var m = make.newInstance();
        var data = android.view.FrameMetrics.class.getDeclaredField("mTimingData");
        data.setAccessible(true);
        long[] t = (long[]) data.get(m);
        long begins = at + took[0] * 1_000_000L, painted = begins + took[1] * 1_000_000L, done = painted + took[2] * 1_000_000L;
        for (var f : Class.forName("android.view.FrameMetrics$Index").getDeclaredFields()) {
            if (f.getType() != int.class || !Character.isUpperCase(f.getName().charAt(0))) continue;
            f.setAccessible(true);
            int i = f.getInt(null);
            if (i < t.length) t[i] = switch (f.getName()) {
                case "INTENDED_VSYNC", "VSYNC" -> at;
                case "HANDLE_INPUT_START" -> begins;
                case "ANIMATION_START", "PERFORM_TRAVERSALS_START", "DRAW_START", "SYNC_QUEUED", "SYNC_START" -> painted;
                case "ISSUE_DRAW_COMMANDS_START", "SWAP_BUFFERS", "SWAP_BUFFERS_COMPLETED", "FRAME_COMPLETED", "COMMAND_SUBMISSION_COMPLETED" -> done;
                case "GPU_COMPLETED" -> done + took[3] * 1_000_000L;
                case "FRAME_DEADLINE" -> at + 16_000_000;
                default -> 0;
            };
        }
        Times.drawn(m, RuntimeEnvironment.getApplication().getSystemService(android.hardware.display.DisplayManager.class).getDisplay(0));
    }

    @Test public void theReportSaysAtWhatRateASwipeRanWhatWasAskedForAndWhereItsSlowestFrameWent() throws Exception {
        for (int i = 0; i < 20; i++) {
            long at = 1_000_000_000L + i * 8_333_333L;
            Times.frame(at, Times.SWIPING, View.REQUESTED_FRAME_RATE_CATEGORY_HIGH);
            Times.moved(at);
            if (i == 3) drawn(at, 1, 2, 80, 4); else drawn(at, 0, 1, 1, 1);
        }
        for (int i = 0; i < 20; i++) { long at = 2_000_000_000L + i * 16_666_667L; Times.frame(at, Times.SWIPING, View.REQUESTED_FRAME_RATE_CATEGORY_NORMAL); drawn(at, 0, 1, 1, 1); }
        String said = Times.say(null);
        assertTrue(said, said.contains("\nSwiping: 2.00 / 2.00 / 83.00\n- 40 shown, 1 late; main 1.00, render 1.00, GPU 1.00"
                + "\n- 120 a second when asked for the most, 60 a second when asked for the usual; the screen at 60, Hyvel at 60, the finger told 120 a second"
                + "\n- the slowest: 83.0, number 4 in a row; 1.0 before it began, main 2.0, render 80.0, GPU 4.0"));
    }

    /** What the keyboard asks Android for while it moves. A number would be film, and has cost a phone half its frames. */
    @Test public void aSwipeWantsAllTheFramesThereAreAndAStillKeyboardNone() throws Exception {
        open("{}", TEXT, "");
        View asks = surface.getChildAt(0);
        type("so ");
        assertEquals(View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT, asks.getRequestedFrameRate(), 0);
        swipe("hello", false);
        assertEquals(View.REQUESTED_FRAME_RATE_CATEGORY_HIGH, asks.getRequestedFrameRate(), 0);
        finger(MotionEvent.ACTION_CANCEL, node("o"));
        pass(1000);
        type("so ");
        assertEquals(View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT, asks.getRequestedFrameRate(), 0);
    }

    @Test public void aChatThatWantsNoSuggestionsButCapitalsOrCorrectionsIsStillWrittenInAsText() throws Exception {
        open("{\"writing_style\":\"sentences\"}", 0x2ac001, "");
        swipe("HELLO", true);
        swipe("world", true);
        assertEquals("Hello world", text().trim());
    }

    @Test public void aFieldThatOnlyWantsNoSuggestionsIsLeftAlone() throws Exception {
        open("{}", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, "");
        swipe("hello", true);
        assertNotEquals("hello", text().trim().toLowerCase());
    }

    @Test public void aSwipeIsAWordWhenItLifts() throws Exception {
        open("{}", TEXT, "");
        swipe("hello", true);
        swipe("world", true);
        assertEquals("hello world", text());
        swipe("this", false);
        assertEquals("nothing goes in before it lifts", "hello world", text());
        assertFalse("its guess has been read", Core.ponder(keys.core, SystemClock.uptimeMillis()));
    }

    /** Bytes this thread makes objects of in a frame that began now: all of ours, and whatever Android makes for it. */
    private long made() {
        var thread = (com.sun.management.ThreadMXBean) java.lang.management.ManagementFactory.getThreadMXBean();
        long now = SystemClock.uptimeMillis() * 1_000_000, before = thread.getCurrentThreadAllocatedBytes();
        surface.doFrame(now);
        return thread.getCurrentThreadAllocatedBytes() - before;
    }

    /** Moves a finger back and forth over what is at `y`, and says what each of the later frames made. */
    private long[] makes(int y, int dx, int dy) {
        long down = SystemClock.uptimeMillis();
        long[] all = new long[200];
        for (int i = 0; i < 2 * all.length; i++) {
            int at = Math.abs(i % 40 - 20);
            surface.dispatchTouchEvent(MotionEvent.obtain(down, SystemClock.uptimeMillis(), i == 0 ? MotionEvent.ACTION_DOWN : MotionEvent.ACTION_MOVE, 200 + dx * at, y + dy * at, 0));
            surface.ask();
            long made = made();
            if (i >= all.length) all[i - all.length] = made;
            pass(8);
        }
        surface.dispatchTouchEvent(MotionEvent.obtain(down, SystemClock.uptimeMillis(), MotionEvent.ACTION_CANCEL, 200, y, 0));
        java.util.Arrays.sort(all);
        return all;
    }

    @Test public void framesWhileSwipingAndScrollingMakeNoObjects() throws Exception {
        framesWait();
        open("{}", TEXT, "");
        long[] swiping = makes(node("g").at().centerY(), 30, 1);
        press("Emoji");
        until(() -> says("grinning face"));
        long[] scrolling = makes(node("Emoji category Smileys & Emotion").at().top - 20, 0, -20);
        // 56 of them are Android's own, to have a window without a GPU drawn again.
        assertTrue("swiping " + java.util.Arrays.toString(swiping), swiping[180] <= 56);
        // One in five shows another line of emoji, which Android records anew.
        assertTrue("scrolling " + java.util.Arrays.toString(scrolling), scrolling[150] <= 56 && scrolling[100] > 0);
    }

    @Test public void anAppThatRewritesItsTextDuringASwipeIsAskedForItWhenTheFingerLifts() throws Exception {
        open("{}", TEXT, "one ");
        swipe("hello", false);
        field.setText("1. one two");
        field.setSelection(10);
        settle();
        assertTrue("it can wait", keys.owes);
        Reader.Node o = node("o");
        finger(MotionEvent.ACTION_UP, o);
        settle();
        assertFalse(keys.owes);
        assertEquals("1. one two hello", text());
    }

    @Test public void heldBackspaceTakesLettersThenWords() throws Exception {
        String all = "one two three four five six seven eight nine ten eleven twelve";
        open("{}", TEXT, all);
        hold("Backspace", 1000);
        int left = text().length();
        assertTrue(text(), all.startsWith(text()) && left < all.length() - 3 && left > all.length() - 40);
        hold("Backspace", 4000);
        assertTrue(text(), all.startsWith(text()) && text().length() < left - 15 && (text().isEmpty() || text().endsWith(" ") || all.charAt(text().length()) == ' '));
        String now = text();
        pass(1000);
        settle();
        assertEquals("it stops with the finger", now, text());
    }

    @Test public void theKeysPartInTwoOnAWideScreenAndTypeOnBothSides() throws Exception {
        RuntimeEnvironment.setQualifiers("w884dp-h840dp-land-360dpi");
        open("{}", TEXT, "");
        Reader.Node t = node("t"), y = node("y");
        assertTrue("a gap between " + t + " and " + y, y.at().left - t.at().right > t.at().width());
        type("type both sides ");
        assertEquals("type both sides ", text());
    }

    @Test public void aRealKeyboardWritesInTheSearchAndOtherwiseInTheApp() throws Exception {
        open("{}", TEXT, "");
        KeyEvent down = new KeyEvent(0, 0, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_G, 0), up = new KeyEvent(0, 0, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_G, 0);
        assertFalse(service.onKeyDown(KeyEvent.KEYCODE_G, down));
        press("Emoji");
        until(() -> says("grinning face"));
        assertFalse(service.onKeyDown(KeyEvent.KEYCODE_G, down));
        press("Search emoji");
        for (int code : new int[] {KeyEvent.KEYCODE_G, KeyEvent.KEYCODE_R, KeyEvent.KEYCODE_I, KeyEvent.KEYCODE_X, KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_N}) {
            assertTrue(service.onKeyDown(code, new KeyEvent(0, 0, KeyEvent.ACTION_DOWN, code, 0)));
            assertTrue(service.onKeyUp(code, new KeyEvent(0, 0, KeyEvent.ACTION_UP, code, 0)));
        }
        settle();
        node("Search: grin");
        assertFalse("the volume is Android's", service.onKeyDown(KeyEvent.KEYCODE_VOLUME_UP, new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_VOLUME_UP)));
        assertTrue(service.onKeyDown(KeyEvent.KEYCODE_ESCAPE, new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ESCAPE)));
        settle();
        assertEquals("", text());
        assertFalse(service.onKeyUp(KeyEvent.KEYCODE_G, up));
    }

    @Test public void aGifIsShownAndGivenToTheApp() throws Exception {
        taken = new ArrayList<>();
        open("{\"gif_search\":true}", TEXT, "");
        press("Find a GIF");
        Reader.Node at = node("Preview Party");
        // Its picture comes from another thread, and is drawn where it was named.
        until(() -> {
            Bitmap b = draw();
            java.util.Set<Integer> colours = new java.util.HashSet<>();
            for (int x = at.at().left + 20; x < at.at().right - 20; x += 5) for (int y = at.at().top + 20; y < at.at().bottom - 20; y += 5) colours.add(b.getPixel(x, y));
            return colours.size() >= 20;
        });
        press("Preview Party");
        press("Insert GIF");
        until(() -> !taken.isEmpty());
        var uri = taken.get(0).getContentUri();
        assertEquals("supply.notes.devkeyboard.dev.gifs", uri.getAuthority());
        // Robolectric can't close what a provider opened.
        assertEquals("GIF89a", new String(service.getContentResolver().openInputStream(uri).readNBytes(6)));
    }

    @Test public void theKeyboardFirstOpensDictationsOnTheDiskThreadWhenClipboardNeedsThem() throws Exception {
        Phoney.keystore(true);
        var app = RuntimeEnvironment.getApplication();
        Vault vault = new Vault(app);
        vault.write("transcripts", "", "[{\"original\":\"Test words\"}]");
        var writes = new java.util.concurrent.CopyOnWriteArrayList<Thread>();
        Thread disk = Dictation.disk.submit(Thread::currentThread).get();
        try {
            Moving.did = () -> writes.add(Thread.currentThread());
            open("{\"voice\":{\"enabled\":true,\"consent_version\":1}}", TEXT, "");
            Dictation.disk.submit(() -> {}).get();
            settle();
            assertTrue(writes.isEmpty());
            assertTrue(vault.file("transcripts").exists());
            assertFalse(vault.file("dictations.db").exists());
            press("Clipboard");
            until(() -> says("Voice"));
            assertFalse(writes.isEmpty());
            assertNotSame(android.os.Looper.getMainLooper().getThread(), disk);
            for (Thread t : writes) assertSame(disk, t);
            press("Voice");
            assertTrue(names().toString(), names().stream().anyMatch(n -> n.contains("Test words")));
        } finally { Moving.did = () -> {}; }
    }

    private long keptAfter(String settings) throws Exception {
        Phoney.keystore(true);
        var app = RuntimeEnvironment.getApplication();
        new Vault(app).write("transcripts", "", "[{\"original\":\"Test words\"}]");
        assertEquals(1, new History(app).count(false));
        open(settings, TEXT, "");
        type("a");
        settle();
        Dictation.disk.submit(() -> {}).get();
        return new History(app).count(false);
    }

    @Test public void settingsThatCannotBeReadDeleteNoDictations() throws Exception { assertEquals(1, keptAfter("{\"voice\":{\"ena")); }
    @Test public void aKeyboardWithoutSettingsDeletesNoDictations() throws Exception { assertEquals(1, keptAfter(null)); }
    @Test public void turningDictationOffDeletesThemAll() throws Exception { assertEquals(0, keptAfter("{\"_discard_dictation\":\"all\"}")); }

    @Test public void aKeySavedInSettingsIsUsedByTheKeyboardThatIsOpen() throws Exception {
        // A build with a key of its own never lacks one.
        org.junit.Assume.assumeTrue(Giphy.KEY.isEmpty());
        Phoney.keystore(true);
        open("{\"gif_search\":true}", TEXT, "");
        press("Find a GIF");
        press("GIPHY");
        assertTrue(says("Add a GIPHY key in Settings"));
        Errands settings = new Errands(RuntimeEnvironment.getApplication(), (what, n, text) -> {});
        for (int what : new int[] {13, 15}) {
            settings.run(what, 0, new String[] {"gif key", "https://api.giphy.com/v1/gifs/search", "synthetic"});
            for (int i = 0; i < 100 && says("Add a GIPHY key in Settings") == (what == 13); i++) { Thread.sleep(10); settle(); if (!says("Offline")) press("Back"); press("Offline"); press("GIPHY"); }
            assertEquals(what == 15, says("Add a GIPHY key in Settings"));
        }
    }

    private boolean says(String name) { return names().contains(name); }

    private static String spent(android.content.Context app) { return Errands.read(new File(app.getNoBackupFilesDir(), "spent.tsv")); }

    @Test public void whatAProviderHasIsAskedForWithItsKeyAndWhatWasSpentCanBeReadAndForgotten() throws Exception {
        Phoney.keystore(true);
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        Phoney.server(a -> { asked.add(a); return "{\"data\":[]}"; });
        List<String> told = java.util.Collections.synchronizedList(new ArrayList<>());
        open("{}", TEXT, "");
        var app = RuntimeEnvironment.getApplication();
        Errands settings = new Errands(app, (what, n, text) -> told.add(what + " " + n + " " + text));
        String at = "https://opencode.ai/inference/openai/v1";
        String[] list = {at + "/models", "opencode key", at, "Authorization: Bearer ", "7"};
        new Vault(app).write("opencode key", at, "synthetic-key");
        for (String voice : new String[]{"{}", "{\"enabled\":true}", "{\"enabled\":true,\"consent_version\":1}", "{\"enabled\":true,\"engine\":\"base\",\"consent_version\":1}"}) {
            assertNull(settings.save("{\"voice\":" + voice + "}"));
            settings.run(43, 0, list);
            until(() -> !told.isEmpty());
            assertEquals(List.of(), asked);
            told.clear();
        }
        assertNull(settings.save("{\"voice\":{\"enabled\":true,\"consent_version\":1,\"endpoint\":\"" + at + "\"}}"));
        settings.run(43, 0, list);
        until(() -> !told.isEmpty());
        assertEquals("42 200 " + at + "\0" + "7\0{\"data\":[]}", told.get(0));
        assertEquals(at + "/models", asked.get(0).url());
        assertEquals("Bearer synthetic-key", asked.get(0).with().get("Authorization"));
        assertEquals("Hyvel", asked.get(0).with().get("User-Agent"));
        Errands.spend(app, "OpenCode\0gpt-transcribe\0" + 9000 + "\0" + 675_000);
        Errands.spend(app, "OpenCode\0gpt-transcribe\0" + 1000 + "\0");
        String month = java.time.YearMonth.now().toString(), line = month + "\tOpenCode\tgpt-transcribe\t2\t10000\t675000\t1\n";
        assertEquals(line, spent(app));
        told.clear();
        settings.run(44, 0, new String[] {""});
        settings.run(44, 1, new String[] {""});
        until(() -> told.size() == 2);
        assertEquals(List.of("43 0 " + month + "\0" + line, "43 0 " + month + "\0"), told);
        assertEquals("", spent(app));
    }

    private static String kept(android.content.Context app) { return String.join(" ", new File(app.getNoBackupFilesDir(), "vault").list()); }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void whatIsSpokenGoesFromTheMicrophoneThroughTheServerIntoTheField() throws Exception {
        framesWait();
        Phoney.keystore(true);
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        Phoney.server(a -> { asked.add(a); return "{\"text\":\"Hello there.\"}"; });
        encoder(false);
        var app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        new Vault(app).write("key", "https://api.openai.com/v1", "synthetic-key");
        open("{\"voice\":{\"enabled\":true,\"engine\":\"cloud\",\"consent_version\":1}}", TEXT, "I said ");
        press("Dictate");
        for (int i = 0; i < 60; i++) { Thread.sleep(5); pass(40); settle(); }
        assertTrue(names().toString(), kept(app).contains("sound-00000"));
        press("Finish and transcribe");
        until(() -> !text().equals("I said "));
        assertEquals("I said Hello there", text().replaceAll("[. ]+$", ""));
        // A hello while someone spoke, which says nothing, and then the recording, packed.
        assertEquals(2, asked.size());
        assertTrue(asked.get(0).url().equals("https://api.openai.com/v1") && asked.get(0).body().length == 0 && asked.get(0).with().get("Authorization") == null);
        assertEquals("Bearer synthetic-key", asked.get(1).with().get("Authorization"));
        assertEquals("Hyvel", asked.get(1).with().get("User-Agent"));
        String sent = new String(asked.get(1).body(), "ISO-8859-1");
        assertTrue(sent.contains("filename=\"recording.ogg\"") && sent.contains("OpusHead") && sent.contains("OpusTags") && asked.get(1).body().length < 6000);
        until(() -> !kept(app).contains("sound"));
        until(() -> spent(app).split("\t").length == 7);
        assertTrue(spent(app), spent(app).startsWith(java.time.YearMonth.now() + "\tOpenAI\tgpt-transcribe\t1\t"));
        assertFalse(Voice.held);
        type(" and");
        assertTrue(text(), text().endsWith(" and"));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aCustomAddressIsComparedAsItWasSavedWithTheKey() throws Exception {
        framesWait();
        Phoney.keystore(true);
        var asked = new java.util.concurrent.CopyOnWriteArrayList<Phoney.Asked>();
        Phoney.server(a -> { asked.add(a); return "{\"text\":\"Still here.\"}"; });
        encoder(false);
        var app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        String base = "https://example.com/v1";
        new Vault(app).write("own key", base, "synthetic-key");
        open("""
            {"voice":{"enabled":true,"engine":"cloud","consent_version":1,"endpoint":"  https://example.com/v1///  "}}
            """, TEXT, "");
        press("Dictate");
        speak(40);
        press("Finish and transcribe");
        until(() -> { pass(40); return text().startsWith("Still here"); });
        assertTrue(asked.stream().anyMatch(a -> a.url().equals(base + "/audio/transcriptions") && "Bearer synthetic-key".equals(a.with().get("Authorization"))));
        assertThrows(java.io.IOException.class, () -> History.agreed(app, "https://example.com/v11", 1));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aKeyFromBeforeEachProviderHadItsOwnStillGoesOnlyToTheOneItWasSavedFor() throws Exception {
        framesWait();
        Phoney.keystore(true);
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        Phoney.server(a -> { asked.add(a); return "{\"language_code\":\"en\",\"text\":\"Hello there.\"}"; });
        encoder(true);
        var app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        Vault vault = new Vault(app);
        vault.write("key", "https://api.elevenlabs.io/v1", "synthetic-key");
        assertNull(vault.key("groq key", "https://api.groq.com/openai/v1"));
        String zen = "https://opencode.ai/inference/openai/v1";
        vault.write("own key", zen, "synthetic-zen-key");
        assertNull(vault.key("groq key", "https://api.groq.com/openai/v1"));
        assertEquals("synthetic-zen-key", new String(vault.key("opencode key", zen)));
        assertFalse(new File(app.getNoBackupFilesDir(), "vault/own key").exists());
        open("{\"voice\":{\"enabled\":true,\"engine\":\"cloud\",\"consent_version\":1,\"endpoint\":\"https://api.elevenlabs.io/v1\",\"model\":\"scribe_v3\"}}", TEXT, "I said ");
        press("Dictate");
        speak(60);
        press("Finish and transcribe");
        until(() -> !text().equals("I said "));
        assertEquals("I said Hello there", text().replaceAll("[. ]+$", ""));
        assertNull(asked.get(0).with().get("xi-api-key"));
        assertEquals("https://api.elevenlabs.io/v1/speech-to-text", asked.get(1).url());
        assertEquals("synthetic-key", asked.get(1).with().get("xi-api-key"));
        assertNull(asked.get(1).with().get("Authorization"));
        // This phone's encoder is broken, so the provider got the sound as it was.
        assertTrue(new String(asked.get(1).body(), "ISO-8859-1").contains("WAVEfmt") && asked.get(1).body().length > 30_000);
        assertFalse(new File(app.getNoBackupFilesDir(), "vault/key").exists());
        assertEquals("synthetic-key", new String(vault.key("elevenlabs key", "https://api.elevenlabs.io/v1")));
    }

    /** Opus as far as anyone here looks: packets of 20 ms, each with a few bytes of what went in. Or `broken`, which makes none. */
    private static void encoder(boolean broken) {
        org.robolectric.shadows.ShadowMediaCodec.addEncoder("audio/opus", new org.robolectric.shadows.ShadowMediaCodec.CodecConfig(32_000, 32_000, (in, out) -> {
            byte[] some = new byte[Math.min(60, in.remaining())];
            in.get(some);
            in.position(in.limit());
            if (some.length == 0) return;
            some[0] = 0x48;
            if (broken) { out.put((byte) 3); return; }
            out.put(some);
        }));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aBadLineLosesNothing() throws Exception {
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        java.util.Queue<String> answers = new java.util.concurrent.ConcurrentLinkedQueue<>(List.of("", "{\"text\":\"Still here.\"}", "{\"text\":\"At last.\"}"));
        Phoney.server(a -> { if (a.body().length == 0) return ""; asked.add(a); return answers.remove(); });
        encoder(false);
        openToDictate();
        new Vault(service).write("key", "https://api.openai.com/v1", "synthetic-key");
        // The first try fails in passing. The second goes by itself.
        press("Dictate");
        speak(30);
        press("Finish and transcribe");
        until(() -> { pass(40); return text().startsWith("Still here"); });
        assertEquals(2, asked.size());
        assertTrue(new String(asked.get(1).body(), "ISO-8859-1").contains("OpusHead"));
        until(() -> { pass(40); return says("Dictate"); });
        // No network at all: it says so, and goes out once there is one.
        var net = service.getSystemService(android.net.ConnectivityManager.class);
        var shadow = Shadows.shadowOf(net);
        var one = net.getActiveNetwork();
        var info = net.getActiveNetworkInfo();
        shadow.setActiveNetworkInfo(null);
        press("Dictate");
        speak(30);
        press("Finish and transcribe");
        until(() -> { pass(40); return names().stream().anyMatch(n -> n.startsWith("No connection.")); });
        assertEquals(2, asked.size());
        shadow.setActiveNetworkInfo(info);
        for (var waits : new ArrayList<>(shadow.getNetworkCallbacks())) waits.onAvailable(one);
        until(() -> { pass(40); return text().contains("At last"); });
        assertEquals(3, asked.size());
        until(() -> !kept(service).contains("sound"));
        assertTrue("nobody listens any more", shadow.getNetworkCallbacks().isEmpty());
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aHelloThatHangsHoldsNothingUp() throws Exception {
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        var hangs = new java.util.concurrent.CountDownLatch(1);
        Phoney.server(a -> {
            if (a.body().length == 0) { try { hangs.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); } return ""; }
            asked.add(a);
            return "{\"text\":\"All the same.\"}";
        });
        encoder(false);
        openToDictate();
        new Vault(service).write("key", "https://api.openai.com/v1", "synthetic-key");
        try {
            press("Dictate");
            speak(30);
            press("Finish and transcribe");
            until(() -> { pass(10); return text().startsWith("All the same"); });
            assertEquals(1, asked.size());
        } finally { hangs.countDown(); }
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aCleanupNeverWaitsForANetwork() throws Exception {
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        encoder(false);
        openToDictate();
        open("{\"voice\":{\"enabled\":true,\"engine\":\"cloud\",\"consent_version\":1,\"mode\":\"clean\"}}", TEXT, "");
        new Vault(service).write("key", "https://api.openai.com/v1", "synthetic-key");
        var net = service.getSystemService(android.net.ConnectivityManager.class);
        var shadow = Shadows.shadowOf(net);
        var one = net.getActiveNetwork();
        var info = net.getActiveNetworkInfo();
        Phoney.server(a -> {
            if (a.body().length == 0) return "";
            asked.add(a);
            // The network goes with the answer.
            shadow.setActiveNetworkInfo(null);
            return "{\"text\":\"Said once.\"}";
        });
        press("Dictate");
        speak(30);
        press("Finish and transcribe");
        until(() -> { pass(40); return text().startsWith("Said once"); });
        until(() -> { pass(40); return says("Dictate") && shadow.getNetworkCallbacks().isEmpty(); });
        // The next one has the worker to itself, and nothing of the last goes out with the network's return.
        press("Dictate");
        speak(30);
        press("Finish and transcribe");
        until(() -> { pass(40); return names().stream().anyMatch(n -> n.startsWith("No connection.")); });
        shadow.setActiveNetworkInfo(info);
        for (var w : new ArrayList<>(shadow.getNetworkCallbacks())) w.onAvailable(one);
        until(() -> asked.size() == 2);
        assertTrue(asked.stream().allMatch(a -> a.url().endsWith("/audio/transcriptions")));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void whatWaitsForANetworkEndsWithTheKeyboard() throws Exception {
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        Phoney.server(a -> { if (a.body().length > 0) asked.add(a); return "{\"text\":\"Too late.\"}"; });
        encoder(false);
        openToDictate();
        new Vault(service).write("key", "https://api.openai.com/v1", "synthetic-key");
        var net = service.getSystemService(android.net.ConnectivityManager.class);
        var shadow = Shadows.shadowOf(net);
        var one = net.getActiveNetwork();
        var info = net.getActiveNetworkInfo();
        shadow.setActiveNetworkInfo(null);
        press("Dictate");
        speak(30);
        press("Finish and transcribe");
        until(() -> { pass(40); return names().stream().anyMatch(n -> n.startsWith("No connection.")); });
        var waits = new ArrayList<>(shadow.getNetworkCallbacks());
        assertEquals(1, waits.size());
        service.onDestroy();
        until(() -> shadow.getNetworkCallbacks().isEmpty());
        // The next keyboard has the recording, and whoever discards it there has the last word.
        open(null, TEXT, "");
        until(() -> says("Discard recording"));
        press("Discard recording");
        until(() -> !kept(service).contains("sound"));
        shadow.setActiveNetworkInfo(info);
        for (var w : waits) w.onAvailable(one);
        speak(20);
        assertEquals(List.of(), asked);
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void whatIsLeftOfADiscardedRecordingNeverTakesTheNextOnesPlace() throws Exception {
        List<Phoney.Asked> asked = java.util.Collections.synchronizedList(new ArrayList<>());
        Phoney.server(a -> { if (a.body().length > 0) asked.add(a); return "{\"text\":\"The second.\"}"; });
        var packs = new java.util.concurrent.CountDownLatch(1);
        var goesOn = new java.util.concurrent.CountDownLatch(1);
        var mark = new java.util.concurrent.atomic.AtomicInteger('-');
        var packed = new java.util.concurrent.atomic.AtomicInteger();
        org.robolectric.shadows.ShadowMediaCodec.addEncoder("audio/opus", new org.robolectric.shadows.ShadowMediaCodec.CodecConfig(32_000, 32_000, (from, to) -> {
            byte now = (byte) mark.get();
            boolean any = from.hasRemaining();
            from.position(from.limit());
            if (now == '1') { packs.countDown(); try { goesOn.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); } }
            if (any) to.put(new byte[] {0x48, now, now, now, now}); else if (now == '2') packed.incrementAndGet();
        }));
        openToDictate();
        new Vault(service).write("key", "https://api.openai.com/v1", "synthetic-key");
        // One with a pause in it is packed only once it is finished. Meanwhile whoever spoke it thinks better of it, and begins another.
        press("Dictate");
        speak(10);
        press("Recording. Pause");
        until(() -> says("Paused. Continue recording"));
        press("Paused. Continue recording");
        speak(16);
        mark.set('1');
        press("Finish and transcribe");
        packs.await();
        press("Stop transcribing and keep the recording");
        until(() -> says("Discard recording"));
        press("Discard recording");
        until(() -> { pass(40); return says("Dictate"); });
        press("Dictate");
        mark.set('2');
        goesOn.countDown();
        speak(40);
        press("Finish and transcribe");
        until(() -> { pass(40); return text().startsWith("The second"); });
        String sent = new String(asked.get(0).body(), "ISO-8859-1");
        assertTrue(sent.contains("H2222") && !sent.contains("H1111"));
        assertEquals(1, asked.size());
        // The end of the first, and of the second while it was spoken. Were the first in its place, the second would have been packed again.
        assertEquals(2, packed.get());
    }

    /** Dictation with a provider, which nothing is ever sent to here. */
    private void openToDictate() throws Exception {
        framesWait();
        Voice.open.clear();
        Phoney.keystore(true);
        Shadows.shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        open("{\"voice\":{\"enabled\":true,\"engine\":\"cloud\",\"consent_version\":1}}", TEXT, "");
    }

    private void speak(int steps) throws Exception { for (int i = 0; i < steps; i++) { Thread.sleep(5); pass(40); settle(); } }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void wordsAreWrittenWhileSomeoneSpeaksAndGoIntoTheFieldAtTheEnd() throws Exception {
        try (var f = new java.io.RandomAccessFile(new File(RuntimeEnvironment.getApplication().getNoBackupFilesDir(), "unified-a8bf3de2b393"), "rw")) { f.setLength(477274496); }
        openToDictate();
        open("{\"voice\":{\"enabled\":true,\"engine\":\"unified\"}}", TEXT, "");
        press("Dictate");
        until(() -> { pass(40); return says("Recording. Pause"); });
        assertTrue(says("Undo, nothing to undo"));
        until(() -> { pass(40); return says("Hello from"); });
        assertFalse(names().toString(), says("Undo, nothing to undo"));
        assertEquals("", text());
        press("Recording. Pause");
        until(() -> { pass(40); return says("Hello from a stream."); });
        press("Paused. Continue recording");
        until(() -> { pass(40); return says("Hello from a stream. Hello from"); });
        press("Finish and transcribe");
        until(() -> { pass(40); return text().trim().equals("Hello from a stream. Hello from a stream."); });
        until(() -> { pass(40); return says("Dictate"); });
        press("Dictate");
        until(() -> { pass(40); return says("Hello from"); });
        press("Discard recording");
        until(() -> { pass(40); return says("Dictate") && !kept(service).contains("sound"); });
        assertEquals("Hello from a stream. Hello from a stream.", text().trim());
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void tinyAsrWritesInTheLanguagesSomeoneTypes() throws Exception {
        String[] files = {"tinyasr-speech-4f4fd094f7d0=1936861", "tinyasr-tongue-40237963d601=3877996", "tinyasr-sv-f3953e13b986=42774639", "tinyasr-en-5215d4e6c90b=33400935"};
        for (String one : files) try (var f = new java.io.RandomAccessFile(new File(RuntimeEnvironment.getApplication().getNoBackupFilesDir(), one.split("=")[0]), "rw")) { f.setLength(Long.parseLong(one.split("=")[1])); }
        openToDictate();
        open("{\"languages\":[\"sv\",\"en\"],\"voice\":{\"enabled\":true,\"engine\":\"tinyasr-sv\",\"languages\":\"typed\"}}", TEXT, "");
        press("Dictate");
        until(() -> { pass(40); return says("Hello from"); });
        press("Finish and transcribe");
        until(() -> { pass(40); return text().trim().equals("Heard 2 sv,en"); });
    }

    @Config(shadows = {Call.class, OneIsHeard.class, Voice.class})
    @Test public void aCallHasItsMicrophoneBackHoweverADictationEnds() throws Exception {
        Call.begin(false);
        openToDictate();
        for (String end : new String[] {"Recording. Pause", "Finish and transcribe", "Discard recording", "it breaks", "a phone call", "the keyboard goes"}) {
            press("Dictate");
            until(() -> Call.heard && Call.ours == AudioManager.MODE_IN_COMMUNICATION);
            speak(20);
            assertTrue(end + ": " + names(), says("Recording. Pause"));
            switch (end) {
                case "it breaks" -> Voice.broken = true;
                case "a phone call" -> { Call.system = true; Call.heard = false; }
                case "the keyboard goes" -> leave();
                default -> press(end);
            }
            until(() -> { pass(40); return Call.ours == 0; });
            until(() -> !kept(service).contains("call"));
            assertFalse(end, Call.heard);
            Voice.broken = Call.system = false;
            if (end.equals("the keyboard goes")) break;
            if (says("Discard recording")) press("Discard recording"); else if (!says("Dictate")) { until(() -> says("Discard recording")); press("Discard recording"); }
        }
        // Android ended Hyvel in the middle of one. The next puts it right.
        Call.heard = true;
        assertTrue(new Vault(service).file("call").createNewFile());
        open(null, TEXT, "");
        until(() -> !kept(service).contains("call"));
        assertFalse(Call.heard);
        assertEquals(0, Call.ours);
    }

    @Config(shadows = {Call.class, OneIsHeard.class, Voice.class})
    @Test public void theNextKeyboardWaitsForTheMicrophoneOfTheLast() throws Exception {
        Call.begin(false);
        openToDictate();
        press("Dictate");
        until(() -> Call.heard && Call.ours == AudioManager.MODE_IN_COMMUNICATION);
        speak(20);
        assertEquals(1, Voice.open.size());
        Voice.most = 1;
        // Another keyboard was chosen, and this one again, before the microphone has stopped.
        Voice.stuck = System.currentTimeMillis() + 2800;
        service.onDestroy();
        open(null, TEXT, "");
        until(() -> says("Paused. Continue recording"));
        press("Paused. Continue recording");
        until(() -> { pass(40); return says("Recording. Pause") && Call.heard && Call.ours == AudioManager.MODE_IN_COMMUNICATION; });
        speak(20);
        assertEquals("one microphone at a time", 1, Voice.most);
        press("Discard recording");
        until(() -> { pass(40); return Call.ours == 0 && !kept(service).contains("call"); });
        assertFalse(Call.heard);
    }

    @Config(shadows = {Call.class, OneIsHeard.class, Voice.class})
    @Test public void whereTheSystemHasTheCallItKeepsItAndTheBarSaysSo() throws Exception {
        Call.begin(true);
        openToDictate();
        press("Dictate");
        until(() -> { pass(40); return names().stream().anyMatch(n -> n.startsWith("The call on screen has the microphone")); });
        until(() -> Call.ours == 0);
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void onlyWhatGoesOnPlayingChangesHowTheMicrophoneListens() throws Exception {
        openToDictate();
        var sound = Shadows.shadowOf(service.getSystemService(AudioManager.class));
        var music = List.of(new android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_MEDIA).build());
        Voice.sources.clear();
        sound.setActivePlaybackConfigurationsFor(music);
        press("Dictate");
        until(() -> !Voice.sources.isEmpty());
        speak(4);
        sound.setActivePlaybackConfigurationsFor(List.of());
        speak(40);
        assertEquals("it stopped", List.of(android.media.MediaRecorder.AudioSource.VOICE_RECOGNITION), Voice.sources);
        sound.setActivePlaybackConfigurationsFor(music);
        until(() -> { pass(40); return Voice.sources.size() > 1; });
        speak(40);
        assertEquals(List.of(android.media.MediaRecorder.AudioSource.VOICE_RECOGNITION, android.media.MediaRecorder.AudioSource.VOICE_COMMUNICATION), Voice.sources);
        press("Discard recording");
    }

    private void copies(String text) {
        var board = service.getSystemService(android.content.ClipboardManager.class);
        if (text == null) board.clearPrimaryClip(); else board.setPrimaryClip(android.content.ClipData.newPlainText("", text));
        settle();
    }

    /** Another app copied this so long ago. The computer's clipboard doesn't go by the clock on the wall, as Android's does. */
    private static void copiedAgo(String text, long ms) {
        var board = RuntimeEnvironment.getApplication().getSystemService(android.content.ClipboardManager.class);
        board.setPrimaryClip(android.content.ClipData.newPlainText("", text));
        org.robolectric.util.ReflectionHelpers.callInstanceMethod(board.getPrimaryClipDescription(), "setTimestamp", org.robolectric.util.ReflectionHelpers.ClassParameter.from(long.class, System.currentTimeMillis() - ms));
    }

    @Test public void aLinkCopiedWhileTheKeyboardWasGoneIsOfferedOnceItIsBack() throws Exception {
        copiedAgo("https://youtu.be/lYBUbBu4W08?si=share", 5000);
        open("{}", TEXT, "");
        press("Paste sharing.sh");
        assertEquals("https://sharing.sh/lYBUbBu4W08", text().trim());
    }

    /** Android may end the keyboard at any time, while the copy stays. */
    @Test public void aKeyboardThatStartsAgainKnowsWhatWasPastedAndWhatWasCopiedInPrivate() throws Exception {
        for (boolean hidden : new boolean[] {false, true}) {
            copiedAgo("https://youtu.be/lYBUbBu4W08", hidden ? 7000 : 5000);
            open("{}", hidden ? TEXT | android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD : TEXT, "");
            if (!hidden) press("Paste sharing.sh");
            service.onFinishInput();
            service.onDestroy();
            open("{}", TEXT, "");
            assertFalse(names().contains("Paste sharing.sh"));
            press("Clipboard");
            assertEquals(!hidden, names().stream().anyMatch(n -> n.contains("On the clipboard")));
            service.onFinishInput();
            service.onDestroy();
        }
    }

    /** Whoever has the clipboard cleared on lock doesn't find in the panel what they copied before, even if the keyboard only started after that. */
    @Test public void whatWasCopiedBeforeTheLockStaysHiddenAlsoIfTheKeyboardStartsLocked() throws Exception {
        var guard = Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(android.app.KeyguardManager.class));
        guard.setIsDeviceSecure(true);
        for (boolean locked : new boolean[] {false, true}) {
            copiedAgo("meet at nine", 200_000);
            guard.setIsDeviceLocked(locked);
            open("{\"clipboard_history\":true,\"clipboard\":{\"clear_on_lock\":true}}", TEXT, "");
            guard.setIsDeviceLocked(false);
            service.onStartInputView(service.getCurrentInputEditorInfo(), true);
            settle();
            press("Clipboard");
            assertEquals(!locked, names().stream().anyMatch(n -> n.contains("On the clipboard")));
            service.onFinishInput();
            service.onDestroy();
        }
    }

    /** The keyboard hears late of a copy from before it started, when there is another one already. */
    @Test public void aCopyHeardOfLateIsNeverTakenForTheNewestOne() throws Exception {
        var guard = Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(android.app.KeyguardManager.class));
        guard.setIsDeviceSecure(true);
        open("{\"clipboard_history\":true,\"clipboard\":{\"clear_on_lock\":true}}", TEXT, "");
        copiedAgo("the older one", 4000);
        service.onStartInputView(service.getCurrentInputEditorInfo(), true);
        // It was read, but word of it still waits here.
        var read = new java.util.concurrent.CountDownLatch(1);
        KeyboardService.DISK.execute(read::countDown);
        read.await();
        SystemClock.setCurrentTimeMillis(SystemClock.uptimeMillis() + 1);
        copies("the newest one");
        assertTrue(names().contains("Paste what you copied: the newest one"));
        guard.setIsDeviceLocked(true);
        service.sendBroadcast(new android.content.Intent(android.content.Intent.ACTION_SCREEN_OFF));
        settle();
        guard.setIsDeviceLocked(false);
        service.onStartInputView(service.getCurrentInputEditorInfo(), true);
        settle();
        press("Clipboard");
        assertFalse(names().toString(), names().stream().anyMatch(n -> n.contains("the newest one")));
    }

    @Test public void aLinkIsOfferedAsLongAsAndroidKeepsItAndWordsForTwoMinutes() throws Exception {
        for (String text : new String[] {"https://youtu.be/lYBUbBu4W08?si=share", "meet at nine"}) for (long ago : new long[] {60_000, 130_000, 3_500_000, 3_700_000}) {
            copiedAgo(text, ago);
            open("{}", TEXT, "");
            boolean link = text.startsWith("https");
            assertEquals(text + " " + ago, link && ago < 3_600_000 || ago < 120_000, names().contains(link ? "Paste sharing.sh" : "Paste what you copied: " + text));
            service.onFinishInput();
            service.onDestroy();
        }
    }

    /** Some apps put a link on the clipboard as an address, and call it a secret or put more beside it. */
    @Test public void aLinkIsReadHoweverItWasCopied() throws Exception {
        open("{}", TEXT, "");
        var board = service.getSystemService(android.content.ClipboardManager.class);
        var clip = android.content.ClipData.newRawUri("", android.net.Uri.parse("https://youtu.be/lYBUbBu4W08?si=share"));
        board.setPrimaryClip(clip);
        settle();
        press("Paste sharing.sh");
        assertEquals("https://sharing.sh/lYBUbBu4W08", text());
        press("Undo");
        assertEquals("", text());
        clip.addItem(new android.content.ClipData.Item("more"));
        var marks = new android.os.PersistableBundle();
        marks.putBoolean(Clips.SENSITIVE, true);
        clip.getDescription().setExtras(marks);
        board.setPrimaryClip(clip);
        settle();
        assertFalse(names().contains("Paste sharing.sh"));
        hold("Paste", 800);
        assertEquals("https://sharing.sh/lYBUbBu4W08", text());
    }

    @Test public void theClipboardShowsWhatAndroidHasNowAndALinkInTheTextTurnsIntoItsSharingLink() throws Exception {
        copiedAgo("so youtu.be/lYBUbBu4W08", 9_000_000);
        open("{}", TEXT, "see ");
        press("Clipboard");
        press("Paste so youtu.be/lYBUbBu4W08. On the clipboard");
        assertEquals("see so youtu.be/lYBUbBu4W08", text());
        press("Turn the link here into a sharing.sh link");
        assertEquals("see so https://sharing.sh/lYBUbBu4W08", text());
        // From wherever the cursor went, and in the middle of it too.
        field.setSelection(0);
        settle();
        press("Undo");
        assertEquals("see so youtu.be/lYBUbBu4W08", text());
        field.setSelection(20);
        settle();
        press("Turn the link here into a sharing.sh link");
        assertEquals("see so https://sharing.sh/lYBUbBu4W08", text());
    }

    private String copied() { return service.getSystemService(android.content.ClipboardManager.class).getPrimaryClip().getItemAt(0).getText().toString(); }

    /** Android's own field, asked to copy with nothing selected, copies nothing over what was there. */
    @Test public void copyAndPasteKnowWhenThereIsNothingToDo() throws Exception {
        open("{}", TEXT, "one two");
        copies("kept");
        field.onTextContextMenuItem(android.R.id.copy);
        assertEquals("that is why", "", copied());
        copies("kept");
        press("Copy, nothing selected");
        assertEquals("kept", copied());
        field.setSelection(4, 7);
        settle();
        press("Copy");
        assertEquals("two", copied());
        field.setSelection(0);
        settle();
        press("Paste");
        assertEquals("twoone two", text());
        copies(null);
        press("Paste, the clipboard is empty");
        assertEquals("twoone two", text());
        copies("more");
        press("Paste");
        assertEquals("twomoreone two", text());
    }

    /** Also far from where it happened, and of what the app did itself. */
    @Test public void undoTakesBackWhatWasDoneWhereverTheCursorIs() throws Exception {
        String far = java.util.stream.IntStream.range(1000, 2500).mapToObj(i -> "w" + i + " ").collect(java.util.stream.Collectors.joining());
        open("{}", TEXT, far);
        type("teh cat ");
        assertEquals(far + "the cat ", text());
        for (String left : new String[] {"the ", "teh ", ""}) {
            field.setSelection(0);
            settle();
            press("Undo");
            assertEquals(left, text().substring(far.length()));
        }
        press("Redo");
        press("Redo");
        field.setSelection(0, 6);
        settle();
        press("Backspace");
        field.setSelection(12, 18);
        settle();
        // The app's own menu.
        copies("pasted ");
        field.onTextContextMenuItem(android.R.id.paste);
        settle();
        assertEquals("w1001 w1002 pasted w1004 ", text().substring(0, 25));
        press("Undo");
        press("Undo");
        assertEquals(far + "the ", text());
    }

    /** Web pages say what is around the cursor and not where that is. */
    @Test public void aFieldThatDoesNotSayWhereItsTextIsStillHasUndoAndLinks() throws Exception {
        placeless = true;
        open("{}", TEXT, "so https://youtu.be/lYBUbBu4W08 then ");
        type("teh ");
        field.setSelection(20);
        settle();
        press("Turn the link here into a sharing.sh link");
        assertEquals("so https://sharing.sh/lYBUbBu4W08 then the ", text());
        field.setSelection(0);
        settle();
        for (String left : new String[] {"so https://youtu.be/lYBUbBu4W08 then the ", "so https://youtu.be/lYBUbBu4W08 then teh ", "so https://youtu.be/lYBUbBu4W08 then "}) { press("Undo"); assertEquals(left, text()); }
    }

    /** Only the app can undo what it did unseen. It gets Control and Z, which go nowhere on this computer. */
    @Test public void undoIsUpToTheAppOnceItChangedTheTextAndDimAfterItDidNothing() throws Exception {
        // Here an animation is over at once and takes the clock with it, past the time that the app has to answer.
        org.robolectric.util.ReflectionHelpers.callStaticMethod(android.animation.ValueAnimator.class, "setDurationScale", org.robolectric.util.ReflectionHelpers.ClassParameter.from(float.class, 0f));
        open("{}", TEXT, "");
        node("Undo, nothing to undo");
        type("teh cat ");
        // It was sent.
        field.setText("");
        settle();
        press("Undo");
        node("Undo");
        pass(600);
        settle();
        node("Undo, nothing to undo");
        field.setSelection(text().length());
        settle();
        type("x");
        node("Undo");
    }

    @Test public void theReportSaysHowLongKeysTakeAndNothingOfWhatWasTyped() throws Exception {
        open("{}", TEXT, "");
        type("zorblequa ");
        Hand h = new Hand("{}");
        h.press("About");
        h.press("Share a diagnostic report");
        var shared = Shadows.shadowOf(RuntimeEnvironment.getApplication()).getNextStartedActivity().<android.content.Intent>getParcelableExtra(android.content.Intent.EXTRA_INTENT);
        String report = shared.getStringExtra(android.content.Intent.EXTRA_TEXT);
        assertTrue(report, report.matches("(?s).*Finger to done: [0-9.]+ / [0-9.]+ / [0-9.]+, of \\d+\nTouch: [0-9.]+ / .*\n- a key and its suggestions: [0-9.]+ / .*\n-- finding the words: [0-9.]+ / .*\n-- telling the app: [0-9.]+ / .*\nDrawing: [0-9.]+ / .*"));
        for (String part : new String[] {"Swiping: ", "Scrolling: ", "Dictating: ", "On the screen: ", "Off the screen: ", "Longest hold-ups", "Last dictation"}) assertTrue(part + " in " + report, report.contains(part));
        assertTrue(report, report.contains("Hyvel 0.") && report.contains("supply.notes.devkeyboard.dev") && !report.contains("zorble"));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void theMicrophoneKeyLeadsToItsSetupAndDictationStartsOnceTheFieldIsBack() throws Exception {
        framesWait();
        Phoney.keystore(true);
        var app = RuntimeEnvironment.getApplication();
        try (var f = new java.io.RandomAccessFile(new File(app.getNoBackupFilesDir(), "parakeet-7dd44c74a331"), "rw")) { f.setLength(135373280); }
        open("{\"voice\":{\"enabled\":true,\"engine\":\"parakeet\"}}", TEXT, "I said ");
        press("Dictate");
        settle();
        var led = Shadows.shadowOf(app).getNextStartedActivity();
        assertEquals("dictate", led.getStringExtra("page"));
        // The keys stay.
        type("so ");
        assertEquals("I said so ", text());
        leave();
        Hand h = new Hand(null, "dictate");
        var screen = Shadows.shadowOf(h.screen.get());
        int code = screen.getLastRequestedPermission().requestCode;
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        h.screen.get().onRequestPermissionsResult(code, new String[] {android.Manifest.permission.RECORD_AUDIO}, new int[] {android.content.pm.PackageManager.PERMISSION_GRANTED});
        assertTrue(h.names().toString(), h.screen.get().isFinishing());
        start();
        service.onStartInputView(service.getCurrentInputEditorInfo(), false);
        for (int i = 0; i < 40; i++) { Thread.sleep(5); pass(40); settle(); }
        press("Finish and transcribe");
        until(() -> text().contains("Parakeet"));
        assertEquals("I said so Hello from Parakeet", text().replaceAll("[. ]+$", ""));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void theFirstRecordingDoesNotOpenTheHistory() throws Exception {
        openToDictate();
        Vault vault = new Vault(service);
        vault.write("transcripts", "", "[{\"original\":\"old words\"}]");
        press("Dictate");
        until(() -> { pass(40); return says("Recording. Pause"); });
        assertTrue(vault.file("transcripts").exists());
        assertFalse(vault.file("dictations.db").exists());
        press("Discard recording");
        until(() -> says("Dictate"));
        press("Clipboard");
        until(() -> says("Voice"));
        press("Voice");
        assertTrue(names().stream().anyMatch(n -> n.contains("old words")));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aMicrophoneThatOutlivesTheWaitStillReportsThatItClosed() throws Exception {
        Phoney.keystore(true);
        var app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        var closed = new java.util.concurrent.LinkedBlockingQueue<Long>();
        var recorder = new Dictation(app, new Keys(0) {
            @Override InputConnection field() { return null; }
            @Override void act() {}
            @Override void host(int what, int amount, String text) {}
            @Override void later(Runnable r) { r.run(); }
            @Override void tell(int what, long job, long n, byte[] data) {
                if (what == Dictation.FIRST + 18) closed.add(job);
            }
        });
        Voice.reading = new java.util.concurrent.CountDownLatch(1);
        Voice.release = new java.util.concurrent.CountDownLatch(1);
        try {
            recorder.obey(1, 76, "test\0test", null);
            assertTrue(Voice.reading.await(5, java.util.concurrent.TimeUnit.SECONDS));
            recorder.obey(3, 76, "", null);
            Dictation.disk.submit(() -> {}).get(6, java.util.concurrent.TimeUnit.SECONDS);
            assertTrue(closed.isEmpty());
            Voice.release.countDown();
            assertEquals(Long.valueOf(76), closed.poll(2, java.util.concurrent.TimeUnit.SECONDS));
            assertTrue(Voice.open.isEmpty());
        } finally {
            Voice.release.countDown();
            Voice.reading = Voice.release = null;
            recorder.end();
        }
    }

    private void fromToml(boolean online) throws Exception {
        framesWait();
        Phoney.keystore(true);
        var app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        encoder(false);
        Phoney.server(online ? a -> "{\"text\":\"Hello there.\"}" : null);
        new Vault(app).write("key", "https://api.openai.com/v1", "synthetic-key");
        var file = new File(app.getFilesDir(), "config.toml");
        Files.writeString(file.toPath(), """
            version = 26
            [appearance]
            mode = "compact"
            number_row = false
            [typing]
            autocorrect = false
            [language]
            mode = "en"
            [voice]
            enabled = true
            consent_version = 1
            languages = "en"
            endpoint = "https://api.openai.com/v1"
            mode = "literal"
            """);
        if (!online) try (var f = new java.io.RandomAccessFile(new File(app.getNoBackupFilesDir(), "parakeet-7dd44c74a331"), "rw")) { f.setLength(135373280); }
        open(null, TEXT, "");
        press("Dictate");
        speak(50);
        press("Finish and transcribe");
        assertTrue(History.voice(app).optBoolean("enabled"));
        until(() -> { pass(100); return text().contains(online ? "Hello there" : "Parakeet"); });
        assertTrue(new History(app).recent().contains(online ? "Hello there" : "Parakeet"));
        assertFalse(file.exists());
        assertTrue(Hand.saved().contains("\"autocorrect\":false"));
    }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void theFirstOnlineDictationUsesTheOldTomlBeforeSettingsOpens() throws Exception { fromToml(true); }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void theFirstOfflineDictationUsesTheOldTomlBeforeSettingsOpens() throws Exception { fromToml(false); }

    @Config(shadows = {NobodyElseRecords.class, Voice.class})
    @Test public void aLocalEngineInTomlNeverNeedsCloudConsentOrSettings() throws Exception {
        framesWait();
        Phoney.keystore(true);
        var app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(android.Manifest.permission.RECORD_AUDIO);
        Files.writeString(new File(app.getFilesDir(), "config.toml").toPath(), """
            version = 26
            [voice]
            enabled = true
            engine = "parakeet"
            """);
        try (var f = new java.io.RandomAccessFile(new File(app.getNoBackupFilesDir(), "parakeet-7dd44c74a331"), "rw")) { f.setLength(135373280); }
        bare = true;
        open(null, TEXT, "");
        assertEquals("parakeet", History.voice(app).optString("engine"));
        press("Dictate");
        speak(50);
        press("Finish and transcribe");
        until(() -> text().contains("Parakeet"));
        assertTrue(new History(app).recent().contains("Parakeet"));
    }
}
