package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Canvas;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AbsListView;
import android.widget.BaseAdapter;
import android.widget.FrameLayout;
import android.widget.GridView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** IME-owned surface: Back always returns to letters; queries never use the app editor. */
final class EmojiPicker extends LinearLayout {
    private enum Page { BROWSE, SEARCH, CATEGORIES, VARIANTS }
    private static final String RECENT = "Recent";
    private static final int MATCH = LayoutParams.MATCH_PARENT;
    private final KeyboardService host;
    private final Theme theme;
    private final boolean swedish;
    private final TextView back, search, clear, delete, empty, primary, secondary;
    private final LinearLayout palette, header, footer;
    private final FrameLayout body;
    private final GridView grid;
    private final Cells cells = new Cells();
    private final ScrollView categoryMenu;
    private final Map<String, TextView> categoryButtons = new LinkedHashMap<>();
    private EmojiCatalog.Request request;
    private EmojiCatalog catalog;
    private LocalKeyboard input;
    private List<EmojiCatalog.Entry> entries = List.of(), beforeVariants;
    private Page page = Page.BROWSE, variantReturnPage;
    private boolean typing, variantReturnTyping, disposed, pending;
    private int variantPosition, variantTop, gridColumns = 1, gapColumns, splitGap, leftInset, rightInset;
    private String category = "", query = "", variantName = "";

