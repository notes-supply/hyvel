package supply.notes.hyvel;

import android.animation.ObjectAnimator;
import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.InsetDrawable;
import android.text.Editable;
import android.text.Html;
import android.text.InputType;
import android.text.SpannableString;
import android.text.TextWatcher;
import android.text.style.ForegroundColorSpan;
import android.text.style.RelativeSizeSpan;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.RadioButton;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Switch;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

import supply.notes.hyvel.Page.Kind;
import supply.notes.hyvel.Page.Row;

/**
 * A column of rows as Android's own views. It knows kinds of rows and nothing about settings. A row that is still there
 * keeps its view, and the row in use never leaves the screen, so focus, scrolling and TalkBack stay where they were.
 */
final class Rows {
    interface Used { void by(String id, String value, boolean moving); }

    /** View ids by row, so that Android puts focus, cursor and scrolling back after it recreates the app. */
    private static final Map<String, Integer> IDS = new HashMap<>();
    private static Typeface heading;

    private final Context c;
    private final LinearLayout column;
    private final boolean sheet;
    private final Used used;
    private final Map<String, View> views = new HashMap<>();
    private final Map<View, Row> shown = new HashMap<>();
    private Page look;
    private View last;
    private boolean busy;

    Rows(LinearLayout column, boolean sheet, Used used) {
        c = column.getContext();
        this.column = column;
        this.sheet = sheet;
        this.used = used;
        if (heading == null) heading = new Typeface.Builder(c.getAssets(), "fonts/inter.ttf").setFontVariationSettings("'wght' 600").build();
    }

    void show(Page page, List<Row> rows) {
        boolean redress = look != null && (look.words() != page.words() || look.control() != page.control() || look.card() != page.card());
        look = page;
        busy = true;
        Map<ViewGroup, List<View>> want = new LinkedHashMap<>();
        want.put(column, new ArrayList<>());
        Set<String> kept = new HashSet<>();
        ViewGroup into = column, line = null;
        for (Row row : rows) {
            kept.add(row.id());
            if (row.kind() == Kind.Open) { into = column; continue; }
            View v = views.get(row.id());
            if (v == null || shown.get(v).kind() != row.kind()) {
                v = make(row);
                v.setId(IDS.computeIfAbsent(row.id(), id -> View.generateViewId()));
                views.put(row.id(), v);
            }
            Row was = shown.put(v, row);
            // Whatever a person moved may have to move back.
            if (redress || v == last || !row.equals(was)) bind(v, row, was, into != column);
            if (row.kind() == Kind.Card) {
                want.get(column).add(v);
                want.put(into = (ViewGroup) v, new ArrayList<>());
                continue;
            }
            if (!row.beside() || line == null) {
                List<View> above = want.get(into);
                if (into != column && !above.isEmpty() && !row.under()) above.add(part("rule " + row.id(), kept, () -> new View(c), r -> {
                    r.setBackgroundColor(look.rule());
                    if (r.getLayoutParams() == null) r.setLayoutParams(new LinearLayout.LayoutParams(-1, dp(1)));
                }));
                // Two pages may have a row of the same name, and lines of other kinds.
                line = (ViewGroup) part("line " + row.kind() + " " + row.id(), kept, () -> line(row.kind()), l -> {});
                above.add(line);
                want.put(line, new ArrayList<>());
            }
            want.get(line).add(v);
        }
        ScrollView scroll = column.getParent() instanceof ScrollView s ? s : null;
        int y = last != null && scroll != null ? height(last) : 0;
        want.forEach(this::arrange);
        views.entrySet().removeIf(e -> !kept.contains(e.getKey()) && forget(e.getValue()));
        busy = false;
        // After the next layout: rows may have come and gone above the one in use.
        View here = last;
        if (here != null && scroll != null) scroll.post(() -> { if (here.isAttachedToWindow()) scroll.scrollBy(0, height(here) - y); });
    }

