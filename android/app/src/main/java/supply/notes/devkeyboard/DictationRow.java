package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.drawable.Drawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.function.Consumer;

/**
 * Dictation, in the suggestions' place: one step back, the display, and one
 * button where the microphone was. The core says what the display shows and
 * what each control does (`Session::dictation`); the row only draws it, and
 * every state fills the same three slots, so nothing ever moves.
 */
final class DictationRow extends LinearLayout {
    private static final int MATCH = LayoutParams.MATCH_PARENT;
    private final KeyboardService host;
    private final Strips.IconButton back;
    private final FrameLayout display;
    private final DotScopeView scope;
    private final TextView words;
    /** A tap on words; the dots answer one themselves, and this would cover it. */
    private final Drawable flash;
    private final Main main;
    private long draft;
    private boolean listening;
    /** How much of the longest recording this draft holds, as far as this row has seen. */
    private float used;

    DictationRow(Context c, KeyboardService host, Theme theme) {
        super(c);
        this.host = host;
        back = new Strips.IconButton(c, "close", null, null);
        scope = new DotScopeView(c, theme);
        words = new TextView(c);
        words.setTypeface(Theme.inter(c, 450));
        words.setGravity(Gravity.CENTER_VERTICAL);
        words.setMaxLines(2);
        words.setEllipsize(TextUtils.TruncateAt.END);
        words.setAutoSizeTextTypeUniformWithConfiguration(11, 14, 1, TypedValue.COMPLEX_UNIT_DIP);
        words.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        display = new FrameLayout(c);
        flash = c.getDrawable(Ui.themeRes(c, android.R.attr.selectableItemBackground));
        display.addView(scope, MATCH, MATCH);
        display.addView(words, MATCH, MATCH);
        main = new Main(c);
        int slot = Ui.dp(c, Strips.MARK_DP);
        addView(back, slot, MATCH);
        addView(display, new LayoutParams(0, MATCH, 1));
        addView(main, slot, MATCH);
        for (View control : new View[] {back, display, main}) Press.bind(control, this::run);
        applyTheme(theme);
    }

    void applyTheme(Theme t) {
        setBackgroundColor(t.background);
        scope.setTheme(t);
        words.setTextColor(t.stripText);
        back.setTint(t.stripText);
        main.theme = t;
        main.invalidate();
    }

    /** The core's projection of the draft (not null). */
    void render(JSONObject view) {
        if (view.optLong("draft") != draft) {
            draft = view.optLong("draft");
            listening = false;
            used = Main.NO_RING;
            scope.restart();
        }
        String shows = view.optString("shows");
        boolean reading = shows.equals("words"), paused = shows.equals("paused");
        boolean starts = shows.equals("listening") && !listening;
        listening = shows.equals("listening");
        words.setText(view.optString("text"));
        words.setVisibility(reading ? VISIBLE : INVISIBLE);
        scope.setVisibility(reading ? INVISIBLE : VISIBLE);
        display.setForeground(reading ? flash : null);
        if (starts) scope.stage(DotScope.STARTING);
        else if (!listening) scope.stage(paused ? DotScope.PAUSED : DotScope.PROCESSING);
        // Two minutes of speech outlast most screen timeouts, which would end the recording.
        setKeepScreenOn(!reading && !paused);

        set(back, view, "back");
        back.setVisibility(back.getTag() == null ? INVISIBLE : VISIBLE);
        set(display, view, "tap");
        int percent = view.optInt("percent");
        String state = reading ? words.getText().toString() : listening ? "Recording" : paused ? "Paused" : "Transcribing"
                + (percent > 0 ? " " + percent + "%" : "");
        // Announced, but never into an open microphone.
        display.setAccessibilityLiveRegion(listening ? ACCESSIBILITY_LIVE_REGION_NONE : ACCESSIBILITY_LIVE_REGION_POLITE);
        display.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        display.setContentDescription(display.getTag() == null ? state : state + ". " + spoken((String) display.getTag()));
        main.paused = paused;
        set(main, view, "button");
        if (starts) main.fill(Math.max(0, used));
        else if (!listening) main.fill(reading ? Main.NO_RING : paused ? used : percent / 100f);
    }