    EmojiPicker(Context context, KeyboardService host, Theme theme) {
        super(context);
        this.host = host;
        this.theme = theme;
        swedish = context.getResources().getConfiguration().getLocales().get(0).getLanguage().equals("sv");
        setOrientation(VERTICAL);
        setBaselineAligned(false);
        setBackgroundColor(theme.background);
        palette = new LinearLayout(context);
        palette.setOrientation(VERTICAL);
        palette.setBaselineAligned(false);
        addView(palette, new LayoutParams(MATCH, MATCH));

        header = new LinearLayout(context);
        header.setGravity(Gravity.CENTER_VERTICAL);
        back = control("Back", "Back to keyboard", "back", v -> back());
        header.addView(back, new LayoutParams(dp(88), dp(48)));
        search = control("Search emoji", "Search emoji in English or Swedish", "search", v -> startSearch());
        search.setGravity(Gravity.CENTER_VERTICAL);
        search.setEllipsize(TextUtils.TruncateAt.START);
        header.addView(search, new LayoutParams(0, dp(48), 1));
        clear = control("", "Clear emoji search", "close", v -> input.clear());
        header.addView(clear, new LayoutParams(dp(48), dp(48)));
        delete = control("", "Delete previous character in app", "backspace", v -> {
            if (disposed) return;
            if (queryOwnsInput()) {
                if (page == Page.VARIANTS) closeVariants();
                input.backspace();
            } else host.toolbar("backspace");
        });
        header.addView(delete, new LayoutParams(dp(48), dp(48)));
        palette.addView(header, new LayoutParams(MATCH, dp(48)));

        body = new FrameLayout(context);
        grid = Strips.fullRate(new GridView(context));
        grid.setColumnWidth(dp(48));
        grid.setStretchMode(GridView.STRETCH_COLUMN_WIDTH);
        grid.setNumColumns(1);
        grid.setVerticalScrollBarEnabled(true);
        grid.setAdapter(cells);
        grid.setOnItemClickListener((parent, view, position, id) -> pick(cells.entry(position)));
        grid.setOnItemLongClickListener((parent, view, position, id) -> {
            EmojiCatalog.Entry entry = cells.entry(position);
            if (pending || page == Page.VARIANTS || entry == null || entry.root().variants.isEmpty()) return false;
            openVariants(entry.root());
            return true;
        });
        empty = new TextView(context);
        empty.setTextColor(theme.stripSecondary);
        empty.setTextSize(15);
        empty.setPadding(dp(12), 0, dp(12), 0);
        empty.setGravity(Gravity.CENTER);
        empty.setAccessibilityLiveRegion(ACCESSIBILITY_LIVE_REGION_POLITE);
        categoryMenu = new ScrollView(context);
        categoryMenu.setFillViewport(true);
        categoryMenu.setContentDescription("Emoji categories");
        categoryMenu.setVisibility(GONE);
        for (View view : new View[] {grid, empty, categoryMenu}) body.addView(view, MATCH, MATCH);
        palette.addView(body, new LayoutParams(MATCH, 0, 1));

        footer = new LinearLayout(context);
        primary = control("Recent", "Recent emoji", "clock", v -> {
            if (page == Page.SEARCH) browse(category);
            else if (page == Page.VARIANTS) closeVariants();
            else browse(RECENT);
        });
        secondary = control("Categories", "Choose emoji category", "chevron_down", v -> {
            if (page == Page.SEARCH) setTyping(!typing);
            else if (page == Page.CATEGORIES) browse(category);
            else if (page == Page.VARIANTS) closeVariants();
            else {
                page = Page.CATEGORIES;
                updateControls();
            }
        });
        footer.addView(primary, new LayoutParams(0, dp(48), 1));
        footer.addView(secondary, new LayoutParams(0, dp(48), 2));
        palette.addView(footer, new LayoutParams(MATCH, dp(48)));
        updateControls();
        requestResults();
    }

    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }

    private TextView control(String label, String spoken, String icon, OnClickListener action) {
        TextView view = new TextView(getContext());
        view.setTextSize(15);
        view.setTextColor(theme.stripText);
        view.setGravity(Gravity.CENTER);
        view.setSingleLine(true);
        view.setEllipsize(TextUtils.TruncateAt.END);
        view.setMinHeight(dp(48));
        view.setMinWidth(dp(48));
        view.setPadding(dp(8), 0, dp(8), 0);
        view.setFocusable(true);
        view.setOnClickListener(action);
        view.setBackgroundResource(Ui.themeRes(getContext(), android.R.attr.selectableItemBackground));
        label(view, label, spoken, icon);
        return view;
    }

    /** Unchanged labels, descriptions and icons are not reapplied. */
    private void label(TextView view, String text, String spoken, String icon) {
        if (!TextUtils.equals(view.getText(), text)) view.setText(text);
        if (!TextUtils.equals(view.getContentDescription(), spoken)) view.setContentDescription(spoken);
        if (Objects.equals(view.getTag(), icon)) return;
        if (icon == null) view.setCompoundDrawables(null, null, null, null);
        else Ui.leading(view, icon, theme.stripText).setCompoundDrawablePadding(text.isEmpty() ? 0 : dp(5));
        view.setTag(icon);
    }

    private void requestResults() {
        cancelRequest();
        if (disposed) return;
        pending = true;
        grid.setEnabled(false); // keep the last frame, but it must never insert stale results
        updateEmpty();
        request = EmojiCatalog.request(getContext(), query, category, category.equals(RECENT), this);
    }

    /** The worker's answer to this picker's newest request; a null catalogue could not load. */
    void loaded(EmojiCatalog data, List<EmojiCatalog.Entry> results) {
        if (disposed) return;
        pending = false;
        if (data == null) {
            empty.setText("Emoji couldn't load. Return to the keyboard and restart it to try again.");
            empty.setVisibility(VISIBLE);
            return;
        }
        catalog = data;
        if (category.isEmpty() && !data.categories().isEmpty()) category = data.categories().iterator().next();
        if (categoryButtons.isEmpty()) buildCategoryMenu();
        grid.setEnabled(true);
        showEntries(page == Page.SEARCH && !query.trim().isEmpty() ? results : browseEntries(), true);
        updateControls();
    }

    private void cancelRequest() {
        if (request != null) request.cancel();
        request = null;
        pending = false;
        grid.setEnabled(true);
    }

    private List<EmojiCatalog.Entry> browseEntries() {
        return catalog == null ? List.of() : category.equals(RECENT) ? catalog.recent() : catalog.category(category);
    }

    private void changeQuery(String text) {
        if (disposed || query.equals(text)) return;
        query = text;
        if (page != Page.SEARCH) return;
        updateControls();
        if (catalog != null && query.trim().isEmpty()) {
            cancelRequest();
            showEntries(browseEntries(), true);
        } else requestResults();
    }

    private void startSearch() {
        if (disposed || page == Page.VARIANTS) return;
        page = Page.SEARCH;
        if (input == null) {
            // One session per picker lifetime. Showing results never destroys/reparses it.
            input = new LocalKeyboard(getContext(), theme, host.emojiSearchConfig(), host.liftToType(),
                    new LocalKeyboard.EmojiListener() {
                        @Override public void changed(String text) { changeQuery(text); }
                        @Override public void done() { setTyping(false); }
                        @Override public void deleteInApp() { host.toolbar("backspace"); }
                    });
            addView(input.view(), new LayoutParams(MATCH, 0, 1));
        }
        setTyping(true);
    }

    private void setTyping(boolean show) {
        typing = show;
        if (input != null) {
            if (show) input.resume(); else input.pause();
            input.view().setVisibility(show ? VISIBLE : GONE);
        }
        sizeBody();
        updateControls();
    }

    private void browse(String nextCategory) {
        boolean changed = page == Page.SEARCH || page == Page.VARIANTS || !category.equals(nextCategory);
        page = Page.BROWSE;
        category = nextCategory;
        query = "";
        if (input != null && !input.query().isEmpty()) input.clear();
        setTyping(false);
        cancelRequest();
        if (catalog == null) requestResults();
        else showEntries(browseEntries(), changed);
    }

    private void updateControls() {
        boolean variants = page == Page.VARIANTS, categories = page == Page.CATEGORIES;
        boolean narrow = clear.getParent() == footer;
        String hint = narrow ? "" : getOrientation() == HORIZONTAL || palette.getOrientation() == HORIZONTAL
                ? "Search" : "Search emoji";
        label(search, variants ? variantName : query.isEmpty() ? hint : query, variants
                ? "Emoji variants for " + variantName
                : "Search emoji in English or Swedish" + (query.isEmpty() ? "" : ": " + query),
                narrow && !query.isEmpty() ? null : "search");
        search.setEnabled(!variants);
        clear.setVisibility(page == Page.SEARCH ? VISIBLE : GONE);
        clear.setEnabled(!query.isEmpty());
        clear.setAlpha(query.isEmpty() ? 0.4f : 1f);
        delete.setContentDescription(queryOwnsInput() ? "Delete from emoji search" : "Delete previous character in app");
        delete.setEnabled(!queryOwnsInput() || !query.isEmpty());
        delete.setAlpha(delete.isEnabled() ? 1f : 0.4f);
        grid.setVisibility(categories ? GONE : VISIBLE);
        categoryMenu.setVisibility(categories ? VISIBLE : GONE);
        if (page == Page.SEARCH) {
            label(primary, narrow ? "" : "Browse", "Browse emoji", "grid");
            label(secondary, narrow ? "" : typing ? "Results" : "Show keys",
                    typing ? "Show emoji results" : "Show search keyboard", typing ? "list" : "keyboard");
        } else if (variants) {
            label(primary, "Cancel", "Cancel emoji variants", "close");
            label(secondary, "Choose a tone", "Choose an emoji variant", "emoji");
        } else {
            label(primary, "Recent", "Recent emoji", "clock");
            if (categories) label(secondary, "Cancel", "Close emoji categories", "close");
            else label(secondary, category.isEmpty() ? "Categories" : category, "Choose emoji category", "chevron_down");
        }
        secondary.setEnabled(!variants);
        select(primary, page == Page.BROWSE && category.equals(RECENT));
        categoryButtons.forEach((name, tile) -> {
            boolean selected = name.equals(category);
            if (tile.isSelected() == selected) return;
            select(tile, selected);
            tile.setTextColor(selected ? theme.onAccent : theme.stripText);
            tile.setBackground(Ui.rounded(selected ? theme.accent : theme.chip, 0, dp(10), 0));
        });
        updateEmpty();
    }

    private static void select(View view, boolean selected) {
        view.setSelected(selected);
        view.setStateDescription(selected ? "Selected" : null);
    }

    /** A labelled palette fits two categories per row; it is built once, never per query. */
    private void buildCategoryMenu() {
        LinearLayout column = new LinearLayout(getContext()), row = null;
        column.setOrientation(VERTICAL);
        for (String name : catalog.categories()) {
            if (categoryButtons.size() % 2 == 0) {
                row = new LinearLayout(getContext());
                column.addView(row, new LayoutParams(MATCH, dp(52)));
            }
            TextView tile = control(name, "Emoji category " + name, "emoji", v -> browse(name));
            tile.setSingleLine(false);
            tile.setMaxLines(2);
            tile.setTextSize(13);
            tile.setBackground(Ui.rounded(theme.chip, 0, dp(10), 0));
            LayoutParams lp = new LayoutParams(0, MATCH, 1);
            lp.setMargins(dp(2), dp(2), dp(2), dp(2));
            row.addView(tile, lp);
            categoryButtons.put(name, tile);
        }
        if (categoryButtons.size() % 2 != 0) row.addView(new View(getContext()), new LayoutParams(0, dp(48), 1));
        categoryMenu.addView(column);
    }

    private void showEntries(List<EmojiCatalog.Entry> next, boolean resetScroll) {
        // Stable lists and unchanged results don't invalidate/rebind the visible grid.
        if (!entries.equals(next)) {
            entries = next;
            cells.notifyDataSetChanged();
        }
        if (resetScroll) grid.setSelection(0);
        grid.setContentDescription(page == Page.VARIANTS ? "Emoji variants"
                : page == Page.SEARCH ? "Emoji search results" : category + " emoji");
        updateEmpty();
    }

    private void updateEmpty() {
        if (page == Page.CATEGORIES) {
            empty.setVisibility(GONE);
            return;
        }
        String text = pending ? catalog == null ? "Loading emoji…" : "Searching…"
                : page == Page.SEARCH && !query.trim().isEmpty() ? "No matches. Try an English or Swedish name."
                : category.equals(RECENT) ? "No recent emoji yet. Choose a category below." : "No supported emoji in this category.";
        if (!TextUtils.equals(empty.getText(), text)) empty.setText(text);
        empty.setVisibility(entries.isEmpty() ? VISIBLE : GONE);
    }

    private void openVariants(EmojiCatalog.Entry base) {
        variantReturnPage = page;
        variantReturnTyping = typing;
        beforeVariants = entries;
        variantPosition = grid.getFirstVisiblePosition();
        variantTop = grid.getChildCount() == 0 ? 0 : grid.getChildAt(0).getTop();
        cancelRequest();
        page = Page.VARIANTS;
        variantName = base.displayName(swedish);
        setTyping(false);
        List<EmojiCatalog.Entry> choices = new ArrayList<>(base.variants);
        choices.add(0, base);
        showEntries(choices, true);
        announceForAccessibility("Variants for " + variantName);
    }

    private void closeVariants() {
        page = variantReturnPage;
        setTyping(variantReturnTyping);
        showEntries(beforeVariants, false);
        beforeVariants = null;
        grid.setSelectionFromTop(variantPosition, variantTop);
    }

    private void pick(EmojiCatalog.Entry entry) {
        if (disposed || pending || entry == null) return;
        host.session("insert_text", "text", entry.emoji, "origin", "emoji");
        EmojiCatalog.history.record(entry.emoji, host.privateContext());
        if (page == Page.VARIANTS) closeVariants();
        // Keep the touched grid stable, including Recents. Its next visit reads the updated history.
    }

    /** The visible vector Back and Android Back have exactly the same single-step destination. */
    boolean back() {
        if (disposed) return false;
        host.toolbar("close-panel");
        return true;
    }

    private boolean queryOwnsInput() {
        return page == Page.SEARCH || page == Page.VARIANTS && variantReturnPage == Page.SEARCH;
    }

    boolean hardwareKey(KeyEvent event) {
        if (!queryOwnsInput()) return false;
        if (event.getAction() != KeyEvent.ACTION_DOWN) return true;
        int key = event.getKeyCode();
        if (key == KeyEvent.KEYCODE_DEL) {
            host.toolbar("backspace");
            return true;
        }
        if (page == Page.VARIANTS) closeVariants();
        if (key == KeyEvent.KEYCODE_ENTER) setTyping(false);
        else if (key == KeyEvent.KEYCODE_ESCAPE) back();
        else {
            int codepoint = event.getUnicodeChar();
            if (codepoint != 0 && (codepoint & KeyCharacterMap.COMBINING_ACCENT) == 0
                    && !Character.isISOControl(codepoint)) input.type(new String(Character.toChars(codepoint)));
        }
        return true;
    }

    void dispose() {
        if (disposed) return;
        disposed = true;
        cancelRequest();
        if (input != null) input.dispose();
        input = null;
        query = "";
        entries = List.of();
        beforeVariants = null;
        search.setText("");
        search.setContentDescription(null);
    }

    /** Geometry comes from the already-parsed original keyboard snapshot, only when it changes. */
    void setKeyboardGeometry(JSONObject snapshot, int width, int gap) {
        JSONArray keys = snapshot == null || width <= 0 ? null : snapshot.optJSONArray("keys");
        if (keys == null || keys.length() == 0) return;
        double left = width, right = 0;
        for (int i = 0; i < keys.length(); i++) {
            JSONObject key = keys.optJSONObject(i);
            if (key == null) continue;
            left = Math.min(left, key.optDouble("x"));
            right = Math.max(right, key.optDouble("x") + key.optDouble("w"));
        }
        leftInset = Math.max(0, (int) Math.floor(left));
        rightInset = Math.max(0, width - (int) Math.ceil(right));
        splitGap = snapshot.optBoolean("split") ? gap : 0;
        updateColumns(width);
    }

    private void updateColumns(int width) {
        // A side palette has its own bounds and does not span the split keyboard.
        boolean side = getOrientation() == HORIZONTAL;
        boolean inline = palette.getOrientation() == HORIZONTAL;
        int left = side || inline ? 0 : leftInset, right = side || inline ? 0 : rightInset;
        if (body.getPaddingLeft() != left || body.getPaddingRight() != right) body.setPadding(left, 0, right, 0);
        width = side ? palette.getLayoutParams().width : width - left - right;
        if (inline) width -= header.getLayoutParams().width + footer.getLayoutParams().width;
        int total = Math.max(1, width / dp(48));
        int gaps = !side && splitGap > 0 && total >= 4 ? Math.max(1, Math.round((float) splitGap / (width / total))) : 0;
        gaps = Math.min(gaps, Math.max(0, total - 2));
        if (gaps > 0 && (total - gaps) % 2 != 0) total--;
        if (gridColumns == total && gapColumns == gaps) return;
        gridColumns = total;
        gapColumns = gaps;
        grid.setNumColumns(total);
        cells.notifyDataSetChanged();
    }

    @Override protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        sizeBody();
        if (w != oldw) updateColumns(w);
    }

    /** Keep the split keyboard full-width. On short tablets the header, results
     * and footer share a row. A turned phone can put the palette beside the keys. */
    record SearchLayout(int sideWidth, int rowsAbove) {
        static final SearchLayout BROWSE = new SearchLayout(0, 0);
        static final SearchLayout STACKED = new SearchLayout(0, 3);
        static final SearchLayout INLINE = new SearchLayout(0, 1);

        // A 320 dp phone has only 160 dp beside the keys. Keep two buttons
        // and a readable query in the header, with three icons in the footer.
        boolean clearInFooter(int row) { return sideWidth > 0 && sideWidth < 5 * row; }
    }

    static SearchLayout fit(int width, int height, int row, int smallestWidthDp, boolean landscape) {
        // In portrait, compare five stacked rows with the letter width of a
        // ten-column keyboard in half the window. Keep full width once there
        // is room for four half-height rows, even on a wide display.
        int keySpace = landscape ? 4 * row : Math.max(row, Math.min(2 * row, width / 4));
        if (height >= 3 * row + keySpace) return SearchLayout.STACKED;
        // Two five-cell control groups and at least two results fit across a tablet.
        if (smallestWidthDp >= 600 && width >= 12 * row) return SearchLayout.INLINE;
        return new SearchLayout(Math.min(width / 2, Math.max(6 * row, width * 2 / 5)), 0);
    }

    private void sizeBody() {
        if (input == null || getHeight() == 0) return;
        var screen = getResources().getConfiguration();
        int row = dp(48);
        SearchLayout layout = typing ? fit(getWidth(), getHeight(), row, screen.smallestScreenWidthDp,
                screen.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE) : SearchLayout.BROWSE;
        boolean side = layout.sideWidth() > 0, inline = layout.rowsAbove() == 1;
        int above = layout.rowsAbove() * row;
        int width = side ? layout.sideWidth() : MATCH, height = above == 0 ? MATCH : above;
        ViewGroup.LayoutParams lp = palette.getLayoutParams();
        if (lp.width != width || lp.height != height) {
            setOrientation(side ? HORIZONTAL : VERTICAL);
            palette.setOrientation(inline ? HORIZONTAL : VERTICAL);
            header.setLayoutParams(new LayoutParams(inline ? 5 * row : MATCH, row));
            footer.setLayoutParams(new LayoutParams(inline ? 5 * row : MATCH, row));
            body.setLayoutParams(inline ? new LayoutParams(0, MATCH, 1) : new LayoutParams(MATCH, 0, 1));
            label(back, side || inline ? "" : "Back", "Back to keyboard", "back");
            ((LayoutParams) back.getLayoutParams()).width = side || inline ? row : dp(88);
            ((LayoutParams) primary.getLayoutParams()).weight = side || inline ? 2 : 1;
            boolean narrow = layout.clearInFooter(row);
            if (narrow != (clear.getParent() == footer)) {
                ((ViewGroup) clear.getParent()).removeView(clear);
                if (narrow) footer.addView(clear, 1);
                else header.addView(clear, header.indexOfChild(delete));
            }
            int pad = narrow ? 0 : dp(8);
            search.setPadding(pad, 0, pad, 0);
            palette.setLayoutParams(new LayoutParams(width, height));
            LayoutParams keys = side ? new LayoutParams(0, MATCH, 1) : new LayoutParams(MATCH, 0, 1);
            keys.gravity = Gravity.BOTTOM;
            input.view().setLayoutParams(keys);
            updateColumns(getWidth());
            updateControls();
        }
        input.view().setHeightLimit(Math.max(1, getHeight() - above));
    }

    /** Split layouts reserve disabled centre cells; entries fill the cells either side. */
    private final class Cells extends BaseAdapter {
        private int perRow() { return gridColumns - gapColumns; }
        EmojiCatalog.Entry entry(int position) {
            int column = position % gridColumns, middle = perRow() / 2;
            if (gapColumns > 0 && column >= middle && column < middle + gapColumns) return null;
            int index = position / gridColumns * perRow() + column;
            if (gapColumns > 0 && column >= middle + gapColumns) index -= gapColumns;
            return index >= 0 && index < entries.size() ? entries.get(index) : null;
        }
        @Override public int getCount() {
            return gapColumns == 0 ? entries.size() : (entries.size() + perRow() - 1) / perRow() * gridColumns;
        }
        @Override public Object getItem(int position) { return entry(position); }
        @Override public long getItemId(int position) { return position; }
        @Override public boolean areAllItemsEnabled() { return false; }
        @Override public boolean isEnabled(int position) { return !pending && entry(position) != null; }
        @Override public View getView(int position, View convert, ViewGroup parent) {
            EmojiCell cell = convert instanceof EmojiCell c ? c : new EmojiCell();
            EmojiCatalog.Entry entry = entry(position);
            cell.bind(entry, page != Page.VARIANTS && entry != null && !entry.root().variants.isEmpty());
            return cell;
        }
    }

    /** Recycled unchanged binds keep the platform TextView's existing text and layout parameters. */
    private final class EmojiCell extends TextView {
        private Object bound = this; // never an entry: the first bind always applies
        private boolean alternatives;
        EmojiCell() {
            super(EmojiPicker.this.getContext());
            setGravity(Gravity.CENTER);
            setTextSize(TypedValue.COMPLEX_UNIT_DIP, 28); // emoji is an icon; don't clip it at large text scale
            setTextColor(theme.stripText);
            setIncludeFontPadding(false);
            setLayoutParams(new AbsListView.LayoutParams(MATCH, dp(48)));
        }
        void bind(EmojiCatalog.Entry entry, boolean hasVariants) {
            if (bound == entry && alternatives == hasVariants) return;
            if (bound != entry) setText(entry == null ? "" : entry.emoji);
            bound = entry;
            alternatives = hasVariants;
            setContentDescription(entry == null ? null : entry.displayName(swedish)
                    + (alternatives ? ". Hold for skin tones and variants" : ""));
            setStateDescription(alternatives ? "Variants available" : null);
            setImportantForAccessibility(entry == null ? IMPORTANT_FOR_ACCESSIBILITY_NO : IMPORTANT_FOR_ACCESSIBILITY_YES);
            invalidate();
        }
        @Override protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            if (alternatives) Icons.draw(canvas, "chevron_down", getWidth() - dp(8), getHeight() - dp(8), dp(10), theme.stripSecondary);
        }
    }
}