    /** Brings a row into view and lights it up for a moment, for someone who was led to it. */
    void light(String id) {
        View v = views.get(id);
        if (v == null || !(column.getParent() instanceof ScrollView scroll)) return;
        // Once it has its place.
        scroll.post(() -> {
            if (!v.isAttachedToWindow()) return;
            int[] page = new int[2];
            scroll.getLocationInWindow(page);
            scroll.scrollBy(0, height(v) - page[1] - scroll.getHeight() / 4);
            GradientDrawable glow = round(look.control(), 12, 0, 0);
            glow.setBounds(0, 0, v.getWidth(), v.getHeight());
            glow.setAlpha(GLOW);
            v.getOverlay().add(glow);
            if (ValueAnimator.areAnimatorsEnabled()) ObjectAnimator.ofInt(glow, "alpha", 0, GLOW, GLOW, 0).setDuration(1500).start();
            v.postDelayed(() -> v.getOverlay().remove(glow), 1500);
            v.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
        });
    }

    private static final int GLOW = 60;

    private static int height(View v) {
        int[] at = new int[2];
        v.getLocationInWindow(at);
        return at[1];
    }

    private boolean forget(View v) { shown.remove(v); if (last == v) last = null; return true; }

    /** A view that is no row: a line or a rule. */
    private View part(String id, Set<String> kept, java.util.function.Supplier<View> make, java.util.function.Consumer<View> bind) {
        kept.add(id);
        View v = views.computeIfAbsent(id, i -> make.get());
        bind.accept(v);
        return v;
    }

    private ViewGroup line(Kind first) {
        if (first == Kind.Tile) return new Flow(c, Math.round(dp(76) * Math.max(1, c.getResources().getConfiguration().fontScale)), 5, true);
        if (first == Kind.Chip) {
            Flow chips = new Flow(c, dp(44), 99, false);
            LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(-1, -2);
            at.bottomMargin = dp(8);
            chips.setLayoutParams(at);
            return chips;
        }
        LinearLayout line = new LinearLayout(c);
        line.setGravity(Gravity.CENTER);
        line.setBaselineAligned(false);
        // Ten keys to a line; a shorter one stands in the middle.
        if (first == Kind.Cap) line.setWeightSum(10);
        return line;
    }

    /** `now` gets exactly `want`. Other views go around the one in use: whatever leaves its parent loses its focus. */
    private void arrange(ViewGroup now, List<View> want) {
        Set<View> wanted = new HashSet<>(want);
        for (int i = now.getChildCount() - 1; i >= 0; i--) if (!wanted.contains(now.getChildAt(i))) now.removeViewAt(i);
        for (int i = 0; i < want.size(); i++) {
            View v = want.get(i);
            if (now.getChildAt(i) == v) continue;
            if (v.getParent() == now && holds(v, last)) { while (now.getChildAt(i) != v) now.removeViewAt(i); continue; }
            if (v.getParent() != null) ((ViewGroup) v.getParent()).removeView(v);
            now.addView(v, i);
        }
    }

    private static boolean holds(View v, View inside) {
        for (Object p = inside; p != null; p = p instanceof View w ? w.getParent() : null) if (p == v) return true;
        return false;
    }

    private void use(View v, String value, boolean moving) {
        if (busy) return;
        last = v;
        used.by(shown.get(v).id(), value, moving);
    }

    private int dp(float v) { return Math.round(v * c.getResources().getDisplayMetrics().density); }

    // ---- one view for each kind ----

