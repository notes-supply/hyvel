package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Typeface;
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

/**
 * The two rows above the keys, each with one job: the toolbar (the
 * configured tools in order, rendered from the core's toolbar presentation;
 * scrolls when full; the typing-log mark at its end) and the suggestion strip
 * (candidates, the private-mode mark and the microphone, what was just
 * copied, autofill chips, a password field's password manager; a dictation draft
 * puts {@link DictationRow} in the candidates' place while the keys type on).
 * Suggestions never replace the toolbar and vice versa. Emoji and clipboard
 * temporarily borrow irrelevant strip space; voice, privacy and notices
 * retain their fixed-height row.
 */
final class Strips {
    private static final int MATCH = ViewGroup.LayoutParams.MATCH_PARENT, WRAP = ViewGroup.LayoutParams.WRAP_CONTENT;
    private final Context ctx;
    private final KeyboardService host;
    private final float density;
    private Theme theme;

    final LinearLayout toolbarRow;
    final FrameLayout suggestionRow;
    /** Autofill chips: the scrolling ones, and the pinned ones fixed at the row's end. */
    private final LinearLayout tools, strip, slots, inlineViews, inlinePinned;
    private final HorizontalScrollView slotScroll, inlineScroll;
    private final IconButton chevron, mic, privateMark, datasetMark, expand;
    /** What was just copied; in a password field, the password manager. */
    private final TextView offer, link;
    private final TextView notice;
    private final DictationRow dictationRow;

    private JSONObject status = new JSONObject();
    private JSONArray candidates = new JSONArray();
    private int autocorrect = -1;
    private long candidateStrip;
    private boolean toolbarVisible, panelMode, voiceMode, hasInline;
    /** The password manager's name in a password field (null: elsewhere). */
    private String managerLabel;
    /** What each part last rendered (null: render again). */
    private String slotState, toolbarState, controlState;

    Strips(Context ctx, KeyboardService host, Theme theme, boolean toolbarVisible) {
        this.ctx = ctx;
        this.host = host;
        this.theme = theme;
        this.toolbarVisible = toolbarVisible;
        density = ctx.getResources().getDisplayMetrics().density;

        tools = new LinearLayout(ctx);
        tools.setOrientation(LinearLayout.HORIZONTAL);
        tools.setGravity(Gravity.CENTER_VERTICAL);
        HorizontalScrollView toolScroll = new HorizontalScrollView(ctx);
        toolScroll.setFillViewport(true);
        toolScroll.setHorizontalScrollBarEnabled(false);
        // A fading edge shows there is more to scroll to.
        toolScroll.setHorizontalFadingEdgeEnabled(true);
        toolScroll.setFadingEdgeLength(dp(28));
        toolScroll.addView(tools);
        toolbarRow = new LinearLayout(ctx);
        toolbarRow.setGravity(Gravity.CENTER_VERTICAL);
        toolbarRow.addView(toolScroll, new LinearLayout.LayoutParams(0, MATCH, 1));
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
        toolbarRow.addView(datasetMark, dp(44), dp(44));

        chevron = new IconButton(ctx, null, null, v -> {
            this.toolbarVisible = !this.toolbarVisible;
            showChevron();
            host.toolbarVisibilityChanged(this.toolbarVisible);
        });
        showChevron();
        privateMark = new IconButton(ctx, "shield", "Private mode on. Turn off", v -> host.toolbar("private"));
        mic = new IconButton(ctx, "mic", "Voice input", v -> host.toolbar("voice"));
        expand = new IconButton(ctx, "list", "Show all conversions", null);
        expand.setVisibility(View.GONE);
        slots = new LinearLayout(ctx);
        slots.setOrientation(LinearLayout.HORIZONTAL);
        slots.setGravity(Gravity.CENTER);
        slotScroll = new HorizontalScrollView(ctx);
        slotScroll.setHorizontalScrollBarEnabled(true);
        slotScroll.setHorizontalFadingEdgeEnabled(true);
        slotScroll.setFadingEdgeLength(dp(16));
        slotScroll.setFillViewport(true);
        slotScroll.addView(slots, WRAP, MATCH);
        slotScroll.addOnLayoutChangeListener((v, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
            if (right - left != oldRight - oldLeft) sizeCandidateSlots();
        });
        inlineViews = new LinearLayout(ctx);
        inlineViews.setGravity(Gravity.CENTER_VERTICAL);
        inlineScroll = new HorizontalScrollView(ctx);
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
        strip.addView(chevron, dp(44), dp(40));
        strip.addView(privateMark, dp(36), dp(40));
        LinearLayout.LayoutParams offerSize = new LinearLayout.LayoutParams(WRAP, dp(30));
        offerSize.setMargins(dp(4), 0, dp(4), 0);
        strip.addView(offer, offerSize);
        link = Ui.action(ctx, "", 14, theme.accent, "", null);
        link.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 14);
        link.setSingleLine();
        strip.addView(link, WRAP, MATCH);
        strip.addView(slotScroll, new LinearLayout.LayoutParams(0, MATCH, 1));
        strip.addView(inlineScroll, new LinearLayout.LayoutParams(0, MATCH, 1));
        strip.addView(inlinePinned, WRAP, MATCH);
        strip.addView(expand, dp(44), dp(44));
        strip.addView(mic, dp(48), dp(40));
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

