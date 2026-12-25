package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.RenderNode;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.Arrays;
import java.util.Collections;

/**
 * Draws the latest Rust presentation snapshot with Canvas and forwards raw
 * pointer events (down, movement while a finger owns a hold menu, and where
 * the finger lifted). Hit-testing, the hold-menu gesture and its geometry
 * are Rust's; the same rectangles are drawn here and exposed as virtual
 * accessibility nodes (keys, and hold-menu entries while a menu is open).
 */
final class KeyboardView extends View {
    interface Host {
        long handle();

        default void onKeyInput() {}

        void applyEffects(String json);

        /** A session command (`NativeCore.call`), its effects applied. */
        default void session(String op, Object... args) { applyEffects(NativeCore.call(handle(), op, args)); }

        /** TalkBack: lifting the finger types the explored key. */
        boolean liftToType();

        /** Pixels above this view a hold menu may overlay (the strips). */
        default int overlayAbove() { return 0; }

        /** Contact axes and batched history are wanted (the personal dataset is recording). */
        default boolean motionDetail() { return false; }

        /** Batched history positions are wanted (swipe typing is on): a swipe's path. */
        default boolean swipePath() { return false; }
    }

    private static final String TAG = "HyvelView";
    /** Virtual ids of hold-menu entries: CELL_BASE + index. */
    static final int CELL_BASE = 0x7E000000;
    static final int ACTION_ALTERNATIVES = 0x7F0A0001;
    static final int ACTION_HOLD = 0x7F0A0002;

    private final Host host;
    private Theme theme;
    private final RenderNode restingKeys = new RenderNode("Resting keys");
    private final Paint keyPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint textPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint hintPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint trailPaint = new Paint(Paint.ANTI_ALIAS_FLAG);

    // ---- swipe trail ----------------------------------------------------
    // The first finger's points since it went down (a ring), so a trail the
    // core starts mid-gesture has its whole path. Drawn while the core says
    // a swipe is active, then faded out.
    private static final int TRAIL_POINTS = 256;
    /** Trail points older than this fade out while the finger moves on. */
    private static final long TRAIL_AGE_MS = 420;
    private static final long TRAIL_FADE_MS = 200;
    private final float[] trailX = new float[TRAIL_POINTS];
    private final float[] trailY = new float[TRAIL_POINTS];
    private final long[] trailT = new long[TRAIL_POINTS];
    private int trailHead, trailLen;
    private int trailPointer = -1;
    private boolean trailActive;
    private long trailEndedAt = -1;
    private String trailPreview;
    private final RectF tmp = new RectF();
    private final Paint.FontMetrics fm = new Paint.FontMetrics();
    private final float density;
    /** Optional available space inside a panel; ordinary keyboards have no limit. */
    private int heightLimit;
    private int measuredHeightLimit = Integer.MAX_VALUE;
    private int naturalWidth, naturalHeight;
    private JSONObject presentation;

    /** A key as the snapshot presents it; `actionIds`/`actionLabels`: its accessibility actions. */
    private record Key(String label, String icon, String spoken, String hint, int style, String[] actionIds,
            String[] actionLabels) {}

    // Snapshot, parsed once for drawing without allocation.
    private int boundsGen;
    private int[] ids = new int[0];
    private float[] rects = new float[0];
    private Key[] keys = new Key[0];
    private int[] pressed = new int[0];
    /** Per key: its label's size (px, 0 for an icon) and its keycap's scale against hex's reference keycap. */
    private float[] labelPx = new float[0], capScale = new float[0];
    private final android.graphics.Typeface letters, small;
    private final Metrics letterMetrics, smallMetrics;
    private String layer = "";
    /** Keycap gaps (px) from the snapshot: drawing only, touches use the rectangles. */
    private float gapX, gapY;

    // Hold menu.
    private boolean popup;
    private long popupId;
    private int popupKey;
    private boolean popupAccessible;
    private boolean popupPreview;
    private int popupSelected = -1;
    private float[] cellRects = new float[0];
    private String[] cellLabels = new String[0];
    /** Icon token per menu entry, or null (commands without a label: copy, undo…). */
    private String[] cellIcons = new String[0];
    private String[] cellSpoken = new String[0];
    /** The hold menu is drawn by this view (preview) or by the window root (IME, over the strips). */
    private boolean drawPopupSelf = true;

    private int a11yFocused = Integer.MIN_VALUE;
    private int hovered = Integer.MIN_VALUE;
    /** Lift-to-type confirmation window (see ACTION_CLICK); reset at context boundaries. */
    private final LiftConfirmation lift = new LiftConfirmation();
    private final Provider provider = new Provider();
    private final MotionPacker packer = new MotionPacker();

    /** Largest Enter icon (dp): 24 like the other key icons until 0.3.5, when it looked oversized. */
    static final float ENTER_ICON_DP = 21;

    /** Frames drawn; logged so idle redraw behaviour can be checked. */
    static long drawCount;

    KeyboardView(Context context, Host host, Theme theme) {
        super(context);
        this.host = host;
        this.theme = theme;
        density = context.getResources().getDisplayMetrics().density;
        letters = Theme.inter(context, 400);
        small = Theme.inter(context, 500);
        letterMetrics = new Metrics(letters);
        smallMetrics = new Metrics(small);
        textPaint.setTextAlign(Paint.Align.CENTER);
        hintPaint.setTextAlign(Paint.Align.RIGHT);
        hintPaint.setTypeface(small);
        strokePaint.setStyle(Paint.Style.STROKE);
        restingKeys.setUseCompositingLayer(true, null);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        setContentDescription(context.getString(R.string.keyboard_description));
        setHapticFeedbackEnabled(true);
    }

