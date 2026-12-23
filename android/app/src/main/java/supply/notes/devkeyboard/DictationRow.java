package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.drawable.ClipDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.InsetDrawable;
import android.graphics.drawable.LayerDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.Locale;

/**
 * A draft behind the keys. Every phase fills the same slots, so nothing moves
 * from the first word to Insert: leave, the dot scope, a short status, the
 * transport (pause, record, stop), recent dictations, the main action.
 */
final class DictationRow extends LinearLayout {
    private static final int SLOT_DP = 44, STATUS_DP = 84, MAIN_DP = 72, NARROW_DP = 360, NARROW_STATUS_DP = 66;
    private static final int FULL = 10_000;
    private final KeyboardService host;
    private final Strips.IconButton leave, transport, recent;
    private final DotScopeView scope;
    private final TextView label, primary;
    private Drawable fill;
    private int readySeconds;
    private Theme theme;
    private JSONObject view;
    private String phase = "", shown = "";
    private long draft, lastSecond = Long.MIN_VALUE;

    DictationRow(Context c, KeyboardService host, Theme theme) {
        super(c);
        this.host = host;
        this.theme = theme;
        setGravity(Gravity.CENTER_VERTICAL);
        leave = new Strips.IconButton(c, "close", null, null);
        scope = new DotScopeView(c, theme);
        scope.setOnClickListener(v -> host.toolbar("voice"));
        label = new TextView(c);
        label.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 12);
        label.setTypeface(Theme.inter(c, 500));
        label.setFontFeatureSettings("tnum");
        label.setGravity(Gravity.CENTER);
        label.setMaxLines(2);
        label.setEllipsize(TextUtils.TruncateAt.END);
        // The full surface: the whole problem line, the transcript, every control.
        label.setOnClickListener(v -> { if (!phase.equals("recording")) host.toolbar("voice"); });
        transport = new Strips.IconButton(c, "pause", null, null);
        recent = new Strips.IconButton(c, "list", "Recent dictations", v -> host.toolbar("recent-dictations"));
        primary = Ui.label(c, "", 14, theme.onAccent);
        primary.setTypeface(Theme.inter(c, 600));
        primary.setGravity(Gravity.CENTER);
        primary.setMaxLines(1);
        primary.setAutoSizeTextTypeUniformWithConfiguration(11, 15, 1, TypedValue.COMPLEX_UNIT_DIP);
        primary.setPadding(dp(8), 0, dp(8), 0);
        primary.setFocusable(true);
        for (View slot : new View[] {leave, transport, primary}) Press.bind(slot, this::run);
        Ui.ripple(c, primary);
        addView(leave, dp(SLOT_DP), LayoutParams.MATCH_PARENT);
        addView(scope, new LayoutParams(0, LayoutParams.MATCH_PARENT, 1));
        addView(label, dp(STATUS_DP), LayoutParams.MATCH_PARENT);
        addView(transport, dp(SLOT_DP), LayoutParams.MATCH_PARENT);
        addView(recent, dp(SLOT_DP), LayoutParams.MATCH_PARENT);
        LayoutParams main = new LayoutParams(dp(MAIN_DP), LayoutParams.MATCH_PARENT);
        main.setMarginStart(dp(4));
        main.setMarginEnd(dp(6));
        addView(primary, main);
        applyTheme(theme);
    }

    /** Below 360 dp the scope needs some of the status's room. */
    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        boolean narrow = MeasureSpec.getSize(widthSpec) < dp(NARROW_DP);
        int width = dp(narrow ? NARROW_STATUS_DP : STATUS_DP);
        if (label.getLayoutParams().width != width) {
            label.getLayoutParams().width = width;
            label.setTextSize(TypedValue.COMPLEX_UNIT_DIP, narrow ? 10 : 12);
        }
        super.onMeasure(widthSpec, heightSpec);
    }

    void applyTheme(Theme t) {
        theme = t;
        setBackgroundColor(t.background);
        scope.setTheme(t);
        for (Strips.IconButton b : new Strips.IconButton[] {leave, transport, recent}) {
            b.setTint(t.stripText);
            b.setFill(t.chip);
        }
        int radius = dp(18);
        fill = new ClipDrawable(Ui.rounded(t.accent, 0, radius, 0), Gravity.START, ClipDrawable.HORIZONTAL);
        primary.setBackground(new InsetDrawable(
                new LayerDrawable(new Drawable[] {Ui.rounded(t.chip, 0, radius, 0), fill}), 0, dp(6), 0, dp(6)));
        shown = "";
        if (view != null) render(view);
    }

    /** The core's projection of the draft (not null). */
    void render(JSONObject next) {
        view = next;
        long id = next.optLong("draft");
        String nextPhase = next.optString("phase"), outcome = next.isNull("outcome") ? null : next.optString("outcome");
        if (id != draft) {
            draft = id;
            lastSecond = Long.MIN_VALUE;
            shown = "";
            scope.restart();
        }
        boolean entered = !nextPhase.equals(phase);
        phase = nextPhase;
        if (entered || lastSecond == Long.MIN_VALUE) {
            lastSecond = Long.MIN_VALUE;
            readySeconds = 0;
        }
        JSONObject review = next.optJSONObject("review");
        String problem = next.isNull("problem") ? null : next.optString("problem");
        int percent = next.optInt("percent");
        String state = phase + "/" + percent + "/" + outcome + "/" + problem + "/" + (review == null ? "" : review.toString());
        if (state.equals(shown)) return;
        shown = state;
        boolean recording = phase.equals("recording"), paused = phase.equals("paused");
        boolean failed = paused && (outcome != null || problem != null), cleaning = phase.equals("cleaning");
        boolean ready = phase.equals("review"), transcribing = phase.equals("transcribing");
        scope.stage(DotScope.stageOf(phase, failed, lastSecond >= 0));
        // Tap the red dots for the full problem.
        scope.setClickable(failed);
        scope.setFocusable(failed);
        scope.setImportantForAccessibility(failed ? IMPORTANT_FOR_ACCESSIBILITY_YES : IMPORTANT_FOR_ACCESSIBILITY_NO);
        scope.setAccessibilityLiveRegion(failed ? ACCESSIBILITY_LIVE_REGION_POLITE : ACCESSIBILITY_LIVE_REGION_NONE);
        scope.setContentDescription(failed ? (problem != null ? problem : "Dictation stopped.") + " Open dictation" : null);
        // The phase and its problem are announced, never the ticking time.
        label.setAccessibilityLiveRegion(recording || failed ? ACCESSIBILITY_LIVE_REGION_NONE : ACCESSIBILITY_LIVE_REGION_POLITE);
        label.setVisibility(failed ? INVISIBLE : VISIBLE);
        label.setTextColor(recording ? theme.stripText : theme.stripSecondary);
        label.setClickable(!recording);
        boolean blocked = review != null && !review.isNull("blocked");
        label.setText(switch (phase) {
            case "recording" -> progress();
            case "paused" -> "Paused";
            case "cleaning" -> "Cleaning up";
            case "saving" -> "Saving";
            case "review" -> blocked ? "Ready\nTap to review" : "Ready";
            default -> "Transcribing";
        });
        label.setContentDescription(recording ? null
                : ready ? blocked ? "Dictation ready to review. Open dictation" : "Dictation ready. Open dictation"
                : transcribing ? transcribing(percent) + " Open dictation" : label.getText() + ". Open dictation");

        set(leave, ready ? "document" : "close", ready ? "Review transcript" : "Cancel and discard recording",
                ready ? "open" : recording || paused ? "discard" : null);
        boolean again = "nothing_recorded".equals(outcome) || "no_speech".equals(outcome);
        boolean retry = "failed".equals(outcome) || "full".equals(outcome) || "no_speech".equals(outcome);
        // Stop shares its place with Pause and Resume, never with Cancel: a late tap must not discard anything.
        if (transcribing) set(transport, "stop", "Stop transcription and keep the recording", "stop_transcription");
        else if (recording) set(transport, "pause", "Pause recording", "pause");
        else set(transport, "mic", again ? "Speak again" : "Resume recording",
                    paused && !"full".equals(outcome) ? "resume" : null);
        transport.setTint(failed ? theme.scopeFail : theme.stripText);

        boolean working = transcribing || phase.equals("saving");
        String main = working ? percent > 0 ? percent + "%" : "…" : recording ? "Done" : ready ? "Insert"
                : cleaning ? "Skip" : retry ? "Retry" : "Finish";
        primary.setText(main);
        primary.setContentDescription(recording ? "Done, stop and transcribe" : ready ? "Insert transcript"
                : cleaning ? "Skip cleanup and use the original transcript"
                : retry ? "Retry transcription" : "Finish and transcribe the recording");
        primary.setTag(working ? null : recording ? "stop" : ready ? "insert" : cleaning ? "skip_cleanup" : "transcribe");
        // While it works, the button itself fills up. The status label says the same to a screen reader.
        primary.setClickable(!working);
        primary.setImportantForAccessibility(working ? IMPORTANT_FOR_ACCESSIBILITY_NO : IMPORTANT_FOR_ACCESSIBILITY_YES);
        boolean solid = !working && !cleaning;
        fill.setLevel(solid ? FULL : FULL / 100 * percent);
        fill.setAlpha(solid ? 255 : 90);
        primary.setTextColor(solid ? theme.onAccent : theme.stripText);
        // An empty draft cannot be transcribed.
        primary.setVisibility("nothing_recorded".equals(outcome) ? INVISIBLE : VISIBLE);
        Ui.enable(primary, !ready || review != null && !blocked && !review.optBoolean("inserting"));
    }

    /** What a slot does now. Without an action it stays empty and keeps its room. */
    private static void set(Strips.IconButton slot, String icon, String name, String action) {
        slot.setTag(action);
        slot.setVisibility(action == null ? INVISIBLE : VISIBLE);
        slot.setIcon(icon);
        slot.setContentDescription(name);
    }

    /** Elapsed seconds (-1: the microphone is not open yet) and loudness, while recording. */
    void feedback(long seconds, float db, int processed) {
        if (!phase.equals("recording")) return;
        if (seconds != lastSecond || processed != readySeconds) {
            boolean opened = lastSecond < 0 && seconds >= 0;
            lastSecond = seconds;
            readySeconds = processed;
            label.setText(progress());
            label.setContentDescription(readySeconds == 0 ? null :
                    elapsed(seconds) + " recorded. Transcribed through " + elapsed(readySeconds));
            if (opened || seconds < 0) scope.stage(DotScope.stageOf(phase, false, seconds >= 0));
        }
        if (seconds >= 0) scope.loudness(db);
    }

    static String transcribing(int percent) {
        return percent > 0 ? "Transcribing " + percent + "%" : "Transcribing…";
    }

    private String progress() {
        return readySeconds > 0 ? elapsed(lastSecond) + "\n" + elapsed(readySeconds) + " ready" : elapsed(lastSecond);
    }

    static String elapsed(long seconds) {
        return seconds < 0 ? "" : String.format(Locale.ROOT, "%d:%02d", seconds / 60, seconds % 60);
    }

    private void run(String action) {
        boolean capturing = phase.equals("recording") || phase.equals("paused");
        switch (action) {
            case "stop" -> host.toolbar("voice-stop");
            case "open" -> host.toolbar("voice");
            // A queued Cancel never deletes processing work or a transcript.
            case "discard" -> { if (capturing) act(action); }
            default -> act(action);
        }
    }

    /**
     * A control that changes its meaning in place, such as Skip becoming Insert.
     * A finger already down, or a click already on its way, does what the
     * control meant when it was touched, or nothing. The action is the tag.
     */
    static final class Press {
        private boolean touched;
        private Object meant;

        void down(Object action) {
            touched = true;
            meant = action;
        }

        /** Without a touch, as from a screen reader, the action is the current one. */
        boolean click(Object action) {
            boolean same = !touched || java.util.Objects.equals(meant, action);
            touched = false;
            return same && action != null;
        }

        static void bind(View control, java.util.function.Consumer<String> run) {
            Press press = new Press();
            control.setOnTouchListener((v, event) -> {
                if (event.getActionMasked() == MotionEvent.ACTION_DOWN) press.down(v.getTag());
                return false;
            });
            control.setOnClickListener(v -> { if (press.click(v.getTag())) run.accept((String) v.getTag()); });
        }
    }

    private void act(String action) { host.session("voice_action", "draft", draft, "action", action); }

    private int dp(float v) { return Math.round(v * getResources().getDisplayMetrics().density); }
}
