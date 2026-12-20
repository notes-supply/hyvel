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
import java.io.UncheckedIOException;
import java.util.concurrent.CompletableFuture;

final class HintEditor extends SettingsActivity.EditorDialog {
    interface State {}
    private record Draft(String text, int start, int end, boolean typing) implements State {}
    private record Reading(CompletableFuture<String> text) implements State {}
    private record Saving(Draft draft, boolean clearing, CompletableFuture<Void> result) implements State {}

    private State pending;
    private final TextView save;
    private final EditText field;
    private final TextView message;
    private JSONArray terms;

    HintEditor(SettingsActivity activity, State state) {
        super(activity, "Offline vocabulary");
        var hints = new SpeechHints(activity.getNoBackupFilesDir());
        var context = getContext();
        save = Ui.action(context, "Save", 16, theme.control, null, v -> save(hints));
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
        if (state instanceof Draft draft) edit(draft);
        else if (state instanceof Saving saving) {
            field.setText(saving.draft().text());
            awaitSave(saving);
        } else awaitRead(state instanceof Reading reading ? reading : read(hints));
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

    State retain() {
        if (!isShowing()) return null;
        return pending != null ? pending : draft();
    }

    private Draft draft() {
        WindowInsets insets = field.getRootWindowInsets();
        return new Draft(field.getText().toString(), field.getSelectionStart(), field.getSelectionEnd(),
                field.hasFocus() && insets != null && insets.isVisible(WindowInsets.Type.ime()));
    }

    private void edit(Draft draft) {
        pending = null;
        field.setEnabled(true);
        field.setText(draft.text());
        field.setSelection(draft.start(), draft.end());
        if (draft.typing()) {
            field.requestFocus();
            getWindow().getInsetsController().show(WindowInsets.Type.ime());
        }
    }

    private static Reading read(SpeechHints hints) {
        return new Reading(CompletableFuture.supplyAsync(() -> {
            try { return String.join("\n", hints.read()); }
            catch (IOException e) { throw new UncheckedIOException(e); }
        }, VoiceRecoveryFiles.IO));
    }

    private void awaitRead(Reading reading) {
        pending = reading;
        reading.text().whenCompleteAsync((text, failure) -> {
            if (!isShowing() || activity.isDestroyed()) return;
            if (failure != null) error("Couldn’t open the saved vocabulary. The file was set aside.");
            else edit(new Draft(text, text.length(), text.length(), false));
        }, activity.getMainExecutor());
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

    private void save(SpeechHints hints) {
        JSONArray value = terms;
        if (value == null || pending != null) return;
        awaitSave(new Saving(draft(), value.length() == 0, CompletableFuture.runAsync(() -> {
            try { hints.save(value); }
            catch (IOException e) { throw new UncheckedIOException(e); }
        }, VoiceRecoveryFiles.IO)));
    }

    private void awaitSave(Saving saving) {
        pending = saving;
        field.setEnabled(false);
        setCancelable(false);
        Ui.enable(save, false);
        Ui.enable(cancel, false);
        message.setText("Saving…");
        saving.result().whenCompleteAsync((ignored, failure) -> {
            if (!isShowing() || activity.isDestroyed()) return;
            if (failure == null) {
                dismiss();
                activity.status(saving.clearing() ? "Offline vocabulary cleared" : "Offline vocabulary saved");
            } else {
                setCancelable(true);
                Ui.enable(cancel, true);
                edit(saving.draft());
                error("Couldn’t save your vocabulary. Try again.");
            }
        }, activity.getMainExecutor());
    }
}
