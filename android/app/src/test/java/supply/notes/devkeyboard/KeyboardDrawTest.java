package supply.notes.devkeyboard;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import android.content.ContextWrapper;
import android.content.res.Resources;
import android.graphics.Canvas;
import android.util.DisplayMetrics;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

/**
 * A full keyboard frame's Java side (the key loop, colours, labels, hints)
 * on the host JVM, where android.jar's Canvas and Paint do nothing: what it
 * allocates and its cost. Drawing itself (Skia) needs the phone.
 */
public class KeyboardDrawTest {
    @Test
    public void shortSuggestionsKeepTheirTapWidthWhileLongerNeighboursShrink() {
        int[] minimum = {56, 72, 80};
        for (int room = 0; room <= 420; room++) {
            int[] widths = {56, 90, 100, 84};
            Strips.fitSuggestions(room, widths, minimum, 3);
            if (room < 208) {
                assertArrayEquals(new int[]{56, 90, 100, 84}, widths);
            } else {
                assertEquals(room, widths[0] + widths[1] + widths[2]);
                for (int i = 0; i < 3; i++) assertTrue(widths[i] >= minimum[i]);
                if (room <= 246) assertEquals(56, widths[0]);
                assertEquals(84, widths[3]);
            }
        }
    }

    @Test
    public void oneOrTwoSuggestionsCanFillTheRowEvenWhenBothAreAtMinimum() {
        int[] widths = {56, 56};
        Strips.fitSuggestions(175, widths, new int[]{56, 56}, 2);
        assertArrayEquals(new int[]{88, 87}, widths);
        Strips.fitSuggestions(175, widths, new int[]{56}, 1);
        assertArrayEquals(new int[]{175, 87}, widths);
    }

    @Test
    public void toolsShareTheRowOrLeaveHalfAToolToShowThereIsMore() {
        assertEquals(108, Strips.Tools.cell(1080, 10, 105)); // a 411 dp phone: the width of a number key
        for (int room = 500; room <= 2600; room++) {
            for (int count = 1; count <= 12; count++) {
                int cell = Strips.Tools.cell(room, count, 105);
                assertTrue(cell >= 105);
                if (cell * count <= room) assertTrue(room - cell * count < count);
                else assertEquals(.5f, room / (float) cell % 1, .15f);
            }
        }
    }

    @Test
    public void shortLandscapeSharesWidthBetweenEmojiResultsAndKeys() {
        assertEquals(840, EmojiPicker.fit(2100, 522, 117, 390, true).sideWidth());
        assertEquals(288, EmojiPicker.fit(576, 240, 48, 390, true).sideWidth());
        assertEquals(287, EmojiPicker.fit(575, 240, 48, 390, true).sideWidth());
        assertEquals(685, EmojiPicker.fit(1370, 424, 117, 390, true).sideWidth());
        assertEquals(240, EmojiPicker.fit(480, 190, 48, 390, true).sideWidth());
        assertEquals(180, EmojiPicker.fit(360, 144, 48, 320, true).sideWidth());
        assertEquals(EmojiPicker.SearchLayout.STACKED, EmojiPicker.fit(860, 336, 48, 390, true));
    }

    @Test
    public void extraShortPrivateSearchStillHasKeysOnTheUnfoldedKeyboard() {
        assertEquals(EmojiPicker.SearchLayout.INLINE, EmojiPicker.fit(2152, 315, 117, 852, true));
        assertEquals(EmojiPicker.SearchLayout.INLINE, EmojiPicker.fit(2152, 607, 117, 852, true));
        assertEquals(EmojiPicker.SearchLayout.INLINE, EmojiPicker.fit(1024, 288, 48, 600, true));
        assertEquals(EmojiPicker.SearchLayout.INLINE, EmojiPicker.fit(852, 161, 48, 852, false));
        assertEquals(EmojiPicker.SearchLayout.STACKED, EmojiPicker.fit(852, 267, 48, 852, false));
        assertEquals(180, EmojiPicker.fit(360, 157, 48, 360, false).sideWidth());
    }

