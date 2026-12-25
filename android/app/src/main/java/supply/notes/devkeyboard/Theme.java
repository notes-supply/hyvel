package supply.notes.devkeyboard;

import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Typeface;
import android.graphics.fonts.Font;
import android.graphics.fonts.FontFamily;
import android.util.SparseArray;

import org.json.JSONException;
import org.json.JSONObject;

import java.util.HashMap;
import java.util.Map;
import java.util.function.IntUnaryOperator;

/**
 * Design tokens shared by the key surface, the strips, the panels, the
 * dictation scope and the settings app: one palette per preset, what the
 * person changed on top of it (`theme_custom`), radii, spacing and type
 * sizes. A theme is resolved once per change into these final ints;
 * renderers keep their paints and read the ints, never a lookup per frame.
 * Light and Dark, the keyboard's typeface (Inter) and the key palettes
 * (Black, White, Navy, Forest, Ember, Burgundy: KeyColors.kt) are hex's; the
 * scope uses the theme accent. The
 * other presets are their projects' official palettes (sources in DATA).
 */
final class Theme {
    /** Settings › Layout › Theme, in its order: a heading ("" continues the one above on a new row), then value, name pairs. */
    static final String[][] GROUPS = {
            {"System", "auto", "System", "dynamic", "Wallpaper"},
            {"Hyvel", "light", "Light", "dark", "Dark", "white", "White", "black", "Black", "navy", "Navy",
                    "forest", "Forest", "ember", "Ember", "burgundy", "Burgundy"},
            {"Catppuccin", "catppuccin", "Auto", "catppuccin-latte", "Latte", "catppuccin-frappe", "Frappé",
                    "catppuccin-macchiato", "Macchiato", "catppuccin-mocha", "Mocha"},
            {"Tokyo Night", "tokyonight", "Auto", "tokyonight-day", "Day", "tokyonight-storm", "Storm",
                    "tokyonight-moon", "Moon", "tokyonight-night", "Night"},
            {"Blood", "blood", "Blood", "blood-hemo", "Hemo"},
            {"Developer", "dracula", "Dracula", "nord", "Nord", "onedark", "One Dark", "kanagawa", "Kanagawa"},
            {"", "gruvbox", "Gruvbox", "gruvbox-light", "Light", "gruvbox-dark", "Dark"},
            {"", "solarized", "Solarized", "solarized-light", "Light", "solarized-dark", "Dark"},
            {"", "rosepine", "Rosé Pine", "rosepine-dawn", "Dawn", "rosepine-main", "Main", "rosepine-moon", "Moon"},
            {"", "everforest", "Everforest", "everforest-light", "Light", "everforest-dark", "Dark"},
    };
    /** Presets that follow the phone's night mode: the setting, its day preset, its night preset. */
    private static final String[] PAIRS = {"auto", "light", "dark", "catppuccin", "catppuccin-latte",
            "catppuccin-mocha", "tokyonight", "tokyonight-day", "tokyonight-night", "gruvbox", "gruvbox-light",
            "gruvbox-dark", "solarized", "solarized-light", "solarized-dark", "rosepine", "rosepine-dawn",
            "rosepine-main", "everforest", "everforest-light", "everforest-dark"};

