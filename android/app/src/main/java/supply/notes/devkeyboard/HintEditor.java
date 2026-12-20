package supply.notes.devkeyboard;

import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.IOException;

final class HintEditor extends SettingsActivity.EditorDialog {
    record Draft(String text, int start, int end, boolean typing) {}

    private final SpeechHints hints;
    private final TextView save;
    private final EditText field;
    private final TextView message;
    private JSONArray terms;

    HintEditor(SettingsActivity activity, Draft draft) {
        super(activity, "Offline vocabulary");
        hints = new SpeechHints(activity.getNoBackupFilesDir());
        var context = getContext();
        save = Ui.action(context, "Save", 16, theme.control, null, v -> save());
        message = Ui.body(context, theme, "Reading saved hints…");
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        field = Ui.editText(context, theme, "Names and phrases", "",
                InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        field.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        field.setSaveEnabled(false);
        field.setGravity(Gravity.TOP | Gravity.START);
        field.setMinLines(2);
        field.setMaxLines(5);
        field.setHint("Hyvel, Sigrid, Côte d’Azur");
        field.setEnabled(false);
        layoutEditor();
        field.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) {}
            public void afterTextChanged(Editable s) { validate(s.toString()); }
        });
        show();
        if (draft == null) VoiceRecoveryFiles.IO.execute(this::read);
        else {
            field.setEnabled(true);
            field.setText(draft.text());
            field.setSelection(draft.start(), draft.end());
            if (draft.typing()) {
                field.requestFocus();
                getWindow().getInsetsController().show(WindowInsets.Type.ime());
            }
        }
    }

    private void layoutEditor() {
        var context = getContext();
        var help = Ui.body(context, theme, "Separate names and phrases with commas or new lines.");
        if (landscape) {
            box.setOrientation(LinearLayout.HORIZONTAL);
            var details = Ui.column(context);
            field.setPadding(0, 0, 0, Ui.dp(context, 2));
            field.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
            var status = new ScrollView(context);
            status.addView(message);
            header.addView(status, new LinearLayout.LayoutParams(0, -2, 1));
            details.addView(header);
            details.addView(Ui.heading(context, theme, "Offline vocabulary"));
            details.addView(help);
            details.addView(Ui.body(context, theme, "Hints stay on this device."));
            box.addView(details, new LinearLayout.LayoutParams(0, -2, 1));
            var card = Ui.card(context, theme);
            int pad = Ui.dp(context, 12);
            card.setPadding(pad, 0, pad, 0);
            card.addView(field);
            box.addView(card, new LinearLayout.LayoutParams(0, -2, 1));
        } else {
            heading("Vocabulary");
            box.addView(header);
            var form = Ui.padded(context, 8, 8);
            form.addView(Ui.text(context, theme, "Names and phrases", 14, true));
            form.addView(field);
            form.addView(help);
            var card = Ui.card(context, theme);
            card.addView(form);
            var scroll = new ScrollView(context);
            scroll.addView(card);
            var content = Ui.column(context);
            content.addView(scroll, new LinearLayout.LayoutParams(-1, -2, 1));
            content.addView(message);
            box.addView(content);
        }
        header.addView(Ui.enable(save, false));
    }

    Draft draft() {
        if (!isShowing() || !field.isEnabled()) return null;
        WindowInsets insets = field.getRootWindowInsets();
        return new Draft(field.getText().toString(), field.getSelectionStart(), field.getSelectionEnd(),
                field.hasFocus() && insets != null && insets.isVisible(WindowInsets.Type.ime()));
    }

    private void read() {
        try {
            String[] words = hints.read();
            activity.runOnUiThread(() -> {
                if (!isShowing() || activity.isDestroyed()) return;
                field.setEnabled(true);
                field.setText(String.join("\n", words));
                field.setSelection(field.length());
            });
        } catch (IOException e) {
            activity.runOnUiThread(() -> {
                if (isShowing()) error("Couldn’t open the saved vocabulary. The file was set aside.");
            });
        }
    }

    private void error(String text) {
        message.setTextColor(theme.danger);
        message.setText(text);
    }

    private void validate(String text) {
        JSONObject result = NativeCore.ask("voice_hints", "text", text);
        terms = result.optJSONArray("terms");
        Ui.enable(save, terms != null);
        if (terms == null) {
            error(result.optString("error", "Couldn’t check these words"));
            return;
        }
        message.setTextColor(theme.textSecondary);
        int count = terms.length();
        if (count == 0) message.setText(landscape ? "Save to clear" : "Save an empty list to clear your hints.");
        else message.setText(count + (count == 1 ? " hint" : " hints") + (landscape ? "" : " · Only on this device"));
    }

    private void save() {
        JSONArray value = terms;
        if (value == null) return;
        field.setEnabled(false);
        setCancelable(false);
        Ui.enable(save, false);
        Ui.enable(cancel, false);
        VoiceRecoveryFiles.IO.execute(() -> {
            try {
                hints.save(value);
                activity.runOnUiThread(() -> {
                    if (!isShowing() || activity.isDestroyed()) return;
                    dismiss();
                    activity.status(value.length() == 0 ? "Offline vocabulary cleared" : "Offline vocabulary saved");
                });
            } catch (IOException e) {
                activity.runOnUiThread(() -> {
                    if (!isShowing() || activity.isDestroyed()) return;
                    setCancelable(true);
                    field.setEnabled(true);
                    Ui.enable(save, true);
                    Ui.enable(cancel, true);
                    error("Couldn’t save your vocabulary. Try again.");
                });
            }
        });
    }
}
