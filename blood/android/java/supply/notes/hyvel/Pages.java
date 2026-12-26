package supply.notes.hyvel;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Rect;
import android.os.SystemClock;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** The settings app as Blood draws it (`screen`), and the one field that a person writes in, which is Android's own. */
final class Pages extends Drawn {
    /** What `screen/wire.blood` calls these. */
    private static final int FIT = 60, MEASURED = 61, WROTE = 62, DONE = 63, KEY = 64, PRESS = 65, LEAF = 66, ANOTHER = 67, WHEEL = 68;

    /** What Blood says of the page besides what it draws: `Screen.stage`. */
    record Stage(int due, int page, boolean dark, boolean back, boolean keys, boolean real, int words, int quiet, int control, int card, String sample, String title, Field field) {
        static Stage read(ByteBuffer from) {
            from.position(0);
            int due = from.getInt(), page = from.getInt();
            boolean dark = from.getInt() == 1, back = from.getInt() == 1, keys = from.getInt() == 1, real = from.getInt() == 1, sample = from.getInt() == 1;
            int words = from.getInt(), quiet = from.getInt(), control = from.getInt(), card = from.getInt();
            String text = Surface.text(from), title = Surface.text(from);
            return new Stage(due, page, dark, back, keys, real, words, quiet, control, card, sample ? text : null, title, from.getInt() == 1 ? Field.read(from) : null);
        }
    }

    /** Where a field is and what it has: `top` and `bottom` are where the page can be seen, in dp. */
    record Field(String id, float x, float y, float w, float h, float top, float bottom, float size, int writes, boolean whole, String value, String hint, String name) {
        static Field read(ByteBuffer from) {
            return new Field(Surface.text(from), from.getFloat(), from.getFloat(), from.getFloat(), from.getFloat(), from.getFloat(), from.getFloat(), from.getFloat(), from.getInt(), from.getInt() == 1,
                    Surface.text(from), Surface.text(from), Surface.text(from));
        }
    }

    interface Asked { void shown(Stage now); }

    private final Context c;
    private final FrameLayout over;
    private final Runnable obeys;
    private final Asked asked;
    private final Player measures = new Player(null);
    private final float density;
    private ByteBuffer room = Surface.room(1 << 14);
    /** The keyboard to try, or 0. */
    long trial;
    Stage stage;

    /** `over` holds the surface, and the field that is written in. */
    Pages(Context c, long app, FrameLayout over, Runnable obeys, Asked asked) {
        this.c = c;
        this.over = over;
        this.obeys = obeys;
        this.asked = asked;
        core = app;
        density = c.getResources().getDisplayMetrics().density;
        over.addView(new Surface(c, this, false, null), -1, -1);
        surface.setFocusable(true);
        surface.setFocusableInTouchMode(true);
        surface.setDefaultFocusHighlightEnabled(false);
        Core.told(core, ANOTHER, 0, NOTHING);
    }

    private void tell(int what, long n, byte[] text) { Core.told(core, what, n, text); changed(); }

