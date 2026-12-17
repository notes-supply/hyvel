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
    /** `frequency`: Rust's learning frequency of a browse row; strip-menu states carry none (0). */
    final long observations, frequency;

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
        frequency = state.optLong("frequency", 0);
    }

    List<Action> actions() {
        List<Action> result = new ArrayList<>();
        if (!saved) result.add(new Action("Save in Hyvel", "accept"));
        if (saved || learned || observations > 0)
            result.add(new Action(saved ? "Remove saved word" : "Forget learned familiarity", "forget"));
        if (preferred != null) result.add(new Action("Clear preferred spelling", "clear_preferred"));
        result.add(new Action(never ? "Allow autocorrect again" : "Never autocorrect", never ? "allow_correction" : "never_correct"));
        result.add(new Action(suppressed ? "Allow suggestions again" : "Don’t suggest", suppressed ? "unsuppress" : "suppress"));
        return result;
    }

    String labels() {
        List<String> labels = new ArrayList<>();
        if (saved) labels.add(legacy ? "Saved · origin unknown" : "Saved explicitly");
        if (learned) labels.add("Learned familiarity · " + observations + " uses");
        else if (observations > 0) labels.add("Observed · " + observations + " use");
        if (preferred != null) labels.add("Preferred: " + preferred);
        if (never) labels.add("Never autocorrect");
        if (suppressed) labels.add("Suggestions blocked");
        if (!displayKnown && !labels.isEmpty()) labels.add("Normalized key; original spelling not stored");
        return String.join(" · ", labels);
    }
}
