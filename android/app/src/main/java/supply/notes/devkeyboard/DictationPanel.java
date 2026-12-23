package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.drawable.GradientDrawable;
import android.text.Selection;
import android.text.Spannable;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.function.Supplier;

/**
 * The dictation surface: the core's one draft, in place of the keys.
 * Recording, paused and processing share the capture frame (Back, state and
 * time; the dot scope; one row of round controls that keep their places:
 * Cancel, Pause or Resume, Stop or Finish). A transcript shows for review,
 * with Insert as the one primary action. The surface owns only two local
 * steps, editing the transcript and confirming a discard; every action
 * names the draft, so an older view can never act on a newer one. Back
 * goes one step at a time: editor or confirmation, then the keyboard.
 */
final class DictationPanel extends FrameLayout {
    private enum Step { DRAFT, EDIT, CONFIRM }
    private static final int MATCH = LayoutParams.MATCH_PARENT, WRAP = LayoutParams.WRAP_CONTENT;
    /** The widest the content grows (unfolded, landscape). */
    static final int MAX_CONTENT_DP = 680;
    private static final int CONTROL_ROW_DP = 96, MAX_CONTROLS_DP = 336, CIRCLE_DP = 56;

    private final Context ctx;
    private final KeyboardService host;
    private final Theme theme;
    private JSONObject view;
    private boolean unreadable;
    private Step step = Step.DRAFT;
    /** What is on screen, to skip rebuilding an unchanged state. */
    private String shown = "";
    /** Bumped on every rebuild; callbacks of an older build do nothing. */
    private long generation;
    /** 0 until sized: the height the panel was added with is kept meanwhile. */
    private int surfaceHeight;
    private Capture capture;
    private LocalKeyboard editor;
    /** The editor's Insert, following the core's current blocker. */
    private TextView editorInsert;

    DictationPanel(Context ctx, KeyboardService host, Theme theme) {
        super(ctx);
        this.ctx = ctx;
        this.host = host;
        this.theme = theme;
        setBackgroundColor(theme.background);
    }

    /** The core's open draft. A local step belongs to the draft and phase it was opened in. */
    void render(JSONObject next) {
        boolean same = view != null && next != null && view.optLong("draft") == next.optLong("draft")
                && view.optString("phase").equals(next.optString("phase"));
        if (step != Step.DRAFT && !same) leaveStep();
        unreadable = false;
        view = next;
        refresh();
    }

    /** The saved draft could not be read; it is kept until an explicit discard. */
    void showUnreadable() {
        leaveStep();
        unreadable = true;
        view = null;
        refresh();
    }

    void feedback(long seconds, float db, int processed) { if (capture != null) capture.feedback(seconds, db, processed); }

    /** Height of the key surface plus the strips it replaces (editing grows to fit). */
    void surfaceHeight(int height) {
        surfaceHeight = height;
        applyHeight();
    }

    /** Back inside the surface; false when the surface itself should close. */
    boolean back() {
        if (step == Step.EDIT) finishEditing();
        else if (step == Step.CONFIRM) toStep(Step.DRAFT);
        else return false;
        return true;
    }

    /** Physical keys while the local editor owns them; nothing reaches the app. */
    boolean key(KeyEvent event) {
        if (editor == null) return false;
        int key = event.getKeyCode();
        if (event.isCtrlPressed() || event.isAltPressed() || event.isMetaPressed()) return true;
        switch (key) {
            case KeyEvent.KEYCODE_ESCAPE -> finishEditing();
            case KeyEvent.KEYCODE_DPAD_LEFT -> editor.navigate("left");
            case KeyEvent.KEYCODE_DPAD_RIGHT -> editor.navigate("right");
            case KeyEvent.KEYCODE_MOVE_HOME -> editor.navigate("home");
            case KeyEvent.KEYCODE_MOVE_END -> editor.navigate("end");
            case KeyEvent.KEYCODE_DEL -> editor.backspace();
            case KeyEvent.KEYCODE_ENTER -> editor.type("\n");
            case KeyEvent.KEYCODE_TAB -> editor.type("\t");
            default -> {
                int cp = event.getUnicodeChar();
                if (cp != 0 && (cp & android.view.KeyCharacterMap.COMBINING_ACCENT) == 0
                        && Character.isValidCodePoint(cp) && !Character.isISOControl(cp))
                    editor.type(new String(Character.toChars(cp)));
            }
        }
        return true;
    }

