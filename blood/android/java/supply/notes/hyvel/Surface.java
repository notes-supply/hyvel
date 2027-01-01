package supply.notes.hyvel;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Insets;
import android.graphics.RecordingCanvas;
import android.graphics.Rect;
import android.graphics.RenderNode;
import android.graphics.drawable.Drawable;
import android.os.Build;
import android.os.SystemClock;
import android.view.Choreographer;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityNodeProvider;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.function.ToIntFunction;

/** Shows what Blood draws, in layers that Blood says are old or have moved, and reports fingers. It decides nothing. */
final class Surface extends ViewGroup implements Choreographer.FrameCallback {
    private static final int BARS = WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout();

    private final Drawn keys;
    /** It reaches to the edges of the screen, so the phone's own bars lie over it. */
    private final boolean whole;
    private final float density = getResources().getDisplayMetrics().density;
    private final Choreographer frames = Choreographer.getInstance();
    private final Player player;
    private final Gifs gifs;
    final Reader reader;
    private final List<Layer> layers = new ArrayList<>();
    private final List<Room> rooms = new ArrayList<>();
    /** What Blood says of all layers, and the marks of one. */
    private final ByteBuffer list = room(1 << 14);
    private ByteBuffer marks = room(1 << 16);
    private Insets bars = Insets.NONE;
    /** The height that the window didn't have when it was last asked for. */
    private int missed;
    private boolean asked, moving, changed;
    /** What the last frame was for (`Doing`), and at what rate something in it wants to move. */
    private int doing;
    private float rate, asks = REQUESTED_FRAME_RATE_CATEGORY_DEFAULT;
    private final View pulse;
    private int spotX, spotY;

    /** `gifs` may be null: then there are no pictures. */
    Surface(Context c, Drawn keys, boolean whole, Gifs gifs) {
        super(c);
        this.gifs = gifs;
        player = new Player(gifs);
        this.keys = keys;
        this.whole = whole;
        keys.surface = this;
        reader = new Reader(this, keys);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        addView(pulse = new View(c));
    }

    static ByteBuffer room(int bytes) { return ByteBuffer.allocateDirect(bytes).order(ByteOrder.LITTLE_ENDIAN); }

    // The bars are asked for while measuring: padding set later loses a race with the window's new size after a fold.

    @Override public WindowInsets onApplyWindowInsets(WindowInsets insets) {
        requestLayout();
        return insets;
    }

    @Override protected void onMeasure(int width, int height) {
        int w = MeasureSpec.getSize(width), h = MeasureSpec.getMode(height) == MeasureSpec.UNSPECIFIED ? Integer.MAX_VALUE : MeasureSpec.getSize(height);
        if (whole) {
            WindowInsets now = getRootWindowInsets();
            if (now != null) bars = now.getInsets(BARS);
            var screen = getContext().getSystemService(WindowManager.class).getMaximumWindowMetrics();
            h = screen.getBounds().height() - screen.getWindowInsets().getInsetsIgnoringVisibility(BARS).top;
        }
        float tall = Core.fit(keys.core, (w - bars.left - bars.right) / density, (h - bars.bottom) / density);
        setMeasuredDimension(w, Math.round(tall * density) + bars.bottom);
    }

    // Frames.

    /** One part of the screen. Android keeps what was drawn here, so that moving it costs nothing, and only what changed is drawn again. */
    private final class Layer {
        private final RenderNode node = new RenderNode("layer");
        private final ToIntFunction<ByteBuffer> made;
        private int left, top;

        Layer(int number) { made = out -> Core.marks(keys.core, number, out); }

        /** Takes its place from Blood's list, and is drawn again if that says so. True if it looks different now. */
        boolean place(boolean old, int right, int down, float much) {
            float x = f(), y = f(), w = f(), h = f();
            left = (int) Math.floor(x) + bars.left;
            top = (int) Math.floor(y);
            boolean moves = node.setPosition(left, top, (int) Math.ceil(x + w) + bars.left, (int) Math.ceil(y + h)) | node.setTranslationX(right) | node.setTranslationY(down) | node.setAlpha(much);
            if (old || !node.hasDisplayList()) record();
            return moves || old;
        }

        private void record() {
            play(node.beginRecording());
            node.endRecording();
        }