    // Roles, in DATA's order. A preset gives the first ten; shift-on (a 30% accent
    // tint, as editors tint a selection), pop-ups (its keys), their rim (its
    // pressed colour) follow from them.
    private static final int BG = 0, KEY = 1, SPECIAL = 2, PRESSED = 3, TEXT = 4, HINT = 5, ACCENT = 6,
            ON_ACCENT = 7, ERROR = 8, COOL = 9, ACTIVE = 10, POPUP = 11, STROKE = 12, ROLES = 13;
    /**
     * id, roles as hex (alpha first when not opaque), then after "|" the rest
     * of its palette, offered when editing (Hyvel's presets offer hex's
     * action colours). Roles: window, key, special key, pressed key, label,
     * hint, accent (Enter, shift lock, the swipe trail), ink on the accent,
     * dictation failure, dictation working; Hyvel's add shift-on, pop-up,
     * and pop-up rim. A label colour other than the palette's text
     * is where its text fails WCAG 4.5:1 on the special keys (ThemeTest).
     */
    private static final String[] DATA = {
            "light e5e8ec ffffff ced3da b7bdc6 191c20 575e68 5b4dbf ffffff d1382e 667894 cfc8f2 f0f2f5 ced3da",
            "dark 191c20 32363d 434952 585f69 f5f6f7 aeb3bc c9b8f7 1e1633 ff614f b3c7e6 4b4466 202329 434952",
            // hex's White, and its Black lifted one step so black keys stay visible on a true-black window.
            "white e3e4e8 ffffff c5c5c9 d8dce4 000000 525763 007aff ffffff d1382e 667894 bfd7ff ffffff c5c5c9",
            "black 000000 1c1c1e 2c2c2e 48484a ffffff b3ffffff 007aff ffffff ff614f b3c7e6 3a3a3c 1c1c1e 48484a",
            // hex's tinted keys (OKLCH lightness 0.40, each state a step lighter at the hue) on the key colour at
            // half its lightness: special keys and pop-ups one step up, the held step as rim and shift-on.
            "navy 15243b 294875 345381 416190 ffffff b3ffffff 2563eb ffffff ff614f b3c7e6 4f70a0 345381 4f70a0",
            "forest 112a1d 215339 2d5e44 3b6d51 ffffff b3ffffff 1f7a4c ffffff ff614f b3c7e6 4a7b5f 2d5e44 4a7b5f",
            "ember 371b12 6e3524 7a402e 894e3c ffffff b3ffffff c2410c ffffff ff614f b3c7e6 995d4a 7a402e 995d4a",
            "burgundy 38181e 6f303c 7c3b47 8b4955 ffffff b3ffffff bc4059 ffffff ff614f b3c7e6 9b5763 7c3b47 9b5763",
            // Catppuccin (github.com/catppuccin/palette palette.json @07d02aa1, MIT): window mantle (Latte: crust),
            // keys surface0-2 (Latte: base, surface0, surface1), text, subtext0, mauve on crust (Latte: base), red, blue.
            "catppuccin-latte dce0e8 eff1f5 ccd0da bcc0cc 4c4f69 6c6f85 8839ef eff1f5 d20f39 1e66f5 | dc8a78 dd7878 ea76cb e64553 fe640b df8e1d 40a02b 179299 04a5e5 209fb5 7287fd",
            "catppuccin-frappe 292c3c 414559 51576d 626880 c6d0f5 a5adce ca9ee6 232634 e78284 8caaee | f2d5cf eebebe f4b8e4 ea999c ef9f76 e5c890 a6d189 81c8be 99d1db 85c1dc babbf1",
            "catppuccin-macchiato 1e2030 363a4f 494d64 5b6078 cad3f5 a5adcb c6a0f6 181926 ed8796 8aadf4 | f4dbd6 f0c6c6 f5bde6 ee99a0 f5a97f eed49f a6da95 8bd5ca 91d7e3 7dc4e4 b7bdf8",
            "catppuccin-mocha 181825 313244 45475a 585b70 cdd6f4 a6adc8 cba6f7 11111b f38ba8 89b4fa | f5e0dc f2cdcd f5c2e7 eba0ac fab387 f9e2af a6e3a1 94e2d5 89dceb 74c7ec b4befe",
            // Tokyo Night (github.com/folke/tokyonight.nvim extras/lua @d8e9ca64, Apache-2.0): window bg_dark, keys
            // bg_highlight, fg_gutter, dark3 (Day: bg, bg_highlight, blue7), fg, dark5 (Moon: fg_dark), blue on
            // bg_dark, red1, cyan. Day's labels are blue6: its fg is 3.5:1 on bg_highlight.
            "tokyonight-day d0d5e3 e1e2e7 c4c8da 92a6d5 2e5857 68709a 2e7de9 e1e2e7 c64343 007197 | 188092 9854f1 7847bd b15c00 8c6c3e 587539 118c74 f52a65",
            "tokyonight-storm 1f2335 292e42 3b4261 545c7e c0caf5 737aa2 7aa2f7 1f2335 db4b4b 7dcfff | 2ac3de bb9af7 9d7cd8 ff9e64 e0af68 9ece6a 1abc9c f7768e",
            "tokyonight-moon 1e2030 2f334d 3b4261 545c7e c8d3f5 828bb8 82aaff 1e2030 c53b53 86e1fc | 65bcff c099ff fca7ea ff966c ffc777 c3e88d 4fd6be ff757f",
            "tokyonight-night 16161e 292e42 3b4261 545c7e c0caf5 737aa2 7aa2f7 16161e db4b4b 7dcfff | 2ac3de bb9af7 9d7cd8 ff9e64 e0af68 9ece6a 1abc9c f7768e",
            // Dracula (github.com/dracula/dracula-theme README @f7dd2bb6; BGDarker from dracula/visual-studio-code
            // @b50e62e3; MIT): window BGDarker, keys background, current line, comment, foreground, comment, purple.
            "dracula 191a21 282a36 44475a 6272a4 f8f8f2 6272a4 bd93f9 282a36 ff5555 8be9fd | ff79c6 50fa7b ffb86c f1fa8c",
            // Nord (github.com/nordtheme/nord src/nord.css @1cef7160, MIT): Polar Night nord0-3, Snow Storm nord6 and
            // nord4, Frost nord8 on nord0, Aurora nord11, nord9.
            "nord 2e3440 3b4252 434c5e 4c566a eceff4 d8dee9 88c0d0 2e3440 bf616a 81a1c1 | 8fbcbb 5e81ac d08770 ebcb8b a3be8c b48ead",
            // One Dark (github.com/atom/atom packages/one-dark-ui, one-dark-syntax @1c3bd35c, MIT): app background,
            // buttons (level 1), base background, mono-3; labels the UI's highlighted text (mono-1 is 2.9:1 on
            // mono-3, the pressed keys); mono-2, blue, red, cyan.
            "onedark 21252b 353b45 282c34 5c6370 d7dae0 828997 61afef 282c34 e06c75 56b6c2 | c678dd 98c379 d19a66 e5c07b 528bff",
            // Gruvbox (github.com/morhetz/gruvbox colors/gruvbox.vim @ef8864bb, MIT/X11): bg1, bg0, bg2, bg3 (dark:
            // bg0, bg1, bg2, bg3), fg1, fg4; yellow on bg0, red, blue (light: the faded colours).
            "gruvbox-light ebdbb2 fbf1c7 d5c4a1 bdae93 3c3836 7c6f64 b57614 fbf1c7 9d0006 076678 | 79740e 8f3f71 427b58 af3a03",
            "gruvbox-dark 282828 3c3836 504945 665c54 ebdbb2 a89984 fabd2f 282828 fb4934 83a598 | b8bb26 d3869b 8ec07c fe8019",
            // Solarized (github.com/altercation/solarized README @62f656a0, MIT): its two background tones, then
            // base1/base0 (dark: base01/base00) for special and pressed keys; labels base02 (dark: base3, as base1
            // is 2:1 on base01), hints base01 (dark: base1); blue on base3, red, cyan.
            "solarized-light eee8d5 fdf6e3 93a1a1 839496 073642 586e75 268bd2 fdf6e3 dc322f 2aa198 | b58900 cb4b16 d33682 6c71c4 859900",
            "solarized-dark 002b36 073642 586e75 657b83 fdf6e3 93a1a1 268bd2 fdf6e3 dc322f 2aa198 | b58900 cb4b16 d33682 6c71c4 859900",
            // Rosé Pine (github.com/rose-pine/palette palette.json @92af52b4, MIT): window base (Dawn: overlay), keys
            // overlay (Dawn: surface), special surface (Dawn: base), muted, text, subtle; rose, love, foam.
            "rosepine-dawn f2e9e1 fffaf3 faf4ed 9893a5 464261 797593 d7827e 464261 b4637a 56949f | ea9d34 286983 907aa9",
            "rosepine-main 191724 26233a 1f1d2e 6e6a86 e0def4 908caa ebbcba 191724 eb6f92 9ccfd8 | f6c177 31748f c4a7e7",
            "rosepine-moon 232136 393552 2a273f 6e6a86 e0def4 908caa ea9a97 232136 eb6f92 9ccfd8 | f6c177 3e8fb0 c4a7e7",
            // Kanagawa wave (github.com/rebelot/kanagawa.nvim lua/kanagawa @bb85e4bf, MIT): sumiInk0, 4, 5, 6,
            // fujiWhite; hints springViolet1 (fujiGray is 2.8:1 on sumiInk4); crystalBlue, samuraiRed, springBlue.
            "kanagawa 16161d 2a2a37 363646 54546d dcd7ba 938aa9 7e9cd8 16161d e82424 7fb4ca | 957fb8 7aa89f 98bb6c e6c384 ffa066 d27e99 e46876",
            // Blood (github.com/anomalyco/blood site/ @aa70b39e, MIT), blood-lang.org's two looks. Blood (landing.css):
            // the sheet's ground, its greys, crimson for a pressed key; white, ink-2; its red with the ground's black
            // on it, as its stamps have. Hemo (Kawaii.css): the plum cards, their rims, cream, rose, pink on plum.
            "blood 0a0a0a 1c1c1c 262626 4b1a26 ffffff 8a8a8a dc1f3a 0a0a0a ff4258 8a8a8a 4c1f2e 141414 dc1f3a | f23652 c0182f f2f2f2 686868",
            "blood-hemo 161127 3d2240 544061 8a6f9e fff3ec c5b0ce ff93ae 2a1626 ff5e90 cdb8ff 8a6f9e 1d1730 ff93ae | ffe6a3 ffb8cc ff86a7 f1d5e3",
            // Everforest medium (github.com/sainnhe/everforest autoload/everforest.vim @85a86eb6, MIT): window bg2,
            // keys bg0, bg1, bg5 (dark: bg_dim; bg1, bg3, bg5), fg, grey2 (dark: grey1); green on bg0, red, blue
            // (light: blue, as bg0 is 2.8:1 on its green; aqua).
            "everforest-light efebd4 fdf6e3 f4f0d9 bdc3af 5c6a72 829181 3a94c5 fdf6e3 f85552 35a77c | f57d26 dfa000 8da101 df69ba",
            "everforest-dark 232a2e 343f44 475258 56635f d3c6aa 859289 a7c080 2d353b e67e80 7fbbb3 | e69875 dbbc7f 83c092 d699b6",
    };
    /** hex's action colours, offered with Hyvel's presets. */
    private static final String HYVEL_ACCENTS = "2563eb 1f7a4c c2410c bc4059 007aff 5b4dbf c9b8f7";

