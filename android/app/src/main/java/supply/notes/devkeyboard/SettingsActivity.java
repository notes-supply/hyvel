package supply.notes.devkeyboard;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.os.Bundle;
import android.provider.Settings;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.ArrayAdapter;
import android.widget.ListView;
import android.widget.SearchView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.IntConsumer;
import java.util.function.IntFunction;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * One settings screen. On a wide display the index stays beside the active
 * section. Only that section builds controls or asks for data.
 */
public final class SettingsActivity extends Activity {
    static final int REQ_UPDATES = 6, REQ_MIC = 3, REQ_DATASET_EXPORT = 4, REQ_DATASET_HEX_EXPORT = 5;
    static final String DISCLOSURE =
            "Cloud voice input sends your recorded audio to the provider at the endpoint you configure, "
            + "after you stop recording. Surrounding typed text is never sent. API usage may be billed by the "
            + "provider (a ChatGPT subscription does not include API billing). Clean up additionally sends the "
            + "transcript and the app's field type for formatting, never nearby text or chat history. "
            + "Voice is unavailable in private mode and password fields.";

    private enum Page {
        HOME("Hyvel"), TYPING("Typing"), LANGUAGES("Languages"), PACKS("Vocabulary packs"), LAYOUT("Layout"), FEEL("Key feel"), VOICE("Dictation"),
        GIFS("GIF search"), CLIPS("Clipboard"), LOG("Typing log"), ABOUT("About"),
        INSTALLED("Release notes"), UPDATE("Release notes"), THEME("Theme"), EDIT("Customize theme"), KEYS("Symbol shortcuts");
        final String title;
        Page(String title) { this.title = title; }
    }

    private Page page;
    private String layer = "base";
    private boolean wide, enabled = true;
    private UserSettings settings;
    private Theme theme;
    private LinearLayout root, detail, content, menu;
    private ScrollView index, scroll;
    private LocalKeyboard preview;
    private TextView sample;
    private android.window.OnBackInvokedCallback back;
    private TextView status;
    private Updates updates;
    private UpdateCard updateCard;
    private boolean resumed, packsFromHome;
    private final Runnable updateListener = () -> {
        if (updateCard != null) {
            if (updates.step == null) updates.seen();
            updateCard.render();
        }
    };
    private EditorDialog activeEditor;
    private record LanguageDraft(List<String> initial, java.util.Set<String> selected) {}
    private LanguageDraft languageDraft;
    private final Runnable clearStatus = () -> status("");

    private static WindowInsets fitContent(View v, WindowInsets insets) {
        android.graphics.Insets i = insets.getInsets(WindowInsets.Type.systemBars()
                | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
        v.setPadding(i.left, i.top, i.right, i.bottom);
        return insets;
    }

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        updates = Updates.get(this);
        packsFromHome = saved != null && saved.getBoolean("packsFromHome");
        if (getActionBar() != null) getActionBar().hide();
        getWindow().setDecorFitsSystemWindows(false);
        if (saved != null) layer = saved.getString("layer", "base");
        settings = new UserSettings(new ConfigStore(this));
        VoiceRecoveryFiles.afterDiscard(this, null);
        AppData.get(this).ensureLoaded();
        android.content.res.Configuration config = getResources().getConfiguration();
        wide = config.screenWidthDp >= 680 && config.fontScale <= 1.3f;
        root = Ui.column(this);
        root.setFocusableInTouchMode(true);
        root.setOnApplyWindowInsetsListener(SettingsActivity::fitContent);
        LinearLayout panes = Ui.row(this);
        root.addView(panes, new LinearLayout.LayoutParams(-1, 0, 1));
        index = new ScrollView(this);
        index.addView(menu = Ui.padded(this, 12, 24));
        panes.addView(index, wide ? Ui.dp(this, 312) : -1, -1);
        detail = Ui.column(this);
        panes.addView(detail, new LinearLayout.LayoutParams(0, -1, 1));
        scroll = new ScrollView(this);
        scroll.addView(content = Ui.padded(this, 4, 24));
        detail.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        theme = Theme.of(this, settings.get("theme"), settings.object("theme_custom"));
        status = Ui.text(this, theme, "", 14, false);
        status.setPadding(Ui.dp(this, 20), Ui.dp(this, 8), Ui.dp(this, 20), Ui.dp(this, 8));
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        status.setVisibility(View.GONE);
        root.addView(status);
        setContentView(root);
        show(saved == null ? route(getIntent()) : Page.valueOf(saved.getString("section", "HOME")),
                saved == null ? 0 : saved.getInt("scroll"));
        if (saved != null && page == Page.LANGUAGES
                && settings.languages().equals(saved.getStringArrayList("languageBase"))) {
            editLanguages(settings.languages(), saved.getStringArrayList("languageDraft"));
        } else if (getLastNonConfigurationInstance() instanceof HintEditor.State state) {
            new HintEditor(this, state);
        }
    }

    @Override public Object onRetainNonConfigurationInstance() {
        return activeEditor instanceof HintEditor hints ? hints.retain() : null;
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putString("section", page.name());
        out.putString("layer", layer);
        out.putBoolean("packsFromHome", packsFromHome);
        out.putInt("scroll", scroll.getScrollY());
        // A fold can recreate the activity mid-selection. Keep only the codes,
        // never the search text or a reference to the old activity.
        if (editingLanguages()) {
            out.putStringArrayList("languageBase", new ArrayList<>(languageDraft.initial()));
            out.putStringArrayList("languageDraft", new ArrayList<>(languageDraft.selected()));
        }
    }

    private Page parent() {
        return switch (page) {
            case HOME -> null;
            case EDIT -> Page.THEME;
            case INSTALLED, UPDATE -> Page.ABOUT;
            case LANGUAGES -> Page.TYPING;
            case PACKS -> packsFromHome ? (wide ? null : Page.HOME) : Page.TYPING;
            case KEYS, THEME -> Page.LAYOUT;
            default -> wide ? null : Page.HOME;
        };
    }

    @android.annotation.SuppressLint("GestureBackNavigation") // API 31/32; 33+ registers `back` for child sections.
    @Override
    public void onBackPressed() {
        if (parent() != null) show(parent(), 0);
        else super.onBackPressed();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        Page destination = route(intent);
        // The globe in the search field can open this very page again.
        if (destination == Page.LANGUAGES && editingLanguages()) return;
        if (activeEditor != null && !(activeEditor instanceof HintEditor)) activeEditor.dismiss();
        show(destination, 0);
    }

    private boolean editingLanguages() {
        return page == Page.LANGUAGES && languageDraft != null && activeEditor != null && activeEditor.isShowing();
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        UpdateJob.restore(this);
        updates.observe(updateListener);
        if (updateCard != null) {
            updates.seen();
            updateCard.refresh();
        }
        InputMethodManager imm = getSystemService(InputMethodManager.class);
        boolean available = imm != null && imm.getEnabledInputMethodList().stream()
                .anyMatch(i -> i.getPackageName().equals(getPackageName()));
        boolean changed = enabled != available;
        enabled = available;
        if (settings.reloadIfChanged()) {
            theme = Theme.of(this, settings.get("theme"), settings.object("theme_custom"));
            rebuild();
        } else if (changed) rebuild();
    }

    @Override
    protected void onPause() {
        resumed = false;
        updates.detach(updateListener);
        // A text field being edited stores what it shows (its focus-loss path).
        View focused = getCurrentFocus();
        if (focused instanceof EditText) focused.clearFocus();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (activeEditor != null) activeEditor.dismiss();
        if (status != null) status.removeCallbacks(clearStatus);
        if (preview != null) preview.dispose();
        super.onDestroy();
    }

    private static Page route(Intent intent) {
        String s = intent.getStringExtra("page");
        if (s == null) return Page.HOME;
        if (s.startsWith("voice") || s.equals("cleanup-prompt")) return Page.VOICE;
        return switch (s) {
            case "about" -> Page.ABOUT;
            case "typing" -> Page.TYPING;
            case "languages" -> Page.LANGUAGES;
            case "gifs" -> Page.GIFS;
            case "dataset" -> Page.LOG;
            case "clipboard-settings" -> Page.CLIPS;
            case "theme" -> Page.THEME;
            default -> Page.HOME;
        };
    }

    void status(String s) {
        status.removeCallbacks(clearStatus);
        status.setText(s);
        status.setTextColor(s.startsWith("Not") ? theme.danger : theme.text);
        status.setVisibility(s.isEmpty() ? View.GONE : View.VISIBLE);
        if (!s.isEmpty()) status.postDelayed(clearStatus, 4000);
    }

    /** Store one setting; the page is rebuilt when `rebuild` (dependent rows appear or go). */
    private void set(String key, Object value, boolean rebuild) {
        String err = settings.set(key, value);
        if (err != null) status("Not saved: " + err);
        else if (key.equals("android_dictionary") || key.equals("share_dictionary")
                || key.equals("learn_words") || key.equals("pack_order") || key.equals("gif_search")
                || key.equals("compact_toolbar"))
            KeyboardService.reloadSettings();
        if (rebuild || err != null) rebuild();
        if (err == null && (page == Page.FEEL || page == Page.KEYS || page == Page.LAYOUT)) {
            if (preview != null) preview.session("set_config", "settings", settings.json());
            if (key.equals("vibration_style") || key.equals("haptics") || key.equals("key_sound"))
                new Haptics(this).play(root, "press", settings.integer("haptics"), settings.get("vibration_style"),
                        settings.bool("key_sound"));
        }
    }

    void rebuild() {
        menu.removeAllViews(); // a setting changed a summary or the active palette
        show(page, scroll.getScrollY());
    }

