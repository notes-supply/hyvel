package supply.notes.hyvel;

import android.graphics.Rect;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.MotionEvent;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction;
import android.view.accessibility.AccessibilityNodeProvider;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;

/** Shows a screen reader the list that Blood makes of the keyboard. Lifting the finger that explores presses what it is on. */
final class Reader extends AccessibilityNodeProvider {
    /** `more` is what holding it does. In pixels of the view. */
    record Node(int id, Rect at, int flags, String name, String more) {
        boolean fixed() { return (flags & 1) != 0; }
        boolean on() { return (flags & 2) != 0; }
        /** Lifting off it types it. Anything else wants a double tap, or exploring would press buttons. */
        boolean key() { return (flags & 4) != 0; }
        boolean inMenu() { return (flags & 8) != 0; }
    }

    private static final int NONE = Integer.MIN_VALUE, HOLD = android.R.id.custom;
    private static final String KEY = "android.inputmethodservice.Keyboard$Key", BUTTON = "android.widget.Button";
    /** Many tap twice after lifting, to confirm it. That isn't meant to press it again. */
    private static final long CONFIRMS = 2000;

    private final Surface view;
    private final Keys keys;
    private final AccessibilityManager manager;
    private ByteBuffer room = Surface.room(1 << 14);
    private int focused = NONE, hovered = NONE, lifted = NONE;
    private long liftedAt;
    /** What the screen reader was last told there is. */
    private List<Node> told = List.of();

    Reader(Surface view, Keys keys) {
        this.view = view;
        this.keys = keys;
        manager = view.getContext().getSystemService(AccessibilityManager.class);
    }

    /** Another field, or no keyboard: what was lifted off means nothing any more. */
    void forget() { hovered = lifted = NONE; }

    boolean listens() { return manager != null && manager.isEnabled() && view.isAttachedToWindow(); }

    List<Node> all() {
        long now = SystemClock.uptimeMillis();
        int n = Core.nodes(keys.core, now, room);
        if (n > room.capacity()) {
            room = Surface.room(2 * n);
            n = Core.nodes(keys.core, now, room);
        }
        List<Node> out = new ArrayList<>();
        for (room.position(0); room.position() < n; ) {
            float x = room.getFloat(), y = room.getFloat(), w = room.getFloat(), h = room.getFloat();
            int id = room.getInt(), flags = room.getInt();
            String name = Surface.text(room);
            room.position(room.position() + 8);
            out.add(new Node(id, view.pixels(x, y, w, h), flags, name, Surface.text(room)));
        }
        return out;
    }

    private static Node find(List<Node> all, int id) {
        for (Node n : all) if (n.id == id) return n;
        return null;
    }

    /** The one on top: what covers another comes after it. */
    private int at(float x, float y) {
        int found = NONE;
        for (Node n : all()) if (n.at.contains((int) x, (int) y)) found = n.id;
        return found;
    }

    /** Something was drawn. A screen reader keeps what it was told until it hears that it changed. */
    void changed() {
        List<Node> now = listens() ? all() : List.of();
        if (now.equals(told)) return;
        told = now;
        // The last one may have been turned off since, and Android allows no event for nobody.
        if (!listens()) return;
        AccessibilityEvent e = new AccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
        e.setContentChangeTypes(AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE);
        e.setSource(view);
        view.getParent().requestSendAccessibilityEvent(view, e);
    }

    private void send(int id, int type) {
        Node n = listens() ? find(all(), id) : null;
        if (n == null) return;
        AccessibilityEvent e = new AccessibilityEvent(type);
        e.setPackageName(view.getContext().getPackageName());
        e.setClassName(n.key() ? KEY : BUTTON);
        e.setSource(view, id);
        e.setContentDescription(n.name);
        e.setEnabled(true);
        view.getParent().requestSendAccessibilityEvent(view, e);
    }