    /** What a person can change on top of a preset (`theme_custom`): colours, six hex digits. */
    static final String[] COLOURS = {"accent", "key", "special", "pressed", "text", "background"};
    private static final int[] COLOUR_ROLE = {ACCENT, KEY, SPECIAL, PRESSED, TEXT, BG};
    /** ...and numbers: corner radius (dp), key edges (none, border, shadow), hint and label size (%; hints 0: off). */
    static final String[] NUMBERS = {"radius", "edge", "hints", "size"};
    /** Per number: least, most, the presets' value. */
    static final int[][] RANGE = {{0, 24, 7}, {0, 2, 0}, {0, 150, 100}, {70, 130, 100}};
    static final int EDGE_BORDER = 1, EDGE_SHADOW = 2;
    /** A shared theme: this, the preset, then each change as ",key=value" (`share`, `paste`). */
    static final String SHARE = "hyvel-theme:";
    private static final int WHITE = 0xFFFFFFFF, BLACK = 0xFF000000;

    final String id;
    final boolean dark;
    /** Keyboard window. `keyFunction`: shift, delete, ?123 and the other special keys. */
    final int background, key, keyFunction, keyPressed, keyText, hint, accent, onAccent, keyActive, popup,
            popupStroke, focus;
    /** Key shape: corner radius (dp), edges (0, EDGE_BORDER, EDGE_SHADOW) in `edgeColor`, hint and label size (%). */
    final int radius, edge, edgeColor, hints, size;
    /** Strips (toolbar and suggestions). */
    final int stripText, stripSecondary, divider, chip;
    /** The dictation scope's dots: its ink, the lit core, while it works, and both while paused. */
    final int scope, scopeCore, scopeCool, scopePaused, scopePausedCore;
    /** Settings app. */
    final int page, card, cardStroke, text, textSecondary, danger, control;
    /** The preset's palette, opaque and distinct: the colours offered when editing. */
    final int[] palette;