    @Test
    public void shortPortraitSharesWidthWhenStackingWouldFlattenTheKeys() {
        assertEquals(390, EmojiPicker.fit(780, 499, 117, 320, false).sideWidth());
        assertEquals(160, EmojiPicker.fit(320, 223, 48, 320, false).sideWidth());
        assertEquals(EmojiPicker.SearchLayout.STACKED, EmojiPicker.fit(320, 224, 48, 320, false));
        assertEquals(205, EmojiPicker.fit(411, 204, 48, 411, false).sideWidth());
        assertEquals(EmojiPicker.SearchLayout.STACKED, EmojiPicker.fit(411, 240, 48, 411, false));
    }

    @Test
    public void compactSearchKeepsAFullCellForTheQuery() {
        for (int width : new int[]{320, 360, 390, 479, 480, 576, 860}) {
            for (boolean landscape : new boolean[]{true, false}) {
                EmojiPicker.SearchLayout layout = EmojiPicker.fit(width, 151, 48, 320, landscape);
                int buttons = layout.clearInFooter(48) ? 2 : 3;
                assertTrue(layout.sideWidth() - buttons * 48 >= 48);
                assertEquals(width < 480, layout.clearInFooter(48));
            }
        }
        assertFalse(EmojiPicker.SearchLayout.STACKED.clearInFooter(48));
        assertFalse(EmojiPicker.SearchLayout.INLINE.clearInFooter(48));
        assertFalse(EmojiPicker.SearchLayout.BROWSE.clearInFooter(48));
    }

    @Test
    public void shortDisplaysLeaveRoomForAnEditorRow() {
        assertEquals(405, KeyboardView.keyHeightLimit(522, 117));
        assertEquals(300, KeyboardView.keyHeightLimit(400, 117));
        assertEquals(0, KeyboardView.keyHeightLimit(0, 117));
    }

    private static final float D = 2.625f; // the Fold7's density

    /** The cover screen's letters with the number row: 5 rows, 43 keys, hints on the letters. */
    static String snapshot() throws Exception {
        String[] rows = {"1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"};
        JSONArray keys = new JSONArray();
        float w = 411 * D / 10, h = 56 * D;
        int id = 0;
        for (int r = 0; r < rows.length; r++) {
            String row = rows[r];
            float left = (411 * D - row.length() * w) / 2;
            for (int i = 0; i < row.length(); i++) {
                String c = row.substring(i, i + 1);
                keys.put(key(id++, left + i * w, r * h, w, h, c, r > 0 ? "1234567890".substring(i % 10, i % 10 + 1) : null, 0));
            }
        }
        keys.put(key(id++, 0, 3 * h, 1.5f * w, h, "Shift", null, 1).put("icon", "shift"));
        keys.put(key(id++, 8.5f * w, 3 * h, 1.5f * w, h, "Delete", null, 1).put("icon", "backspace"));
        keys.put(key(id++, 0, 4 * h, 1.5f * w, h, "?123", null, 1));
        keys.put(key(id++, 1.5f * w, 4 * h, w, h, ",", null, 0));
        keys.put(key(id++, 2.5f * w, 4 * h, 5 * w, h, "English", null, 0).put("a11y", "Space"));
        keys.put(key(id++, 7.5f * w, 4 * h, w, h, ".", null, 0));
        keys.put(key(id, 8.5f * w, 4 * h, 1.5f * w, h, "Enter", null, 4).put("icon", "enter"));
        return new JSONObject().put("bounds_gen", 1).put("layer", "base").put("split", false)
                .put("gap_x", 5.33f * D).put("gap_y", 11.9f * D).put("keys", keys).toString();
    }

    private static JSONObject key(int id, float x, float y, float w, float h, String label, String hint, int style)
            throws Exception {
        JSONObject k = new JSONObject().put("id", id).put("x", x).put("y", y).put("w", w).put("h", h)
                .put("label", label).put("a11y", label).put("style", style);
        return hint == null ? k : k.put("hint", hint);
    }