    /** The window in dp, and what bars and keys cover of it. */
    void fit(float... dp) {
        ByteBuffer all = Surface.room(28);
        for (float v : dp) all.putFloat(v);
        // How large 16 sp are here: larger text grows less, the larger it is.
        all.putFloat(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 16, c.getResources().getDisplayMetrics()) / density / 16);
        byte[] bytes = new byte[28];
        all.position(0);
        all.get(bytes);
        tell(FIT, android.animation.ValueAnimator.areAnimatorsEnabled() ? 0 : 1, bytes);
    }

    /** Something may be different: does what Blood asks, and has it drawn. */
    void changed() {
        obeys.run();
        look();
        surface.ask();
        surface.reader.changed();
    }

    /** Blood lays words out by what this phone's own letters take. Another round may ask for the letters of a word that is too long. */
    private void measure() {
        for (int round = 0; round < 4; round++) {
            int n = Core.words(core, room);
            if (n == 0) return;
            if (n > room.capacity()) { room = Surface.room(2 * n); Core.words(core, room); }
            byte[] text = new byte[n];
            room.position(0);
            room.get(text);
            String[] all = new String(text, StandardCharsets.UTF_8).split("\n");
            ByteBuffer wide = Surface.room(4 * all.length);
            for (String one : all) {
                int cut = one.indexOf(' ');
                wide.putFloat(measures.measure(Integer.parseInt(one.substring(0, cut)), one.substring(cut + 1)));
            }
            byte[] out = new byte[4 * all.length];
            wide.position(0);
            wide.get(out);
            Core.told(core, MEASURED, 0, out);
        }
    }

    /** Reads what there is to know besides the picture, and puts the field where it is now. */
    void look() {
        measure();
        long now = SystemClock.uptimeMillis();
        int n = Core.stage(core, trial, now, room);
        if (n > room.capacity()) { room = Surface.room(2 * n); Core.stage(core, trial, now, room); }
        stage = Stage.read(room);
        write(stage.field());
        asked.shown(stage);
    }

    // What a surface wants.

    @Override float fit(float width, float height) { return height; }
    @Override int draw(long ms, ByteBuffer out) { return Core.painted(core, ms, out); }
    @Override int marks(int layer, ByteBuffer out) { return Core.strokes(core, layer, out); }
    @Override boolean touch(int finger, int phase, float x, float y, long ms) { Core.felt(core, finger, phase, x, y, ms); surface.ask(); return false; }
    @Override void tick(long ms) { due = false; }

    /** After a finger moved, or a frame was drawn. */
    @Override void obey() {
        obeys.run();
        look();
        surface.removeCallbacks(again);
        // The surface asks for the next frame when that is due.
        if (stage.due() == 0) due = true; else if (stage.due() > 0) surface.postDelayed(again, stage.due());
        surface.reader.changed();
    }
    private final Runnable again = () -> surface.ask();

    @Override boolean wheel(float x, float y, float down) {
        ByteBuffer all = Surface.room(12).putFloat(x).putFloat(y).putFloat(down);
        byte[] bytes = new byte[12];
        all.position(0);
        all.get(bytes);
        tell(WHEEL, 0, bytes);
        return true;
    }

    // A real keyboard.

    boolean key(KeyEvent e) {
        // While someone writes the keys are for that, but Tab goes on to what comes after the field.
        if (e.getAction() != KeyEvent.ACTION_DOWN || editor != null && e.getKeyCode() != KeyEvent.KEYCODE_TAB) return false;
        if (e.getKeyCode() == KeyEvent.KEYCODE_PAGE_DOWN || e.getKeyCode() == KeyEvent.KEYCODE_PAGE_UP) { leaf(-1, e.getKeyCode() == KeyEvent.KEYCODE_PAGE_DOWN); return true; }
        int way = switch (e.getKeyCode()) {
            case KeyEvent.KEYCODE_TAB -> e.isShiftPressed() ? 1 : 0;
            case KeyEvent.KEYCODE_DPAD_DOWN -> 0;
            case KeyEvent.KEYCODE_DPAD_UP -> 1;
            case KeyEvent.KEYCODE_DPAD_LEFT -> 2;
            case KeyEvent.KEYCODE_DPAD_RIGHT -> 3;
            case KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_NUMPAD_ENTER -> 4;
            default -> -1;
        };
        if (way < 0) return false;
        tell(KEY, way, NOTHING);
        return true;
    }

    private static final byte[] NOTHING = {};

    // A screen reader.

    @Override String name() { return stage == null ? "Hyvel" : stage.title(); }
    @Override void press(int id, boolean hold) { tell(PRESS, (long) id << 2, NOTHING); }
    @Override void look(int id) { if (id >= 0) tell(PRESS, (long) id << 2 | 3, NOTHING); }
    /** A slider's step, or a screenful of the pane that the reader is in. */
    @Override void leaf(int id, boolean on) { if (id < 0) tell(LEAF, (long) Math.max(surface.reader.focused(), 0) << 1 | (on ? 1 : 0), NOTHING); else tell(PRESS, (long) id << 2 | (on ? 1 : 2), NOTHING); }

    @Override List<Reader.Node> nodes(Surface on) {
        int n = Core.names(core, room);
        if (n > room.capacity()) { room = Surface.room(2 * n); n = Core.names(core, room); }
        List<Reader.Node> out = new ArrayList<>();
        for (room.position(0); room.position() < n; ) {
            float x = room.getFloat(), y = room.getFloat(), w = room.getFloat(), h = room.getFloat();
            int id = room.getInt(), how = room.getInt();
            out.add(new Reader.Node(id, on.pixels(x, y, w, h), ((how & 32) == 0 ? 1 : 0) | ((how & 16) != 0 ? 2 : 0), Surface.text(room), "",
                    Reader.Role.values()[how & 15], Surface.text(room), (how & 64) != 0, (how & 128) != 0));
        }
        return out;
    }

    // The field.

    private static final int TEXT = InputType.TYPE_CLASS_TEXT, PLAIN = TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
    /** In the order of `settings.Writes`. */
    private static final int[] WRITES = {PLAIN, TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES, TEXT | InputType.TYPE_TEXT_VARIATION_URI,
            TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD, PLAIN | InputType.TYPE_TEXT_FLAG_MULTI_LINE, InputType.TYPE_CLASS_NUMBER};

    /** What is being written in, or null, and the row it is for. */
    EditText editor;
    private String row = "";
    private boolean sets;

    private InputMethodManager keyboards() { return c.getSystemService(InputMethodManager.class); }

    private void write(Field f) {
        if (editor != null && (f == null || !f.id().equals(row))) {
            EditText old = editor;
            editor = null;
            // Another field keeps the keyboard; without one there is nothing to type in.
            if (f == null) { keyboards().hideSoftInputFromWindow(old.getWindowToken(), 0); surface.requestFocus(); }
            over.removeView(old);
        }
        if (f == null) return;
        boolean lines = f.writes() == 4;
        boolean begins = editor == null;
        if (begins) {
            row = f.id();
            EditText e = editor = new EditText(c) {
                /** Where it has scrolled out of sight a finger is for what lies there, but Android only draws less of it. */
                private boolean seen(MotionEvent at) { return getClipBounds() == null || getClipBounds().contains((int) at.getX(), (int) at.getY()); }
                @Override public boolean dispatchTouchEvent(MotionEvent at) { return (at.getActionMasked() != MotionEvent.ACTION_DOWN || seen(at)) && super.dispatchTouchEvent(at); }
                @Override protected boolean dispatchHoverEvent(MotionEvent at) { return seen(at) && super.dispatchHoverEvent(at); }
            };
            // Android saves a field's text when it closes the app: never what may be a key. Blood has it.
            e.setSaveEnabled(false);
            e.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
            e.setInputType(WRITES[f.writes()]);
            e.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | EditorInfo.IME_FLAG_NO_EXTRACT_UI | (lines ? 0 : EditorInfo.IME_ACTION_DONE));
            e.setBackground(null);
            e.setPadding(0, 0, 0, 0);
            e.setGravity(lines ? Gravity.TOP | Gravity.START : Gravity.CENTER_VERTICAL | Gravity.START);
            e.setHint(f.hint());
            e.setContentDescription(f.name());
            e.addTextChangedListener(new TextWatcher() {
                @Override public void beforeTextChanged(CharSequence s, int at, int n, int now) {}
                @Override public void onTextChanged(CharSequence s, int at, int n, int now) {}
                @Override public void afterTextChanged(Editable s) { if (!sets && editor == e) tell(WROTE, 0, s.toString().getBytes(StandardCharsets.UTF_8)); }
            });
            e.setOnEditorActionListener((v, what, key) -> { if (!lines && editor == e) tell(DONE, 0, NOTHING); return !lines; });
            over.addView(e);
        }
        EditText e = editor;
        int left = px(f.x()), top = px(f.y()) + (lines ? px(13) : 0), wide = px(f.w()), high = px(f.h()) - (lines ? px(26) : 0);
        var at = (FrameLayout.LayoutParams) e.getLayoutParams();
        if (at.width != wide || at.height != high) { at.width = wide; at.height = high; e.setLayoutParams(at); }
        e.setTranslationX(left);
        e.setTranslationY(top);
        e.setClipBounds(new Rect(0, Math.max(0, px(f.top()) - top), wide, Math.max(0, Math.min(high, px(f.bottom()) - top))));
        e.setTextSize(TypedValue.COMPLEX_UNIT_PX, f.size() * density);
        if (lines) e.setLineHeight(px(21 * f.size() / 16));
        e.setTextColor(stage.words());
        e.setHintTextColor(stage.quiet());
        e.setHighlightColor(stage.control() & 0xFFFFFF | 0x55000000);
        e.setTextCursorDrawable(tinted(e.getTextCursorDrawable()));
        if (!f.value().contentEquals(e.getText())) {
            sets = true;
            e.setText(f.value());
            e.setSelection(e.length());
            sets = false;
        }
        if (!begins) return;
        e.requestFocus();
        if (f.whole()) e.selectAll(); else e.setSelection(e.length());
        e.post(() -> { if (editor == e) keyboards().showSoftInput(e, 0); });
    }

    private android.graphics.drawable.Drawable tinted(android.graphics.drawable.Drawable d) { if (d != null) d.setTintList(ColorStateList.valueOf(stage.control())); return d; }

    /** Whatever is being written is stored now. */
    void done() { if (editor != null) tell(DONE, 0, NOTHING); }

    private int px(float dp) { return Math.round(dp * density); }
}
