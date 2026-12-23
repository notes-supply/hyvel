package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Typeface;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.StyleSpan;
import android.text.style.TypefaceSpan;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.Collection;
import java.util.regex.Pattern;

final class ReleaseNotes {
    private static final Pattern INLINE = Pattern.compile("\\*\\*([^*\\n]+)\\*\\*|`([^`\\n]+)`");

    private ReleaseNotes() {}

    // Share the preference budget across the page so one huge release cannot hide the rest.
    static String history(Collection<String> releases) {
        if (releases.isEmpty()) return "";
        int budget = 32 * 1024;
        if (releases.stream().mapToInt(s -> s.length() + 2).sum() <= budget) return String.join("\n\n", releases);
        int limit = budget / releases.size() - 3;
        if (limit < 1) return "";
        StringBuilder out = new StringBuilder();
        for (String release : releases) {
            if (out.length() > 0) out.append("\n\n");
            if (release.length() <= limit) out.append(release);
            else out.append(release, 0, Character.isHighSurrogate(release.charAt(limit - 1)) ? limit - 1 : limit).append('…');
        }
        return out.toString();
    }

    static String clean(String body) {
        StringBuilder text = new StringBuilder();
        int start = 0, open;
        while ((open = body.indexOf("<!--", start)) >= 0) {
            text.append(body, start, open);
            int close = body.indexOf("-->", open + 4);
            start = close < 0 ? body.length() : close + 3;
        }
        String visible = text.append(body, start, body.length()).toString().replace("\r\n", "\n").replace('\r', '\n');
        text.setLength(0);
        boolean install = false;
        for (int i = 0; i < visible.length();) {
            int end = visible.indexOf('\n', i);
            if (end < 0) end = visible.length();
            if (visible.startsWith("## ", i)) install = visible.substring(i + 3, end).trim().equalsIgnoreCase("Install");
            if (!install) text.append(visible, i, end).append('\n');
            i = end + 1;
        }
        // SharedPreferences stores these strings in XML.
        return text.toString().trim().replaceAll("[\\p{Cc}&&[^\n\t]]|\\p{Cs}|[\ufffe\uffff]", "�");
    }

    enum Style { PLAIN, BOLD, CODE }
    interface Part { void append(String text, Style style); }

    static void inline(String text, Part part) {
        var match = INLINE.matcher(text);
        int pos = 0;
        while (match.find()) {
            if (pos < match.start()) part.append(text.substring(pos, match.start()), Style.PLAIN);
            if (match.group(2) != null) part.append(match.group(2), Style.CODE);
            else part.append(match.group(1), Style.BOLD);
            pos = match.end();
        }
        if (pos < text.length()) part.append(text.substring(pos), Style.PLAIN);
    }

    /** Level 1 names a version, 2 a section in its notes, 0 is text. */
    interface Block { void add(int level, String text); }

    static void blocks(String notes, Block block) {
        StringBuilder body = new StringBuilder();
        int headings = 0;
        for (String line : notes.split("\n")) {
            int level = line.startsWith("# ") ? 1 : line.startsWith("## ") ? 2 : 0;
            if (level > 0 && headings++ < 100) {
                if (body.length() > 0) block.add(0, body.toString().trim());
                body.setLength(0);
                block.add(level, line.substring(level + 1));
            } else {
                if (body.length() > 0) body.append('\n');
                body.append(line.startsWith("- ") ? "• " + line.substring(2) : line);
            }
        }
        if (body.length() > 0) block.add(0, body.toString().trim());
    }

    static void show(Context c, Theme t, LinearLayout card, String notes) {
        // Only native text styles. Even links and HTML in the unsigned body are literal text.
        LinearLayout box = Ui.group(c, 0, 12);
        card.addView(box);
        blocks(notes, (level, text) -> {
            TextView view = level > 0 ? Ui.heading(c, t, "") : Ui.body(c, t, "");
            if (level == 2) view.setTextSize(16);
            SpannableStringBuilder styled = new SpannableStringBuilder();
            inline(text, (part, style) -> {
                if (style == Style.PLAIN) styled.append(part);
                else styled.append(part, style == Style.CODE ? new TypefaceSpan("monospace") : new StyleSpan(Typeface.BOLD),
                        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            });
            view.setText(styled);
            box.addView(view);
        });
    }
}