        private void play(Canvas c) {
            marks = Core.all(marks, made);
            c.translate(bars.left - left, -top);
            c.scale(density, density);
            player.play(c, marks);
        }

        void draw(Canvas on) {
            if (on instanceof RecordingCanvas c) {
                // Android throws them all away when the keyboard is hidden.
                if (!node.hasDisplayList()) record();
                c.drawRenderNode(node);
                return;
            }
            if (node.getAlpha() == 1) on.save(); else on.saveLayerAlpha(null, Math.round(255 * node.getAlpha()));
            on.translate(left + node.getTranslationX(), top + node.getTranslationY());
            on.clipRect(0, 0, node.getWidth(), node.getHeight());
            play(on);
            on.restore();
        }
    }

    private final class Room {
        private final RenderNode room = new RenderNode("room"), inside = new RenderNode("inside");
        private final int[] was = new int[8];
        private int first, count, edge = -1;
        private boolean cut;

        int place(int n, int all) {
            int from = list.position() + 4;
            boolean moves = edge != bars.left;
            for (int i = 0; i < was.length; i++) {
                int now = list.getInt(from + 4 * i);
                if (now != was[i] && i > 0) moves = true;
                was[i] = now;
            }
            float much = Float.intBitsToFloat(was[1]);
            // Whole pixels: words between two would shimmer as they move.
            int right = Math.round(at(2)), down = Math.round(at(3)), end = n;
            if (moves) {
                edge = bars.left;
                cut = at(6) >= 0;
                int left = cut ? Math.round(at(4)) + edge : 0, top = cut ? Math.round(at(5)) : 0;
                room.setPosition(left, top, cut ? Math.round(at(4) + at(6)) + edge : 0, cut ? Math.round(at(5) + at(7)) : 0);
                room.setClipToBounds(cut);
                room.setAlpha(cut ? much : 1);
                inside.setClipToBounds(false);
                inside.setTranslationX(cut ? right - left : 0);
                inside.setTranslationY(cut ? down - top : 0);
            }
            do {
                boolean old = (list.getInt() & 1) == 1;
                list.position(list.position() + 32);
                moves |= layers.get(end++).place(old, cut ? 0 : right, cut ? 0 : down, cut ? 1 : much);
            } while (end < all && (list.getInt(list.position()) & 2) == 2);
            if (first != n || count != end - n || !room.hasDisplayList()) {
                first = n;
                count = end - n;
                record();
                moves = true;
            }
            if (moves) {
                changed = true;
                rate = Math.max(rate, Float.intBitsToFloat(was[0]));
                Layer one = layers.get(n);
                spotX = cut ? room.getLeft() + room.getWidth() / 2 : one.left + right + one.node.getWidth() / 2;
                spotY = cut ? room.getTop() + room.getHeight() / 2 : one.top + down + one.node.getHeight() / 2;
            }
            return end;
        }

        private float at(int i) { return Float.intBitsToFloat(was[i]) * density; }

        private void record() {
            RecordingCanvas c = inside.beginRecording();
            for (int i = first; i < first + count; i++) layers.get(i).draw(c);
            inside.endRecording();
            room.beginRecording().drawRenderNode(inside);
            room.endRecording();
        }

        void draw(Canvas on) {
            if (on instanceof RecordingCanvas c) {
                if (!room.hasDisplayList()) record();
                c.drawRenderNode(room);
                return;
            }
            float much = room.getAlpha();
            if (much == 1) on.save(); else on.saveLayerAlpha(null, Math.round(255 * much));
            if (cut) on.clipRect(room.getLeft(), room.getTop(), room.getRight(), room.getBottom());
            on.translate(room.getLeft() + inside.getTranslationX(), room.getTop() + inside.getTranslationY());
            for (int i = first; i < first + count; i++) layers.get(i).draw(on);
            on.restore();
        }
    }

    private float f() { return list.getFloat() * density; }

    /** All of them. Once this has run, Android has them, and nothing here is drawn again: they change and move by themselves. */
    @Override protected void dispatchDraw(Canvas c) {
        for (Room r : rooms) r.draw(c);
        super.dispatchDraw(c);
    }