    void dispose() {
        generation++;
        disposeCapture();
        disposeEditor();
        shown = "";
    }

    // ---- states ------------------------------------------------------------------

    private long draft() { return view == null ? 0 : view.optLong("draft"); }

    /** An action on the draft this view shows. */
    private void act(String action) {
        host.session("voice_action", "draft", draft(), "action", action);
    }

    private void leaveStep() {
        if (step == Step.EDIT) disposeEditor();
        step = Step.DRAFT;
    }

    private void toStep(Step next) {
        step = next;
        refresh();
    }

    private void refresh() {
        String phase = view == null ? "" : view.optString("phase");
        if (!unreadable && step == Step.DRAFT && !phase.isEmpty() && !phase.equals("review")) {
            showCapture(phase);
            return;
        }
        if (step == Step.EDIT) { // the editor stays while its review is current
            if (editorInsert != null) Ui.enable(editorInsert, blocked() == null);
            return;
        }
        String next = unreadable ? "unreadable" : step + "/" + view;
        if (next.equals(shown)) return;
        shown = next;
        rebuild(unreadable ? this::unreadableView : step == Step.CONFIRM ? this::confirmView
                : phase.equals("review") ? this::reviewView : () -> null);
    }

    /** Callbacks built here capture the new generation; older ones go quiet. */
    private void rebuild(Supplier<View> build) {
        generation++;
        disposeCapture();
        removeAllViews();
        View content = build.get();
        if (content != null) addBounded(content);
        applyHeight();
    }

    /** Keeps its content to a readable width on wide windows, centred there. */
    private void addBounded(View content) {
        int max = dp(MAX_CONTENT_DP);
        FrameLayout bounded = new FrameLayout(ctx) {
            @Override protected void onMeasure(int widthSpec, int heightSpec) {
                if (MeasureSpec.getSize(widthSpec) > max) widthSpec = MeasureSpec.makeMeasureSpec(max, MeasureSpec.EXACTLY);
                super.onMeasure(widthSpec, heightSpec);
            }
        };
        bounded.addView(content, new LayoutParams(MATCH, MATCH));
        addView(bounded, new LayoutParams(MATCH, MATCH, Gravity.CENTER_HORIZONTAL));
    }

    private void applyHeight() {
        ViewGroup.LayoutParams lp = getLayoutParams();
        if (lp == null) return;
        if (surfaceHeight <= 0 && lp.height > 0) surfaceHeight = lp.height;
        int height = step == Step.EDIT ? WRAP : surfaceHeight > 0 ? surfaceHeight : lp.height;
        if (lp.height != height) {
            lp.height = height;
            setLayoutParams(lp);
        }
    }

    /** One capture frame per draft, so the scope keeps moving across phases. */
    private void showCapture(String phase) {
        if (capture != null && capture.draft != draft()) disposeCapture();
        if (capture == null) {
            generation++;
            removeAllViews();
            capture = new Capture(draft(), generation);
            addBounded(capture);
            applyHeight();
        }
        shown = "capture";
        capture.render(phase, view.isNull("outcome") ? null : view.optString("outcome"), problem());
    }

    private void disposeCapture() {
        if (capture != null) capture.dispose();
        capture = null;
    }

