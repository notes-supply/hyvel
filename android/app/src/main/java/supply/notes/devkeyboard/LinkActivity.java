package supply.notes.devkeyboard;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.ArrayAdapter;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.function.Supplier;

/** Android Share and selected text. An incoming intent alone never writes the clipboard. */
public final class LinkActivity extends Activity {
    static final int LIMIT = 10_000;

    static JSONObject link(CharSequence text, boolean shared) {
        return text == null || text.length() > LIMIT ? new JSONObject()
                : NativeCore.ask("clean_link", "text", text.toString(), "shared", shared);
    }

    static boolean copy(Context context, String url) {
        try {
            context.getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Link", url));
            if (Build.VERSION.SDK_INT < 33) Toast.makeText(context, "Link copied", Toast.LENGTH_SHORT).show();
            return true;
        } catch (SecurityException denied) {
            Toast.makeText(context, "Couldn’t copy link", Toast.LENGTH_SHORT).show();
            return false;
        }
    }

    private Theme theme;
    private String source;
    private JSONObject link;
    private boolean preview;
    private TextView url;
    private LinearLayout controls;
    private View options;
    private boolean file;
    private String[] selection;
    private AlertDialog editor;
    private Supplier<String[]> draft;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent input = getIntent();
        boolean send = Intent.ACTION_SEND.equals(input.getAction());
        CharSequence text = null;
        if ("text/plain".equals(input.getType()) && (send || Intent.ACTION_PROCESS_TEXT.equals(input.getAction()))) {
            text = input.getCharSequenceExtra(send ? Intent.EXTRA_TEXT : Intent.EXTRA_PROCESS_TEXT);
        }
        link = link(text, true);
        if (link.optString("clean").isEmpty()) {
            Toast.makeText(this, "Share one web link at a time", Toast.LENGTH_SHORT).show();
            finish();
            return;
        }
        source = text.toString();
        theme = Ui.theme(this);
        LinearLayout sheet = Ui.padded(this, 0, 16);
        LinearLayout body = Ui.column(this);
        body.addView(Ui.heading(this, theme, "Clean link"));
        url = Ui.body(this, theme, "");
        url.setTextDirection(View.TEXT_DIRECTION_LTR);
        url.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        body.addView(url);
        if (!link.isNull("embed")) {
            preview = state == null ? link.optBoolean("wrapped") : state.getBoolean("preview");
            controls = Ui.card(this, theme);
            body.addView(controls, Ui.margins(this, 0, 12, 0, 0));
            Ui.switchRow(this, theme, controls, "Chat preview", "Use sharing.sh for public links only", preview,
                    on -> { preview = on; display(); });
            file = !link.isNull("lines");
            if (state != null && state.containsKey("selection")) change(state.getStringArray("selection"));
        }
        display();
        ScrollView scroll = new ScrollView(this);
        scroll.addView(body);
        sheet.addView(scroll, new LinearLayout.LayoutParams(-1, -2, 1));
        LinearLayout actions = Ui.row(this);
        actions.addView(Ui.button(this, theme, "Share…", false, v -> {
            Intent out = new Intent(Intent.ACTION_SEND).setType("text/plain")
                    .putExtra(Intent.EXTRA_TEXT, url.getText().toString());
            startActivity(Intent.createChooser(out, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS,
                    new ComponentName[]{getComponentName()}));
            finish();
        }), new LinearLayout.LayoutParams(0, -2, 1));
        actions.addView(new View(this), Ui.dp(this, 10), 1);
        actions.addView(Ui.button(this, theme, "Copy link", true, v -> {
            if (copy(this, url.getText().toString())) finish();
        }), new LinearLayout.LayoutParams(0, -2, 1));
        sheet.addView(actions, Ui.margins(this, 0, 12, 0, 0));
        getWindow().setBackgroundDrawable(Ui.rounded(theme.page, 0, Ui.dp(this, 24), 0));
        setFinishOnTouchOutside(true);
        setContentView(sheet);
        if (state != null && preview && state.containsKey("draft")) {
            String[] pending = state.getStringArray("draft");
            if (file) lines(pending[0], pending[1]);
            else translate(new ArrayList<>(Arrays.asList(pending)));
        }
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putBoolean("preview", preview);
        if (selection != null) state.putStringArray("selection", selection);
        if (editor != null && editor.isShowing()) state.putStringArray("draft", draft.get());
    }

    @Override protected void onDestroy() {
        if (editor != null) editor.dismiss();
        super.onDestroy();
    }

    private boolean change(String... values) {
        JSONObject next = NativeCore.ask("clean_link", "text", source, "shared", true,
                file ? "lines" : "languages", new JSONArray(Arrays.asList(values)));
        if (next.isNull("embed")) return false;
        selection = values;
        link = next;
        return true;
    }

    private void display() {
        url.setText(link.optString(preview ? "embed" : "clean"));
        if (options != null) controls.removeView(options);
        if (!preview) return;
        JSONArray lines = link.optJSONArray("lines");
        JSONArray languages = link.optJSONArray("languages");
        if (file) {
            String from = lines.optString(0), to = lines.optString(1);
            String summary = from.isEmpty() ? "Whole file" : to.isEmpty() ? "Line " + from : "Lines " + from + "–" + to;
            options = Ui.navRow(this, theme, "code", "Choose lines", summary, null, v -> lines(from, to));
        } else if (languages != null) {
            List<String> selected = new ArrayList<>();
            for (int i = 0; i < languages.length(); i++) selected.add(languages.optString(i));
            options = Ui.navRow(this, theme, "globe", "Translate preview", names(selected), null,
                    v -> translate(new ArrayList<>(selected)));
        } else return;
        controls.addView(options);
    }

    private AlertDialog.Builder dialog() {
        return new AlertDialog.Builder(this, theme.dark ? android.R.style.Theme_DeviceDefault_Dialog_Alert
                : android.R.style.Theme_DeviceDefault_Light_Dialog_Alert);
    }

    private void lines(String from, String to) {
        boolean compact = getResources().getConfiguration().screenHeightDp < 420;
        LinearLayout form = Ui.padded(this, compact ? 0 : 16, compact ? 0 : 8);
        form.setBackgroundColor(theme.page);
        TextView hint = Ui.body(this, theme, "Leave the end blank for one line.");
        hint.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        if (compact) hint.setVisibility(View.GONE);
        form.addView(hint);
        LinearLayout fields = Ui.row(this);
        form.addView(fields);
        EditText first = number(fields, "From line", from, compact);
        EditText last = number(fields, compact ? "To (optional)" : "To line", to, compact);
        if (compact) digits(form, first, last);
        draft = () -> new String[]{first.getText().toString(), last.getText().toString()};
        ScrollView scroll = new ScrollView(this);
        scroll.addView(form);
        editor = dialog().setTitle(compact ? null : "Choose lines").setView(scroll)
                .setNegativeButton("Cancel", null)
                .setNeutralButton("Whole file", (d, w) -> { if (change("", "")) display(); })
                .setPositiveButton("Apply", null).show();
        if (compact) first.requestFocus();
        editor.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> {
            String[] range = draft.get();
            JSONArray current = link.optJSONArray("lines");
            if (range[0].equals(current.optString(0)) && range[1].equals(current.optString(1))) {
                editor.dismiss();
                return;
            }
            if (!change(range)) {
                hint.setTextColor(theme.danger);
                hint.setVisibility(View.VISIBLE);
                hint.setText("Start at line 1 or higher. End on that line or later.");
                scroll.smoothScrollTo(0, 0);
                return;
            }
            display();
            editor.dismiss();
        });
    }

    private EditText number(LinearLayout fields, String label, String value, boolean compact) {
        LinearLayout column = compact ? Ui.row(this) : Ui.column(this);
        fields.addView(column, new LinearLayout.LayoutParams(0, -2, 1));
        EditText field = Ui.field(this, theme, column, label, value, InputType.TYPE_CLASS_NUMBER);
        if (compact) field.setLayoutParams(new LinearLayout.LayoutParams(0, Ui.dp(this, 48), 1));
        field.setShowSoftInputOnFocus(!compact);
        // Keep one digit past the largest valid line so overflow stays invalid.
        field.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(11)});
        field.setSelectAllOnFocus(true);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        field.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        return field;
    }

    // Floating dialogs cannot pan far enough to expose the fields above a
    // landscape IME. Keep both line numbers in view on short displays.
    private void digits(LinearLayout form, EditText first, EditText last) {
        EditText[] active = {first};
        for (EditText field : new EditText[]{first, last}) {
            field.setOnFocusChangeListener((v, focused) -> { if (focused) active[0] = field; });
        }
        for (int start : new int[]{1, 6}) {
            LinearLayout row = Ui.row(this);
            row.setLayoutDirection(View.LAYOUT_DIRECTION_LTR);
            form.addView(row);
            for (int i = start; i < start + 5; i++) {
                int digit = i % 10;
                String label = Integer.toString(digit);
                row.addView(Ui.action(this, label, 18, theme.control, label,
                        v -> key(active[0], KeyEvent.KEYCODE_0 + digit)), new LinearLayout.LayoutParams(0, -2, 1));
            }
            boolean erase = start == 1;
            TextView action = Ui.action(this, "", 18, theme.control, erase ? "Backspace" : "Clear line number",
                    v -> { if (erase) key(active[0], KeyEvent.KEYCODE_DEL); else active[0].setText(""); });
            row.addView(Ui.leading(action, erase ? "backspace" : "close", theme.control),
                    new LinearLayout.LayoutParams(0, -2, 1));
        }
    }

    private static void key(EditText field, int code) {
        field.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, code));
        field.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, code));
    }

    private static String name(String code) {
        return Locale.forLanguageTag(code).getDisplayLanguage(Locale.ENGLISH);
    }

    private static String names(List<String> codes) {
        if (codes.isEmpty()) return "Original language";
        return name(codes.get(0)) + (codes.size() == 1 ? "" : ", " + name(codes.get(1)));
    }

    private void translate(List<String> chosen) {
        JSONArray list = NativeCore.ask("preview_languages").optJSONArray("languages");
        if (list == null) return;
        draft = () -> chosen.toArray(new String[0]);
        Map<String, String> labels = new HashMap<>();
        for (int i = 0; i < list.length(); i++) {
            JSONArray pair = list.optJSONArray(i);
            String code = pair.optString(0), nativeName = pair.optString(1), english = name(code);
            labels.put(code, english.equals(nativeName) ? english : english + " · " + nativeName);
        }
        List<String> codes = new ArrayList<>(labels.keySet());
        codes.sort(Comparator.comparing(labels::get));
        String[] items = new String[codes.size()];
        for (int i = 0; i < codes.size(); i++) {
            items[i] = labels.get(codes.get(i));
        }
        LinearLayout header = Ui.padded(this, 16, 8);
        header.setBackgroundColor(theme.page);
        TextView order = Ui.title(this, names(chosen), 18, theme.text);
        order.setAccessibilityHeading(true);
        order.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        header.addView(order);
        // The disclosure scrolls with the choices so even short windows can reach every row.
        AlertDialog.Builder builder = dialog();
        ListView choices = new ListView(builder.getContext());
        choices.setChoiceMode(ListView.CHOICE_MODE_MULTIPLE);
        choices.setBackgroundColor(theme.page);
        TextView note = Ui.body(this, theme, "Choose up to two languages in order. When a chat requests a translation, "
                + "sharing.sh sends public preview text to Google Translate.");
        note.setPadding(Ui.dp(this, 16), 0, Ui.dp(this, 16), Ui.dp(this, 8));
        choices.addHeaderView(note, null, false);
        choices.setAdapter(new ArrayAdapter<>(builder.getContext(), android.R.layout.simple_list_item_multiple_choice, items));
        for (int i = 0; i < codes.size(); i++) if (chosen.contains(codes.get(i))) choices.setItemChecked(i + 1, true);
        choices.setOnItemClickListener((parent, view, position, id) -> {
            String code = codes.get(position - 1);
            if (!choices.isItemChecked(position)) chosen.remove(code);
            else if (chosen.size() < 2) chosen.add(code);
            else {
                choices.setItemChecked(position, false);
                Toast.makeText(this, "Deselect a language first", Toast.LENGTH_SHORT).show();
            }
            order.setText(names(chosen));
        });
        editor = builder.setCustomTitle(header).setView(choices)
                .setNegativeButton("Cancel", null)
                .setNeutralButton("Original", (d, w) -> { if (change()) display(); })
                .setPositiveButton("Apply", (d, w) -> {
                    if (change(draft.get())) display();
                }).show();
    }
}