    private View make(Row row) {
        switch (row.kind()) {
            case Card -> {
                LinearLayout card = new LinearLayout(c);
                card.setOrientation(LinearLayout.VERTICAL);
                return card;
            }
            case Heading, Note, Sample, Words -> {
                TextView t = new TextView(c);
                t.setAccessibilityHeading(row.kind() == Kind.Heading);
                t.setTextIsSelectable(sheet);
                return t;
            }
            case Switch, Radio, Check -> {
                CompoundButton b = row.kind() == Kind.Switch ? toggle() : row.kind() == Kind.Radio ? new RadioButton(c) : new CheckBox(c);
                // A switch can be dragged; a choice made again is still an answer.
                if (row.kind() == Kind.Radio) b.setOnClickListener(v -> use(v, "", false));
                else b.setOnCheckedChangeListener((v, on) -> use(v, "", false));
                return b;
            }
            case Link, Picture -> {
                LinearLayout link = new LinearLayout(c);
                link.setGravity(Gravity.CENTER_VERTICAL);
                link.setMinimumHeight(dp(56));
                link.addView(new ImageView(c));
                link.addView(new TextView(c), new LinearLayout.LayoutParams(0, -2, 1));
                link.addView(new ImageView(c), new LinearLayout.LayoutParams(dp(20), dp(24)));
                return press(link);
            }
            case Action, Button -> {
                Button b = new Button(c, null, 0);
                b.setClickable(true);
                b.setFocusable(true);
                b.setMinimumHeight(dp(48));
                b.setMinimumWidth(dp(48));
                return press(b);
            }
            case Tile -> {
                LinearLayout tile = new LinearLayout(c);
                tile.setOrientation(LinearLayout.VERTICAL);
                tile.setGravity(Gravity.CENTER_HORIZONTAL);
                tile.setPadding(0, dp(6), 0, dp(4));
                tile.addView(new ImageView(c));
                tile.addView(new TextView(c));
                return press(tile);
            }
            case Chip -> { return press(new ImageView(c)); }
            case Cap -> {
                TextView cap = new TextView(c);
                cap.setGravity(Gravity.CENTER);
                cap.setAutoSizeTextTypeUniformWithConfiguration(9, 17, 1, TypedValue.COMPLEX_UNIT_SP);
                return press(cap);
            }
            case Slider -> { return slider(row); }
            case Field -> { return field(row); }
            case Progress -> {
                ProgressBar bar = new ProgressBar(c, null, android.R.attr.progressBarStyleHorizontal);
                bar.setMinimumHeight(dp(24));
                return bar;
            }
            default -> throw new IllegalStateException("row " + row.kind());
        }
    }

    private View press(View v) {
        TypedValue ripple = new TypedValue();
        c.getTheme().resolveAttribute(android.R.attr.selectableItemBackground, ripple, true);
        v.setForeground(c.getDrawable(ripple.resourceId));
        v.setOnClickListener(w -> use(w, "", false));
        return v;
    }

