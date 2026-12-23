package supply.notes.devkeyboard;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Outline;
import android.graphics.drawable.InsetDrawable;
import android.graphics.drawable.StateListDrawable;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewOutlineProvider;
import android.view.animation.PathInterpolator;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;

/** Reveal the tools at their real positions without resizing the IME. */
final class ToolPill extends FrameLayout {
    private final View suggestions;
    private final HorizontalScrollView scroll;
    private final Strips.IconButton arrow;
    private final FrameLayout tray;
    private final int inset, button;
    private final ValueAnimator motion = new ValueAnimator();
    private boolean open;
    private float progress;

    static HorizontalScrollView toolScroll(Context c) {
        HorizontalScrollView scroll = new HorizontalScrollView(c);
        scroll.setFillViewport(true);
        scroll.setHorizontalScrollBarEnabled(false);
        scroll.setHorizontalFadingEdgeEnabled(true);
        scroll.setFadingEdgeLength(Ui.dp(c, 20));
        return scroll;
    }

    ToolPill(Context c, View suggestions, LinearLayout tools) {
        super(c);
        this.suggestions = suggestions;
        inset = Ui.dp(c, 5);
        button = Ui.dp(c, Theme.STRIP_DP);
        LayoutParams area = new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT);
        area.setMarginStart(button);
        addView(suggestions, area);
        scroll = toolScroll(c);
        scroll.setPaddingRelative(0, 0, inset * 2, 0);
        scroll.addView(tools);
        // The outline clips both the background and the stationary tools.
        // Moving its edge leaves their display lists intact.
        tray = new FrameLayout(c);
        tray.setOutlineProvider(new ViewOutlineProvider() {
            @Override public void getOutline(View view, Outline outline) {
                int width = view.getWidth(), height = view.getHeight();
                int edge = button - inset + Math.round((width - button) * progress);
                outline.setRoundRect(rtl() ? width - edge : inset, inset,
                        rtl() ? width - inset : edge, height - inset, height / 2f - inset);
            }
        });
        tray.setClipToOutline(true);
        tray.addView(scroll, new LayoutParams(area));
        addView(tray, LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT);
        arrow = new Strips.IconButton(c, "chevron_right", "Show tools", v -> show(!open, true));
        addView(arrow, new LayoutParams(button, button, Gravity.START | Gravity.CENTER_VERTICAL));
        motion.setInterpolator(new PathInterpolator(.18f, .72f, .26f, 1));
        motion.addUpdateListener(a -> reveal((float) a.getAnimatedValue()));
        reveal(0);
    }

    void release() {
        close(false);
        removeView(suggestions);
        scroll.removeAllViews();
    }

    void theme(Theme theme) {
        tray.setBackgroundColor(theme.chip);
        arrow.setTint(theme.stripText);
        // The reveal is the feedback. A separate ripple keeps rendering after it ends.
        StateListDrawable feedback = new StateListDrawable();
        feedback.addState(new int[]{android.R.attr.state_pressed},
                new InsetDrawable(Ui.rounded(theme.keyPressed, 0, button, 0), inset));
        feedback.addState(new int[]{android.R.attr.state_focused},
                new InsetDrawable(Ui.rounded(0, theme.focus, button, Ui.dp(getContext(), 2)), inset));
        arrow.setBackground(feedback);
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
        motion.setDuration(Math.round(Math.abs(end - progress) * (open ? 190 : 150)));
        motion.start();
    }

    private boolean rtl() { return getLayoutDirection() == LAYOUT_DIRECTION_RTL; }

    private void reveal(float amount) {
        boolean moving = amount > 0 && amount < 1;
        boolean alreadyMoving = progress > 0 && progress < 1;
        progress = amount;
        arrow.setRotation((rtl() ? 180 : 0) + 180 * amount);
        float fade = Math.max(0, 1 - amount * 2);
        suggestions.setAlpha(fade);
        suggestions.setVisibility(fade == 0 ? INVISIBLE : VISIBLE);
        tray.invalidateOutline();
        if (moving && alreadyMoving) return;
        scroll.setVisibility(amount == 0 ? INVISIBLE : VISIBLE);
        suggestions.setImportantForAccessibility(amount == 0 ? IMPORTANT_FOR_ACCESSIBILITY_AUTO
                : IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        scroll.setImportantForAccessibility(amount == 1 ? IMPORTANT_FOR_ACCESSIBILITY_AUTO
                : IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
    }

    @Override public boolean onInterceptTouchEvent(MotionEvent event) {
        // Only the arrow can take a tap while the mask moves, to reverse it.
        float x = rtl() ? getWidth() - event.getX() : event.getX();
        return progress > 0 && progress < 1 && x >= button;
    }

    @Override protected void onDetachedFromWindow() {
        close(false);
        super.onDetachedFromWindow();
    }
}
