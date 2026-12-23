package supply.notes.devkeyboard;

import android.content.Context;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

/** Expanded kana and Pinyin choices. Their order and strip identity belong to the core. */
final class ConversionPanel extends LinearLayout {
    static String label(String word, String kind) {
        return switch (kind) {
            case "typed" -> "“" + word + "”";
            case "segment" -> word + "…";
            default -> word;
        };
    }

    static boolean hasChoices(JSONArray items) {
        for (int i = 0; i < items.length(); i++) {
            JSONObject item = items.optJSONObject(i);
            String kind = item == null ? "" : item.optString("kind");
            if (kind.equals("conversion") || kind.equals("segment") || kind.equals("script")) return true;
        }
        return false;
    }

    ConversionPanel(KeyboardService host, Theme theme, JSONArray items, long strip) {
        super(host);
        setOrientation(VERTICAL);
        int target = Ui.dp(host, 48);
        LinearLayout bar = Ui.row(host);
        addView(bar, LayoutParams.MATCH_PARENT, target);
        Strips.IconButton back = new Strips.IconButton(host, "back", "Back to keyboard",
                v -> host.toolbar("close-panel"));
        back.setTint(theme.stripText);
        bar.addView(back, target, target);
        TextView reading = Ui.text(host, theme, "", 17, false);
        reading.setSingleLine(true);
        reading.setEllipsize(TextUtils.TruncateAt.START);
        reading.setTextColor(theme.stripText);
        reading.setGravity(Gravity.CENTER);
        reading.setAccessibilityHeading(true);
        bar.addView(reading, new LayoutParams(0, target, 1));
        Strips.IconButton delete = new Strips.IconButton(host, "backspace", "Delete last input", v -> {
            if (isAttachedToWindow()) host.toolbar("backspace");
        });
        delete.setTint(theme.stripText);
        bar.addView(delete, target, target);
        ScrollView scroll = Strips.fullRate(new ScrollView(host));
        addView(scroll, new LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
        Choices flow = new Choices(host);
        scroll.addView(flow, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT);
        int pad = Ui.dp(host, 12);
        for (int i = 0; i < items.length(); i++) {
            JSONObject item = items.optJSONObject(i);
            if (item == null) continue;
            final int index = i;
            String value = item.optString("text");
            String kind = item.optString("kind");
            boolean literal = kind.equals("typed");
            if (literal) reading.setText(value);
            TextView word = Ui.text(host, theme, label(value, kind), 19, false);
            word.setTextColor(theme.stripText);
            word.setGravity(Gravity.CENTER);
            word.setMinWidth(target);
            word.setMinHeight(target);
            word.setPadding(pad, pad / 2, pad, pad / 2);
            if (i == 0) word.setBackground(Ui.rounded(theme.chip, 0, target / 3f, 0));
            word.setContentDescription((literal ? "Keep as typed " : kind.equals("segment")
                    ? "Convert first part to " : "Convert to ") + value);
            Ui.ripple(host, word);
            word.setOnClickListener(v -> {
                if (isAttachedToWindow()) host.session("pick_candidate", "index", index, "strip", strip);
            });
            flow.addView(word);
        }
    }

    /** Wrap at word boundaries, giving whole phrases the width they need. */
    private static final class Choices extends ViewGroup {
        private final int gap;

        Choices(Context ctx) {
            super(ctx);
            gap = Ui.dp(ctx, 4);
        }

        @Override protected void onMeasure(int widthSpec, int heightSpec) {
            int width = MeasureSpec.getSize(widthSpec);
            for (int i = 0; i < getChildCount(); i++) {
                getChildAt(i).measure(MeasureSpec.makeMeasureSpec(Math.max(0, width - gap * 2), MeasureSpec.AT_MOST),
                        MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED));
            }
            setMeasuredDimension(width, arrange(width, false));
        }

        @Override protected void onLayout(boolean changed, int left, int top, int right, int bottom) {
            arrange(right - left, true);
        }

        private int arrange(int width, boolean place) {
            int x = gap, y = gap, row = 0;
            for (int i = 0; i < getChildCount(); i++) {
                View child = getChildAt(i);
                int w = child.getMeasuredWidth(), h = child.getMeasuredHeight();
                if (x != gap && x + w + gap > width) {
                    x = gap;
                    y += row + gap;
                    row = 0;
                }
                if (place) child.layout(x, y, x + w, y + h);
                x += w + gap;
                row = Math.max(row, h);
            }
            return y + row + gap;
        }
    }
}