    /** `was` is what the view showed before, or null. */
    private void bind(View v, Row row, Row was, boolean card) {
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(row.wide() ? 0 : -2, -2, row.wide() ? 1 : 0);
        v.setLayoutParams(at);
        if (row.news()) v.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        switch (row.kind()) {
            case Card -> {
                v.setLayoutParams(at = new LinearLayout.LayoutParams(-1, -2));
                at.topMargin = dp(row.now());
                boolean keys = row.fill() != 0;
                v.setBackground(round(keys ? row.fill() : look.card(), keys ? 16 : 14, 0, 0));
                v.setPadding(dp(keys ? 2 : 12), dp(keys ? 6 : 4), dp(keys ? 2 : 12), dp(keys ? 6 : 4));
            }
            case Heading -> {
                TextView t = words((TextView) v, row.title(), row.now(), look.words());
                t.setTypeface(heading);
                int size = row.now();
                // A page's own title stands where Back would, and small ones over a card.
                t.setPaddingRelative(dp(size == 28 ? 4 : size == 22 && !row.beside() ? 20 : 0), dp(size >= 22 ? 12 : size == 14 ? 20 : 16), 0, dp(size >= 22 ? 12 : size == 14 ? 6 : 8));
            }
            case Note -> {
                TextView t = words((TextView) v, row.rich() ? Html.fromHtml(row.title(), Html.FROM_HTML_MODE_COMPACT) : row.title(), row.mono() ? 11 : 14,
                        row.ink() != 0 ? row.ink() : sheet ? look.words() : look.quiet());
                if (row.mono()) t.setTypeface(Typeface.MONOSPACE);
                t.setPadding(0, dp(8), 0, dp(8));
                t.setLineSpacing(0, 1.15f);
            }
            case Sample -> {
                words((TextView) v, row.title(), 18, look.words());
                v.setContentDescription(row.name());
                v.setPadding(dp(14), dp(14), dp(14), dp(14));
                v.setBackground(round(look.tint(), 12, 0, 0));
                at.setMargins(0, dp(8), 0, dp(12));
            }
            case Words -> {
                iconed(words((TextView) v, summary(row), 16, look.words()), row);
                v.setPadding(0, dp(12), 0, dp(12));
            }
            case Switch, Radio, Check -> {
                CompoundButton b = (CompoundButton) v;
                iconed(words(b, summary(row), 16, look.words()), row);
                b.setChecked(row.on());
                b.setMinHeight(dp(row.kind() == Kind.Switch ? 56 : 48));
                b.setPadding(b.getPaddingLeft(), dp(12), b.getPaddingRight(), dp(12));
                if (b instanceof Switch s) {
                    s.setThumbTintList(states(look.card(), look.quiet()));
                    s.setTrackTintList(states(look.control(), look.track()));
                } else b.setButtonTintList(states(look.control(), look.quiet()));
            }
            case Link, Picture -> link((LinearLayout) v, row, card);
            case Action -> {
                Button b = (Button) v;
                boolean first = row.wide() && !row.beside();
                words(b, row.title(), first ? 16 : 14, row.ink() != 0 ? row.ink() : look.control());
                b.setGravity(first ? Gravity.START | Gravity.CENTER_VERTICAL : Gravity.CENTER);
                Picture icon = picture(row);
                b.setCompoundDrawablesRelative(icon == null || !row.id().equals("back") ? icon : icon.pointing(), null, null, null);
                b.setCompoundDrawablePadding(row.title().isEmpty() ? 0 : dp(first ? 14 : 8));
                int side = first && !row.title().isEmpty() ? 0 : dp(row.title().isEmpty() ? 13 : 12);
                b.setPadding(side, 0, side, 0);
                named(b, row);
            }
            case Button -> {
                Button b = (Button) v;
                words(b, row.title(), 15, row.on() ? look.card() : look.control());
                b.setTypeface(Typeface.DEFAULT_BOLD);
                b.setGravity(Gravity.CENTER);
                b.setPadding(dp(8), dp(6), dp(8), dp(6));
                b.setBackground(round(row.on() ? look.control() : 0, 14, look.control(), 1));
                at.setMargins(0, dp(4), 0, dp(8));
                if (row.beside()) at.setMarginStart(dp(8));
                named(b, row);
            }
            case Slider -> slide((LinearLayout) v, row);
            case Field -> write((LinearLayout) v, row, was);
            case Progress -> {
                ProgressBar bar = (ProgressBar) v;
                at.height = dp(24);
                tint(bar);
                bar.setIndeterminateTintList(ColorStateList.valueOf(look.control()));
                bar.setIndeterminate(row.now() < 0);
                bar.setProgress(row.now());
            }
            case Tile -> {
                LinearLayout tile = (LinearLayout) v;
                ((ImageView) tile.getChildAt(0)).setImageDrawable(picture(row));
                TextView name = words((TextView) tile.getChildAt(1), row.title(), 12, row.on() ? look.words() : look.quiet());
                name.setGravity(Gravity.CENTER);
                name.setPadding(0, dp(4), 0, 0);
                named(tile, row);
            }
            case Chip -> {
                ImageView chip = (ImageView) v;
                chip.setBackground(new InsetDrawable(round(row.fill(), 18, row.ink(), row.on() ? 3 : 1), dp(4)));
                chip.setImageDrawable(picture(row));
                chip.setScaleType(ImageView.ScaleType.CENTER);
                chip.setMinimumHeight(dp(44));
                named(chip, row);
            }
            case Cap -> {
                TextView cap = (TextView) v;
                cap.setText(row.title());
                cap.setTextColor(row.ink());
                cap.setBackground(round(row.fill(), 7, 0, 0));
                at.height = dp(56);
                at.setMargins(dp(2), dp(2), dp(2), dp(2));
                named(cap, row);
            }
            default -> {}
        }
        if (row.kind() == Kind.Action || row.kind() == Kind.Button) {
            v.setEnabled(row.live());
            v.setAlpha(row.live() ? 1 : .38f);
        }
    }

    private void iconed(TextView t, Row row) {
        t.setCompoundDrawablesRelative(picture(row), null, null, null);
        t.setCompoundDrawablePadding(dp(14));
    }

    private static void named(View v, Row row) { v.setContentDescription(row.name().equals(row.title()) ? null : row.name()); }

    private TextView words(TextView t, CharSequence text, int sp, int color) {
        if (!text.toString().contentEquals(t.getText()) || !(text instanceof String)) t.setText(text);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        t.setTextColor(color);
        return t;
    }

    /** One text for the title and the quieter words under it. */
    private CharSequence summary(Row row) {
        if (row.about().isEmpty()) return row.title();
        int from = row.title().length() + 1;
        SpannableString all = new SpannableString(row.title() + "\n" + row.about());
        all.setSpan(new ForegroundColorSpan(look.quiet()), from, all.length(), 0);
        all.setSpan(new RelativeSizeSpan(.84f), from, all.length(), 0);
        return all;
    }

