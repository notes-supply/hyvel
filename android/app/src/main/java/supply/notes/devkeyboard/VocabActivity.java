package supply.notes.devkeyboard;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.Spinner;
import android.widget.TextView;
import androidx.core.widget.NestedScrollView;
import androidx.recyclerview.widget.DiffUtil;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.ListAdapter;
import androidx.recyclerview.widget.RecyclerView;
import java.io.IOException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Inspect independent word rules; all native/disk work follows AppData's startup on IO.
 * Search, overlapping counts, filtering and order are Rust's browse projection.
 */
public final class VocabActivity extends Activity {
    private static final int REQ_EXPORT = 1, REQ_IMPORT = 2;
    /** Spinner order equals Rust's count order; names are the wire values. */
    private enum Category { ALL, LEARNED, SAVED, LEGACY, PREFERRED, NEVER, BLOCKED }
    private enum Sort { AZ, ZA, FREQUENCY }
    private static final String[] CATEGORY_LABELS = {"All", "Learned / pending", "Explicitly saved", "Legacy / unknown",
            "Preferred spelling", "Never autocorrect", "Suggestions blocked"}, SORT_LABELS = {"A–Z", "Z–A", "Learning frequency"};
    /** One Rust browse batch: total words, search counts per category, rows and optional detail. */
    private record Result(int visit, long revision, int total, int[] counts, List<WordActions> rows, WordActions selected) {}
    private static final Result EMPTY = new Result(-1, Long.MIN_VALUE, 0, new int[CATEGORY_LABELS.length], List.of(), null);
    private record Row(String id, String title, String subtitle, String detail, WordActions.Action forget) {}
    /** Immutable validated candidate/revision; never restore a preview across process recreation. */
    private record Preview(String candidate, String revision, List<Row> changes, String summary, boolean restore) {}

