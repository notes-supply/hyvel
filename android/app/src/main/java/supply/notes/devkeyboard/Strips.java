package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.os.Build;
import android.text.TextPaint;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

/** The toolbar sits above suggestions or shares their row in compact mode. */
final class Strips {
    private static final int MATCH = ViewGroup.LayoutParams.MATCH_PARENT, WRAP = ViewGroup.LayoutParams.WRAP_CONTENT;
    /** Every mark beside the suggestions. */
    private static final int MARK_DP = 44;
    private final Context ctx;
    private final KeyboardService host;
    private final float density;
    private Theme theme;

    private ToolPill pill;
    final SlideRow toolbarRow;
    final FrameLayout suggestionRow;
    private final Tools tools;
    private final LinearLayout strip, content, slots;
    /** Autofill chips: the scrolling ones, and the pinned ones fixed at the row's end. */
    private final LinearLayout inlineViews, inlinePinned;
    private final SlideRow slotScroll, inlineScroll;
    private final IconButton mic, privateMark, datasetMark, expand;
    /** What was just copied; in a password field, the password manager. */
    private final TextView offer, link;
    private final TextView notice;
    private final DictationRow dictationRow;

    private JSONObject status = new JSONObject();
    private JSONArray candidates = new JSONArray();
    private int autocorrect = -1;
    private long candidateStrip;
    private boolean panelMode, voiceMode, hasInline;
    /** The password manager's name in a password field (null: elsewhere). */
    private String managerLabel;
    /** What each part last rendered (null: render again). */
    private String slotState, toolbarState, controlState;
    private String toolIds = "";

