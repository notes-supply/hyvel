package supply.notes.devkeyboard;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.animation.PathInterpolator;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;

/** Reveal the tools at their real positions without resizing the IME. */
final class ToolPill extends FrameLayout {
    private final View suggestions;
    private final HorizontalScrollView scroll;
    private final Strips.IconButton arrow;
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path mask = new Path();
    private final int inset, button;
    private final ValueAnimator motion = new ValueAnimator();
    private boolean open;
    private float progress;

    ToolPill(Context c, View suggestions, LinearLayout tools) {
        super(c);
        this.suggestions = suggestions;
        inset = Ui.dp(c, 5);
        button = Ui.dp(c, Theme.STRIP_DP);
        LayoutParams area = new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT);
        area.setMarginStart(button);
        addView(suggestions, area);
        scroll = new HorizontalScrollView(c);
        scroll.setFillViewport(true);
        scroll.setHorizontalScrollBarEnabled(false);
        scroll.setHorizontalFadingEdgeEnabled(true);
        scroll.setFadingEdgeLength(Ui.dp(c, 20));
        scroll.setPaddingRelative(0, 0, inset * 2, 0);
        scroll.addView(tools);
        addView(scroll, new LayoutParams(area));
        arrow = new Strips.IconButton(c, "chevron_right", "Show tools", v -> show(!open, true));
        addView(arrow, new LayoutParams(button, button, Gravity.START | Gravity.CENTER_VERTICAL));
        motion.setInterpolator(new PathInterpolator(.18f, .72f, .26f, 1));
        motion.addUpdateListener(a -> reveal((float) a.getAnimatedValue()));
        reveal(0);
    }

    void theme(Theme theme) {
        fill.setColor(theme.chip);
        arrow.setTint(theme.stripText);
        invalidate();
    }

    void close(boolean animate) {
        if (open || !animate && progress > 0) show(false, animate);
    }

    private void show(boolean expand, boolean animate) {
        motion.cancel();
        open = expand;
        arrow.setContentDescription(open ? "Hide tools" : "Show tools");
        if (open && progress == 0) scroll.scrollTo(rtl() ? scroll.getChildAt(0).getWidth() : 0, 0);
        float end = open ? 1 : 0;
        if (!animate || !ValueAnimator.areAnimatorsEnabled() || progress == end) {
            reveal(end);
            return;
        }
        motion.setFloatValues(progress, end);
        motion.setDuration(Math.round(Math.abs(end - progress) * (open ? 270 : 210)));
        motion.start();
    }

    private boolean rtl() { return getLayoutDirection() == LAYOUT_DIRECTION_RTL; }

    private void reveal(float amount) {
        progress = amount;
        arrow.setRotation((rtl() ? 180 : 0) + 180 * amount);
        suggestions.setVisibility(amount == 1 ? INVISIBLE : VISIBLE);
        suggestions.setAlpha(1 - amount);
        scroll.setVisibility(amount == 0 ? INVISIBLE : VISIBLE);
        suggestions.setImportantForAccessibility(amount == 0 ? IMPORTANT_FOR_ACCESSIBILITY_AUTO
                : IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        scroll.setImportantForAccessibility(amount == 1 ? IMPORTANT_FOR_ACCESSIBILITY_AUTO
                : IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        invalidate();
    }

    @Override public boolean onInterceptTouchEvent(MotionEvent event) {
        // Only the arrow can take a tap while the mask moves, to reverse it.
        float x = rtl() ? getWidth() - event.getX() : event.getX();
        return progress > 0 && progress < 1 && x >= button;
    }

    @Override protected boolean drawChild(Canvas canvas, View child, long time) {
        if (child == suggestions || child == arrow && progress != 0) return super.drawChild(canvas, child, time);
        float edge = button - inset + (getWidth() - button) * progress;
        float radius = getHeight() / 2f - inset;
        mask.rewind();
        mask.addRoundRect(rtl() ? getWidth() - edge : inset, inset,
                rtl() ? getWidth() - inset : edge, getHeight() - inset,
                radius, radius, Path.Direction.CW);
        canvas.drawPath(mask, fill);
        int saved = canvas.save();
        canvas.clipPath(mask);
        boolean more = super.drawChild(canvas, child, time);
        canvas.restoreToCount(saved);
        return more;
    }

    @Override protected void onDetachedFromWindow() {
        close(false);
        super.onDetachedFromWindow();
    }
}