    /**
     * The transcript, with Insert as the one primary action. Tapping the text
     * edits it at that point; Edit and Copy sit by Insert, version and
     * discard by the title.
     */
    private View reviewView() {
        JSONObject review = view.optJSONObject("review");
        if (review == null) return null;
        String text = review.optString("text"), version = review.optString("version"), blocked = blocked();
        boolean inserting = review.optBoolean("inserting");
        boolean busy = inserting || review.optBoolean("copying"), blank = text.isBlank();
        boolean editable = !busy && LocalInput.editableText(text);
        LinearLayout col = Ui.column(ctx), header = Ui.row(ctx), actions = Ui.row(ctx);
        col.setPadding(dp(8), 0, dp(12), dp(8));
        List<String> versions = new ArrayList<>(List.of("original"));
        if (!review.isNull("cleaned")) versions.add("cleaned");
        if (!review.isNull("edited")) versions.add("edited");
        header.addView(icon("back", "Back to keyboard, keep transcript", () -> host.toolbar("close-panel")));
        TextView title = Ui.title(ctx, "Transcript", 18, theme.stripText);
        title.setGravity(Gravity.CENTER_VERTICAL);
        header.addView(title, new LinearLayout.LayoutParams(0, dp(48), 1));
        if (versions.size() > 1) header.addView(versionChooser(version, versions));
        header.addView(icon("trash", "Discard transcript", () -> toStep(Step.CONFIRM)));
        col.addView(header);
        TextView body = Ui.label(ctx, "", text.length() <= 140 && text.chars().filter(c -> c == '\n').count() < 3 ? 20 : 17,
                theme.stripText);
        body.setText(text, TextView.BufferType.SPANNABLE);
        body.setPadding(dp(8), dp(4), dp(8), dp(8));
        body.setLineSpacing(dp(3), 1f);
        // Native selection Copy would make an unmarked clip; Copy goes through the transcript policy.
        body.setTextIsSelectable(false);
        if (editable) editOnTap(body, text);
        col.addView(scrolled(body), new LinearLayout.LayoutParams(MATCH, 0, 1));
        // A current blocker explains a disabled Insert better than an older problem.
        String problem = blocked == null ? problem() : null, line = problem != null ? problem : hint(blocked);
        TextView status = Ui.label(ctx, line == null ? "" : line, 14, problem != null ? theme.danger : theme.stripSecondary);
        status.setPadding(dp(4), dp(4), dp(4), dp(8));
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        status.setVisibility(line == null ? View.GONE : View.VISIBLE);
        col.addView(status);
        actions.setPadding(dp(4), 0, 0, 0);
        TextView copy = chip("Copy", "Copy transcript and close", !busy && !blank, () -> act("copy"));
        actions.addView(chip("Edit", "Edit transcript", editable, () -> startEditing(text, text.length())));
        actions.addView(copy);
        actions.addView(new View(ctx), new LinearLayout.LayoutParams(0, 1, 1));
        actions.addView(primary(inserting ? "Inserting…" : "Insert", blocked == null ? "Insert transcript"
                : "Insert unavailable: " + hint(blocked), 120, !busy && !blank && blocked == null, () -> act("insert")), compact());
        col.addView(actions);
        return col;
    }

    /** The primary action at its natural width (never a full-width slab). */
    private static LinearLayout.LayoutParams compact() { return new LinearLayout.LayoutParams(WRAP, WRAP); }