    private static void set(View control, JSONObject view, String slot) {
        String action = view.optString(slot, null);
        control.setTag(action);
        control.setClickable(action != null);
        if (action == null) control.setPressed(false);
        control.setContentDescription(action == null ? null : spoken(action));
        control.setImportantForAccessibility(action == null ? IMPORTANT_FOR_ACCESSIBILITY_NO : IMPORTANT_FOR_ACCESSIBILITY_YES);
        control.invalidate();
    }

    /** The recording's `length` as a part of the longest (below 0: the microphone is not open yet), and its loudness. */
    void feedback(float length, float db) {
        if (!listening) return;
        scope.stage(length < 0 ? DotScope.STARTING : DotScope.RECORDING);
        if (length < 0) return;
        scope.loudness(db);
        main.fill(used = length);
    }

    private void run(String action) {
        if (action.equals("recent")) host.toolbar("recent-dictations");
        else host.session("voice_action", "draft", draft, "action", action);
    }

    private static String spoken(String action) {
        return switch (action) {
            case "transcribe" -> "Finish and transcribe";
            case "retry" -> "Try again";
            case "skip" -> "Skip cleanup";
            case "insert" -> "Insert dictation";
            case "pause" -> "Pause";
            case "resume" -> "Continue recording";
            case "recent" -> "Open recent dictations";
            case "discard" -> "Discard recording";
            case "stop" -> "Stop transcribing and keep the recording";
            case "dismiss" -> "Close and keep in recent dictations";
            default -> throw new IllegalArgumentException(action);
        };
    }

    /**
     * A control does what it meant when the finger came down, whatever it has
     * become since; the core takes only what is still on offer.
     */
    static final class Press {
        private boolean touched;
        private String meant;

        void down(String action) {
            touched = true;
            meant = action;
        }

        /** Without a touch, as from a screen reader, the action is the current one. */
        String click(String action) {
            String chosen = touched ? meant : action;
            touched = false;
            return chosen;
        }

        static void bind(View control, Consumer<String> run) {
            Press press = new Press();
            control.setOnTouchListener((v, event) -> {
                if (event.getActionMasked() == MotionEvent.ACTION_DOWN) press.down((String) v.getTag());
                return false;
            });
            control.setOnClickListener(v -> {
                String action = press.click((String) v.getTag());
                if (action != null) run.accept(action);
            });
        }
    }

    /** The next step on a filled circle. Its ring fills with the recording's length, then with the work on it. */
    private static final class Main extends View {
        static final float NO_RING = -1;
        private static final float CIRCLE = 15.5f, RING = 19.25f, STROKE = 2.25f;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final float density;
        Theme theme;
        boolean paused;
        private float filled = NO_RING;

        Main(Context c) {
            super(c);
            density = c.getResources().getDisplayMetrics().density;
            paint.setStrokeCap(Paint.Cap.ROUND);
        }

        void fill(float part) {
            if (part == filled) return;
            filled = part;
            invalidate();
        }

        @Override protected void onDraw(Canvas c) {
            float x = getWidth() / 2f, y = getHeight() / 2f, r = RING * density;
            String action = (String) getTag();
            // Skipping is a shortcut, not the recommended step.
            boolean solid = action != null && !action.equals("skip");
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(solid ? theme.accent : theme.chip);
            c.drawCircle(x, y, (isPressed() ? CIRCLE - 1.5f : CIRCLE) * density, paint);
            if (filled != NO_RING) {
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(STROKE * density);
                paint.setColor(theme.divider);
                c.drawCircle(x, y, r, paint);
                paint.setColor(paused ? theme.scopePaused : theme.accent);
                if (filled > 0) c.drawArc(x - r, y - r, x + r, y + r, -90, 360 * Math.min(1, filled), false, paint);
            }
            String icon = action == null ? "check" : switch (action) {
                case "retry" -> "retry";
                case "resume" -> "mic";
                case "skip" -> "arrow_right";
                default -> "check";
            };
            int ink = solid ? theme.onAccent : action == null ? theme.stripSecondary : theme.stripText;
            Icons.draw(c, icon, x, y, 18 * density, ink);
        }

        @Override protected void drawableStateChanged() {
            super.drawableStateChanged();
            invalidate();
        }
    }
}
