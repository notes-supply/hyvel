package supply.notes.devkeyboard;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;

import org.json.JSONObject;

/**
 * Panels that temporarily replace the key surface (emoji, GIFs, the
 * clipboard, conversions), built from standard widgets
 * styled with the shared {@link Theme}. Every action goes back through the
 * Rust session via the service. The strips above the keys are {@link Strips}.
 */
final class Panels {
    private final Context ctx;
    private final KeyboardService host;
    private Theme theme;
    final FrameLayout panelArea;
    private String panel = "none";
    private final View keyboard;
    private EmojiPicker emoji;
    private GifPanel gifs;
    private ClipboardPanel clipboard;
    private ConversionPanel conversions;
    private int emojiBoundsGen = -1, emojiWidth = -1, emojiGap = -1;
    private String emojiLayer;

    Panels(Context ctx, KeyboardService host, Theme theme, View keyboard) {
        this.ctx = ctx;
        this.host = host;
        this.theme = theme;
        this.keyboard = keyboard;
        panelArea = new FrameLayout(ctx);
        panelArea.setVisibility(View.GONE);
        panelArea.setBackgroundColor(theme.background);
    }

    void applyTheme(Theme t) {
        theme = t;
        panelArea.setBackgroundColor(t.background);
        if (emoji != null) show("emoji", null);
    }

    String panel() { return panel; }

    boolean open() { return !panel.equals("none"); }

    /**
     * The open panel's height: the keys' and the strip rows' it reclaimed.
     * The emoji grid also follows the keyboard's geometry (`snapshot`, the
     * split's middle gap).
     */
    void size(int height, JSONObject snapshot, int splitGap) {
        View sized = gifs != null ? gifs : conversions != null ? conversions : clipboard != null ? clipboard : emoji;
        ViewGroup.LayoutParams lp = sized == null ? null : sized.getLayoutParams();
        if (lp != null && height > 0 && lp.height != height) {
            lp.height = height;
            sized.setLayoutParams(lp);
        }
        if (emoji == null || snapshot == null) return;
        int width = keyboard.getWidth(), generation = snapshot.optInt("bounds_gen", -1);
        String layer = snapshot.optString("layer");
        // Label/shift redraws after insertion do not change the grid geometry.
        if (generation == emojiBoundsGen && width == emojiWidth && splitGap == emojiGap
                && layer.equals(emojiLayer)) return;
        emojiBoundsGen = generation;
        emojiWidth = width;
        emojiGap = splitGap;
        emojiLayer = layer;
        emoji.setKeyboardGeometry(snapshot, width, splitGap);
    }

    // ---- panels ----------------------------------------------------------------

    /** emoji | gif | clipboard | conversions | none */
    void show(String name, JSONObject effect) {
        if (name.equals("clipboard") && clipboard != null && panel.equals("clipboard")) {
            // The same visit: keep the list and its scroll position.
            clipboard.render(effect == null ? null : effect.optJSONObject("clipboard"));
            return;
        }
        dispose();
        panel = name;
        panelArea.removeAllViews();
        if (name.equals("none")) {
            panelArea.setVisibility(View.GONE);
            keyboard.setVisibility(View.VISIBLE);
            host.panelChanged();
            return;
        }
        View content = switch (name) {
            case "conversions" -> conversions = host.conversionPanel(theme);
            case "gif" -> gifs = new GifPanel(host, theme);
            case "emoji" -> emoji = new EmojiPicker(ctx, host, theme);
            case "clipboard" -> {
                clipboard = new ClipboardPanel(ctx, host, theme);
                clipboard.render(effect == null ? null : effect.optJSONObject("clipboard"));
                yield clipboard;
            }
            default -> null;
        };
        if (content == null) {
            show("none", null);
            return;
        }
        // Same height as the keys so the window does not jump.
        int h = keyboard.getHeight() > 0 ? keyboard.getHeight() : ViewGroup.LayoutParams.WRAP_CONTENT;
        panelArea.addView(content, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, h));
        panelArea.setVisibility(View.VISIBLE);
        keyboard.setVisibility(View.GONE);
        host.panelChanged();
    }

    /** Back inside the current panel; false when the panel itself should close. */
    boolean back() {
        if (gifs != null) return gifs.back();
        return emoji != null && emoji.back();
    }

    /** A physical key while a panel's search owns typing. */
    boolean key(android.view.KeyEvent event) {
        if (gifs != null) return gifs.key(event);
        return emoji != null && emoji.hardwareKey(event);
    }

    /** Search/query callbacks and private native sessions never survive the input view. */
    void dispose() {
        if (clipboard != null) clipboard.dispose();
        clipboard = null;
        conversions = null;
        if (gifs != null) gifs.dispose();
        gifs = null;
        if (emoji != null) emoji.dispose();
        emoji = null;
        emojiBoundsGen = emojiWidth = emojiGap = -1;
        emojiLayer = null;
    }

    void clipboardOpened(long start, boolean dictations) {
        if (clipboard != null) clipboard.opened(start, dictations);
    }

    boolean owns(GifPanel owner) { return gifs == owner; }

    /** A panel belongs to the field it was opened in. */
    void fieldChanged() { if (open()) show("none", null); }
}
