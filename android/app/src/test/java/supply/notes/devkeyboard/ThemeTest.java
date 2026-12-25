package supply.notes.devkeyboard;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotEquals;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import org.json.JSONObject;
import org.junit.Test;

import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;

public class ThemeTest {
    /** Every value Settings offers. */
    private static List<String> prefs() {
        List<String> out = new ArrayList<>();
        for (String[] g : Theme.GROUPS) for (int i = 1; i < g.length; i += 2) out.add(g[i]);
        return out;
    }

    /** Every preset, light and dark, the wallpaper one from a sample palette. */
    private static List<Theme> all() {
        List<Theme> out = new ArrayList<>();
        for (String id : prefs()) {
            for (boolean night : new boolean[] {false, true}) {
                // A plausible wallpaper scheme: tones of one hue from light (low ids) to dark.
                out.add(id.equals("dynamic") ? Theme.dynamic(ThemeTest::tone, night, null) : Theme.preset(id, night));
            }
        }
        return out;
    }

    /** android.R.color's system tones run 0, 10, 50, 100 … 1000 within each family. */
    private static int tone(int res) {
        int[] lightness = {255, 250, 238, 224, 200, 176, 150, 120, 96, 70, 46, 28, 0};
        int step = Math.floorMod(res - android.R.color.system_accent1_0, 13);
        int l = lightness[step];
        return 0xFF000000 | Math.max(0, l - 30) << 16 | Math.max(0, l - 15) << 8 | l;
    }

    @Test
    public void everyPresetResolvesAndTheFamiliesFollowThePhone() throws Exception {
        String rust = new String(Files.readAllBytes(Paths.get("../../crates/core/src/config.rs")));
        for (String id : prefs()) {
            assertTrue(id + " is in config.rs's THEMES (else the settings model drops it)", rust.contains('"' + id + '"'));
            Theme day = Theme.preset(id, false), night = Theme.preset(id, true);
            if (id.equals("dynamic")) continue;
            if (day == night) assertEquals(id, day.id); // resolved once, shared
            else assertTrue(id + " pairs a light and a dark preset", !day.dark && night.dark);
        }
        assertEquals("catppuccin-latte", Theme.preset("catppuccin", false).id);
        assertEquals("catppuccin-mocha", Theme.preset("catppuccin", true).id);
        assertEquals("light", Theme.preset("auto", false).id);
        assertEquals("dark", Theme.preset("auto", true).id);
        assertEquals("dark", Theme.preset("purple", true).id);
        assertEquals("dynamic", Theme.dynamic(ThemeTest::tone, true, null).id);
    }

    @Test public void dictationFollowsTheChosenAccent() throws Exception {
        Theme custom = Theme.resolve("dark", true, new JSONObject().put("accent", "72e5c4"));
        assertEquals(0xff72e5c4, custom.scope);
        assertNotEquals(Theme.preset("dark", true).scopeCool, custom.scopeCool);
        // Neither amber nor the cool colour reads on this grey as it is.
        Theme grey = Theme.resolve("light", false, new JSONObject().put("background", "999999").put("accent", "000000")
                .put("text", "000000"));
        assertTrue(Theme.apart(grey.scopePaused, grey.scope) && Theme.contrast(grey.scopePaused, grey.background) >= 3);
    }

    @Test
    public void labelsStayLegibleOnEveryPreset() {
        for (Theme t : all()) {
            String at = t.id + (t.dark ? " dark" : " light");
            assertTrue(at + ": label on key", Theme.contrast(t.keyText, t.key) >= 4.5);
            assertTrue(at + ": label on special key", Theme.contrast(t.keyText, t.keyFunction) >= 4.5);
            assertTrue(at + ": label on pressed key", Theme.contrast(t.keyText, t.keyPressed) >= 3);
            assertTrue(at + ": strip words", Theme.contrast(t.stripText, t.background) >= 4.5);
            assertTrue(at + ": hint on key", Theme.contrast(t.hint, t.key) >= 3);
            assertTrue(at + ": ink on accent", Theme.contrast(t.onAccent, t.accent) >= 3);
            assertTrue(at + ": a pause changes the colour", Theme.apart(t.scopePaused, t.scope));
            for (int dot : new int[]{t.scope, t.scopeCore, t.scopeCool, t.scopePaused, t.scopePausedCore})
                assertTrue(at + " voice dots", Theme.contrast(dot, t.background) >= 3);
            assertTrue(at + ": keys stand out", Theme.contrast(t.key, t.background) >= 1.1
                    || Theme.contrast(t.keyFunction, t.background) >= 1.1);
        }
    }