    /**
     * Has Android show what changed. That takes a view that is to be drawn again, and Android then draws all that is under or
     * over it: so this is one of a single pixel, with nothing on it. It stands in what changed, because Android draws the whole box
     * around that and all else that is new.
     */
    private void beat() {
        // To Android a number is film: it fits the screen to that, and may leave out what it does for a finger. So this never asks for one.
        asks = rate == 0 ? REQUESTED_FRAME_RATE_CATEGORY_DEFAULT : rate >= FAST ? REQUESTED_FRAME_RATE_CATEGORY_HIGH : REQUESTED_FRAME_RATE_CATEGORY_NORMAL;
        if (Build.VERSION.SDK_INT >= 35) pulse.setRequestedFrameRate(asks);
        pulse.setTranslationX(spotX);
        pulse.setTranslationY(spotY);
        pulse.invalidate();
    }

    /** `paint.FAST`: as many frames as there are. */
    private static final float FAST = 120;

    /** Something may look different: draws in the next frame. */
    void ask() {
        if (asked || !isShown()) return;
        asked = true;
        frames.postFrameCallback(this);
    }

    @Override public void doFrame(long began) {
        if (!asked) return;
        frame(began / 1_000_000);
        // The keyboard to try in the settings isn't measured.
        if (whole) Times.frame(began, doing, asks);
    }

    /** With another size everything is drawn before it is seen. */
    @Override protected void onLayout(boolean changed, int l, int t, int r, int b) {
        pulse.layout(0, 0, 1, 1);
        frame(SystemClock.uptimeMillis());
        invalidate();
        // The room for the phone's buttons can change while Android opens the window. Then it measures again, but leaves the
        // window as it was, and the buttons lie on the keys. It has to be asked again, and once is enough.
        int high = b - t;
        if (!whole || getRootView().getHeight() == high) missed = 0;
        else if (missed != high) { missed = high; post(this::requestLayout); }
    }

    private void frame(long ms) {
        // After a fold there is another surface. What is old by now is for that one to draw.
        if (keys.surface != this) return;
        long began = Times.begin();
        // This may ask for the frame that is being made.
        asked = true;
        keys.tick(ms);
        asked = false;
        Times.busy(Times.DRAWS);
        Core.draw(keys.core, ms, list);
        Times.busy(Times.PAINTS);
        list.position(0);
        doing = list.getInt();
        int count = list.getInt();
        while (layers.size() < count) layers.add(new Layer(layers.size()));
        changed = false;
        rate = 0;
        int used = 0;
        for (int i = 0; i < count; used++) {
            if (used == rooms.size()) { rooms.add(new Room()); invalidate(); }
            i = rooms.get(used).place(i, count);
        }
        if (used < rooms.size()) { rooms.subList(used, rooms.size()).clear(); invalidate(); }
        if (changed) beat();
        Times.busy(Times.ELSE);
        // What moves asks for its next frame while it is drawn, or just before.
        keys.obey();
        if (keys.due) ask();
        if (whole) Times.add(Times.FRAME, Times.done("a frame", began));
    }

    /** What nobody sees stops moving. */
    @Override public void onVisibilityAggregated(boolean seen) {
        super.onVisibilityAggregated(seen);
        if (keys.surface != this) return;
        if (whole) Times.seen(seen);
        keys.seen(seen);
    }

    // Fingers.

    /** A finger is in the middle of a word. */
    boolean swipes() { return moving && doing == Times.SWIPING; }

    /** They are all for Blood, and none for the layers. */
    @Override public boolean onInterceptTouchEvent(MotionEvent e) { return true; }