    void setTheme(Theme t) {
        boolean refit = t.size != theme.size || t.hints != theme.hints;
        theme = t;
        if (refit) fitLabels();
        else restingKeys.discardDisplayList();
        invalidate();
    }

    /** The window root draws the hold menu (over the strips). */
    void setDrawPopupSelf(boolean self) { drawPopupSelf = self; }

    private boolean touchable = true;

    /** Disabled previews and retired/hidden keyboards cannot accept input or accessibility actions. */
    void setTouchable(boolean on) {
        touchable = on;
        setImportantForAccessibility(on ? IMPORTANT_FOR_ACCESSIBILITY_YES : IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
    }

    /** New editor, geometry/layout change or keyboard hidden. */
    void resetAccessibilityContext() { lift.reset(); }

    void setHeightLimit(int pixels) {
        int next = Math.max(0, pixels);
        if (heightLimit == next) return;
        heightLimit = next;
        measuredHeightLimit = Integer.MAX_VALUE;
        requestLayout();
    }

    /** The rows follow the screen's smallest width and orientation (hex's table, in Rust). */
    private void measureRows(int width) {
        android.content.res.Configuration c = getResources().getConfiguration();
        naturalWidth = width;
        naturalHeight = NativeCore.measure(host.handle(), width, c.smallestScreenWidthDp,
                c.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE, density);
    }

    private int desiredHeight(int width) {
        measureRows(width);
        return heightLimit > 0 ? Math.min(naturalHeight, Math.min(heightLimit, measuredHeightLimit)) : naturalHeight;
    }

    /** The parsed snapshot is immutable to consumers; panel geometry shares this owner. */
    JSONObject presentation() { return presentation; }
    /** Panels share the keys' height limit, even if they open before the first measure. */
    int panelKeyHeight(int width) {
        if ((width != naturalWidth || naturalHeight <= 0) && host.handle() != 0) measureRows(width);
        int height = naturalHeight > 0 ? naturalHeight : getHeight();
        return heightLimit > 0 ? Math.min(height, heightLimit) : height;
    }

    @Override
    protected void onMeasure(int widthSpec, int heightSpec) {
        // A weighted search keyboard receives the parent's remaining space
        // on its final measurement pass. Honor it even during a resize when
        // the panel's explicit height limit still describes the old bounds.
        measuredHeightLimit = heightLimit > 0 && MeasureSpec.getMode(heightSpec) != MeasureSpec.UNSPECIFIED
                ? MeasureSpec.getSize(heightSpec) : Integer.MAX_VALUE;
        int width = MeasureSpec.getSize(widthSpec);
        setMeasuredDimension(width, desiredHeight(width));
    }

    /** Leave one editor line visible after bars and strips, keeping at least three
     * quarters of the remaining height for the keys on very short screens. */
    static int keyHeightLimit(int available, int line) {
        return available - Math.min(line, available / 4);
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        Log.i(TAG, "bounds " + w + "x" + h + " (was " + oldw + "x" + oldh + ")");
        lift.reset();
        restingKeys.discardDisplayList();
        bounds(w, h);
    }

    /** Restore the geometry when the core restarts. */
    void overlayChanged() { if (getWidth() > 0) bounds(getWidth(), getHeight()); }

    private void bounds(int w, int h) {
        host.session("set_bounds", "width", w, "height", h, "density", (double) density,
                "overlay_above", host.overlayAbove());
    }

    /** Refetch the snapshot after geometry, labels, states or the hold menu changed. */
    void refreshSnapshot() {
        show(NativeCore.snapshot(host.handle()), NativeCore.pressedKeys(host.handle()));
    }

    /** Draw `snapshot` (the core's JSON) with `pressedIds` down. */
    void show(String snapshot, int[] pressedIds) {
        long t0 = SystemClock.elapsedRealtimeNanos();
        try {
            JSONObject s = new JSONObject(snapshot);
            JSONArray list = s.getJSONArray("keys");
            int n = list.length();
            int[] nIds = new int[n];
            float[] nRects = new float[n * 4];
            Key[] nKeys = new Key[n];
            for (int i = 0; i < n; i++) {
                JSONObject k = list.getJSONObject(i);
                nIds[i] = k.getInt("id");
                rect(k, nRects, i);
                JSONArray acts = k.optJSONArray("actions");
                String[] actIds = new String[acts == null ? 0 : acts.length()], actLabels = new String[actIds.length];
                for (int a = 0; a < actIds.length; a++) {
                    actIds[a] = acts.getJSONObject(a).getString("id");
                    actLabels[a] = acts.getJSONObject(a).getString("label");
                }
                nKeys[i] = new Key(k.getString("label"), k.optString("icon", null), k.getString("a11y"),
                        k.optString("hint", null), (byte) k.getInt("style"), actIds, actLabels);
            }
            gapX = (float) s.optDouble("gap_x", Theme.KEY_GAP_X_DP * density);
            gapY = (float) s.optDouble("gap_y", Theme.KEY_GAP_Y_DP * density);
            String newLayer = s.getString("layer");
            boolean structural = !Arrays.equals(nIds, ids) || !newLayer.equals(layer);
            ids = nIds;
            rects = nRects;
            keys = nKeys;
            fitLabels();
            int newGen = s.getInt("bounds_gen");
            if (structural || newGen != boundsGen) lift.reset(); // another layer or geometry
            boundsGen = newGen;
            if (!newLayer.equals(layer) && !layer.isEmpty()) {
                announceForAccessibility(layerName(newLayer));
            }
            layer = newLayer;
            // A layout switch while typing can change the row height.
            if (getHeight() > 0 && desiredHeight(getWidth()) != getHeight()) {
                post(this::requestLayout);
            }
            readPopup(s.optJSONObject("popup"));
            presentation = s;
            pressed = pressedIds;
            invalidate();
            invalidatePopupHost();
            if (structural) {
                a11yFocused = Integer.MIN_VALUE;
                hovered = Integer.MIN_VALUE;
            }
            notifyA11yChanged();
            Perf.snapshot.add((SystemClock.elapsedRealtimeNanos() - t0) / 1000);
        } catch (JSONException e) {
            Log.e(TAG, "bad snapshot", e);
        }
    }

    /** `o`'s rectangle into slot `i` of `r` (x, y, w, h). */
    private static void rect(JSONObject o, float[] r, int i) throws JSONException {
        r[i * 4] = (float) o.getDouble("x");
        r[i * 4 + 1] = (float) o.getDouble("y");
        r[i * 4 + 2] = (float) o.getDouble("w");
        r[i * 4 + 3] = (float) o.getDouble("h");
    }

    private void readPopup(JSONObject p) throws JSONException {
        boolean was = popup;
        long wasId = popupId;
        if (p == null) {
            popup = false;
            popupSelected = -1;
            if (a11yFocused >= CELL_BASE) a11yFocused = Integer.MIN_VALUE;
            return;
        }
        JSONArray cells = p.getJSONArray("cells");
        int n = cells.length();
        float[] r = new float[n * 4];
        String[] l = new String[n], sp = new String[n], ic = new String[n];
        for (int i = 0; i < n; i++) {
            JSONObject c = cells.getJSONObject(i);
            rect(c, r, i);
            l[i] = c.getString("label");
            sp[i] = c.getString("a11y");
            ic[i] = c.isNull("icon") ? null : c.optString("icon", null);
        }
        popup = true;
        popupId = p.getLong("id");
        popupKey = p.getInt("key");
        popupAccessible = p.getBoolean("accessible");
        popupPreview = p.optBoolean("preview");
        if (popupPreview && a11yFocused >= CELL_BASE) a11yFocused = Integer.MIN_VALUE;
        popupSelected = p.getInt("selected");
        cellRects = r;
        cellLabels = l;
        cellSpoken = sp;
        cellIcons = ic;
        if (popupAccessible && (!was || wasId != popupId)) {
            announceForAccessibility("Alternatives: " + String.join(", ", sp)
                    + ". Explore the row above the key; double tap to type one.");
        }
    }

    /** Only pressed-state changed. */
    void refreshPressed() {
        int[] p = NativeCore.pressedKeys(host.handle());
        if (!Arrays.equals(p, pressed)) {
            pressed = p;
            invalidate();
        }
    }

    /** An accessibility-opened menu entry at (x, y), in this view's coordinates (may be above it). */
    boolean accessiblePopupAt(float x, float y) { return popup && popupAccessible && cellAt(x, y) >= 0; }

    private static String layerName(String id) {
        switch (id) {
            case "base": return "Letters";
            case "kana": return "Japanese kana";
            case "abc": return "Latin letters";
            case "sym": return "Symbols";
            case "sym2": return "More symbols";
            case "nav": return "Text editing";
            default: return "Layer " + id;
        }
    }

    // ---- drawing --------------------------------------------------------

    // Labels as hex's KeyLabels.kt (MIT): fixed dp sizes at Gboard's letter
    // keycap (REF_W by REF_H dp) that follow the keycap, never the system's
    // font size; a label never runs past its keycap's sides nor touches its
    // corner hint (it shrinks until one clears the other, beside or below).
    private static final float REF_W = 35.43f, REF_H = 47f, STRETCH = 1.17f, SIDE = 3f, CLEAR = 1f;
    private static final float HINT_DP = 9.5f, HINT_TOP = 3f, HINT_END = 4.5f;

    /** The keycap inside key `i`'s cell (the core's gaps, bounded to half the cell). */
    private void cap(int i) {
        float x = rects[i * 4], y = rects[i * 4 + 1], w = rects[i * 4 + 2], h = rects[i * 4 + 3];
        float ix = Math.min(gapX, w / 2) / 2, iy = Math.min(gapY, h / 2) / 2;
        tmp.set(x + ix, y + iy, x + w - ix, y + h - iy);
    }

    private boolean isLetter(int i) {
        String label = keys[i].label();
        return keys[i].style() == 0 && label.codePointCount(0, label.length()) <= 2;
    }

    /** Measure both cases at the same reference size for every key of a typeface. */
    private static final class Metrics {
        private final Paint paint = new Paint();
        final float ascent, lift;

        Metrics(android.graphics.Typeface face) {
            paint.setTypeface(face);
            paint.setTextSize(1000);
            Paint.FontMetrics fm = new Paint.FontMetrics();
            paint.getFontMetrics(fm);
            Rect cap = new Rect();
            paint.getTextBounds("H", 0, 1, cap);
            ascent = -fm.ascent / 1000;
            lift = (cap.height() + (fm.ascent + fm.descent) / 2) / 1000;
        }

        float advance(String text) {
            return Math.max(paint.measureText(text.toUpperCase()), paint.measureText(text.toLowerCase())) / 1000;
        }
    }

    private void fitLabels() {
        restingKeys.discardDisplayList();
        labelPx = new float[ids.length];
        capScale = new float[ids.length];
        float d = density;
        for (int i = 0; i < ids.length; i++) {
            cap(i);
            float w = tmp.width(), h = tmp.height();
            float s = Math.min(Math.min(w / (REF_W * d), 1f), STRETCH * h / (REF_H * d));
            capScale[i] = s;
            Key k = keys[i];
            if (k.icon() != null && Icons.has(k.icon())) continue;
            boolean letter = isLetter(i);
            float nominal = (letter ? 26 : k.style() == 0 && k.spoken().startsWith("Space") ? 14 : 17) * theme.size / 100f;
            Metrics metrics = letter ? letterMetrics : smallMetrics;
            float advance = metrics.advance(k.label());
            float size = nominal * d * s;
            if (advance > 0) size = Math.min(size, (w - 2 * SIDE * d * s) / advance);
            if (k.hint() != null && advance > 0 && theme.hints > 0) {
                float hint = smallMetrics.advance(k.hint());
                float hintSize = HINT_DP * d * s * theme.hints / 100f, clear = CLEAR * d * s;
                float beside = (w - 2 * (HINT_END * d * s + hint * hintSize + clear)) / advance;
                float hintBottom = HINT_TOP * d * s + smallMetrics.ascent * hintSize + clear;
                float lift = metrics.lift;
                float under = lift > 0 ? (h / 2 - hintBottom) / lift : Float.MAX_VALUE;
                size = Math.min(size, Math.max(beside, under));
            }
            labelPx[i] = Math.max(size, 0);
        }
    }

    @Override
    protected void onDraw(Canvas canvas) {
        long t0 = SystemClock.elapsedRealtimeNanos();
        drawCount++;
        float radius = theme.radius * density;
        if (canvas.isHardwareAccelerated()) {
            // Cache one opaque keyboard. Only the keys under fingers, previews
            // and the trail need new drawing commands during motion.
            if (!restingKeys.hasDisplayList()) {
                restingKeys.setPosition(0, 0, getWidth(), getHeight());
                Canvas recording = restingKeys.beginRecording();
                try { drawRestingKeys(recording); }
                finally { restingKeys.endRecording(); }
            }
            canvas.drawRenderNode(restingKeys);
        } else drawRestingKeys(canvas);
        for (int id : pressed) drawPressed(canvas, id);
        if (popup) drawPressed(canvas, popupKey);
        if (a11yFocused != Integer.MIN_VALUE) {
            int focused = indexOf(a11yFocused);
            if (focused >= 0) {
                cap(focused);
                focusRing(canvas, radius);
            }
        }
        // A hold menu dims the keys. A flick leaves the next key visible.
        if (!popup) {
            for (int id : pressed) drawPreview(canvas, indexOf(id));
        } else if (!popupPreview) {
            canvas.drawColor((Math.round(Theme.SCRIM_ALPHA * 255) << 24) | (theme.background & 0xFFFFFF));
        }
        drawTrail(canvas);
        if (popup && drawPopupSelf) drawPopup(canvas, 0, 0);
        Perf.draw.add((SystemClock.elapsedRealtimeNanos() - t0) / 1000);
    }

    @Override protected void onDetachedFromWindow() {
        restingKeys.discardDisplayList();
        super.onDetachedFromWindow();
    }

    private void drawRestingKeys(Canvas canvas) {
        canvas.drawColor(theme.background);
        for (int i = 0; i < ids.length; ++i) drawKey(canvas, i, false);
    }

    private void drawPressed(Canvas canvas, int id) {
        int i = indexOf(id);
        if (i >= 0 && keys[i].style() != 4) drawKey(canvas, i, true);
    }

    private void drawKey(Canvas canvas, int i, boolean down) {
        cap(i);
        Key k = keys[i];
        int style = k.style();
        float radius = theme.radius * density, edge = density;
        if (theme.edge == Theme.EDGE_SHADOW && !down) {
            keyPaint.setColor(theme.edgeColor);
            canvas.drawRoundRect(tmp.left, tmp.top + edge, tmp.right, tmp.bottom + edge, radius, radius, keyPaint);
        }
        keyPaint.setColor(down ? theme.keyPressed : theme.keyFill(style));
        canvas.drawRoundRect(tmp, radius, radius, keyPaint);
        if (theme.edge == Theme.EDGE_BORDER) {
            strokePaint.setColor(theme.edgeColor);
            strokePaint.setStrokeWidth(edge);
            tmp.inset(edge / 2, edge / 2);
            canvas.drawRoundRect(tmp, radius, radius, strokePaint);
            tmp.inset(-edge / 2, -edge / 2);
        }
        // A pressed key loses its accent, and with it the accent's ink.
        int ink = down ? theme.keyText : theme.keyInk(style);
        float iconSize = Math.min(tmp.height() * 0.46f, (style == 4 ? ENTER_ICON_DP : 24) * density);
        if (labelPx[i] > 0 || !Icons.draw(canvas, k.icon(), tmp.centerX(), tmp.centerY(), iconSize, ink)) {
            textPaint.setTypeface(isLetter(i) ? letters : small);
            textPaint.setTextSize(labelPx[i] > 0 ? labelPx[i] : 17 * density * capScale[i]);
            textPaint.setColor(style == 0 && k.spoken().startsWith("Space") ? theme.hint : ink);
            centred(canvas, k.label());
        }
        if (k.hint() != null && theme.hints > 0) {
            float s = capScale[i] * density;
            hintPaint.setTextSize(HINT_DP * s * theme.hints / 100f);
            hintPaint.setColor(theme.hint);
            canvas.drawText(k.hint(), tmp.right - HINT_END * s, tmp.top + HINT_TOP * s - hintPaint.ascent(), hintPaint);
        }
    }

    /**
     * Samsung's key preview: a rounded balloon above a pressed letter key
     * with its label larger, gone as the key lifts. Inside the keys (never
     * over the strip above them); not for function keys or the space bar.
     */
    private void drawPreview(Canvas canvas, int i) {
        if (i < 0 || !isLetter(i) || keys[i].spoken().startsWith("Space") || labelPx[i] <= 0) return;
        cap(i);
        float d = density, w = tmp.width() + 12 * d, h = tmp.height() * 1.15f;
        float left = Math.max(0, Math.min(getWidth() - w, tmp.centerX() - w / 2));
        float top = Math.max(0, tmp.top - 6 * d - h);
        tmp.set(left, top, left + w, top + h);
        bubble(canvas, 10 * d, theme.key);
        textPaint.setTypeface(letters);
        textPaint.setTextSize(labelPx[i] * 1.45f);
        textPaint.setColor(theme.keyText);
        centred(canvas, keys[i].label());
    }

    /** A raised rounded box on `tmp`: shadow, fill and rim. */
    private void bubble(Canvas canvas, float radius, int fill) {
        float d = density;
        keyPaint.setColor(0x33000000);
        canvas.drawRoundRect(tmp.left, tmp.top + 2 * d, tmp.right, tmp.bottom + 3 * d, radius, radius, keyPaint);
        keyPaint.setColor(fill);
        canvas.drawRoundRect(tmp, radius, radius, keyPaint);
        strokePaint.setColor(theme.popupStroke);
        strokePaint.setStrokeWidth(d);
        canvas.drawRoundRect(tmp, radius, radius, strokePaint);
    }

    /** The accessibility focus around `tmp`. */
    private void focusRing(Canvas canvas, float radius) {
        strokePaint.setColor(theme.focus);
        strokePaint.setStrokeWidth(3 * density);
        canvas.drawRoundRect(tmp, radius, radius, strokePaint);
    }

    /** `text` centred on `tmp` in the text paint. */
    private void centred(Canvas canvas, String text) {
        textPaint.getFontMetrics(fm);
        canvas.drawText(text, tmp.centerX(), tmp.centerY() - (fm.ascent + fm.descent) / 2, textPaint);
    }

    /** Keep the first finger's points (history included) for a trail. */
    private void trackTrail(MotionEvent e, int action) {
        if (action == MotionEvent.ACTION_DOWN) {
            trailPointer = e.getPointerId(0);
            trailLen = 0;
            if (trailEndedAt < 0) trailActive = false;
        }
        int p = trailPointer < 0 ? -1 : e.findPointerIndex(trailPointer);
        if (p < 0) return;
        if (action == MotionEvent.ACTION_MOVE) {
            for (int h = 0; h < e.getHistorySize(); h++) {
                trailAdd(e.getHistoricalX(p, h), e.getHistoricalY(p, h), e.getHistoricalEventTime(h));
            }
        }
        trailAdd(e.getX(p), e.getY(p), e.getEventTime());
        if (trailActive && action == MotionEvent.ACTION_MOVE) invalidate();
    }

    private void trailAdd(float x, float y, long t) {
        trailHead = (trailHead + 1) % TRAIL_POINTS;
        trailX[trailHead] = x;
        trailY[trailHead] = y;
        trailT[trailHead] = t;
        trailLen = Math.min(trailLen + 1, TRAIL_POINTS);
    }

    /** The core's swipe trail: shown while `active`, faded once not. */
    void setSwipeTrail(boolean active, String preview) {
        if (active) {
            trailActive = true;
            trailEndedAt = -1;
            trailPreview = preview;
        } else if (trailActive) {
            trailActive = false;
            trailEndedAt = SystemClock.uptimeMillis();
            trailPreview = null;
        }
        if (Build.VERSION.SDK_INT >= 35) setRequestedFrameRate(
                trailActive ? REQUESTED_FRAME_RATE_CATEGORY_HIGH : REQUESTED_FRAME_RATE_CATEGORY_DEFAULT);
        invalidate();
    }

    private void drawTrail(Canvas canvas) {
        if ((!trailActive && trailEndedAt < 0) || trailLen < 2) return;
        long now = SystemClock.uptimeMillis();
        float fade = 1f;
        if (!trailActive) {
            fade = 1f - (now - trailEndedAt) / (float) TRAIL_FADE_MS;
            if (fade <= 0) {
                trailEndedAt = -1;
                trailLen = 0;
                return;
            }
        }
        // Ages are measured from the newest point, so a trail stays whole
        // while the finger rests and fades from its tail as it moves on.
        long newest = trailT[trailHead];
        trailPaint.setStyle(Paint.Style.STROKE);
        trailPaint.setStrokeCap(Paint.Cap.ROUND);
        trailPaint.setColor(theme.accent);
        int base = theme.accent >>> 24;
        float thin = 1.5f * density, thick = 5.5f * density;
        for (int i = trailLen - 1; i > 0; i--) {
            int a = (trailHead - i + TRAIL_POINTS) % TRAIL_POINTS;
            int b = (a + 1) % TRAIL_POINTS;
            float age = Math.min(1f, (newest - trailT[b]) / (float) TRAIL_AGE_MS);
            if (age >= 1f) continue;
            float k = 1f - age;
            trailPaint.setStrokeWidth(thin + (thick - thin) * k);
            trailPaint.setAlpha((int) (base * k * fade * 0.9f));
            canvas.drawLine(trailX[a], trailY[a], trailX[b], trailY[b], trailPaint);
        }
        if (trailActive && trailPreview != null && !trailPreview.isEmpty()) {
            float size = 16 * density;
            textPaint.setTypeface(small);
            textPaint.setTextSize(size);
            float w = textPaint.measureText(trailPreview) + 20 * density;
            float h = size + 14 * density;
            float cx = Math.max(w / 2 + 4 * density, Math.min(getWidth() - w / 2 - 4 * density, trailX[trailHead]));
            float top = Math.max(4 * density, trailY[trailHead] - 64 * density - h / 2);
            tmp.set(cx - w / 2, top, cx + w / 2, top + h);
            bubble(canvas, h / 2, theme.popup);
            textPaint.setColor(theme.keyText);
            centred(canvas, trailPreview);
        }
        // Active trails change on motion or decoder output. Only fading needs a clock.
        if (!trailActive) postInvalidateOnAnimation();
    }

    void drawPopup(Canvas canvas, float dx, float dy) {
        if (!popup || cellLabels.length == 0) return;
        float pad = 4 * density, radius = 12 * density;
        float l = Float.MAX_VALUE, t = Float.MAX_VALUE, r = -Float.MAX_VALUE, b = -Float.MAX_VALUE;
        for (int i = 0; i < cellLabels.length; i++) {
            l = Math.min(l, cellRects[i * 4]);
            t = Math.min(t, cellRects[i * 4 + 1]);
            r = Math.max(r, cellRects[i * 4] + cellRects[i * 4 + 2]);
            b = Math.max(b, cellRects[i * 4 + 1] + cellRects[i * 4 + 3]);
        }
        canvas.save();
        canvas.translate(dx, dy);
        tmp.set(l - pad, t - pad, r + pad, b + pad);
        bubble(canvas, radius, theme.popup);
        for (int i = 0; i < cellLabels.length; i++) {
            float x = cellRects[i * 4], y = cellRects[i * 4 + 1], w = cellRects[i * 4 + 2], h = cellRects[i * 4 + 3];
            tmp.set(x + 2 * density, y + 2 * density, x + w - 2 * density, y + h - 2 * density);
            boolean sel = i == popupSelected;
            if (sel) {
                // hex's chosen option: the label colour, inverted.
                keyPaint.setColor(theme.keyText);
                canvas.drawRoundRect(tmp, 8 * density, 8 * density, keyPaint);
            }
            if (a11yFocused == CELL_BASE + i) focusRing(canvas, 8 * density);
            int ink = sel ? theme.background : theme.keyText;
            if (i < cellIcons.length && cellIcons[i] != null
                    && Icons.draw(canvas, cellIcons[i], tmp.centerX(), tmp.centerY(),
                            Math.min(24 * density, tmp.height() * 0.55f), ink)) {
                continue;
            }
            String label = cellLabels[i];
            boolean single = label.codePointCount(0, label.length()) <= 2;
            textPaint.setTypeface(single ? letters : small);
            float size = Math.min((single ? 24 : 17) * density, tmp.height() * 0.55f);
            textPaint.setTextSize(size);
            float tw = textPaint.measureText(label);
            if (tw > tmp.width() * 0.9f) textPaint.setTextSize(size * tmp.width() * 0.9f / tw);
            textPaint.setColor(ink);
            centred(canvas, label);
        }
        canvas.restore();
    }

    private void invalidatePopupHost() {
        if (!drawPopupSelf && getParent() instanceof View) ((View) getParent()).invalidate();
    }

    // ---- touch ----------------------------------------------------------

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        if (!touchable) return false;
        long start = SystemClock.elapsedRealtimeNanos();
        int action = e.getActionMasked();
        switch (action) {
            case MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                host.onKeyInput();
                // Keys own their touches: a scrolling parent (the settings
                // preview) must not take a hold-menu slide as a scroll.
                if (getParent() != null) getParent().requestDisallowInterceptTouchEvent(true);
            }
            // The core decides what a move means (a finger's hold menu,
            // a cursor drag on space); moves over an accessibility-opened
            // menu are not a finger's.
            case MotionEvent.ACTION_MOVE -> { if (popup && popupAccessible) return true; }
            case MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_CANCEL -> {}
            default -> { return true; }
        }
        trackTrail(e, action);
        // One native call per event: every pointer, and (while recording)
        // contact axes and batched history; batched positions for a swipe.
        packer.pack(e, host.motionDetail(), host.swipePath());
        host.applyEffects(NativeCore.motion(host.handle(), action, e.getActionIndex(), boundsGen,
                SessionClock.ofEvent(e.getEventTime()), e.getDeviceId(), packer.buffer(), packer.pointers,
                packer.perPointer, packer.dropped));
        if (action == MotionEvent.ACTION_MOVE) return true;
        // Event timestamp to effects applied (includes JNI, reducer and the
        // InputConnection calls, which are asynchronous IPC to the app).
        Perf.input.add(SystemClock.uptimeMillis() - e.getEventTime());
        // JNI + reducer + JSON + InputConnection calls + snapshot refresh.
        Perf.handler.add((SystemClock.elapsedRealtimeNanos() - start) / 1000);
        return true;
    }

    // ---- accessibility --------------------------------------------------

    @Override public AccessibilityNodeProvider getAccessibilityNodeProvider() { return provider; }

    private int cellAt(float x, float y) {
        if (!popup) return -1;
        for (int i = 0; i < cellLabels.length; i++) {
            float cx = cellRects[i * 4], cy = cellRects[i * 4 + 1];
            if (x >= cx && x < cx + cellRects[i * 4 + 2] && y >= cy && y < cy + cellRects[i * 4 + 3]) return i;
        }
        return -1;
    }

    /**
     * Touch exploration only (TalkBack). A mouse or stylus hovering without
     * touch exploration never reaches here, so hovering can never type.
     */
    @Override
    public boolean dispatchHoverEvent(MotionEvent e) {
        if (!touchable) return false;
        AccessibilityManager am = getContext().getSystemService(AccessibilityManager.class);
        if (am == null || !am.isTouchExplorationEnabled()) return super.dispatchHoverEvent(e);
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_HOVER_ENTER:
            case MotionEvent.ACTION_HOVER_MOVE: {
                int target = virtualAt(e.getX(), e.getY());
                if (target != hovered) {
                    int old = hovered;
                    hovered = target;
                    if (target != Integer.MIN_VALUE) sendVirtualEvent(target, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER);
                    if (old != Integer.MIN_VALUE) sendVirtualEvent(old, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT);
                }
                return true;
            }
            case MotionEvent.ACTION_HOVER_EXIT: {
                int id = hovered;
                if (id != Integer.MIN_VALUE) {
                    sendVirtualEvent(id, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT);
                    hovered = Integer.MIN_VALUE;
                }
                // Lift to type: the exploring finger left the screen over the
                // same key or menu entry (not by sliding out of the keyboard).
                if (host.liftToType() && id != Integer.MIN_VALUE && virtualAt(e.getX(), e.getY()) == id) {
                    activate(id);
                    lift.lifted(id, SystemClock.uptimeMillis());
                }
                return true;
            }
            default:
                return super.dispatchHoverEvent(e);
        }
    }

    /** Menu entries of an accessibility-opened menu first, then keys. */
    private int virtualAt(float x, float y) {
        int c = popup && popupAccessible ? cellAt(x, y) : -1;
        if (c >= 0) return CELL_BASE + c;
        int id = NativeCore.keyAt(host.handle(), x, y);
        return id >= 0 ? id : Integer.MIN_VALUE;
    }

    /** Click a key or menu entry through the core (same path as touch). */
    private void activate(int virtualId) {
        host.onKeyInput();
        if (virtualId >= CELL_BASE) {
            host.session("pick_alternative", "popup", popupId, "index", virtualId - CELL_BASE);
        } else {
            host.session("activate_key", "key", virtualId);
        }
        sendVirtualEvent(virtualId, AccessibilityEvent.TYPE_VIEW_CLICKED);
    }

    private int indexOf(int id) {
        for (int i = 0; i < ids.length; i++) if (ids[i] == id) return i;
        return -1;
    }

    /** The directional guide is visual only. A key's Alternatives action
     * opens the actual menu, with focusable entries. */
    int menuCellCount() {
        return popup && !popupPreview ? cellLabels.length : 0;
    }

    private boolean exists(int virtualId) {
        return virtualId >= CELL_BASE ? virtualId - CELL_BASE < menuCellCount() : indexOf(virtualId) >= 0;
    }

    private String spokenOf(int virtualId) {
        return virtualId >= CELL_BASE ? cellSpoken[virtualId - CELL_BASE] : keys[indexOf(virtualId)].spoken();
    }

    /** Attached, with an accessibility service listening. */
    private boolean accessibilityOn() {
        if (!isAttachedToWindow() || getParent() == null) return false;
        AccessibilityManager am = getContext().getSystemService(AccessibilityManager.class);
        return am != null && am.isEnabled();
    }

    private void sendVirtualEvent(int id, int type) {
        if (!accessibilityOn() || !exists(id)) return;
        AccessibilityEvent ev = new AccessibilityEvent(type);
        ev.setPackageName(getContext().getPackageName());
        ev.setClassName(KEY_CLASS);
        ev.setSource(this, id);
        ev.setContentDescription(spokenOf(id));
        ev.setEnabled(true);
        getParent().requestSendAccessibilityEvent(this, ev);
    }

    private void notifyA11yChanged() {
        if (!accessibilityOn()) return;
        AccessibilityEvent ev = new AccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
        // Virtual children are cached by services; SUBTREE invalidates them
        // all (labels and states such as "Shift, locked" change together).
        ev.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE);
        ev.setSource(this);
        getParent().requestSendAccessibilityEvent(this, ev);
    }

    private static final String KEY_CLASS = "android.inputmethodservice.Keyboard$Key";

    private final class Provider extends AccessibilityNodeProvider {
        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int virtualId) {
            if (virtualId == HOST_VIEW_ID) {
                AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(KeyboardView.this);
                onInitializeAccessibilityNodeInfo(info);
                for (int i = 0; i < ids.length; i++) info.addChild(KeyboardView.this, ids[i]);
                for (int i = 0; i < menuCellCount(); i++) info.addChild(KeyboardView.this, CELL_BASE + i);
                info.setContentDescription(getContext().getString(R.string.keyboard_description) + ", "
                        + layerName(layer));
                return info;
            }
            if (!exists(virtualId)) return null;
            AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
            info.setPackageName(getContext().getPackageName());
            info.setClassName(KEY_CLASS);
            info.setSource(KeyboardView.this, virtualId);
            info.setParent(KeyboardView.this);
            info.setContentDescription(spokenOf(virtualId));
            boolean cell = virtualId >= CELL_BASE;
            int i = cell ? virtualId - CELL_BASE : indexOf(virtualId);
            float[] b = cell ? cellRects : rects;
            float x = b[i * 4], y = b[i * 4 + 1], w = b[i * 4 + 2], h = b[i * 4 + 3];
            if (cell) info.setSelected(i == popupSelected);
            else for (int a = 0; a < keys[i].actionIds().length; a++) {
                int aid = keys[i].actionIds()[a].equals("alternatives") ? ACTION_ALTERNATIVES : ACTION_HOLD;
                info.addAction(new AccessibilityNodeInfo.AccessibilityAction(aid, keys[i].actionLabels()[a]));
            }
            Rect r = new Rect(Math.round(x), Math.round(y), Math.round(x + w), Math.round(y + h));
            info.setBoundsInParent(r);
            int[] loc = new int[2];
            getLocationOnScreen(loc);
            r.offset(loc[0], loc[1]);
            info.setBoundsInScreen(r);
            info.setVisibleToUser(true);
            info.setEnabled(true);
            // Entries of a menu a finger owns are not clickable by accessibility.
            boolean clickable = virtualId < CELL_BASE || popupAccessible;
            info.setClickable(clickable);
            info.setFocusable(true);
            if (clickable) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
            if (virtualId >= CELL_BASE) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_DISMISS);
            if (virtualId == a11yFocused) {
                info.setAccessibilityFocused(true);
                info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS);
            } else {
                info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS);
            }
            return info;
        }

        @Override
        public boolean performAction(int virtualId, int action, Bundle args) {
            if (!touchable) return false;
            if (virtualId == HOST_VIEW_ID) return performAccessibilityAction(action, args);
            if (!exists(virtualId)) return false;
            switch (action) {
                case AccessibilityNodeInfo.ACTION_CLICK:
                    if (virtualId >= CELL_BASE && !popupAccessible) return false;
                    // The key was just typed by lifting the finger: TalkBack's
                    // double tap that users habitually add is a confirmation,
                    // not a second key press. Typing the key again takes
                    // another explore-and-lift (or a click after the window).
                    if (lift.swallowClick(virtualId, SystemClock.uptimeMillis())) {
                        Log.i("HyvelA11y", "lift confirmation");
                        sendVirtualEvent(virtualId, AccessibilityEvent.TYPE_VIEW_CLICKED);
                        return true;
                    }
                    activate(virtualId);
                    return true;
                case ACTION_ALTERNATIVES:
                    host.session("open_alternatives", "key", virtualId);
                    if (menuCellCount() > 0) performAction(CELL_BASE + Math.max(0, popupSelected),
                            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
                    return true;
                case ACTION_HOLD:
                    host.session("activate_hold", "key", virtualId);
                    return true;
                case AccessibilityNodeInfo.ACTION_DISMISS:
                    host.session("close_alternatives");
                    return true;
                case AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS:
                case AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS:
                    boolean focus = action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS;
                    if ((a11yFocused == virtualId) == focus) return false;
                    a11yFocused = focus ? virtualId : Integer.MIN_VALUE;
                    invalidate();
                    invalidatePopupHost();
                    sendVirtualEvent(virtualId, focus ? AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED
                            : AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                    return true;
                default:
                    return false;
            }
        }

        @Override
        public java.util.List<AccessibilityNodeInfo> findAccessibilityNodeInfosByText(String text, int virtualId) {
            java.util.List<AccessibilityNodeInfo> out = new java.util.ArrayList<>();
            String needle = text.toLowerCase();
            for (int i = 0; i < ids.length; i++) {
                if (keys[i].spoken().toLowerCase().contains(needle)) out.add(createAccessibilityNodeInfo(ids[i]));
            }
            for (int i = 0; i < menuCellCount(); i++) {
                if (cellSpoken[i].toLowerCase().contains(needle)) out.add(createAccessibilityNodeInfo(CELL_BASE + i));
            }
            return out.isEmpty() ? Collections.emptyList() : out;
        }
    }
}
