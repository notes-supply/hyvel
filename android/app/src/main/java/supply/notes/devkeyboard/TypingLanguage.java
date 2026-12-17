package supply.notes.devkeyboard;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;

import org.json.JSONArray;
import org.json.JSONObject;

/** Names and model sharing come from the same catalogue as the keyboard. */
record TypingLanguage(String code, String name, String nativeName, String model) {
    private static class Catalog {
        static final List<TypingLanguage> ALL = parse(NativeCore.ask("typing_languages").optJSONArray("languages"));
    }

    static List<TypingLanguage> parse(JSONArray languages) {
        List<TypingLanguage> items = new ArrayList<>();
        if (languages != null) for (int i = 0; i < languages.length(); i++) {
            JSONObject item = languages.optJSONObject(i);
            items.add(new TypingLanguage(item.optString("code"), item.optString("name"),
                    item.optString("native"), item.isNull("model") ? "" : item.optString("model")));
        }
        items.sort(Comparator.comparing(TypingLanguage::name));
        return List.copyOf(items);
    }

    static TypingLanguage get(String code) {
        for (TypingLanguage l : Catalog.ALL) if (l.code.equals(code)) return l;
        return new TypingLanguage("", "None", "", "");
    }

    String label() { return name.equals(nativeName) ? name : name + " · " + nativeName; }

    static List<String> codes(JSONArray array) {
        List<String> codes = new ArrayList<>();
        if (array != null) for (int i = 0; i < array.length(); ++i) codes.add(array.optString(i));
        return codes;
    }

    /** Row offsets into the code/label pairs, with an exact code before incidental matches. */
    static List<Integer> matchingRows(String[] pairs, String query) {
        String q = query.trim().toLowerCase(Locale.ROOT);
        List<Integer> rows = new ArrayList<>();
        for (int i = 0; i < pairs.length; i += 2) {
            if (pairs[i].equalsIgnoreCase(q)) rows.add(0, i);
            else if (pairs[i + 1].toLowerCase(Locale.ROOT).contains(q)) rows.add(i);
        }
        return rows;
    }

    static String[] options() {
        List<String> pairs = new ArrayList<>();
        for (TypingLanguage language : Catalog.ALL) {
            pairs.add(language.code);
            pairs.add(language.label());
        }
        return pairs.toArray(new String[0]);
    }

    /** Settings and a long press on the globe offer the exact same modes. */
    record Selection(List<String> codes, List<String> automatic) {
        String[] modes() {
            List<String> pairs = new ArrayList<>();
            if (automatic.size() > 1) {
                pairs.add("auto");
                pairs.add("Automatic");
            }
            for (String code : codes) {
                pairs.add(code);
                pairs.add(get(code).label());
            }
            return pairs.toArray(new String[0]);
        }
    }

    static Selection selection(String json) {
        JSONObject modes = NativeCore.ask("typing_modes", "settings", json).optJSONObject("modes");
        if (modes == null) return new Selection(List.of(), List.of());
        return new Selection(codes(modes.optJSONArray("languages")), codes(modes.optJSONArray("automatic")));
    }

    static String localeCode(Locale locale) {
        String code = locale.getLanguage();
        String region = locale.getCountry();
        return switch (code) {
            case "no" -> "nb";
            // Avoid selecting Simplified script by default for Traditional locales.
            case "zh" -> "Hant".equals(locale.getScript())
                    || (locale.getScript().isEmpty() && List.of("TW", "HK", "MO").contains(region)) ? "en" : "zh";
            case "en" -> region.equals("GB") ? "en-GB" : "en";
            case "fr" -> region.equals("CA") || region.equals("CH") ? "fr-" + region : "fr";
            case "sr" -> "sr-Latn";
            default -> code;
        };
    }

    String asset() { return model.isEmpty() ? code : model; }
}