    private LinearLayout content, listPage;
    private NestedScrollView page;
    private RecyclerView wordList;
    private LinearLayoutManager wordLayout;
    private Rows wordRows;
    private FrameLayout wordBox;
    private Spinner categories, sorts;
    private TextView counts, empty, status, title;
    private Theme theme;
    /** Browse state, retained across details and recreation. */
    private String search = "";
    private Category category = Category.ALL;
    private Sort sort = Sort.AZ;
    private int position, offset, pageScroll, requests, displayed = -1;
    /** Last applied Rust browse batch (EMPTY before the first), and the sort its rows were requested in. */
    private Result shown = EMPTY;
    private Preview preview;
    private WordActions selected;
    /** loadFeedback: non-null while a reload (not just a re-query) owns the busy state. */
    private String detailWord, formWord, formDraft, loadFeedback;
    /** busy: controls disabled. */
    private boolean busy, destroyed, updatingControls, pageRestorePending;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setTitle("Your words");
        if (getActionBar() != null) getActionBar().hide();
        getWindow().setDecorFitsSystemWindows(false);
        AppData.get(this).ensureLoaded();
        UserSettings settings = new UserSettings(new ConfigStore(this));
        theme = Theme.of(this, settings.get("theme"), settings.object("theme_custom"));
        if (saved != null) {
            detailWord = saved.getString("detail");
            formWord = saved.getString("formWord");
            formDraft = saved.getString("formDraft");
            String browse = saved.getString("browse");
            if (browse != null) try {
                JSONObject json = new JSONObject(browse);
                Category c = Category.valueOf(json.getString("category"));
                Sort s = Sort.valueOf(json.getString("sort"));
                search = json.getString("search"); category = c; sort = s;
                position = Math.max(0, json.getInt("position")); offset = json.getInt("offset");
                pageScroll = Math.max(0, json.getInt("page"));
            } catch (JSONException | IllegalArgumentException ignored) {
                // Incompatible transient state: retain safe defaults, never edit words.
            }
        }
        LinearLayout root = Ui.column(this);
        root.setFitsSystemWindows(false); root.setFocusableInTouchMode(true);
        root.setBackgroundColor(theme.page);
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            view.setPadding(bars.left, bars.top, bars.right, Math.max(bars.bottom, insets.getInsets(WindowInsets.Type.ime()).bottom));
            return insets;
        });
        LinearLayout header = Ui.row(this);
        header.addView(Ui.leading(Ui.action(this, "", 16, theme.text, "Back", v -> goBack()), "back", theme.text));
        title = Ui.heading(this, theme, "Your words");
        title.setTextSize(22);
        title.setPadding(0, Ui.dp(this, 12), 0, Ui.dp(this, 12));
        header.addView(title, new LinearLayout.LayoutParams(0, -2, 1));
        root.addView(header);
        status = Ui.body(this, theme, "");
        status.setVisibility(View.GONE);
        onText(status, text -> status.setVisibility(text.isEmpty() ? View.GONE : View.VISIBLE));
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        content = Ui.padded(this, 4, 24);
        page = new NestedScrollView(this);
        page.setFillViewport(true); page.addView(content);
        root.addView(page, new LinearLayout.LayoutParams(-1, 0, 1));
        root.addView(status, Ui.margins(this, 16, 4, 16, 4));
        buildListPage();
        page.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> resizeListBox());
        setContentView(root);
        Ui.tintBars(getWindow(), theme);
        root.requestFocus();
        getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN
                | android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        if (android.os.Build.VERSION.SDK_INT >= 33)
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::goBack);
    }

    @Override protected void onResume() { super.onResume(); if (!busy && preview == null) reload(""); }
    @Override protected void onDestroy() { destroyed = true; super.onDestroy(); }
    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putString("detail", detailWord); out.putString("formWord", formWord); out.putString("formDraft", formDraft);
        captureBrowse();
        out.putString("browse", browseState(true));
        // Pending previews deliberately cancel on recreation; re-read/review to apply.
    }
    @android.annotation.SuppressLint("GestureBackNavigation") // API 31/32; 33+ registered above to this same owner.
    @Override public void onBackPressed() { goBack(); }

    private void goBack() {
        if (busy) { status.setText(R.string.vocab_operation_pending); return; }
        if (preview != null) { preview = null; render(); status.setText(R.string.vocab_preview_cancelled); return; }
        if (detailWord == null) finish(); else open(null, null);
    }

    /** The list (null) or one word's rules, reloaded; `known` shows at once if it is that word's row. */
    private void open(String word, WordActions known) { detailWord = word; selected = known; reload(""); }

    private void io(Runnable work) { AppData.get(this).io.execute(work); }
    /** Main-thread delivery, dropped once the Activity is destroyed. */
    private void ui(Runnable work) { runOnUiThread(() -> { if (!destroyed) work.run(); }); }

    private void chooseWord() {
        EditText input = new EditText(this);
        input.setHint("Word to inspect"); input.setContentDescription("Word to inspect");
        input.setSingleLine(true); input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        new AlertDialog.Builder(this).setTitle("Manage a word").setView(input)
                .setPositiveButton("Inspect", (d, w) -> {
                    String word = input.getText().toString().trim();
                    if (word.isEmpty()) status.setText("Enter a word to inspect."); else open(word, null);
                }).setNegativeButton("Cancel", null).show();
    }

    private void reload(String feedback) {
        captureBrowse();
        busy = true; loadFeedback = feedback;
        status.setText(feedback);
        render();
        query();
    }

    /** Search/category/sort changed: the previous rows stay visible until Rust answers. */
    private void browseChanged() {
        position = offset = pageScroll = 0;
        status.setText("");
        if (detailWord == null && preview == null) query();
    }

    /** The Rust query for search/category/sort; with `place`, the list position too (saved state). */
    private String browseState(boolean place) {
        try {
            JSONObject json = new JSONObject().put("search", search).put("category", category.name()).put("sort", sort.name());
            if (place) json.put("position", position).put("offset", offset).put("page", pageScroll);
            return json.toString();
        } catch (JSONException e) { throw new IllegalStateException("Browse state unavailable", e); }
    }

    /** One Rust browse batch on IO; only the newest request delivers, never an older revision. */
    private void query() {
        final int visit = ++requests;
        final String request = browseState(false), requested = detailWord;
        io(() -> {
            Result loaded = null;
            try {
                JSONObject response = new JSONObject(NativeCore.read("vocab_browse", "query", request, "selected", requested));
                if (!response.getBoolean("ok")) throw new JSONException("Vocabulary unavailable");
                JSONArray countArray = response.getJSONArray("counts"), rowArray = response.getJSONArray("rows");
                int[] counts = new int[CATEGORY_LABELS.length];
                if (countArray.length() != counts.length) throw new JSONException("Vocabulary counts unavailable");
                for (int i = 0; i < counts.length; i++) counts[i] = countArray.getInt(i);
                List<WordActions> rows = new ArrayList<>(rowArray.length());
                for (int i = 0; i < rowArray.length(); i++) rows.add(new WordActions(rowArray.getJSONObject(i)));
                WordActions detail = response.isNull("selected") ? null : new WordActions(response.getJSONObject("selected"));
                loaded = new Result(visit, response.getLong("revision"), response.getInt("total"), counts, rows, detail);
            } catch (JSONException ignored) { /* Report on the active page, no private word logging. */ }
            Result result = loaded;
            ui(() -> {
                if (visit != requests) return;
                String feedback = loadFeedback;
                if (feedback != null) { busy = false; loadFeedback = null; }
                if (result == null) {
                    selected = null;
                    status.setText("Vocabulary could not be loaded. Go back and reopen to retry.");
                } else {
                    // An older revision never replaces newer rows or the user's place.
                    if (result.revision() >= shown.revision()) { shown = result; selected = result.selected(); }
                    if (feedback != null) status.setText(feedback);
                }
                render();
            });
        });
    }

    private void buildListPage() {
        listPage = Ui.column(this);
        LinearLayout listControls = Ui.column(this);
        LinearLayout searchBox = Ui.row(this);
        searchBox.setBackground(Ui.rounded(theme.card, theme.cardStroke, Ui.dp(this, 14), Ui.dp(this, 1)));
        EditText find = new EditText(this);
        find.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        find.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_DONE
                | android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        find.setSingleLine(true);
        find.setBackground(null);
        find.setText(search);
        find.setHint("Search your words");
        find.setHintTextColor(theme.textSecondary);
        find.setTextColor(theme.text);
        find.setTextSize(16);
        find.setMinHeight(Ui.dp(this, 52));
        find.setPaddingRelative(Ui.dp(this, 14), Ui.dp(this, 8), Ui.dp(this, 8), Ui.dp(this, 8));
        Ui.leading(find, "search", theme.textSecondary).setCompoundDrawablePadding(Ui.dp(this, 12));
        searchBox.addView(find, new LinearLayout.LayoutParams(0, -2, 1));
        TextView clear = Ui.leading(Ui.action(this, "", 14, theme.control, "Clear search", v -> find.setText("")),
                "close", theme.textSecondary);
        clear.setVisibility(search.isEmpty() ? View.GONE : View.VISIBLE);
        searchBox.addView(clear);
        listControls.addView(searchBox);
        onText(find, text -> {
            search = text;
            clear.setVisibility(search.isEmpty() ? View.GONE : View.VISIBLE);
            browseChanged();
        });
        categories = new Spinner(this);
        categories.setContentDescription("Vocabulary category; counts within search");
        sorts = new Spinner(this);
        sorts.setContentDescription("Sort vocabulary");
        sorts.setAdapter(pickerAdapter(SORT_LABELS)); sorts.setSelection(sort.ordinal());
        AdapterView.OnItemSelectedListener picked = new AdapterView.OnItemSelectedListener() {
            public void onItemSelected(AdapterView<?> parent, View view, int at, long id) {
                if (updatingControls) return;
                if (parent == categories && Category.values()[at] != category) { category = Category.values()[at]; browseChanged(); }
                if (parent == sorts && Sort.values()[at] != sort) { sort = Sort.values()[at]; browseChanged(); }
            }
            public void onNothingSelected(AdapterView<?> parent) {}
        };
        categories.setOnItemSelectedListener(picked); sorts.setOnItemSelectedListener(picked);
        // Labelled native controls, with enough room for long category names
        // on a narrow cover screen and with large system fonts.
        LinearLayout filters = Ui.row(this);
        LinearLayout.LayoutParams categoryParams = new LinearLayout.LayoutParams(0, -2, 1.5f);
        categoryParams.setMarginEnd(Ui.dp(this, 8));
        filters.addView(picker("Category", categories), categoryParams);
        filters.addView(picker("Sort", sorts), new LinearLayout.LayoutParams(0, -2, 1));
        listControls.addView(filters, Ui.margins(this, 0, 16, 0, 0));
        LinearLayout listHeading = Ui.row(this);
        counts = Ui.text(this, theme, "", 14, true);
        counts.setPaddingRelative(Ui.dp(this, 4), 0, 0, 0);
        counts.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        listHeading.addView(counts, new LinearLayout.LayoutParams(0, -2, 1));
        listHeading.addView(Ui.linkRow(this, theme, "plus", "Manage word", v -> chooseWord()));
        listControls.addView(listHeading); listPage.addView(listControls);
        wordBox = new FrameLayout(this);
        wordBox.setBackground(Ui.rounded(theme.card, theme.cardStroke, Ui.dp(this, 12), Ui.dp(this, 1)));
        wordBox.setClipToOutline(true);
        wordList = list("Personal words; scroll within this list");
        wordLayout = (LinearLayoutManager) wordList.getLayoutManager();
        wordRows = new Rows(row -> {
            if (busy) return;
            for (WordActions word : shown.rows()) if (word.key.equals(row.id())) { open(word.word, word); break; }
        });
        wordList.setAdapter(wordRows); wordBox.addView(wordList, new FrameLayout.LayoutParams(-1, -1));
        empty = Ui.body(this, theme, "Loading vocabulary…");
        empty.setGravity(Gravity.CENTER);
        int pad = Ui.dp(this, 24);
        empty.setPadding(pad, pad, pad, pad);
        empty.setCompoundDrawablesWithIntrinsicBounds(null, new Icons.IconDrawable("book", theme.control), null, null);
        empty.setCompoundDrawablePadding(Ui.dp(this, 10));
        wordBox.addView(empty, new FrameLayout.LayoutParams(-1, -2));
        listPage.addView(wordBox, new LinearLayout.LayoutParams(-1, Ui.dp(this, 240)));
        listPage.addView(Ui.section(this, theme, "Android"));
        LinearLayout androidWords = Ui.card(this, theme);
        androidWords.addView(Ui.androidDictionary(this, theme, status::setText));
        listPage.addView(androidWords);
        listPage.addView(Ui.section(this, theme, "Files and recovery"));
        LinearLayout files = Ui.card(this, theme);
        files.addView(Ui.navRow(this, theme, "backup", "Export vocabulary", "All Hyvel words and rules, regardless of filters", null, v -> document(true)));
        files.addView(Ui.navRow(this, theme, "document", "Import edited vocabulary…", "Review before replacing your vocabulary", null, v -> document(false)));
        files.addView(Ui.navRow(this, theme, "undo", "Restore previous import…", null, null, v -> readBackup()));
        files.addView(Ui.navRow(this, theme, "document", "File format and editing guidance", null, null, v -> fileGuidance()));
        listPage.addView(files);
        listPage.addView(Ui.section(this, theme, "Reset"));
        LinearLayout reset = Ui.card(this, theme);
        reset.addView(Ui.navRow(this, theme, "trash", "Clear all personal vocabulary", "Removes words, personal rules and what typing taught", null, v -> new AlertDialog.Builder(this)
                .setMessage("Remove saved words, personal rules and what Hyvel learned from your typing? Android’s dictionary stays unchanged.")
                .setPositiveButton("Clear", (d, w) -> op("clear", null, null)).setNegativeButton("Cancel", null).show()));
        listPage.addView(reset);
    }

    /** An independently scrolling list. */
    private RecyclerView list(String description) {
        RecyclerView list = new RecyclerView(this);
        list.setContentDescription(description); list.setVerticalScrollBarEnabled(true);
        list.setLayoutManager(new LinearLayoutManager(this));
        return list;
    }

    private LinearLayout picker(String label, Spinner spinner) {
        LinearLayout box = Ui.column(this);
        TextView caption = Ui.text(this, theme, label, 13, true);
        caption.setPadding(Ui.dp(this, 4), 0, 0, Ui.dp(this, 4));
        box.addView(caption);
        spinner.setMinimumHeight(Ui.dp(this, 48)); spinner.setBackgroundTintList(android.content.res.ColorStateList.valueOf(theme.accent));
        box.addView(spinner, new LinearLayout.LayoutParams(-1, -2));
        return box;
    }

    private ArrayAdapter<String> pickerAdapter(String[] options) {
        return new ArrayAdapter<>(this, android.R.layout.simple_spinner_dropdown_item, options) {
            @Override public View getView(int position, View convertView, ViewGroup parent) {
                TextView view = (TextView) super.getView(position, convertView, parent);
                view.setTextColor(theme.text); view.setTextSize(14);
                view.setSingleLine(false); view.setMaxLines(3);
                view.setPadding(Ui.dp(getContext(), 4), Ui.dp(getContext(), 8), Ui.dp(getContext(), 4), Ui.dp(getContext(), 8));
                return view;
            }
            @Override public View getDropDownView(int position, View convertView, ViewGroup parent) {
                TextView view = (TextView) super.getDropDownView(position, convertView, parent);
                view.setTextColor(theme.text); view.setBackgroundColor(theme.card);
                view.setTextSize(16); view.setSingleLine(false);
                view.setMinimumHeight(Ui.dp(getContext(), 48));
                return view;
            }
        };
    }

    /** A list's height: half the page, within 80–360dp. */
    private int listHeight() { return Math.max(Ui.dp(this, 80), Math.min(Ui.dp(this, 360), page.getHeight() / 2)); }

    private void resizeListBox() {
        int height = shown.rows().isEmpty() ? ViewGroup.LayoutParams.WRAP_CONTENT : listHeight();
        if (page.getHeight() == 0 || wordBox.getLayoutParams().height == height) return;
        wordBox.getLayoutParams().height = height;
        wordBox.requestLayout();
    }

    private void captureBrowse() {
        if (listPage.getParent() == null || displayed != requests || wordList.hasPendingAdapterUpdates()) return;
        int first = wordLayout.findFirstVisibleItemPosition();
        if (first >= 0) {
            position = first;
            View row = wordLayout.findViewByPosition(first);
            offset = row == null ? 0 : row.getTop() - wordList.getPaddingTop();
        }
        pageScroll = page.getScrollY();
    }

    private void render() {
        title.setText(preview != null ? (preview.restore() ? "Restore preview" : "Import preview")
                : detailWord == null ? "Your words" : "Word rules");
        if (preview != null) renderPreview();
        else if (detailWord == null) renderList(); else renderDetail();
    }

    private void renderList() {
        if (listPage.getParent() == null) { pageRestorePending = true; content.removeAllViews(); content.addView(listPage); }
        Result result = shown;
        updatingControls = true;
        String[] labels = new String[CATEGORY_LABELS.length];
        for (int i = 0; i < labels.length; i++) labels[i] = CATEGORY_LABELS[i] + " (" + result.counts()[i] + ")";
        categories.setAdapter(pickerAdapter(labels));
        categories.setSelection(category.ordinal()); sorts.setSelection(sort.ordinal());
        updatingControls = false;
        int size = result.rows().size();
        counts.setText(size == result.total() ? getResources().getQuantityString(R.plurals.vocab_words, size, size)
                : getString(R.string.vocab_counts, size, result.total()));
        wordList.setVisibility(result.rows().isEmpty() ? View.GONE : View.VISIBLE);
        empty.setVisibility(result.rows().isEmpty() ? View.VISIBLE : View.GONE);
        empty.setText(result == EMPTY ? getString(busy ? R.string.vocab_loading : R.string.vocab_unavailable) : result.total() == 0
                ? "Your list is empty. Hold a keyboard suggestion to save it or choose Manage word."
                : "No matching words. Try clearing the search or choosing another category.");
        List<Row> rows = new ArrayList<>(result.rows().size());
        for (WordActions word : result.rows())
            rows.add(new Row(word.key, word.word, word.labels(), null, word.forgetLearning()));
        int restorePosition = position, restoreOffset = offset, restorePage = pageScroll;
        wordRows.submitList(rows, () -> {
            if (detailWord != null || preview != null || destroyed || result.visit() != requests) return;
            displayed = result.visit();
            if (!rows.isEmpty()) wordLayout.scrollToPositionWithOffset(Math.min(restorePosition, rows.size() - 1), restoreOffset);
            // A newer submit can cancel this diff's callback. Consume only a
            // committed restoration, not the first render's local returning flag.
            if (!pageRestorePending) return;
            pageRestorePending = false;
            page.post(() -> {
                if (!destroyed && detailWord == null && preview == null && result.visit() == requests)
                    page.scrollTo(0, restorePage);
            });
        });
        enable(listPage, !busy);
        resizeListBox();
    }

    private final class Choice extends RecyclerView.ViewHolder {
        final LinearLayout details;
        final TextView label, tags, forget;
        final View chevron;

        Choice(LinearLayout row) {
            super(row);
            Activity c = VocabActivity.this;
            row.setLayoutParams(new RecyclerView.LayoutParams(-1, -2));
            row.setPaddingRelative(0, 0, Ui.dp(c, 8), 0);
            details = Ui.row(c);
            details.setPaddingRelative(Ui.dp(c, 16), Ui.dp(c, 12), Ui.dp(c, 6), Ui.dp(c, 12));
            details.setMinimumHeight(Ui.dp(c, 60));
            LinearLayout lines = Ui.column(c);
            lines.addView(label = Ui.text(c, theme, "", 16, false));
            label.setTypeface(Theme.inter(c, 500));
            lines.addView(tags = Ui.text(c, theme, "", 13, true));
            tags.setPadding(0, Ui.dp(c, 3), 0, 0);
            details.addView(lines, new LinearLayout.LayoutParams(0, -2, 1));
            details.addView(chevron = Ui.icon(c, theme, "chevron_right", 20));
            row.addView(details, new LinearLayout.LayoutParams(0, -2, 1));
            forget = Ui.action(c, "Forget", 14, theme.control, "", null);
            forget.setTypeface(Theme.inter(c, 500));
            row.addView(forget);
        }
    }

    private final class Rows extends ListAdapter<Row, Choice> {
        private final Consumer<Row> clicked;
        Rows(Consumer<Row> clicked) {
            super(new DiffUtil.ItemCallback<>() {
                public boolean areItemsTheSame(Row a, Row b) { return a.id().equals(b.id()); }
                public boolean areContentsTheSame(Row a, Row b) { return a.equals(b); }
            });
            this.clicked = clicked;
        }
        @Override public Choice onCreateViewHolder(ViewGroup parent, int type) {
            return new Choice(Ui.row(parent.getContext()));
        }
        @Override public void onBindViewHolder(Choice holder, int at) {
            Row row = getItem(at);
            holder.label.setText(row.title());
            holder.tags.setText(row.subtitle());
            holder.tags.setVisibility(row.subtitle().isEmpty() ? View.GONE : View.VISIBLE);
            Ui.tap(holder.details, row.title() + ". " + row.subtitle() + ". Inspect", v -> {
                if (!busy && holder.getBindingAdapterPosition() != RecyclerView.NO_POSITION) clicked.accept(row);
            });
            boolean learning = row.forget() != null;
            holder.chevron.setVisibility(learning ? View.GONE : View.VISIBLE);
            holder.forget.setVisibility(learning ? View.VISIBLE : View.GONE);
            holder.forget.setContentDescription(learning ? "Forget " + row.title() : null);
            holder.forget.setOnClickListener(learning ? v -> {
                if (holder.getBindingAdapterPosition() != RecyclerView.NO_POSITION)
                    op(row.forget().op(), row.title(), null);
            } : null);
        }
    }

    private void renderDetail() {
        content.removeAllViews();
        if (selected == null) return;
        content.addView(Ui.heading(this, theme, selected.word));
        content.addView(Ui.body(this, theme, selected.labels().isEmpty() ? "No saved word or personal rules." : selected.labels()));
        if (!selected.displayKnown && !selected.labels().isEmpty())
            content.addView(Ui.body(this, theme, "Only the lowercase form was stored."));
        LinearLayout rules = Ui.card(this, theme);
        for (WordActions.Action action : selected.actions())
            if (!List.of("never_correct", "allow_correction", "suppress", "unsuppress").contains(action.op()))
                rules.addView(Ui.navRow(this, theme, null, action.label(), null, null, v -> op(action.op(), selected.word, null)));
        Ui.switchRow(this, theme, rules, "Never autocorrect", "Independent of the saved word and preferred spelling.", selected.never,
                on -> op(on ? "never_correct" : "allow_correction", selected.word, null));
        Ui.switchRow(this, theme, rules, "Don’t suggest", "Blocks suggestions without creating a preferred spelling.", selected.suppressed,
                on -> op(on ? "suppress" : "unsuppress", selected.word, null));
        content.addView(rules);
        if (!selected.key.equals(formWord)) { formWord = selected.key; formDraft = selected.preferred == null ? selected.word : selected.preferred; }
        content.addView(Ui.section(this, theme, "Spelling"));
        LinearLayout spelling = Ui.padded(this, 12, 12);
        spelling.setBackground(Ui.rounded(theme.card, 0, Ui.dp(this, 14), 0));
        content.addView(spelling);
        EditText preferred = Ui.field(this, theme, spelling, "Preferred spelling", formDraft, 0);
        preferred.setImeOptions(android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        preferred.setSingleLine(true); onText(preferred, text -> formDraft = text);
        spelling.addView(Ui.body(this, theme, "Change just the capitalization, as in GitHub."));
        spelling.addView(Ui.linkRow(this, theme, "check", "Save preferred spelling",
                v -> op("prefer", selected.word, preferred.getText().toString().trim())));
        if (busy) enable(content, false);
    }

    private static void onText(TextView field, Consumer<String> changed) {
        field.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) { changed.accept(s.toString()); }
            public void afterTextChanged(Editable e) {}
        });
    }

    private static void enable(View view, boolean enabled) {
        view.setEnabled(enabled);
        if (view instanceof ViewGroup group)
            for (int i = 0; i < group.getChildCount(); i++) enable(group.getChildAt(i), enabled);
    }

    /** Busy until Rust applies `operation` on IO, then reloads with its feedback. */
    private void op(String operation, String word, String form) {
        if (busy) return;
        boolean inline = detailWord == null && operation.equals("forget_learning");
        busy = true;
        if (!inline) render();
        io(() -> {
            String feedback;
            boolean ok = false;
            try {
                String change = new JSONObject().put("op", operation).putOpt("word", word).putOpt("form", form).toString();
                JSONObject result = NativeCore.ask("vocab_apply", "change", change);
                ok = result.getBoolean("ok");
                feedback = ok ? result.getString("feedback") : result.optString("error", "Word action rejected");
                if (ok) AppData.get(this).persistVocab();
            } catch (JSONException e) { feedback = "Word action failed."; }
            String message = feedback;
            boolean clearDraft = ok && (operation.equals("clear_preferred") || operation.equals("prefer"));
            boolean forgotten = inline && ok;
            ui(() -> {
                if (clearDraft) formWord = null;
                if (forgotten) {
                    captureBrowse();
                    loadFeedback = message;
                    query();
                } else reload(message);
            });
        });
    }

    private void document(boolean export) {
        if (busy) return;
        Intent intent = new Intent(export ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType(export ? "application/json" : "*/*");
        if (export) intent.putExtra(Intent.EXTRA_TITLE, "hyvel-vocabulary-v2-" + java.time.LocalDate.now() + ".json");
        try { startActivityForResult(intent, export ? REQ_EXPORT : REQ_IMPORT); }
        catch (android.content.ActivityNotFoundException | SecurityException e) { status.setText("Document picker unavailable."); }
    }

    private void fileGuidance() {
        busy = true;
        io(() -> {
            String text;
            try (var in = getAssets().open("vocabulary-format.txt")) {
                text = new String(AppData.readBounded(in, 65536), StandardCharsets.UTF_8);
            } catch (IOException e) { text = "Editing guidance unavailable. Export uses personal vocabulary schema version 2. Import replaces all entries and rules after preview."; }
            String guidance = text;
            ui(() -> { busy = false; showText("Vocabulary file format", guidance); });
        });
    }

    private void showText(String heading, String text) {
        android.widget.ScrollView scroll = new android.widget.ScrollView(this);
        TextView body = Ui.body(this, theme, text);
        body.setTextIsSelectable(true);
        int pad = Ui.dp(this, 16); body.setPadding(pad, pad, pad, pad);
        scroll.addView(body);
        new AlertDialog.Builder(this).setTitle(heading).setView(scroll).setPositiveButton("Close", null).show();
    }

    private void readBackup() {
        if (busy) return;
        captureBrowse();
        busy = true; render();
        io(() -> {
            try { preparePreview(AppData.get(this).vocabFiles.readBackup(), true); }
            catch (IOException e) { finishFile("No readable previous-import backup. Vocabulary unchanged."); }
        });
    }

    /** IO: Rust's preview of `src` against the current vocabulary, shown on main. */
    private void preparePreview(String src, boolean restore) {
        try {
            JSONObject json = new JSONObject(NativeCore.read("preview_vocab_import", "vocab", src));
            if (!json.getBoolean("ok")) throw new JSONException(json.optString("error", "Import rejected"));
            String candidate = json.getString("candidate"), revision = json.getString("revision");
            JSONArray array = json.getJSONArray("changes");
            List<Row> changes = new ArrayList<>();
            int[] kinds = new int[3];
            for (int i = 0; i < array.length(); i++) {
                JSONObject item = array.getJSONObject(i);
                String kind = item.getString("kind");
                int k = List.of("added", "removed", "modified").indexOf(kind);
                if (k < 0) throw new JSONException("Invalid import change kind");
                kinds[k]++;
                String key = item.getString("key");
                changes.add(new Row(key, key, kind, "Before\n" + readable(item, "before")
                        + "\n\nAfter\n" + readable(item, "after"), null));
            }
            Preview next = new Preview(candidate, revision, List.copyOf(changes),
                    kinds[0] + " added · " + kinds[1] + " removed · " + kinds[2] + " modified", restore);
            ui(() -> { busy = false; preview = next; status.setText(""); render(); page.scrollTo(0, 0); });
        } catch (JSONException e) { finishFile("Preview rejected: " + e.getMessage()); }
    }

    /** `item`'s `side` entry as sorted `key: value` lines, or "Absent". */
    private static String readable(JSONObject item, String side) throws JSONException {
        return item.isNull(side) ? "Absent" : readable(item.getJSONObject(side), "", new StringBuilder()).toString();
    }

    // Inspect strings directly: JSONObject's JSON quoting can render curly
    // apostrophes as Unicode escapes, obscuring spelling in the human preview.
    private static StringBuilder readable(JSONObject object, String indent, StringBuilder text) throws JSONException {
        var keys = new java.util.TreeSet<String>();
        object.keys().forEachRemaining(keys::add);
        for (String key : keys) {
            Object value = object.get(key);
            text.append(indent).append(key).append(": ");
            if (value instanceof JSONObject nested) readable(nested, indent + "  ", text.append('\n'));
            else text.append(value == JSONObject.NULL ? "None" : value).append('\n');
        }
        return text;
    }

    private void finishFile(String feedback) { ui(() -> reload(feedback)); }

    private void renderPreview() {
        content.removeAllViews();
        Preview current = preview;
        content.addView(Ui.heading(this, theme, current.summary()));
        content.addView(Ui.body(this, theme, "Replace the full vocabulary and all rules, not merge. Removed entries will be deleted. Tap a change for exact before/after data; missing origin means legacy/unknown. Cancel leaves vocabulary unchanged."));
        RecyclerView changes = list("Import changes; independently scrolling list");
        Rows adapter = new Rows(row -> showText(row.title(), row.detail()));
        changes.setAdapter(adapter);
        adapter.submitList(current.changes());
        content.addView(changes, new LinearLayout.LayoutParams(-1, listHeight()));
        if (current.changes().isEmpty()) content.addView(Ui.body(this, theme, "No word or rule changes."));
        content.addView(Ui.body(this, theme, "Before applying, Hyvel saves one private previous-import backup. A successful restore also backs up the state it replaces. No automatic export or upload."));
        content.addView(Ui.linkRow(this, theme, "check", current.restore() ? "Apply restore" : "Apply replacement", v -> applyPreview()));
        content.addView(Ui.linkRow(this, theme, "redo", "Refresh preview against current vocabulary", v -> {
            if (busy) return;
            busy = true; render();
            io(() -> preparePreview(current.candidate(), current.restore()));
        }));
        content.addView(Ui.linkRow(this, theme, "back", "Cancel preview", v -> goBack()));
        enable(content, !busy);
    }

    private void applyPreview() {
        if (busy || preview == null) return;
        Preview reviewed = preview;
        busy = true; render();
        io(() -> {
            boolean applied = false;
            String feedback;
            try {
                JSONObject response = new JSONObject(NativeCore.applyVocabImport(reviewed.candidate(), reviewed.revision(), AppData.get(this).vocabFiles));
                applied = response.getBoolean("ok");
                feedback = applied ? (reviewed.restore() ? "Previous vocabulary restored and saved." : "Vocabulary replacement applied and saved.")
                        : response.optString("error", "Import failed; vocabulary not published.");
            } catch (JSONException e) { feedback = "Import response failed. Reopen vocabulary to check state; previous-import backup is available."; }
            String message = feedback;
            boolean success = applied;
            ui(() -> {
                busy = false;
                if (success) { preview = null; detailWord = null; formWord = null; reload(message); }
                else { status.setText(message); render(); }
            });
        });
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if ((request != REQ_EXPORT && request != REQ_IMPORT) || result != RESULT_OK || data == null || data.getData() == null) return;
        android.net.Uri uri = data.getData();
        captureBrowse(); busy = true; render();
        io(() -> {
            try {
                if (request == REQ_EXPORT) {
                    try (var out = getContentResolver().openOutputStream(uri, "wt")) {
                        if (out == null) throw new IOException("Output unavailable");
                        out.write(NativeCore.read("export_vocab").getBytes(StandardCharsets.UTF_8));
                    }
                    finishFile("Full vocabulary exported (schema v2).");
                } else try (var in = getContentResolver().openInputStream(uri)) {
                    if (in == null) throw new IOException("Input unavailable");
                    // Rust's schema sets the byte budget. Malformed external UTF-8 is
                    // rejected, never silently replaced with different spellings.
                    byte[] bytes = AppData.readBounded(in, NativeCore.ask("vocab_import_max_bytes").optInt("max"));
                    preparePreview(StandardCharsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT)
                            .onUnmappableCharacter(CodingErrorAction.REPORT).decode(java.nio.ByteBuffer.wrap(bytes)).toString(), false);
                }
            } catch (IOException | SecurityException e) {
                finishFile(request == REQ_EXPORT ? "Export failed; the selected file may be incomplete."
                        : "Import could not be read: unreadable file, invalid UTF-8, or schema file limit exceeded. Vocabulary unchanged.");
            }
        });
    }
}
