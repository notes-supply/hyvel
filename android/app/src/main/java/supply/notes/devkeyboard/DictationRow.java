package supply.notes.devkeyboard;

import android.content.Context;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.Locale;

/**
 * The dictation draft in the suggestion row's place (hex's recording bar):
 * the dot scope with the elapsed time, and the controls the phase allows.
 * The toolbar and the keys stay as they are, so typing goes on while it
 * records. Paused or
 * failed: the problem line (tap for the full surface), Resume or Speak
 * again, Finish or Retry. Processing: what it does (Skip cleanup while
 * cleaning). Ready for review: Insert, and the transcript on the surface.
 * The clipboard panel's Voice tab is one tap away.
 */
final class DictationRow extends LinearLayout {
    private final KeyboardService host;
    private final Strips.IconButton left, middle, recent;
    private final DotScopeView scope;
    private final TextView label, skip, stop, primary;
    private int readySeconds;
    private Theme theme;
    private JSONObject view;
    private String phase = "", shown = "";
    private long draft, lastSecond = Long.MIN_VALUE;
    private String leftAction = "", middleAction = "", primaryAction = "";

    DictationRow(Context c, KeyboardService host, Theme theme) {
        super(c);
        this.host = host;
        this.theme = theme;
        setGravity(Gravity.CENTER_VERTICAL);
        left = new Strips.IconButton(c, "close", null, v -> run(leftAction));
        scope = new DotScopeView(c, theme);
        label = new TextView(c);
        label.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 13);
        label.setTypeface(Theme.inter(c, 500));
        label.setFontFeatureSettings("tnum");
        label.setGravity(Gravity.CENTER_VERTICAL);
        label.setMaxLines(2);
        label.setEllipsize(TextUtils.TruncateAt.END);
        label.setPadding(dp(6), 0, dp(6), 0);
        // The full surface: the whole problem line, the transcript, every control.
        label.setOnClickListener(v -> { if (!phase.equals("recording")) host.toolbar("voice"); });
        skip = Ui.action(c, "Skip", 14, theme.accent, "Skip cleanup and use the original transcript",
                v -> run("skip_cleanup"));
        stop = Ui.action(c, "Stop", 14, theme.accent, "Stop transcription and keep the recording",
                v -> run("stop_transcription"));
        middle = new Strips.IconButton(c, "pause", null, v -> run(middleAction));
        recent = new Strips.IconButton(c, "list", "Recent dictations", v -> host.toolbar("recent-dictations"));
        primary = Ui.label(c, "", 14, theme.onAccent);
        primary.setTypeface(Theme.inter(c, 600));
        primary.setGravity(Gravity.CENTER);
        primary.setMaxLines(1);
        primary.setAutoSizeTextTypeUniformWithConfiguration(11, 15, 1, TypedValue.COMPLEX_UNIT_DIP);
        primary.setPadding(dp(6), 0, dp(6), 0);
        primary.setOnClickListener(v -> run(primaryAction));
        primary.setFocusable(true);
        Ui.ripple(c, primary);
        addView(left, dp(44), dp(44));
        addView(scope, new LayoutParams(0, dp(36), 1));
        addView(label, new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.MATCH_PARENT));
        addView(skip, new LayoutParams(LayoutParams.WRAP_CONTENT, dp(44)));
        addView(stop, new LayoutParams(LayoutParams.WRAP_CONTENT, dp(44)));
        addView(middle, dp(44), dp(44));
        addView(recent, dp(44), dp(44));
        LayoutParams button = new LayoutParams(dp(64), dp(44));
        button.setMarginEnd(dp(4));
        addView(primary, button);
        applyTheme(theme);
    }

    void applyTheme(Theme t) {
        theme = t;
        setBackgroundColor(t.background);
        scope.setTheme(t);
        left.setTint(t.stripText);
        middle.setTint(t.stripText);
        recent.setTint(t.stripSecondary);
        primary.setTextColor(t.onAccent);
        primary.setBackground(new android.graphics.drawable.InsetDrawable(
                Ui.rounded(t.accent, 0, dp(18), 0), 0, dp(4), 0, dp(4)));
        skip.setTextColor(t.accent);
        stop.setTextColor(t.accent);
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
        String state = phase + "/" + outcome + "/" + problem + "/" + (review == null ? "" : review.toString());
        if (state.equals(shown)) return;
        shown = state;
        boolean recording = phase.equals("recording"), paused = phase.equals("paused");
        boolean failed = paused && outcome != null, cleaning = phase.equals("cleaning");
        boolean ready = phase.equals("review");
        scope.stage(DotScope.stageOf(phase, outcome, lastSecond >= 0));
        scope.setVisibility(ready ? GONE : VISIBLE);
        // A problem takes the room it needs; the dots keep a corner of it, in coral.
        LayoutParams lp = (LayoutParams) scope.getLayoutParams(), lb = (LayoutParams) label.getLayoutParams();
        lp.width = failed ? dp(56) : 0;
        lp.weight = failed ? 0 : 1;
        lb.width = failed || ready ? 0 : LayoutParams.WRAP_CONTENT;
        lb.weight = failed || ready ? 1 : 0;
        scope.setLayoutParams(lp);
        label.setLayoutParams(lb);
        label.setTextColor(failed ? theme.danger : recording ? theme.stripText : theme.stripSecondary);
        label.setClickable(!recording);
        label.setText(switch (phase) {
            case "recording" -> progress();
            case "paused" -> failed ? (problem != null ? problem : "Dictation stopped.") : "Paused";
            case "cleaning" -> "Cleaning up…";
            case "saving" -> "Saving…";
            case "review" -> review != null && !review.isNull("blocked") ? "Dictation ready. Tap to review"
                    : "Dictation ready";
            default -> "Transcribing…";
        });
        label.setContentDescription(recording ? null : label.getText() + ". Open dictation");
        // The phase and its problem are announced; the ticking time is not.
        label.setAccessibilityLiveRegion(recording ? ACCESSIBILITY_LIVE_REGION_NONE : ACCESSIBILITY_LIVE_REGION_POLITE);
        skip.setVisibility(cleaning ? VISIBLE : GONE);
        stop.setVisibility(phase.equals("transcribing") ? VISIBLE : GONE);
        boolean capturing = recording || paused;
        left.setVisibility(capturing || ready ? VISIBLE : GONE);
        leftAction = ready ? "open" : "discard";
        left.setIcon(ready ? "document" : "close");
        left.setContentDescription(ready ? "Review transcript" : "Cancel and discard recording");
        boolean again = "nothing_recorded".equals(outcome) || "no_speech".equals(outcome);
        boolean retry = "failed".equals(outcome) || "full".equals(outcome) || "no_speech".equals(outcome);
        middle.setVisibility(recording || paused && !"full".equals(outcome) ? VISIBLE : GONE);
        middleAction = recording ? "pause" : "resume";
        middle.setIcon(recording ? "pause" : "mic");
        middle.setContentDescription(recording ? "Pause recording" : again ? "Speak again" : "Resume recording");
        boolean insertable = ready && review != null && review.isNull("blocked") && !review.optBoolean("inserting");
        primary.setVisibility(recording || paused && !"nothing_recorded".equals(outcome) || ready ? VISIBLE : GONE);
        primaryAction = recording ? "stop" : ready ? "insert" : "transcribe";
        primary.setText(recording ? "Done" : ready ? "Insert" : retry ? "Retry" : "Finish");
        primary.setContentDescription(recording ? "Done, stop and transcribe" : ready ? "Insert transcript"
                : retry ? "Retry transcription" : "Finish and transcribe the recording");
        Ui.enable(primary, !ready || insertable);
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
            if (opened || seconds < 0) scope.stage(DotScope.stageOf(phase, null, seconds >= 0));
        }
        if (seconds >= 0) scope.loudness(db);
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
            case "" -> {}
            case "stop" -> host.toolbar("voice-stop");
            case "open" -> host.toolbar("voice");
            // A queued Cancel never deletes processing work or a transcript.
            case "discard" -> { if (capturing) act(action); }
            default -> act(action);
        }
    }

    private void act(String action) { host.session("voice_action", "draft", draft, "action", action); }

    private int dp(float v) { return Math.round(v * getResources().getDisplayMetrics().density); }
}