    static final float KEY_GAP_X_DP = 5.33f;
    static final float KEY_GAP_Y_DP = 11.9f;
    static final int STRIP_DP = 48;
    /** The keys behind an open hold menu are covered by the keyboard's colour at this alpha (hex's scrim). */
    static final float SCRIM_ALPHA = 0.67f;

    private static final Map<String, int[]> ROLES_OF = new HashMap<>(), PALETTE_OF = new HashMap<>();
    private static final Map<String, Theme> SHARED = new HashMap<>();
    static {
        for (String line : DATA) {
            String[] parts = line.split(" \\| ");
            String[] r = parts[0].split(" ");
            int[] roles = new int[ROLES];
            for (int i = 0; i < ROLES; i++) roles[i] = i < r.length - 1 ? hex(r[i + 1]) : derived(roles, i);
            ROLES_OF.put(r[0], roles);
            PALETTE_OF.put(r[0], palette(roles, parts.length > 1 ? parts[1] : HYVEL_ACCENTS));
            SHARED.put(r[0], new Theme(r[0], roles, PALETTE_OF.get(r[0]), null));
        }
    }

    static int hex(String h) { return (int) Long.parseLong(h, 16) | (h.length() == 6 ? BLACK : 0); }

    private static int derived(int[] r, int role) {
        return switch (role) {
            case ACTIVE -> mix(r[KEY], r[ACCENT], .3f);
            case POPUP -> r[KEY];
            case STROKE -> r[PRESSED];
            default -> r[TEXT];
        };
    }