    @Override public boolean onTouchEvent(MotionEvent e) {
        long began = Times.begin();
        int action = e.getActionMasked(), at = e.getActionIndex(), n = e.getPointerCount();
        boolean lifts = action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_POINTER_UP, key = false;
        if (whole) Times.touched();
        moving = action == MotionEvent.ACTION_MOVE;
        if (whole && moving) Times.moved(began);
        if (!moving) keys.read();
        if (action == MotionEvent.ACTION_CANCEL) finger(e, at, 3);
        else {
            // Every point there was, and what the other fingers did before this one lands or lifts.
            for (int h = 0; h < e.getHistorySize(); h++) for (int i = 0; i < n; i++) {
                feel(e, i, h);
                finger(e.getPointerId(i), 1, e.getHistoricalX(i, h), e.getHistoricalY(i, h), e.getHistoricalEventTime(h));
            }
            for (int i = 0; i < n; i++) if (action == MotionEvent.ACTION_MOVE || i != at) finger(e, i, 1);
            if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_POINTER_DOWN) finger(e, at, 0);
            else if (lifts) key = finger(e, at, 2);
        }
        keys.obey();
        if (!whole) return true;
        int what = moving ? Times.MOVE : !lifts ? Times.TOUCH : !key ? Times.BUTTON : doing == Times.SWIPING ? Times.WORD : Times.KEY;
        long took = Times.done(what == Times.MOVE ? "a finger's move" : what == Times.TOUCH ? "a finger landing" : what == Times.BUTTON ? "a button" : what == Times.WORD ? "a swiped word" : "a key", began);
        Times.add(Times.TOUCH, took);
        if (what != Times.TOUCH) Times.add(what, took);
        if (what == Times.KEY) Times.typed();
        Times.add(Times.WAIT, (SystemClock.uptimeMillis() - e.getEventTime()) * 1_000_000);
        return true;
    }

    private boolean finger(MotionEvent e, int i, int phase) { feel(e, i, -1); return finger(e.getPointerId(i), phase, e.getX(i), e.getY(i), e.getEventTime()); }

    private boolean finger(int id, int phase, float x, float y, long ms) {
        int was = Times.busy(Times.READS);
        boolean key = keys.touch(id, phase, (x - bars.left) / density, y / density, ms);
        Times.busy(was);
        return key;
    }

    static final int[] AXES = {MotionEvent.AXIS_PRESSURE, MotionEvent.AXIS_SIZE, MotionEvent.AXIS_TOUCH_MAJOR, MotionEvent.AXIS_TOUCH_MINOR, MotionEvent.AXIS_TOOL_MAJOR, MotionEvent.AXIS_TOOL_MINOR, MotionEvent.AXIS_ORIENTATION};
    private final float[] how = new float[3 + AXES.length];

    /** How it touches, for the typing log and only while that wants to know: point `h` of those that came late, or the last. */
    private void feel(MotionEvent e, int i, int h) {
        if (!keys.feels) return;
        int was = Times.busy(Times.LOGS);
        InputDevice d = e.getDevice();
        how[0] = e.getDeviceId();
        how[1] = e.getToolType(i);
        how[2] = h < 0 ? 0 : 1;
        for (int a = 0; a < AXES.length; a++) how[3 + a] = d == null || d.getMotionRange(AXES[a], e.getSource()) == null ? Float.NaN : h < 0 ? e.getAxisValue(AXES[a], i) : e.getHistoricalAxisValue(AXES[a], i, h);
        Core.feel(keys.core, how);
        Times.busy(was);
    }

    @Override public boolean onGenericMotionEvent(MotionEvent e) {
        if (e.getAction() != MotionEvent.ACTION_SCROLL) return super.onGenericMotionEvent(e);
        float down = -e.getAxisValue(MotionEvent.AXIS_VSCROLL) * ViewConfiguration.get(getContext()).getScaledVerticalScrollFactor();
        return keys.wheel((e.getX() - bars.left) / density, e.getY() / density, down / density) || super.onGenericMotionEvent(e);
    }

    /** A picture that moves has its next frame. */
    @Override protected boolean verifyDrawable(Drawable d) { return gifs != null && gifs.has(d) || super.verifyDrawable(d); }

    // For a screen reader.

    Rect pixels(float x, float y, float w, float h) {
        return new Rect(Math.round(x * density) + bars.left, Math.round(y * density), Math.round((x + w) * density) + bars.left, Math.round((y + h) * density));
    }

    @Override public AccessibilityNodeProvider getAccessibilityNodeProvider() { return reader; }

    @Override public boolean dispatchHoverEvent(MotionEvent e) {
        Boolean taken = reader.hover(e);
        return taken == null ? super.dispatchHoverEvent(e) : taken;
    }

    /** A length and that many UTF-8 bytes, padded to a whole word. */
    static String text(ByteBuffer from) {
        int n = from.getInt();
        if (n == 0) return "";
        byte[] bytes = new byte[n];
        from.get(bytes);
        from.position(from.position() + 3 & ~3);
        return new String(bytes, StandardCharsets.UTF_8);
    }
}
