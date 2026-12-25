package supply.notes.devkeyboard;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

/**
 * {@link DotScope} on screen: one view, one paint per brightness step,
 * {@code drawPoints} per step. Frames come from vsync (postOnAnimation) only
 * while it is shown. Colours are the theme's, mixed once per
 * frame into the paints (no allocation).
 */
final class DotScopeView extends View {
    /** Input older than this is silence (the recorder delivers every 50 ms). */
    private static final long STALE_NS = 300_000_000L;
    /** Enough for work in progress and a pause's slow breath. */
    private static final long CALM_FRAME_MS = 1000 / 20;
    private final DotScope scope = new DotScope();
    private final Paint[] paints = new Paint[DotScope.LEVELS];
    private final float density;
    private Theme theme;
    private int stage = DotScope.STARTING;
    private float db = -120;
    private long inputAt, frameAt;
    private boolean queued;
    private final Runnable tick = this::frame;

    DotScopeView(Context c, Theme theme) {
        super(c);
        this.theme = theme;
        density = c.getResources().getDisplayMetrics().density;
        for (int b = 0; b < paints.length; b++) {
            Paint p = paints[b] = new Paint(Paint.ANTI_ALIAS_FLAG);
            p.setStrokeCap(Paint.Cap.ROUND);
            // hex's dot radius: 0.25 to 0.42 of the pitch, growing with brightness.
            float lit = b / (float) (DotScope.LEVELS - 1);
            p.setStrokeWidth(2 * DotScope.PITCH_DP * density * (.25f + .17f * (float) Math.pow(lit, .75)));
        }
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    void setTheme(Theme t) {
        theme = t;
        invalidate();
    }

    /** A new dictation: the field opens again from the middle. */
    void restart() {
        scope.reset();
        wake();
    }

    /** {@link DotScope#STARTING} … {@link DotScope#PAUSED}. */
    void stage(int next) {
        if (stage == next) return;
        stage = next;
        // At once, not after the calm frame that may be waiting.
        removeCallbacks(tick);
        queued = false;
        wake();
    }

    /** The newest loudness (dBFS, main thread). */
    void loudness(float dbfs) {
        db = Float.isFinite(dbfs) ? dbfs : -120;
        inputAt = System.nanoTime();
        wake();
    }

    private void wake() {
        if (!queued && isShown() && getWidth() > 0) {
            queued = true;
            frameAt = 0;
            postOnAnimation(tick);
        }
    }

    private void frame() {
        queued = false;
        if (!isShown() || scope.cols == 0) return;
        long now = System.nanoTime();
        float dt = frameAt == 0 ? DotScope.STEP : (now - frameAt) / 1e9f;
        frameAt = now;
        boolean still = !ValueAnimator.areAnimatorsEnabled();
        float level = now - inputAt < STALE_NS ? db : -120;
        scope.advance(dt, stage, level, still);
        invalidate();
        if (!still) {
            queued = true;
            boolean calm = stage == DotScope.PROCESSING || stage == DotScope.PAUSED && scope.paused() > .99f;
            if (calm) postOnAnimationDelayed(tick, CALM_FRAME_MS);
            else postOnAnimation(tick);
        }
    }

    @Override protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        scope.layout(w, h, density);
        scope.advance(0, stage, -120, !ValueAnimator.areAnimatorsEnabled());
        wake();
    }

    @Override protected void onVisibilityChanged(View changed, int visibility) {
        super.onVisibilityChanged(changed, visibility);
        if (visibility == VISIBLE) wake();
    }

    @Override protected void onDetachedFromWindow() {
        removeCallbacks(tick);
        queued = false;
        super.onDetachedFromWindow();
    }

    @Override protected void onDraw(Canvas canvas) {
        // The ink: pearl or graphite, toward the cool tone while it works.
        float cool = scope.cool();
        int ink = Theme.mix(theme.scope, theme.scopeCool, cool), core = Theme.mix(theme.scopeCore, theme.scopeCool, cool);
        float[] points = scope.points;
        for (int b = 0; b < 2 * DotScope.LEVELS; b++) {
            if (b == DotScope.LEVELS) {
                ink = theme.scopePaused;
                core = theme.scopePausedCore;
            }
            int n = scope.count[b], level = b % DotScope.LEVELS;
            if (n == 0 || level == 0) continue;
            float lit = level / (float) (DotScope.LEVELS - 1);
            int color = Theme.mix(ink, core, Math.min(.9f, lit * lit));
            paints[level].setColor(color & 0xFFFFFF | Math.round(lit * (color >>> 24)) << 24);
            canvas.drawPoints(points, scope.start[b] * 2, n * 2, paints[level]);
        }
    }
}
