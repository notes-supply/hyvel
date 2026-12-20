package supply.notes.devkeyboard;

import android.app.AlertDialog;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.IOException;

final class HintEditor {
    private final SettingsActivity activity;
    private final SpeechHints hints;
    private final AlertDialog dialog;
    private final EditText field;
    private final TextView message;
    private JSONArray terms;

    HintEditor(SettingsActivity activity) {
        this.activity = activity;
        hints = new SpeechHints(activity.getNoBackupFilesDir());
        var theme = Ui.theme(activity);
        LinearLayout form = Ui.padded(activity, 20, 12);
        form.addView(Ui.body(activity, theme,
                "Give offline models a spelling to listen for. Separate names and phrases with commas or new lines."));
        field = Ui.field(activity, theme, form, "Names and phrases", "",
                InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        field.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        field.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        field.setSaveEnabled(false);
        field.setGravity(Gravity.TOP | Gravity.START);
        field.setMinLines(2);
        field.setMaxLines(5);
        field.setHint("Hyvel, Sigrid, Côte d’Azur");
        field.setEnabled(false);
        message = Ui.body(activity, theme, "Reading saved hints…");
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        form.addView(message);
        android.widget.ScrollView scroll = new android.widget.ScrollView(activity);
        scroll.addView(form);
        dialog = new AlertDialog.Builder(activity).setTitle("Offline vocabulary").setView(scroll)
                .setPositiveButton("Save", null).setNegativeButton("Cancel", null).show();
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(false);
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> save());
        VoiceRecoveryFiles.IO.execute(this::read);
    }

    private void read() {
        try {
            String[] words = hints.read();
            activity.runOnUiThread(() -> {
                if (!dialog.isShowing() || activity.isDestroyed()) return;
                field.setEnabled(true);
                field.addTextChangedListener(new TextWatcher() {
                    public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
                    public void onTextChanged(CharSequence s, int start, int before, int count) {}
                    public void afterTextChanged(Editable s) { validate(s.toString()); }
                });
                field.setText(String.join("\n", words));
                field.setSelection(field.length());
            });
        } catch (IOException e) {
            activity.runOnUiThread(() -> message.setText("Couldn’t open the saved vocabulary. The file was set aside."));
        }
    }

    private void validate(String text) {
        JSONObject result = NativeCore.ask("voice_hints", "text", text);
        terms = result.optJSONArray("terms");
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(terms != null);
        if (terms == null) message.setText(result.optString("error", "Couldn’t check these words"));
        else if (terms.length() == 0) message.setText("Save an empty list to clear your hints.");
        else message.setText(terms.length() + (terms.length() == 1 ? " hint" : " hints") + " · Only on this device");
    }

    private void save() {
        JSONArray value = terms;
        if (value == null) return;
        field.setEnabled(false);
        dialog.setCancelable(false);
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(false);
        dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setEnabled(false);
        VoiceRecoveryFiles.IO.execute(() -> {
            try {
                hints.save(value);
                activity.runOnUiThread(() -> {
                    if (activity.isDestroyed()) return;
                    dialog.dismiss();
                    activity.status(value.length() == 0 ? "Offline vocabulary cleared" : "Offline vocabulary saved");
                });
            } catch (IOException e) {
                activity.runOnUiThread(() -> {
                    dialog.setCancelable(true);
                    field.setEnabled(true);
                    dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(true);
                    dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setEnabled(true);
                    message.setText("Couldn’t save your vocabulary. Try again.");
                });
            }
        });
    }
}