    /** A tap on the transcript opens the editor with the cursor where it landed. */
    private void editOnTap(TextView body, String text) {
        final long owner = generation;
        final int[] tapped = {text.length()};
        // The click (also from accessibility) opens the editor; a touch only records where.
        body.setOnClickListener(v -> {
            int at = tapped[0];
            tapped[0] = text.length();
            v.post(() -> { if (owner == generation) startEditing(text, at); });
        });
        body.setOnTouchListener((v, event) -> {
            int at = event.getActionMasked() == MotionEvent.ACTION_UP ? offsetAt(body, event) : -1;
            if (at >= 0) tapped[0] = Math.max(0, Math.min(at, text.length()));
            return false;
        });
        body.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(host, info);
                info.addAction(new AccessibilityNodeInfo.AccessibilityAction(AccessibilityNodeInfo.ACTION_CLICK, "Edit transcript"));
            }
        });
    }

    /** The text offset under a touch, or -1 before the text is laid out. */
    private static int offsetAt(TextView t, MotionEvent event) {
        android.text.Layout layout = t.getLayout();
        if (layout == null) return -1;
        int line = layout.getLineForVertical(Math.max(0, (int) event.getY() - t.getTotalPaddingTop()));
        return layout.getOffsetForHorizontal(line, event.getX() - t.getTotalPaddingLeft());
    }

    private View confirmView() {
        return choice("Discard this transcript?", "This can't be undone.", "Discard", () -> act("discard"),
                () -> toStep(Step.DRAFT));
    }

    private View unreadableView() {
        return choice("Saved dictation couldn't be read", "It hasn't been overwritten.", "Discard saved dictation",
                host::voiceDiscardUnreadable, () -> host.toolbar("close-panel"));
    }

    /** A deliberate destructive choice: Keep is the primary, safe action at the trailing edge. */
    private View choice(String title, String detail, String destroy, Runnable destroyAction, Runnable keep) {
        LinearLayout col = Ui.column(ctx), actions = Ui.row(ctx);
        col.setPadding(dp(20), dp(16), dp(20), dp(16));
        TextView heading = Ui.label(ctx, title, 18, theme.stripText);
        heading.setAccessibilityHeading(true);
        col.addView(heading);
        col.addView(Ui.label(ctx, detail, 14, theme.stripSecondary), Ui.margins(ctx, 0, 4, 0, 0));
        col.addView(new View(ctx), new LinearLayout.LayoutParams(1, 0, 1));
        actions.setGravity(Gravity.CENTER_VERTICAL | Gravity.END);
        TextView discard = Ui.button(ctx, theme, destroy, false, current(destroyAction));
        discard.setTextColor(theme.danger);
        discard.setBackground(Ui.rounded(0, theme.danger, dp(14), dp(1)));
        actions.addView(discard, compact());
        actions.addView(new View(ctx), new LinearLayout.LayoutParams(dp(12), 1));
        actions.addView(primary("Keep", "Keep", 120, true, keep), compact());
        col.addView(actions, new LinearLayout.LayoutParams(MATCH, WRAP));
        return col;
    }

    // ---- local editing ---------------------------------------------------------------

    /**
     * A bounded private local keyboard: no system InputConnection, no app
     * edit; the text reaches the app only through Insert, offered here too.
     * `at`: where the cursor starts (where the transcript was tapped).
     */
    private void startEditing(String initial, int at) {
        disposeEditor();
        step = Step.EDIT;
        final long owner = ++generation;
        shown = "edit";
        disposeCapture();
        removeAllViews();
        LinearLayout col = Ui.column(ctx), top = Ui.row(ctx);
        top.setPadding(dp(4), dp(4), dp(12), dp(4));
        top.addView(chip("Done", "Done editing, back to the transcript", true, this::finishEditing));
        TextView title = Ui.title(ctx, "Edit transcript", 16, theme.stripSecondary);
        title.setGravity(Gravity.CENTER_VERTICAL);
        top.addView(title, new LinearLayout.LayoutParams(0, dp(44), 1));
        editorInsert = primary("Insert", "Insert the edited transcript", 112, blocked() == null, () -> {
            finishEditing();
            act("insert");
        });
        top.addView(editorInsert, compact());
        col.addView(top);
        TextView preview = Ui.label(ctx, "", 16, theme.stripText);
        preview.setPadding(dp(16), dp(4), dp(16), dp(8));
        preview.setLineSpacing(dp(3), 1f);
        preview.setText(initial, TextView.BufferType.SPANNABLE);
        preview.setContentDescription("Transcript. Tap text to move the cursor.");
        col.addView(scrolled(preview), new LinearLayout.LayoutParams(MATCH, dp(96)));
        long draft = draft();
        LocalKeyboard local = new LocalKeyboard(ctx, theme, host.emojiSearchConfig(), host.liftToType(),
                new LocalKeyboard.Listener() {
                    @Override public void changed(String value) {
                        if (owner != generation) return;
                        preview.setText(value, TextView.BufferType.SPANNABLE);
                        host.session("voice_action", "draft", draft, "action", "edit", "text", value);
                        if (editor != null) Selection.setSelection((Spannable) preview.getText(), editor.cursor());
                    }

                    @Override public void done() { if (owner == generation) finishEditing(); }

                    @Override public void selected(int at) {
                        if (owner == generation && at <= preview.length())
                            Selection.setSelection((Spannable) preview.getText(), at);
                    }
                }, LocalInput.MAX_TRANSCRIPT_UNITS, true);
        editor = local;
        local.load(initial);
        int cursor = Math.max(0, Math.min(at, initial.length()));
        if (cursor != initial.length()) local.select(cursor);
        Selection.setSelection((Spannable) preview.getText(), cursor);
        preview.setOnTouchListener((v, event) -> {
            if (event.getActionMasked() != MotionEvent.ACTION_UP || owner != generation) return true;
            int offset = offsetAt(preview, event);
            v.performClick();
            if (offset >= 0) {
                local.select(offset);
                Selection.setSelection((Spannable) preview.getText(), offset);
            }
            return true;
        });
        col.addView(local.view());
        addView(col, new LayoutParams(MATCH, WRAP));
        applyHeight();
    }

    /** Back to the review; the core resends it with the edit selected. */
    private void finishEditing() {
        if (step != Step.EDIT) return;
        disposeEditor();
        step = Step.DRAFT;
        shown = "";
        host.session("voice_show");
        refresh();
    }

    private void disposeEditor() {
        if (editor != null) editor.dispose();
        editor = null;
        editorInsert = null;
    }

    // ---- pieces -------------------------------------------------------------------

    private String problem() { return view == null || view.isNull("problem") ? null : view.optString("problem"); }

    /** Why Insert is unavailable now (empty | private | field), or null. */
    private String blocked() {
        JSONObject review = view == null ? null : view.optJSONObject("review");
        return review == null ? "field" : review.isNull("blocked") ? null : review.optString("blocked");
    }

    private static String hint(String blocked) {
        return blocked == null ? null : switch (blocked) {
            case "empty" -> "The transcript is empty.";
            case "private" -> "Insert isn't available in private fields.";
            default -> "Tap a text field to insert.";
        };
    }

    private View versionChooser(String current, List<String> versions) {
        TextView chooser = Ui.action(ctx, label(current) + " ▾", 14, theme.stripText,
                "Version: " + label(current) + ". Change version", null);
        final long owner = generation;
        chooser.setOnClickListener(v -> {
            if (owner != generation) return;
            PopupMenu menu = new PopupMenu(ctx, v);
            for (int i = 0; i < versions.size(); i++) {
                menu.getMenu().add(0, i, i, label(versions.get(i))).setCheckable(true).setChecked(versions.get(i).equals(current));
            }
            View.OnAttachStateChangeListener retire = new View.OnAttachStateChangeListener() {
                @Override public void onViewAttachedToWindow(View view) {}
                @Override public void onViewDetachedFromWindow(View view) { menu.dismiss(); }
            };
            v.addOnAttachStateChangeListener(retire);
            menu.setOnDismissListener(dismissed -> v.removeOnAttachStateChangeListener(retire));
            menu.setOnMenuItemClickListener(item -> {
                if (owner == generation) act(versions.get(item.getItemId()));
                return true;
            });
            menu.show();
        });
        return chooser;
    }

    private static String label(String version) {
        return version.equals("cleaned") ? "Cleaned" : version.equals("edited") ? "Edited" : "Original";
    }

    /** A click listener bound to the current build: an older build's does nothing. */
    private View.OnClickListener current(Runnable run) {
        final long owner = generation;
        return v -> { if (owner == generation) run.run(); };
    }

    /** The filled button at its natural width, at least `minDp` wide. */
    private TextView primary(String label, String description, int minDp, boolean enabled, Runnable run) {
        TextView b = Ui.enable(Ui.button(ctx, theme, label, true, current(run)), enabled);
        b.setContentDescription(description);
        b.setMinWidth(dp(minDp));
        return b;
    }

    /** A text action without a frame. */
    private TextView chip(String label, String description, boolean enabled, Runnable run) {
        return Ui.enable(Ui.action(ctx, label, 16, theme.stripText, description, current(run)), enabled);
    }

    private TextView icon(String token, String description, Runnable run) {
        return Ui.leading(chip("", description, true, run), token, theme.stripText);
    }

    private ScrollView scrolled(View content) {
        ScrollView scroll = new ScrollView(ctx);
        scroll.addView(content);
        return scroll;
    }

    private int dp(int v) { return Ui.dp(ctx, v); }

    /**
     * Recording, paused and processing. Cancel discards the recording in one
     * tap (never offered once processing started); the recommended next
     * action is filled; Skip cleanup replaces the row while cleaning.
     */
    private final class Capture extends LinearLayout {
        final long draft;
        private final long owner;
        private final TextView title, elapsed, status, skip, stop, back;
        private final DotScopeView scope;
        private final Control cancel = new Control(), left = new Control(), right = new Control();
        private String phase = "";
        private long lastSecond = Long.MIN_VALUE;
        private int readySeconds;

        Capture(long draft, long owner) {
            super(ctx);
            this.draft = draft;
            this.owner = owner;
            setOrientation(VERTICAL);
            setPadding(dp(4), 0, dp(4), dp(8));
            LinearLayout header = Ui.row(ctx);
            back = Ui.leading(Ui.action(ctx, "", 14, theme.stripText, "", v -> run("back")), "back", theme.stripText);
            back.setPadding(dp(13), 0, 0, 0);
            header.addView(back, new LayoutParams(dp(48), dp(48)));
            title = Ui.title(ctx, "", 18, theme.stripText);
            title.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
            header.addView(title, new LayoutParams(0, WRAP, 1));
            elapsed = Ui.label(ctx, "", 15, theme.stripSecondary);
            elapsed.setFontFeatureSettings("tnum");
            elapsed.setPadding(dp(8), 0, dp(12), 0);
            header.addView(elapsed);
            addView(header, new LayoutParams(MATCH, dp(48)));

            LinearLayout body = Ui.column(ctx);
            body.setGravity(Gravity.CENTER);
            scope = new DotScopeView(ctx, theme);
            body.addView(scope, new LayoutParams(MATCH, dp(40)));
            status = Ui.text(ctx, theme, "", 15, false);
            status.setGravity(Gravity.CENTER);
            status.setPadding(dp(16), dp(4), dp(16), 0);
            status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
            body.addView(status, new LayoutParams(MATCH, WRAP));
            addView(body, new LayoutParams(MATCH, 0, 1));

            FrameLayout row = new FrameLayout(ctx);
            LinearLayout controls = new LinearLayout(ctx) {
                @Override protected void onMeasure(int widthSpec, int heightSpec) {
                    // Natural width on a wide window; equal slots shrink on narrow ones.
                    if (MeasureSpec.getSize(widthSpec) > dp(MAX_CONTROLS_DP))
                        widthSpec = MeasureSpec.makeMeasureSpec(dp(MAX_CONTROLS_DP), MeasureSpec.EXACTLY);
                    super.onMeasure(widthSpec, heightSpec);
                }
            };
            controls.setGravity(Gravity.CENTER);
            for (Control c : new Control[] {cancel, left, right}) {
                if (c != cancel) controls.addView(new View(ctx), new LayoutParams(dp(20), 1));
                controls.addView(c, new LayoutParams(0, WRAP, 1));
            }
            row.addView(controls, new FrameLayout.LayoutParams(MATCH, WRAP, Gravity.CENTER));
            skip = Ui.action(ctx, "Skip cleanup", 16, theme.accent, "Skip cleanup and use the original transcript",
                    v -> run("skip_cleanup"));
            skip.setPadding(dp(16), 0, dp(16), 0);
            row.addView(skip, new FrameLayout.LayoutParams(WRAP, WRAP, Gravity.CENTER));
            stop = Ui.action(ctx, "Stop transcription", 16, theme.accent,
                    "Stop transcription and keep the recording", v -> run("stop_transcription"));
            row.addView(stop, new FrameLayout.LayoutParams(WRAP, WRAP, Gravity.CENTER));
            row.setMinimumHeight(dp(CONTROL_ROW_DP)); // phases never move the scope
            addView(row, new LayoutParams(MATCH, WRAP));
        }

        private void run(String action) {
            // A queued Cancel never deletes processing work or a transcript.
            boolean capturing = phase.equals("recording") || phase.equals("paused");
            if (owner != generation || action.equals("discard") && !capturing) return;

            switch (action) {
                case "back" -> host.toolbar("close-panel");
                case "stop" -> host.toolbar("voice-stop");
                default -> act(action);
            }
        }

        /** `outcome` (paused): null for a pause, else nothing_recorded | no_speech | failed | full. */
        void render(String next, String outcome, String problem) {
            boolean entered = !phase.equals(next);
            phase = next;
            boolean recording = next.equals("recording"), paused = next.equals("paused");
            // View-owned: only while this window is visible; an interruption keeps the work.
            setKeepScreenOn(!paused);
            if (entered) {
                lastSecond = Long.MIN_VALUE;
                readySeconds = 0;
            }
            scope.stage(DotScope.stageOf(next, outcome != null || problem != null, lastSecond >= 0));
            elapsed.setVisibility(recording ? VISIBLE : GONE);
            if (!recording) elapsed.setText("");
            cancel.setVisibility(recording || paused ? VISIBLE : INVISIBLE);
            cancel.set("close", "Cancel", "Cancel and discard recording", false, "discard");
            back.setContentDescription(recording ? "Back to keyboard, keep recording"

                    : paused ? "Back to keyboard, keep the paused recording" : "Back to keyboard, keep dictation");
            skip.setVisibility(next.equals("cleaning") ? VISIBLE : GONE);
            stop.setVisibility(next.equals("transcribing") ? VISIBLE : GONE);
            title.setText(switch (next) {
                case "recording" -> lastSecond >= 0 ? "Listening" : "Starting microphone…";
                case "paused" -> "Paused";
                case "cleaning" -> "Cleaning up…";
                case "saving" -> "Saving…";
                default -> DictationRow.transcribing(view.optInt("percent"));
            });
            String line = paused ? problem : recording ? progress() : null;
            status.setText(line == null ? "" : line);
            status.setTextColor("failed".equals(outcome) ? theme.danger : theme.stripText);
            status.setVisibility(line == null ? GONE : VISIBLE);
            boolean again = "nothing_recorded".equals(outcome) || "no_speech".equals(outcome);
            boolean retry = "failed".equals(outcome) || "full".equals(outcome) || "no_speech".equals(outcome);
            if (recording) {
                left.set("pause", "Pause", "Pause recording", false, "pause");
                right.set("check", "Done", "Done, stop and transcribe", true, "stop");
            } else if (paused) {
                left.set("mic", again ? "Speak again" : "Resume", again ? "Speak again" : "Resume recording", !retry, "resume");
                right.set("check", retry ? "Retry" : "Finish",
                        retry ? "Retry transcription" : "Finish and transcribe the recording", retry, "transcribe");
            }
            // Positions stay: nothing recorded cannot be transcribed, a full recording not extended.
            left.setVisibility(recording || paused && !"full".equals(outcome) ? VISIBLE : INVISIBLE);
            right.setVisibility(recording || paused && !"nothing_recorded".equals(outcome) ? VISIBLE : INVISIBLE);
        }

        private String progress() {
            return readySeconds == 0 ? null : "Transcribed through " + DictationRow.elapsed(readySeconds);
        }

        void feedback(long seconds, float db, int processed) {
            if (!phase.equals("recording")) return;
            if (processed != readySeconds) {
                readySeconds = processed;
                status.setText(progress());
                status.setVisibility(readySeconds == 0 ? GONE : VISIBLE);
            }
            if (seconds != lastSecond) {
                title.setText(seconds >= 0 ? "Listening" : "Starting microphone…");
                elapsed.setText(seconds < 0 ? "" : String.format(Locale.ROOT, "%d:%02d", seconds / 60, seconds % 60));
                lastSecond = seconds;
                scope.stage(DotScope.stageOf(phase, false, seconds >= 0));
            }
            if (seconds >= 0) scope.loudness(db);
        }

        void dispose() { setKeepScreenOn(false); }
    }

    /** A round control with its label below, one touch target with one spoken name. */
    private final class Control extends LinearLayout {
        private final ImageView circle = new ImageView(ctx);
        private final TextView label = Ui.label(ctx, "", 13, theme.stripText);
        private String action;

        Control() {
            super(ctx);
            setOrientation(VERTICAL);
            setGravity(Gravity.CENTER_HORIZONTAL);
            setMinimumWidth(dp(48));
            setClickable(true);
            setFocusable(true);
            circle.setPadding(dp(16), dp(16), dp(16), dp(16));
            circle.setScaleType(ImageView.ScaleType.FIT_XY);
            circle.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            circle.setDuplicateParentStateEnabled(true);
            circle.setForeground(ctx.getDrawable(Ui.themeRes(ctx, android.R.attr.selectableItemBackgroundBorderless)));
            addView(circle, new LayoutParams(dp(CIRCLE_DP), dp(CIRCLE_DP)));
            label.setGravity(Gravity.CENTER);
            label.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            LayoutParams below = new LayoutParams(WRAP, WRAP);
            below.topMargin = dp(6);
            addView(label, below);
            setOnClickListener(v -> { if (action != null && capture != null) capture.run(action); });
        }

        /** `filled`: the recommended action, in the accent colour. */
        void set(String icon, String text, String description, boolean filled, String run) {
            action = run;
            GradientDrawable fill = new GradientDrawable();
            fill.setShape(GradientDrawable.OVAL);
            fill.setColor(filled ? theme.accent : theme.key);
            circle.setBackground(fill);
            circle.setImageDrawable(new Icons.IconDrawable(icon, filled ? theme.onAccent : theme.keyText));
            label.setText(text);
            setContentDescription(description);
        }
    }
}