    private void show(Page next, int y) {
        WindowInsetsController insets = getWindow().getInsetsController();
        if (next != page && getCurrentFocus() instanceof EditText) insets.hide(WindowInsets.Type.ime());
        Ui.tintBars(getWindow(), theme);
        root.requestFocus(); // commit a focused text option before removing its view
        if (preview != null && page != next) hidePreview();
        if (wide) highlight(page, false);
        page = wide && next == Page.HOME ? Page.TYPING : next;
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            android.window.OnBackInvokedDispatcher d = getOnBackInvokedDispatcher();
            if (back != null) d.unregisterOnBackInvokedCallback(back);
            back = parent() == null ? null : this::onBackPressed;
            if (back != null) d.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, back);
        }
        root.setBackgroundColor(theme.page);
        index.setVisibility(wide && page != Page.EDIT && page != Page.KEYS || page == Page.HOME ? View.VISIBLE : View.GONE);
        if (index.getVisibility() == View.VISIBLE && menu.getChildCount() == 0) overview();
        if (wide) highlight(page, true);
        updateCard = null;
        content.removeAllViews();
        detail.setVisibility(page == Page.HOME ? View.GONE : View.VISIBLE);
        if (page == Page.HOME) return;
        if (detail.getChildCount() > 1) detail.removeViewAt(0);
        detail.addView(heading(page), 0);
        detail.setAccessibilityPaneTitle(page.title);
        LinearLayout c = card(content);
        switch (page) {
            case TYPING -> typing(c);
            case LANGUAGES -> languages(c);
            case PACKS -> packs(c);
            case LAYOUT -> layout(c);
            case KEYS -> shortcuts(c);
            case FEEL -> feedback(c);
            case VOICE -> dictation(c);
            case LOG -> DatasetPage.build(this, theme, c);
            case GIFS -> {
                Ui.switchRow(this, theme, c, "GIF search", "Show GIFs in the tools above the keys. Hidden in private fields.",
                        settings.bool("gif_search"), on -> set("gif_search", on, true));
                if (settings.bool("gif_search")) {
                    boolean personal = SecretStore.gifs(this).status(GifSearch.API) == SecretStore.Status.SAVED;
                    c.addView(Ui.body(this, theme, "The Noto reactions work offline. "
                            + (GifSearch.BUNDLED ? "" : "Add a key to search GIPHY. ")
                            + "GIPHY receives searches you submit in its tab and image requests, "
                            + "including when an app opens a GIF you share. "
                            + "Hyvel keeps no search history."));
                    if (GifSearch.BUNDLED && !personal) {
                        c.addView(Ui.linkRow(this, theme, "key", "Use a personal GIPHY key", v -> {
                            c.removeView(v);
                            apiKey(c, true);
                        }));
                        break;
                    }
                    if (GifSearch.BUNDLED) {
                        c.addView(Ui.body(this, theme, "Your saved key is in use. Clear it to use Hyvel’s key."));
                    } else c.addView(Ui.navRow(this, theme, "key", "Get a GIPHY key", "Open the developer dashboard", null,
                            v -> {
                                try { startActivity(new Intent(Intent.ACTION_VIEW,
                                        android.net.Uri.parse("https://developers.giphy.com/dashboard/"))); }
                                catch (android.content.ActivityNotFoundException e) { status("No browser available"); }
                            }));
                    apiKey(c, true);
                }
            }
            case CLIPS -> clipboard(c);
            case ABOUT -> about(c);
            case INSTALLED, UPDATE -> notes(c);
            case THEME -> themes(c);
            case EDIT -> editor(c);
        }
        scroll.post(() -> scroll.scrollTo(0, y));
    }

    private LinearLayout heading(Page section) {
        LinearLayout bar = Ui.row(this);
        boolean up = section != Page.HOME && parent() != null;
        if (up) bar.addView(Ui.leading(Ui.action(this, "", 16, theme.text, "Back", v -> onBackPressed()),
                "back", theme.text));
        TextView title = Ui.heading(this, theme, section.title);
        title.setTextSize(section == Page.HOME ? 28 : 22);
        title.setPaddingRelative(Ui.dp(this, up ? 0 : section == Page.HOME ? 4 : 20), Ui.dp(this, 12), 0, Ui.dp(this, 12));
        bar.addView(title, new LinearLayout.LayoutParams(0, -2, 1));
        if (section == Page.FEEL || section == Page.KEYS || section == Page.LAYOUT) {
            String label = preview == null ? "Try keys" : "Hide keys";
            bar.addView(Ui.action(this, label, 15, theme.control, label, v -> {
                if (preview == null) showPreview();
                else hidePreview();
                rebuild();
            }));
        }
        if (section == Page.HOME && enabled) bar.addView(Ui.action(this, "Choose keyboard", 14, theme.control,
                "Choose keyboard", v -> getSystemService(InputMethodManager.class).showInputMethodPicker()));
        return bar;
    }

    private LinearLayout card(LinearLayout into) {
        LinearLayout c = Ui.card(this, theme);
        into.addView(c);
        return c;
    }

    private void overview() {
        menu.addView(heading(Page.HOME));
        if (!enabled) {
            menu.addView(Ui.button(this, theme, "Turn on Hyvel", true,
                    v -> startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))));
        } else {
            EditText test = new EditText(this);
            test.setHint("Try your keyboard");
            test.setHintTextColor(theme.textSecondary);
            test.setTextColor(theme.text);
            test.setBackground(Ui.rounded(theme.card, theme.cardStroke, Ui.dp(this, 14), Ui.dp(this, 1)));
            Ui.cardPadding(test, 0, 0);
            test.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
            test.setMinHeight(Ui.dp(this, 56));
            test.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
            test.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
            test.setCompoundDrawablePadding(Ui.dp(this, 12));
            menu.addView(Ui.leading(test, "keyboard", theme.textSecondary));
        }
        menu.addView(Ui.section(this, theme, "Keyboard"));
        LinearLayout c = card(menu);
        link(c, Page.TYPING, "globe", languageSummary());
        link(c, Page.PACKS, "book", "Texting (omw, tbh), AI and code");
        link(c, Page.LAYOUT, "grid", "Size, split, toolbar and theme");
        link(c, Page.FEEL, "clock", "Sound, vibration and backspace");
        link(c, Page.GIFS, "gif", settings.bool("gif_search") ? "On" : "Off");
        link(c, Page.VOICE, "mic", settings.bool("voice.enabled")
                ? (settings.get("voice.engine").equals("cloud") ? "Cloud voice on" : "On-device voice on")
                : "On-device or cloud");
        menu.addView(Ui.section(this, theme, "Your data"));
        c = card(menu);
        c.addView(Ui.navRow(this, theme, "book", "Your words", "Learned, preferred and blocked words",
                null, v -> startActivity(new Intent(this, VocabActivity.class))));
        link(c, Page.CLIPS, "clipboard", settings.bool("clipboard_history") ? "History on" : "History off");
        link(c, Page.LOG, "record", DatasetRecorder.get(this).enabled() ? "Recording enabled" : "Recording off");
        link(menu, Page.ABOUT, "info", updates.build() + " · Updates");
    }

    private void link(LinearLayout card, Page to, String icon, String summary) {
        View row = Ui.navRow(this, theme, icon, to.title, summary, null, v -> {
            if (to == Page.PACKS) packsFromHome = menu.findViewWithTag(Page.PACKS) == v;
            show(to, 0);
        });
        if (card == menu) Ui.cardPadding(row, 12, 12);
        row.setTag(to);
        card.addView(row);
    }

    private void highlight(Page section, boolean selected) {
        View row = menu.findViewWithTag(section == Page.THEME ? Page.LAYOUT : section == Page.LANGUAGES ? Page.TYPING : section);
        if (row == null) return;
        row.setSelected(selected);
        row.setBackground(selected ? Ui.rounded(theme.cardStroke, 0, Ui.dp(this, 12), 0) : null);
    }

    private void toggle(LinearLayout card, String key, String title, String subtitle) {
        Ui.switchRow(this, theme, card, title, subtitle, settings.bool(key), on -> set(key, on, false));
    }

    private void choice(LinearLayout card, String key, String title, String... pairs) {
        choice(card, title, settings.get(key), v -> set(key, v, true), null, pairs);
    }

    /** A single row leaves long labels room. Android provides checked selection and keyboard focus. */
    private void choice(LinearLayout card, String title, String selected, Consumer<String> pick, Runnable reset,
            String... pairs) {
        String[] names = new String[pairs.length / 2];
        int current = 0;
        for (int i = 0; i < names.length; i++) {
            names[i] = pairs[2 * i + 1];
            if (pairs[2 * i].equals(selected)) current = i;
        }
        final int index = current;
        LinearLayout row = Ui.navRow(this, theme, null, title, names[index], null, v -> {
            if (names.length > 12) {
                searchChoices(title, pairs, List.of(selected), false, codes -> pick.accept(codes.get(0)));
                return;
            }
            new AlertDialog.Builder(this).setTitle(title).setSingleChoiceItems(names, index, (d, which) -> {
                d.dismiss();
                if (index != which) pick.accept(pairs[2 * which]);
            }).setNegativeButton("Cancel", null).show();
        });
        if (reset != null) row.addView(Ui.action(this, "Reset", 14, theme.control, "Reset " + title, v -> reset.run()), 1);
        card.addView(row);
    }

    private void slider(LinearLayout card, String key, String label, int min, int max, int step, IntFunction<String> format) {
        slider(card, label, settings.integer(key), min, max, step, format, v -> set(key, v, false), null);
    }

    /** An integer from `min` to `max` with its label and live value (as `format` words it), committed when it settles. */
    private void slider(LinearLayout card, String label, int value, int min, int max, int step, IntFunction<String> format,
            IntConsumer commitValue, Runnable reset) {
        slider(card, label, value, min, max, step, format, commitValue, reset, null);
    }

    private void slider(LinearLayout card, String label, int value, int min, int max, int step, IntFunction<String> format,
            IntConsumer commitValue, Runnable reset, IntConsumer changed) {
        LinearLayout box = Ui.group(this, 10, 10);
        TextView shown = Ui.label(this, format.apply(value), 14, theme.control);
        header(box, label, reset).addView(shown, 1);
        SeekBar sb = new SeekBar(this);
        sb.setMin(min / step);
        sb.setMax(max / step);
        sb.setProgress(Math.max(min, Math.min(max, value)) / step);
        sb.setContentDescription(label);
        sb.setStateDescription(format.apply(value));
        sb.setProgressTintList(ColorStateList.valueOf(theme.control));
        sb.setThumbTintList(ColorStateList.valueOf(theme.control));
        Runnable commit = () -> commitValue.accept(sb.getProgress() * step);
        sb.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
            @Override public void onViewAttachedToWindow(View view) {}
            @Override public void onViewDetachedFromWindow(View view) { sb.removeCallbacks(commit); }
        });
        sb.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            private boolean touching;
            // Accessibility actions and arrow keys change the value without
            // a touch: committed once they pause.
            @Override public void onProgressChanged(SeekBar s, int p, boolean user) {
                shown.setText(format.apply(p * step));
                sb.setStateDescription(format.apply(p * step));
                if (user && changed != null) changed.accept(p * step);
                if (user && !touching) {
                    sb.removeCallbacks(commit);
                    sb.postDelayed(commit, 600);
                }
            }
            @Override public void onStartTrackingTouch(SeekBar s) { touching = true; sb.removeCallbacks(commit); }
            @Override public void onStopTrackingTouch(SeekBar s) { touching = false; commit.run(); }
        });
        box.addView(sb, LinearLayout.LayoutParams.MATCH_PARENT, Ui.dp(this, 48));
        card.addView(box);
    }

    /** A text field stored when focus leaves it or on Done; the model's reason stays on the field. */
    private EditText text(LinearLayout card, String key, String title, int inputType) {
        LinearLayout box = Ui.group(this, 8, 8);
        EditText e = Ui.field(this, theme, box, title, settings.get(key), inputType);
        Runnable apply = () -> {
            String v = e.getText().toString();
            if (v.equals(settings.get(key))) return;
            String err = settings.set(key, v);
            e.setError(err);
            if (err == null) status("Saved");
        };
        e.setOnFocusChangeListener((v, has) -> { if (!has) apply.run(); });
        if ((inputType & InputType.TYPE_TEXT_FLAG_MULTI_LINE) == 0) {
            e.setImeOptions(EditorInfo.IME_ACTION_DONE);
            e.setOnEditorActionListener((v, id, ev) -> { if (id == EditorInfo.IME_ACTION_DONE) apply.run(); return false; });
        }
        card.addView(box);
        return e;
    }

    static class EditorDialog extends android.app.Dialog {
        final SettingsActivity activity;
        final Theme theme;
        final boolean landscape;
        final LinearLayout box, header;
        final TextView cancel;

        EditorDialog(SettingsActivity activity, String title) {
            super(activity, activity.theme.dark
                    ? android.R.style.Theme_DeviceDefault_NoActionBar : android.R.style.Theme_DeviceDefault_Light_NoActionBar);
            this.activity = activity;
            theme = activity.theme;
            var context = getContext();
            getWindow().setDecorFitsSystemWindows(false);
            LinearLayout page = Ui.column(context);
            page.setGravity(Gravity.CENTER_HORIZONTAL);
            page.setBackgroundColor(theme.page);
            page.setOnApplyWindowInsetsListener(SettingsActivity::fitContent);
            landscape = context.getResources().getConfiguration().orientation
                    == android.content.res.Configuration.ORIENTATION_LANDSCAPE;
            box = Ui.padded(context, landscape ? 0 : 4, landscape ? 0 : 12);
            box.setFocusableInTouchMode(true);
            box.setAccessibilityPaneTitle(title);
            page.addView(box, activity.wide && !landscape ? Ui.dp(context, 600) : -1, -1);
            header = Ui.row(context);
            cancel = Ui.leading(Ui.action(context, "", 16, theme.text, "Cancel", v -> cancel()), "back", theme.text);
            header.addView(cancel);
            setContentView(page);
            setOnDismissListener(d -> {
                if (activity.activeEditor == this) {
                    activity.activeEditor = null;
                    activity.languageDraft = null;
                }
            });
        }

        void heading(String title) {
            TextView heading = Ui.title(getContext(), title, 20, theme.text);
            heading.setTypeface(Theme.inter(getContext(), 600));
            header.addView(heading, new LinearLayout.LayoutParams(0, -2, 1));
        }

        @Override public void show() {
            activity.activeEditor = this;
            super.show();
            Ui.tintBars(getWindow(), theme);
            box.requestFocus();
        }
    }

    private void searchChoices(String title, String[] pairs, List<String> selected, boolean multiple,
            Consumer<List<String>> pick) {
        var checked = new java.util.LinkedHashSet<>(selected);
        var dialog = new EditorDialog(this, title);
        languageDraft = multiple ? new LanguageDraft(settings.languages(), checked) : null;
        var context = dialog.getContext();
        LinearLayout box = dialog.box;
        LinearLayout header = dialog.header;
        SearchView search = new SearchView(context);
        search.setQueryHint("Find a language");
        search.setIconifiedByDefault(false);
        search.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        search.setImeOptions(EditorInfo.IME_ACTION_SEARCH | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        LinearLayout results = Ui.card(context, theme);
        if (dialog.landscape) {
            box.setOrientation(LinearLayout.HORIZONTAL);
            header.addView(search, new LinearLayout.LayoutParams(0, -2, 1));
            box.addView(header, new LinearLayout.LayoutParams(0, -2, 1));
            box.addView(results, new LinearLayout.LayoutParams(0, -1, 1));
        } else {
            dialog.heading(title);
            box.addView(header);
            box.addView(results, new LinearLayout.LayoutParams(-1, 0, 1));
            results.addView(search);
        }
        TextView save = Ui.action(context, "", 16, theme.control, null, v -> {
            dialog.dismiss();
            pick.accept(List.copyOf(checked));
        });
        if (multiple) header.addView(save);
        ListView list = new ListView(context);
        list.setChoiceMode(multiple ? ListView.CHOICE_MODE_MULTIPLE : ListView.CHOICE_MODE_SINGLE);
        ArrayAdapter<String> rows = new ArrayAdapter<>(context, multiple
                ? android.R.layout.simple_list_item_multiple_choice : android.R.layout.simple_list_item_single_choice);
        List<String> values = new ArrayList<>();
        list.setAdapter(rows);
        results.addView(list, new LinearLayout.LayoutParams(-1, 0, 1));
        TextView empty = Ui.label(context, "No matching languages", 15, theme.text);
        empty.setPadding(0, Ui.dp(this, 12), 0, Ui.dp(this, 12));
        results.addView(empty);
        list.setEmptyView(empty);
        Runnable count = () -> {
            Ui.enable(save, !checked.isEmpty());
            save.setText("Save (" + checked.size() + ")");
        };
        list.setOnItemClickListener((parent, view, index, id) -> {
            String code = values.get(index);
            if (multiple) {
                if (list.isItemChecked(index)) checked.add(code); else checked.remove(code);
                count.run();
            } else {
                dialog.dismiss();
                if (!checked.contains(code)) pick.accept(List.of(code));
            }
        });
        SearchView.OnQueryTextListener filter = new SearchView.OnQueryTextListener() {
            @Override public boolean onQueryTextChange(String query) {
                rows.setNotifyOnChange(false);
                values.clear();
                rows.clear();
                list.clearChoices();
                for (int i : TypingLanguage.matchingRows(pairs, query)) {
                    rows.add(pairs[i + 1]);
                    values.add(pairs[i]);
                }
                rows.notifyDataSetChanged();
                for (int i = 0; i < values.size(); ++i)
                    if (checked.contains(values.get(i))) list.setItemChecked(i, true);
                list.setSelection(0);
                return true;
            }
            @Override public boolean onQueryTextSubmit(String query) {
                if (!multiple && values.size() == 1) list.performItemClick(list.getChildAt(0), 0, 0);
                else search.clearFocus();
                return true;
            }
        };
        search.setOnQueryTextListener(filter);
        filter.onQueryTextChange("");
        count.run();
        dialog.show();
    }

    private String languageSummary() {
        List<String> codes = settings.languages();
        if (codes.isEmpty()) return "Languages";
        String first = TypingLanguage.get(codes.get(0)).name();
        if (codes.size() == 1) return first;
        String next = TypingLanguage.get(codes.get(1)).name();
        return codes.size() == 2 ? first + " and " + next : first + ", " + next + " +" + (codes.size() - 2);
    }

    private void editLanguages(List<String> previous, List<String> selected) {
        searchChoices("Typing languages", TypingLanguage.options(), selected, true,
                chosen -> saveLanguages(previous, chosen));
    }

    private void saveLanguages(List<String> previous, List<String> codes) {
        if (codes.isEmpty() || codes.equals(previous)) return;
        settings.reloadIfChanged();
        if (!previous.equals(settings.languages())) {
            status("Languages changed in another window. Try again.");
            rebuild();
            return;
        }
        String error = settings.set("languages", new JSONArray(codes));
        if (error != null) status("Not saved: " + error);
        else if (previous.size() != codes.size() || !previous.containsAll(codes)) {
            var app = getApplicationContext();
            AppData.get(app).io.execute(() -> EngineData.loadTyping(app));
        }
        rebuild();
    }

    private void languages(LinearLayout card) {
        var selection = TypingLanguage.selection(settings.json());
        List<String> codes = selection.codes();
        card.addView(Ui.linkRow(this, theme, "plus", "Add or remove languages", v -> editLanguages(codes, codes)));
        if (codes.size() > 1) choice(card, "language", "Start typing in", selection.modes());
        if (codes.contains("ja")) {
            Ui.switchRow(this, theme, card, "12-key kana flick input",
                    "Tap あ, or slide left for い, up for う, right for え and down for お. Tap 小゛゜ to change the last kana.",
                    settings.bool("kana_flick"), on -> set("kana_flick", on, true));
        }
        if (selection.automatic().size() > 1) {
            String keys = settings.get("arrangement").equals("auto")
                    ? " uses " + TypingLanguage.get(selection.automatic().get(0)).name() + " keys and" : "";
            content.addView(Ui.body(this, theme, "Automatic" + keys + " suggests words in "
                    + selection.automatic().size() + " languages."));
        }
        boolean multiple = codes.size() > 1;
        content.addView(Ui.section(this, theme, multiple ? "Globe order" : "Your keyboard"));
        content.addView(Ui.body(this, theme, multiple
                ? "Tap the globe to cycle through keyboards. Hold it to jump to one."
                : "Tap the globe to open Languages and add another keyboard."));
        LinearLayout rows = card(content);
        for (String code : codes) {
            TypingLanguage l = TypingLanguage.get(code);
            LinearLayout row = Ui.row(this);
            LinearLayout label = Ui.group(this, 12, 12);
            label.addView(Ui.text(this, theme, l.name(), 16, false));
            String detail = l.nativeName().equals(l.name()) ? "" : l.nativeName();
            String support = "";
            if (selection.automatic().size() > 1 && selection.automatic().contains(code)) support = "Automatic";
            else if (l.model().isEmpty()) support = switch (code) {
                case "ja" -> settings.bool("kana_flick") ? "Kana flick" : "Romaji";
                case "zh" -> "Pinyin";
                case "ko" -> "두벌식";
                default -> "Tap typing";
            };
            if (!support.isEmpty()) detail += (detail.isEmpty() ? "" : " · ") + support;
            if (!detail.isEmpty()) label.addView(Ui.text(this, theme, detail, 14, true));
            row.addView(label, new LinearLayout.LayoutParams(0, -2, 1));
            if (multiple) {
                moveButtons(row, codes, code, l.name(), next -> saveLanguages(codes, next));
            }
            rows.addView(row);
        }
        for (String code : codes) {
            String help = typingHelp(code);
            if (!help.isEmpty()) content.addView(Ui.body(this, theme, help));
        }
    }

    private void moveButtons(LinearLayout row, List<String> ids, String id, String label, Consumer<List<String>> save) {
        int from = ids.indexOf(id);
        for (int step : new int[]{-1, 1}) {
            int to = from + step;
            String direction = step < 0 ? "up" : "down";
            TextView move = Ui.action(this, "", 16, theme.control, "Move " + label + " " + direction, v -> {
                List<String> next = new ArrayList<>(ids);
                java.util.Collections.swap(next, from, to);
                save.accept(next);
            });
            row.addView(Ui.enable(Ui.leading(move, "arrow_" + direction, theme.control), to >= 0 && to < ids.size()));
        }
    }

    private void typing(LinearLayout c) {
        link(c, Page.LANGUAGES, "globe", languageSummary());
        choice(c, "writing_style", "Writing style",
                "standard", "Standard", "casual", "Casual", "sentences", "Sentence case");
        c.addView(Ui.body(this, theme, switch (settings.get("writing_style")) {
            case "casual" -> "Start in lowercase. Two spaces stay two spaces. English corrections still give you I, I'm and don't.";
            case "sentences" -> "Capitalize new sentences as you type or swipe. Tap Shift to start in lowercase. Double-space adds a period.";
            default -> "Use Shift for capitals. Suggestions start sentences with a capital. Double-space adds a period.";
        }));
        if (settings.languages().stream().anyMatch(code -> !TypingLanguage.get(code).model().isEmpty())) {
            toggle(c, "autocorrect", "Auto-correct", "Press Backspace to undo a correction");
            toggle(c, "swipe", "Swipe typing", "Slide across the letters to type a word");
        }
        link(c, Page.PACKS, "book", settings.packSummary());
        content.addView(Ui.section(this, theme, "Learning on this phone"));
        c = card(content);
        toggle(c, "learn_touch", "Learn from my typing", "Adapt to where you tap each key");
        toggle(c, "fast_taps", "Forgive fast taps", "Allow more drift at speed. Learn from corrections you pick or undo.");
        Ui.switchRow(this, theme, c, "Learn new words", "Remember words you keep after undoing a correction",
                settings.bool("learn_words"), on -> set("learn_words", on, true));

        content.addView(Ui.section(this, theme, "Android personal dictionary"));
        c = card(content);
        Ui.switchRow(this, theme, c, "Use words and shortcuts",
                "Suggest saved words and expand shortcuts on Space or punctuation. Backspace undoes an expansion.",
                settings.bool("android_dictionary"), on -> set("android_dictionary", on, true));
        if (settings.bool("android_dictionary") && settings.bool("learn_words")) {
            toggle(c, "share_dictionary", "Share new words with Android",
                    "Other keyboards can read spellings you choose over a correction. Existing Hyvel words stay here.");
        }
        c.addView(Ui.androidDictionary(this, theme, this::status));
    }

    private String typingHelp(String code) {
        return switch (code) {
            case "ja" -> (settings.bool("kana_flick") ? "Try にほんご." : "Try nihongo for にほんご.")
                    + " Tap 日本語 or press 変換. 確定 keeps the kana.";
            case "zh" -> "Type nihao or nh for 你好. Use v for ü. Tap a choice or press 转换.";
            case "ko" -> "Type in 두벌식. Shift gives tense consonants and ㅒ or ㅖ. Backspace undoes one key at a time.";
            case "el" -> "Tap ´ after a vowel for tonos. Sigma changes to ς at the end of a word.";
            case "cs", "sk" -> "Tap ´ or ˇ after a letter to add an accent.";
            default -> "";
        };
    }

    private void packs(LinearLayout card) {
        List<String> priority = settings.packOrder();
        JSONArray packs = NativeCore.ask("word_packs", "order", new JSONArray(priority)).optJSONArray("packs");
        if (packs == null) { status("Could not load vocabulary packs"); return; }
        content.addView(Ui.body(this, theme, "Move a pack up to prefer its spellings. Everyday words keep their usual suggestions. "
                + "Packs work offline."), 0);
        java.util.Set<String> active = settings.packs();
        List<String> ids = new ArrayList<>();
        for (int i = 0; i < packs.length(); i++) ids.add(packs.optJSONObject(i).optString("id"));
        for (int i = 0; i < packs.length(); i++) {
            JSONObject pack = packs.optJSONObject(i);
            String id = ids.get(i), name = pack.optString("name");
            JSONArray words = pack.optJSONArray("entries");
            if (i > 0) card = card(content);
            card.setTag(id);
            ((LinearLayout.LayoutParams) card.getLayoutParams()).topMargin = Ui.dp(this, 12);
            String sample = words.optString(0) + "  ·  " + words.optString(1) + "  ·  " + words.optString(2);
            Ui.switchRow(this, theme, card, name, pack.optString("description") + "\n" + sample, active.contains(id), on -> {
                String err = settings.setPack(id, on);
                if (err != null) { status("Not saved: " + err); rebuild(); }
                else KeyboardService.reloadSettings();
            });
            LinearLayout preview = Ui.row(this);
            TextView all = Ui.action(this, "View all " + words.length(), 14, theme.control,
                    "View all " + words.length() + " terms in " + name, v -> {
                String[] entries = new String[words.length()];
                for (int j = 0; j < entries.length; j++) entries[j] = words.optString(j);
                java.util.Arrays.sort(entries, String.CASE_INSENSITIVE_ORDER);
                new AlertDialog.Builder(this).setTitle(name).setItems(entries, null)
                        .setPositiveButton("Done", null).show();
            });
            all.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
            all.setPadding(0, 0, 0, 0);
            preview.addView(all, new LinearLayout.LayoutParams(0, -2, 1));
            moveButtons(preview, ids, id, name, next -> {
                settings.reloadIfChanged();
                if (!priority.equals(settings.packOrder())) {
                    status("Packs changed in another window. Try again.");
                    rebuild();
                    return;
                }
                // Keep the moved card in reach for another tap on its arrows.
                int y = content.findViewWithTag(id).getTop() - scroll.getScrollY();
                set("pack_order", new JSONArray(next), true);
                View moved = content.findViewWithTag(id);
                if (moved != null) moved.post(() -> {
                    if (moved.isAttachedToWindow()) scroll.scrollTo(0, moved.getTop() - y);
                });
            });
            card.addView(preview);
        }
    }

    private void clipSetting(String key, Object value) {
        set(key, value, true);
        KeyboardService.clipboardSettingsChanged(getApplicationContext(), settings.json());
    }

    private void clipSwitch(LinearLayout card, String key, String title, String detail) {
        Ui.switchRow(this, theme, card, title, detail, settings.bool(key), on -> clipSetting(key, on));
    }

    private void clipboard(LinearLayout c) {
        boolean history = settings.bool("clipboard_history");
        Ui.switchRow(this, theme, c, "Clipboard history",
                "Keep up to 20 recent copies and 20 pinned clips on this phone.", history, on -> {
            if (on) clipSetting("clipboard_history", true);
            else new AlertDialog.Builder(this).setTitle("Turn off clipboard history?")
                    .setMessage("This deletes recent and pinned clips from Hyvel.")
                    .setPositiveButton("Turn off and delete", (d, w) -> clipSetting("clipboard_history", false))
                    .setNegativeButton("Cancel", (d, w) -> rebuild()).setOnCancelListener(d -> rebuild()).show();
        });
        if (history) {
            choice(c, "Keep copies for", settings.get("clipboard.retention"),
                    value -> clipSetting("clipboard.retention", value), null,
                    "ten_minutes", "10 minutes", "hour", "1 hour", "day", "1 day", "week", "1 week",
                    "forever", "Until I clear them");
            clipSwitch(c, "clipboard.clear_on_lock", "Clear when the phone locks",
                    "Remove recent copies when the phone locks or the keyboard restarts. Pins stay.");
            clipSwitch(c, "clipboard.lock_screen", "Show clips on the lock screen",
                    "Allow anyone to see and paste clips without unlocking.");
            clipSwitch(c, "clipboard.passwords", "Use clips in password fields",
                    "Show clips and keep text copied there.");
            clipSwitch(c, "clipboard.private", "Use clips in private mode and private fields",
                    "Show clips and keep text copied there.");
            Ui.switchRow(this, theme, c, "Keep sensitive copies",
                    "Hide previews and keep these copies in memory for up to an hour.",
                    settings.bool("clipboard.sensitive"), on -> {
                if (!on) clipSetting("clipboard.sensitive", false);
                else new AlertDialog.Builder(this).setTitle("Keep sensitive copies?")
                        .setMessage("Hyvel will keep text apps mark sensitive, including passwords and codes. "
                                + "You can paste it for up to an hour. Previews are hidden and you can’t pin it.")
                        .setPositiveButton("Keep sensitive copies", (d, w) -> clipSetting("clipboard.sensitive", true))
                        .setNegativeButton("Cancel", (d, w) -> rebuild()).setOnCancelListener(d -> rebuild()).show();
            });
        }
        content.addView(Ui.section(this, theme, "Clean links"));
        content.addView(Ui.body(this, theme, "Choose Share → Clean link in another app, or tap Copy clean link in a browser address bar. "
                + "Hyvel removes known tracking tags on this phone.\n\n"
                + "Copy a public link from Reddit, SoundCloud, YouTube, GitHub or another supported site. "
                + "You can also share papers and archive pages. Tap sharing.sh to paste a preview link, "
                + "or hold it to choose lines or translations. Hyvel builds the link offline. "
                + "Opening it or loading the preview contacts sharing.sh."));
    }

    private void feedback(LinearLayout c) {
        String style = settings.get("vibration_style");
        choice(c, "vibration_style", "Vibration", "off", "Off", "soft", "Soft tick",
                "hyvel", "Hyvel click", "deep", "Deep tap", "phone", "Phone default");
        if (!style.equals("off")) {
            if (style.equals("phone")) c.addView(Ui.body(this, theme, "Your phone sets the strength."));
            else slider(c, "haptics", "Strength", 5, 100, 5, v -> v + "%");
            toggle(c, "release_tick", "Tick on release", "When you lift after holding a key");
            toggle(c, "gesture_ticks", "Gesture feedback", "Menus, cursor steps and word deletes");
        }
        toggle(c, "key_sound", "Key sound", "Uses your phone's touch sounds");
        content.addView(Ui.section(this, theme, "Hold and drag"));
        c = card(content);
        slider(c, "hold_ms", "Hold delay", 100, 700, 10, v -> v + " ms");
        slider(c, "cursor_speed", "Space bar cursor speed", 50, 200, 10, v -> v + "%");
        content.addView(Ui.section(this, theme, "Backspace"));
        c = card(content);
        slider(c, "delete_rate", "Letter speed", 5, 50, 1, v -> v + " letters/s");
        choice(c, "Switch to whole words", settings.get("word_delete_ms"),
                v -> set("word_delete_ms", Integer.parseInt(v), true), null,
                "0", "Never", "1000", "After 1 second", "1500", "After 1.5 seconds",
                "2000", "After 2 seconds", "3000", "After 3 seconds", "4000", "After 4 seconds");
        if (settings.integer("word_delete_ms") != 0) {
            slider(c, "word_pause_ms", "Extra pause before first word", 0, 500, 50, v -> v == 0 ? "None" : v + " ms");
            slider(c, "word_delete_rate", "Word speed", 1, 6, 1, v -> v + (v == 1 ? " word/s" : " words/s"));
        }
        content.addView(Ui.body(this, theme, "Slide left on Backspace to select words. Lift to delete."));
    }

    private void shortcuts(LinearLayout c) {
        choice(c, "Edit layer", layer, name -> { layer = name; rebuild(); }, null,
                "base", "Letter holds", "sym", "Symbols", "sym2", "More symbols");
        boolean holds = layer.equals("base");
        content.addView(Ui.body(this, theme, holds
                ? "Tap a letter to change its first hold. Its other options stay in the menu."
                : "Tap a symbol to replace it. Hold the new key to type the original."));
        JSONObject edits = settings.object("shortcuts");
        JSONArray rows = NativeCore.ask("custom_keys", "settings", settings.json(), "layer", layer).optJSONArray("rows");
        if (rows == null) { status("Could not read the keyboard"); return; }
        LinearLayout grid = Ui.column(this);
        grid.setBackground(Ui.rounded(theme.background, 0, Ui.dp(this, 16), 0));
        int gap = Ui.dp(this, 2);
        grid.setPadding(gap, gap * 3, gap, gap * 3);
        content.addView(grid);
        for (int i = 0; i < rows.length(); i++) {
            LinearLayout row = Ui.row(this);
            grid.addView(row);
            JSONArray keys = rows.optJSONArray(i);
            float indent = (10 - keys.length()) / 2f;
            if (indent > 0) row.addView(new View(this), new LinearLayout.LayoutParams(0, 1, indent));
            for (int j = 0; j < keys.length(); j++) {
                JSONArray pair = keys.optJSONArray(j);
                String id = pair.optString(0), original = pair.optString(1), value = edits.optString(id, original);
                String key = id.substring(id.indexOf(':') + 1);
                boolean changed = edits.has(id);
                TextView cap = Ui.label(this, holds ? key + "\n" + value : value, 16, changed ? theme.onAccent : theme.keyText);
                cap.setGravity(Gravity.CENTER);
                cap.setAutoSizeTextTypeUniformWithConfiguration(9, 17, 1, TypedValue.COMPLEX_UNIT_SP);
                cap.setBackground(Ui.rounded(changed ? theme.accent : theme.key, 0, Ui.dp(this, 7), 0));
                Ui.tap(cap, (holds ? "Hold " : "Replace ") + key + ", now " + value, v -> editKey(id, key, original));
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, Ui.dp(this, 56), 1);
                lp.setMargins(gap, gap, gap, gap);
                row.addView(cap, lp);
            }
            if (indent > 0) row.addView(new View(this), new LinearLayout.LayoutParams(0, 1, indent));
        }
        if (edits.length() > 0) content.addView(Ui.linkRow(this, theme, "undo", "Reset all shortcuts", v ->
                new AlertDialog.Builder(this).setTitle("Reset all three layers?")
                        .setMessage("Your letter layout stays the same.")
                        .setPositiveButton("Reset", (d, w) -> set("shortcuts", new JSONObject(), true))
                        .setNegativeButton("Cancel", null).show()));
    }

    private void editKey(String id, String key, String original) {
        JSONObject edits = settings.object("shortcuts");
        LinearLayout form = Ui.padded(this, 12, 0);
        EditText text = Ui.field(this, theme, form, "One to three punctuation marks", edits.optString(id, original), 0);
        text.setSingleLine();
        text.setSelectAllOnFocus(true);
        text.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | EditorInfo.IME_ACTION_DONE);
        LinearLayout examples = Ui.row(this);
        for (String op : new String[]{"=>", "->", "::", "!=", "&&", "||"}) {
            TextView b = Ui.label(this, op, 17, theme.control);
            b.setGravity(Gravity.CENTER);
            examples.addView(Ui.tap(b, op, v -> { text.setText(op); text.selectAll(); }),
                    new LinearLayout.LayoutParams(0, Ui.dp(this, 48), 1));
        }
        form.addView(examples);
        AlertDialog dialog = new AlertDialog.Builder(this).setTitle((layer.equals("base") ? "Hold " : "Replace ") + key)
                .setView(form).setNegativeButton("Cancel", null).setPositiveButton("Save", null)
                .setNeutralButton("Reset", (d, w) -> { edits.remove(id); set("shortcuts", edits, true); }).show();
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> {
            String value = text.getText().toString();
            if (value.equals(original)) edits.remove(id);
            else if (!value.matches("[!-/:-@\\[-`{-~]{1,3}")) { text.setError("Use 1 to 3 ASCII punctuation marks, like ->"); return; }
            else try { edits.put(id, value); } catch (JSONException e) { return; }
            dialog.dismiss();
            set("shortcuts", edits, true);
        });
    }

    private void layout(LinearLayout c) {
        choice(c, "arrangement", "Letter layout", "auto", "Follow typing language", "qwerty", "QWERTY", "qwertz", "QWERTZ", "azerty", "AZERTY",
                "spanish", "QWERTY with Ñ", "colemak", "Colemak", "workman", "Workman", "dvorak", "Dvorak");
        switch (settings.get("arrangement")) {
            case "workman", "dvorak", "colemak" -> c.addView(Ui.body(this, theme,
                    "Imagine your QWERTY speed by now. Enjoy that tiny moment of panic every time you borrow a coworker’s keyboard. With love, Hyvel ♥"));
        }
        int count = settings.object("shortcuts").length();
        c.addView(Ui.navRow(this, theme, "keyboard", "Symbol shortcuts", count == 0 ? "Letter holds and both symbol pages"
                : count + (count == 1 ? " custom key" : " custom keys"), null, v -> show(Page.KEYS, 0)));
        c.addView(Ui.navRow(this, theme, null, "Theme", "Presets and custom colours",
                new Swatch(theme, theme, 0), v -> show(Page.THEME, 0)));
        slider(c, "Key height", settings.integer("keyboard_height"), 75, 125, 1, v -> v + "%",
                v -> set("keyboard_height", v, false), () -> set("keyboard_height", 100, true),
                this::previewHeight);
        toggle(c, "number_row", "Number row", "Digits above the letters");
        toggle(c, "compact_toolbar", "Compact toolbar",
                "Save a row. Tap the arrow for tools like Undo and Redo. Type to bring suggestions back.");
        Ui.switchRow(this, theme, c, "Split on wide screens",
                "Keep keys near your thumbs when unfolded. The cover screen stays full width.",
                settings.get("wide_layout").equals("split"), on -> set("wide_layout", on ? "split" : "full", false));
    }

    private void previewHeight(int percent) {
        if (preview == null) return;
        try {
            String temporary = new JSONObject(settings.json()).put("keyboard_height", percent).toString();
            preview.session("set_config", "settings", temporary);
        } catch (JSONException e) {
            status("Keyboard preview unavailable");
        }
    }

    /**
     * The presets as small keyboards in their own colours, grouped, up to five to a
     * row (one that follows the phone shows its day and night halves).
     * The page follows the choice; picking another preset keeps
     * the shape changes and drops the colour ones.
     */
    private void themes(LinearLayout card) {
        LinearLayout box = Ui.group(this, 10, 12), row = null;
        android.content.res.Configuration config = getResources().getConfiguration();
        int cols = Math.max(2, Math.min(5, (int) ((config.screenWidthDp - (wide ? 312 : 0) - 64)
                / (76 * Math.max(1, config.fontScale)))));
        String selected = settings.get("theme");
        card.addView(Ui.navRow(this, theme, "edit", "Customize", "Colours, corners, edges and labels",
                null, v -> show(Page.EDIT, 0)));
        for (String[] g : Theme.GROUPS) {
            if (!g[0].isEmpty()) box.addView(Ui.section(this, theme, g[0]));
            for (int i = 1; i < g.length; i += 2) {
                if (i / 2 % cols == 0) box.addView(row = Ui.row(this), Ui.margins(this, 0, 6, 0, 0));
                String value = g[i], name = g[i + 1];
                boolean on = value.equals(selected), wallpaper = value.equals("dynamic");
                LinearLayout cell = Ui.column(this);
                cell.setGravity(Gravity.CENTER_HORIZONTAL);
                Theme day = wallpaper ? Theme.of(this, value, null) : Theme.preset(value, false);
                cell.addView(new Swatch(day, wallpaper ? day : Theme.preset(value, true), on ? theme.control : 0),
                        Ui.dp(this, 56), Ui.dp(this, 40));
                TextView label = Ui.text(this, theme, name, 12, !on);
                label.setGravity(Gravity.CENTER);
                cell.addView(label, Ui.margins(this, 0, 4, 0, 0));
                String spoken = (g[0].isEmpty() || g[0].equals(name) || i > 1 ? "" : g[0] + " ") + name;
                Ui.tap(cell, "Theme: " + spoken + (on ? ", selected" : ""), v -> {
                    if (on) return;
                    JSONObject custom = settings.object("theme_custom");
                    for (String k : Theme.COLOURS) custom.remove(k);
                    applyTheme(value, custom);
                });
                row.addView(cell, new LinearLayout.LayoutParams(0, -2, 1));
            }
            for (int n = (g.length - 1) / 2 % cols; n > 0 && n < cols; n++) {
                row.addView(new View(this), new LinearLayout.LayoutParams(0, 1, 1)); // the last row keeps the cell width
            }
        }
        card.addView(box);
    }

    private void applyTheme(String name, JSONObject custom) {
        String error = settings.setTheme(name, custom);
        if (error != null) { status("Not saved: " + error); return; }
        theme = Theme.of(this, name, custom);
        rebuild();
    }

    private void hidePreview() {
        if (sample != null) { root.removeView(sample); sample = null; }
        root.removeView(preview.view());
        preview.dispose();
        preview = null;
    }

    private void showPreview() {
        if (preview == null) {
            if (page != Page.EDIT) {
                sample = Ui.text(this, theme, "", 17, false);
                sample.setGravity(Gravity.CENTER);
                sample.setMaxLines(2);
                sample.setMinHeight(Ui.dp(this, 48));
                root.addView(sample, root.indexOfChild(status));
            }
            preview = new LocalKeyboard(this, theme, settings.json(), false, new LocalKeyboard.Listener() {
                @Override public void changed(String query) {}
                @Override public void selected(int at) {
                    if (sample == null || preview == null) return;
                    String s = preview.query();
                    sample.setText(s.substring(0, at) + "│" + s.substring(at));
                }
                @Override public void done() { if (sample != null) preview.clear(); }
            });
            if (sample != null) preview.load(page == Page.FEEL ? "Hold Backspace to try deleting letters and then whole words" : "");
            root.addView(preview.view(), root.indexOfChild(status));
        } else {
            preview.view().setTheme(theme);
        }
    }

    private void editor(LinearLayout c) {
        String pref = settings.get("theme");
        JSONObject custom = settings.object("theme_custom");
        Theme base = Theme.of(this, pref, null), live = theme;
        showPreview();
        String[] names = {"Accent", "Keys", "Special keys", "Pressed keys", "Labels", "Background"};
        for (int i = 0; i < names.length; i++) colour(c, Theme.COLOURS[i], names[i], base, live, custom);
        int[][] r = Theme.RANGE;
        slider(c, "Corner roundness", live.radius, r[0][0], r[0][1], 1, v -> v + " dp", v -> change("radius", "" + v),
                reset(custom, "radius"));
        choice(c, "Key edges", "" + live.edge, v -> change("edge", v), reset(custom, "edge"), "0", "None", "1", "Border",
                "2", "Shadow");
        slider(c, "Corner hints", live.hints, r[2][0], r[2][1], 10, v -> v == 0 ? "Off" : v + "%",
                v -> change("hints", "" + v), reset(custom, "hints"));
        slider(c, "Label size", live.size, r[3][0], r[3][1], 5, v -> v + "%", v -> change("size", "" + v),
                reset(custom, "size"));
        android.content.ClipboardManager clip = getSystemService(android.content.ClipboardManager.class);
        LinearLayout actions = Ui.row(this);
        actions.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 12));
        View[] buttons = {Ui.button(this, theme, "Copy", false, v -> {
            String shared = Theme.share(pref, custom);
            clip.setPrimaryClip(android.content.ClipData.newPlainText("Hyvel theme", shared));
            status("Theme copied");
        }), Ui.button(this, theme, "Paste", false, v -> paste(clip)),
                Ui.button(this, theme, "Reset all", false, v -> applyTheme(pref, new JSONObject()))};
        for (View b : buttons) {
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -2, 1);
            lp.setMarginEnd(b == buttons[2] ? 0 : Ui.dp(this, 8));
            b.setPadding(0, 0, 0, 0);
            actions.addView(b, lp);
        }
        c.addView(actions);
        LinearLayout done = Ui.group(this, 0, 12);
        done.addView(Ui.button(this, theme, "Done", true, v -> onBackPressed()));
        c.addView(done);
    }

    /** One colour: the preset's palette as chips (the chosen one ringed), then "+" to type one; labels warn on poor contrast. */
    private void colour(LinearLayout card, String k, String title, Theme base, Theme live, JSONObject custom) {
        String chosen = Theme.valid(k, custom.optString(k, null)), value = chosen != null ? chosen : base.value(k);
        LinearLayout box = Ui.group(this, 10, 10), chips = Ui.row(this);
        header(box, title, reset(custom, k));
        java.util.LinkedHashSet<Integer> offered = new java.util.LinkedHashSet<>();
        offered.add(Theme.hex(value));
        for (int c : base.palette) offered.add(c);
        for (int c : offered) {
            String hex = String.format(java.util.Locale.ROOT, "%06x", c & 0xFFFFFF);
            boolean on = hex.equals(value);
            View chip = Ui.tap(new View(this), title + " " + hex + (on ? ", selected" : ""), v -> change(k, hex));
            chip.setBackground(Ui.rounded(c, on ? theme.text : theme.cardStroke, Ui.dp(this, 18), Ui.dp(this, on ? 3 : 1)));
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(Ui.dp(this, 36), Ui.dp(this, 36));
            lp.setMarginEnd(Ui.dp(this, 8));
            chips.addView(chip, lp);
        }
        chips.addView(Ui.action(this, "+", 20, theme.text, title + ": another colour", v -> {
            EditText e = new EditText(this);
            e.setText(value);
            e.setSingleLine();
            new AlertDialog.Builder(this).setTitle(title + ": six hex digits").setView(e)
                    .setPositiveButton("Use", (d, w) -> {
                        String hex = Theme.valid(k, e.getText().toString().trim().replace("#", ""));
                        if (hex == null) status("Not saved: a colour is six hex digits, like 89b4fa");
                        else change(k, hex);
                    })
                    .setNegativeButton("Cancel", null).show();
        }));
        android.widget.HorizontalScrollView strip = new android.widget.HorizontalScrollView(this);
        strip.addView(chips);
        box.addView(strip, Ui.margins(this, 0, 6, 0, 0));
        card.addView(box);
        if (!k.equals("text")) return;
        double c = Math.min(Theme.contrast(Theme.hex(value), live.key), Theme.contrast(Theme.hex(value), live.keyFunction));
        if (c >= 4.5) return;
        TextView warn = Ui.text(this, theme, String.format(java.util.Locale.ROOT, c < 3
                ? "Unreadable on these keys (%.1f:1), so Hyvel adjusts the labels or special keys"
                : "Hard to read on these keys (%.1f:1); 4.5:1 reads well", c), 13, false);
        warn.setTextColor(theme.danger);
        warn.setPadding(0, 0, 0, Ui.dp(this, 8));
        card.addView(warn);
    }

    /** A row's title, with "Reset" at its end when `reset` is given; returns the row. */
    private LinearLayout header(LinearLayout box, String title, Runnable reset) {
        LinearLayout top = Ui.row(this);
        top.addView(Ui.text(this, theme, title, 16, false), new LinearLayout.LayoutParams(0, -2, 1));
        if (reset != null) {
            top.addView(Ui.action(this, "Reset", 14, theme.control, "Reset " + title + " to the preset", v -> reset.run()));
        }
        box.addView(top);
        return top;
    }

    private Runnable reset(JSONObject custom, String k) { return custom.has(k) ? () -> change(k, null) : null; }

    /** Change `k` on top of the preset to `v` (null, or the preset's own value: no change). */
    private void change(String k, String v) {
        JSONObject custom = settings.object("theme_custom");
        try {
            if (v == null || v.equals(Theme.of(this, settings.get("theme"), null).value(k))) custom.remove(k);
            else custom.put(k, v);
        } catch (JSONException e) {
            return;
        }
        applyTheme(settings.get("theme"), custom);
    }

    /** Use a copied theme (Theme.SHARE…) from the clipboard. */
    private void paste(android.content.ClipboardManager clip) {
        android.content.ClipData d = clip.getPrimaryClip();
        CharSequence text = d == null || d.getItemCount() == 0 ? null : d.getItemAt(0).coerceToText(this);
        try {
            JSONObject t = Theme.paste(text == null ? null : text.toString());
            applyTheme(t.getString("theme"), t.getJSONObject("theme_custom"));
        } catch (IllegalArgumentException | JSONException e) {
            status("Not pasted: " + e.getMessage());
        }
    }

    /**
     * A preset's keyboard in miniature: its window, two keys, a special key
     * and its accent; day and night halves for one that follows the phone; a
     * ring when chosen.
     */
    private final class Swatch extends View {
        private final android.graphics.Paint paint = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
        private final Theme day, night;
        private final int ring;

        Swatch(Theme day, Theme night, int ring) {
            super(SettingsActivity.this);
            this.day = day;
            this.night = night;
            this.ring = ring;
        }

        @Override protected void onDraw(android.graphics.Canvas c) {
            float d = getResources().getDisplayMetrics().density, w = getWidth(), h = getHeight();
            for (int pass = 0; pass < (day == night ? 1 : 2); pass++) {
                Theme t = pass == 0 ? day : night;
                c.save();
                if (pass == 1) c.clipRect(w / 2, 0, w, h);
                paint.setStyle(android.graphics.Paint.Style.FILL);
                paint.setColor(t.background);
                c.drawRoundRect(2 * d, 2 * d, w - 2 * d, h - 2 * d, 10 * d, 10 * d, paint);
                float key = (w - 20 * d) / 3, top = 9 * d, bottom = h - 9 * d;
                for (int k = 0; k < 3; k++) {
                    float left = 7 * d + k * (key + 3 * d);
                    paint.setColor(k == 2 ? t.keyFunction : t.key);
                    c.drawRoundRect(left, top, left + key, bottom, 3 * d, 3 * d, paint);
                }
                paint.setColor(t.accent);
                c.drawCircle(7 * d + 2.5f * key + 6 * d, (top + bottom) / 2, 3 * d, paint);
                paint.setColor(t.keyText);
                c.drawCircle(7 * d + key / 2, (top + bottom) / 2, 1.6f * d, paint);
                c.restore();
            }
            if (ring == 0) return;
            paint.setStyle(android.graphics.Paint.Style.STROKE);
            paint.setStrokeWidth(2 * d);
            paint.setColor(ring);
            c.drawRoundRect(d, d, w - d, h - d, 11 * d, 11 * d, paint);
        }
    }

    private void dictation(LinearLayout c) {
        String engine = settings.get("voice.engine");
        boolean cloud = engine.equals("cloud"), on = settings.bool("voice.enabled");
        SpeechModel current = SpeechModel.find(engine);
        ModelPicker models = new ModelPicker(this, theme, settings);
        boolean ready = current != null && current.usable(getNoBackupFilesDir());
        String hint = cloud ? "Send recordings to your provider" : ready ? current.label() + " · on this phone"
                : "Set up an offline model below";
        Ui.switchRow(this, theme, c, "Voice input", hint, on, enabled -> {
            if (enabled && cloud) disclose();
            else if (!enabled) new AlertDialog.Builder(this).setTitle("Turn off voice input?")
                    .setMessage("This removes your draft and recent dictations. Downloaded models stay on this phone.")
                    .setPositiveButton("Turn off", (d, w) -> voice(engine, false))
                    .setNegativeButton("Cancel", (d, w) -> rebuild()).setOnCancelListener(d -> rebuild()).show();
            else if (!ready) {
                rebuild();
                if (current != null && current.available()) models.get(current);
                else status("Choose a model available on this phone");
            } else voice(engine, true);
        });
        if (on && noMic()) c.addView(Ui.navRow(this, theme, "mic", "Allow the microphone", null, null,
                v -> requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, REQ_MIC)));
        if (current == null || !current.englishOnly()) {
            choice(c, "voice.languages", "Spoken language", SpeechLanguages.options(engine));
        }

        c.addView(Ui.navRow(this, theme, null, "Offline vocabulary",
                "Help models spell names and phrases on this device", null, v -> new HintEditor(this, null)));
        messageStyle();
        models.show(content, engine);
        if (!cloud || !on) return;
        content.addView(Ui.section(this, theme, "Cloud provider"));
        LinearLayout provider = card(content);
        cloudSettings(provider);
    }

    private void messageStyle() {
        content.addView(Ui.section(this, theme, "Message style"));
        LinearLayout c = card(content);
        TextView sample = Ui.text(this, theme, "", 18, false);
        sample.setTypeface(Theme.inter(this, 500));
        sample.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        sample.setBackground(Ui.rounded(Theme.mix(theme.card, theme.control, .10f), 0, Ui.dp(this, 12), 0));
        int pad = Ui.dp(this, 14);
        sample.setPadding(pad, pad, pad, pad);
        c.addView(sample, Ui.margins(this, 0, 8, 0, 12));
        Runnable show = () -> {
            String example = NativeCore.ask("voice_preview", "settings", settings.json(),
                    "text", "See you in five.").optString("text");
            sample.setText(example);
            sample.setContentDescription("Example message. " + example);
        };
        Ui.switchRow(this, theme, c, "Keep sentence capitals", null, settings.bool("voice.sentence_capitals"), on -> {
            set("voice.sentence_capitals", on, false);
            show.run();
        });
        Ui.switchRow(this, theme, c, "Keep final periods", "Question marks and exclamation marks stay",
                settings.bool("voice.final_period"), on -> {
                    set("voice.final_period", on, false);
                    show.run();
                });
        show.run();
    }

    private void cloudSettings(LinearLayout c) {
        text(c, "voice.endpoint", "Provider", InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        text(c, "voice.model", "Model", 0);
        apiKey(c, false);
        boolean clean = settings.get("voice.mode").equals("clean");
        Ui.switchRow(this, theme, c, "Clean up", "A second request fixes punctuation and filler words", clean,
                v -> set("voice.mode", v ? "clean" : "literal", true));
        if (!clean) return;
        text(c, "voice.cleanup_model", "Cleanup model", 0);
        Ui.switchRow(this, theme, c, "Fast cleanup", "OpenAI's Luna only, at twice its price",
                settings.get("voice.cleanup_service_tier").equals("fast"),
                v -> set("voice.cleanup_service_tier", v ? "fast" : "auto", false));
        EditText editor = text(c, "voice.cleanup_prompt", "Cleanup prompt (empty: the built-in one)",
                InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        editor.setMinLines(3);
        editor.setMaxLines(12);
        editor.setGravity(Gravity.TOP | Gravity.START);
    }

    private boolean noMic() {
        return checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED;
    }

    private static final String SWITCH_WARNING =
            "Switching discards any unfinished recording. Recent dictations stay on this phone.";

    private void disclose() {
        boolean switching = settings.bool("voice.enabled") && !"cloud".equals(settings.get("voice.engine"));
        new AlertDialog.Builder(this).setTitle("Turn on cloud voice input?")
                .setMessage(switching ? SWITCH_WARNING + "\n\n" + DISCLOSURE : DISCLOSURE)
                .setPositiveButton("I understand, turn on", (d, w) -> voice("cloud", true))
                .setNegativeButton("Cancel", (d, w) -> rebuild()).setOnCancelListener(d -> rebuild()).show();
    }

    void chooseEngine(String engine) {
        settings.reloadIfChanged();
        boolean enabled = settings.bool("voice.enabled");
        SpeechModel model = SpeechModel.find(engine);
        if (model != null && !model.usable(getNoBackupFilesDir())) {
            rebuild();
            status("Set up the model first");
            return;
        }
        if (!enabled) { voice(engine, model != null); return; }
        if (engine.equals("cloud")) { disclose(); return; }
        new AlertDialog.Builder(this).setTitle("Switch to " + model.label() + "?")
                .setMessage(SWITCH_WARNING)
                .setPositiveButton("Switch", (d, w) -> voice(engine, true))
                .setNegativeButton("Cancel", null).show();
    }

    private void voice(String engine, boolean enabled) {
        // A second settings window can remove the model while the confirmation is open.
        SpeechModel model = SpeechModel.find(engine);
        if (enabled && model != null && !model.usable(getNoBackupFilesDir())) {
            settings.reloadIfChanged();
            rebuild();
            status("Set up the model first");
            return;
        }
        settings.reloadIfChanged();
        boolean wasOn = settings.bool("voice.enabled");
        boolean changed = enabled != wasOn || !engine.equals(settings.get("voice.engine"));
        String err = settings.setVoice(engine, enabled);
        if (err != null) status("Not saved: " + err);
        else {
            if (changed) KeyboardService.voiceSettingsChanged(getApplicationContext());
            if (enabled && noMic()) requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, REQ_MIC);
        }
        rebuild();
    }

    private void apiKey(LinearLayout c, boolean gifs) {
        SecretStore secrets = gifs ? SecretStore.gifs(this) : new SecretStore(this);
        LinearLayout box = Ui.group(this, 8, 12);
        String endpoint = gifs ? GifSearch.API : settings.voiceEndpoint();
        SecretStore.Status s = endpoint == null ? SecretStore.Status.NONE : secrets.status(endpoint);
        EditText key = Ui.field(this, theme, box, s == SecretStore.Status.SAVED ? "API key (saved)"
                : s == SecretStore.Status.OTHER_ENDPOINT ? "API key (saved for another provider)" : "API key", "",
                InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        key.setSaveEnabled(false);
        LinearLayout r = Ui.row(this);
        r.addView(Ui.button(this, theme, "Save key", true, v -> {
            String e = gifs ? GifSearch.API : settings.voiceEndpoint();
            if (e == null) { status("Not saved: enter a valid HTTPS provider first"); return; }
            switch (secrets.save(e, key.getText().toString().trim())) {
                case SAVED:
                    if (gifs) KeyboardService.reloadSettings();
                    key.setText(""); status("API key saved"); rebuild(); break;
                case INVALID_KEY: status("Not saved: the key must be 8-512 printable characters, no spaces"); break;
                case KEYSTORE_FAILED: status("Not saved: the Android keystore could not encrypt the key"); break;
                default: status("Not saved: writing to app storage failed");
            }
        }));
        r.addView(new View(this), new LinearLayout.LayoutParams(Ui.dp(this, 8), 1));
        r.addView(Ui.button(this, theme, "Clear", false, v -> {
            boolean cleared = secrets.clear();
            if (gifs && cleared) KeyboardService.reloadSettings();
            status(cleared ? "API key cleared" : "Not cleared: writing to app storage failed");
            rebuild();
        }));
        box.addView(r, Ui.margins(this, 0, 8, 0, 0));
        c.addView(box);
    }

    void releaseNotes(boolean installed) {
        show(installed ? Page.INSTALLED : Page.UPDATE, 0);
    }

    private void notes(LinearLayout card) {
        String version = updates.version;
        String text = updates.notes;
        if (page == Page.INSTALLED) {
            try (var in = getAssets().open("release.md")) {
                text = "# Hyvel " + version + "\n\n" + ReleaseNotes.clean(new String(AppData.readAll(in), StandardCharsets.UTF_8));
            } catch (IOException e) {
                text = "Couldn’t read the installed release notes.";
            }
        } else if (updates.offer != null) version = updates.offer.version();
        else {
            show(Page.ABOUT, 0);
            return;
        }
        ReleaseNotes.show(this, theme, card, text);
        String url = AppUpdate.releaseUrl(version);
        card.addView(Ui.navRow(this, theme, "globe", "Open release on GitHub", version, null, v -> {
            try { startActivity(new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url))); }
            catch (android.content.ActivityNotFoundException | SecurityException e) { status("No browser available"); }
        }));
    }

    private void about(LinearLayout c) {
        updateCard = new UpdateCard(this, theme, c);
        if (resumed) updates.seen();
        content.addView(Ui.section(this, theme, "Troubleshooting"));
        c = card(content);
        c.addView(Ui.navRow(this, theme, "list", "View diagnostics",
                "Build details, keyboard timings and recent events", null, v -> diagnostics()));
        c.addView(Ui.navRow(this, theme, "backup", "Share a diagnostic report",
                "No typed text, audio or API keys", null, v -> Diagnostics.share(this)));
        content.addView(Ui.section(this, theme, "Credits"));
        c = card(content);
        c.addView(Ui.navRow(this, theme, "info", "About Hyvel", "Data sources and licences", null, v ->
                dialog("About", "Hyvel " + updates.build() + ", MIT licence. Offline typing and dictation. Cloud voice is optional.\n\n"
                        + "Typing, corrections and swipe typing: a port of Hex's typing core (github.com/anomalyco/hex, "
                        + "MIT licence). English typing model: Hex's, from Google Books Ngram (CC BY 3.0), SCOWL and the "
                        + "Leipzig Corpora Collection (CC BY 4.0). Swedish typing model: Språkbanken Text word statistics "
                        + "and sentences (CC BY 4.0).\n\nEmoji data: Unicode emoji-test.txt (Unicode License v3).\n\n"
                        + "Hold-menu characters: AOSP LatinIME (Apache-2.0) and Hex (MIT). Theme colours: the "
                        + "Catppuccin, Tokyo Night (Apache-2.0), Dracula, Nord, Gruvbox, Solarized, One Dark, Rosé Pine, "
                        + "Kanagawa and Everforest palettes (MIT). "
                        + "Icons are original line art made for Hyvel.", false)
                        .setNeutralButton("Third-party notices", (d, w) -> notices()).show()));
    }

    boolean showing(UpdateCard card) {
        return updateCard == card && resumed && !isFinishing() && !isDestroyed();
    }

    private void diagnostics() {
        String summary = Diagnostics.summary(this) + "\n\nVocabulary packs · " + settings.packSummary();
        dialog("Diagnostics", summary, false)
                .setNeutralButton("Copy details", (d, w) -> {
                    var clip = android.content.ClipData.newPlainText("Hyvel diagnostics", summary);
                    var extras = new android.os.PersistableBundle();
                    extras.putBoolean(KeyboardService.OWN_COPY, true);
                    extras.putBoolean("android.content.extra.IS_SENSITIVE", true);
                    clip.getDescription().setExtras(extras);
                    try {
                        getSystemService(android.content.ClipboardManager.class).setPrimaryClip(clip);
                        status("Diagnostic details copied");
                    } catch (SecurityException e) { status("Couldn’t copy details"); }
                }).show();
    }

    /** The notices shipped in the APK (assets/licenses/NOTICES.txt, generated by tools/licenses/gen.py). */
    private void notices() {
        String text;
        try {
            text = new String(AppData.readAll(getAssets().open("licenses/NOTICES.txt")), StandardCharsets.UTF_8);
        } catch (IOException e) {
            text = "Notices file missing from this build.";
        }
        dialog("Third-party notices", text, true).show();
    }

    /** A dialog of selectable scrolling text with an OK button. */
    private AlertDialog.Builder dialog(String title, String text, boolean mono) {
        TextView t = Ui.body(this, theme, text);
        t.setTextIsSelectable(true);
        if (mono) {
            t.setTypeface(Typeface.MONOSPACE);
            t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        }
        ScrollView s = new ScrollView(this);
        s.setBackgroundColor(theme.page);
        int p = Ui.dp(this, 16);
        s.setPadding(p, p, p, p);
        s.addView(t);
        return new AlertDialog.Builder(this).setTitle(title).setView(s).setPositiveButton("OK", null);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null || data.getData() == null) return;
        if (new ModelPicker(this, theme, settings).result(requestCode, data.getData())) return;
        if (requestCode != REQ_DATASET_EXPORT && requestCode != REQ_DATASET_HEX_EXPORT) return;
        status("Exporting…"); // the user picked the export destination (after the warning)
        DatasetRecorder.get(this).export(this, data.getData(), requestCode == REQ_DATASET_HEX_EXPORT, m -> {
            status(m);
            // A failure stays on screen until read, not for the status line's few seconds.
            if (m.startsWith("Not") && !isFinishing() && !isDestroyed()) {
                new AlertDialog.Builder(this).setTitle("Export failed").setMessage(m)
                        .setPositiveButton("OK", null).show();
            }
        });
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == REQ_MIC) rebuild();
        if (requestCode == REQ_UPDATES) {
            boolean granted = grantResults.length > 0 && grantResults[0] == PackageManager.PERMISSION_GRANTED;
            getPreferences(0).edit().putBoolean("notificationsDeclined", !granted).apply();
            if (granted) UpdateCard.enable(this);
            if (updateCard != null) updateCard.refresh();
        }
    }
}