    Strips(Context ctx, KeyboardService host, Theme theme) {
        this.ctx = ctx;
        this.host = host;
        this.theme = theme;
        density = ctx.getResources().getDisplayMetrics().density;

        tools = new Tools(ctx);
        toolbarRow = new SlideRow(ctx, 20);
        toolbarRow.addView(tools, WRAP, MATCH);
        // Tap: the typing-log controls, or resume a held pause. Hold: pause
        // for 15 minutes (the core's dataset_hold; haptic from the long click).
        datasetMark = new IconButton(ctx, "record", null, v -> {
            if (status.optString("dataset").equals("held")) hold(false);
            else host.openSettings("dataset");
        });
        datasetMark.setOnLongClickListener(v -> hold(true));
        datasetMark.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override public void onInitializeAccessibilityNodeInfo(View v, AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(v, info);
                info.setContentDescription(datasetDescription());
                info.addAction(new AccessibilityNodeInfo.AccessibilityAction(
                        AccessibilityNodeInfo.ACTION_LONG_CLICK, "Pause recording for 15 minutes"));
            }
        });
        privateMark = new IconButton(ctx, "shield", "Private mode on. Turn off", v -> host.toolbar("private"));
        mic = new IconButton(ctx, "mic", "Voice input", v -> host.toolbar("voice"));
        expand = new IconButton(ctx, "list", "Show all conversions", null);
        expand.setVisibility(View.GONE);
        slots = new LinearLayout(ctx);
        slots.setOrientation(LinearLayout.HORIZONTAL);
        slots.setGravity(Gravity.CENTER);
        slotScroll = new SlideRow(ctx, 16);
        slotScroll.setHorizontalScrollBarEnabled(true);
        slotScroll.addView(slots, WRAP, MATCH);
        slotScroll.addOnLayoutChangeListener((v, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
            if (right - left != oldRight - oldLeft) sizeCandidateSlots();
        });
        inlineViews = new LinearLayout(ctx);
        inlineViews.setGravity(Gravity.CENTER_VERTICAL);
        inlineScroll = new SlideRow(ctx, 0);
        inlineScroll.setHorizontalScrollBarEnabled(true);
        inlineScroll.addView(inlineViews);
        inlineScroll.getViewTreeObserver().addOnScrollChangedListener(this::clipInlineViews);
        inlineScroll.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> clipInlineViews());
        inlineViews.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> clipInlineViews());
        inlinePinned = new LinearLayout(ctx);
        inlinePinned.setGravity(Gravity.CENTER_VERTICAL);
        // A filled chip, as Space's correction is (coloured by applyTheme).
        offer = new TextView(ctx);
        offer.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 14);
        offer.setSingleLine(true);
        offer.setEllipsize(TextUtils.TruncateAt.END);
        offer.setGravity(Gravity.CENTER_VERTICAL);
        offer.setPadding(dp(10), 0, dp(12), 0);
        offer.setCompoundDrawablePadding(dp(6));
        offer.setOnClickListener(v -> {
            JSONObject copy = status.optJSONObject("copied");
            if (copy != null) host.clipboardPaste(copy.optLong("id"), "original");
            else host.openPasswordManager();
        });
        strip = new LinearLayout(ctx);
        strip.setGravity(Gravity.CENTER_VERTICAL);
        content = new LinearLayout(ctx);
        content.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams offerSize = new LinearLayout.LayoutParams(WRAP, dp(30));
        offerSize.setMargins(dp(4), 0, dp(4), 0);
        content.addView(offer, offerSize);
        link = Ui.action(ctx, "", 14, theme.accent, "", null);
        link.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 14);
        link.setSingleLine();
        content.addView(link, WRAP, MATCH);
        content.addView(slotScroll, new LinearLayout.LayoutParams(0, MATCH, 1));
        content.addView(inlineScroll, new LinearLayout.LayoutParams(0, MATCH, 1));
        content.addView(inlinePinned, WRAP, MATCH);
        content.addView(expand, dp(MARK_DP), MATCH);
        strip.addView(content, new LinearLayout.LayoutParams(0, MATCH, 1));
        for (View mark : new View[] {privateMark, datasetMark, mic}) strip.addView(mark, dp(MARK_DP), MATCH);
        notice = new TextView(ctx);
        notice.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        notice.setPadding(dp(14), dp(2), dp(14), dp(2));
        notice.setGravity(Gravity.CENTER_VERTICAL);
        notice.setMaxLines(2);
        notice.setEllipsize(TextUtils.TruncateAt.END);
        notice.setVisibility(View.GONE);
        notice.setClickable(true);
        notice.setOnClickListener(v -> hideNotice());
        notice.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        dictationRow = new DictationRow(ctx, host, theme);
        dictationRow.setVisibility(View.GONE);
        suggestionRow = new FrameLayout(ctx);
        suggestionRow.addView(strip, MATCH, MATCH);
        suggestionRow.addView(dictationRow, MATCH, MATCH);
        suggestionRow.addView(notice, MATCH, MATCH);
        applyTheme(theme);
    }

    private boolean hold(boolean on) {
        host.session("dataset_hold", "hold", on, "time", SessionClock.now());
        return true;
    }

    private String datasetDescription() {
        switch (status.optString("dataset", "off")) {
            case "recording": return "Typing log recording. Open controls";
            case "held":
                long left = status.optLong("dataset_until") - SessionClock.now();
                return "Typing log paused, resumes in " + Math.max(1, (left + 59_999) / 60_000)
                        + " min. Tap to resume now";
            default: return "Typing log on, not recording in this field. Open controls";
        }
    }

    /** Move the two existing sets of controls only when the preference changes. */
    void setCompactToolbar(boolean compact) {
        if (compact == (pill != null)) return;
        if (compact) {
            toolbarRow.removeView(tools);
            strip.removeView(content);
            pill = new ToolPill(ctx, content, tools);
            pill.theme(theme);
        } else {
            pill.release();
            strip.removeView(pill);
            pill = null;
            toolbarRow.addView(tools, WRAP, MATCH);
        }
        View center = compact ? pill : content;
        center.setVisibility(panelMode ? View.GONE : View.VISIBLE);
        strip.addView(center, 0, new LinearLayout.LayoutParams(0, MATCH, 1));
        updateSuggestionVisibility();
    }

    void closeTools(boolean animate) {
        if (pill != null) pill.close(animate);
    }

    View languageAnchor() { return tools.findViewWithTag("language"); }

    /** A panel borrows the strip unless it has a notice, a draft or privacy controls. */
    void setPanelMode(boolean on) {
        if (panelMode == on) return;
        panelMode = on;
        if (on) closeTools(false);
        (pill == null ? content : pill).setVisibility(on ? View.GONE : View.VISIBLE);
        render();
        updateSuggestionVisibility();
    }

    void setVoiceMode(boolean on) {
        if (voiceMode == on) return;
        voiceMode = on;
        if (on) closeTools(false);
        render();
        updateSuggestionVisibility();
    }

    int reclaimedHeight() {
        int rows = suggestionRow.getVisibility() == View.GONE ? 1 : 0;
        if (pill == null && toolbarRow.getVisibility() == View.GONE) rows++;
        return rows * dp(Theme.STRIP_DP);
    }

    private void updateSuggestionVisibility() {
        toolbarRow.setVisibility(pill == null && !panelMode && !voiceMode ? View.VISIBLE : View.GONE);
        boolean relevant = !status.optString("voice", "idle").equals("idle")
                || status.optBoolean("private") || notice.getVisibility() == View.VISIBLE;
        // A minimized draft keeps its voice controls above the keys.
        int visibility = (voiceMode && notice.getVisibility() != View.VISIBLE) || (panelMode && !relevant)
                ? View.GONE : View.VISIBLE;
        suggestionRow.setVisibility(visibility);
    }

    void applyTheme(Theme t) {
        theme = t;
        slotState = toolbarState = controlState = null;
        if (pill != null) pill.theme(t);
        toolbarRow.setBackgroundColor(t.background);
        for (SlideRow row : new SlideRow[] {toolbarRow, slotScroll, inlineScroll}) row.fade(t.background);
        suggestionRow.setBackgroundColor(t.background);
        notice.setBackgroundColor(t.background);
        notice.setTextColor(t.stripText);
        expand.setTint(t.stripText);
        privateMark.setTint(t.accent);
        datasetMark.setTint(t.accent);
        mic.setTint(t.stripText);
        offer.setBackground(Ui.rounded(t.chip, 0, dp(15), 0));
        offer.setTextColor(t.stripText);
        link.setTextColor(t.accent);
        dictationRow.applyTheme(t);
        render();
    }

    /** Shows `text` over the suggestion strip (same height; tap to dismiss). */
    void showNotice(String text) {
        notice.setText(text);
        notice.setContentDescription(text + ". Tap to dismiss");
        notice.setVisibility(View.VISIBLE);
        syncStrip();
        updateSuggestionVisibility();
    }

    void hideNotice() {
        notice.setVisibility(View.GONE);
        notice.setText("");
        syncStrip();
        updateSuggestionVisibility();
    }

    void setStatus(JSONObject s) {
        status = s;
        render();
        updateSuggestionVisibility();
    }

    void setCandidates(JSONArray items, int autocorrectIndex, long stripId) {
        boolean changed = candidateStrip != stripId;
        if (candidates != items) slotState = null;
        candidates = items;
        autocorrect = autocorrectIndex;
        candidateStrip = stripId;
        // Keep the latest slate for return to letters, without constructing
        // candidate views or posting scroll work behind the emoji surface.
        if (panelMode) return;
        renderSlots();
        updateSuggestionVisibility();
        if (changed) {
            // A new slate begins with the core's highest-ranked visible items,
            // even if the preceding slate was scrolled into its overflow.
            slotScroll.scrollTo(0, 0);
            slotScroll.post(() -> {
                if (candidateStrip == stripId) slotScroll.scrollTo(0, 0);
            });
        }
    }

    /** Autofill chips: `scrolling` in the row, `pinned` fixed at its end (Android forbids scrolling them). */
    void setInlineViews(java.util.List<View> scrolling, java.util.List<View> pinned) {
        hasInline = !scrolling.isEmpty() || !pinned.isEmpty();
        if (hasInline) closeTools(false);
        place(inlineViews, scrolling);
        place(inlinePinned, pinned);
        inlineScroll.scrollTo(0, 0);
        render();
        clipInlineViews();
    }

    /** Opaque provider-owned views: their layout and click/auth actions are kept. */
    private void place(LinearLayout row, java.util.List<View> views) {
        row.removeAllViews();
        for (View view : views) {
            if (view.getParent() instanceof ViewGroup) ((ViewGroup) view.getParent()).removeView(view);
            LinearLayout.LayoutParams lp = view.getLayoutParams() == null
                    ? new LinearLayout.LayoutParams(WRAP, WRAP)
                    : new LinearLayout.LayoutParams(view.getLayoutParams());
            lp.setMargins(dp(4), 0, dp(4), 0);
            row.addView(view, lp);
        }
    }

    /** A password field's button (null: not a password field). */
    void setPasswordManager(String label) {
        managerLabel = label;
        render();
    }

    private void clipInlineViews() {
        for (int i = 0; i < inlineViews.getChildCount(); i++) {
            View view = inlineViews.getChildAt(i);
            android.graphics.Rect visible = new android.graphics.Rect();
            if (!view.getLocalVisibleRect(visible)) visible.setEmpty();
            // InlineContentView propagates this clip to its remote surface.
            view.setClipBounds(visible);
        }
    }

    private int dp(float v) { return Math.round(v * density); }

    private void render() {
        if (!panelMode) renderTools();
        renderSlots();
        boolean priv = status.optBoolean("private");
        String voice = status.optString("voice", "idle");
        boolean draft = !voice.equals("idle");
        boolean showInline = hasInline && !panelMode && !voiceMode;
        slotScroll.setVisibility(showInline ? View.GONE : View.VISIBLE);
        inlineScroll.setVisibility(showInline ? View.VISIBLE : View.GONE);
        inlinePinned.setVisibility(showInline ? View.VISIBLE : View.GONE);
        String dataset = status.optString("dataset", "off");
        JSONObject copy = status.optJSONObject("copied");
        boolean address = host.editorKind == 7 && !priv;
        String nextControlState = address + "/" + showInline + "/" + panelMode + "/" + voiceMode + "/" + priv + "/" + voice + "/"
                + status.optBoolean("voice_available", false) + "/" + dataset + "/" + copy + "/" + managerLabel;
        if (nextControlState.equals(controlState)) return;
        controlState = nextControlState;
        // What was just copied (never in a password field), or there the
        // password manager, before the candidates; autofill chips replace it.
        String label = copy != null ? copy.optString("label", null) : managerLabel;
        boolean available = !showInline && !panelMode && !voiceMode;
        boolean shortcut = address || copy != null && copy.has("link");
        offer.setMaxWidth(dp(shortcut ? 108 : 200));
        offer.setVisibility(label != null && available ? View.VISIBLE : View.GONE);
        link.setVisibility(shortcut && available ? View.VISIBLE : View.GONE);
        if (shortcut) {
            String name = address ? "Copy clean link" : copy.optString("link");
            link.setText(name);
            boolean preview = name.equals("sharing.sh");
            link.setContentDescription(address ? name : "Paste " + name + (preview ? ". Hold for preview options" : ""));
            long id = address ? 0 : copy.optLong("id");
            link.setOnLongClickListener(preview ? v -> {
                host.clipboardPaste(id, "preview_shortcut");
                return true;
            } : null);
            link.setLongClickable(preview);
            link.setOnClickListener(v -> {
                if (address) host.copyAddress();
                else host.clipboardPaste(id, "shortcut");
            });
        }
        offer.setText(label);
        offer.setContentDescription(label == null ? null : (copy != null ? "Paste what you copied: " : "Open ") + label);
        Ui.leading(offer, copy != null ? "paste" : "key", theme.stripText);
        privateMark.setVisibility(priv ? View.VISIBLE : View.GONE);
        // Keep the log controls in reach while the tools are folded away.
        datasetMark.setVisibility(dataset.equals("off") ? View.GONE : View.VISIBLE);
        datasetMark.setIcon(dataset.equals("held") ? "pause" : "record");
        datasetMark.setAlpha(dataset.equals("paused") ? 0.45f : 1f);
        datasetMark.setContentDescription(datasetDescription());
        // Starts a dictation; a draft has the dictation row in the strip's place.
        mic.setVisibility(!showInline && !panelMode && !draft ? View.VISIBLE : View.GONE);
        mic.setAlpha(status.optBoolean("voice_available", false) ? 1f : 0.55f);
    }

    /** The core's dictation projection: a draft behind the keys takes this row (null: none). */
    void setDictation(JSONObject view) {
        boolean row = view != null && !view.optBoolean("open");
        if (row) dictationRow.render(view);
        dictationRow.setVisibility(row ? View.VISIBLE : View.GONE);
        syncStrip();
        updateSuggestionVisibility();
    }

    void dictationFeedback(long seconds, float db, int processed) { dictationRow.feedback(seconds, db, processed); }

    /** The candidates show unless a notice or the dictation row covers them. */
    private void syncStrip() {
        boolean covered = notice.getVisibility() == View.VISIBLE || dictationRow.getVisibility() == View.VISIBLE;
        if (covered) closeTools(false);
        strip.setVisibility(covered ? View.INVISIBLE : View.VISIBLE);
    }

    /** The toolbar row from the core's presentation (order, icons, spoken names, states). */
    private void renderTools() {
        JSONArray items = status.optJSONArray("toolbar");
        boolean split = status.optBoolean("split");
        String next = items == null ? "" : split + "/" + items;
        if (next.equals(toolbarState)) return;
        toolbarState = next;
        if (items == null) items = new JSONArray();
        StringBuilder order = new StringBuilder().append(split);
        for (int i = 0; i < items.length(); i++) order.append('/').append(items.optJSONObject(i).optString("id"));
        // Typing only dims and lights Undo and Redo. Keep the buttons, and with them the scroll position.
        if (!order.toString().equals(toolIds)) {
            toolIds = order.toString();
            tools.removeAllViews();
            for (int i = 0; i < items.length(); i++) addTool(items.optJSONObject(i).optString("id"), split);
        }
        for (int i = 0; i < items.length(); i++) {
            JSONObject it = items.optJSONObject(i);
            boolean active = it.optBoolean("active");
            IconButton b = tools.findViewWithTag(it.optString("id"));
            b.setIcon(it.optString("icon"));
            b.setContentDescription(it.optString("spoken"));
            b.setTint(active ? theme.accent : theme.stripText);
            b.setBadge(it.has("badge") ? it.optString("badge") : null);
            b.setActive(active, theme);
            b.setAlpha(it.optBoolean("dimmed") ? 0.45f : 1f);
        }
    }

    private void addTool(String id, boolean split) {
        // Leave spare space at the hinge, keeping both groups within reach.
        if (split && id.equals("language"))
            tools.addView(new android.widget.Space(ctx), new LinearLayout.LayoutParams(0, 1, 1));
        IconButton b = new IconButton(ctx, null, null, v -> host.toolbar(id));
        b.setTag(id);
        if (id.equals("paste")) b.setOnLongClickListener(v -> host.pasteShareLink());
        if (id.equals("language")) b.setOnLongClickListener(v -> host.languageMenu());
        tools.addView(b, 0, MATCH);
    }

    private void updateExpand() {
        expand.setVisibility(!panelMode && !voiceMode && !hasInline && candidates.length() > 3
                && ConversionPanel.hasChoices(candidates) ? View.VISIBLE : View.GONE);
    }

    private void renderSlots() {
        updateExpand();
        String voice = status.optString("voice", "idle");
        // One bounded presentation key, not a cache of past slates. The
        // strip ID is part of the key because listeners must retain the ID
        // of the slate that produced them, including stale queued clicks.
        String next = panelMode ? "panel/" + voice + "/" + status.optBoolean("private")
                : "candidates/" + candidateStrip + "/" + autocorrect;
        if (next.equals(slotState)) return;
        slotState = next;
        slots.removeAllViews();
        if (panelMode) {
            if (status.optBoolean("private")) {
                TextView t = new TextView(ctx);
                t.setText("Private mode");
                t.setGravity(Gravity.CENTER);
                t.setTypeface(Theme.inter(ctx, 450));
                t.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 16);
                t.setTextColor(theme.stripText);
                t.setMinHeight(dp(44));
                t.setContentDescription("Private mode");
                t.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
                slots.addView(t);
            }
            return;
        }
        int n = candidates.length();
        final long shownStrip = candidateStrip;
        boolean converting = ConversionPanel.hasChoices(candidates);
        if (converting) {
            expand.setContentDescription("Show all " + n + " conversions");
            expand.setOnClickListener(v -> host.expandConversions(shownStrip));
        }
        // Only build the first screen and a few more for horizontal scrolling.
        // The full set of homophones is built on demand.
        for (int i = 0; i < Math.min(n, 8); i++) {
            JSONObject c = candidates.optJSONObject(i);
            if (c == null) continue;
            final int index = i;
            String word = c.optString("text");
            String kind = c.optString("kind");
            // hex's strip: what was typed in quotes, Space's correction in a filled chip.
            boolean firstChoice = i == 0 && converting;
            Word slot = new Word(ConversionPanel.label(word, kind), i == autocorrect || firstChoice);
            slot.setContentDescription((kind.equals("segment") ? "Convert first part to "
                    : firstChoice ? "Space accepts " : i == autocorrect ? "Auto-correction "
                    : kind.equals("prediction") ? "Next word " : "Suggestion ") + word
                    + (n > 3 ? ", " + (i + 1) + " of " + n : ""));
            slot.setForeground(ctx.getDrawable(Ui.themeRes(ctx, android.R.attr.selectableItemBackground)));
            // Names the strip the user saw: a strip changed since (e.g. a
            // suppression retired an item) is not picked from.
            slot.setOnClickListener(v -> host.session("pick_candidate", "index", index, "strip", shownStrip));
            if (!converting) slot.setOnLongClickListener(v -> {
                host.wordMenu(v, index, shownStrip);
                return true;
            });
            // A divider only between two words, never beside the chip.
            if (i > 0) slots.addView(divider(i == autocorrect || i - 1 == autocorrect || (i == 1 && converting)));
            slots.addView(slot, 0, MATCH);
        }
        sizeCandidateSlots();
    }

    /**
     * The first three slots share the viewport by their words' widths (at
     * least 56 dp each), so a short word leaves the room a long one needs;
     * more scroll at their own width (hex's StripView.weigh).
     */
    private void sizeCandidateSlots() {
        if (panelMode) return;
        boolean conversions = ConversionPanel.hasChoices(candidates);
        int available = slotScroll.getWidth() - slotScroll.getPaddingLeft() - slotScroll.getPaddingRight();
        int[] widths = new int[slots.getChildCount()];
        int[] minimum = new int[3];
        int tapWidth = dp(conversions ? 48 : 56);
        int words = 0, dividers = 0;
        for (int i = 0; i < slots.getChildCount(); i++) {
            View child = slots.getChildAt(i);
            if (!(child instanceof Word word)) {
                if (words < 3) dividers += child.getLayoutParams().width;
                continue;
            }
            widths[words] = Math.max(word.natural, tapWidth);
            if (!conversions && words < 3) {
                minimum[words] = Math.max(word.smallest, tapWidth);
            }
            words++;
        }
        if (!conversions) fitSuggestions(available - dividers, widths, minimum, Math.min(3, words));
        words = 0;
        for (int i = 0; i < slots.getChildCount(); i++) {
            View child = slots.getChildAt(i);
            if (!(child instanceof Word)) continue;
            int width = widths[words++];
            ViewGroup.LayoutParams lp = child.getLayoutParams();
            if (lp.width != width) {
                lp.width = width;
                child.setLayoutParams(lp);
            }
        }
    }

    // Scroll at natural widths if the words can't all fit. Otherwise shrink
    // only the space above each minimum, or expand in proportion to width.
    static void fitSuggestions(int room, int[] widths, int[] minimum, int count) {
        int natural = 0, required = 0;
        for (int i = 0; i < count; i++) {
            natural += widths[i];
            required += minimum[i];
        }
        if (room < required) return;
        boolean shrink = room < natural;
        int total = shrink ? natural - required : natural;
        if (shrink) room -= required;
        for (int i = 0; i < count; i++) {
            int base = shrink ? minimum[i] : 0;
            int weight = widths[i] - base;
            if (weight == 0) continue;
            int share = Math.round(room * ((float) weight / total));
            widths[i] = base + share;
            room -= share;
            total -= weight;
        }
    }

    private View divider(boolean hidden) {
        View d = new View(ctx);
        d.setBackgroundColor(theme.divider);
        d.setVisibility(hidden ? View.INVISIBLE : View.VISIBLE);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(dp(1), dp(20));
        lp.gravity = Gravity.CENTER_VERTICAL;
        d.setLayoutParams(lp);
        return d;
    }

    /** One tap target per candidate, still bound to the generation that displayed it.
     * Fit the single line once at its final width, outside measurement and drawing. */
    private final class Word extends View {
        private static final float SIZE = 16, MIN = 12;
        final int natural, smallest;
        private final TextPaint paint = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        private final String label;
        private final boolean chip;
        private String visible = "";
        private float halfWidth, baseline;

        Word(String label, boolean chip) {
            super(ctx);
            this.label = label;
            this.chip = chip;
            paint.setTypeface(Theme.inter(ctx, 450));
            paint.setTextAlign(Paint.Align.CENTER);
            natural = (int) Math.ceil(widthAt(SIZE));
            smallest = (int) Math.ceil(widthAt(MIN));
        }

        private float widthAt(float size) {
            paint.setTextSize(size * density);
            return paint.measureText(label) + 2 * dp(10);
        }

        @Override protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
            paint.setTextSize(SIZE * density);
            float size = SIZE, measured = natural;
            while (measured > width && size > MIN) measured = widthAt(size -= .5f);
            visible = measured <= width ? label : TextUtils.ellipsize(label, paint,
                    Math.max(0, width - 2 * dp(10)), TextUtils.TruncateAt.END).toString();
            if (chip) halfWidth = Math.min(width / 2f, paint.measureText(visible) / 2 + dp(10));
            baseline = (height - paint.ascent() - paint.descent()) / 2;
        }

        @Override protected void onDraw(Canvas canvas) {
            float x = getWidth() / 2f, y = getHeight() / 2f;
            if (chip) {
                float radius = dp(15);
                paint.setColor(theme.chip);
                canvas.drawRoundRect(x - halfWidth, y - radius, x + halfWidth, y + radius,
                        radius, radius, paint);
            }
            paint.setColor(theme.stripText);
            canvas.drawText(visible, x, baseline, paint);
        }
    }

    /**
     * Android leaves keyboards out of its touch boost and rates a small view
     * at 60 Hz, so a dragged row stutters on a faster screen. This asks for the
     * full rate, and only counts in frames where the view itself redraws.
     */
    static <V extends View> V fullRate(V view) {
        if (Build.VERSION.SDK_INT >= 35) view.setRequestedFrameRate(View.REQUESTED_FRAME_RATE_CATEGORY_HIGH);
        return view;
    }

    /** A row that slides sideways under faded edges. */
    static final class SlideRow extends HorizontalScrollView {
        private int background;

        SlideRow(Context c, int fadeDp) {
            super(c);
            setFillViewport(fadeDp > 0);
            setHorizontalScrollBarEnabled(false);
            setHorizontalFadingEdgeEnabled(fadeDp > 0);
            setFadingEdgeLength(Ui.dp(c, fadeDp));
            // A short row is mostly at one end. Android's stretch there redraws all of it through a layer.
            setOverScrollMode(OVER_SCROLL_NEVER);
            fullRate(this);
        }

        void fade(int color) {
            background = color;
            invalidate();
        }

        /** Knowing the colour, Android paints the fade instead of drawing the row through an offscreen layer. */
        @Override public int getSolidColor() { return background; }
    }

    /** Tools of one width, like the keys below them. */
    static final class Tools extends LinearLayout {
        /** Ten tools fit a phone; at the hinge both groups stay near the thumbs. */
        private static final int MIN_DP = 40, SPLIT_DP = 56;

        Tools(Context c) {
            super(c);
            setGravity(Gravity.CENTER);
        }

        /** An even share of the room, or a width that leaves half a tool showing where the rest scrolls. */
        static int cell(int room, int count, int min) {
            if (count * min <= room) return room / Math.max(1, count);
            int whole = Math.max(1, (int) (room / (float) min - .5f));
            return (int) (room / (whole + .5f));
        }

        @Override protected void onMeasure(int widthSpec, int heightSpec) {
            int count = 0;
            for (int i = 0; i < getChildCount(); i++) if (getChildAt(i) instanceof IconButton) count++;
            int cell = cell(MeasureSpec.getSize(widthSpec), count, Ui.dp(getContext(), MIN_DP));
            if (count < getChildCount()) cell = Math.min(cell, Ui.dp(getContext(), SPLIT_DP));
            for (int i = 0; i < getChildCount(); i++)
                if (getChildAt(i) instanceof IconButton b) b.getLayoutParams().width = cell;
            super.onMeasure(widthSpec, heightSpec);
        }
    }

    /** An icon from the catalog with an optional text badge (the language code). */
    static final class IconButton extends View {
        private String icon;
        private String badge;
        private int tint = 0xFF888888;
        private boolean active;
        private int activeFill;
        private int fill;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final float density;

        IconButton(Context c, String icon, String description, View.OnClickListener l) {
            super(c);
            this.icon = icon;
            density = c.getResources().getDisplayMetrics().density;
            setContentDescription(description);
            setClickable(true);
            setFocusable(true);
            setOnClickListener(l);
            setBackgroundResource(Ui.themeRes(c, android.R.attr.selectableItemBackgroundBorderless));
            paint.setTextAlign(Paint.Align.CENTER);
            paint.setTypeface(Typeface.DEFAULT_BOLD);
        }

        void setIcon(String token) {
            icon = token;
            invalidate();
        }

        void setTint(int c) {
            tint = c;
            invalidate();
        }

        void setBadge(String b) {
            badge = b;
            invalidate();
        }

        /** A filled circle behind the icon (the recommended action), 0 for none. */
        void setFill(int color) {
            fill = color;
            invalidate();
        }

        void setActive(boolean on, Theme t) {
            active = on;
            // Toggle tools (one-handed, text editing, recording) say their state.
            setStateDescription(on ? "On" : null);
            activeFill = t.accent & 0xFFFFFF | (t.dark ? 0x33 : 0x22) << 24;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas c) {
            float cx = getWidth() / 2f, cy = getHeight() / 2f;
            if (active) {
                float half = Math.min(20 * density, cx - 2 * density);
                paint.setColor(activeFill);
                c.drawRoundRect(cx - half, cy - 16 * density, cx + half, cy + 16 * density,
                        12 * density, 12 * density, paint);
            }
            if (fill != 0) {
                paint.setColor(fill);
                c.drawCircle(cx, cy, 18 * density, paint);
            }
            float size = (fill != 0 ? 18 : 22) * density;
            if (badge == null) {
                Icons.draw(c, icon, cx, cy, size, tint);
                return;
            }
            // Cut the badge's corner out of the icon, which stays centred like its neighbours.
            paint.setTextSize(9 * density);
            float x = cx + 8 * density, base = cy + 12 * density, half = paint.measureText(badge) / 2 + 1.5f * density;
            c.save();
            c.clipOutRect(x - half, base - 8.5f * density, x + half, base + 2 * density);
            Icons.draw(c, icon, cx, cy, size, tint);
            c.restore();
            paint.setColor(tint);
            c.drawText(badge, x, base, paint);
        }
    }
}