    /** The roles' opaque colours, then `more`, each once. */
    private static int[] palette(int[] roles, String more) {
        java.util.LinkedHashSet<Integer> out = new java.util.LinkedHashSet<>();
        for (int c : roles) if (c >>> 24 == 0xFF) out.add(c);
        for (String h : more.split(" ")) out.add(hex(h));
        return out.stream().mapToInt(Integer::intValue).toArray();
    }

    private Theme(String id, int[] preset, int[] palette, JSONObject custom) {
        int[] r = preset.clone();
        for (int i = 0; custom != null && i < COLOURS.length; i++) {
            String v = valid(COLOURS[i], custom.optString(COLOURS[i], null));
            if (v == null) continue;
            r[COLOUR_ROLE[i]] = hex(v);
            if (i < 2) r[ACTIVE] = derived(r, ACTIVE); // shift-on follows the accent and the keys
            if (i == 1) r[POPUP] = r[KEY];
        }
        this.id = id;
        this.palette = palette;
        background = r[BG];
        key = r[KEY];
        keyPressed = r[PRESSED];
        // A chosen colour never makes a label unreadable: under 3:1 it falls
        // back to the preset's, then to black or white, and special keys too
        // far from the keys for one label colour move toward them (the editor warns).
        int label = ink(r[TEXT], preset[TEXT], key, r[SPECIAL]), special = r[SPECIAL];
        if (worst(label, key) < 3) label = ink(r[TEXT], preset[TEXT], key);
        for (float t = .25f; worst(label, special) < 3; t += .25f) special = mix(r[SPECIAL], key, t);
        keyText = label;
        keyFunction = special;
        hint = ink(r[HINT], keyText, key);
        accent = r[ACCENT];
        onAccent = ink(r[ON_ACCENT], preset[ON_ACCENT], accent);
        keyActive = r[ACTIVE];
        popup = r[POPUP];
        popupStroke = r[STROKE];
        dark = contrast(WHITE, background) > contrast(BLACK, background);
        focus = dark ? 0xFFFFB300 : 0xFFE65100;
        stripText = ink(keyText, keyText, background);
        stripSecondary = ink(hint, stripText, background);
        divider = mix(background, stripText, .12f);
        chip = key;
        scope = ink(accent, mix(accent, stripText, .5f), background);
        scopeCore = ink(mix(scope, stripText, .38f), scope, background);
        scopeCool = ink(mix(scope, r[COOL], .45f), scope, background);
        // Amber, unless the theme's own dots already are.
        int amber = toward(stripText, focus, background);
        scopePaused = apart(amber, scope) ? amber : toward(stripText, r[COOL], background);
        scopePausedCore = ink(mix(scopePaused, stripText, .38f), scopePaused, background);
        radius = number(custom, 0);
        edge = number(custom, 1);
        hints = number(custom, 2);
        size = number(custom, 3);
        edgeColor = edge == EDGE_SHADOW ? (dark ? 0x80000000 : 0x40000000) : mix(key, keyText, .3f);
        page = dark ? 0xFF111316 : 0xFFF5F4F9;
        card = dark ? 0xFF1D1E24 : 0xFFFFFFFF;
        cardStroke = dark ? 0xFF2E2F37 : 0xFFE3E2EB;
        text = dark ? 0xFFEDEDF2 : 0xFF1D1B25;
        textSecondary = dark ? 0xFFA3A1B3 : 0xFF6B6878;
        danger = dark ? 0xFFFF8A80 : 0xFFB3261E;
        // A custom Enter colour may be indistinguishable from the settings surface.
        control = worst(accent, page, card) >= 4.5 ? accent : text;
    }