    /** Only while someone explores by touch, so a mouse can never type by hovering. Null: not for us. */
    Boolean hover(MotionEvent e) {
        if (manager == null || !manager.isTouchExplorationEnabled()) return null;
        int action = e.getActionMasked(), now = at(e.getX(), e.getY());
        if (action == MotionEvent.ACTION_HOVER_ENTER || action == MotionEvent.ACTION_HOVER_MOVE) {
            if (now == hovered) return true;
            int old = hovered;
            hovered = now;
            send(now, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER);
            send(old, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT);
        } else if (action == MotionEvent.ACTION_HOVER_EXIT) {
            int id = hovered;
            hovered = NONE;
            send(id, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT);
            Node n = id == now ? find(all(), id) : null;
            if (n != null && n.key() && !n.fixed()) {
                lifted = id;
                liftedAt = SystemClock.uptimeMillis();
                press(id, false);
            }
        }
        return true;
    }

    private void press(int id, boolean hold) {
        keys.tell(Core.PRESS, id, hold ? 1 : 0, "");
        send(id, AccessibilityEvent.TYPE_VIEW_CLICKED);
    }

    @Override public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
        List<Node> all = all();
        if (id == HOST_VIEW_ID) {
            AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(view);
            view.onInitializeAccessibilityNodeInfo(info);
            for (Node n : all) info.addChild(view, n.id);
            info.setContentDescription("Hyvel keyboard");
            info.addAction(AccessibilityAction.ACTION_SCROLL_FORWARD);
            info.addAction(AccessibilityAction.ACTION_SCROLL_BACKWARD);
            return info;
        }
        Node n = find(all, id);
        if (n == null) return null;
        AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
        info.setPackageName(view.getContext().getPackageName());
        info.setClassName(n.key() ? KEY : BUTTON);
        info.setSource(view, id);
        info.setParent(view);
        info.setContentDescription(n.name);
        info.setBoundsInParent(n.at);
        int[] on = new int[2];
        view.getLocationOnScreen(on);
        Rect screen = new Rect(n.at);
        screen.offset(on[0], on[1]);
        info.setBoundsInScreen(screen);
        info.setVisibleToUser(true);
        info.setEnabled(true);
        info.setFocusable(true);
        info.setSelected(n.on());
        info.setClickable(!n.fixed());
        if (!n.fixed()) info.addAction(AccessibilityAction.ACTION_CLICK);
        if (n.inMenu()) info.addAction(AccessibilityAction.ACTION_DISMISS);
        if (!n.more.isEmpty()) info.addAction(new AccessibilityAction(HOLD, n.more));
        info.setAccessibilityFocused(id == focused);
        info.addAction(id == focused ? AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS : AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS);
        return info;
    }

    @Override public boolean performAction(int id, int action, Bundle with) {
        if (action == AccessibilityAction.ACTION_SCROLL_FORWARD.getId() || action == AccessibilityAction.ACTION_SCROLL_BACKWARD.getId()) {
            keys.tell(Core.PAGE, action == AccessibilityAction.ACTION_SCROLL_FORWARD.getId() ? 1 : 0, 0, "");
            return true;
        }
        if (id == HOST_VIEW_ID) return view.performAccessibilityAction(action, with);
        Node n = find(all(), id);
        if (n == null) return false;
        switch (action) {
            case AccessibilityNodeInfo.ACTION_CLICK -> {
                if (n.fixed()) return false;
                boolean confirms = id == lifted && SystemClock.uptimeMillis() - liftedAt < CONFIRMS;
                lifted = NONE;
                if (confirms) send(id, AccessibilityEvent.TYPE_VIEW_CLICKED); else press(id, false);
            }
            case HOLD -> {
                press(id, true);
                // On into the menu, if it opened one.
                Node first = null;
                for (Node c : all()) if (c.inMenu() && !c.fixed() && (first == null || c.on() && !first.on())) first = c;
                if (first != null) performAction(first.id, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
            }
            case AccessibilityNodeInfo.ACTION_DISMISS -> keys.tell(Core.BACK, 0, 0, "");
            case AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                boolean on = action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS;
                if (focused == id == on) return false;
                focused = on ? id : NONE;
                keys.tell(Core.FOCUS, on ? id : -1, 0, "");
                send(id, on ? AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED : AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
            }
            default -> { return false; }
        }
        return true;
    }

    @Override public List<AccessibilityNodeInfo> findAccessibilityNodeInfosByText(String text, int id) {
        List<AccessibilityNodeInfo> out = new ArrayList<>();
        for (Node n : all()) if (n.name.toLowerCase().contains(text.toLowerCase())) out.add(createAccessibilityNodeInfo(n.id));
        return out;
    }
}
