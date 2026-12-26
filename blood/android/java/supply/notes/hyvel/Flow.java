package supply.notes.hyvel;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

/** Children of one width, as many to a line as fit: at least two and at most `most`. With `fill` they share the line. */
final class Flow extends ViewGroup {
    private final int cell, most;
    private final boolean fill;
    private int across, each;

    Flow(Context c, int cell, int most, boolean fill) {
        super(c);
        this.cell = cell;
        this.most = most;
        this.fill = fill;
    }

    @Override protected void onMeasure(int width, int height) {
        int w = MeasureSpec.getSize(width), all = 0, line = 0;
        across = Math.max(2, Math.min(most, w / cell));
        each = fill ? w / across : cell;
        for (int i = 0; i < getChildCount(); i++) {
            View v = getChildAt(i);
            v.measure(MeasureSpec.makeMeasureSpec(each, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED));
            line = i % across == 0 ? v.getMeasuredHeight() : Math.max(line, v.getMeasuredHeight());
            if (i % across == across - 1 || i == getChildCount() - 1) all += line;
        }
        setMeasuredDimension(w, all);
    }

    @Override protected void onLayout(boolean changed, int l, int t, int r, int b) {
        int top = 0, line = 0;
        for (int i = 0; i < getChildCount(); i++) {
            View v = getChildAt(i);
            if (i % across == 0) { top += line; line = 0; }
            line = Math.max(line, v.getMeasuredHeight());
            int x = i % across * each, left = getLayoutDirection() == LAYOUT_DIRECTION_RTL ? r - l - x - each : x;
            v.layout(left, top, left + each, top + v.getMeasuredHeight());
        }
    }
}