    private static int number(JSONObject custom, int i) {
        String v = custom == null ? null : valid(NUMBERS[i], custom.optString(NUMBERS[i], null));
        return v == null ? RANGE[i][2] : Integer.parseInt(v);
    }

    /** `c` if it reads at 3:1 on every one of `bgs`, else `fallback`, else black or white. */
    private static int ink(int c, int fallback, int... bgs) {
        if (worst(c, bgs) >= 3) return c;
        if (worst(fallback, bgs) >= 3) return fallback;
        return worst(WHITE, bgs) >= worst(BLACK, bgs) ? WHITE : BLACK;
    }

    /** `c`, moved toward `text` only as far as it takes to read at 3:1 on `bg`. */
    private static int toward(int text, int c, int bg) {
        float t = 0;
        while (t < 1 && contrast(mix(c, text, t), bg) < 3) t += .125f;
        return mix(c, text, t);
    }

    /** Two colours nobody would call the same. */
    static boolean apart(int a, int b) {
        int d = 0;
        for (int s = 0; s < 24; s += 8) d += Math.abs((a >> s & 0xFF) - (b >> s & 0xFF));
        return d > 110;
    }

    private static double worst(int c, int... bgs) {
        double w = Double.MAX_VALUE;
        for (int bg : bgs) w = Math.min(w, contrast(c, bg));
        return w;
    }