    private GradientDrawable round(int fill, float radius, int stroke, int width) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill);
        g.setCornerRadius(dp(radius));
        if (width > 0) g.setStroke(dp(width), stroke);
        return g;
    }

    private static ColorStateList states(int on, int off) { return new ColorStateList(new int[][] {{android.R.attr.state_checked}, {}}, new int[] {on, off}); }

    private Picture picture(Row row) { return row.picture().isEmpty() ? null : new Picture(c, row.picture(), row.across(), row.high(), row.shown() == 0 ? row.across() : row.shown()); }

    private Switch toggle() {
        Switch s = new Switch(c);
        s.setShowText(false);
        s.setSplitTrack(false);
        s.setSwitchPadding(dp(12));
        s.setSwitchMinWidth(dp(46));
        GradientDrawable track = round(-1, 13, 0, 0), thumb = round(-1, 10, 0, 0);
        track.setSize(dp(46), dp(26));
        track.setPadding(dp(3), dp(3), dp(3), dp(3));
        thumb.setSize(dp(20), dp(20));
        s.setTrackDrawable(track);
        s.setThumbDrawable(new InsetDrawable(thumb, dp(3)));
        return s;
    }

    private void link(LinearLayout v, Row row, boolean card) {
        ImageView picture = (ImageView) v.getChildAt(0), arrow = (ImageView) v.getChildAt(2);
        words((TextView) v.getChildAt(1), summary(row), 16, row.ink() != 0 ? row.ink() : look.words()).setVisibility(row.title().isEmpty() ? View.GONE : View.VISIBLE);
        named(v, row);
        picture.setVisibility(row.picture().isEmpty() ? View.GONE : View.VISIBLE);
        picture.setImageDrawable(picture(row));
        picture.setPaddingRelative(0, 0, dp(14), 0);
        // The arrow paints the last 8 dp, in line with the switches above and below it.
        arrow.setImageDrawable(new Picture(c, look.arrow(), 20, 24, 20).pointing());
        arrow.setVisibility(row.kind() == Kind.Link ? View.VISIBLE : View.GONE);
        int side = dp(card || sheet ? 0 : 12);
        v.setPadding(side, dp(12), side, dp(12));
        v.setSelected(row.on());
        v.setBackground(row.on() ? round(look.rule(), 12, 0, 0) : null);
    }

    // ---- sliders ----

    private View slider(Row row) {
        LinearLayout box = new LinearLayout(c), top = new LinearLayout(c);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(0, dp(10), 0, dp(10));
        top.setGravity(Gravity.CENTER_VERTICAL);
        top.addView(new TextView(c), new LinearLayout.LayoutParams(0, -2, 1));
        TextView value = new TextView(c);
        value.setPaddingRelative(dp(12), 0, 0, 0);
        top.addView(value);
        Button reset = new Button(c, null, 0);
        reset.setText("Reset");
        reset.setGravity(Gravity.CENTER);
        reset.setPadding(dp(12), 0, 0, 0);
        press(reset);
        reset.setOnClickListener(v -> use(box, "", false));
        top.addView(reset, new LinearLayout.LayoutParams(-2, dp(48)));
        box.addView(top);
        SeekBar bar = new SeekBar(c);
        bar.setId(IDS.computeIfAbsent(row.id() + " bar", id -> View.generateViewId()));
        bar.setSaveEnabled(false);
        bar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            private boolean held;
            private void now(boolean moving) { use(box, Integer.toString(bar.getProgress() * shown.get(box).step()), moving); }
            // The arrow keys and TalkBack change it without holding it.
            @Override public void onProgressChanged(SeekBar b, int at, boolean person) { if (person) now(held); }
            @Override public void onStartTrackingTouch(SeekBar b) { held = true; }
            @Override public void onStopTrackingTouch(SeekBar b) { held = false; now(false); }
        });
        box.addView(bar, -1, dp(48));
        return box;
    }

    private void slide(LinearLayout box, Row row) {
        LinearLayout top = (LinearLayout) box.getChildAt(0);
        words((TextView) top.getChildAt(0), row.title(), 16, look.words());
        words((TextView) top.getChildAt(1), row.value(), 14, look.control());
        TextView reset = words((TextView) top.getChildAt(2), "Reset", 14, look.control());
        reset.setContentDescription("Reset " + row.title() + " to the preset");
        reset.setVisibility(row.on() ? View.VISIBLE : View.GONE);
        SeekBar bar = (SeekBar) box.getChildAt(1);
        bar.setMin(row.least() / row.step());
        bar.setMax(row.most() / row.step());
        bar.setProgress(row.now() / row.step());
        bar.setContentDescription(row.title());
        bar.setStateDescription(row.value());
        tint(bar);
        bar.setThumbTintList(ColorStateList.valueOf(look.control()));
    }

    private void tint(ProgressBar bar) {
        bar.setProgressTintList(ColorStateList.valueOf(look.control()));
        bar.setProgressBackgroundTintList(ColorStateList.valueOf(look.quiet()));
    }

    // ---- fields ----

    private static final int TEXT = InputType.TYPE_CLASS_TEXT, PLAIN = TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
    /** In the order of `settings.Writes`. */
    private static final int[] WRITES = {PLAIN, TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES, TEXT | InputType.TYPE_TEXT_VARIATION_URI,
            TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD, PLAIN | InputType.TYPE_TEXT_FLAG_MULTI_LINE, InputType.TYPE_CLASS_NUMBER};

    private View field(Row row) {
        LinearLayout box = new LinearLayout(c);
        box.setOrientation(LinearLayout.VERTICAL);
        EditText e = new EditText(c);
        boolean lines = row.now() == 4;
        e.setId(IDS.computeIfAbsent(row.id() + " text", id -> View.generateViewId()));
        // Android saves a field's text when it closes the app: never what may be a key.
        if (row.now() == 3) e.setSaveEnabled(false);
        e.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        e.setInputType(WRITES[row.now()]);
        e.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | (lines ? 0 : EditorInfo.IME_ACTION_DONE));
        e.setSelectAllOnFocus(sheet && !lines);
        if (lines) { e.setMinLines(3); e.setMaxLines(12); e.setGravity(Gravity.TOP | Gravity.START); }
        e.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int at, int n, int now) {}
            @Override public void onTextChanged(CharSequence s, int at, int n, int now) {}
            @Override public void afterTextChanged(Editable s) { use(box, s.toString(), true); }
        });
        e.setOnFocusChangeListener((v, has) -> { if (!has) use(box, e.getText().toString(), false); });
        e.setOnEditorActionListener((v, what, key) -> { if (!lines) use(box, e.getText().toString(), false); return false; });
        box.addView(new TextView(c));
        box.addView(e, -1, -2);
        return box;
    }

    private void write(LinearLayout box, Row row, Row was) {
        TextView label = words((TextView) box.getChildAt(0), row.title(), 14, look.quiet());
        EditText e = (EditText) box.getChildAt(1);
        boolean bare = row.title().isEmpty();
        label.setVisibility(bare ? View.GONE : View.VISIBLE);
        label.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        box.setPadding(0, dp(bare ? 0 : 8), 0, dp(bare ? 0 : 8));
        e.setTextColor(look.words());
        e.setHint(row.about());
        e.setHintTextColor(look.quiet());
        e.setContentDescription(row.name());
        if ((was == null || !row.value().equals(was.value())) && !row.value().contentEquals(e.getText())) {
            e.setText(row.value());
            if (e.hasFocus()) e.selectAll();
        }
        e.setError(row.wrong().isEmpty() ? null : row.wrong());
        if (row.on() && was == null) e.post(() -> { if (e.requestFocus()) c.getSystemService(InputMethodManager.class).showSoftInput(e, 0); });
        if (bare) {
            // At the top of a page, where Back is before it.
            if (row.beside()) ((LinearLayout.LayoutParams) box.getLayoutParams()).setMargins(0, dp(6), dp(4), dp(6));
            e.setBackground(round(look.card(), 14, look.rule(), 1));
            e.setPadding(dp(12), 0, dp(12), 0);
            e.setMinHeight(dp(56));
            e.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
            e.setCompoundDrawablesRelative(picture(row), null, null, null);
            e.setCompoundDrawablePadding(dp(12));
        } else e.setBackgroundTintList(ColorStateList.valueOf(look.control()));
    }
}
