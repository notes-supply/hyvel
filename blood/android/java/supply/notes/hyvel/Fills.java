package supply.notes.hyvel;

import android.content.Context;
import android.graphics.drawable.Icon;
import android.os.Bundle;
import android.util.Size;
import android.util.TypedValue;
import android.view.View;
import android.view.inputmethod.InlineSuggestion;
import android.view.inputmethod.InlineSuggestionsRequest;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.inline.InlineContentView;
import android.widget.inline.InlinePresentationSpec;

import java.util.ArrayList;
import java.util.List;

/** Autofill's logins as buttons in the strip. The password manager draws and fills them; Hyvel only gives them room. */
final class Fills {
    private static final String VERSION = "androidx.autofill.inline.ui.version:v1", VERSIONS = "androidx.autofill.inline.ui.version:key";
    private static final int MOST = 6;

    private final Context c;
    private final Keys keys;
    private final LinearLayout row;
    private final LinearLayout scrolls;
    /** Counts the answers, so that a button of an older one never shows. */
    private int answers;

    Fills(Context c, Keys keys, FrameLayout frame) {
        this.c = c;
        this.keys = keys;
        row = new LinearLayout(c);
        scrolls = new LinearLayout(c);
        HorizontalScrollView all = new HorizontalScrollView(c);
        all.setHorizontalScrollBarEnabled(false);
        all.addView(scrolls);
        row.addView(all, new LinearLayout.LayoutParams(0, -1, 1));
        row.setVisibility(View.GONE);
        frame.addView(row, new FrameLayout.LayoutParams(0, 0));
    }

    private int dp(int v) { return Math.round(v * c.getResources().getDisplayMetrics().density); }

    /** The style is what `androidx.autofill`'s builders make: a chip like Hyvel's keys, for a library Hyvel does without. */
    static InlineSuggestionsRequest request(Context c, Bundle extras, int chip, int words, int quiet) {
        List<String> speaks = extras.getStringArrayList(VERSIONS);
        if (speaks == null || !speaks.contains(VERSION)) return null;
        float density = c.getResources().getDisplayMetrics().density;
        Bundle pill = style("view_style"), title = text(words, 14), subtitle = text(quiet, 12), all = style("style_v1"), styles = new Bundle();
        // The keys' colour behind the strip's text: the usual white would hide light words.
        pill.putParcelable("background", Icon.createWithResource(c, R.drawable.chip).setTint(chip));
        pill.putIntArray("padding", new int[] {Math.round(12 * density), 0, Math.round(12 * density), 0});
        all.putBundle("chip_style", pill);
        all.putBundle("single_icon_chip_style", pill);
        all.putBundle("title_style", title);
        all.putBundle("subtitle_style", subtitle);
        styles.putBundle(VERSION, all);
        styles.putStringArrayList(VERSIONS, new ArrayList<>(List.of(VERSION)));
        int high = Math.round(30 * density);
        return new InlineSuggestionsRequest.Builder(List.of(new InlinePresentationSpec.Builder(new Size(Math.round(56 * density), high), new Size(Math.round(240 * density), high)).setStyle(styles).build()))
                .setMaxSuggestionCount(MOST).build();
    }

    private static Bundle style(String kind) {
        Bundle b = new Bundle();
        b.putBoolean(kind, true);
        return b;
    }

    private static Bundle text(int colour, float size) {
        Bundle b = style("text_view_style");
        b.putInt("text_color", colour);
        b.putInt("text_size_unit", TypedValue.COMPLEX_UNIT_DIP);
        b.putFloat("text_size", size);
        return b;
    }

    /** The password manager's answer. Each button shows once it is made; those that are pinned stay at the end. */
    boolean show(List<InlineSuggestion> all) {
        clear();
        int mine = answers;
        List<InlineSuggestion> some = all.subList(0, Math.min(MOST, all.size()));
        for (InlineSuggestion one : some) {
            try {
                one.inflate(c, new Size(-2, -2), c.getMainExecutor(), view -> {
                    if (view == null || mine != answers) return;
                    LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(-2, dp(30));
                    place.gravity = android.view.Gravity.CENTER_VERTICAL;
                    place.setMargins(dp(3), dp(9), dp(3), dp(9));
                    if (one.getInfo().isPinned()) row.addView(view, place); else scrolls.addView(view, place);
                });
            } catch (IllegalArgumentException | IllegalStateException e) { /* The others may still do. */ }
        }
        keys.tell(Core.FILLS, some.isEmpty() ? 0 : 1, 0, "");
        return !some.isEmpty();
    }

    void clear() {
        answers++;
        scrolls.removeAllViews();
        while (row.getChildCount() > 1) row.removeViewAt(1);
        keys.tell(Core.FILLS, 0, 0, "");
    }

    /** Where Blood has room for them, in dp; nowhere when something else has the strip. */
    void place(String[] at) {
        FrameLayout.LayoutParams p = (FrameLayout.LayoutParams) row.getLayoutParams();
        var place = keys.surface.pixels(Integer.parseInt(at[0]), Integer.parseInt(at[1]), Integer.parseInt(at[2]), Integer.parseInt(at[3]));
        p.width = place.width();
        p.height = place.height();
        p.leftMargin = place.left;
        p.topMargin = place.top;
        row.setLayoutParams(p);
        row.setVisibility(place.isEmpty() ? View.GONE : View.VISIBLE);
    }
}