    /** `pref` (theme) with `custom` (theme_custom); auto, dynamic and the pairs follow the phone's night mode. */
    static Theme of(Context c, String pref, JSONObject custom) {
        boolean night = (c.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        return "dynamic".equals(pref) ? dynamic(c::getColor, night, custom) : resolve(pref, night, custom);
    }

    /** Every preset but the wallpaper's, unchanged (shared); an unknown one is System. */
    static Theme preset(String pref, boolean night) { return resolve(pref, night, null); }

    static Theme resolve(String pref, boolean night, JSONObject custom) {
        String id = pref == null || !ROLES_OF.containsKey(pref) ? "auto" : pref;
        for (int i = 0; i < PAIRS.length; i += 3) if (PAIRS[i].equals(pref)) id = PAIRS[i + (night ? 2 : 1)];
        if (id.equals("auto")) id = night ? "dark" : "light";
        return custom == null || custom.length() == 0 ? SHARED.get(id)
                : new Theme(id, ROLES_OF.get(id), PALETTE_OF.get(id), custom);
    }

    /** The settings values Settings offers. */
    static boolean known(String pref) {
        for (String[] g : GROUPS) for (int i = 1; i < g.length; i += 2) if (g[i].equals(pref)) return true;
        return false;
    }

    /**
     * Material You: the phone's wallpaper tones (`color` reads an
     * android.R.color system tone), keys on neutral surfaces with the
     * accent's family on the special keys, light or dark with the phone.
     */
    static Theme dynamic(IntUnaryOperator color, boolean night, JSONObject custom) {
        int[] t = night
                ? new int[] {android.R.color.system_neutral1_900, android.R.color.system_neutral1_800,
                        android.R.color.system_neutral2_700, android.R.color.system_neutral2_600,
                        android.R.color.system_neutral1_50, android.R.color.system_neutral2_200,
                        android.R.color.system_accent1_200, android.R.color.system_accent1_800,
                        android.R.color.system_accent1_700, android.R.color.system_neutral1_800,
                        android.R.color.system_neutral2_600}
                : new int[] {android.R.color.system_neutral2_100, android.R.color.system_neutral1_10,
                        android.R.color.system_accent2_100, android.R.color.system_accent2_200,
                        android.R.color.system_neutral1_900, android.R.color.system_neutral2_700,
                        android.R.color.system_accent1_600, android.R.color.system_accent1_0,
                        android.R.color.system_accent1_100, android.R.color.system_neutral1_50,
                        android.R.color.system_accent2_100};
        int[] hyvel = ROLES_OF.get(night ? "dark" : "light"), r = new int[ROLES];
        for (int i = 0; i < t.length; i++) r[i < ERROR ? i : i + 2] = color.applyAsInt(t[i]) | BLACK;
        r[ERROR] = hyvel[ERROR];
        r[COOL] = hyvel[COOL];
        return new Theme("dynamic", r, palette(r, HYVEL_ACCENTS), custom);
    }

    /** `value` for change `key` in its stored form (lowercase hex, a number in range), or null when it is not one. */
    static String valid(String key, String value) {
        if (value == null) return null;
        for (String c : COLOURS) if (c.equals(key)) return value.matches("[0-9a-fA-F]{6}") ? value.toLowerCase() : null;
        for (int i = 0; i < NUMBERS.length; i++) {
            if (!NUMBERS[i].equals(key) || !value.matches("\\d{1,3}")) continue;
            int n = Integer.parseInt(value);
            return n >= RANGE[i][0] && n <= RANGE[i][1] ? Integer.toString(n) : null;
        }
        return null;
    }

    /** The text to share: `SHARE`, the preset, then each change as key=value. */
    static String share(String pref, JSONObject custom) {
        StringBuilder s = new StringBuilder(SHARE).append(pref);
        for (String k : COLOURS) append(s, k, custom);
        for (String k : NUMBERS) append(s, k, custom);
        return s.toString();
    }

    private static void append(StringBuilder s, String k, JSONObject custom) {
        String v = valid(k, custom.optString(k, null));
        if (v != null) s.append(',').append(k).append('=').append(v);
    }

    /**
     * A shared theme as settings ({"theme", "theme_custom"}). Keys this
     * version does not know are skipped (a newer Hyvel's); anything else
     * that is not a valid value says why.
     */
    static JSONObject paste(String text) {
        String s = text == null ? "" : text.trim();
        if (!s.startsWith(SHARE) || s.length() > 400) throw new IllegalArgumentException("that is not a Hyvel theme");
        String[] parts = s.substring(SHARE.length()).split(",");
        if (!known(parts[0].trim())) throw new IllegalArgumentException("no theme called " + parts[0].trim());
        try {
            JSONObject custom = new JSONObject();
            for (int i = 1; i < parts.length; i++) {
                String[] kv = parts[i].split("=", 2);
                String k = kv[0].trim(), v = valid(k, kv.length < 2 ? "" : kv[1].trim());
                boolean ours = java.util.Arrays.asList(COLOURS).contains(k) || java.util.Arrays.asList(NUMBERS).contains(k);
                if (ours && v == null) throw new IllegalArgumentException(parts[i].trim() + " is not a valid value");
                if (ours) custom.put(k, v);
            }
            return new JSONObject().put("theme", parts[0].trim()).put("theme_custom", custom);
        } catch (JSONException e) {
            throw new IllegalArgumentException(e.getMessage());
        }
    }

    /** This theme's value for change `key`, in its stored form. */
    String value(String k) {
        int[] v = {accent, key, keyFunction, keyPressed, keyText, background, radius, edge, hints, size};
        int i = java.util.Arrays.asList(COLOURS).indexOf(k);
        if (i >= 0) return String.format(java.util.Locale.ROOT, "%06x", v[i] & 0xFFFFFF);
        return Integer.toString(v[COLOURS.length + java.util.Arrays.asList(NUMBERS).indexOf(k)]);
    }

    /** Key fill for a snapshot style (0 text, 1 function, 2 active, 3 locked, 4 primary). */
    int keyFill(int style) {
        return switch (style) {
            case 1 -> keyFunction;
            case 2 -> keyActive;
            case 3, 4 -> accent;
            default -> key;
        };
    }

    int keyInk(int style) { return style == 3 || style == 4 ? onAccent : keyText; }

    /** `a` toward `b` by `t`, per channel (alpha included). */
    static int mix(int a, int b, float t) {
        if (t <= 0) return a;
        if (t >= 1) return b;
        int out = 0;
        for (int shift = 0; shift < 32; shift += 8) {
            int x = a >>> shift & 0xFF, y = b >>> shift & 0xFF;
            out |= Math.round(x + (y - x) * t) << shift;
        }
        return out;
    }

    /** WCAG contrast of `fg` (alpha composited) over opaque `bg`. */
    static double contrast(int fg, int bg) {
        double a = (fg >>> 24) / 255.0, hi = luminance(fg, bg, a), lo = luminance(bg, bg, 1);
        return (Math.max(hi, lo) + .05) / (Math.min(hi, lo) + .05);
    }

    private static double luminance(int c, int bg, double alpha) {
        double sum = 0, w[] = {.0722, .7152, .2126};
        for (int i = 0; i < 3; i++) {
            double v = ((c >> 8 * i & 0xFF) * alpha + (bg >> 8 * i & 0xFF) * (1 - alpha)) / 255;
            sum += w[i] * (v <= .03928 ? v / 12.92 : Math.pow((v + .055) / 1.055, 2.4));
        }
        return sum;
    }

    private static final SparseArray<Typeface> INTER = new SparseArray<>();

    /**
     * Inter (bundled, OFL) at `weight`, with the system's fonts for scripts
     * and emoji it lacks. One typeface per weight: per-draw variation
     * settings would make a new native typeface each time (hex's note).
     */
    static Typeface inter(Context c, int weight) {
        Typeface t = INTER.get(weight);
        if (t != null) return t;
        try {
            Font font = new Font.Builder(c.getResources(), R.font.inter).setWeight(weight)
                    .setFontVariationSettings("'wght' " + weight + ", 'opsz' 14").build();
            t = new Typeface.CustomFallbackBuilder(new FontFamily.Builder(font).build())
                    .setSystemFallback("sans-serif").build();
        } catch (java.io.IOException | RuntimeException e) {
            t = Typeface.create(Typeface.SANS_SERIF, weight, false);
        }
        INTER.put(weight, t);
        return t;
    }
}
