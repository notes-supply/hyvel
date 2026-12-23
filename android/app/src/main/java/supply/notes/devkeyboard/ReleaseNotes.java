package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Typeface;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.StyleSpan;
import android.text.style.TypefaceSpan;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.regex.Pattern;

final class ReleaseNotes {
    private static final Pattern INLINE = Pattern.compile("\\*\\*([^*\\n]+)\\*\\*|`([^`\\n]+)`");

    private ReleaseNotes() {}

    // Share the preference budget across the page so one huge release cannot hide the rest.
    static String history(java.util.Collection<String> releases) {
        if (releases.isEmpty()) return "";
        int limit = 32768 / releases.size() - 3;
        StringBuilder out = new StringBuilder();
        for (String release : releases) {
            if (limit < 1) break;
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
        String visible = text.append(body, start, body.length()).toString();
        text.setLength(0);
        boolean install = false;
        for (String line : visible.split("\\r\\n?|\\n")) {
            if (line.startsWith("## ")) install = line.trim().equalsIgnoreCase("## Install");
            if (!install) text.append(line).append('\n');
        }
        return text.toString().trim();
    }

    enum Style { PLAIN, BOLD, CODE }
    interface Part { void append(String text, Style style); }

    static void inline(String text, Part part) {
        var match = INLINE.matcher(text);
        int pos = 0;
        while (match.find()) {
            part.append(text.substring(pos, match.start()), Style.PLAIN);
            if (match.group(2) != null) part.append(match.group(2), Style.CODE);
            else part.append(match.group(1), Style.BOLD);
            pos = match.end();
        }
        part.append(text.substring(pos), Style.PLAIN);
    }

    interface Block { void add(boolean heading, String text); }

    static void blocks(String notes, Block block) {
        StringBuilder body = new StringBuilder();
        int headings = 0;
        for (String line : notes.split("\n")) {
            if (line.startsWith("## ") && headings++ < 100) {
                if (body.length() > 0) block.add(false, body.toString().trim());
                body.setLength(0);
                block.add(true, line.substring(3));
            } else {
                if (body.length() > 0) body.append('\n');
                body.append(line.startsWith("- ") ? "• " + line.substring(2) : line);
            }
        }
        if (body.length() > 0) block.add(false, body.toString().trim());
    }

    static void show(Context c, Theme t, LinearLayout card, String notes) {
        // Only native text styles. Even links and HTML in the unsigned body are literal text.
        LinearLayout box = Ui.padded(c, 0, 12);
        card.addView(box);
        blocks(notes, (heading, text) -> {
            TextView view = heading ? Ui.heading(c, t, "") : Ui.body(c, t, "");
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