    boolean toolbarVisible() { return toolbarVisible; }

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

    /**
     * A panel that is its own keyboard mode (emoji, clipboard) borrows the
     * toolbar and an irrelevant suggestion row; a dictation draft, private
     * mode or a notice keeps the suggestion row.
     */
    void setPanelMode(boolean on) {
        if (panelMode == on) return;
        panelMode = on;
        // The stored toolbar preference belongs to the normal keyboard. Its
        // tools remain intact while this temporary surface owns the space.
        chevron.setVisibility(on ? View.GONE : View.VISIBLE);
        ViewGroup.LayoutParams privateSize = privateMark.getLayoutParams();
        privateSize.width = dp(on ? 48 : 36);
        privateMark.setLayoutParams(privateSize);
        render();
        updateSuggestionVisibility();
    }

    void setVoiceMode(boolean on) {
        if (voiceMode == on) return;
        voiceMode = on;
        render();
        updateSuggestionVisibility();
    }

    int reclaimedHeightDp() {
        return (toolbarVisible && toolbarRow.getVisibility() == View.GONE ? Theme.TOOLBAR_DP : 0)
                + (suggestionRow.getVisibility() == View.GONE ? Theme.STRIP_DP : 0);
    }

    private void updateSuggestionVisibility() {
        boolean relevant = !status.optString("voice", "idle").equals("idle")
                || status.optBoolean("private") || notice.getVisibility() == View.VISIBLE;
        // A minimized dictation keeps both rows: the keyboard stays usable and
        // the voice button shows the waiting draft.
        int visibility = (voiceMode && notice.getVisibility() != View.VISIBLE) || (panelMode && !relevant)
                ? View.GONE : View.VISIBLE;
        if (suggestionRow.getVisibility() != visibility) {
            suggestionRow.setVisibility(visibility);
            host.suggestionVisibilityChanged();
        }
    }

