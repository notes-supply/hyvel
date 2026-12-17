package supply.notes.devkeyboard;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.Locale;

import org.json.JSONArray;

/** Rust supplies the language tokens accepted by the active transcription model. */
final class SpeechLanguages {
    private static JSONArray codes(String engine) {
        return NativeCore.ask("speech_languages", "engine", engine).optJSONArray("languages");
    }

    static boolean supports(String engine, String language) {
        JSONArray codes = codes(engine);
        if (codes != null) for (int i = 0; i < codes.length(); i++) {
            if (language.equals(codes.optString(i))) return true;
        }
        return false;
    }

    static String[] options(String engine) { return options(codes(engine)); }

    static String[] options(JSONArray codes) {
        var pairs = new ArrayList<String>();
        var languages = new ArrayList<String[]>();
        pairs.add("auto");
        pairs.add("Detect automatically");
        if (codes != null) for (int i = 0; i < codes.length(); i++) {
            String id = codes.optString(i);
            if (id.isEmpty() || id.equals("auto")) continue;
            if (id.equals("en_sv")) {
                pairs.add(id);
                pairs.add("English and Swedish");
                continue;
            }
            // Whisper uses the old Javanese token.
            Locale locale = Locale.forLanguageTag(id.equals("jw") ? "jv" : id);
            String en = locale.getDisplayLanguage(Locale.ENGLISH);
            String local = locale.getDisplayLanguage(locale);
            String label = en.equalsIgnoreCase(local) || local.equals(locale.getLanguage())
                    ? en : en + " · " + local;
            languages.add(new String[]{id, label});
        }
        languages.sort(Comparator.comparing(p -> p[1]));
        for (String[] pair : languages) {
            pairs.add(pair[0]);
            pairs.add(pair[1]);
        }
        return pairs.toArray(new String[0]);
    }
}