    @Test
    public void changesApplyOnTopOfThePreset() throws Exception {
        JSONObject custom = new JSONObject().put("accent", "F38BA8").put("radius", "3").put("edge", "1")
                .put("hints", "0").put("size", "120").put("unknown", "x").put("key", "not a colour");
        Theme mocha = Theme.preset("catppuccin-mocha", true), t = Theme.resolve("catppuccin", true, custom);
        assertEquals("catppuccin-mocha", t.id);
        assertEquals(0xFFF38BA8, t.accent);
        assertEquals(mocha.key, t.key); // an invalid value keeps the preset's
        assertEquals(mocha.keyText, t.keyText);
        assertEquals(3, t.radius);
        assertEquals(Theme.EDGE_BORDER, t.edge);
        assertEquals(0, t.hints);
        assertEquals(120, t.size);
        assertEquals(Theme.RANGE[0][2], mocha.radius);
        assertNotEquals("shift-on follows the accent", mocha.keyActive, t.keyActive);
        assertSame(mocha, Theme.resolve("catppuccin-mocha", true, new JSONObject()));
    }

    /** Whatever colours a person picks, labels, hints and Enter's icon stay readable (3:1). */
    @Test
    public void noChoiceOfColoursHidesTheLabels() throws Exception {
        Random random = new Random(7);
        for (int n = 0; n < 5000; n++) {
            JSONObject custom = new JSONObject();
            for (String k : Theme.COLOURS) {
                if (random.nextInt(3) > 0) custom.put(k, String.format("%06x", random.nextInt(0x1000000)));
            }
            String pref = prefs().get(random.nextInt(prefs().size()));
            Theme t = pref.equals("dynamic") ? Theme.dynamic(ThemeTest::tone, n % 2 == 0, custom)
                    : Theme.resolve(pref, n % 2 == 0, custom);
            String at = pref + " " + custom;
            assertTrue(at + ": label on key", Theme.contrast(t.keyText, t.key) >= 3);
            assertTrue(at + ": label on special key", Theme.contrast(t.keyText, t.keyFunction) >= 3);
            assertTrue(at + ": hint on key", Theme.contrast(t.hint, t.key) >= 3);
            assertTrue(at + ": ink on accent", Theme.contrast(t.onAccent, t.accent) >= 3);
            assertTrue(at + ": settings control on card", Theme.contrast(t.control, t.card) >= 4.5);
            assertTrue(at + ": settings control on page", Theme.contrast(t.control, t.page) >= 4.5);
            assertTrue(at + ": strip words", Theme.contrast(t.stripText, t.background) >= 3);
        }
    }

    @Test
    public void aSharedThemeRoundTripsAndOnlyValidOnesPaste() throws Exception {
        JSONObject custom = new JSONObject().put("accent", "89b4fa").put("edge", "2").put("size", "110");
        String shared = Theme.share("catppuccin", custom);
        assertEquals("hyvel-theme:catppuccin,accent=89b4fa,edge=2,size=110", shared);
        JSONObject pasted = Theme.paste("  " + shared + "\n");
        assertEquals("catppuccin", pasted.getString("theme"));
        assertEquals(custom.toString(), pasted.getJSONObject("theme_custom").toString());
        assertEquals("{}", Theme.paste("hyvel-theme:nord,glow=1").getJSONObject("theme_custom").toString());
        for (String bad : new String[] {"", "nord", "hyvel-theme:", "hyvel-theme:purple", "hyvel-theme:nord,accent=red",
                "hyvel-theme:nord,radius=99", "hyvel-theme:nord,size", "hyvel-theme:nord," + "x".repeat(400)}) {
            assertThrows(bad, IllegalArgumentException.class, () -> Theme.paste(bad));
        }
    }
}