    void applyTheme(Theme t) {
        theme = t;
        slotState = toolbarState = controlState = null;
        toolbarRow.setBackgroundColor(t.background);
        suggestionRow.setBackgroundColor(t.background);
        notice.setBackgroundColor(t.background);
        notice.setTextColor(t.stripText);
        chevron.setTint(t.stripSecondary);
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

    private void showChevron() {
        toolbarRow.setVisibility(toolbarVisible ? View.VISIBLE : View.GONE);
        chevron.setIcon(toolbarVisible ? "chevron_down" : "chevron_up");
        chevron.setContentDescription(toolbarVisible ? "Hide toolbar" : "Show toolbar");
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
        toolbarRow.setVisibility(!panelMode && !voiceMode && toolbarVisible ? View.VISIBLE : View.GONE);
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
        // Visible whenever recording is on, also where it is paused (private,
        // password or unsupported fields), so the user always knows.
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
        strip.setVisibility(covered ? View.INVISIBLE : View.VISIBLE);
    }

    /** The toolbar row from the core's presentation (order, icons, spoken names, states). */
    private void renderTools() {
        JSONArray items = status.optJSONArray("toolbar");
        boolean split = status.optBoolean("split");
        String next = items == null ? "" : split + "/" + items;
        if (next.equals(toolbarState)) return;
        toolbarState = next;
        tools.removeAllViews();
        if (items == null) return;
        for (int i = 0; i < items.length(); i++) {
            JSONObject it = items.optJSONObject(i);
            if (it == null) continue;
            String id = it.optString("id");
            // Leave spare space at the hinge, keeping both groups within reach.
            if (split && id.equals("language"))
                tools.addView(new android.widget.Space(ctx), new LinearLayout.LayoutParams(0, 1, 1));
            if (id.equals("settings") && i > 0) {
                View sep = new View(ctx);
                sep.setBackgroundColor(theme.divider);
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(dp(1), dp(22));
                lp.setMargins(dp(4), 0, dp(4), 0);
                tools.addView(sep, lp);
            }
            IconButton b = new IconButton(ctx, it.optString("icon"), it.optString("spoken"), v -> host.toolbar(id));
            if (id.equals("paste")) b.setOnLongClickListener(v -> host.pasteShareLink());
            if (id.equals("language")) {
                b.setTag(id);
                b.setOnLongClickListener(v -> host.languageMenu());
            }
            b.setTint(it.optBoolean("active") ? theme.accent : theme.stripText);
            b.setBadge(it.has("badge") ? it.optString("badge") : null);
            b.setActive(it.optBoolean("active"), theme);
            if (it.optBoolean("dimmed")) b.setAlpha(0.45f);
            tools.addView(b, new LinearLayout.LayoutParams(dp(52), dp(44)));
        }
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
                TextView t = new Word(ctx, "Private mode");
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
            Word w = new Word(ctx, ConversionPanel.label(word, kind));
            w.setTextColor(theme.stripText);
            boolean firstChoice = i == 0 && converting;
            if (i == autocorrect || firstChoice) w.setBackground(Ui.rounded(theme.chip, 0, dp(15), 0));
            FrameLayout slot = new FrameLayout(ctx);
            slot.addView(w, new FrameLayout.LayoutParams(WRAP, dp(30), Gravity.CENTER));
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
            if (!(child instanceof FrameLayout)) {
                if (words < 3) dividers += child.getLayoutParams().width;
                continue;
            }
            Word word = (Word) ((FrameLayout) child).getChildAt(0);
            widths[words] = Math.max((int) Math.ceil(word.natural()), tapWidth);
            if (!conversions && words < 3) {
                minimum[words] = Math.max((int) Math.ceil(word.smallest()), tapWidth);
            }
            words++;
        }
        if (!conversions) fitSuggestions(available - dividers, widths, minimum, Math.min(3, words));
        words = 0;
        for (int i = 0; i < slots.getChildCount(); i++) {
            View child = slots.getChildAt(i);
            if (!(child instanceof FrameLayout)) continue;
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

    /** The resource of the theme's touch feedback `attr`. */

    /**
     * A strip word in Inter at 16 dp (dp, not sp: the strip never crowds at a
     * larger system font), shrinking to 12 dp before it is ellipsized (hex's
     * StripText.kt).
     */
    private static final class Word extends TextView {
        private static final float SIZE = 16, MIN = 12;
        private final Paint measure = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final float density;

        Word(Context c, String text) {
            super(c);
            density = c.getResources().getDisplayMetrics().density;
            setText(text);
            setTypeface(Theme.inter(c, 450));
            setTextSize(TypedValue.COMPLEX_UNIT_DIP, SIZE);
            setGravity(Gravity.CENTER);
            setSingleLine(true);
            setEllipsize(TextUtils.TruncateAt.END);
            setIncludeFontPadding(false);
            int pad = Math.round(10 * density);
            setPadding(pad, 0, pad, 0);
            setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            measure.setTypeface(getTypeface());
        }

        float natural() { return widthAt(SIZE); }
        float smallest() { return widthAt(MIN); }

        private float widthAt(float size) {
            measure.setTextSize(size * density);
            return measure.measureText(getText().toString()) + getPaddingLeft() + getPaddingRight();
        }

        @Override protected void onMeasure(int widthSpec, int heightSpec) {
            if (MeasureSpec.getMode(widthSpec) != MeasureSpec.UNSPECIFIED) {
                float room = MeasureSpec.getSize(widthSpec) - getPaddingLeft() - getPaddingRight();
                String text = getText().toString();
                float size = SIZE;
                while (size > MIN) {
                    measure.setTextSize(size * density);
                    if (measure.measureText(text) <= room) break;
                    size -= 0.5f;
                }
                setTextSize(TypedValue.COMPLEX_UNIT_DIP, Math.max(size, MIN));
            }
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
                paint.setColor(activeFill);
                c.drawRoundRect(cx - 20 * density, cy - 16 * density, cx + 20 * density, cy + 16 * density,
                        12 * density, 12 * density, paint);
            }
            if (fill != 0) {
                paint.setColor(fill);
                c.drawCircle(cx, cy, 18 * density, paint);
            }
            float size = (fill != 0 ? 18 : 22) * density;
            Icons.draw(c, icon, cx, badge == null ? cy : cy - 3 * density, size, tint);
            if (badge != null) {
                paint.setColor(tint);
                paint.setTextSize(9 * density);
                c.drawText(badge, cx + 9 * density, cy + 12 * density, paint);
            }
        }
    }
}