    /** A context with the Fold7's density (all the view reads from it here). */
    static ContextWrapper context() {
        DisplayMetrics m = new DisplayMetrics();
        m.density = D;
        Resources res = new Resources(null, m, null) {
            @Override public DisplayMetrics getDisplayMetrics() { return m; }
        };
        return new ContextWrapper(null) {
            @Override public Resources getResources() { return res; }
        };
    }

    static KeyboardView view(Theme theme) throws Exception {
        KeyboardView v = new KeyboardView(context(), new KeyboardView.Host() {
            @Override public long handle() { return 0; }
            @Override public void applyEffects(String json) {}
            @Override public boolean liftToType() { return false; }
        }, theme);
        v.show(snapshot(), new int[] {12}); // a letter held down
        assertEquals(43, v.presentation().getJSONArray("keys").length());
        return v;
    }

    @Test
    public void onlyMenusExposeCellsToAccessibility() throws Exception {
        KeyboardView v = view(Theme.preset("dark", true));
        JSONObject s = new JSONObject(snapshot());
        JSONObject menu = new JSONObject().put("id", 1).put("key", 12).put("accessible", false)
                .put("selected", 0).put("cells", new JSONArray().put(key(0, 3, 5, 40, 40, "あ", null, 0)));
        v.show(s.put("popup", menu.put("preview", true)).toString(), new int[] {12});
        assertEquals(0, v.menuCellCount());
        menu.remove("preview");
        menu.put("accessible", true);
        v.show(s.toString(), new int[0]);
        assertEquals(1, v.menuCellCount());
        v.show(snapshot(), new int[0]);
        assertEquals(0, v.menuCellCount());
    }

    /** Allocated bytes and µs per frame over `frames` frames, after warming up. */
    static double[] measure(KeyboardView v, int frames) throws Throwable {
        Canvas canvas = new Canvas();
        // The host JVM's allocation counter (android.jar hides java.lang.management from the compiler).
        Object threads = Class.forName("java.lang.management.ManagementFactory").getMethod("getThreadMXBean").invoke(null);
        // A primitive handle avoids counting reflection's varargs and boxed result.
        var bytes = java.lang.invoke.MethodHandles.lookup().unreflect(Class.forName("com.sun.management.ThreadMXBean")
                .getMethod("getCurrentThreadAllocatedBytes")).bindTo(threads);
        // JDK 21 showed one-time allocations around frame 20,000 on the first preset.
        for (int i = 0; i < 50_000; i++) v.onDraw(canvas);
        // On a busy machine they come later, once. A frame that allocates does so in every round.
        long allocated = Long.MAX_VALUE, ns = Long.MAX_VALUE;
        for (int round = 0; round < 3; round++) {
            long before = (long) bytes.invokeExact(), t0 = System.nanoTime();
            for (int i = 0; i < frames; i++) v.onDraw(canvas);
            ns = Math.min(ns, System.nanoTime() - t0);
            allocated = Math.min(allocated, (long) bytes.invokeExact() - before);
        }
        return new double[] {allocated, ns / 1000.0 / frames};
    }

    /** With a preset, and with changes on top of one (shadows or borders: one more rectangle a key). */
    @Test
    public void aKeyboardFrameAllocatesNothing() throws Throwable {
        String[] changes = {null, "{\"edge\":\"2\",\"radius\":\"12\",\"accent\":\"f38ba8\"}", "{\"edge\":\"1\",\"hints\":\"0\"}"};
        for (String change : changes) {
            KeyboardView v = view(Theme.preset("dark", true));
            v.setTheme(Theme.resolve("catppuccin-mocha", true, change == null ? null : new JSONObject(change)));
            double[] r = measure(v, 5000);
            System.out.println("Keyboard frame (43 keys, " + change + "): " + r[1] + " µs, " + (long) r[0]
                    + " bytes over 5000 frames");
            assertEquals(0, (long) r[0]);
        }
    }
}
