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

/** Shows a screen reader the list that Blood makes of what it draws. Lifting the finger that explores presses the key it is on. */
final class Reader extends AccessibilityNodeProvider {
    /** What something is, in the order of `screen.Role`, and what Android calls that. */
    enum Role {
        Button("Button"), Heading("TextView"), Switch("Switch"), Radio("RadioButton"), Check("CheckBox"), Slider("SeekBar"), Field("EditText"), Words("TextView"), Progress("ProgressBar");
        final String view;
        Role(String view) { this.view = "android.widget." + view; }
        boolean checks() { return this == Switch || this == Radio || this == Check; }
        boolean reads() { return this == Heading || this == Words || this == Progress; }
    }

    private static final Role[] ROLES = Role.values();

    /** Something with a name, in pixels of the view. `Screen.reader` and `hyvel_nodes` say what is in `how`. */
    record Node(int id, Rect at, int how, String name, String also) {
        Role role() { return ROLES[how & 15]; }
        boolean on() { return (how & 16) != 0; }
        boolean fixed() { return (how & 32) == 0; }
        /** It hasn't scrolled away. */
        boolean seen() { return (how & 64) != 0; }
        /** It speaks up when it changes. */
        boolean news() { return (how & 128) != 0; }
        /** Lifting off it types it. Anything else wants a double tap, or exploring would press buttons. */
        boolean key() { return (how & 256) != 0; }
        boolean inMenu() { return (how & 512) != 0; }
        /** What holding it does, and what a slider or a field has now. */
        String more() { return (how & 1024) != 0 ? also : ""; }
        String state() { return (how & 1024) == 0 ? also : ""; }
        String view() { return key() ? "android.inputmethodservice.Keyboard$Key" : role().view; }
    }

    private static final int NONE = Integer.MIN_VALUE, HOLD = android.R.id.custom;
    /** Many tap twice after lifting, to confirm it. That isn't meant to press it again. */
    private static final long CONFIRMS = 2000;

    private final Surface view;
    private final Drawn keys;
    private final AccessibilityManager manager;
    private ByteBuffer room;
    private int focused = NONE, hovered = NONE, lifted = NONE;
    private long liftedAt;
    /** What the screen reader was last told there is. */
    private List<Node> told = List.of();

    Reader(Surface view, Drawn keys) {
        this.view = view;
        this.keys = keys;
        manager = view.getContext().getSystemService(AccessibilityManager.class);
    }

    /** Another field, or no keyboard: what was lifted off means nothing any more. */
    void forget() { hovered = lifted = NONE; }

    boolean listens() { return manager != null && manager.isEnabled() && view.isAttachedToWindow(); }

    List<Node> all() {
        room = Core.all(room == null ? Surface.room(1 << 14) : room, out -> Core.nodes(keys.core, SystemClock.uptimeMillis(), out));
        List<Node> all = new ArrayList<>();
        while (room.hasRemaining()) {
            Rect at = view.pixels(room.getFloat(), room.getFloat(), room.getFloat(), room.getFloat());
            all.add(new Node(room.getInt(), at, room.getInt(), Surface.text(room), Surface.text(room)));
        }
        return all;
    }

    private static Node find(List<Node> all, int id) {
        for (Node n : all) if (n.id == id) return n;
        return null;
    }

    /** The one on top: what covers another comes after it. */
    private int at(float x, float y) {
        int found = NONE;
        for (Node n : all()) if (n.seen() && n.at.contains((int) x, (int) y)) found = n.id;
        return found;
    }

    /** Something was drawn. A screen reader keeps what it was told until it hears that it changed: at once, but not of every frame. */
    void changed() {
        if (waits) return;
        long since = SystemClock.uptimeMillis() - toldAt;
        if (since >= APART || told.isEmpty()) tell(); else waits = view.postDelayed(later, APART - since);
    }

    private static final long APART = 200;
    private final Runnable later = this::tell;
    private boolean waits;
    private long toldAt = -APART;

    private void tell() {
        waits = false;
        toldAt = SystemClock.uptimeMillis();
        List<Node> now = listens() ? all() : List.of();
        if (now.equals(told)) return;
        // It may only have moved.
        for (Node n : now) if (n.news() && n.seen() && !told.isEmpty()) {
            Node was = find(told, n.id);
            if (was == null || !was.name.equals(n.name)) view.announceForAccessibility(n.name);
        }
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
        e.setClassName(n.view());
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
        keys.press(id, hold);
        send(id, AccessibilityEvent.TYPE_VIEW_CLICKED);
    }

    @Override public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
        List<Node> all = all();
        if (id == HOST_VIEW_ID) {
            AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(view);
            view.onInitializeAccessibilityNodeInfo(info);
            for (Node n : all) if (n.seen()) info.addChild(view, n.id);
            info.setContentDescription(keys.name());
            info.setScrollable(true);
            info.addAction(AccessibilityAction.ACTION_SCROLL_FORWARD);
            info.addAction(AccessibilityAction.ACTION_SCROLL_BACKWARD);
            return info;
        }
        Node n = find(all, id);
        if (n == null) return null;
        AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
        info.setPackageName(view.getContext().getPackageName());
        info.setClassName(n.view());
        info.setSource(view, id);
        info.setParent(view);
        info.setContentDescription(n.name);
        info.setBoundsInParent(n.at);
        int[] on = new int[2];
        view.getLocationOnScreen(on);
        Rect screen = new Rect(n.at);
        screen.offset(on[0], on[1]);
        info.setBoundsInScreen(screen);
        info.setVisibleToUser(n.seen());
        info.setHeading(n.role() == Role.Heading);
        if (n.role().checks()) { info.setCheckable(true); info.setChecked(n.on()); }
        if (!n.state().isEmpty()) if (n.role() == Role.Field) info.setText(n.state()); else info.setStateDescription(n.state());
        if (n.role() == Role.Slider) { info.addAction(AccessibilityAction.ACTION_SCROLL_FORWARD); info.addAction(AccessibilityAction.ACTION_SCROLL_BACKWARD); }
        info.setEnabled(n.role().reads() || n.role() == Role.Button && n.key() || !n.fixed() || n.inMenu());
        info.setFocusable(true);
        info.setSelected(n.on());
        boolean presses = !n.fixed() && !n.role().reads();
        info.setClickable(presses);
        if (presses) info.addAction(AccessibilityAction.ACTION_CLICK);
        if (n.inMenu()) info.addAction(AccessibilityAction.ACTION_DISMISS);
        if (!n.more().isEmpty()) info.addAction(new AccessibilityAction(HOLD, n.more()));
        info.setAccessibilityFocused(id == focused);
        info.addAction(id == focused ? AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS : AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS);
        return info;
    }

    /** The node that the reader is on, or less than 0. */
    int focused() { return focused; }

    @Override public boolean performAction(int id, int action, Bundle with) {
        if (action == AccessibilityAction.ACTION_SCROLL_FORWARD.getId() || action == AccessibilityAction.ACTION_SCROLL_BACKWARD.getId()) {
            Node on = id == HOST_VIEW_ID ? null : find(all(), id);
            keys.leaf(on != null && on.role() == Role.Slider ? id : NONE, action == AccessibilityAction.ACTION_SCROLL_FORWARD.getId());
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
            case AccessibilityNodeInfo.ACTION_DISMISS -> keys.back();
            case AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                boolean on = action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS;
                if (focused == id == on) return false;
                focused = on ? id : NONE;
                keys.look(on ? id : -1);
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
