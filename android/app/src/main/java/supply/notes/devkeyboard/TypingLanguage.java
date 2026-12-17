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

    static String[] options(String exclude) {
        List<String> options = new ArrayList<>();
        if (!exclude.isEmpty()) { options.add(""); options.add("None"); }
        for (TypingLanguage l : Catalog.ALL) if (!l.code.equals(exclude)) {
            options.add(l.code);
            options.add(l.name.equals(l.nativeName) ? l.name : l.name + " · " + l.nativeName);
        }
        return options.toArray(new String[0]);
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

    boolean mixesWith(TypingLanguage other) {
        return !model.isEmpty() && !other.model.isEmpty() && !model.equals(other.model);
    }
}
