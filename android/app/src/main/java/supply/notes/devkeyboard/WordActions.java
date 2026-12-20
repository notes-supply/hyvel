package supply.notes.devkeyboard;

import org.json.JSONException;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.List;

/** Presentation of Rust's one per-word state, shared by vocabulary and strip menus. */
final class WordActions {
    record Action(String label, String op) {}
    final String word, key, preferred;
    final boolean saved, learned, legacy, displayKnown, never, suppressed;
    final long observations;

    WordActions(JSONObject state) throws JSONException {
        word = state.getString("word");
        key = state.getString("key");
        saved = state.getBoolean("saved");
        learned = state.getBoolean("learned");
        legacy = state.getBoolean("legacy");
        displayKnown = state.getBoolean("display_known");
        observations = state.getLong("observations");
        preferred = state.isNull("preferred") ? null : state.getString("preferred");
        never = state.getBoolean("never");
        suppressed = state.getBoolean("suppressed");
    }

    Action forgetLearning() {
        return !saved && (learned || observations > 0) ? new Action("Forget learned usage", "forget_learning") : null;
    }

    List<Action> actions() {
        List<Action> result = new ArrayList<>();
        result.add(saved ? new Action("Remove saved word", "forget") : new Action("Save in Hyvel", "accept"));
        Action forget = forgetLearning();
        if (forget != null) result.add(forget);
        if (preferred != null) result.add(new Action("Clear preferred spelling", "clear_preferred"));
        result.add(new Action(never ? "Allow autocorrect again" : "Never autocorrect", never ? "allow_correction" : "never_correct"));
        result.add(new Action(suppressed ? "Allow suggestions again" : "Don’t suggest", suppressed ? "unsuppress" : "suppress"));
        return result;
    }

    String labels() {
        List<String> labels = new ArrayList<>();
        if (saved) labels.add(legacy ? "Saved · origin unknown" : "Saved");
        if (learned) labels.add("Learned · " + observations + " uses");
        else if (observations > 0) labels.add("Learning · " + observations + (observations == 1 ? " use" : " uses"));
        if (preferred != null) labels.add("Preferred: " + preferred);
        if (never) labels.add("Never autocorrect");
        if (suppressed) labels.add("Suggestions blocked");
        return String.join(" · ", labels);
    }
}
